//! Value types and deterministic matching of the existing per-pet System policy.
//! These are data, never native caller identity, consent, or an execution permit.
//! The host retains profile ownership, capture/revocation and the pre-effect fence.
use serde::{Deserialize, Serialize};

#[cfg(test)]
#[path = "system_access_tests.rs"]
mod tests;

fn revision_key(value: &str) -> bool {
    value.len() == 32
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Subplugin {
    Sound,
    Health,
    Inventory,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Operation {
    Observe,
    Volume,
    Mute,
}
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum Resource {
    AudioOutputs {},
    AudioOutput { key: String },
    HostHealth {},
    HostComponents {},
    RpmPackage { name: String },
}
pub fn output_key(key: &str) -> bool {
    key.strip_prefix("audio-").is_some_and(|s| {
        s.len() == 16
            && s.bytes()
                .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
    })
}
pub const MAX_RPM_PACKAGES: usize = 8;
pub fn rpm_package_name(name: &str) -> bool {
    name.len() <= 96
        && name
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_alphanumeric)
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'+' | b'-'))
}
impl Resource {
    fn valid(&self) -> bool {
        match self {
            Self::AudioOutputs {} | Self::HostHealth {} | Self::HostComponents {} => true,
            Self::AudioOutput { key } => output_key(key),
            Self::RpmPackage { name } => rpm_package_name(name),
        }
    }
    fn contains(&self, key: &str) -> bool {
        output_key(key)
            && match self {
                Self::AudioOutputs {} => true,
                Self::AudioOutput { key: expected } => key == expected,
                _ => false,
            }
    }
}
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Grant {
    pub subplugin: Subplugin,
    pub operation: Operation,
    pub resource: Resource,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Policy {
    pub schema_version: u32,
    pub enabled: bool,
    pub revision: String,
    pub grants: Vec<Grant>,
}
pub fn grants_valid(grants: &[Grant]) -> bool {
    let mut unique = std::collections::BTreeSet::new();
    grants.len() <= 32
        && grants
            .iter()
            .filter(|g| matches!(g.resource, Resource::RpmPackage { .. }))
            .count()
            <= MAX_RPM_PACKAGES
        && grants.iter().all(|g| {
            g.resource.valid()
                && unique.insert(g)
                && matches!(
                    (&g.subplugin, &g.resource, g.operation),
                    (
                        Subplugin::Sound,
                        Resource::AudioOutputs {} | Resource::AudioOutput { .. },
                        _
                    ) | (
                        Subplugin::Health,
                        Resource::HostHealth {},
                        Operation::Observe
                    ) | (
                        Subplugin::Inventory,
                        Resource::HostComponents {} | Resource::RpmPackage { .. },
                        Operation::Observe
                    )
                )
                && (g.operation == Operation::Observe
                    || grants.iter().any(|r| {
                        r.subplugin == g.subplugin
                            && r.operation == Operation::Observe
                            && r.resource == g.resource
                    }))
        })
}
impl Policy {
    pub fn permits_inventory(&self) -> bool {
        self.permits_inventory_resource(None)
    }
    pub fn permits_inventory_resource(&self, package: Option<&str>) -> bool {
        self.enabled
            && self.valid()
            && self.grants.iter().any(|grant| {
                grant.subplugin == Subplugin::Inventory
                    && grant.operation == Operation::Observe
                    && match (&grant.resource, package) {
                        (Resource::HostComponents {}, None) => true,
                        (Resource::RpmPackage { name }, Some(package)) => name == package,
                        _ => false,
                    }
            })
    }
    pub fn permits_health(&self) -> bool {
        self.enabled
            && self.valid()
            && self.grants.iter().any(|g| {
                g.subplugin == Subplugin::Health
                    && g.operation == Operation::Observe
                    && matches!(g.resource, Resource::HostHealth {})
            })
    }
    pub fn valid(&self) -> bool {
        self.schema_version == 1 && revision_key(&self.revision) && grants_valid(&self.grants)
    }
    pub fn permits(&self, op: Operation, key: Option<&str>) -> bool {
        self.enabled
            && self.valid()
            && self.grants.iter().any(|g| {
                g.subplugin == Subplugin::Sound
                    && g.operation == op
                    && key.is_none_or(|key| g.resource.contains(key))
            })
    }
}
