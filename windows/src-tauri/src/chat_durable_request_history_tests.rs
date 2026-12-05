use super::*;
use std::path::{Path,PathBuf};
fn path()->PathBuf{std::env::temp_dir().join(format!("coucou-request-history-{}",crate::assistant_memory::new_id())).join("library.json")}
fn clean(path:&Path){std::fs::remove_dir_all(path.parent().unwrap()).unwrap();}
fn stopped(chat:&Chat,provider:&str,backend:&str,query:&str)->(String,String){
    let turn=chat.begin_cli(provider,Arc::default()).unwrap();let lease=chat.lease(&turn);
    chat.start_task(&turn,query,crate::native_test_path!("/tmp"),backend,"synthetic-fixture",None).unwrap();
    let c=chat.inner.lock().unwrap().pets[provider].saved();let id=c.tasks.last().unwrap().id.clone();
    assert!(chat.task_update(&turn,"stopped","factual lifecycle only"));drop(lease);(c.id,id)
}
fn plain(chat:&Chat,provider:&str){
    let turn=chat.begin_cli(provider,Arc::default()).unwrap();let lease=chat.lease(&turn);
    chat.commit_observed_reply(&turn,json!({"role":"user","content":"plain request"}),json!({"role":"assistant","content":"real synthetic model reply"}),"plain request","real synthetic model reply").unwrap();drop(lease);
}
#[test]fn full_original_request_roundtrips_without_an_assistant_or_model_context(){
    let path=path();let chat=Chat::persistent(path.clone());let query=format!("Original PT/中文\n{}","á".repeat(6500));
    let(cid,id)=stopped(&chat,"ollama","ollama",&query);drop(chat);
    let chat=Chat::persistent(path.clone());let view=chat.read_conversation("ollama",&cid).unwrap();
    assert!(view.messages.is_empty());assert!(chat.history("ollama").is_empty());
    let event=&view.request_history[0];assert_eq!(event.query,query);assert_eq!(event.task_id,id);assert_eq!(event.phase,"stopped");
    assert_eq!(event.pet_id,"ai_ollama");assert_eq!(event.source,"captured");assert_eq!(event.message_index,Some(0));assert_eq!(event.messages_added,Some(0));
    assert_eq!(chat.tasks()[0].query.chars().count(),4000,"Bounded receipts keep their existing contract");
    let turn=chat.begin_cli("ollama",Arc::default()).unwrap();assert!(turn.history.is_empty());drop(chat.lease(&turn));
    assert_eq!(serde_json::to_value(view).unwrap()["requestHistory"][0]["query"],query);
    clean(&path);
}
#[test]fn sixteen_stops_survive_plain_success_and_ten_receipt_retention_in_order(){
    let path=path();let chat=Chat::persistent(path.clone());
    for i in 0..16{stopped(&chat,"ollama","ollama",&format!("interrupted original {i}"));if i==5{plain(&chat,"ollama");}}
    let before=chat.conversation("ollama").unwrap();assert_eq!(before.request_history.len(),16);assert_eq!(chat.tasks().len(),10);
    assert_eq!(before.messages.len(),2);assert!(chat.inner.lock().unwrap().pets["ollama"].native.len()==2);
    for(i,event)in before.request_history.iter().enumerate(){assert_eq!(event.sequence,i as u64+1);assert_eq!(event.query,format!("interrupted original {i}"));assert_eq!(event.message_index,Some(if i<=5{0}else{2}));assert_eq!(event.phase,"stopped");}
    plain(&chat,"ollama");assert!(chat.conversation("ollama").unwrap().task_notice.is_none());drop(chat);
    let restored=Chat::persistent(path.clone());let after=restored.conversation("ollama").unwrap();assert_eq!(after.request_history,before.request_history);assert_eq!(after.messages.len(),4);clean(&path);
}
#[test]fn archived_request_outlives_pruned_task_and_reading_it_never_selects_or_replays_it(){
    let chat=Chat::default();let(cid,old)=stopped(&chat,"codex","codex","archived original");chat.reset_provider("codex").unwrap();
    for i in 0..11{stopped(&chat,"codex","codex",&format!("new {i}"));}
    assert!(!chat.tasks().iter().any(|t|t.id==old));let current=chat.conversation_id("codex").unwrap();
    let before=serde_json::to_value(chat.tasks()).unwrap();let archived=chat.read_conversation("codex",&cid).unwrap();
    assert!(archived.task_notice.is_none());assert_eq!(archived.request_history[0].query,"archived original");assert!(archived.messages.is_empty());
    assert_eq!(chat.conversation_id("codex").unwrap(),current);assert_eq!(serde_json::to_value(chat.tasks()).unwrap(),before);
    assert_eq!(chat.restore_conversation("codex",&cid).unwrap().request_history,archived.request_history);
}
#[test]fn logical_pet_ownership_is_kept_separate_from_its_gravity_engine(){
    let chat=Chat::default();let(cid,_)=stopped(&chat,"gemini-cli","antigravity","gemini origin");stopped(&chat,"antigravity","antigravity","gravity origin");
    let view=chat.read_conversation("gemini-cli",&cid).unwrap();let event=&view.request_history[0];
    assert_eq!(event.provider,"gemini-cli");assert_eq!(event.pet_id,crate::pet_config::pet_id("gemini-cli").unwrap());assert_eq!(event.conversation_id,cid);
    assert!(chat.read_conversation("antigravity",&cid).is_err());assert_eq!(chat.conversation("antigravity").unwrap().request_history[0].query,"gravity origin");
}
#[test]fn late_terminal_callback_from_a_cannot_relabel_b(){
    let chat=Chat::default();let a=chat.begin_cli("codex",Arc::default()).unwrap();let lease=chat.lease(&a);
    chat.start_task(&a,"A",crate::native_test_path!("/tmp"),"codex","fixture",None).unwrap();chat.task_update(&a,"stopped","");drop(lease);
    let b=chat.begin_cli("codex",Arc::default()).unwrap();let lease=chat.lease(&b);chat.start_task(&b,"B",crate::native_test_path!("/tmp"),"codex","fixture",None).unwrap();
    let before=chat.conversation("codex").unwrap().request_history;
    assert!(!chat.task_update(&a,"failed","late A"));assert_eq!(chat.conversation("codex").unwrap().request_history,before);drop(lease);
}
#[test]fn failed_start_write_does_not_publish_an_unstarted_request(){
    let path=path();let chat=Chat::persistent(path.clone());stopped(&chat,"ollama","ollama","stored original");
    let turn=chat.begin_cli("ollama",Arc::default()).unwrap();let lease=chat.lease(&turn);let before=chat.conversation("ollama").unwrap().request_history;
    std::fs::remove_file(&path).unwrap();std::fs::create_dir(&path).unwrap();
    assert!(chat.start_task(&turn,"must not become history",crate::native_test_path!("/tmp"),"ollama","fixture",None).is_err());
    assert_eq!(chat.conversation("ollama").unwrap().request_history,before);assert_eq!(chat.tasks().len(),1);drop(lease);clean(&path);
}
#[test]fn terminal_write_failure_retains_factual_history_and_blocks_reset_until_flush(){
    let path=path();let chat=Chat::persistent(path.clone());let turn=chat.begin_cli("codex",Arc::default()).unwrap();let lease=chat.lease(&turn);
    chat.start_task(&turn,"stopped despite disk failure",crate::native_test_path!("/tmp"),"codex","fixture",None).unwrap();
    std::fs::remove_file(&path).unwrap();std::fs::create_dir(&path).unwrap();
    assert!(chat.task_update(&turn,"stopped",""));drop(lease);
    let view=chat.conversation("codex").unwrap();assert_eq!(view.request_history[0].phase,"stopped");assert!(view.notice.unwrap().contains("guardar"));assert!(chat.reset_provider("codex").is_err());
    std::fs::remove_dir(&path).unwrap();chat.reset_provider("codex").unwrap();drop(chat);
    let restored=Chat::persistent(path.clone());let archive=&restored.inner.lock().unwrap().archives["codex"][0];assert_eq!(archive.request_history[0].query,"stopped despite disk failure");clean(&path);
}
#[test]fn explicit_resume_keeps_old_outcome_and_full_original_query_as_a_new_record(){
    let path=path();let chat=Chat::persistent(path.clone());let query="Original".repeat(900);let(_,id)=stopped(&chat,"ollama","ollama",&query);drop(chat);
    let chat=Chat::persistent(path.clone());let(_,reservation,_)=chat.reserve_task_resume(&id).unwrap();let channel=reservation.channel();
    let turn=channel.begin_cli("ollama",Arc::default()).unwrap();let lease=channel.lease(&turn);
    channel.start_task(&turn,"resume envelope is not the original request",crate::native_test_path!("/tmp"),"ollama","fixture",Some(&id)).unwrap();
    let view=chat.conversation("ollama").unwrap();assert_eq!(view.request_history.len(),2);assert_eq!(view.request_history[0].phase,"stopped");
    assert_eq!(view.request_history[1].phase,"pending");assert_eq!(view.request_history[1].query,query);assert_ne!(view.request_history[0].task_id,view.request_history[1].task_id);
    assert!(turn.history.is_empty());drop(lease);drop(reservation);clean(&path);
}
#[test]fn crash_recovery_works_even_without_a_retained_task(){
    let path=path();let chat=Chat::persistent(path.clone());let turn=chat.begin_cli("codex",Arc::default()).unwrap();let lease=chat.lease(&turn);
    chat.start_task(&turn,"crash original",crate::native_test_path!("/tmp"),"codex","fixture",None).unwrap();
    let mut saved=chat.inner.lock().unwrap().pets["codex"].saved();saved.tasks.clear();saved.task_notice_id=None;
    crate::assistant_memory::save(&path,&crate::assistant_memory::Library{pets:HashMap::from([("codex".into(),saved)]),..Default::default()}).unwrap();
    let restored=Chat::persistent(path.clone());let view=restored.conversation("codex").unwrap();assert!(!view.busy);assert!(restored.tasks().is_empty());
    assert_eq!(view.request_history[0].phase,"interrupted");assert_eq!(view.request_history[0].query,"crash original");assert!(view.messages.is_empty());drop(lease);clean(&path);
}
#[test]fn legacy_seeding_requires_explicit_unique_cid_and_does_not_guess_message_position(){
    let path=path();let chat=Chat::persistent(path.clone());let(cid,_)=stopped(&chat,"codex","codex","retained legacy query");
    let mut saved=chat.inner.lock().unwrap().pets["codex"].saved();saved.request_history.clear();saved.task_notice_id=None;
    let library=crate::assistant_memory::Library{pets:HashMap::from([("codex".into(),saved.clone())]),..Default::default()};crate::assistant_memory::save(&path,&library).unwrap();
    let view=Chat::persistent(path.clone()).read_conversation("codex",&cid).unwrap();let record=&view.request_history[0];assert_eq!(record.source,"taskJournal");assert!(record.message_index.is_none());assert!(record.messages_added.is_none());
    saved.tasks[0].conversation_id=None;crate::assistant_memory::save(&path,&crate::assistant_memory::Library{pets:HashMap::from([("codex".into(),saved)]),..Default::default()}).unwrap();
    assert!(Chat::persistent(path.clone()).conversation("codex").unwrap().request_history.is_empty());clean(&path);
}
#[test]fn summary_search_finds_stopped_requests_without_changing_public_message_count(){
    let chat=Chat::default();stopped(&chat,"codex","codex","first stopped original");plain(&chat,"codex");stopped(&chat,"codex","codex","latest interrupted original");
    let summaries=chat.conversations("codex","first stopped original").unwrap();assert_eq!(summaries.len(),1);assert_eq!(summaries[0].title,"first stopped original");assert_eq!(summaries[0].preview,"latest interrupted original");assert_eq!(summaries[0].message_count,2);
}
