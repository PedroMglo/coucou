use super::*;
const OWNER:&str="integration_github";
fn saved()->Chat{
 let chat=Chat::default();let mut c=Conversation::default();c.identify();
 c.plain=vec![json!({"role":"user","content":"old GitHub question"}),json!({"role":"assistant","content":"old GitHub answer"})];
 let mut task=crate::assistant_tasks::Task::new(OWNER,"old task",crate::native_test_path!("/tmp"),"codex","model",1);
 task.recover();task.conversation_id=Some(c.id.clone());c.tasks.push(task);
 chat.inner.lock().unwrap().pets.insert(OWNER.into(),c);chat
}
#[test]fn retired_work_is_rejected_without_changing_legacy_conversation_or_task(){
 let chat=saved();let before=serde_json::to_value(chat.conversation(OWNER).unwrap()).unwrap();
 let tasks=serde_json::to_value(chat.tasks()).unwrap();let id=chat.tasks()[0].id.clone();
 assert!(chat.reserve_conversation(OWNER,None).is_err());
 assert!(chat.check_admission(OWNER).is_err());
 assert!(chat.begin_cli(OWNER,Arc::default()).is_err());
 assert!(chat.reserve_task_resume(&id).is_err());
 assert_eq!(serde_json::to_value(chat.conversation(OWNER).unwrap()).unwrap(),before);
 assert_eq!(serde_json::to_value(chat.tasks()).unwrap(),tasks);
 assert_eq!(chat.history(OWNER).len(),2);assert_eq!(chat.conversations(OWNER,"").unwrap().len(),1);
 assert!(chat.reserve_conversation("codex",None).is_ok());assert!(chat.reserve_conversation("copilot",None).is_ok());
}
#[test]fn retired_model_queries_fail_before_any_native_provider_lookup(){
 let settings=Settings::default();
 let result=tauri::async_runtime::block_on(models(&settings,OWNER));
 assert!(result.unwrap_err().contains("temporariamente"));
 let result=tauri::async_runtime::block_on(crate::cli_chat::resolve_model(&settings,OWNER,"@fast"));
 assert!(result.unwrap_err().contains("temporariamente"));
}
