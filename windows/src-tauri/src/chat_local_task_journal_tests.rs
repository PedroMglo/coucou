use super::*;
use crate::local_tasks::{approval,types::*};
use std::{path::PathBuf,time::{Duration,Instant}};

fn task(chat:&Chat)->(ExecutionScope,TurnLease){
    let turn=chat.begin_cli("ollama",Arc::default()).unwrap();let lease=chat.lease(&turn);
    chat.start_task(&turn,"synthetic local task","/tmp","ollama","synthetic-tools",None).unwrap();
    let(task_id,cid)=chat.local_task_identity(&turn).unwrap();
    let mut policy=crate::pet_config::LocalExecution::default();policy.mode=crate::pet_config::LocalExecutionMode::Ask;
    (ExecutionScope{target:crate::session_chat::types::Target{pet_id:"ai_ollama".into(),provider:"ollama".into(),origin:crate::session_chat::types::Origin::Mochi,session_id:cid.clone(),conversation_id:Some(cid)},turn,task_id,model:"synthetic-tools".into(),base:reqwest::Url::parse("http://127.0.0.1:1/").unwrap(),deadline:Instant::now()+Duration::from_secs(10),policy,reasoning_effort:None},lease)
}
fn approved(scope:&ExecutionScope,ordinal:u8)->ApprovedCommand{
    let spec=approval::freeze(CommandInput{program:"/bin/true".into(),args:vec![],reason:"synthetic".into(),timeout_ms:Some(1000)},std::path::Path::new("/tmp"),&scope.policy).unwrap();
    ApprovedCommand::for_test(spec,&scope.task_id,&format!("step-{ordinal}"))
}
fn private_path()->PathBuf{std::env::temp_dir().join(format!("coucou-local-journal-{}-{}",std::process::id(),crate::assistant_memory::new_id())).join("library.json")}
fn corrupt(path:&std::path::Path){std::fs::remove_file(path).unwrap();std::fs::create_dir(path).unwrap();}
fn clean(path:&std::path::Path){let _=std::fs::remove_dir_all(path.parent().unwrap());}
fn finish(chat:&Chat,scope:&ExecutionScope,phase:LocalTerminal)->LocalCommit{chat.commit_local_terminal(scope,phase,json!({"role":"user","content":"public question"}),"public question","factual public answer").unwrap()}

#[test]fn attachment_records_follow_each_local_terminal_without_inventing_stopped_pairs(){
    for phase in [LocalTerminal::Done,LocalTerminal::Failed,LocalTerminal::Interrupted,LocalTerminal::Stopped]{
        let path=private_path();let chat=Chat::persistent(path.clone());let(scope,lease)=task(&chat);
        chat.capture_attachment_history(&scope.turn,vec![crate::attachment_history::Reference{id:"same-copy".into(),name:"synthetic.txt".into(),kind:"file".into(),size:3,entries:1,sequence:1}]).unwrap();
        if phase==LocalTerminal::Stopped{assert!(chat.cancel_task(&scope.task_id));}
        chat.commit_local_terminal(&scope,phase,json!({"role":"user","content":"prepared copy bytes"}),"public question","factual public answer").unwrap();
        drop(lease);let disk=crate::assistant_memory::load(&path).unwrap();let saved=&disk.pets["ollama"];let record=&saved.attachment_history[0];
        assert_eq!(record.task_id.as_deref(),Some(scope.task_id.as_str()));assert_eq!(record.phase,crate::attachment_history::Phase::terminal(phase.phase()).unwrap());assert_eq!(record.messages_added,if phase==LocalTerminal::Stopped{0}else{2});assert_eq!(saved.messages.len(),record.messages_added);
        let next=chat.begin_cli("ollama",Arc::default()).unwrap();
        let _lease=chat.lease(&next);
        assert_eq!(next.history,saved.messages);
        clean(&path);
    }
}
#[test]fn cancelled_admission_and_completion_cannot_mint_success(){
    let chat=Chat::default();let(scope,_lease)=task(&chat);chat.record_local_receipt(&scope,StepReceipt::proposed(1)).unwrap();
    assert!(chat.cancel_task(&scope.task_id));assert!(chat.admit_local_step(&scope,approved(&scope,1),&StepReceipt::proposed(1)).is_err());
    let committed=finish(&chat,&scope,LocalTerminal::Done);assert_eq!(committed.phase,LocalTerminal::Stopped);assert!(committed.text.contains("interrompida"));assert!(chat.history("ollama").is_empty());assert_eq!(chat.tasks()[0].phase,"stopped");assert!(!chat.tasks()[0].result.contains("factual public answer"));
}
#[test]fn durable_starting_is_required_and_permit_can_only_be_issued_once(){
    let chat=Chat::default();let(scope,_lease)=task(&chat);let receipt=StepReceipt::proposed(1);
    assert!(chat.admit_local_step(&scope,approved(&scope,1),&receipt).is_err());chat.record_local_receipt(&scope,receipt.clone()).unwrap();
    let permit=chat.admit_local_step(&scope,approved(&scope,1),&receipt).unwrap();assert_eq!(chat.tasks()[0].local_execution[0].state,ReceiptState::Starting);assert!(chat.admit_local_step(&scope,approved(&scope,1),&receipt).is_err());drop(permit);
}
#[test]fn starting_write_failure_grants_no_permit_and_keeps_proposal_in_ram(){
    let path=private_path();let chat=Chat::persistent(path.clone());let(scope,_lease)=task(&chat);let r=StepReceipt::proposed(1);chat.record_local_receipt(&scope,r.clone()).unwrap();corrupt(&path);
    assert!(chat.admit_local_step(&scope,approved(&scope,1),&r).is_err());assert_eq!(chat.tasks()[0].local_execution[0].state,ReceiptState::Proposed);clean(&path);
}
#[test]fn result_write_failure_retains_effects_and_blocks_next_admission(){
    let path=private_path();let chat=Chat::persistent(path.clone());let(scope,_lease)=task(&chat);let mut r=StepReceipt::proposed(1);chat.record_local_receipt(&scope,r.clone()).unwrap();let _permit=chat.admit_local_step(&scope,approved(&scope,1),&r).unwrap();
    r.started_at=Some(1);r.finish(ReceiptState::Exited,None);r.exit_code=Some(0);corrupt(&path);
    assert!(!chat.record_local_receipt(&scope,r).unwrap());assert_eq!(chat.tasks()[0].local_execution[0].state,ReceiptState::Exited);assert!(chat.conversation("ollama").unwrap().notice.is_some());
    assert!(chat.record_local_receipt(&scope,StepReceipt::proposed(2)).is_err());let committed=finish(&chat,&scope,LocalTerminal::Failed);assert!(!committed.durable);assert_eq!(chat.tasks()[0].phase,"failed");assert!(chat.reserve_task_resume(&scope.task_id).is_err());clean(&path);
}
#[test]fn restart_preserves_local_receipts_but_never_replays_starting(){
    let path=private_path();let chat=Chat::persistent(path.clone());let(scope,lease)=task(&chat);let r=StepReceipt::proposed(1);chat.record_local_receipt(&scope,r.clone()).unwrap();let permit=chat.admit_local_step(&scope,approved(&scope,1),&r).unwrap();drop(permit);drop(lease);drop(chat);
    let restored=Chat::persistent(path.clone());let old=&restored.tasks()[0];assert_eq!(old.backend,"ollama");assert_eq!(old.phase,"interrupted");assert_eq!(old.local_execution[0].state,ReceiptState::Unknown);assert_eq!(old.local_execution[0].cause,Some(ReceiptCause::CrashDuringStart));assert!(old.session_id.is_none());clean(&path);
}
#[test]fn local_result_and_public_failure_commit_together_without_tool_data(){
    let chat=Chat::default();let(scope,_lease)=task(&chat);let mut r=StepReceipt::proposed(1);chat.record_local_receipt(&scope,r.clone()).unwrap();r.finish(ReceiptState::Exited,None);r.exit_code=Some(0);chat.record_local_receipt(&scope,r).unwrap();
    let committed=finish(&chat,&scope,LocalTerminal::Failed);assert!(committed.durable);let task=&chat.tasks()[0];assert_eq!(task.phase,"failed");assert_eq!(task.local_execution[0].state,ReceiptState::Exited);assert_eq!(chat.history("ollama").len(),2);assert!(!serde_json::to_string(task).unwrap().contains("/bin/true"));assert!(!chat.cancel_task(&scope.task_id));
}
#[test]fn wrong_target_or_epoch_cannot_consume_a_proposal(){
    let chat=Chat::default();let(mut scope,_lease)=task(&chat);chat.record_local_receipt(&scope,StepReceipt::proposed(1)).unwrap();scope.target.pet_id="agent_codex".into();assert!(chat.admit_local_step(&scope,approved(&scope,1),&StepReceipt::proposed(1)).is_err());scope.target.pet_id="ai_ollama".into();scope.turn.epoch+=1;assert!(chat.record_local_receipt(&scope,StepReceipt::proposed(2)).is_err());
}
#[test]fn cancelled_turn_cannot_start_or_retire_a_task(){let chat=Chat::default();let turn=chat.begin_cli("ollama",Arc::default()).unwrap();let _lease=chat.lease(&turn);chat.cancel_provider("ollama");assert!(chat.start_task(&turn,"synthetic","/tmp","ollama","synthetic",None).is_err());assert!(chat.tasks().is_empty());}
#[test]fn accepted_stop_racing_local_completion_never_becomes_done(){
    for _ in 0..40{let chat=Chat::default();let(scope,_lease)=task(&chat);let barrier=Arc::new(std::sync::Barrier::new(2));let worker={let chat=chat.clone();let scope=scope.clone();let barrier=barrier.clone();std::thread::spawn(move||{barrier.wait();finish(&chat,&scope,LocalTerminal::Done)})};barrier.wait();let cancelled=chat.cancel_task(&scope.task_id);let completed=worker.join().unwrap();assert_eq!(completed.phase,if cancelled{LocalTerminal::Stopped}else{LocalTerminal::Done});}
}
#[test]fn capability_metadata_is_transient_and_is_never_an_execution_grant(){let chat=Chat::default();let(scope,_lease)=task(&chat);assert!(chat.local_capability_changed(&scope.turn,"synthetic",false));assert!(!chat.local_capability_changed(&scope.turn,"synthetic",false));let view=serde_json::to_value(chat.conversation("ollama").unwrap()).unwrap();assert_eq!(view["localExecution"]["tools"],false);assert_eq!(view["localExecution"]["model"],"synthetic");assert!(chat.tasks()[0].local_execution.is_empty());}
#[test]fn captured_effort_is_saved_in_the_start_transaction_and_survives_restart(){let path=private_path();let chat=Chat::persistent(path.clone());let turn=chat.begin_cli("ollama",Arc::default()).unwrap();let lease=chat.lease(&turn);chat.start_local_task(&turn,"synthetic","/tmp","same-model:tag",None,Some("none")).unwrap();let task=&chat.tasks()[0];assert_eq!(task.model,"same-model:tag");assert_eq!(task.local_reasoning_effort.as_deref(),Some("none"));drop(lease);drop(chat);let restored=Chat::persistent(path.clone());assert_eq!(restored.tasks()[0].local_reasoning_effort.as_deref(),Some("none"));clean(&path);}
