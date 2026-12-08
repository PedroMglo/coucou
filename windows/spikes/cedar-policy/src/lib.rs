//! Offline differential spike, never linked to production authorization.

pub mod admission;
pub mod experiment;

use cedar_policy::{Authorizer, Context, Decision, Entities, EntityUid, PolicySet, Request};
use pets_core::system_access::{Grant, Operation, Policy, Resource, Subplugin};
use serde_json::json;

pub struct ScopedPolicy<'a> {
    pub owner: &'a str,
    pub policy: &'a Policy,
}

/// Native facts retained outside the policy language. A delegated sender is
/// intentionally absent: it cannot lend its policy to the receiving pet.
pub struct Scope<'a> {
    pub pet: &'a str,
    pub current: &'a Policy,
    pub retired: bool,
}

pub struct Query<'a> {
    pub subplugin: Subplugin,
    pub operation: Operation,
    pub key: Option<&'a str>,
}

fn native_current(captured: &ScopedPolicy<'_>, scope: &Scope<'_>) -> bool {
    !scope.retired && captured.owner == scope.pet && captured.policy == scope.current
}

/// The real matcher used by pet_system_access, not a second hand-written copy.
pub fn native(captured: &ScopedPolicy<'_>, scope: &Scope<'_>, query: &Query<'_>) -> bool {
    native_current(captured, scope)
        && match query.subplugin {
            Subplugin::Sound => {
                captured.policy.permits(query.operation, query.key)
                    && (query.operation == Operation::Observe || query.key.is_some())
            }
            Subplugin::Health => {
                captured.policy.permits_health()
                    && query.operation == Operation::Observe
                    && query.key.is_none()
            }
            Subplugin::Inventory => {
                captured.policy.permits_inventory_resource(query.key)
                    && query.operation == Operation::Observe
            }
        }
}

fn uid(kind: &str, id: &str) -> Result<EntityUid, String> {
    // JSON quoting prevents an ID from injecting another Cedar expression.
    format!(
        "{kind}::{}",
        serde_json::to_string(id).map_err(|e| e.to_string())?
    )
    .parse()
    .map_err(|e| format!("{e}"))
}

fn action(subplugin: Subplugin, operation: Operation) -> &'static str {
    match (subplugin, operation) {
        (Subplugin::Sound, Operation::Observe) => "sound.observe",
        (Subplugin::Sound, Operation::Volume) => "sound.volume",
        (Subplugin::Sound, Operation::Mute) => "sound.mute",
        (Subplugin::Health, Operation::Observe) => "health.observe",
        (Subplugin::Inventory, Operation::Observe) => "inventory.observe",
        _ => "unsupported",
    }
}

fn resource(grant: &Grant) -> &'static str {
    match grant.resource {
        Resource::AudioOutputs {} | Resource::AudioOutput { .. } => "Audio",
        Resource::HostHealth {} => "Health",
        Resource::HostComponents {} => "Inventory",
        Resource::RpmPackage { .. } => "Package",
    }
}

/// Compile the already validated, bounded native policy into scoped Cedar
/// permits. Currentness/revocation are context, never a new permission store.
pub fn compile(captured: &ScopedPolicy<'_>) -> Result<PolicySet, String> {
    if !captured.policy.valid() {
        return Err("invalid native System policy".into());
    }
    let principal = uid("Pet", captured.owner)?;
    let mut source = String::new();
    for grant in &captured.policy.grants {
        let act = uid("Action", action(grant.subplugin, grant.operation))?;
        let key = match &grant.resource {
            Resource::AudioOutput { key } => format!(
                "(!context.hasKey || context.key == {})",
                serde_json::to_string(key).unwrap()
            ),
            Resource::RpmPackage { name } => format!(
                "context.hasKey && context.key == {}",
                serde_json::to_string(name).unwrap()
            ),
            Resource::HostHealth {} | Resource::HostComponents {} => "!context.hasKey".into(),
            Resource::AudioOutputs {} => "true".into(),
        };
        let native_boundary = if grant.subplugin == Subplugin::Sound {
            if grant.operation == Operation::Observe {
                "(!context.hasKey || context.validAudioKey)"
            } else {
                "(context.hasKey && context.validAudioKey)"
            }
        } else {
            "true"
        };
        let target = uid("Resource", resource(grant))?;
        source.push_str(&format!("permit(principal == {principal}, action == {act}, resource == {target}) when {{context.enabled && context.current && !context.retired && ({key}) && {native_boundary}}};\n"));
    }
    source.parse().map_err(|e| format!("{e}"))
}

pub fn request(
    captured: &ScopedPolicy<'_>,
    scope: &Scope<'_>,
    query: &Query<'_>,
) -> Result<Request, String> {
    let target = match query.subplugin {
        Subplugin::Sound => "Audio",
        Subplugin::Health => "Health",
        Subplugin::Inventory if query.key.is_some() => "Package",
        Subplugin::Inventory => "Inventory",
    };
    let context = Context::from_json_value(
        json!({
            "enabled": captured.policy.enabled,
            "current": native_current(captured, scope),
            "retired": scope.retired,
            "hasKey": query.key.is_some(), "key": query.key.unwrap_or(""),
            "validAudioKey": query.key.is_some_and(pets_core::system_access::output_key),
        }),
        None,
    )
    .map_err(|e| e.to_string())?;
    Request::new(
        uid("Pet", scope.pet)?,
        uid("Action", action(query.subplugin, query.operation))?,
        uid("Resource", target)?,
        context,
        None,
    )
    .map_err(|e| e.to_string())
}

/// Cedar skips an individual policy on evaluation error. For this application
/// any diagnostic error must deny, even if another permit produced Allow.
pub fn strict_decision(policies: &PolicySet, request: &Request) -> bool {
    let response = Authorizer::new().is_authorized(request, policies, &Entities::empty());
    response.decision() == Decision::Allow && response.diagnostics().errors().next().is_none()
}

pub fn cedar(captured: &ScopedPolicy<'_>, scope: &Scope<'_>, query: &Query<'_>) -> bool {
    match (compile(captured), request(captured, scope, query)) {
        (Ok(policies), Ok(request)) => strict_decision(&policies, &request),
        _ => false,
    }
}
