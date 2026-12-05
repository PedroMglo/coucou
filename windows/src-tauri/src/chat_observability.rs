//! Observability projections of the chat library (fork-only).

use super::*;


// Integration snippet: append this impl to chat.rs after review. This file is
// not included by the live application or the portable compile-only crate.
impl Chat {
    /// One metadata-only lock for every pet. Does not identify/create a channel,
    /// clone message bodies, save the library, cancel a turn or switch a chat.
    pub(crate) fn observability_metadata(
        &self,
        bindings: &[crate::pet_observability::core::PetBinding],
        now: u64,
    ) -> crate::pet_observability::core::LibraryCapture {
        use crate::pet_observability::core::{Activity, Coverage, InventoryInput,
            LibraryCapture, OpenTarget, Origin, Ownership, SessionRow};

        fn title(messages: &[Value], records: &[RequestRecord]) -> String {
            let first = records.first();
            let message = messages.iter().find(|m| m["role"] == "user")
                .and_then(|m| m["content"].as_str());
            first.filter(|r| r.message_index == Some(0)).map(|r| r.query.as_str())
                .or(message).or_else(|| first.map(|r| r.query.as_str()))
                .unwrap_or("Nova conversa").lines().next().unwrap_or("Nova conversa")
                .chars().take(80).collect()
        }
        fn backend(owner: &str, cid: &str, session: &CliSession,
            tasks: &[crate::assistant_tasks::Task]) -> Option<String> {
            if matches!(owner, "codex" | "copilot") { return Some(owner.into()); }
            let names: std::collections::BTreeSet<_> = tasks.iter().filter(|t|
                t.provider == owner && t.conversation_id.as_deref() == Some(cid)
                && t.session_id.as_deref() == Some(session.id.as_str()) && t.valid())
                .map(|t| t.backend.as_str()).collect();
            (names.len() == 1).then(|| names.into_iter().next().unwrap().to_string())
        }

        let mut capture = LibraryCapture::default();
        let all = self.inner.lock();
        capture.ownership_complete = !self.disk_error && all.is_ok();
        for binding in bindings {
            let unavailable = if self.disk_error { Some("libraryUnreadable") }
                else if all.is_err() { Some("libraryUnavailable") }
                else { None };
            if let Some(reason) = unavailable {
                capture.inventories.insert(binding.pet_id.clone(),
                    InventoryInput::unavailable("mochiLibrary", reason));
                continue;
            }
            if !crate::assistant_memory::supported(&binding.owner) {
                capture.inventories.insert(binding.pet_id.clone(), InventoryInput {
                    scope: "mochiLibrary".into(), coverage: Coverage::NotSupported,
                    observed_at: None, reason: Some("noConversationLibrary".into()), rows: Vec::new() });
                continue;
            }
            let all = all.as_ref().unwrap();
            let current = all.pets.get(&binding.owner);
            let tasks = current.map(|c| c.tasks.as_slice()).unwrap_or(&[]);
            let mut rows = Vec::new();
            let mut add = |id: &str, updated: u64, messages: &[Value], records: &[RequestRecord],
                session: Option<&CliSession>, state: Activity, archived: bool| {
                if id.is_empty() { return; }
                let actual_backend = session.and_then(|s| backend(&binding.owner, id, s, tasks));
                if let Some(s) = session {
                    capture.ownership.push(Ownership { backend: actual_backend.clone(),
                        session_id: s.id.clone(), pet_id: Some(binding.pet_id.clone()),
                        owner: binding.owner.clone(), conversation_id: id.into() });
                }
                rows.push(SessionRow {
                    key: format!("mochi:{}:{}", binding.owner, id),
                    provider: actual_backend.unwrap_or_else(|| binding.provider.clone()),
                    pet_id: Some(binding.pet_id.clone()), origin: Origin::Mochi,
                    session_id: session.map(|s| s.id.clone()), conversation_id: Some(id.into()),
                    title: title(messages, records), cwd: session.map(|s| s.cwd.chars().take(4096).collect()),
                    // Existing library and task journal timestamps are ms.
                    state, archived: Some(archived), updated_at: (updated != 0).then_some(updated / 1000)
                        .filter(|value| *value <= 9_007_199_254_740_991),
                    observed_at: Some(now), open: Some(OpenTarget::Mochi { pet_id: binding.pet_id.clone(),
                        provider: binding.owner.clone(), conversation_id: id.into() }),
                });
            };
            if let Some(c) = current {
                let phase = c.tasks.last().filter(|t| c.observability_task_epoch == Some(c.epoch) && !t.terminal()
                    && t.provider == binding.owner && t.conversation_id.as_deref() == Some(c.id.as_str()))
                    .map(|t| t.phase.as_str());
                let state = if !c.busy() { Activity::Idle }
                    // Reservation also covers model selection/maintenance;
                    // it does not prove that any inference turn has begun.
                    else if c.active.is_none() { Activity::Reserved }
                    else { match phase {
                        Some("approval" | "question") => Activity::Waiting,
                        Some("thinking" | "working" | "searching" | "message") => Activity::Working,
                        _ => Activity::Busy,
                    }};
                add(&c.id, c.updated, &c.plain, &c.request_history, c.session.as_ref(), state, false);
            }
            for saved in all.archives.get(&binding.owner).into_iter().flatten() {
                // NotLoaded applies to the Mochi channel, not native runtime.
                add(&saved.id, saved.updated, &saved.messages, &saved.request_history,
                    saved.session.as_ref(), Activity::NotLoaded, true);
            }
            capture.inventories.insert(binding.pet_id.clone(), InventoryInput {
                scope: "mochiLibrary".into(), coverage: Coverage::Complete, observed_at: Some(now),
                reason: current.filter(|c| c.save_error.is_some()).map(|_| "memoryNotDurable".into()), rows });
        }
        // Retired/unconfigured library owners still protect their exact native
        // identity. They have no current pet route, so expose no open action.
        if !self.disk_error {
            if let Ok(all) = all.as_ref() {
                let owners: std::collections::BTreeSet<_> = all.pets.keys().chain(all.archives.keys()).collect();
                for owner in owners {
                    if bindings.iter().any(|binding| &binding.owner == owner) { continue; }
                    let tasks = all.pets.get(owner).map(|c| c.tasks.as_slice()).unwrap_or(&[]);
                    let mut add = |id: &str, session: Option<&CliSession>| {
                        if let Some(session) = session {
                            capture.ownership.push(Ownership { backend: backend(owner, id, session, tasks),
                                session_id: session.id.clone(), pet_id: None,
                                owner: owner.clone(), conversation_id: id.into() });
                        }
                    };
                    if let Some(c) = all.pets.get(owner) { add(&c.id, c.session.as_ref()); }
                    for c in all.archives.get(owner).into_iter().flatten() { add(&c.id, c.session.as_ref()); }
                }
            }
        }
        capture
    }
}

// Capture usage ownership before dispatch, without holding a lock across HTTP.
impl Chat {
    /// Capture before dispatch and retain the result for the entire public turn.
    /// Accounting may outlive Stop; it never discovers ownership again later.
    pub(crate) fn usage_capture_origin(
        &self,
        turn: &Turn,
    ) -> Option<crate::pet_observability::capture::Origin> {
        // This slice measures the Ollama routes only. Other providers remain
        // explicitly unavailable, rather than being assigned a misleading zero.
        if turn.provider != "ollama" || self.disk_error || turn.captured_inference().is_some_and(|c|c.adapter!="ollama") { return None; }
        let all = match self.inner.try_lock() {
            Ok(all) => all,
            Err(_) => {
                crate::pet_observability::capture::mark_untracked("ollama", &turn.provider,
                    crate::pet_observability::usage::LedgerError::Busy);
                return None;
            }
        };
        let Some(c) = all.pets.get(&turn.provider).filter(|c|
            c.epoch == turn.epoch && c.turn_cancel.as_ref()
                .is_some_and(|flag| Arc::ptr_eq(flag, &turn.cancel))
            && crate::assistant_memory::valid_id(&c.id)) else {
                crate::pet_observability::capture::mark_untracked("ollama", &turn.provider,
                    crate::pet_observability::usage::LedgerError::Conflict);
                return None;
            };
        // Deliberately no cancel-flag check: exact ownership is independent of
        // whether the admitted request has just been stopped. A retained Origin
        // remains immutable when another turn/window/conversation becomes live.
        Some(crate::pet_observability::capture::Origin {
            provider: "ollama".into(), owner: turn.provider.clone(), conversation: c.id.clone(),
        })
    }
}

impl Chat {
    /// Current app-owned admission/work only. No saved task or native process
    /// inventory is promoted into liveness, and native aliases require this turn.
    pub(crate) fn process_census_live_work(&self,bindings:&[crate::pet_observability::core::PetBinding])->crate::pet_observability::process_census::LiveWork {
        use crate::pet_observability::process_census::{LiveWork,PetLiveWork,PetConversationState,PetConversationStates,valid_uuid};
        let Ok(all)=self.inner.try_lock()else{return LiveWork::unavailable("libraryBusy");};
        let mut rows=Vec::new();let mut sessions=Vec::new();let mut seen=std::collections::BTreeSet::new();
        let context_current=!self.disk_error&&self._context_guard.as_ref().is_none_or(|g|g.current());
        for binding in bindings.iter().filter(|b|b.enabled){
            if !seen.insert((&binding.owner,&binding.pet_id)){continue;}
            let Some(c)=all.pets.get(&binding.owner).filter(|c|!c.id.is_empty())else{continue;};
            let pending=c.pending.as_ref().is_some_and(|p|!p.cancel.load(Ordering::Acquire));
            let active=c.active.as_ref().is_some_and(|flag|!flag.load(Ordering::Acquire)&&c.turn_cancel.as_ref().is_some_and(|turn|Arc::ptr_eq(flag,turn)));
            let waiting=active&&c.observability_task_epoch==Some(c.epoch)&&c.tasks.last().is_some_and(|t|t.provider==binding.owner&&t.conversation_id.as_deref()==Some(c.id.as_str())&&!t.terminal()&&matches!(t.phase.as_str(),"approval"|"question"));
            let owns_turn=c.pending.is_some()||c.active.is_some();
            let stopping=c.pending.as_ref().is_some_and(|p|p.cancel.load(Ordering::Acquire))||c.active.as_ref().is_some_and(|f|f.load(Ordering::Acquire));
            let resource_current=c.resource.as_ref().is_some_and(|r|r.current());
            let(state,reason)=if !context_current{("unknown",Some("contextUnavailable"))}
                else if stopping{("stopping",None)}
                else if owns_turn&&(!resource_current||!pending&&!active){("unknown",Some("turnEvidenceUnavailable"))}
                else if pending{("reserved",None)}else if waiting{("waiting",None)}else if active{("busy",None)}else{("idle",None)};
            sessions.push(PetConversationState{owner:binding.owner.clone(),pet_id:binding.pet_id.clone(),conversation_id:c.id.clone(),turn:owns_turn.then(||c.epoch.to_string()),state,reason});
            // Legacy live-work rows keep their narrower non-cancelled semantics.
            // Neither projection imports saved native IDs as live evidence.
            if !pending&&!active||!context_current||!resource_current{continue;}
            let native=active.then(||c.session.as_ref()).flatten().filter(|session|c.session_epoch==Some(c.epoch)&&valid_uuid(&session.id));
            rows.push(PetLiveWork{owner:binding.owner.clone(),pet_id:binding.pet_id.clone(),conversation_id:c.id.clone(),turn:c.epoch.to_string(),phase:if pending{"reserved"}else if waiting{"waiting"}else{"busy"},native_provider:native.map(|_|binding.provider.clone()),native_session_id:native.map(|s|s.id.clone())});
        }
        LiveWork{session_states:Some(PetConversationStates{schema_version:1,scope:"loadedPetConversations",rows:sessions}),status:"observed",observed_at:std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs(),reason:None,rows}
    }
}
