//! Test-only export of native decisions and synthetic inputs for the Cedar spike.
use super::super::{
    admission_tests::{budget, descriptor, evidence, review, Fixture},
    authority::{Authority, Failure, GrantEnvelope},
    authority_tests::{queued, root},
    plans, store,
};
use super::*;
use serde_json::{json, Value};

#[path = "admission_cedar_planning_tests.rs"]
mod planning_cases;

const OWNERS: [&str; 5] = [
    "codex",
    "copilot",
    "antigravity",
    "ollama",
    "integration_notion",
];
const NOW: u64 = 100_002;

fn evidence_facts(evidence: &Evidence) -> Value {
    json!({
        "owner": model::fingerprint(&evidence.owner).unwrap(),
        "context": model::fingerprint(&evidence.context).unwrap(),
        "model": evidence.model,
        "semantics": evidence.descriptor_semantics,
        "policy": evidence.policy_revision,
        "engine": model::fingerprint(&evidence.engine_binding).unwrap(),
        "observed": evidence.observed_at,
        "expires": evidence.expires_at,
        "tokens": evidence.tokens,
        "cost": evidence.cost,
    })
}

fn goal_facts(goal: &Record) -> Value {
    json!({
        "owner": model::fingerprint(&goal.spec.owner).unwrap(),
        "context": model::fingerprint(goal.execution_context.as_ref().unwrap()).unwrap(),
        "revision": goal.revision,
        "sequence": goal.sequence,
        "state": goal.state,
        "updated": goal.updated_at,
        "localEngine": goal.spec.owner.local_engine(),
        "plan": plans::fingerprint(goal).unwrap(),
    })
}

fn budget_facts(budget: &Budget) -> Value {
    json!({
        "deadline": budget.deadline_at, "modelCalls": budget.max_model_calls,
        "toolCalls": budget.max_tool_calls, "output": budget.max_output_bytes,
        "payment": budget.payment,
        "tokensCapped": budget.max_tokens.is_some(), "maxTokens": budget.max_tokens.unwrap_or(0),
        "costCapped": budget.max_cost_micros.is_some(), "maxCost": budget.max_cost_micros.unwrap_or(0),
    })
}

fn case(
    action: &str,
    name: &str,
    goal: &Record,
    bound: &Record,
    context: Value,
    allowed: bool,
) -> Value {
    json!({
        "case": format!("{}:{action}:{name}", bound.spec.owner.provider),
        "action": action,
        "principal": goal.spec.owner.pet_id,
        "resource": goal.id,
        "owner": bound.spec.owner.pet_id,
        "goal": bound.id,
        "context": context,
        "nativeAllowed": allowed,
    })
}

fn prepare_cases(draft: &Record, cases: &mut Vec<Value>) {
    for name in [
        "bounded",
        "no-model-calls",
        "runtime-only",
        "local-only",
        "deadline",
        "excess-output",
        "unknown-tokens",
        "known-tokens",
        "unknown-cost",
        "known-cost",
        "stale-evidence",
        "before-goal",
    ] {
        let mut budget = budget();
        let mut now = NOW;
        match name {
            "no-model-calls" => budget.max_model_calls = 0,
            "runtime-only" => budget.payment = Payment::RuntimeOnly,
            "local-only" => budget.payment = Payment::LocalOnly,
            "deadline" => budget.deadline_at = NOW,
            "excess-output" => budget.max_output_bytes = 16 * 1024 * 1024 + 1,
            "unknown-tokens" | "known-tokens" => budget.max_tokens = Some(15),
            "unknown-cost" | "known-cost" => budget.max_cost_micros = Some(15),
            "stale-evidence" => now += 15_000,
            "before-goal" => now = draft.updated_at - 1,
            _ => {}
        }
        let evidence = Evidence::observe(
            draft,
            &descriptor(draft, NOW),
            "a".repeat(64),
            NOW,
            name == "known-tokens",
            name == "known-cost",
        )
        .unwrap();
        let context = json!({
            "now": now, "goal": goal_facts(draft), "latest": evidence_facts(&evidence),
            "budget": budget_facts(&budget),
        });
        let result = Review::prepare(
            draft,
            evidence,
            budget,
            "prepare".into(),
            store::nonce().unwrap(),
            now,
        );
        let expected = matches!(name, "bounded" | "known-tokens" | "known-cost")
            || name == "local-only" && draft.spec.owner.local_engine();
        assert_eq!(result.is_ok(), expected, "{name}");
        cases.push(case("prepare", name, draft, draft, context, result.is_ok()));
    }
}

fn confirm_cases(fixture: &Fixture, draft: &Record, foreign: &Record, cases: &mut Vec<Value>) {
    for name in [
        "same",
        "fresh-epoch",
        "changed-model",
        "changed-policy",
        "changed-semantics",
        "changed-context",
        "changed-revision",
        "expired-review",
        "stale-evidence",
        "foreign-owner",
        "other-goal",
    ] {
        let editable = (name == "changed-revision").then(|| {
            fixture.goal_named(
                &draft.spec.owner.provider,
                &format!("editable-{}", draft.spec.owner.provider),
            )
        });
        let draft = editable.as_ref().unwrap_or(draft);
        let review = review(draft, "confirm", NOW);
        let other_goal = (name == "other-goal").then(|| {
            fixture.goal_named(
                &draft.spec.owner.provider,
                &format!("other-{}", draft.spec.owner.provider),
            )
        });
        let mut goal = other_goal
            .as_ref()
            .unwrap_or(if name == "foreign-owner" {
                foreign
            } else {
                draft
            })
            .clone();
        let mut now = NOW + 1;
        if name == "changed-context" {
            goal.execution_context.as_mut().unwrap().seed_hash = "c".repeat(64);
        }
        if name == "changed-revision" {
            goal = fixture
                .store()
                .mutate(
                    &draft.id,
                    &draft.spec.owner.pet_id,
                    &draft.revision,
                    "edit-task".into(),
                    model::Action::ProposeTask {
                        description: "New fixture task".into(),
                    },
                    now,
                )
                .unwrap()
                .record;
        }
        if name == "expired-review" {
            now = review.expires_at;
        }
        let mut descriptor = descriptor(&goal, now);
        match name {
            "fresh-epoch" => descriptor.revision = "fresh-observation-epoch".into(),
            "changed-model" => {
                descriptor.binding.model = Some("different-fixture".into());
                descriptor.capabilities[0].model_binding = descriptor.binding.model.clone();
            }
            "changed-semantics" => descriptor.capabilities[0].limits.max_calls = Some(2),
            _ => {}
        }
        let policy = if name == "changed-policy" { "b" } else { "a" };
        let latest =
            Evidence::observe(&goal, &descriptor, policy.repeat(64), now, false, false).unwrap();
        if name == "stale-evidence" {
            now = latest.expires_at;
        }
        let context = json!({
            "now": now, "goal": goal_facts(&goal), "latest": evidence_facts(&latest),
            "review": evidence_facts(&review.evidence),
            "start": review.spec.approved_at, "end": review.expires_at,
            "revision": review.spec.source_revision, "sequence": review.spec.source_sequence,
            "plan": review.spec.proposal_hash.as_ref().unwrap(),
        });
        let result = review.approve(&goal, latest, now);
        assert_eq!(
            result.is_ok(),
            matches!(name, "same" | "fresh-epoch"),
            "{name}"
        );
        cases.push(case("confirm", name, &goal, draft, context, result.is_ok()));
    }
}

fn claim_case(
    fixture: &Fixture,
    authority: &Authority,
    goal: &Record,
    name: &str,
    now: u64,
    latest: &Evidence,
    expected: bool,
) -> Value {
    let row = &goal.admissions[0];
    let grant: GrantEnvelope = serde_json::from_slice(
        &std::fs::read(root(fixture).join(format!("{}.json", row.spec.decision_id))).unwrap(),
    )
    .unwrap();
    let context = json!({
        "now": now, "goal": goal_facts(goal), "latest": evidence_facts(latest),
        "budget": budget_facts(&row.spec.budget), "start": row.spec.approved_at,
        "proofOperation": row.proof.as_ref().map(|proof| proof.operation),
        "grant": {
            "phase": grant.body.phase, "operation": grant.body.operation,
            "goal": grant.body.goal_id, "owner": model::fingerprint(&row.spec.owner).unwrap(),
            "model": row.spec.resolved_model, "policy": row.spec.policy_revision,
            "engine": model::fingerprint(&row.spec.engine_binding).unwrap(),
        },
    });
    let outcome = latest.for_claim(goal, now).is_ok() && authority.verify_queued(goal, now).is_ok();
    assert_eq!(outcome, expected, "{name}");
    let action = if row.spec.planning() { "planningClaim" } else { "claim" };
    case(action, name, goal, goal, context, outcome)
}

#[test]
fn export_cedar_native_admission_cases() {
    let fixture = Fixture::new();
    let codex = fixture.goal("codex");
    let copilot = fixture.goal("copilot");
    let mut cases = Vec::new();
    let authority = Authority::ensure(&root(&fixture)).unwrap();
    let mut signed = Vec::new();
    for provider in OWNERS {
        let draft = fixture.goal_named(provider, &format!("fixture-{provider}"));
        let queued = queued(&fixture, &draft, &authority);
        prepare_cases(&draft, &mut cases);
        let foreign = if provider == "copilot" {
            &codex
        } else {
            &copilot
        };
        confirm_cases(&fixture, &draft, foreign, &mut cases);
        let now = 100_009;
        cases.push(claim_case(
            &fixture,
            &authority,
            &queued,
            "issued",
            now,
            &evidence(&queued, now),
            true,
        ));
        let changed = Evidence::observe(
            &queued,
            &descriptor(&queued, now),
            "b".repeat(64),
            now,
            false,
            false,
        )
        .unwrap();
        cases.push(claim_case(
            &fixture,
            &authority,
            &queued,
            "changed-policy",
            now,
            &changed,
            false,
        ));
        cases.push(claim_case(
            &fixture,
            &authority,
            &queued,
            "expired-evidence",
            now + 15_000,
            &evidence(&queued, now),
            false,
        ));
        let deadline = queued.admissions[0].spec.budget.deadline_at;
        cases.push(claim_case(
            &fixture,
            &authority,
            &queued,
            "deadline",
            deadline,
            &evidence(&queued, deadline),
            false,
        ));
        signed.push(queued);
    }
    for (index, revoked) in signed.iter().enumerate() {
        let now = 100_020 + 2 * index as u64;
        let row = &revoked.admissions[0];
        authority
            .revoke(&row.spec, row.proof.as_ref().unwrap(), now)
            .unwrap();
        assert_eq!(
            authority.verify_queued(revoked, now + 1),
            Err(Failure::Revoked)
        );
        for (other, goal) in signed.iter().enumerate() {
            let name = format!("after-revoking-{}", revoked.spec.owner.provider);
            cases.push(claim_case(
                &fixture,
                &authority,
                goal,
                &name,
                now + 1,
                &evidence(goal, now + 1),
                other > index,
            ));
        }
    }
    if let Some(path) = std::env::var_os("COUCOU_CEDAR_ADMISSION_SNAPSHOT") {
        std::fs::write(
            path,
            serde_json::to_vec_pretty(&json!({"schema": 1, "cases": cases})).unwrap(),
        )
        .unwrap();
    }
}
