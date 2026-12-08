//! Evaluate fixtures exported by the native tests, entirely outside the app.
use crate::uid;
use cedar_policy::{Authorizer, Context, Decision, Entities, PolicySet, Request};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

const PREPARE: &str = r#"
    context.goal.state == "draft" &&
    context.goal.updated <= context.now &&
    (context.budget.payment == "existingAccount" ||
        (context.budget.payment == "localOnly" && context.goal.localEngine)) &&
    context.now < context.budget.deadline &&
    context.budget.deadline <= 8640000000000000 &&
    context.budget.deadline - context.now <= 86400000 &&
    1 <= context.budget.modelCalls && context.budget.modelCalls <= 64 &&
    0 <= context.budget.toolCalls && context.budget.toolCalls <= 128 &&
    1 <= context.budget.output && context.budget.output <= 16777216 &&
    (!context.budget.tokensCapped ||
        (1 <= context.budget.maxTokens && context.budget.maxTokens <= 10000000)) &&
    (!context.budget.costCapped ||
        (1 <= context.budget.maxCost && context.budget.maxCost <= 1000000000))
"#;

const CURRENT: &str = r#"
    context.latest.owner == context.goal.owner &&
    context.latest.context == context.goal.context &&
    context.latest.observed <= context.now && context.now < context.latest.expires &&
    context.now - context.latest.observed <= 15000
"#;

const METER: &str = r#"
    (!context.budget.tokensCapped || context.latest.tokens) &&
    (!context.budget.costCapped || context.latest.cost)
"#;

const CONFIRM: &str = r#"
    context.goal.state == "draft" &&
    context.start <= context.now && context.now < context.end &&
    context.goal.revision == context.revision && context.goal.sequence == context.sequence &&
    context.goal.plan == context.plan &&
    context.latest.owner == context.review.owner &&
    context.latest.context == context.review.context &&
    context.latest.model == context.review.model &&
    context.latest.policy == context.review.policy &&
    context.latest.semantics == context.review.semantics &&
    context.latest.engine == context.review.engine &&
    context.latest.tokens == context.review.tokens && context.latest.cost == context.review.cost
"#;

const CLAIM: &str = r#"
    context.goal.state == "queued" && context.goal.updated <= context.now &&
    context.start <= context.now && context.now < context.budget.deadline &&
    context.grant.phase == "issued" &&
    context.latest.owner == context.grant.owner && context.latest.model == context.grant.model &&
    context.latest.policy == context.grant.policy && context.latest.engine == context.grant.engine
"#;

const PLANNING: &str = r#"
    context.goal.localEngine && context.budget.payment == "localOnly" &&
    !context.budget.tokensCapped && !context.budget.costCapped &&
    1 <= context.limits.maxRounds && context.limits.maxRounds <= 8 &&
    context.limits.maxRounds <= context.budget.modelCalls &&
    1 <= context.limits.maxSteps && context.limits.maxSteps <= 8 &&
    context.limits.maxSteps <= context.budget.toolCalls &&
    2048 <= context.limits.maxOutputBytes && context.limits.maxOutputBytes <= 65536 &&
    context.limits.maxOutputBytes <= context.budget.output &&
    1 <= context.limits.noProgressLimit && context.limits.noProgressLimit <= context.limits.maxRounds &&
    (if context.catalog == "spotifyTransportV1" then context.musicPermission else
        !context.goal.typedPlan && context.goal.copiedMessages == 0 && !context.goal.selectedData &&
        (if context.catalog == "peerCorrespondenceV1" then
            context.limits.maxRounds == 1 && context.budget.modelCalls == 1
         else context.goal.dedicated &&
            ((context.catalog == "peerDelegationV1" && context.limits.maxRounds == 1) ||
             context.catalog == "peerDelegationIterationV1")))
"#;

const INVOKE_GRANT: &str = r#"
    context.phase == "issued" && context.operation == "conversationRespond" &&
    1 <= context.maxModelCalls
"#;

const RULE_WINDOW: &str = r#"
    context.parent.phase == "active" && context.parent.updated <= context.now &&
    context.now < context.parent.validUntil &&
    context.slot.at <= context.now && context.now < context.slot.deadline
"#;

const RULE_ADMIT: &str = r#"
    context.current && context.slot.at > context.parent.futureAfter && !context.slot.inherited &&
    (if context.existing then context.existingOccurrence == context.slot.id else
        context.latest.model == context.parent.model && context.latest.policy == context.parent.policy &&
        (context.slot.reserved ||
            (context.parent.committed < context.parent.capacity && context.now <= context.slot.graceUntil)))
"#;

const RULE_CLAIM: &str = r#"
    context.goal.state == "queued" && context.goal.updated <= context.now &&
    context.grant.phase == "issued" && context.grant.operation == "conversationRespond" &&
    context.grant.goal == context.goal.id && context.grant.admissionHash == context.goal.admissionHash &&
    context.slot.boundAdmissionHash == context.goal.admissionHash &&
    context.latest.model == context.parent.model && context.latest.policy == context.parent.policy
"#;

fn field<'a>(case: &'a Value, key: &str) -> Result<&'a str, String> {
    case[key]
        .as_str()
        .filter(|value| !value.is_empty())
        .ok_or_else(|| format!("invalid {key}"))
}

fn evaluate(case: &Value) -> Result<bool, String> {
    let action_name = field(case, "action")?;
    let condition = match action_name {
        "prepare" => format!("({PREPARE}) && ({CURRENT}) && ({METER})"),
        "planningPrepare" => format!("({PREPARE}) && ({CURRENT}) && ({METER}) && ({PLANNING})"),
        "confirm" | "planningConfirm" => format!("({CONFIRM}) && ({CURRENT})"),
        "claim" => format!("({CLAIM}) && ({CURRENT}) && ({METER}) && context.grant.operation == \"conversationRespond\""),
        "planningClaim" => format!("({CLAIM}) && ({CURRENT}) && ({METER}) && context.grant.operation == \"goalPlanning\" && context.proofOperation == \"goalPlanning\""),
        "invokeGrant" => INVOKE_GRANT.to_string(),
        "ruleAdmit" => format!("({RULE_WINDOW}) && ({RULE_ADMIT})"),
        "ruleClaim" => format!("({RULE_WINDOW}) && ({RULE_CLAIM})"),
        _ => return Err(format!("unknown admission action {action_name}")),
    };
    let action = uid("Action", action_name)?;
    let owner = uid("Pet", field(case, "owner")?)?;
    let goal_id = if matches!(action_name, "claim" | "planningClaim") {
        field(&case["context"]["grant"], "goal")?
    } else {
        field(case, "goal")?
    };
    let goal = uid("Goal", goal_id)?;
    let policies = format!(
        "permit(principal == {owner}, action == {action}, resource == {goal}) when {{ {condition} }};"
    )
    .parse::<PolicySet>()
    .map_err(|error| error.to_string())?;
    let request = Request::new(
        uid("Pet", field(case, "principal")?)?,
        action,
        uid("Goal", field(case, "resource")?)?,
        Context::from_json_value(case["context"].clone(), None)
            .map_err(|error| error.to_string())?,
        None,
    )
    .map_err(|error| error.to_string())?;
    let response = Authorizer::new().is_authorized(&request, &policies, &Entities::empty());
    if let Some(error) = response.diagnostics().errors().next() {
        return Err(error.to_string());
    }
    Ok(response.decision() == Decision::Allow)
}

pub fn compare(snapshots: &[Value]) -> Result<Value, String> {
    if snapshots.is_empty() {
        return Err("supply at least one native snapshot".into());
    }
    let mut names = BTreeSet::new();
    let mut counts = BTreeMap::<&str, [usize; 2]>::new();
    let mut mismatches = Vec::new();
    for snapshot in snapshots {
        let cases = snapshot["cases"]
            .as_array()
            .filter(|cases| !cases.is_empty())
            .ok_or("missing native cases")?;
        if snapshot["schema"].as_u64() != Some(1) {
            return Err("unsupported snapshot schema".into());
        }
        for case in cases {
            let name = field(case, "case")?;
            if !names.insert(name) {
                return Err(format!("duplicate native case {name}"));
            }
            let native = case["nativeAllowed"]
                .as_bool()
                .ok_or("missing native decision")?;
            let cedar = evaluate(case).map_err(|error| format!("{name}: {error}"))?;
            counts.entry(field(case, "action")?).or_default()[usize::from(native)] += 1;
            if cedar != native {
                mismatches
                    .push(json!({"case": name, "nativeAllowed": native, "cedarAllowed": cedar}));
            }
        }
    }
    let by_action: BTreeMap<_, _> = counts
        .into_iter()
        .map(|(action, [denied, allowed])| (action, json!({"denied": denied, "allowed": allowed})))
        .collect();
    Ok(json!({
        "schema": 1, "cedarVersion": "4.14.0",
        "comparisons": names.len(), "byAction": by_action, "mismatches": mismatches,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn invocation(principal: &str, resource: &str, phase: &str, operation: &str) -> Value {
        json!({
            "case": "finite-grant", "action": "invokeGrant",
            "principal": principal, "resource": resource, "owner": "owner", "goal": "goal",
            "context": {"phase": phase, "operation": operation, "maxModelCalls": 1},
            "nativeAllowed": true,
        })
    }

    #[test]
    fn exact_scope_and_live_operation_are_required_even_with_a_model_allowance() {
        for (principal, resource, phase, operation, expected) in [
            ("owner", "goal", "issued", "conversationRespond", true),
            ("recipient", "goal", "issued", "conversationRespond", false),
            ("owner", "other", "issued", "conversationRespond", false),
            ("owner", "goal", "revoked", "conversationRespond", false),
            ("owner", "goal", "issued", "goalDeterministic", false),
        ] {
            assert_eq!(
                evaluate(&invocation(principal, resource, phase, operation)).unwrap(),
                expected
            );
        }
    }

    #[test]
    fn a_mismatch_is_reported_and_an_evaluation_error_invalidates_the_comparison() {
        let mut case = invocation("other", "goal", "issued", "conversationRespond");
        let report = compare(&[json!({"schema": 1, "cases": [case]})]).unwrap();
        assert_eq!(report["mismatches"][0]["cedarAllowed"], false);

        case["principal"] = "owner".into();
        case["context"].as_object_mut().unwrap().remove("phase");
        assert!(compare(&[json!({"schema": 1, "cases": [case]})]).is_err());
    }
}
