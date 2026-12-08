use crate::assistant_memory::now;
use crate::pet_resources::{Failure as ResourceFailure, GoalRequest, Hold};
use crate::pet_runtime::{
    lease_controller::{memory_test_http_fixture_idle, Fence},
    planning::Start,
    readiness_api::inspect_captured,
    rules::{occurrences, scheduled::readiness_wait_tests::{occurrence_for_server, ProbeWait}},
};
use std::time::{Duration, Instant};
use super::*;

fn manual_goal(s: &Setup) -> Record {
    let store = current_store(s);
    let draft = s.f.goal_named("ollama", "mixed-manual");
    let draft = store.mutate(&draft.id, "ai_ollama", &draft.revision, "mixed-task".into(),
        Action::ProposeTask { description: "Manual request fixture".into() }, now(),
    ).unwrap().record;
    let draft = store.mutate(&draft.id, "ai_ollama", &draft.revision, "mixed-plan".into(),
        Action::ProposePlan {
            task_id: draft.tasks[0].id.clone(),
            steps: vec![StepInput {
                description: "Respond once".into(), postcondition: "Persist the response".into(),
                operation: None,
            }],
        }, now(),
    ).unwrap().record;
    let at = now();
    let budget = Budget {
        deadline_at: at + 60_000, max_model_calls: 1, max_tool_calls: 0, max_output_bytes: 4096,
        max_tokens: None, max_cost_micros: None, payment: Payment::LocalOnly,
    };
    let review = GoalReview::prepare(&draft, s.evidence(&draft, at), budget, "mixed-admission".into(),
        nonce().unwrap(), at,
    ).unwrap().with_execution_start(Some(Start::WhenAvailable)).unwrap();
    let approval = review.approve(&draft, s.evidence(&draft, at), at).unwrap();
    let certified = s.a.certify(&approval, &draft, at).unwrap();
    store.enqueue_certified(&certified, at).unwrap().record
}

fn request(s: &Setup, goal: &Record) -> GoalRequest {
    let at = now();
    s.a.verify_queued(goal, at).unwrap();
    let deadline = goal.admissions[0].spec.budget.deadline_at;
    s.main.runtime_resources().request_goal("ollama", Arc::default(),
        Instant::now() + Duration::from_millis(deadline.checked_sub(at).unwrap()),
    ).unwrap()
}

fn run_with_hold(s: &Setup, queued: &Record, server: &crate::local_chat::Server, hold: Arc<Hold>) -> Record {
    let at = now();
    let authority = s.f.path.join("authority");
    let contexts = s.f.path.join("contexts");
    let controller = Controller::new().unwrap();
    let request = format!("mixed-claim-{}", queued.admissions[0].spec.decision_id);
    let funded = queued.spec.received_from.is_some();
    let observe = |at| if funded { evidence(s, queued, server, at) } else { s.evidence(queued, at) };
    let fence: Fence = Arc::new(|_, _, _| Validity::Current);
    let pending = if funded {
        controller.prepare_requested_memory_fixture(queued, &authority, &contexts, &s.f.path.join("notes.json"),
            &s.main, &observe(at), request, at, fence, hold,
        )
    } else {
        controller.prepare_requested(queued, &authority, &contexts, &s.main, &observe(at), request, at, fence, hold)
    }.unwrap();
    let at = now();
    let store = Arc::new(current_store(s));
    let (leased, owner) = pending.claim(&store, &s.a, &observe(at), at).unwrap();
    assert_eq!(model::fingerprint(&leased.record.admissions[0].spec).unwrap(),
        model::fingerprint(&queued.admissions[0].spec).unwrap());
    let owner = Arc::new(owner.unwrap());
    let env = environment(s, server);
    let driver = Driver::new(owner.clone(), store.clone(), env.clone()).unwrap();
    assert_eq!(run(driver.run()).unwrap().phase, Phase::AwaitingVerification);
    assert_eq!(owner.workers(), 0);
    assert_eq!(env.drains.load(Ordering::Acquire), 1);
    let finished = store.read(&queued.id, "ai_ollama").unwrap();
    assert_eq!(finished.state, State::Paused);
    assert!(finished.completion.is_none());
    let grant = body(s, &finished);
    assert_eq!(grant["phase"], "closed");
    let attempts = grant["budgetUsage"]["attempts"].as_array().unwrap();
    assert_eq!(attempts.len(), 1);
    assert_eq!(attempts[0]["kind"], "model");
    assert_eq!(attempts[0]["phase"], "settled");
    finished
}

#[test]
fn interactive_work_bypasses_a_retained_rule_probe_then_original_finite_requests_finish_in_order() {
    let outcomes = ["Delegated response fixture", "Manual response fixture", "Scheduled response fixture"];
    let mut replies = vec![("application/json", metadata().to_string())];
    for outcome in &outcomes[..2] {
        replies.push(("application/json", metadata().to_string()));
        replies.push(("text/event-stream", stream(outcome, true)));
    }
    // The automatic occurrence must reuse its explicitly accounted probe.
    replies.push(("text/event-stream", stream(outcomes[2], true)));
    let (server, http) = memory_test_http_fixture_idle(replies, |_| {});
    let s = Setup::new();
    let (parent, delegated, delivery) = draft(&s, "ai_ollama", true);
    let delegated = queue(&s, &delegated, &delivery, &server);
    let manual = manual_goal(&s);
    let store = current_store(&s);
    let contexts = s.f.path.join("contexts");
    let (rule, reservation) = occurrence_for_server(&s.a, &server, now());
    let routine = occurrences::prepare_draft(&store, &contexts, &s.main, &rule, 0, &now, || true).unwrap();

    let coordinator = s.main.runtime_resources();
    let probe_wait = ProbeWait::default();
    let interactive = coordinator.acquire("ollama", Arc::default(), None).unwrap();
    assert!(matches!(probe_wait.poll(&coordinator, &rule, &reservation, now()), Err(model::Error::Busy)));
    let delegated_before = s.bytes(&delegated);
    let manual_before = s.bytes(&manual);
    let delegated_wait = request(&s, &delegated);
    let manual_wait = request(&s, &manual);
    assert_eq!(delegated_wait.waiting_info().unwrap().position, 2);
    assert_eq!(manual_wait.waiting_info().unwrap().position, 3);
    assert!(s.a.rule_grant(&rule.decision_id).unwrap().reservations[0].readiness.is_empty());
    drop(interactive);

    let bypass_limit = manual_wait.waiting_info().unwrap().max_interactive_bypasses;
    for _ in 0..bypass_limit {
        let short = coordinator.acquire("ollama", Arc::default(), None).unwrap();
        assert!(matches!(probe_wait.poll(&coordinator, &rule, &reservation, now()), Err(model::Error::Busy)));
        drop(short);
    }
    assert!(matches!(coordinator.acquire("ollama", Arc::default(), None), Err(ResourceFailure::Busy)));
    assert!(matches!(delegated_wait.poll(), Err(ResourceFailure::Busy)));
    assert!(matches!(manual_wait.poll(), Err(ResourceFailure::Busy)));
    assert_eq!(s.bytes(&delegated), delegated_before);
    assert_eq!(s.bytes(&manual), manual_before);

    let hold = probe_wait.poll(&coordinator, &rule, &reservation, now()).unwrap();
    let owned = s.a.begin_owned_rule_probe(&rule.decision_id, &reservation.occurrence_id, now(),
        || hold.current(),
    ).unwrap();
    run(inspect_captured(&server, &rule.policy.model, None, || {
        if !owned.current(&s.a) || !hold.current() { return Err(model::Error::Conflict); }
        s.a.rule_probe_current(&rule.decision_id, &reservation.occurrence_id, owned.probe(), now())
            .map_err(Failure::control_error)?;
        let current = store.read_control(&routine.id, "ai_ollama")?;
        if current.revision != routine.revision { return Err(model::Error::Conflict); }
        Ok(())
    })).unwrap();
    s.a.finish_rule_probe(&rule.decision_id, &reservation.occurrence_id, owned.probe(), true, now()).unwrap();
    drop(owned);
    drop(hold);

    let occurrence = occurrences::admit_at(&store, &s.a, &contexts, &s.main, &rule.decision_id,
        0, now, |_| true, |goal, at| Ok(s.evidence(goal, at)),
    ).unwrap();
    assert_eq!(occurrence.goal_id, routine.id);
    assert!(occurrence.queued && !occurrence.existing_admission);
    let routine = store.read(&routine.id, "ai_ollama").unwrap();
    let routine_wait = request(&s, &routine);
    assert_eq!(routine_wait.waiting_info().unwrap().position, 3);

    let delegated = run_with_hold(&s, &delegated, &server, delegated_wait.poll().unwrap());
    assert!(matches!(routine_wait.poll(), Err(ResourceFailure::Busy)));
    let manual = run_with_hold(&s, &manual, &server, manual_wait.poll().unwrap());
    let routine = run_with_hold(&s, &routine, &server, routine_wait.poll().unwrap());
    assert!(coordinator.busy().unwrap().is_empty());

    for (finished, expected) in [&delegated, &manual, &routine].into_iter().zip(outcomes) {
        let journal = fs::read_to_string(contexts.join(&finished.id).join("conversation.json")).unwrap();
        assert!(journal.contains(expected));
        assert!(outcomes.into_iter().filter(|output| *output != expected).all(|output| !journal.contains(output)));
    }
    let requests = http.join().unwrap();
    assert_eq!(requests.iter().map(|(path, _)| path.as_str()).collect::<Vec<_>>(),
        ["/api/show", "/api/show", "/api/chat", "/api/show", "/api/chat", "/api/chat"]);
    assert!(requests[2].1.to_string().contains(&delivery.envelope().text));
    assert!(!requests[4].1.to_string().contains(&delivery.envelope().text));
    assert!(!requests[5].1.to_string().contains(&delivery.envelope().text));
    let delegated_usage = reconcile(&s, &parent, &delivery);
    assert_eq!(delegated_usage.held.unwrap(), Allowance::default());
    assert_eq!(delegated_usage.consumed.unwrap().model_calls, 1);

    let saved = s.a.rule_grant(&rule.decision_id).unwrap();
    assert_eq!(saved.reservations.len(), 1);
    let saved = &saved.reservations[0];
    assert_eq!(saved.occurrence_id, reservation.occurrence_id);
    assert_eq!(saved.deadline_at, reservation.deadline_at);
    assert_eq!(saved.readiness.len(), 1);
    assert_eq!(saved.readiness[0].observed, Some(true));
    let original = s.bytes(&routine);
    let replay = occurrences::admit_at(&store, &s.a, &contexts, &s.main, &rule.decision_id,
        0, now, |_| true, |_, _| panic!("the original occurrence already has an admission"),
    ).unwrap();
    assert_eq!(replay.goal_id, routine.id);
    assert!(replay.existing_admission);
    assert_eq!(s.bytes(&routine), original);
}
