use super::*;

#[test]
fn drop_identity_snapshot_does_not_wait_for_a_locked_archive(){
    let chat=Chat::default();let locked=chat.inner.lock().unwrap();let other=chat.clone();
    let(tx,rx)=std::sync::mpsc::channel();let task=std::thread::spawn(move||{let result=other.try_conversation_ids(&["ollama".into()]);tx.send(result).unwrap();});
    let result=rx.recv_timeout(std::time::Duration::from_millis(100));drop(locked);task.join().unwrap();
    assert!(result.unwrap().is_err());let ids=chat.try_conversation_ids(&["ollama".into(),"codex".into()]).unwrap();
    assert_eq!(ids["ollama"],chat.conversation_id("ollama").unwrap());assert_ne!(ids["ollama"],ids["codex"]);
}

#[test]
fn a_stale_ollama_picker_cannot_override_a_confirmed_selection(){
    let mut settings=Settings::default();settings.chat_provider="ollama".into();
    settings.chat_models.insert("ollama".into(),"confirmed:b".into());
    settings.chat_models.insert("codex".into(),"codex:unchanged".into());
    assert!(select_for_turn(&mut settings,"cached:a".into()).is_err());
    assert_eq!(settings.chat_models["ollama"],"confirmed:b");assert_eq!(settings.chat_models["codex"],"codex:unchanged");
    assert!(select_for_turn(&mut settings,"confirmed:b".into()).is_ok());
}
#[test]
fn an_ollama_profile_ack_keeps_its_token_for_prompt_based_selection(){
    let mut settings=Settings::default();settings.chat_provider="ollama".into();
    settings.chat_models.insert("ollama".into(),"@auto".into());
    assert!(select_for_turn(&mut settings,"local:fast".into()).is_err());
    assert!(select_for_turn(&mut settings,"@auto".into()).is_ok());assert_eq!(model_for(&settings,"ollama"),"@auto");
}
#[test]
fn other_providers_keep_an_explicit_session_model_without_changing_ollama(){
    let mut settings=Settings::default();settings.chat_provider="codex".into();
    settings.chat_models.insert("ollama".into(),"local:unchanged".into());
    assert!(select_for_turn(&mut settings,"session:chosen".into()).is_ok());
    assert_eq!(model_for(&settings,"codex"),"session:chosen");assert_eq!(model_for(&settings,"ollama"),"local:unchanged");
    assert!(select_for_turn(&mut settings,"\ninvalid".into()).is_err());assert_eq!(model_for(&settings,"codex"),"session:chosen");
}

#[test]
fn capturing_a_conversation_id_preserves_the_owner_and_live_turn() {
    let chat=Chat::default();
    assert!(chat.conversation_id("unknown").is_err());
    let id=chat.conversation_id("codex").unwrap();
    assert_eq!(chat.conversation("codex").unwrap().id,id);
    let reservation=chat.reserve_conversation("codex",Some(&id)).unwrap();
    let queued=chat.conversation("codex").unwrap();
    assert_eq!(chat.conversation_id("codex").unwrap(),id);
    let after=chat.conversation("codex").unwrap();
    assert!(after.busy);assert_eq!(after.turn,queued.turn);
    drop(reservation);chat.reset_provider("codex").unwrap();
    assert_ne!(chat.conversation_id("codex").unwrap(),id);
}

#[test]
fn reservation_publishes_busy_and_the_epoch_before_starting_any_worker() {
    let chat=Chat::default();let initial=chat.conversation("codex").unwrap();
    let reservation=chat.reserve_conversation("codex",Some(&initial.id)).unwrap();
    let queued=chat.conversation("codex").unwrap();
    assert!(queued.busy);assert!(queued.turn>initial.turn);assert_eq!(queued.id,initial.id);
    assert!(chat.inner.lock().unwrap().pets["codex"].active.is_none());
    assert!(chat.reset_provider("codex").is_err());assert!(chat.reset_checked().is_err());
    drop(reservation);assert!(!chat.conversation("codex").unwrap().busy);
}

#[test]
fn an_exact_queued_stop_prevents_the_worker_from_starting() {
    let chat=Chat::default();let reservation=chat.reserve_conversation("codex",None).unwrap();
    let channel=reservation.channel();let queued=chat.conversation("codex").unwrap();
    assert!(!chat.cancel_conversation("codex",None,None));
    assert!(!chat.cancel_conversation("codex",Some(&queued.id),None));
    assert!(!chat.cancel_conversation("codex",None,Some(queued.turn)));
    assert!(!chat.cancel_conversation("codex",Some(&queued.id),Some(queued.turn+1)));
    assert!(channel.check_admission("codex").is_ok());
    assert!(chat.cancel_conversation("codex",Some(&queued.id),Some(queued.turn)));
    assert_eq!(channel.check_admission("codex").unwrap_err(),"The CLI request was cancelled.");
    assert!(channel.begin_cli("codex",Arc::default()).is_err());
    assert_eq!(chat.inner.lock().unwrap().next,queued.turn);
    drop(reservation);assert!(!chat.conversation("codex").unwrap().busy);
    assert!(channel.begin_cli("codex",Arc::default()).is_err());
    assert!(chat.inner.lock().unwrap().pets["codex"].active.is_none());
}

#[test]
fn voice_cannot_consume_a_manual_reservation_and_the_scope_inherits_its_token() {
    let chat=Chat::default();let reservation=chat.reserve_conversation("ollama",None).unwrap();
    let queued=chat.conversation("ollama").unwrap();let channel=reservation.channel();
    assert!(chat.begin_cli("ollama",Arc::default()).is_err());
    assert_eq!(chat.conversation("ollama").unwrap().turn,queued.turn);
    let turn=channel.begin_cli("ollama",Arc::default()).unwrap();let lease=channel.lease(&turn);
    assert_eq!(turn.epoch,queued.turn);assert!(Arc::ptr_eq(&turn.cancel,&reservation.ticket.cancel));
    assert!(channel.check_admission("ollama").is_ok());assert!(chat.begin_cli("ollama",Arc::default()).is_err());
    drop(reservation);assert!(!turn.cancel.load(Ordering::Acquire));assert!(chat.is_current(&turn));
    drop(lease);assert!(!chat.conversation("ollama").unwrap().busy);assert!(channel.check_admission("ollama").is_err());
}

#[test]
fn an_abandoned_scope_and_its_old_drop_or_stop_cannot_touch_a_new_reservation() {
    let chat=Chat::default();let original=chat.reserve_conversation("codex",None).unwrap();
    let bound=chat.bind_reservation("codex").unwrap();let old=bound.channel();
    assert!(chat.bind_reservation("codex").is_err());
    let previous=chat.conversation("codex").unwrap();drop(original);
    let current=chat.reserve_conversation("codex",None).unwrap();let queued=chat.conversation("codex").unwrap();
    assert!(queued.turn>previous.turn);drop(bound);
    assert!(!current.ticket.cancel.load(Ordering::Acquire));
    assert!(!chat.cancel_conversation("codex",Some(&previous.id),Some(previous.turn)));
    let before={let all=chat.inner.lock().unwrap();(all.next,all.pets.len())};
    assert!(old.begin_cli("codex",Arc::default()).is_err());assert!(old.begin_cli("other-provider",Arc::default()).is_err());
    assert_eq!({let all=chat.inner.lock().unwrap();(all.next,all.pets.len())},before);
    let channel=current.channel();let turn=channel.begin_cli("codex",Arc::default()).unwrap();
    let lease=channel.lease(&turn);assert_eq!(turn.epoch,queued.turn);drop(current);assert!(chat.is_current(&turn));drop(lease);
}

#[test]
fn old_turn_leases_cannot_clear_a_later_pending_or_active_turn() {
    let chat=Chat::default();let original=chat.reserve_conversation("codex",None).unwrap();let channel=original.channel();
    let turn=channel.begin_cli("codex",Arc::default()).unwrap();let worker=channel.lease(&turn);
    channel.commit_reply(&turn,json!({"role":"user"}),json!({"role":"assistant"}),"old","complete").unwrap();drop(original);
    assert!(chat.reserve_conversation("codex",None).is_err(),"physical worker still owns its slot after commit");drop(worker);
    // Cleanup handles created after the physical worker finished have no
    // resource ownership. Their old epochs still cannot touch a new turn.
    let old_pending=channel.lease(&turn);let old_active=channel.lease(&turn);
    let current=chat.reserve_conversation("codex",None).unwrap();let queued=chat.conversation("codex").unwrap();drop(old_pending);
    assert!(chat.conversation("codex").unwrap().busy);assert!(!current.ticket.cancel.load(Ordering::Acquire));
    let channel=current.channel();let turn=channel.begin_cli("codex",Arc::default()).unwrap();let lease=channel.lease(&turn);drop(old_active);
    assert_eq!(chat.conversation("codex").unwrap().turn,queued.turn);assert!(chat.is_current(&turn));
    assert!(chat.conversation("codex").unwrap().busy);drop(lease);drop(current);
}

#[test]
fn concurrent_scoped_workers_can_consume_the_admission_only_once() {
    let chat=Chat::default();let reservation=chat.reserve_conversation("codex",None).unwrap();
    let epoch=chat.conversation("codex").unwrap().turn;let gate=Arc::new(std::sync::Barrier::new(2));
    let workers:Vec<_>=(0..2).map(|_|{let channel=reservation.channel();let gate=gate.clone();
        std::thread::spawn(move||{gate.wait();channel.begin_cli("codex",Arc::default())})}).collect();
    let turns:Vec<_>=workers.into_iter().map(|worker|worker.join().unwrap()).filter_map(Result::ok).collect();
    assert_eq!(turns.len(),1);assert_eq!(turns[0].epoch,epoch);assert_eq!(chat.inner.lock().unwrap().next,epoch);
    assert!(chat.is_current(&turns[0]));drop(chat.lease(&turns[0]));drop(reservation);
}

#[test]
fn broad_explicit_cancellation_also_marks_pending_tickets() {
    let chat=Chat::default();let codex=chat.reserve_conversation("codex",None).unwrap();let local=chat.reserve_conversation("ollama",None).unwrap();
    chat.cancel_provider("codex");assert!(codex.ticket.cancel.load(Ordering::Acquire));assert!(!local.ticket.cancel.load(Ordering::Acquire));
    assert!(local.channel().check_admission("ollama").is_ok());chat.cancel();assert!(local.ticket.cancel.load(Ordering::Acquire));
    assert!(local.channel().begin_cli("ollama",Arc::default()).is_err());drop(codex);drop(local);
}

#[test]
fn a_pending_reservation_prevents_restoring_an_archive() {
    let chat=Chat::default();let turn=chat.begin_cli("codex",Arc::default()).unwrap();let lease=chat.lease(&turn);
    chat.commit_reply(&turn,json!({"role":"user"}),json!({"role":"assistant"}),"old","answer").unwrap();drop(lease);
    let archive=chat.conversation("codex").unwrap().id;chat.reset_provider("codex").unwrap();
    let reservation=chat.reserve_conversation("codex",None).unwrap();let queued=chat.conversation("codex").unwrap();
    assert!(chat.restore_conversation("codex",&archive).is_err());assert!(chat.reset_provider("codex").is_err());
    assert_eq!(chat.conversation("codex").unwrap().id,queued.id);assert_eq!(chat.read_conversation("codex",&archive).unwrap().messages.len(),2);
    drop(reservation);chat.restore_conversation("codex",&archive).unwrap();
}

#[test]
fn inference_pets_on_the_same_backend_keep_their_own_sessions() {
    let chat=Chat::default();
    let gravity=chat.begin_cli("antigravity",Arc::default()).unwrap();let _gravity=chat.lease(&gravity);
    chat.start_task(&gravity,"query",crate::native_test_path!("/tmp"),"antigravity","fast",None).unwrap();chat.remember_session(&gravity,"gravity-own",crate::native_test_path!("/tmp"),false);
    let gemini=chat.begin_cli("gemini-cli",Arc::default()).unwrap();let _gemini=chat.lease(&gemini);
    assert!(gemini.first && gemini.history.is_empty() && gemini.session.is_none());
    chat.start_task(&gemini,"query",crate::native_test_path!("/tmp"),"antigravity","fast",None).unwrap();chat.remember_session(&gemini,"gemini-own",crate::native_test_path!("/tmp"),false);
    assert_eq!(chat.hook_owner("antigravity","gemini-own").as_deref(),Some("gemini-cli"));
    assert_eq!(chat.hook_owner("antigravity","gravity-own").as_deref(),Some("antigravity"));assert!(chat.hook_owner("antigravity","external").is_none());
    assert!(chat.cancel_task(&chat.tasks().into_iter().find(|t|t.provider=="gemini-cli").unwrap().id));
    assert!(!gravity.cancel.load(Ordering::Relaxed));assert!(gemini.cancel.load(Ordering::Relaxed));
}

#[test]
fn cancelled_job_keeps_its_owner_until_the_process_has_released_it() {
    let chat=Chat::default();let first=chat.begin_cli("codex",Arc::default()).unwrap();let lease=chat.lease(&first);
    chat.cancel_provider("codex");assert!(chat.begin_cli("codex",Arc::default()).is_err());
    drop(lease);assert!(chat.begin_cli("codex",Arc::default()).is_ok());
}

#[test]
fn fresh_dialogue_never_cancels_or_detaches_an_active_voice_job() {
    let chat=Chat::default();let mic=Arc::new(AtomicBool::new(false));
    let turn=chat.begin_cli("codex",mic.clone()).unwrap();let _lease=chat.lease(&turn);
    chat.start_task(&turn,"prepara postgres",crate::native_test_path!("/tmp"),"codex","model",None).unwrap();
    chat.remember_session(&turn,"owned-voice",crate::native_test_path!("/tmp"),false);
    let id=chat.tasks()[0].id.clone();
    assert_eq!(chat.reset_provider("codex").unwrap_err(),BUSY_ERROR);
    assert!(chat.is_current(&turn));assert!(!mic.load(Ordering::Relaxed));
    assert_eq!(chat.hook_owner("codex","owned-voice").as_deref(),Some("codex"));
    assert_eq!(chat.tasks()[0].id,id);assert!(chat.reset_provider("antigravity").is_ok());
    assert!(chat.is_current(&turn));
}

#[test]
fn fresh_dialogue_preserves_durable_outcomes_and_recoverable_tasks() {
    let dir=std::env::temp_dir().join(format!("coucou-fresh-dialogue-{}",std::process::id()));let path=dir.join("conversations.json");
    let _=std::fs::remove_dir_all(&dir);let chat=Chat::persistent(path.clone());
    for phase in ["done","stopped","failed","interrupted"] {
        let turn=chat.begin_cli("codex",Arc::default()).unwrap();let lease=chat.lease(&turn);
        chat.start_task(&turn,"prepara postgres",crate::native_test_path!("/tmp"),"codex","model",None).unwrap();
        chat.remember_session(&turn,"owned-thread",crate::native_test_path!("/tmp"),false);
        chat.task_update(&turn,phase,"Estado público da tarefa");
        if phase=="done" {chat.commit(&turn,json!({"role":"user","content":"work"}),json!({"role":"assistant","content":"ready"}),"work","ready");}
        drop(lease);chat.reset_provider("codex").unwrap();
        assert!(chat.history("codex").is_empty());assert!(!chat.is_current(&turn));
        chat.commit(&turn,json!({"role":"user"}),json!({"role":"assistant"}),"late","late");
        assert!(chat.history("codex").is_empty());
    }
    let restored=Chat::persistent(path);let tasks=restored.tasks();assert_eq!(tasks.len(),4);
    assert_eq!(tasks.iter().find(|t|t.phase=="done").unwrap().result,"Estado público da tarefa");
    assert!(tasks.iter().filter(|t|t.phase!="done").all(|t|t.resume_prompt().is_ok()));
    let fresh=restored.begin_cli("codex",Arc::default()).unwrap();assert!(fresh.first && fresh.history.is_empty() && fresh.session.is_none());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn hook_owner_requires_the_exact_live_session_and_actual_backend() {
    let chat=Chat::default();let turn=chat.begin_cli("gemini-cli",Arc::default()).unwrap();
    let lease=chat.lease(&turn);chat.start_task(&turn,"build",crate::native_test_path!("/tmp"),"antigravity","gemini-example",None).unwrap();
    chat.remember_session(&turn,"owned-1",crate::native_test_path!("/tmp"),false);
    assert_eq!(chat.hook_owner("antigravity","owned-1").as_deref(),Some("gemini-cli"));
    assert!(chat.hook_owner("codex","owned-1").is_none());assert!(chat.hook_owner("antigravity","external-2").is_none());
    assert!(chat.hook_binding("antigravity","owned-1").is_some_and(|binding|chat.hook_activity_bound(&binding,"approval")));assert_eq!(chat.tasks()[0].phase,"approval");
    assert!(!chat.hook_binding("antigravity","external-2").is_some_and(|binding|chat.hook_activity_bound(&binding,"approval")));
    chat.cancel_provider("gemini-cli");assert!(!chat.hook_binding("antigravity","owned-1").is_some_and(|binding|chat.hook_activity_bound(&binding,"approval")));
    drop(lease);assert!(chat.hook_owner("antigravity","owned-1").is_none());
}

#[test]
fn consecutive_voice_turns_share_stop_without_cancelling_the_dialogue() {
    let chat = Chat::default();
    let stop = Arc::new(AtomicBool::new(false));
    let first = chat.begin_with_cancel("codex", stop.clone());
    chat.commit(&first, json!({"role":"user","content":"Olá"}), json!({"role":"assistant","content":"Olá"}), "Olá", "Olá");
    let second = chat.begin_with_cancel("codex", stop.clone());
    assert!(!second.first);
    assert!(!stop.load(Ordering::Relaxed));
    assert_eq!(second.history.len(), 2);
    stop.store(true, Ordering::Relaxed);
    assert!(!chat.is_current(&second));
    assert!(chat.begin_with_cancel("codex", stop).cancel.load(Ordering::Relaxed));
}

#[test]
fn different_pets_can_finish_in_parallel_and_cancel_is_scoped() {
    let chat=Chat::default();let a=chat.begin_cli("codex",Arc::default()).unwrap();let b=chat.begin_cli("antigravity",Arc::default()).unwrap();
    assert!(chat.is_current(&a) && chat.is_current(&b));
    assert!(chat.begin_cli("codex",Arc::default()).is_err());assert!(!a.cancel.load(Ordering::Relaxed));
    chat.cancel_provider("codex");assert!(!chat.is_current(&a));assert!(chat.is_current(&b));
    chat.commit(&b,json!({"role":"user","content":"gravity"}),json!({"role":"assistant","content":"done"}),"gravity","done");
    assert_eq!(chat.history("antigravity").len(),2);assert!(chat.history("codex").is_empty());
}

#[test]
fn failed_cli_releases_only_its_own_pet() {
    let chat=Chat::default();let a=chat.begin_cli("codex",Arc::default()).unwrap();let b=chat.begin_cli("antigravity",Arc::default()).unwrap();
    {let _lease=chat.lease(&a);}
    assert!(chat.begin_cli("codex",Arc::default()).is_ok());assert!(chat.is_current(&b));
}

#[test]
fn voice_and_text_keep_cli_context_after_microphone_cycles_and_restart() {
    let dir=std::env::temp_dir().join(format!("coucou-dialogue-{}",std::process::id()));let path=dir.join("conversations.json");
    let _=std::fs::remove_dir_all(&dir);
    let chat=Chat::persistent(path.clone());let mic=Arc::new(AtomicBool::new(false));let voice=chat.begin_cli("codex",mic.clone()).unwrap();
    chat.remember_session(&voice,"owned-codex-thread",crate::native_test_path!("/tmp/assistant-project"),false);
    chat.commit(&voice,json!({"role":"user","content":"work"}),json!({"role":"assistant","content":"ready"}),"work","ready");
    mic.store(true,Ordering::Relaxed);
    let next=chat.begin_cli("codex",Arc::default()).unwrap();assert!(!next.first);assert_eq!(next.session.unwrap().id,"owned-codex-thread");
    let restored=Chat::persistent(path);assert_eq!(restored.history("codex").len(),2);assert!(restored.history("antigravity").is_empty());
    let continued=restored.begin_cli("codex",Arc::default()).unwrap();let lease=restored.lease(&continued);assert_eq!(continued.session.as_ref().unwrap().cwd,crate::native_test_path!("/tmp/assistant-project"));
    assert!(!continued.cancel.load(Ordering::Relaxed));
    drop(lease);
    restored.reset_provider("codex").unwrap();assert!(Chat::persistent(dir.join("conversations.json")).history("codex").is_empty());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn cancelling_a_finished_spoken_pet_never_stops_the_next_spoken_pet() {
    let chat=Chat::default();let mic=Arc::new(AtomicBool::new(false));let codex=chat.begin_cli("codex",mic.clone()).unwrap();
    chat.commit(&codex,json!({"role":"user","content":"a"}),json!({"role":"assistant","content":"b"}),"a","b");
    let gravity=chat.begin_cli("antigravity",mic.clone()).unwrap();chat.cancel_provider("codex");
    assert!(chat.is_current(&gravity));assert!(!mic.load(Ordering::Relaxed));
}

#[test]
fn task_journal_recovers_pending_work_and_resuming_retires_only_its_old_record() {
    let dir=std::env::temp_dir().join(format!("coucou-task-journal-{}",std::process::id()));let path=dir.join("conversations.json");let _=std::fs::remove_dir_all(&dir);
    let chat=Chat::persistent(path.clone());let first=chat.begin_cli("codex",Arc::default()).unwrap();
    chat.start_task(&first,"cria postgres","/tmp/project","codex","model",None).unwrap();
    let old_id=chat.tasks()[0].id.clone();chat.task_update(&first,"approval","");
    let restored=Chat::persistent(path);let old=restored.tasks()[0].clone();assert_eq!(old.phase,"interrupted");assert!(old.finished.is_none());
    let next=restored.begin_cli("codex",Arc::default()).unwrap();restored.start_task(&next,&old.resume_prompt().unwrap(),"/tmp/project","codex","model",Some(&old.id)).unwrap();
    let tasks=restored.tasks();let current=tasks.iter().find(|t|t.resumes.as_deref()==Some(&old_id)).unwrap();
    assert_eq!(current.query,"cria postgres");assert_eq!(tasks.iter().find(|t|t.id==old_id).unwrap().phase,"resumed");
    assert!(!restored.cancel_task(&old_id));assert!(restored.is_current(&next));assert!(restored.cancel_task(&current.id));assert!(!restored.is_current(&next));
    #[cfg(unix)] {use std::os::unix::fs::PermissionsExt;assert_eq!(std::fs::metadata(dir.join("conversations.json")).unwrap().permissions().mode()&0o777,0o600);}
    std::fs::remove_dir_all(dir).unwrap();
}

fn failed_task(chat:&Chat,session:Option<&str>,text:&str)->crate::assistant_tasks::Task{
    let turn=chat.begin_cli("codex",Arc::default()).unwrap();let lease=chat.lease(&turn);
    chat.start_task(&turn,text,crate::native_test_path!("/tmp"),"codex","fixture",None).unwrap();
    if let Some(id)=session{chat.remember_session(&turn,id,crate::native_test_path!("/tmp"),false);}
    chat.commit(&turn,json!({"role":"user","content":text}),json!({"role":"assistant","content":"synthetic"}),text,"synthetic").unwrap();
    chat.task_update(&turn,"failed","");drop(lease);
    chat.tasks().into_iter().find(|task|task.query==text).unwrap()
}

fn legacy_failed_task(chat:&Chat,session:Option<&str>,text:&str)->crate::assistant_tasks::Task{
    let mut task=failed_task(chat,session,text);task.conversation_id=None;
    chat.inner.lock().unwrap().pets.get_mut("codex").unwrap().tasks.iter_mut().find(|row|row.id==task.id).unwrap().conversation_id=None;
    task
}

fn completion_task(chat:&Chat)->(Turn,TurnLease,String){
    let turn=chat.begin_cli("codex",Arc::default()).unwrap();let lease=chat.lease(&turn);
    chat.start_task(&turn,"synthetic completion",crate::native_test_path!("/tmp"),"codex","fixture",None).unwrap();
    let id=chat.tasks()[0].id.clone();(turn,lease,id)
}
fn finish_task(chat:&Chat,turn:&Turn)->Result<String,String>{
    chat.commit_task_reply(turn,json!({"role":"user","content":"request"}),json!({"role":"assistant","content":"answer"}),"request","answer")
}
#[test]fn accepted_stop_cannot_turn_into_done_or_lose_an_acknowledged_completion(){
    let chat=Chat::default();let(turn,lease,id)=completion_task(&chat);
    assert!(chat.cancel_task(&id));assert!(finish_task(&chat,&turn).is_err());
    assert!(chat.history("codex").is_empty());assert_eq!(chat.tasks()[0].phase,"stopping");
    assert!(!chat.task_update(&turn,"working","late progress"));assert!(chat.task_update(&turn,"stopped",""));
    assert!(!chat.task_update(&turn,"done","late reply"));assert_eq!(chat.tasks()[0].phase,"stopped");drop(lease);

    let chat=Chat::default();let(turn,lease,id)=completion_task(&chat);finish_task(&chat,&turn).unwrap();
    assert!(!chat.cancel_task(&id));assert!(!chat.task_update(&turn,"working","late progress"));
    assert_eq!(chat.tasks()[0].phase,"done");assert_eq!(chat.history("codex").len(),2);drop(lease);
}
#[test]fn stop_and_completion_have_one_consistent_winner_under_contention(){
    for _ in 0..80{
        let chat=Chat::default();let(turn,lease,id)=completion_task(&chat);let gate=Arc::new(std::sync::Barrier::new(2));
        let worker={let chat=chat.clone();let turn=turn.clone();let gate=gate.clone();std::thread::spawn(move||{gate.wait();finish_task(&chat,&turn)})};
        gate.wait();let accepted=chat.cancel_task(&id);let completed=worker.join().unwrap();
        if accepted{assert!(completed.is_err());assert!(chat.history("codex").is_empty());assert_eq!(chat.tasks()[0].phase,"stopping");}
        else{assert!(completed.is_ok());assert_eq!(chat.history("codex").len(),2);assert_eq!(chat.tasks()[0].phase,"done");}
        drop(lease);
    }
}
#[test]fn completed_task_and_full_reply_survive_a_persistence_error_without_inviting_reexecution(){
    let directory=std::env::temp_dir().join(format!("coucou-completion-{}",crate::assistant_memory::new_id()));let path=directory.join("conversations.json");
    let chat=Chat::persistent(path.clone());let(turn,lease,id)=completion_task(&chat);
    std::fs::remove_file(&path).unwrap();std::fs::create_dir(&path).unwrap();
    assert!(finish_task(&chat,&turn).is_ok());assert!(!chat.cancel_task(&id));
    let view=chat.conversation("codex").unwrap();assert_eq!(view.messages.len(),2);assert!(view.notice.is_some());assert_eq!(chat.tasks()[0].phase,"done");
    drop(lease);std::fs::remove_dir_all(directory).unwrap();
}
#[test]fn observed_plain_reply_returns_its_own_persistence_notice_without_creating_a_task(){
    let directory=std::env::temp_dir().join(format!("coucou-observed-completion-{}",crate::assistant_memory::new_id()));let path=directory.join("conversations.json");
    let chat=Chat::persistent(path.clone());let turn=chat.begin_cli("ollama",Arc::default()).unwrap();let lease=chat.lease(&turn);
    std::fs::create_dir_all(&path).unwrap();
    let notice=chat.commit_observed_reply(&turn,json!({"role":"user","content":"question"}),json!({"role":"assistant","content":"complete reply"}),"question","complete reply").unwrap();
    assert!(notice.as_ref().unwrap().contains("ainda não foi guardada"));let view=chat.conversation("ollama").unwrap();
    assert_eq!(view.notice,notice);assert_eq!(view.messages[1]["content"],"complete reply");assert!(chat.tasks().is_empty());
    drop(lease);std::fs::remove_dir_all(directory).unwrap();
}

#[test]fn resuming_archived_task_restores_and_reserves_its_session_without_importing_another_dialogue(){
    let chat=Chat::default();let old=failed_task(&chat,Some("session-b"),"history B");
    let b=chat.conversation_id("codex").unwrap();chat.reset_provider("codex").unwrap();
    failed_task(&chat,Some("session-a"),"history A");let a=chat.conversation_id("codex").unwrap();
    let(task,reservation,changed)=chat.reserve_task_resume(&old.id).unwrap();assert!(changed);assert_eq!(task.id,old.id);
    assert_eq!(chat.conversation_id("codex").unwrap(),b);
    assert!(chat.reset_provider("codex").is_err());assert!(chat.reserve_task_resume(&old.id).is_err());
    let channel=reservation.channel();let turn=channel.begin_cli("codex",Arc::default()).unwrap();let lease=channel.lease(&turn);
    assert_eq!(turn.session.as_ref().unwrap().id,"session-b");
    let text=serde_json::to_string(&turn.history).unwrap();assert!(text.contains("history B"));assert!(!text.contains("history A"));
    assert_eq!(chat.read_conversation("codex",&a).unwrap().messages[0]["content"],"history A");
    channel.start_task(&turn,"resume",crate::native_test_path!("/tmp"),"codex","fixture",Some(&task.id)).unwrap();
    drop(lease);drop(reservation);assert!(chat.reserve_task_resume(&old.id).is_err());
}

#[test]fn resumed_child_restarted_before_native_callback_keeps_its_original_dialogue(){
    struct Scratch(std::path::PathBuf);
    impl Drop for Scratch{fn drop(&mut self){let _=std::fs::remove_dir_all(&self.0);}}
    let scratch=Scratch(std::env::temp_dir().join(format!("coucou-retry-origin-{}",crate::assistant_memory::new_id())));
    let path=scratch.0.join("conversations.json");let chat=Chat::persistent(path.clone());
    let native_b="019a734b-0000-7000-8000-000000000001";
    let parent=failed_task(&chat,Some(native_b),"synthetic B history");
    let b=chat.conversation_id("codex").unwrap();let history_b=chat.history("codex");
    chat.reset_provider("codex").unwrap();failed_task(&chat,Some("session-a"),"synthetic A history");
    let a=chat.conversation_id("codex").unwrap();
    let(task,reservation,changed)=chat.reserve_task_resume(&parent.id).unwrap();assert!(changed);
    let channel=reservation.channel();let turn=channel.begin_cli("codex",Arc::default()).unwrap();let lease=channel.lease(&turn);
    assert_eq!(turn.session.as_ref().unwrap().id,native_b);
    channel.start_task(&turn,&task.resume_prompt().unwrap(),crate::native_test_path!("/tmp"),"codex","fixture",Some(&task.id)).unwrap();
    let child=chat.tasks().into_iter().find(|row|row.resumes.as_deref()==Some(parent.id.as_str())).unwrap();
    assert!(child.session_id.is_none());assert_eq!(child.conversation_id.as_deref(),Some(b.as_str()));
    // No initialize/session callback occurs before this synthetic restart.
    drop(lease);drop(turn);drop(channel);drop(reservation);drop(chat);
    let restored=Chat::persistent(path);
    let rows=restored.tasks();let recovered=rows.iter().find(|row|row.id==child.id).unwrap();
    assert_eq!(recovered.phase,"interrupted");assert!(recovered.session_id.is_none());assert_eq!(recovered.conversation_id.as_deref(),Some(b.as_str()));
    assert_eq!(rows.iter().find(|row|row.id==parent.id).unwrap().phase,"resumed");
    assert!(!restored.conversation("codex").unwrap().busy);
    let(_,reservation,changed)=restored.reserve_task_resume(&child.id).unwrap();assert!(!changed);
    let channel=reservation.channel();let retry=channel.begin_cli("codex",Arc::default()).unwrap();let lease=channel.lease(&retry);
    assert_eq!(restored.conversation_id("codex").unwrap(),b);
    assert_eq!(retry.session.as_ref().unwrap().id,native_b);assert_eq!(retry.history,history_b);
    assert_eq!(restored.read_conversation("codex",&a).unwrap().messages[0]["content"],"synthetic A history");
    drop(lease);
}

#[test]fn legacy_retry_without_an_origin_gets_clean_context_and_preserves_selected_history(){
    let chat=Chat::default();let old=legacy_failed_task(&chat,None,"unstarted B");
    chat.reset_provider("codex").unwrap();failed_task(&chat,Some("session-a"),"history A");let a=chat.conversation_id("codex").unwrap();
    let(_,reservation,changed)=chat.reserve_task_resume(&old.id).unwrap();assert!(changed);
    let channel=reservation.channel();let turn=channel.begin_cli("codex",Arc::default()).unwrap();let lease=channel.lease(&turn);
    assert!(turn.session.is_none());assert!(turn.history.is_empty());
    assert_eq!(chat.read_conversation("codex",&a).unwrap().messages[0]["content"],"history A");drop(lease);
}

#[test]fn missing_ambiguous_or_busy_task_origin_refuses_without_changing_selected_conversation(){
    for ambiguous in [false,true]{
        let chat=Chat::default();let old=legacy_failed_task(&chat,Some("session-b"),"history B");chat.reset_provider("codex").unwrap();
        failed_task(&chat,Some("session-a"),"history A");let before=chat.conversation_id("codex").unwrap();
        {let mut all=chat.inner.lock().unwrap();let rows=all.archives.get_mut("codex").unwrap();if ambiguous{let mut copy=rows[0].clone();copy.id=crate::assistant_memory::new_id();rows.push(copy);}else{rows.clear();}}
        assert!(chat.reserve_task_resume(&old.id).is_err());assert_eq!(chat.conversation_id("codex").unwrap(),before);
        assert_eq!(chat.tasks().into_iter().find(|t|t.id==old.id).unwrap().phase,"failed");
    }
    let chat=Chat::default();let old=legacy_failed_task(&chat,Some("session-b"),"history B");chat.reset_provider("codex").unwrap();
    let a=chat.reserve_conversation("codex",None).unwrap();let before=chat.conversation_id("codex").unwrap();
    assert!(chat.reserve_task_resume(&old.id).is_err());assert_eq!(chat.conversation_id("codex").unwrap(),before);drop(a);
}

#[test]
fn a_turn_is_recorded_only_once_it_succeeds() {
    let chat = Chat::default();
    let t = chat.begin("anthropic");
    assert!(t.first);
    assert!(t.history.is_empty());
    // A failed turn records nothing: the next one is still the first.
    let t = chat.begin("anthropic");
    assert!(t.first);
    chat.commit(&t, json!({"role":"user","content":[{"type":"text","text":"hi"}]}), json!({"role":"assistant","content":[{"type":"text","text":"hello"}]}), "hi", "hello");
    let t = chat.begin("anthropic");
    assert!(!t.first);
    assert_eq!(t.history.len(), 2);
    assert!(t.history[0]["content"].is_array());
}

#[test]
fn switching_provider_keeps_each_context_private() {
    let chat = Chat::default();
    let t = chat.begin("anthropic");
    chat.commit(&t,json!({"role":"user","content":"private"}),json!({"role":"assistant","content":"reply"}),"private","reply");
    let other = chat.begin("ollama");
    assert!(other.first && other.history.is_empty());
    chat.commit(&other,json!({"role":"user","content":"local"}),json!({"role":"assistant","content":"ok"}),"local","ok");
    let inspection=chat.begin("anthropic");assert_eq!(inspection.history.len(),2);drop(chat.lease(&inspection));
    chat.reset_provider("anthropic").unwrap();
    assert!(chat.begin("anthropic").first);
    assert_eq!(chat.begin("ollama").history.len(),2);
}

#[test]
fn reading_an_archive_does_not_switch_or_interrupt_the_live_conversation() {
    let chat=Chat::default();
    let original=chat.conversation("codex").unwrap().id;
    let t=chat.begin("codex");
    chat.commit(&t,json!({"role":"user","content":"old"}),json!({"role":"assistant","content":"old answer"}),"old","old answer");
    drop(chat.lease(&t));chat.reset_provider("codex").unwrap();
    let current=chat.conversation("codex").unwrap().id;
    let active=chat.begin_cli("codex",Arc::default()).unwrap();let lease=chat.lease(&active);
    let saved=chat.read_conversation("codex",&original).unwrap();
    assert_eq!(saved.messages.len(),2);assert!(!saved.busy);
    assert_eq!(chat.conversation("codex").unwrap().id,current);
    assert!(chat.is_current(&active));
    assert!(chat.read_conversation("ollama",&original).is_err());
    assert!(chat.read_conversation("codex","unknown").is_err());drop(lease);
}

#[test]
fn library_migrates_v1_and_keeps_public_dialogues_sessions_and_pet_tasks_across_restore() {
    let dir=std::env::temp_dir().join(format!("coucou-library-{}",crate::assistant_memory::new_id()));std::fs::create_dir_all(&dir).unwrap();
    let path=dir.join("conversations.json");
    std::fs::write(&path,json!({"version":1,"pets":{"codex":{"messages":[{"role":"user","content":"primeira conversa"},{"role":"assistant","content":"pronto"}],"session":{"id":"owned-first","cwd":crate::native_test_path!("/tmp"),"full_access":false}}}}).to_string()).unwrap();
    let chat=Chat::persistent(path.clone());let original=chat.conversation("codex").unwrap().id;
    let work=chat.begin_cli("codex",Arc::default()).unwrap();let lease=chat.lease(&work);
    chat.start_task(&work,"tarefa persistente",crate::native_test_path!("/tmp"),"codex","test",None).unwrap();chat.task_update(&work,"done","resultado");drop(lease);
    let task=chat.tasks()[0].id.clone();
    chat.reset_provider("codex").unwrap();let fresh=chat.conversation("codex").unwrap().id;assert_ne!(fresh,original);
    let ollama=chat.begin_cli("ollama",Arc::default()).unwrap();
    chat.commit(&ollama,json!({"role":"user","content":"local"}),json!({"role":"assistant","content":"resposta"}),"local","resposta");
    assert!(chat.conversations("ollama","primeira").unwrap().is_empty());
    assert!(chat.restore_conversation("ollama",&original).is_err());
    let result=chat.restore_conversation("codex",&original).unwrap();assert_eq!(result.messages.len(),2);
    assert_eq!(chat.tasks()[0].id,task);assert_eq!(chat.tasks()[0].result,"resultado");
    let continued=chat.begin_cli("codex",Arc::default()).unwrap();assert_eq!(continued.session.as_ref().unwrap().id,"owned-first");drop(chat.lease(&continued));
    let restored=Chat::persistent(path.clone());assert_eq!(restored.conversation("codex").unwrap().id,original);
    assert_eq!(restored.history("ollama").len(),2);assert_eq!(restored.tasks()[0].id,task);
    let disk:Value=serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();assert_eq!(disk["version"],4);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn library_refuses_selection_during_model_discovery_or_voice_and_rejects_stale_window_sends() {
    let chat=Chat::default();let original=chat.conversation("ollama").unwrap().id;
    let selection=chat.reserve_conversation("ollama",Some(&original)).unwrap();
    assert!(chat.reset_provider("ollama").is_err());drop(selection);
    let voice=chat.begin_cli("ollama",Arc::default()).unwrap();let lease=chat.lease(&voice);
    assert!(chat.begin_cli("ollama",Arc::default()).is_err());assert!(chat.reset_provider("ollama").is_err());
    chat.commit(&voice,json!({"role":"user","content":"voz"}),json!({"role":"assistant","content":"texto"}),"voz","texto");drop(lease);
    chat.reset_provider("ollama").unwrap();
    assert!(chat.reserve_conversation("ollama",Some(&original)).is_err());
    let work=chat.begin_cli("ollama",Arc::default()).unwrap();let lease=chat.lease(&work);
    assert!(chat.restore_conversation("ollama",&original).is_err());drop(lease);
    chat.restore_conversation("ollama",&original).unwrap();
    let text=chat.begin_cli("ollama",Arc::default()).unwrap();let lease=chat.lease(&text);
    assert_eq!(text.history.len(),2);assert_eq!(text.history[0]["content"],"voz");
    let snapshot=chat.conversation("ollama").unwrap();assert!(snapshot.busy);assert_eq!(snapshot.turn,text.epoch);
    assert!(!chat.cancel_conversation("ollama",Some("other-archive"),Some(text.epoch)));
    assert!(!chat.cancel_conversation("ollama",Some(&original),Some(text.epoch-1)));assert!(chat.is_current(&text));
    assert!(chat.cancel_conversation("ollama",Some(&original),Some(text.epoch)));assert!(!chat.is_current(&text));
    assert!(chat.conversation("ollama").unwrap().busy);drop(lease);assert!(!chat.conversation("ollama").unwrap().busy);
}

#[test]
fn a_failed_archive_write_and_unreadable_library_never_discard_the_previous_dialogue() {
    let dir=std::env::temp_dir().join(format!("coucou-library-errors-{}",crate::assistant_memory::new_id()));let path=dir.join("conversations.json");
    let chat=Chat::persistent(path.clone());let t=chat.begin_cli("ollama",Arc::default()).unwrap();
    chat.commit(&t,json!({"role":"user","content":"preservar"}),json!({"role":"assistant","content":"sim"}),"preservar","sim");
    let id=chat.conversation("ollama").unwrap().id;
    std::fs::remove_file(&path).unwrap();std::fs::create_dir(&path).unwrap();
    assert!(chat.reset_provider("ollama").is_err());assert_eq!(chat.conversation("ollama").unwrap().id,id);assert_eq!(chat.history("ollama").len(),2);
    std::fs::remove_dir(&path).unwrap();std::fs::write(&path,b"{invalid library").unwrap();
    let unreadable=Chat::persistent(path.clone());assert!(unreadable.conversation("ollama").is_err());assert!(unreadable.reset_provider("ollama").is_err());
    assert!(unreadable.begin_cli("ollama",Arc::default()).is_err());assert_eq!(std::fs::read(&path).unwrap(),b"{invalid library");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn the_durable_public_archive_keeps_long_messages_and_more_than_eighty_messages() {
    let dir=std::env::temp_dir().join(format!("coucou-full-archive-{}",crate::assistant_memory::new_id()));let path=dir.join("conversations.json");
    let chat=Chat::persistent(path.clone());let answer="resposta completa ".repeat(1000);
    for n in 0..45 {
        let t=chat.begin_cli("ollama",Arc::default()).unwrap();let lease=chat.lease(&t);let question=format!("pergunta {n}");
        chat.commit_reply(&t,json!({"role":"user","content":question}),json!({"role":"assistant","content":answer}),&question,&answer).unwrap();drop(lease);
    }
    let original=chat.conversation("ollama").unwrap().id;assert_eq!(chat.history("ollama").len(),90);
    chat.reset_provider("ollama").unwrap();let restored=Chat::persistent(path);
    let archive=restored.read_conversation("ollama",&original).unwrap();assert_eq!(archive.messages.len(),90);assert_eq!(archive.messages[1]["content"],answer);
    restored.restore_conversation("ollama",&original).unwrap();let next=restored.begin_cli("ollama",Arc::default()).unwrap();
    assert!(next.history.len()<80);assert!(serde_json::to_vec(&next.history).unwrap().len()<=crate::assistant_memory::MAX_CONTEXT_BYTES);drop(restored.lease(&next));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_delivered_reply_with_a_save_warning_is_not_reported_as_an_unexecuted_send() {
    let dir=std::env::temp_dir().join(format!("coucou-save-retry-{}",crate::assistant_memory::new_id()));let path=dir.join("conversations.json");
    let chat=Chat::persistent(path.clone());let t=chat.begin_cli("codex",Arc::default()).unwrap();let lease=chat.lease(&t);
    chat.commit_reply(&t,json!({"role":"user","content":"first"}),json!({"role":"assistant","content":"one"}),"first","one").unwrap();drop(lease);
    let id=chat.conversation("codex").unwrap().id;let previous=std::fs::read(&path).unwrap();let backup=path.with_extension("backup");std::fs::rename(&path,&backup).unwrap();std::fs::create_dir(&path).unwrap();
    let t=chat.begin_cli("codex",Arc::default()).unwrap();let lease=chat.lease(&t);
    assert!(chat.commit_reply(&t,json!({"role":"user","content":"executed"}),json!({"role":"assistant","content":"done"}),"executed","done").is_ok());drop(lease);
    let view=chat.conversation("codex").unwrap();assert_eq!(view.id,id);assert_eq!(view.messages.len(),4);assert!(view.notice.is_some());assert_eq!(std::fs::read(&backup).unwrap(),previous);
    assert!(chat.reset_provider("codex").is_err());assert_eq!(chat.conversation("codex").unwrap().messages.len(),4);
    std::fs::remove_dir(&path).unwrap();std::fs::rename(&backup,&path).unwrap();
    let t=chat.begin_cli("codex",Arc::default()).unwrap();drop(chat.lease(&t));assert!(chat.conversation("codex").unwrap().notice.is_none());
    assert_eq!(Chat::persistent(path).history("codex").len(),4);std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn migration_of_a_v2_library_never_introduces_a_new_public_history_limit() {
    let dir=std::env::temp_dir().join(format!("coucou-v2-full-{}",crate::assistant_memory::new_id()));std::fs::create_dir_all(&dir).unwrap();let path=dir.join("conversations.json");
    let messages:Vec<_>=(0..122).map(|n|json!({"role":if n%2==0{"user"}else{"assistant"},"content":format!("mensagem {n}")})).collect();
    std::fs::write(&path,json!({"version":2,"pets":{"ollama":{"messages":messages,"session":null}}}).to_string()).unwrap();
    let chat=Chat::persistent(path.clone());let id=chat.conversation("ollama").unwrap().id;assert_eq!(chat.history("ollama").len(),122);chat.reset_provider("ollama").unwrap();
    assert_eq!(Chat::persistent(path.clone()).read_conversation("ollama",&id).unwrap().messages.len(),122);assert_eq!(serde_json::from_slice::<Value>(&std::fs::read(path).unwrap()).unwrap()["version"],4);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn reset_rejects_late_answers_but_switching_pets_keeps_owned_work() {
    let chat = Chat::default();
    let t = chat.begin("openai");
    chat.reset();
    chat.commit(&t, json!({"role":"user","content":"q"}), json!({"role":"assistant","content":"a"}), "q", "a");
    assert!(chat.begin("openai").first);

    let t = chat.begin("openai");
    let _other = chat.begin("google");
    chat.commit(&t, json!({"role":"user","content":"q"}), json!({"role":"assistant","content":"a"}), "q", "a");
    assert!(chat.begin("google").first);
    assert_eq!(chat.history("openai").len(),2);
}

#[test]
fn cli_sessions_belong_only_to_the_conversation_that_created_them() {
    let chat = Chat::default();
    let turn = chat.begin("codex");
    chat.remember_session(&turn, "owned-thread", "/tmp/my-project", false);
    let next = chat.begin("codex");
    assert_eq!(next.session.as_ref().unwrap().id, "owned-thread");
    assert!(!next.session.as_ref().unwrap().full_access);
    chat.cancel();
    assert!(!chat.is_current(&next));
    assert!(chat.begin("antigravity").session.is_none());
    chat.reset();
    assert!(chat.begin("codex").session.is_none());
}

#[test]
fn the_prompt_greets_by_first_name_and_claims_web_search_only_for_claude() {
    let p = system_prompt_for(Some("Louis"), true);
    assert!(p.starts_with("You are Mochi, Louis's personal AI assistant living at the top of their screen."));
    assert!(p.contains("web search access"));
    assert!(p.contains("light Markdown"));
    let p = system_prompt_for(None, false);
    assert!(p.starts_with("You are Mochi, a personal AI assistant living at the top of the user's screen."));
    assert!(!p.contains("web search"));
    assert!(p.contains("no web access"));
}

#[test]
fn explicit_files_go_with_every_question_but_window_context_is_first_only() {
    let file = ChatContext::File { name: "a.txt".into(), path: "/x/a.txt".into() };
    assert_eq!(plain_question(true, Some(&file), "why?"), "File: a.txt\n\nwhy?");
    assert_eq!(plain_question(false, Some(&file), "why?"), "File: a.txt\n\nwhy?");
    let win = ChatContext::Window { app_name: "Code".into(), title: "main.rs".into(), url: None };
    assert_eq!(plain_question(true, Some(&win), "q"), "Context — App: Code, Window: main.rs\n\nq");
    assert_eq!(plain_question(false, Some(&win), "q"), "q");
    assert_eq!(window_line("Edge", "Docs", Some("https://x.dev")), "Context — App: Edge, Window: Docs, URL: https://x.dev");
}

#[test]
fn the_model_comes_from_the_settings_or_the_provider_default() {
    let mut s = Settings::default();
    assert_eq!(model_for(&s, "anthropic"), claude::DEFAULT_MODEL);
    assert_eq!(model_for(&s, "openai"), openai_compat::provider("openai").unwrap().default_model);
    assert_eq!(model_for(&s, "ollama"), "@default");
    s.chat_models.insert("openai".into(), " gpt-x ".into());
    s.chat_models.insert("ollama".into(), "llama3.2".into());
    s.model = "claude-haiku-4-5".into();
    assert_eq!(model_for(&s, "openai"), "gpt-x");
    assert_eq!(model_for(&s, "ollama"), "llama3.2");
    assert_eq!(model_for(&s, "anthropic"), "claude-haiku-4-5");
}

#[test]
fn only_files_in_the_inbox_ride_along() {
    let base = std::env::temp_dir().join(format!("coucou-chat-ctx-{}", std::process::id()));
    let inbox = base.join("inbox");
    std::fs::create_dir_all(inbox.join("sub")).unwrap();
    std::fs::write(inbox.join("a.txt"), b"a").unwrap();
    std::fs::write(base.join("secret.txt"), b"s").unwrap();
    std::fs::write(inbox.join("sub").join("b.txt"), b"b").unwrap();
    assert!(is_inside(&inbox, &inbox.join("a.txt")));
    assert!(!is_inside(&inbox, &base.join("secret.txt")));
    assert!(!is_inside(&inbox, &inbox.join("..").join("secret.txt")));
    assert!(!is_inside(&inbox, &inbox.join("sub").join("b.txt")));
    assert!(!is_inside(&inbox, &inbox.join("missing.txt")));
    assert!(!is_inside(&inbox, &inbox));
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(base.join("secret.txt"), inbox.join("link.txt")).unwrap();
        assert!(!is_inside(&inbox, &inbox.join("link.txt")));
    }
    let _ = std::fs::remove_dir_all(&base);
}
struct TaskTransactionScratch(std::path::PathBuf);
impl TaskTransactionScratch {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "coucou-task-start-transaction-{}", crate::assistant_memory::new_id()));
        let mut builder = std::fs::DirBuilder::new();
        #[cfg(unix)] {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder.create(&path).unwrap();
        Self(path)
    }
    fn journal(&self) -> std::path::PathBuf { self.0.join("conversations.json") }
}
impl Drop for TaskTransactionScratch {
    fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
}

fn task_transaction_snapshot(chat: &Chat) -> Value {
    let all = chat.inner.lock().unwrap();
    let pets: serde_json::Map<String, Value> = all.pets.iter().map(|(provider, c)| (
        provider.clone(), json!({"saved":c.saved(),"native":c.native,"epoch":c.epoch,
            "pending":c.pending.is_some(),"active":c.active.is_some(),
            "liveText":c.live_text,"liveQuery":c.live_query})
    )).collect();
    json!({"next":all.next,"pets":pets,"archives":all.archives})
}

#[test]
fn task_start_write_failure_keeps_ram_parent_and_original_bytes_without_new_row() {
    for retry in [false, true] {
        let scratch = TaskTransactionScratch::new();
        let path = scratch.journal();
        let chat = Chat::persistent(path.clone());
        let parent = failed_task(&chat, Some("synthetic-session-b"), "synthetic B history");
        let turn = chat.begin_cli("codex", Arc::default()).unwrap();
        let _lease = chat.lease(&turn);
        let before = task_transaction_snapshot(&chat);
        let previous_bytes = std::fs::read(&path).unwrap();
        let backup = scratch.0.join("preserved-baseline.json");
        std::fs::rename(&path, &backup).unwrap();
        std::fs::create_dir(&path).unwrap(); // Deterministic rename obstruction.
        let result = chat.start_task(&turn, "synthetic new request", crate::native_test_path!("/tmp"), "codex",
            "fixture", if retry { Some(parent.id.as_str()) } else { None });
        assert!(result.is_err(), "journal failure must refuse task admission");
        assert_eq!(task_transaction_snapshot(&chat), before);
        assert_eq!(std::fs::read(&backup).unwrap(), previous_bytes);
        let rows = chat.tasks();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, parent.id);
        assert_eq!(rows[0].phase, "failed");
        assert!(rows[0].resumed_by.is_none());
        assert_eq!(std::fs::read_dir(&scratch.0).unwrap().count(), 2,
            "failed save must remove its own temporary file");
        assert_eq!(std::fs::read_dir(&path).unwrap().count(), 0);
    }
}

#[test]
fn task_conversation_origin_is_durable_before_startup_without_claiming_native_session() {
    let scratch = TaskTransactionScratch::new();
    let path = scratch.journal();
    let chat = Chat::persistent(path.clone());
    let parent = failed_task(&chat, Some("synthetic-session-b"), "synthetic B history");
    let b = chat.conversation_id("codex").unwrap();
    let history_b = chat.history("codex");
    let (_, reservation, _) = chat.reserve_task_resume(&parent.id).unwrap();
    let channel = reservation.channel();
    let turn = channel.begin_cli("codex", Arc::default()).unwrap();
    let lease = channel.lease(&turn);
    assert_eq!(turn.session.as_ref().unwrap().id, "synthetic-session-b");
    channel.start_task(&turn, "synthetic retry", crate::native_test_path!("/tmp"), "codex", "fixture",
        Some(&parent.id)).unwrap();
    let child = chat.tasks().into_iter()
        .find(|row| row.resumes.as_deref() == Some(parent.id.as_str())).unwrap();
    assert_eq!(child.conversation_id.as_deref(), Some(b.as_str()));
    assert!(child.session_id.is_none(), "an inherited turn is not a new native ACK");
    // No remember_session call occurs before this synthetic restart.
    drop(lease); drop(turn); drop(channel); drop(reservation); drop(chat);
    let restored = Chat::persistent(path);
    let recovered = restored.tasks().into_iter().find(|row| row.id == child.id).unwrap();
    assert_eq!(recovered.phase, "interrupted");
    assert_eq!(recovered.conversation_id.as_deref(), Some(b.as_str()));
    assert!(recovered.session_id.is_none());
    restored.reset_provider("codex").unwrap();
    failed_task(&restored, Some("synthetic-session-a"), "synthetic A history");
    let a = restored.conversation_id("codex").unwrap();
    let (_, reservation, changed) = restored.reserve_task_resume(&child.id).unwrap();
    assert!(changed);
    let channel = reservation.channel();
    let turn = channel.begin_cli("codex", Arc::default()).unwrap();
    let _lease = channel.lease(&turn);
    assert_eq!(restored.conversation_id("codex").unwrap(), b);
    assert_eq!(turn.history, history_b);
    assert_eq!(turn.session.as_ref().unwrap().id, "synthetic-session-b");
    assert_eq!(restored.read_conversation("codex", &a).unwrap().messages[0]["content"],
        "synthetic A history");
}

#[test]
fn exact_task_conversation_id_wins_over_ambiguous_native_id_and_missing_id_refuses() {
    let chat = Chat::default();
    let old = failed_task(&chat, Some("synthetic-shared-native"), "synthetic B history");
    let b = chat.conversation_id("codex").unwrap();
    chat.reset_provider("codex").unwrap();
    failed_task(&chat, Some("synthetic-shared-native"), "synthetic A history");
    let a = chat.conversation_id("codex").unwrap();
    // Both native IDs match. The persisted conversation ID is the exact origin.
    assert_eq!(old.conversation_id.as_deref(), Some(b.as_str()));
    let (_, reservation, changed) = chat.reserve_task_resume(&old.id).unwrap();
    assert!(changed);
    assert_eq!(chat.conversation_id("codex").unwrap(), b);
    assert_eq!(chat.read_conversation("codex", &a).unwrap().messages[0]["content"],
        "synthetic A history");
    drop(reservation);

    let chat = Chat::default();
    let old = failed_task(&chat, Some("synthetic-unique-native-b"), "synthetic B history");
    chat.reset_provider("codex").unwrap();
    failed_task(&chat, Some("synthetic-unique-native-a"), "synthetic A history");
    {
        let mut all = chat.inner.lock().unwrap();
        let row = all.pets.get_mut("codex").unwrap().tasks.iter_mut()
            .find(|row| row.id == old.id).unwrap();
        row.conversation_id = Some("synthetic-missing-origin".into());
    }
    let before = task_transaction_snapshot(&chat);
    // A valid legacy session could locate B, but must not override an explicit,
    // now-missing conversation identity and silently choose a different origin.
    assert!(chat.conversation_for_session("codex", "synthetic-unique-native-b").is_some());
    assert!(chat.reserve_task_resume(&old.id).is_err());
    assert_eq!(task_transaction_snapshot(&chat), before);
}

#[test]
fn legacy_task_without_conversation_id_keeps_unique_session_fallback_and_refuses_ambiguity() {
    for ambiguous in [false, true] {
        let chat = Chat::default();
        let old = failed_task(&chat, Some("synthetic-session-b"), "synthetic B history");
        let b = chat.conversation_id("codex").unwrap();
        chat.reset_provider("codex").unwrap();
        failed_task(&chat, Some(if ambiguous { "synthetic-session-b" } else {
            "synthetic-session-a" }), "synthetic A history");
        {
            let mut all = chat.inner.lock().unwrap();
            all.pets.get_mut("codex").unwrap().tasks.iter_mut()
                .find(|row| row.id == old.id).unwrap().conversation_id = None;
        }
        let before = task_transaction_snapshot(&chat);
        let result = chat.reserve_task_resume(&old.id);
        if ambiguous {
            assert!(result.is_err());
            assert_eq!(task_transaction_snapshot(&chat), before);
        } else {
            let (_, reservation, changed) = result.unwrap();
            assert!(changed);
            assert_eq!(chat.conversation_id("codex").unwrap(), b);
            let channel = reservation.channel();
            let turn = channel.begin_cli("codex", Arc::default()).unwrap();
            let _lease = channel.lease(&turn);
            assert_eq!(turn.session.as_ref().unwrap().id, "synthetic-session-b");
            assert_eq!(turn.history[0]["content"], "synthetic B history");
        }
    }
}

#[test]
fn legacy_task_with_neither_origin_gets_clean_context_and_archives_current_a() {
    let chat = Chat::default();
    let old = failed_task(&chat, None, "synthetic sessionless B");
    {
        let mut all = chat.inner.lock().unwrap();
        let row = all.pets.get_mut("codex").unwrap().tasks.iter_mut()
            .find(|row| row.id == old.id).unwrap();
        row.conversation_id = None;
        assert!(row.session_id.is_none());
    }
    chat.reset_provider("codex").unwrap();
    failed_task(&chat, Some("synthetic-session-a"), "synthetic A history");
    let a = chat.conversation_id("codex").unwrap();
    let (_, reservation, changed) = chat.reserve_task_resume(&old.id).unwrap();
    assert!(changed);
    let channel = reservation.channel();
    let turn = channel.begin_cli("codex", Arc::default()).unwrap();
    let _lease = channel.lease(&turn);
    assert_ne!(chat.conversation_id("codex").unwrap(), a);
    assert!(turn.session.is_none());
    assert!(turn.history.is_empty());
    assert_eq!(chat.read_conversation("codex", &a).unwrap().messages[0]["content"],
        "synthetic A history");
    let preserved = chat.tasks().into_iter().find(|row| row.id == old.id).unwrap();
    assert_eq!(preserved.phase, "failed");
    assert!(preserved.resumed_by.is_none());
}
