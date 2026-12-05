use super::*;
#[test]fn stale_metadata_cannot_cancel_a_later_voice_turn_sharing_the_stop_token(){
 let chat=Chat::default();let stop=Arc::new(AtomicBool::new(false));let first=chat.begin_with_cancel("codex",stop.clone());chat.commit(&first,json!({"role":"user","content":"first"}),json!({"role":"assistant","content":"done"}),"first","done").unwrap();
 let second=chat.begin_with_cancel("codex",stop.clone());assert!(!chat.is_current(&first));assert!(!stop.load(Ordering::Acquire));let stale=chat.lease(&first);drop(stale);assert!(chat.is_current(&second));assert!(!stop.load(Ordering::Acquire));
}
