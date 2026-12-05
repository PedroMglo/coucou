//! Tauri commands for chat conversations (fork-only; registered in lib.rs).

use crate::*;

#[tauri::command]
pub(crate) async fn chat_cancel(chat: State<'_,Chat>, provider: Option<String>,conversation_id:Option<String>,turn:Option<u64>)->Result<bool,String> {
    let chat=chat.inner().clone();tauri::async_runtime::spawn_blocking(move||{
    if let Some(provider)=provider {chat.cancel_conversation(&provider,conversation_id.as_deref(),turn)} else {chat.cancel();true}
    }).await.map_err(|_|"Não foi possível confirmar a interrupção.".to_string())
}

#[tauri::command]
pub(crate) async fn chat_history(chat: State<'_,Chat>, provider:String)->Result<Vec<serde_json::Value>,String> {let chat=chat.inner().clone();tauri::async_runtime::spawn_blocking(move||chat.history(&provider)).await.map_err(|_|"Não foi possível consultar o histórico.".to_string())}

#[tauri::command]
pub(crate) async fn chat_conversation(chat:State<'_,Chat>,provider:String)->Result<chat::ConversationView,String> {let chat=chat.inner().clone();tauri::async_runtime::spawn_blocking(move||chat.conversation(&provider)).await.map_err(|_|"Não foi possível consultar a conversa.".to_string())?}

#[tauri::command]
pub(crate) async fn chat_read_conversation(chat:State<'_,Chat>,provider:String,id:String)->Result<chat::ConversationView,String> {let chat=chat.inner().clone();tauri::async_runtime::spawn_blocking(move||chat.read_conversation(&provider,&id)).await.map_err(|_|"Não foi possível consultar a conversa.".to_string())?}

#[tauri::command]
pub(crate) async fn chat_conversations(chat:State<'_,Chat>,provider:String,query:Option<String>)->Result<Vec<chat::ConversationSummary>,String> {let chat=chat.inner().clone();tauri::async_runtime::spawn_blocking(move||chat.conversations(&provider,query.as_deref().unwrap_or(""))).await.map_err(|_|"Não foi possível consultar as conversas.".to_string())?}

#[tauri::command]
pub(crate) async fn chat_restore_conversation(app:AppHandle,chat:State<'_,Chat>,provider:String,id:String)->Result<chat::ConversationView,String> {
    let chat=chat.inner().clone();tauri::async_runtime::spawn_blocking(move||{
    let view=chat.restore_conversation(&provider,&id)?;pet_documents::invalidate(&app,Some(&provider));let _=app.emit("assistant-history-changed",provider);Ok(view)
    }).await.map_err(|_|"Não foi possível retomar a conversa.".to_string())?
}
