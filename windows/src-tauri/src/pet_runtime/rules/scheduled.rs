//! Bounded preparation inside the EXISTING lease service. Authority and the
//! normal requested dispatcher own all durable budgets, execution and recovery.
use super::*;
use super::super::{admission::Evidence,authority::{Authority,Failure},model::{Error,Record,State},store::Store};
use std::{path::PathBuf,sync::{Arc,Mutex,OnceLock,atomic::{AtomicBool,Ordering}},time::{Duration,Instant}};
use tauri::{AppHandle,Manager};
use crate::{chat::Chat,pet_resources::{Coordinator,Failure as ResourceFailure,GoalRequest,Hold}};
use std::collections::BTreeMap;

type Observation=AutomaticObservation;
#[derive(Clone,Debug,PartialEq,Eq)]
struct WaitScope {
    decision: String,
    probe_scope: String,
    reserved_at: u64,
    deadline_at: u64,
}

impl WaitScope {
    fn new(grant: &RuleGrant, allocation: &RuleReservation) -> model::Result<Self> {
        Ok(Self {
            decision: grant.decision_id.clone(),
            probe_scope: ReadinessProbe::scope(&grant.policy, allocation)?,
            reserved_at: allocation.reserved_at,
            deadline_at: allocation.deadline_at.min(grant.policy.valid_until),
        })
    }

    fn remaining(&self, now: u64) -> model::Result<Duration> {
        if now < self.reserved_at {
            return Err(Error::ClockRollback);
        }
        let millis = self.deadline_at.checked_sub(now).filter(|left| *left > 0)
            .ok_or(Error::Conflict)?;
        Ok(Duration::from_millis(millis))
    }
}

struct ReadinessWait {
    scope: WaitScope,
    request: GoalRequest,
    enqueued: Instant,
    ready: bool,
}

#[derive(Default)]
struct Scan {
    after: Option<String>,
    last: Option<Instant>,
    notes: BTreeMap<String, Observation>,
    waits: BTreeMap<String, ReadinessWait>,
}

impl Scan {
    fn batch<'a>(&self, rules: &'a [Rule]) -> impl Iterator<Item = &'a Rule> {
        let start = self.after.as_ref().map_or(0, |after| {
            rules.partition_point(|rule| &rule.id <= after)
        });
        rules[start..].iter().chain(rules[..start].iter()).take(8)
    }

    fn cancel_wait(&mut self, rule: &str) {
        if let Some(wait) = self.waits.remove(rule) {
            wait.request.cancel();
        }
    }

    fn refresh_waits(&mut self, now: u64, runtime_available: bool) {
        self.waits.retain(|_, wait| {
            if runtime_available && wait.scope.remaining(now).is_ok() {
                if let Ok(ready) = wait.request.refresh_wait() {
                    wait.ready = ready;
                    return true;
                }
            }
            wait.request.cancel();
            false
        });
    }

    fn ready_rule<'a>(&self, rules: &'a [Rule]) -> Option<&'a Rule> {
        rules.iter().filter_map(|rule| {
            self.waits.get(&rule.id).filter(|wait| wait.ready).map(|wait| (rule, wait.enqueued))
        }).min_by_key(|(_, enqueued)| *enqueued).map(|(rule, _)| rule)
    }

    fn visit(&mut self, id: &str, prepared: usize) -> bool {
        if prepared >= 2 {
            return false;
        }
        // Unvisited rules must stay ahead of the next scan cursor when the
        // trial limit is reached before the end of the batch.
        self.after = Some(id.to_owned());
        true
    }
}
fn scan()->&'static Mutex<Scan>{static S:OnceLock<Mutex<Scan>>=OnceLock::new();S.get_or_init(||Mutex::new(Scan::default()))}

pub(super) fn cancel_wait(rule: &str) {
    if let Ok(mut scan) = scan().lock() {
        scan.cancel_wait(rule);
    }
}

pub(super) fn cancel_decision_wait(rule: &str, decision: &str) {
    if let Ok(mut scan) = scan().lock() {
        if scan.waits.get(rule).is_some_and(|wait| wait.scope.decision == decision) {
            scan.cancel_wait(rule);
        }
    }
}

pub(in crate::pet_runtime) fn housekeep(runtime_available: bool) {
    if let Ok(mut scan) = scan().try_lock() {
        scan.refresh_waits(crate::assistant_memory::now(), runtime_available);
    }
}

fn probe_resource_failure(error: ResourceFailure) -> Error {
    match error {
        ResourceFailure::Busy => Error::Busy,
        ResourceFailure::Unavailable => Error::StorageUnavailable,
        _ => Error::Conflict,
    }
}

fn claim_probe_hold(
    scan: &Mutex<Scan>, coordinator: &Arc<Coordinator>, grant: &RuleGrant,
    allocation: &RuleReservation, now: u64,
) -> model::Result<Arc<Hold>> {
    let scope = WaitScope::new(grant, allocation)?;
    let rule = &grant.policy.rule.id;
    let remaining = scope.remaining(now)?;
    let original = {
        let mut scan = scan.lock().map_err(|_| Error::StorageUnavailable)?;
        if scan.waits.get(rule).is_some_and(|wait| wait.scope != scope) {
            scan.cancel_wait(rule);
        }
        scan.waits.get(rule).map(|wait| wait.request.clone())
    };
    let request = match original {
        Some(request) => request,
        None => {
            let until = Instant::now().checked_add(remaining).ok_or(Error::Conflict)?;
            coordinator.request_goal(
                &grant.policy.rule.owner.provider, Arc::default(), until,
            ).map_err(probe_resource_failure)?
        }
    };
    let mut scan = scan.lock().map_err(|_| Error::StorageUnavailable)?;
    let result = request.poll();
    if matches!(result, Err(ResourceFailure::Busy)) {
        if !scan.waits.contains_key(rule) && scan.waits.len() >= 64 {
            request.cancel();
            return Err(Error::LimitReached);
        }
        scan.waits.entry(rule.clone()).or_insert_with(|| ReadinessWait {
            scope, request, enqueued: Instant::now(), ready: false,
        }).ready = false;
    } else {
        // Transfer an acquired hold to the probe without cancelling it.
        scan.waits.remove(rule);
    }
    result.map_err(probe_resource_failure)
}

pub(crate)fn observation(id:&str)->Option<Observation>{scan().lock().ok()?.notes.get(id).cloned()}
fn note(id:&str,phase:&str,error:Option<Error>){if let Ok(mut s)=scan().lock(){if s.notes.len()<64||s.notes.contains_key(id){s.notes.insert(id.into(),Observation{observed_at:crate::assistant_memory::now(),phase:phase.into(),reason:error.map(|e|format!("{e:?}"))});}}}
static ACTIVE:AtomicBool=AtomicBool::new(false);
struct Running;impl Drop for Running{fn drop(&mut self){ACTIVE.store(false,Ordering::Release);}}

pub(in crate::pet_runtime) fn due<'a>(g:&'a RuleGrant,prior:&[RuleReservation],future_after:u64,store:&Store,now:u64)->model::Result<ScheduleSelection<'a>>{
 let selection=g.schedule_selection(prior,future_after,now)?;
 if let ScheduleSelection::Occurrence(_,Some(r))=&selection {
  if r.calendar_read.as_ref().is_some_and(|read|!matches!(&read.outcome,Some(CalendarReadOutcome::Captured{..})))
   ||r.readiness.iter().any(|p|p.finished_at.is_none()) {return Err(Error::Conflict);}
  if let Some(saved)=&r.admission {
   let goal=store.read(&saved.goal_id,&g.policy.rule.owner.pet_id)?;
   if !goal.admissions.is_empty(){return Ok(ScheduleSelection::Idle);}
  }
 }
 Ok(selection)
}
fn policy_current(app:&AppHandle,p:&RulePolicy)->bool{crate::pet_data::bootstrap::write_allowed().is_ok()&&authority_api::current(app,p)}
fn evidence(app:&AppHandle,g:&Record,hold:Option<&Hold>)->model::Result<Evidence>{super::super::admission_review::evidence(app,g,crate::assistant_memory::now(),hold)?.map_err(|_|Error::Conflict)}

/// Same bounded metadata executor for pre-admission and an already queued rule
/// child. Its native hold remains owned until cancelled IO has actually ended.
async fn inspect(app:&AppHandle,goal:&Record,parent:&RuleGrant,r:&RuleReservation,hold:Arc<Hold>,root:&std::path::Path,authority:&std::path::Path)->model::Result<()>{
 let a=Authority::existing(authority).map_err(Failure::control_error)?;let p=&parent.policy;
 let projection=crate::pet_capabilities::native_projection(app,Some(&hold)).map_err(|_|Error::StorageUnavailable)?;
 let config=projection.configuration.as_ref().ok_or(Error::StorageUnavailable)?;
 if !projection.preferences_ready||!policy_current(app,p){return Err(Error::Conflict);}
 let captured=hold.captured();let server=if let Some(c)=&captured{crate::local_chat::server_for_capture(c).map_err(|_|Error::Conflict)?}else{super::super::memory_review::server_for_owner(&p.rule.owner,config,&projection.settings,&p.model).map_err(|_|Error::Conflict)?};
 if super::super::memory_review::destination_for(&p.rule.owner,&server,&p.model).map_err(|_|Error::Conflict)?!=p.destination{return Err(Error::Conflict);}
 let owned=a.begin_owned_rule_probe(&parent.decision_id,&r.occurrence_id,crate::assistant_memory::now(),||hold.current()&&policy_current(app,p)).map_err(Failure::control_error)?;let probe=owned.probe();
 let store=Store::existing_verified(root,authority)?.ok_or(Error::NotFound)?;
 let until=Instant::now()+Duration::from_millis(probe.expires_at.saturating_sub(crate::assistant_memory::now()).min(6000));
 let result=super::super::readiness_api::inspect_captured(&server,&p.model,captured.as_deref(),||{
  if !owned.current(&a)||!hold.current()||Instant::now()>=until||!policy_current(app,p){return Err(Error::Conflict);}
  a.rule_probe_current(&parent.decision_id,&r.occurrence_id,probe,crate::assistant_memory::now()).map_err(Failure::control_error)?;
  let same=store.read_control(&goal.id,&goal.spec.owner.pet_id)?;if same.revision!=goal.revision||same.spec!=goal.spec{return Err(Error::Conflict);}Ok(())
 }).await;
 let observed=result.is_ok()&&evidence(app,goal,Some(&hold)).is_ok_and(|e|e.rule_binding(p));
 a.finish_rule_probe(&parent.decision_id,&r.occurrence_id,probe,observed,crate::assistant_memory::now()).map_err(Failure::control_error)?;
 if !observed{return Err(result.err().unwrap_or(Error::Conflict));}Ok(())
}

pub(in crate::pet_runtime)async fn inspect_admitted(app:&AppHandle,goal:&Record,hold:Arc<Hold>)->model::Result<()>{
 let root=crate::settings::config_dir().join("pet-runtime-v1");let authority=super::super::admission_review::authority_root();let a=Authority::existing(&authority).map_err(Failure::control_error)?;
 a.verify_queued(goal,crate::assistant_memory::now()).map_err(Failure::control_error)?;
 let reference=goal.admissions.last().and_then(|r|r.spec.rule_occurrence.as_ref()).ok_or(Error::Conflict)?;let parent=a.rule_grant(&reference.rule_decision_id).map_err(Failure::control_error)?;let r=parent.reservations.iter().find(|r|r.occurrence_id==reference.occurrence_id).ok_or(Error::Conflict)?;
 inspect(app,goal,&parent,r,hold,&root,&authority).await
}

async fn prepare(app:&AppHandle,root:&std::path::Path,authority:&std::path::Path,parent:RuleGrant,index:usize)->model::Result<()>{
 let p=&parent.policy;if !policy_current(app,p){cancel_wait(&p.rule.id);return Err(Error::Conflict);}let store=Store::ensure_native(root)?;let a=Authority::existing(authority).map_err(Failure::control_error)?;let main=app.state::<Chat>();
 let contexts=crate::settings::config_dir().join("pet-runtime-contexts-v1");
 let goal=if p.selected_data(){
  let owner=app.clone();let task_root=root.to_owned();let context_root=contexts.clone();let authority_root=authority.to_owned();let decision=parent.decision_id.clone();let main=main.inner().clone();
  let prepared=tauri::async_runtime::spawn_blocking(move||{
   let store=Store::ensure_native(&task_root)?;let a=Arc::new(Authority::existing(&authority_root).map_err(Failure::control_error)?);
   super::calendar_materialization::prepare_at(&store,a,&context_root,&main,&decision,index,Arc::new(crate::assistant_memory::now),Arc::new(move|p|policy_current(&owner,p)))
  }).await.map_err(|_|Error::StorageUnavailable)??;
  store.read(&prepared.goal_id,&p.rule.owner.pet_id)?
 }else{occurrences::prepare_draft(&store,&contexts,&main,&parent,index,&crate::assistant_memory::now,||policy_current(app,p))?};
 if !goal.admissions.is_empty(){cancel_wait(&p.rule.id);return Ok(());}if goal.state!=State::Draft{cancel_wait(&p.rule.id);return Err(Error::Conflict);}
 let allocation=if p.selected_data(){a.rule_grant(&parent.decision_id).map_err(Failure::control_error)?.reservations.into_iter().find(|r|Some(&r.occurrence_id)==p.occurrence_id(index).as_ref()).ok_or(Error::Conflict)?}else{a.reserve_rule_occurrence(&parent.decision_id,&p.hash()?,index,crate::assistant_memory::now(),||policy_current(app,p)).map_err(Failure::control_error)?};
 if allocation.readiness.iter().any(|p|p.finished_at.is_none()){cancel_wait(&p.rule.id);return Err(Error::Conflict);}
 if !evidence(app,&goal,None).is_ok_and(|e|e.rule_binding(p)){
  if allocation.readiness.len()>=3{cancel_wait(&p.rule.id);return Err(Error::LimitReached);}if allocation.readiness.last().filter(|p|p.observed==Some(false)).and_then(|p|p.finished_at).is_some_and(|at|crate::assistant_memory::now()<at.saturating_add(30000)){return Err(Error::Busy);}
  let hold=claim_probe_hold(scan(),&main.runtime_resources(),&parent,&allocation,crate::assistant_memory::now())?;
  inspect(app,&goal,&parent,&allocation,hold,root,authority).await?;
 }else{cancel_wait(&p.rule.id);}
 occurrences::admit_at(&store,&a,&contexts,&main,&parent.decision_id,index,crate::assistant_memory::now,|p|policy_current(app,p),|g,_|evidence(app,g,None))?;Ok(())
}

/// Only the scan cursor and mechanical resource waits are retained here. At most one preparation is
/// in metadata IO and two admissions are attempted per scan; the normal common
/// dispatcher can execute independent goals concurrently. Stop never takes this
/// gate, and no model/authority work runs under its mutex.
pub(in crate::pet_runtime)fn tick(app:AppHandle,root:PathBuf,authority:PathBuf){
 {let Ok(mut s)=scan().try_lock()else{return;};if s.last.is_some_and(|at|at.elapsed()<Duration::from_secs(1)){return;}if ACTIVE.compare_exchange(false,true,Ordering::AcqRel,Ordering::Acquire).is_err(){return;}s.last=Some(Instant::now());}
 tauri::async_runtime::spawn(async move{
  let _running=Running;
  let Ok(mut rules)=saved_rules()else{housekeep(false);return;};rules.sort_by(|a,b|a.id.cmp(&b.id));
  let (priority, keys) = {
   let Ok(mut state)=scan().lock()else{return;};
   state.waits.retain(|id, wait| {
    if rules.binary_search_by(|rule| rule.id.cmp(id)).is_ok() { return true; }
    wait.request.cancel(); false
   });
   (state.ready_rule(&rules), state.batch(&rules).collect::<Vec<_>>())
  };
  if keys.is_empty(){return;}
  let Ok(a)=Authority::existing(&authority)else{housekeep(false);return;};
  let store=match Store::ensure_native(&root){
   Ok(store)=>store,
   Err(Error::Busy)=>return,
   Err(_)=>{housekeep(false);return;},
  };
  let mut prepared=0;
  for (position, rule) in priority.into_iter().chain(keys).enumerate(){
   // A ready wait can use one preparation. It does not move the ordinary cursor.
   if position >= usize::from(priority.is_some()) {
    if !scan().lock().is_ok_and(|mut scan|scan.visit(&rule.id,prepared)){break;}
    if priority.is_some_and(|first| first.id==rule.id) {continue;}
   }
   let decision=match a.rule_decision_for(&rule.owner.pet_id,&rule.id){Ok(Some(id))=>id,Ok(None)=>{cancel_wait(&rule.id);note(&rule.id,"notAuthorized",None);continue;},Err(e)=>{note(&rule.id,"authorityUnavailable",Some(e.control_error()));continue;}};let parent=match a.rule_grant(&decision){Ok(parent)=>parent,Err(failure)=>{
    if failure!=Failure::Busy{cancel_wait(&rule.id);}
    note(&rule.id,"reconciliationRequired",Some(failure.control_error()));continue;
   }};if parent.policy.rule!=*rule{cancel_wait(&rule.id);note(&rule.id,"definitionChanged",Some(Error::Conflict));continue;}
   if parent.phase==RulePhase::Active&&parent.policy.notification.is_some(){let owner=app.clone();let notice_root=root.clone();let notice_authority=authority.clone();let g=parent.clone();let _=tauri::async_runtime::spawn_blocking(move||super::notification::deliver(&owner,&notice_root,&notice_authority,&g)).await;}
   if parent.policy.dispatch.is_none(){cancel_wait(&rule.id);continue;}
   let Ok(bounds)=a.rule_execution_bounds(&decision)else{note(&rule.id,"lineageReconciliationRequired",Some(Error::Conflict));continue;};
   let index=match due(&parent,&bounds.prior,bounds.future_after,&store,crate::assistant_memory::now()){
    Ok(ScheduleSelection::Occurrence(index,_))=>index,
    Ok(ScheduleSelection::Idle)=>{cancel_wait(&rule.id);note(&rule.id,"noEligibleOccurrence",None);continue;},
    Ok(ScheduleSelection::Decision(_))=>{cancel_wait(&rule.id);note(&rule.id,"awaitingScheduleDecision",None);continue;},
    Err(e)=>{if e!=Error::Busy{cancel_wait(&rule.id);}note(&rule.id,"reconciliationRequired",Some(e));continue;},
   };
   prepared+=1;note(&rule.id,"preparing",None);
   match prepare(&app,&root,&authority,parent,index).await{Ok(())=>note(&rule.id,"admitted",None),Err(e)=>note(&rule.id,"blocked",Some(e))}
  }
 });
}


#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    pub(super) fn rule(id: &str) -> Rule {
        let rule = serde_json::from_value(json!({
            "id": id, "revision": 1, "state": "draft", "createdAt": 1, "updatedAt": 1,
            "owner": {"petId": "ai_ollama", "provider": "ollama", "adapter": "ollama"},
            "definition": {
                "name": "Fixture", "intent": "Prepare one finite response", "criteria": ["Read result"],
                "schedule": {"kind": "daily", "firstDate": "2026-10-24", "days": 1,
                    "localTime": "01:30", "timeZone": "Europe/Lisbon", "weekdays": [1,2,3,4,5,6,7],
                    "overlap": "earlier", "gap": "decision"},
                "missed": "coalesce", "graceSeconds": 300, "dataScope": "none",
                "limits": {"maxOccurrences": 1, "maxModelCalls": 1, "maxToolCalls": 0,
                    "maxOutputBytes": 4096, "occurrenceOutputBytes": 4096, "occurrenceTimeoutSeconds": 900}
            }
        })).unwrap();
        assert!(super::super::valid_rule(&rule));
        rule
    }

    #[test]
    fn rule_scan_resumes_at_first_unvisited_rule_after_preparation_limit() {
        let rules: Vec<_> = (0..16).map(|id| rule(&format!("rule-{id:064x}"))).collect();
        let mut scan = Scan::default();
        for first in (0..16).step_by(2) {
            let batch: Vec<_> = scan.batch(&rules).collect();
            assert_eq!(batch[0].id, rules[first].id);
            assert!(scan.visit(&batch[0].id, 0));
            assert!(scan.visit(&batch[1].id, 1));
            assert!(!scan.visit(&batch[2].id, 2));
            assert_eq!(scan.after.as_deref(), Some(rules[first + 1].id.as_str()));
        }
        assert_eq!(scan.batch(&rules).next().unwrap().id, rules[0].id);
    }
}

#[cfg(test)]
pub(in crate::pet_runtime) mod readiness_wait_tests {
    use super::*;
    use crate::pet_runtime::admission::Payment;
    use crate::pet_runtime::admission_tests::Fixture;
    use crate::pet_runtime::authority_tests::root;
    use crate::pet_runtime::store::nonce;

    #[derive(Default)]
    pub(in crate::pet_runtime) struct ProbeWait(Mutex<Scan>);

    impl ProbeWait {
        pub(in crate::pet_runtime) fn poll(&self, coordinator: &Arc<Coordinator>, grant: &RuleGrant,
            reservation: &RuleReservation, now: u64) -> model::Result<Arc<Hold>> {
            claim_probe_hold(&self.0, coordinator, grant, reservation, now)
        }
    }

    pub(in crate::pet_runtime) fn occurrence_for_server(authority: &Authority,
        server: &crate::local_chat::Server, now: u64) -> (RuleGrant, RuleReservation) {
        let mut rule = tests::rule(&format!("rule-{}", "a".repeat(64)));
        let minute = chrono::DateTime::from_timestamp_millis(now as i64).unwrap();
        rule.definition.schedule.first_date = minute.format("%Y-%m-%d").to_string();
        rule.definition.schedule.local_time = minute.format("%H:%M").to_string();
        rule.definition.schedule.time_zone = "UTC".into();
        let destination = crate::pet_runtime::memory_review::destination_for(
            &rule.owner, server, "fixture-free",
        ).unwrap();
        issue_occurrence(authority, rule, destination, "a".repeat(64))
    }

    fn signed_occurrence() -> (Fixture, Authority, RuleGrant, RuleReservation) {
        let fixture = Fixture::new();
        let authority = Authority::ensure(&root(&fixture)).unwrap();
        let rule = tests::rule(&format!("rule-{}", "a".repeat(64)));
        let destination = crate::pet_memory::context_model::Destination::Server {
            provider: "ollama".into(),
            endpoint: "http://127.0.0.1:11434/v1/chat/completions".into(),
            model: "fixture-free".into(),
        };
        let (grant, reservation) = issue_occurrence(&authority, rule, destination, "b".repeat(64));
        (fixture, authority, grant, reservation)
    }

    fn issue_occurrence(authority: &Authority, rule: Rule,
        destination: crate::pet_memory::context_model::Destination, policy_revision: String,
    ) -> (RuleGrant, RuleReservation) {
        let schedule = {
            let _guard = crate::pet_calendar::TEST_SERIAL.lock().unwrap();
            crate::pet_calendar::schedule::resolve(&rule.definition.schedule, || true).unwrap()
        };
        let at = schedule.slots[0].at.unwrap();
        let policy = RulePolicy {
            project_progress_data: None,
            project_data: None,
            calendar_priority_count: None,
            notification: None,
            calendar_data: None,
            dispatch: Some(DispatchPolicy::bounded()),
            schema_version: 2,
            scope: RuleScope::BoundedAutomaticRuleRecurrenceWithoutSelectedData,
            rule,
            payment: Payment::LocalOnly,
            destination,
            model: "fixture-free".into(),
            engine_binding: None,
            policy_revision,
            descriptor_semantics: "c".repeat(64),
            schedule,
            prepared_at: at - 60_000,
            valid_until: at + 900_000,
        };
        let grant = RuleGrant {
            schema_version: 3,
            kind: RuleKind::RuleRecurrence,
            decision_id: nonce().unwrap(),
            revision: nonce().unwrap(),
            approved_at: policy.prepared_at,
            updated_at: policy.prepared_at,
            policy,
            phase: RulePhase::Active,
            revoked_at: None,
            reservations: vec![],
            revision_authority: None,
            succession: None,
            intent_retirements: vec![],
        };
        authority.issue_rule(&grant, grant.approved_at, || true).unwrap();
        let reservation = authority.reserve_rule_occurrence(
            &grant.decision_id, &grant.policy.hash().unwrap(), 0, at, || true,
        ).unwrap();
        (grant, reservation)
    }

    #[test]
    fn signed_routine_waits_across_scans_without_a_slot_or_a_second_reservation() {
        let (fixture, authority, grant, reservation) = signed_occurrence();
        let now = reservation.reserved_at;
        let signed_path = root(&fixture).join(format!("{}.json", grant.decision_id));
        let original = std::fs::read(&signed_path).unwrap();
        let coordinator = Arc::new(Coordinator::default());
        let manual = coordinator.acquire("ollama", Arc::default(), None).unwrap();
        let scan = Mutex::new(Scan::default());
        let rule = &grant.policy.rule;

        for time in now..now + 5 {
            assert!(matches!(claim_probe_hold(&scan, &coordinator, &grant, &reservation, time), Err(Error::Busy)));
            scan.lock().unwrap().refresh_waits(time, true);
            assert!(scan.lock().unwrap().ready_rule(std::slice::from_ref(rule)).is_none());
        }
        let enqueued = scan.lock().unwrap().waits[&rule.id].enqueued;
        // Hold the original position beyond the coordinator's two-second
        // passive freshness limit, with no scheduler claim in this interval.
        for heartbeat in 1..=5 {
            std::thread::sleep(Duration::from_millis(450));
            let mut state = scan.lock().unwrap();
            state.refresh_waits(now + 450 * heartbeat, true);
            assert_eq!(state.waits[&rule.id].enqueued, enqueued);
        }
        drop(manual);
        for count in 1..=3 {
            drop(coordinator.acquire("ollama", Arc::default(), None).unwrap());
            assert_eq!(
                scan.lock().unwrap().waits[&rule.id].request.waiting_info().unwrap().interactive_bypasses,
                count,
            );
        }
        assert!(coordinator.acquire("ollama", Arc::default(), None).is_err());
        let ready_at = now + 2250;
        {
            let mut scan = scan.lock().unwrap();
            scan.refresh_waits(ready_at, true);
            assert_eq!(scan.ready_rule(std::slice::from_ref(rule)), Some(rule));
            assert_eq!(scan.waits[&rule.id].enqueued, enqueued);
            assert_eq!(scan.waits[&rule.id].scope.deadline_at, reservation.deadline_at);
        }
        assert!(coordinator.busy().unwrap().is_empty());
        assert_eq!(std::fs::read(&signed_path).unwrap(), original);
        let hold = claim_probe_hold(&scan, &coordinator, &grant, &reservation, ready_at).unwrap();
        assert!(hold.current());
        assert!(scan.lock().unwrap().waits.is_empty());
        let probe = authority.begin_owned_rule_probe(
            &grant.decision_id, &reservation.occurrence_id, ready_at, || hold.current(),
        ).unwrap();
        assert_eq!(probe.probe().expires_at, ready_at + 6_000);
        let current = authority.rule_grant(&grant.decision_id).unwrap();
        assert_eq!(current.reservations.len(), 1);
        assert!(current.reservations[0].admission.is_none());
        assert_eq!(current.reservations[0].deadline_at, reservation.deadline_at);
    }

    #[test]
    fn expired_rewound_or_suspended_routine_wait_never_claims_an_idle_resource() {
        for kind in ["deadline", "rollback", "suspended", "revoked"] {
            let (_fixture, authority, grant, reservation) = signed_occurrence();
            let start = reservation.reserved_at;
            let coordinator = Arc::new(Coordinator::default());
            let manual = coordinator.acquire("ollama", Arc::default(), None).unwrap();
            let scan = Mutex::new(Scan::default());
            assert!(matches!(claim_probe_hold(&scan, &coordinator, &grant, &reservation, start), Err(Error::Busy)));
            let rule = &grant.policy.rule;
            let retained = scan.lock().unwrap().waits[&rule.id].request.clone();
            drop(manual);
            let mut scan = scan.lock().unwrap();
            match kind {
                "deadline" => scan.refresh_waits(reservation.deadline_at, true),
                "rollback" => scan.refresh_waits(start - 1, true),
                "suspended" => scan.refresh_waits(start, false),
                _ => {
                    authority.revoke_rule(&rule.owner.pet_id, &rule.id, &grant.decision_id, start + 1).unwrap();
                    scan.cancel_wait(&rule.id);
                    assert!(authority.begin_owned_rule_probe(
                        &grant.decision_id, &reservation.occurrence_id, start + 2, || true,
                    ).is_err());
                }
            }
            assert!(scan.waits.is_empty(), "{kind}");
            assert!(retained.poll().is_err(), "{kind}");
            assert!(coordinator.acquire("ollama", Arc::default(), None).is_ok(), "{kind}");
        }
    }
}
