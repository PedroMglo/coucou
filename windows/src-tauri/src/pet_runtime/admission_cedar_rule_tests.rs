//! Export decisions from actual signed, unselected rule occurrences.
use super::*;
use crate::pet_runtime::{
    admission::Evidence,
    admission_tests::descriptor,
    authority::GrantEnvelope,
    model::{self, Record},
};
use serde_json::Value;

const MODEL: &str = "fixture-free";

struct Export {
    fixture: F,
    authority: Authority,
    store: Store,
    main: crate::chat::Chat,
    cases: Vec<Value>,
}

impl Export {
    fn new() -> Self {
        let fixture = F::new();
        let authority = fixture.authority();
        let path = fixture.path.join("goals");
        Store::ensure(&path).unwrap();
        let store = Store::existing_verified(&path, &fixture.root()).unwrap().unwrap();
        let main = crate::chat::Chat::persistent(fixture.path.join("manual.json"));
        Self { fixture, authority, store, main, cases: Vec::new() }
    }

    fn facts(&self, parent: &RuleGrant, index: usize, now: u64) -> Value {
        let policy = &parent.policy;
        let limits = &policy.rule.definition.limits;
        let at = policy.schedule.slots[index].at.unwrap();
        let id = policy.occurrence_id(index).unwrap();
        let held = parent.reservations.iter().find(|r| r.occurrence_id == id);
        let bounds = self.authority.rule_execution_bounds(&parent.decision_id).unwrap();
        json!({
            "now": now,
            "parent": {"phase": parent.phase, "updated": parent.updated_at, "validUntil": policy.valid_until,
                "model": policy.model, "policy": policy.policy_revision, "futureAfter": bounds.future_after,
                "committed": parent.reservations.len() + bounds.prior.len(), "capacity": limits.max_occurrences},
            "slot": {"id": id, "at": at, "deadline": at + u64::from(limits.occurrence_timeout_seconds) * 1000,
                "graceUntil": at + u64::from(policy.rule.definition.grace_seconds) * 1000,
                "inherited": bounds.prior.iter().any(|r| r.occurrence_id == id), "reserved": held.is_some(),
                "boundAdmissionHash": held.and_then(|r| r.admission.as_ref()).map(|r| r.spec_hash.as_str()).unwrap_or_default()},
        })
    }

    fn admit(&mut self, parent: &RuleGrant, index: usize, now: u64, name: &str, expected: bool) -> Option<occurrences::Admitted> {
        let parent = self.authority.rule_grant(&parent.decision_id).unwrap();
        let goal = model::id_for(&parent.policy.goal_spec(index).unwrap());
        let saved = self.store.read(&goal, "ai_ollama").ok();
        let previous = saved.as_ref().and_then(|g| g.admissions.last());
        let (model, policy) = observation(&parent.policy, name);
        let current = name != "changed-source";
        let mut context = self.facts(&parent, index, now);
        context["current"] = json!(current);
        context["existing"] = json!(previous.is_some());
        context["existingOccurrence"] = json!(previous.and_then(|r| r.spec.rule_occurrence.as_ref())
            .map(|r| r.occurrence_id.as_str()).unwrap_or_default());
        context["latest"] = json!({"model": model, "policy": policy});

        let outcome = occurrences::admit_at(&self.store, &self.authority, &self.fixture.path.join("contexts"),
            &self.main, &parent.decision_id, index, || now, |_| current,
            |g, n| Ok(observe(g, model, policy, n)),
        );
        assert_eq!(outcome.is_ok(), expected, "{name}: {:?}", outcome.as_ref().err());
        self.push("ruleAdmit", name, &goal, context, outcome.is_ok());
        outcome.ok()
    }

    fn claim(&mut self, queued: &Record, now: u64, name: &str, expected: bool) {
        let row = &queued.admissions[0];
        let reference = row.spec.rule_occurrence.as_ref().unwrap();
        let parent = self.authority.rule_grant(&reference.rule_decision_id).unwrap();
        let (model, policy) = observation(&parent.policy, name);
        let mut context = self.facts(&parent, reference.slot_index.into(), now);
        let grant: GrantEnvelope = serde_json::from_slice(
            &fs::read(self.fixture.root().join(format!("{}.json", row.spec.decision_id))).unwrap(),
        ).unwrap();
        let mut candidate = queued.clone();
        let spec = &mut candidate.admissions[0].spec;
        match name {
            "altered-budget" => spec.budget.max_output_bytes += 1,
            "altered-occurrence" => spec.rule_occurrence.as_mut().unwrap().occurrence_id = "f".repeat(64),
            _ => {},
        }
        context["latest"] = json!({"model": model, "policy": policy});
        context["goal"] = json!({"id": candidate.id, "state": candidate.state, "updated": candidate.updated_at,
            "admissionHash": model::fingerprint(spec).unwrap()});
        context["grant"] = json!({"phase": grant.body.phase, "operation": grant.body.operation,
            "goal": grant.body.goal_id, "admissionHash": grant.body.spec_hash});
        let authorized = self.authority.verify_queued(&candidate, now).is_ok();
        if matches!(name, "altered-budget" | "altered-occurrence" | "parent-revoked") {
            assert!(!authorized, "{name}");
        }
        let native = observe(queued, model, policy, now).for_claim(&candidate, now).is_ok() && authorized;
        assert_eq!(native, expected, "{name}");
        self.push("ruleClaim", name, &queued.id, context, native);
    }

    fn push(&mut self, action: &str, name: &str, goal: &str, context: Value, allowed: bool) {
        self.cases.push(json!({"case": format!("ollama:{action}:{name}"), "action": action,
            "principal": "ai_ollama", "owner": "ai_ollama", "goal": goal, "resource": goal,
            "context": context, "nativeAllowed": allowed}));
    }
}

fn observation<'a>(policy: &'a RulePolicy, name: &str) -> (&'static str, &'a str) {
    let model = if name.contains("wrong-model") { "different-fixture" } else { MODEL };
    let policy = if name == "wrong-policy" { "ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff" } else { &policy.policy_revision };
    (model, policy)
}

fn observe(g: &Record, model: &str, policy: &str, now: u64) -> Evidence {
    let mut d = descriptor(g, now);
    d.binding.model = Some(model.into());
    d.capabilities[0].model_binding = d.binding.model.clone();
    Evidence::observe(g, &d, policy.into(), now, false, false).unwrap()
}

#[test]
fn export_cedar_native_rule_occurrence_cases() {
    let mut export = Export::new();
    let rule = issue(&export.fixture, &export.authority);
    let at = export.fixture.at(0);
    let grace = u64::from(rule.policy.rule.definition.grace_seconds) * 1000;
    let deadline = at + u64::from(rule.policy.rule.definition.limits.occurrence_timeout_seconds) * 1000;
    for (name, now) in [("too-early", at - 1), ("missed-without-reservation", at + grace + 1),
        ("deadline", deadline), ("changed-source", at), ("wrong-model", at), ("wrong-policy", at)] {
        export.admit(&rule, 0, now, name, false);
    }
    assert!(export.authority.rule_grant(&rule.decision_id).unwrap().reservations.is_empty());
    let reserved = export.authority.reserve_rule_occurrence(&rule.decision_id,
        &rule.policy.hash().unwrap(), 0, at + grace, || true,
    ).unwrap();
    let queued_at = at + grace + 1;
    let first = export.admit(&rule, 0, queued_at, "original-reservation-after-grace", true).unwrap();
    assert!(!first.existing_admission);
    let goal = export.store.read(&first.goal_id, "ai_ollama").unwrap();
    let original = export.fixture.bytes(&rule);
    let retry = export.admit(&rule, 0, queued_at + 1, "idempotent-wrong-model", true).unwrap();
    assert!(retry.existing_admission);
    assert_eq!(first.goal_id, retry.goal_id);
    assert_eq!(export.fixture.bytes(&rule), original);
    assert_eq!(goal.admissions[0].spec.budget.deadline_at, reserved.deadline_at);

    for (name, now, allowed) in [("current", queued_at + 1, true), ("before-queue", queued_at - 1, false),
        ("deadline", deadline, false), ("wrong-model", queued_at + 1, false), ("wrong-policy", queued_at + 1, false),
        ("altered-budget", queued_at + 1, false), ("altered-occurrence", queued_at + 1, false)] {
        export.claim(&goal, now, name, allowed);
    }
    revoke(&export.fixture, &export.authority, &rule, queued_at + 2);
    export.claim(&goal, queued_at + 3, "parent-revoked", false);
    export.admit(&rule, 0, queued_at + 3, "parent-revoked", false);

    let source = prepare(&export.fixture, &export.authority, queued_at + 3);
    let successor = source.candidate(&nonce().unwrap(), queued_at + 3).unwrap();
    export.authority.succeed_rule(&source, &successor, queued_at + 4, || true).unwrap();
    export.admit(&successor, 0, queued_at + 5, "inherited-slot", false);
    let at = export.fixture.at(1);
    let next = export.admit(&successor, 1, at, "remaining-slot", true).unwrap();
    let next_goal = export.store.read(&next.goal_id, "ai_ollama").unwrap();
    export.claim(&next_goal, at + 1, "successor-current", true);
    export.admit(&successor, 2, export.fixture.at(2), "allocation-exhausted", false);

    if let Some(path) = std::env::var_os("COUCOU_CEDAR_RULE_SNAPSHOT") {
        fs::write(path, serde_json::to_vec_pretty(&json!({"schema": 1, "cases": export.cases})).unwrap()).unwrap();
    }
}
