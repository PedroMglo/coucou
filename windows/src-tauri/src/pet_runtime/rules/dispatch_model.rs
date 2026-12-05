//! Native-reviewed, fixed metadata allowance; never another model-call balance.
use super::*;
#[derive(Clone,Debug,PartialEq,Eq,Serialize,Deserialize)]#[serde(rename_all="camelCase",deny_unknown_fields)]
pub struct DispatchPolicy{pub schema_version:u32,pub max_metadata_probes:u8,pub metadata_timeout_millis:u32,pub retry_delay_millis:u32}
impl DispatchPolicy{
 pub(crate)fn bounded()->Self{Self{schema_version:1,max_metadata_probes:3,metadata_timeout_millis:6000,retry_delay_millis:30000}}
 pub(crate)fn valid(&self)->bool{self==&Self::bounded()}
}
#[derive(Clone,Debug,PartialEq,Eq,Serialize,Deserialize)]#[serde(rename_all="camelCase",deny_unknown_fields)]
pub struct ReadinessProbe{#[serde(default,skip_serializing_if="Option::is_none")]pub(in crate::pet_runtime) owner:Option<super::super::runtime_owner::Operation>,#[serde(default,skip_serializing_if="Option::is_none")]pub(in crate::pet_runtime) recovery:Option<ProbeRecovery>,pub id:String,pub scope_hash:String,pub prepared_at:u64,pub expires_at:u64,pub finished_at:Option<u64>,pub observed:Option<bool>}
impl ReadinessProbe{
 pub(crate)fn scope(p:&RulePolicy,r:&RuleReservation)->model::Result<String>{model::fingerprint(&("coucou-rule-metadata-probe-v1",p.hash()?,&r.occurrence_id,&p.destination,&p.model,&p.engine_binding,r.deadline_at))}
 pub(crate)fn valid(&self,g:&RuleGrant,r:&RuleReservation)->bool{
  let Some(policy)=&g.policy.dispatch else{return false;};
  self.owner.as_ref().is_none_or(|o|o.valid(&self.id,&self.scope_hash,self.prepared_at))&&self.recovery.as_ref().is_none_or(|r|r.valid(self)&&r.reconciled_at<=g.updated_at)&&model::token(&self.id)&&Self::scope(&g.policy,r).ok().as_ref()==Some(&self.scope_hash)&&self.prepared_at>=r.reserved_at&&self.prepared_at<self.expires_at&&self.expires_at==self.prepared_at.saturating_add(u64::from(policy.metadata_timeout_millis)).min(r.deadline_at)&&match(self.finished_at,self.observed){(None,None)=>true,(Some(at),Some(_))=>at>=self.prepared_at&&at<=g.updated_at,_=>false}
 }
}

#[derive(Clone,Serialize)]#[serde(rename_all="camelCase")]
pub struct AutomaticObservation{pub observed_at:u64,pub phase:String,pub reason:Option<String>}

#[derive(Clone,Copy,Debug,PartialEq,Eq,Serialize)]
#[serde(rename_all="camelCase")]
pub enum RuleScheduleDecisionKind {
    Late,
    MissingLocalTime,
    RepeatedLocalTime,
}

/// A read-only explanation of why automatic scheduling is waiting.
#[derive(Clone,Debug,PartialEq,Eq,Serialize)]
#[serde(rename_all="camelCase")]
pub struct RuleScheduleDecision {
    pub kind: RuleScheduleDecisionKind,
    pub slot_index: usize,
    pub deadline_at: Option<u64>,
}

#[cfg(target_os="linux")]
pub(in crate::pet_runtime) enum ScheduleSelection<'a> {
    Idle,
    Decision(RuleScheduleDecision),
    Occurrence(usize, Option<&'a RuleReservation>),
}

#[cfg(target_os="linux")]
impl RuleGrant {
    /// Select one due slot from the signed policy and the current allocation.
    /// Both the scheduler and status reader use this same read-only decision.
    pub(in crate::pet_runtime) fn schedule_selection(
        &self,
        prior: &[RuleReservation],
        future_after: u64,
        now: u64,
    ) -> model::Result<ScheduleSelection<'_>> {
        use crate::pet_calendar::schedule::Resolution;

        let policy = &self.policy;
        if self.phase != RulePhase::Active || policy.dispatch.is_none()
            || now < self.updated_at || now >= policy.valid_until
        {
            return Ok(ScheduleSelection::Idle);
        }
        let slots = &policy.schedule.slots;
        let Some(index) = slots.iter().rposition(|slot| slot.at.is_some_and(|at| at <= now)) else {
            return Ok(ScheduleSelection::Idle);
        };
        if let Some((slot_index, kind)) = slots[..=index].iter().enumerate().find_map(|(i, slot)| {
            match slot.resolution {
                Resolution::DecisionGap => Some((i, RuleScheduleDecisionKind::MissingLocalTime)),
                Resolution::DecisionOverlap => Some((i, RuleScheduleDecisionKind::RepeatedLocalTime)),
                _ => None,
            }
        }) {
            return Ok(ScheduleSelection::Decision(RuleScheduleDecision{kind,slot_index,deadline_at:None}));
        }

        let at = slots[index].at.ok_or(model::Error::Conflict)?;
        let id = policy.occurrence_id(index).ok_or(model::Error::Conflict)?;
        if at <= future_after || prior.iter().any(|r| r.occurrence_id == id) {
            return Ok(ScheduleSelection::Idle);
        }
        if let Some(reservation) = self.reservations.iter().find(|r| r.occurrence_id == id) {
            return Ok(if now < reservation.deadline_at {
                ScheduleSelection::Occurrence(index, Some(reservation))
            } else {
                ScheduleSelection::Idle
            });
        }

        let definition = &policy.rule.definition;
        let timeout = u64::from(definition.limits.occurrence_timeout_seconds) * 1000;
        if self.reservations.len() + prior.len() >= usize::from(definition.limits.max_occurrences)
            || now >= at.saturating_add(timeout)
        {
            return Ok(ScheduleSelection::Idle);
        }
        let grace = u64::from(definition.grace_seconds) * 1000;
        if definition.missed == Missed::Skip && now - at > grace {
            return Ok(ScheduleSelection::Idle);
        }
        if definition.missed == Missed::Decision {
            if let Some((slot_index, at)) = self.latest_unreserved_late_slot(prior, future_after, now) {
                return Ok(ScheduleSelection::Decision(RuleScheduleDecision {
                    kind: RuleScheduleDecisionKind::Late,
                    slot_index,
                    deadline_at: Some(at.saturating_add(timeout).min(policy.valid_until)),
                }));
            }
        }
        Ok(ScheduleSelection::Occurrence(index, None))
    }

    /// A revision only governs slots after its authenticated boundary.
    pub(in crate::pet_runtime) fn latest_unreserved_late_slot(
        &self,
        prior: &[RuleReservation],
        future_after: u64,
        now: u64,
    ) -> Option<(usize, u64)> {
        let policy = &self.policy;
        let grace = u64::from(policy.rule.definition.grace_seconds) * 1000;
        policy.schedule.slots.iter().enumerate().rev().find_map(|(index, slot)| {
            let at = slot.at.filter(|at| *at > future_after && *at <= now && now - *at > grace)?;
            let id = policy.occurrence_id(index)?;
            (!self.reservations.iter().chain(prior).any(|r| r.occurrence_id == id)).then_some((index, at))
        })
    }
}

#[derive(Clone,Debug,PartialEq,Eq,Serialize,Deserialize)]#[serde(rename_all="camelCase",deny_unknown_fields)]
pub(crate)struct ProbeRecovery{pub schema_version:u32,pub source_hash:String,pub native_decision_id:String,pub reconciled_at:u64,pub outcome:RecoveryOutcome}
#[derive(Clone,Copy,Debug,PartialEq,Eq,Serialize,Deserialize)]#[serde(rename_all="camelCase")]
pub(crate)enum RecoveryOutcome{NativeWorkerEndedWithoutObservation,OriginalCompletionAcknowledged}
impl ProbeRecovery{fn valid(&self,p:&ReadinessProbe)->bool{
 self.schema_version==1&&self.source_hash.len()==64&&super::super::authority::decode(&self.source_hash).is_some()&&model::token(&self.native_decision_id)&&p.owner.is_some()&&p.finished_at.is_some_and(|at|at<=self.reconciled_at)&&self.reconciled_at<=8_640_000_000_000_000&&match self.outcome{RecoveryOutcome::NativeWorkerEndedWithoutObservation=>p.observed==Some(false)&&p.finished_at==Some(self.reconciled_at),RecoveryOutcome::OriginalCompletionAcknowledged=>p.observed.is_some()}
}}
