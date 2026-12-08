//! Compare no-selected-data planning to native review and signed queue gates.
use super::*;
use crate::pet_config::{self, Configuration};
use crate::pet_runtime::{authority::Operation, planning::{Catalog, Limits}};

const CATALOGS: [(Catalog, &str, u8); 4] = [
    (Catalog::SpotifyTransportV1, "spotify", 3),
    (Catalog::PeerCorrespondenceV1, "correspondence", 1),
    (Catalog::PeerDelegationV1, "delegation", 1),
    (Catalog::PeerDelegationIterationV1, "iterative-delegation", 2),
];

fn configuration(music: bool) -> Configuration {
    let mut config = pet_config::defaults();
    for pet in ["ai_ollama", "agent_codex"] {
        config.pets.get_mut(pet).unwrap().permissions.get_or_insert_default().music = music;
    }
    config
}

fn limits(rounds: u8) -> (Budget, Limits) {
    let mut budget = budget();
    budget.payment = Payment::LocalOnly;
    budget.max_model_calls = u16::from(rounds);
    let limits = Limits { max_rounds: rounds, max_steps: 2, max_output_bytes: 4096, no_progress_limit: 1 };
    (budget, limits)
}

fn record_prepare_cases(draft: &Record, catalog: Catalog, label: &str, rounds: u8, cases: &mut Vec<Value>) {
    for name in ["bounded", "music-disabled", "existing-account", "tokens-capped", "cost-capped",
        "round-limit", "step-limit", "output-under-minimum", "output-over-budget", "no-progress-limit",
        "two-rounds", "additional-budget-call", "deadline", "expired-evidence"] {
        let (mut budget, mut limits) = limits(rounds);
        let config = configuration(name != "music-disabled");
        let mut now = NOW;
        match name {
            "existing-account" => budget.payment = Payment::ExistingAccount,
            "tokens-capped" => budget.max_tokens = Some(256),
            "cost-capped" => budget.max_cost_micros = Some(1),
            "round-limit" => limits.max_rounds = rounds + 1,
            "step-limit" => limits.max_steps = 3,
            "output-under-minimum" => limits.max_output_bytes = 2047,
            "output-over-budget" => limits.max_output_bytes = 4097,
            "no-progress-limit" => limits.no_progress_limit = rounds + 1,
            "two-rounds" => { limits.max_rounds = 2; budget.max_model_calls = 2; }
            "additional-budget-call" => budget.max_model_calls += 1,
            "deadline" => budget.deadline_at = NOW,
            "expired-evidence" => now += 15_000,
            _ => {},
        }
        let observed = evidence(draft, NOW);
        let mut goal = goal_facts(draft);
        let binding = draft.execution_context.as_ref().unwrap();
        goal["typedPlan"] = json!(plans::typed(draft));
        goal["copiedMessages"] = json!(binding.copied_messages);
        goal["selectedData"] = json!(binding.has_selected_data());
        goal["dedicated"] = json!(binding.mode == model::PreparationMode::Dedicated);
        let context = json!({
            "now": now, "goal": goal, "latest": evidence_facts(&observed), "budget": budget_facts(&budget),
            "musicPermission": config.permissions(&draft.spec.owner.pet_id).unwrap().music,
            "catalog": catalog, "limits": limits,
        });
        let native = Review::prepare_planning_catalog(draft, observed, budget, limits, &config,
            catalog, "cedar-prepare-planning".into(), store::nonce().unwrap(), now,
        ).is_ok();
        let expected = draft.spec.owner.local_engine() && match name {
            "bounded" => true,
            "music-disabled" => catalog != Catalog::SpotifyTransportV1,
            "two-rounds" => rounds >= 2,
            "additional-budget-call" => catalog != Catalog::PeerCorrespondenceV1,
            _ => false,
        };
        assert_eq!(native, expected, "{label}:{name}");
        cases.push(case("planningPrepare", &format!("{label}:{name}"), draft, draft, context, native));
    }
}

fn certify_and_check(fixture: &Fixture, authority: &Authority, draft: &Record, catalog: Catalog,
    label: &str, rounds: u8, cases: &mut Vec<Value>,
) {
    let (budget, limits) = limits(rounds);
    let prepare = || Review::prepare_planning_catalog(draft, evidence(draft, NOW), budget.clone(),
        limits.clone(), &configuration(true), catalog, "cedar-planning".into(), store::nonce().unwrap(), NOW,
    ).unwrap();
    for name in ["current", "changed-policy", "review-expired"] {
        let review = prepare();
        let now = if name == "review-expired" { review.expires_at } else { NOW + 1 };
        let policy = if name == "changed-policy" { "b" } else { "a" };
        let latest = Evidence::observe(draft, &descriptor(draft, now), policy.repeat(64), now, false, false).unwrap();
        let context = json!({
            "now": now, "goal": goal_facts(draft), "latest": evidence_facts(&latest),
            "review": evidence_facts(&review.evidence), "start": review.spec.approved_at,
            "end": review.expires_at, "revision": review.spec.source_revision,
            "sequence": review.spec.source_sequence, "plan": review.spec.proposal_hash,
        });
        let native = review.approve(draft, latest, now).is_ok();
        assert_eq!(native, name == "current", "{label}:{name}");
        cases.push(case("planningConfirm", &format!("{label}:{name}"), draft, draft, context, native));
    }

    let approved = prepare().approve(draft, evidence(draft, NOW + 1), NOW + 1).unwrap();
    let certified = authority.certify(&approved, draft, NOW + 2).unwrap();
    let queued = fixture.store().enqueue_certified(&certified, NOW + 3).unwrap().record;
    let spec = &queued.admissions[0].spec;
    let proof = queued.admissions[0].proof.as_ref().unwrap();
    assert_eq!(proof.operation, Operation::GoalPlanning);
    let now = NOW + 4;
    let mut wrong_operation = queued.clone();
    let wrong = wrong_operation.admissions[0].proof.as_mut().unwrap();
    wrong.operation = Operation::ConversationRespond;
    wrong.schema_version = 1;
    for (name, goal, expected) in [("original", &queued, true), ("other-consent-domain", &wrong_operation, false)] {
        assert_eq!(authority.verify_queued(goal, now).is_ok(), expected, "{label}:{name}");
        cases.push(claim_case(fixture, authority, goal, &format!("{label}:{name}"), now, &evidence(&queued, now), expected));
    }

    authority.revoke(spec, proof, NOW + 5).unwrap();
    let now = NOW + 6;
    assert_eq!(authority.verify_queued(&queued, now), Err(Failure::Revoked));
    cases.push(claim_case(fixture, authority, &queued, &format!("{label}:revoked"), now, &evidence(&queued, now), false));
}

#[test]
fn export_cedar_native_planning_cases() {
    let fixture = Fixture::new();
    let authority = Authority::ensure(&root(&fixture)).unwrap();
    let mut cases = Vec::new();
    for (catalog, label, rounds) in CATALOGS {
        let local = fixture.goal_named("ollama", &format!("planning-local-{label}"));
        record_prepare_cases(&local, catalog, label, rounds, &mut cases);
        certify_and_check(&fixture, &authority, &local, catalog, label, rounds, &mut cases);
    }
    let external = fixture.goal_named("codex", "planning-nonlocal-owner");
    for (catalog, label, rounds) in CATALOGS {
        record_prepare_cases(&external, catalog, label, rounds, &mut cases);
    }
    if let Some(path) = std::env::var_os("COUCOU_CEDAR_PLANNING_SNAPSHOT") {
        std::fs::write(path, serde_json::to_vec_pretty(&json!({"schema": 1, "cases": cases})).unwrap()).unwrap();
    }
}
