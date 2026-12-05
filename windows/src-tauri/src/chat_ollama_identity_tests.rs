use super::*;

fn configured() -> crate::pet_config::Configuration {
    let mut config = crate::pet_config::defaults();
    config.pets.get_mut("ai_ollama").unwrap().name = "Lume \"local\"".into();
    config.pets.get_mut("agent_codex").unwrap().name = "Other companion".into();
    config
}

#[test]
fn captures_exact_owner_cid_and_configured_name_without_retargeting() {
    let chat = Chat::default();
    let turn = chat.begin_cli("ollama", Arc::default()).unwrap();
    let _lease = chat.lease(&turn);
    let mut config = configured();
    let identity = chat.capture_local_identity(&turn, &config, "ai_ollama").unwrap();
    let cid = chat.conversation_id("ollama").unwrap();
    assert_eq!(identity.owner(), "ollama");
    assert_eq!(identity.conversation_id(), cid);
    assert_eq!(identity.name(), "Lume \"local\"");
    config.pets.get_mut("ai_ollama").unwrap().name = "Changed later".into();
    let other = chat.begin_cli("codex", Arc::default()).unwrap();
    let _other_lease = chat.lease(&other);
    assert_ne!(cid, chat.conversation_id("codex").unwrap());
    assert_eq!(identity.name(), "Lume \"local\"");
    assert_eq!(identity.conversation_id(), cid);
    assert!(chat.capture_local_identity(&other, &config, "ai_ollama").is_err());
}

#[test]
fn cancelled_turn_cannot_capture_identity() {
    let chat = Chat::default();
    let turn = chat.begin_cli("ollama", Arc::default()).unwrap();
    let _lease = chat.lease(&turn);
    turn.cancel.store(true, Ordering::Release);
    assert!(chat.capture_local_identity(&turn, &configured(), "ai_ollama").is_err());
}

#[test]
fn mismatched_epoch_cancel_or_active_identity_fails_closed() {
    for mismatch in 0..5 {
        let chat = Chat::default();
        let turn = chat.begin_cli("ollama", Arc::default()).unwrap();
        let _lease = chat.lease(&turn);
        {
            let mut all = chat.inner.lock().unwrap();
            let c = all.pets.get_mut("ollama").unwrap();
            match mismatch {
                0 => c.epoch += 1,
                1 => c.turn_cancel = Some(Arc::default()),
                2 => c.active = Some(Arc::default()),
                3 => c.active = None,
                _ => c.id = "invalid/cid".into(),
            }
        }
        assert!(chat.capture_local_identity(&turn, &configured(), "ai_ollama").is_err(), "mismatch {mismatch}");
    }
}

#[test]
fn completed_and_replaced_turns_cannot_capture_identity() {
    let chat = Chat::default();
    let turn = chat.begin_cli("ollama", Arc::default()).unwrap();
    let config = configured();
    let identity = chat.capture_local_identity(&turn, &config, "ai_ollama").unwrap();
    drop(chat.lease(&turn));
    assert!(chat.capture_local_identity(&turn, &config, "ai_ollama").is_err());
    let replacement = chat.begin_cli("ollama", Arc::default()).unwrap();
    let _lease = chat.lease(&replacement);
    assert!(chat.capture_local_identity(&turn, &config, "ai_ollama").is_err());
    assert!(chat.capture_local_identity(&replacement, &config, "ai_ollama").is_ok());
    assert_eq!(identity.owner(), "ollama");
    assert_eq!(identity.name(), "Lume \"local\"");
}

#[test]
fn missing_or_wrong_owner_configuration_fails_closed() {
    let chat = Chat::default();
    let turn = chat.begin_cli("ollama", Arc::default()).unwrap();
    let _lease = chat.lease(&turn);
    let mut config = configured();
    assert!(chat.capture_local_identity(&turn, &config, "agent_codex").is_err());
    config.pets.get_mut("ai_ollama").unwrap().provider = "codex".into();
    assert!(chat.capture_local_identity(&turn, &config, "ai_ollama").is_err());
    config.pets.remove("ai_ollama");
    assert!(chat.capture_local_identity(&turn, &config, "ai_ollama").is_err());
}

#[test]
fn invalid_display_names_fail_closed_without_generic_fallback() {
    let chat = Chat::default();
    let turn = chat.begin_cli("ollama", Arc::default()).unwrap();
    let _lease = chat.lease(&turn);
    for name in ["".to_string(), "   ".into(), "name\ncommand".into(), "a".repeat(41)] {
        let mut config = configured();
        config.pets.get_mut("ai_ollama").unwrap().name = name;
        assert!(chat.capture_local_identity(&turn, &config, "ai_ollama").is_err());
    }
}

#[test]
fn local_prompt_quotes_captured_name_and_preserves_explicit_language_request() {
    let chat = Chat::default();
    let turn = chat.begin_cli("ollama", Arc::default()).unwrap();
    let _lease = chat.lease(&turn);
    let identity = chat.capture_local_identity(&turn, &configured(), "ai_ollama").unwrap();
    let prompt = system_prompt_for_pet_with_user(&identity, None, false);
    assert!(prompt.starts_with("You are \"Lume \\\"local\\\"\", a personal AI assistant"));
    assert!(!prompt.contains("You are Mochi"));
    assert!(prompt.contains("Honor any language explicitly requested by the user."));
    assert!(prompt.contains("European Portuguese from Portugal (pt-PT)"));
    assert!(prompt.contains("By default, reply in European Portuguese"));
    assert!(prompt.contains("Preserve code blocks and technical names without translating them."));
    assert!(!prompt.contains("Respond in the user's language."));
    assert!(prompt.contains("You have no web access"));
    let with_user = system_prompt_for_pet_with_user(&identity, Some("Synthetic"), true);
    assert!(with_user.contains("Synthetic's personal AI assistant"));
    assert!(with_user.contains("You have web search access"));
}

#[test]
fn generic_provider_prompt_is_byte_identical_to_previous_policy() {
    for first_name in [None, Some("Synthetic")] {
        for web in [false, true] {
            let opening = match first_name {
                Some(name) => format!("You are Mochi, {name}'s personal AI assistant living at the top of their screen."),
                None => "You are Mochi, a personal AI assistant living at the top of the user's screen.".into(),
            };
            let abilities = if web {
                "You have web search access and can help with absolutely anything — research, coding, finding places, recommendations, tasks, questions."
            } else {
                "You can help with absolutely anything — research, coding, recommendations, tasks, questions. You have no web access: say so when something needs current information."
            };
            let previous = format!("{opening} {abilities} Respond in the user's language. Be thorough and complete — use as much detail as the task requires. Use light Markdown when it helps: short paragraphs, bullet lists, **bold**, `inline code` and fenced code blocks. Avoid tables and big headings: the chat window is small.");
            assert_eq!(system_prompt_for(first_name, web), previous);
        }
    }
}
