use super::*;
use crate::local_tasks::types::*;
use std::{path::PathBuf,time::{Duration,Instant}};

fn scope(chat:&Chat,query:&str)->(ExecutionScope,TurnLease){
    let turn=chat.begin_cli("ollama",Arc::default()).unwrap();let lease=chat.lease(&turn);
    chat.start_task(&turn,query,crate::native_test_path!("/tmp"),"ollama","synthetic-tools",None).unwrap();
    let(task_id,cid)=chat.local_task_identity(&turn).unwrap();
    (ExecutionScope{target:crate::session_chat::types::Target{pet_id:"ai_ollama".into(),provider:"ollama".into(),origin:crate::session_chat::types::Origin::Mochi,session_id:cid.clone(),conversation_id:Some(cid)},turn,task_id,model:"synthetic-tools".into(),base:reqwest::Url::parse("http://127.0.0.1:1/").unwrap(),deadline:Instant::now()+Duration::from_secs(10),policy:crate::pet_config::LocalExecution::default(),reasoning_effort:None},lease)
}
fn stop(chat:&Chat,scope:&ExecutionScope)->LocalCommit{
    assert!(chat.cancel_task(&scope.task_id));
    chat.commit_local_terminal(scope,LocalTerminal::Done,json!({"role":"user","content":"not model-observed"}),"not model-observed","must never be completed").unwrap()
}
fn path()->PathBuf{std::env::temp_dir().join(format!("coucou-stop-notice-{}",crate::assistant_memory::new_id())).join("library.json")}
fn clean(path:&std::path::Path){std::fs::remove_dir_all(path.parent().unwrap()).unwrap();}

#[test]fn stopped_chat_exposes_original_request_without_minting_a_dialogue_or_success(){
    let chat=Chat::default();let(s,lease)=scope(&chat,"Preserve this original request");
    let mut proposed=StepReceipt::proposed(1);chat.record_local_receipt(&s,proposed.clone()).unwrap();
    let committed=stop(&chat,&s);assert_eq!(committed.phase,LocalTerminal::Stopped);drop(lease);
    let before=serde_json::to_value(chat.tasks()).unwrap();let view=chat.conversation("ollama").unwrap();
    let notice=view.task_notice.as_ref().unwrap();
    assert!(!view.busy);assert_eq!(notice.query,"Preserve this original request");assert_eq!(notice.task_id,s.task_id);
    assert_eq!(notice.conversation_id,s.target.session_id);assert_eq!(notice.provider,"ollama");assert_eq!(notice.phase,"stopped");
    assert!(view.notice.as_ref().unwrap().contains("interrompido"));assert!(view.messages.is_empty());assert!(chat.history("ollama").is_empty());
    assert!(chat.inner.lock().unwrap().pets["ollama"].native.is_empty());
    let wire=serde_json::to_value(&view).unwrap();assert_eq!(wire["taskNotice"]["taskId"],s.task_id);assert_eq!(wire["taskNotice"]["query"],notice.query);
    assert_eq!(serde_json::to_value(chat.tasks()).unwrap(),before,"Snapshot projection cannot mutate receipts/tasks");
    proposed.finish(ReceiptState::Skipped,None);assert_eq!(chat.tasks()[0].local_execution[0].state,proposed.state);
}
#[test]fn deadline_and_failed_notices_keep_their_canonical_task_phase(){
    for phase in [LocalTerminal::Interrupted,LocalTerminal::Failed]{
        let chat=Chat::default();let(s,lease)=scope(&chat,"original question");
        chat.commit_local_terminal(&s,phase,json!({"role":"user","content":"original question"}),"original question","factual failure notice").unwrap();drop(lease);
        let view=chat.conversation("ollama").unwrap();let n=view.task_notice.unwrap();
        assert_eq!(n.phase,phase.phase());assert_eq!(n.query,"original question");assert_ne!(n.phase,"done");
    }
}
#[test]fn new_plain_reply_never_inherits_an_older_stopped_task_or_model(){
    let chat=Chat::default();let(s,lease)=scope(&chat,"old tools request");stop(&chat,&s);drop(lease);
    let turn=chat.begin_cli("ollama",Arc::default()).unwrap();let lease=chat.lease(&turn);
    assert!(chat.conversation("ollama").unwrap().task_notice.is_none(),"Old status cannot label a busy plain turn");
    chat.commit_observed_reply(&turn,json!({"role":"user","content":"new plain request"}),json!({"role":"assistant","content":"new plain answer"}),"new plain request","new plain answer").unwrap();drop(lease);
    let view=chat.conversation("ollama").unwrap();assert!(view.task_notice.is_none());assert!(view.notice.is_none());
    assert_eq!(view.messages[0]["content"],"new plain request");assert_eq!(chat.tasks()[0].phase,"stopped");
}
#[test]fn empty_stopped_dialogue_archives_and_reads_its_own_status_without_selecting_it(){
    let chat=Chat::default();let(s,lease)=scope(&chat,"request A");stop(&chat,&s);drop(lease);
    let a=s.target.session_id;chat.reset_provider("ollama").unwrap();let b=chat.conversation_id("ollama").unwrap();assert_ne!(a,b);
    assert!(chat.conversation("ollama").unwrap().task_notice.is_none());
    let archived=chat.read_conversation("ollama",&a).unwrap();assert_eq!(archived.task_notice.unwrap().query,"request A");
    assert_eq!(chat.conversation_id("ollama").unwrap(),b,"Reading the notice cannot restore A");
    let restored=chat.restore_conversation("ollama",&a).unwrap();assert_eq!(restored.task_notice.unwrap().task_id,s.task_id);
}
#[test]fn task_notice_and_empty_archive_survive_disk_reload_without_replay(){
    let path=path();let chat=Chat::persistent(path.clone());let(s,lease)=scope(&chat,"saved stopped request");stop(&chat,&s);drop(lease);
    let a=s.target.session_id;chat.reset_provider("ollama").unwrap();let b=chat.conversation_id("ollama").unwrap();drop(chat);
    let restored=Chat::persistent(path.clone());assert_eq!(restored.conversation_id("ollama").unwrap(),b);
    let view=restored.read_conversation("ollama",&a).unwrap();assert!(!view.busy);assert!(view.messages.is_empty());
    assert_eq!(view.task_notice.unwrap().query,"saved stopped request");assert_eq!(restored.tasks()[0].phase,"stopped");
    clean(&path);
}
#[test]fn save_failure_keeps_both_the_stop_status_and_the_persistence_warning(){
    let path=path();let chat=Chat::persistent(path.clone());let(s,lease)=scope(&chat,"request survives blocked disk");
    std::fs::remove_file(&path).unwrap();std::fs::create_dir(&path).unwrap();
    let committed=stop(&chat,&s);assert!(!committed.durable);drop(lease);
    let view=chat.conversation("ollama").unwrap();let notice=view.notice.unwrap();
    assert!(notice.contains("interrompido"));assert!(notice.contains("guardar"));assert_eq!(view.task_notice.unwrap().query,"request survives blocked disk");
    assert!(view.messages.is_empty());assert_eq!(chat.tasks()[0].phase,"stopped");clean(&path);
}
#[test]fn failed_new_task_write_does_not_replace_the_previous_canonical_reference(){
    let path=path();let chat=Chat::persistent(path.clone());let(s,lease)=scope(&chat,"previous stored request");stop(&chat,&s);drop(lease);
    let before=chat.inner.lock().unwrap().pets["ollama"].task_notice_id.clone();
    let turn=chat.begin_cli("ollama",Arc::default()).unwrap();let lease=chat.lease(&turn);
    std::fs::remove_file(&path).unwrap();std::fs::create_dir(&path).unwrap();
    assert!(chat.start_task(&turn,"new unpersisted task",crate::native_test_path!("/tmp"),"ollama","different-model",None).is_err());
    assert_eq!(chat.inner.lock().unwrap().pets["ollama"].task_notice_id,before);assert_eq!(chat.tasks().len(),1);
    drop(lease);assert_eq!(chat.conversation("ollama").unwrap().task_notice.unwrap().task_id,s.task_id);clean(&path);
}
#[test]fn foreign_missing_duplicate_and_completed_task_references_cannot_supply_a_notice(){
    let chat=Chat::default();let(s,lease)=scope(&chat,"only this request");stop(&chat,&s);drop(lease);
    let tasks=chat.tasks();let id=Some(s.task_id.as_str());let cid=&s.target.session_id;
    assert!(project_task_notice("codex",cid,id,&tasks).is_none());
    assert!(project_task_notice("ollama","another-cid",id,&tasks).is_none());
    assert!(project_task_notice("ollama",cid,Some("missing"),&tasks).is_none());
    assert!(project_task_notice("ollama",cid,None,&tasks).is_none());
    assert!(project_task_notice("ollama",cid,id,&[tasks[0].clone(),tasks[0].clone()]).is_none());
    let mut done=tasks.clone();done[0].phase="done".into();assert!(project_task_notice("ollama",cid,id,&done).is_none());
    done[0].phase="stopped".into();done[0].resumed_by=Some("new-task".into());assert!(project_task_notice("ollama",cid,id,&done).is_none());
}
#[test]fn legacy_library_without_a_reference_does_not_guess_its_last_task(){
    let chat=Chat::default();let(s,lease)=scope(&chat,"old journal request");stop(&chat,&s);drop(lease);
    let mut saved=chat.inner.lock().unwrap().pets["ollama"].saved();saved.task_notice_id=None;
    let legacy=serde_json::to_value(&saved).unwrap();assert!(legacy.get("task_notice_id").is_none());
    let restored:SavedConversation=serde_json::from_value(legacy).unwrap();assert!(Conversation::from_saved(restored).view("ollama").task_notice.is_none());
}
#[test]fn recovery_projects_only_the_referenced_interrupted_task(){
    let path=path();let chat=Chat::persistent(path.clone());let(s,_lease)=scope(&chat,"in-flight original request");
    let recovered=Chat::persistent(path.clone());let view=recovered.conversation("ollama").unwrap();
    assert!(!view.busy);let n=view.task_notice.unwrap();assert_eq!(n.task_id,s.task_id);assert_eq!(n.phase,"interrupted");assert_eq!(n.query,"in-flight original request");clean(&path);
}
#[test]fn journal_retention_clears_archived_dangling_references_without_rebinding(){
    let chat=Chat::default();let(s,lease)=scope(&chat,"old archived request");stop(&chat,&s);drop(lease);let a=s.target.session_id;chat.reset_provider("ollama").unwrap();
    for _ in 0..10{
        let(s,lease)=scope(&chat,"new bounded task");
        chat.commit_local_terminal(&s,LocalTerminal::Done,json!({"role":"user","content":"q"}),"q","a").unwrap();drop(lease);
    }
    assert_eq!(chat.tasks().len(),10);assert!(chat.read_conversation("ollama",&a).unwrap().task_notice.is_none());
    assert!(chat.inner.lock().unwrap().archives["ollama"].iter().find(|c|c.id==a).unwrap().task_notice_id.is_none());
}
