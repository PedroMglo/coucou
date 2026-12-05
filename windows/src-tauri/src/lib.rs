// Coucou for Windows — app wiring and the commands the island calls.

// Synthetic local paths must exercise the same native validation as user paths.
#[cfg(test)]
macro_rules! native_test_path {
    ($path:literal) => {{
        #[cfg(windows)]
        { concat!("C:", $path) }
        #[cfg(not(windows))]
        { $path }
    }};
}
#[cfg(test)]
pub(crate) use native_test_path;

mod assistant_memory;
#[cfg(target_os="linux")]
mod pet_data;
mod attachment_history;
mod conversation_purge;
mod assistant_tasks;
mod pet_management;
mod startup_requests;
mod pet_model;
mod pet_capabilities;
mod pet_runtime;
mod pet_operations;
mod pet_resources;
#[cfg(target_os="linux")] mod pet_process_group;
#[cfg(target_os="linux")] mod pet_helper;
mod pet_native_decisions;
mod pet_codex_request_scope;
mod pet_mcp_form;
mod pet_native_choices;
mod pet_native_write;
mod pet_native_invocation;
mod pet_usage;
mod account_usage;
mod account_usage_core;
mod pet_observability;
mod pet_panel;
mod pet_system;
mod pet_autostart;
mod pet_autostart_settings;
mod pet_center_settings;
mod pet_roster_settings;
mod pet_audio;
mod pet_health;
mod pet_host_inventory;
mod pet_host_packages;
mod local_tasks;
mod agent_hooks;
mod agents;
mod agy_approvals;
mod agy_rules;
mod chat;
mod claude;
mod codex_chat;
mod cli_chat;
mod copilot_chat;
#[path="copilot_chat/adapter.rs"]
mod copilot_adapter;
mod claude_code;
mod cli_relay;
mod codex_plan;
mod config_file;
mod companions;
mod pet_control;
mod pet_native_network_core;
use pet_native_network_core::{lifecycle,authority_fence,executor};
#[cfg(target_os="linux")] use pet_native_network_core::transport;
mod pet_native_binding;
mod pet_native_network;
mod pet_bluetooth;
mod pet_chat;
mod session_chat;
#[cfg(unix)]
mod session_bridge;
#[cfg(not(unix))]
#[path="session_bridge_unsupported.rs"]
mod session_bridge;
mod copilot_session;
#[path="session_chat/adapter.rs"]
mod session_chat_adapter;
mod desktop;
mod files;
mod document_text;
#[cfg(target_os="linux")]mod linux_documents;
mod document_folder;
mod pet_files;
mod pet_documents;
#[cfg(target_os="linux")]mod private_registry;
mod pet_memory;
#[cfg(target_os="linux")]mod pet_drafts;
#[tauri::command]
fn pet_draft_mode()->&'static str{if cfg!(target_os="linux"){"nativeV1"}else{"indexedV1"}}
mod pet_sources;
mod pet_calendar;
mod navigation;
mod flow;
mod github;
mod gravity_chat;
mod gravity_hook;
mod herdr;
mod hooks;
mod i18n;
mod identity;
mod integrations;
mod calcom;
mod island;
mod launch;
mod local_chat;
mod log;
mod mail;
mod net;
mod notes;
mod openai_compat;
mod phone_link;
mod pipe;
mod pet_activity;
mod pet_config;
mod pet_inference;
mod pet_presence;
mod platform;
#[cfg(target_os = "linux")]
mod portal;
mod recap;
mod secrets;
mod session_window;
mod settings;
mod shortcuts;
mod sounds;
mod speech;
mod spotify;
mod tray;
mod update;
mod voice;
#[cfg(windows)]
mod webview_drop;
mod webview_memory;
mod whatsapp;

use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State, WebviewUrl, WebviewWindowBuilder};
use tauri_plugin_autostart::MacosLauncher;

use chat::{Chat, ChatContext, ChatReply, ModelInfo};
use hooks::{HookPreview, HookStatus};
use island::{PollGate, ScreenInfo};
use pipe::Pending;
use settings::Settings;

pub struct Shared {
    pub settings: Arc<Mutex<Settings>>,
    pub gate: Arc<PollGate>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BootInfo {
    settings: Settings,
    screen: ScreenInfo,
    version: String,
    hook_path: String,
    /// False where the OS has no global cursor (Wayland): the page then reports
    /// the cursor from its own mouse events.
    cursor_poll: bool,
}

#[tauri::command]
fn boot(app: AppHandle, shared: State<Shared>) -> BootInfo {
    let mut settings = shared.settings.lock().unwrap().clone();
    // The real state of ~/.claude/settings.json wins over whatever we stored.
    let hooks_status = hooks::status();
    settings.hooks_installed = hooks_status.installed;
    settings.plan_relay_installed = hooks_status.plan_relay_installed;
    let screen = island::screen_info(&app, &settings.screen);
    BootInfo {
        settings,
        screen,
        version: env!("CARGO_PKG_VERSION").to_string(),
        hook_path: settings::hook_exe_path().to_string_lossy().to_string(),
        cursor_poll: platform::CURSOR_POLL,
    }
}

#[tauri::command]
fn save_settings(app: AppHandle, shared: State<Shared>, settings: Settings) -> Result<(),String> {
    let (mut screen_changed,mut shortcuts_changed)=(false,false);
    let settings=settings::update_checked_with(&shared.settings,|current|{
        screen_changed = current.screen != settings.screen || current.companion_mode != settings.companion_mode;
        // Where Mochi sits on the desktop is desktop.rs's to say, not a webview's.
        let mut settings = settings.clone();
        // Autostart has a field-only native intention; an old general snapshot
        // never owns this field or dispatches a host registration operation.
        pet_autostart_settings::preserve_incoming(current,&mut settings);
        // Desired shortcut data has a per-action CAS command. A stale general
        // snapshot cannot undo it or request a native registration.
        #[cfg(target_os="linux")] { settings.shortcuts=current.shortcuts.clone(); }
        shortcuts_changed=current.shortcuts!=settings.shortcuts;
        settings.desktop_mochi = current.desktop_mochi.clone();
        // Same for the phone link: only its own commands turn it on or off.
        settings.phone_link = current.phone_link;
        settings.phone_chat = current.phone_chat;
        settings.phone_details = current.phone_details;
        settings.phone_answers = current.phone_answers;
        settings.phone_diffs = current.phone_diffs;
        settings.phone_usage = current.phone_usage;
        settings.phone_recap = current.phone_recap;
        settings.phone_services = current.phone_services.clone();
        settings.phone_relay = current.phone_relay;
        settings.phone_relay_url = current.phone_relay_url.clone();
        settings.phone_chat_models = current.phone_chat_models.clone();
        // Only the dedicated command can acknowledge a change to an older route.
        settings.chat_subscriptions = current.chat_subscriptions.clone();
        settings.agy_approvals_enabled = current.agy_approvals_enabled;
        // Ollama choices have their own validated, acknowledged command. A
        // settings page opened before that choice cannot silently undo it.
        if let Some(model)=current.chat_models.get("ollama"){
            settings.chat_models.insert("ollama".into(),model.clone());
        }else{settings.chat_models.remove("ollama");}
        // These flags have a dedicated field patch. A settings page opened
        // earlier cannot overwrite a later confirmed pet-center change.
        pet_center_settings::preserve_incoming(current, &mut settings);
        // Visibility/main-pet intentions have their own acknowledged command.
        pet_roster_settings::preserve_incoming(current, &mut settings);
        *current = settings;Ok(())
    },settings::save,|settings|{
        pet_native_binding::settings_committed(&app,settings.pet_system_center);
        let _=app.emit("settings-changed",settings);
        integrations::settings_saved(&app, &settings.active_integrations);
        spotify::sync(&app, &settings.active_integrations);
    })
        .map_err(|err|{log::line(format!("could not save settings: {err}"));settings::save_error("Não foi possível confirmar as definições",&err)})?;
    pet_native_binding::publish_current(&app);
    if screen_changed {
        let collapsed = shared.gate.collapsed.load(Ordering::Relaxed);
        let size = *shared.gate.collapsed_size.lock().unwrap();
        island::apply_geometry(&app, &settings.screen, collapsed.then_some(size));
    }
    if shortcuts_changed {
        shortcuts::apply(&app, &settings.shortcuts);
    }
    if i18n::set_picked(&settings.language) {
        language_changed(&app);
    }
    // Keep the other window in step (island ⇄ settings window).
    voice::sync(&app);
    Ok(())
}

#[tauri::command]
fn settings_io_status(window:tauri::WebviewWindow)->Result<settings::IoStatus,String>{
    if ![HUB_LABEL,island::WINDOW_LABEL,"settings",companions::LABEL,pet_chat::LABEL,pet_control::LABEL,pet_panel::LABEL].contains(&window.label()){
        return Err("Abre a gestão ou a conversa do pet para consultar este estado.".into());
    }
    Ok(settings::effect_status())
}

#[tauri::command]
async fn pet_autostart_settings_patch(app:AppHandle,window:tauri::WebviewWindow,patch:pet_autostart_settings::Patch)->Result<pet_autostart_settings::Receipt,String>{
    pet_center_settings::authorize_window(window.label(),HUB_LABEL).map_err(|_|"Esta janela não pode alterar o arranque automático.".to_string())?;
    #[cfg(target_os="linux")]{let _=(app,patch);Err("Revê e aprova o plano de registo de autostart antes de alterar o recurso nativo.".into())}
    #[cfg(not(target_os="linux"))]{
    tauri::async_runtime::spawn_blocking(move||{
        settings::optional::check(settings::optional::Operation::Autostart)?;
        let shared=app.state::<Shared>();
        pet_autostart_settings::controller().apply_with(&shared.settings,patch,||pet_autostart::admit().map_err(|e|std::io::Error::new(std::io::ErrorKind::PermissionDenied,e)),settings::save,|s|{let _=app.emit("settings-changed",s);},|enabled|pet_autostart::set(&app,enabled))
            .map_err(|e|if e.kind()==std::io::ErrorKind::WouldBlock{"O registo de arranque está ocupado. Consulta o estado antes de voltar a pedir.".into()}else{e.to_string()})
    }).await.map_err(|_|"Não foi possível confirmar a operação de arranque.".to_string())?
    }
}

#[tauri::command]
async fn pet_roster_settings_patch(
    app: AppHandle, window: tauri::WebviewWindow, request: pet_roster_settings::Request,
) -> Result<pet_roster_settings::Roster, String> {
    pet_roster_settings::authorize_window(window.label(), island::WINDOW_LABEL, HUB_LABEL)
        .map_err(|_| "Esta janela não pode alterar os pets ativos.".to_string())?;
    tauri::async_runtime::spawn_blocking(move || {
        let shared = app.try_state::<Shared>().ok_or("As preferências ainda não estão disponíveis.")?;
        let roster_changed=matches!(&request,pet_roster_settings::Request::SetMain{..}|pet_roster_settings::Request::SetActive{..});
        pet_roster_settings::apply_with(&shared.settings, request, settings::save, |fresh| {
            let _ = app.emit("settings-changed", fresh);
            if roster_changed{
                integrations::settings_saved(&app, &fresh.active_integrations);
                spotify::sync(&app, &fresh.active_integrations);
            }
        }).map_err(|err| {
            if err.kind() == std::io::ErrorKind::InvalidInput { return err.to_string(); }
            log::line(format!("could not save pet roster: {err}"));
            settings::save_error("Não foi possível confirmar os pets ativos", &err)
        })
    }).await.map_err(|_| "Não foi possível concluir a atualização dos pets ativos.".to_string())?
}

/// Confirm the requested flags after successful save. Existing settings events
/// reconcile native pet surfaces asynchronously in the island renderer.
#[tauri::command]
async fn pet_center_settings_patch(
    app: AppHandle,
    window: tauri::WebviewWindow,
    request: pet_center_settings::Patch,
) -> Result<pet_center_settings::Flags, String> {
    pet_center_settings::authorize_window(window.label(), HUB_LABEL)
        .map_err(|_| "Esta janela não pode alterar estas preferências.".to_string())?;
    tauri::async_runtime::spawn_blocking(move || {
        let shared = app.try_state::<Shared>()
            .ok_or_else(|| "As preferências ainda não estão disponíveis.".to_string())?;
        pet_center_settings::apply_with(
            &shared.settings,
            request,
            settings::save,
            |fresh| { pet_native_binding::settings_committed(&app,fresh.pet_system_center);let _ = app.emit("settings-changed", fresh); },
        ).inspect(|_|pet_native_binding::publish_current(&app)).map_err(|err| {
            log::line(format!("could not save pet-center settings: {err}"));
            settings::save_error("Não foi possível confirmar estas preferências", &err)
        })
    }).await.map_err(|_| "Não foi possível concluir a atualização destas preferências.".to_string())?
}

/// The island reports the system's languages at launch, for "System" in
/// Settings → Language (WebView2 and WebKitGTK know them best).
#[tauri::command]
fn set_system_languages(app: AppHandle, languages: Vec<String>) {
    if i18n::set_system(languages) {
        language_changed(&app);
    }
}

/// What Rust labels itself follows the new language: the tray menu and the
/// settings window's title. The webviews switch on their own.
fn language_changed(app: &AppHandle) {
    tray::retitle(app);
    if let Some(window) = app.get_webview_window(HUB_LABEL) {
        let _ = window.set_title("Coucou");
    }
}

/// Close/open explicit cards. Linux keeps only the mapped controller alive,
/// with an empty input region while closed and no passive wake surface.
#[tauri::command]
fn set_collapsed(app: AppHandle, shared: State<Shared>, collapsed: bool, width: Option<f64>, height: Option<f64>) {
    if collapsed { if let Some(win) = island::window(&app) { platform::set_activating(&win, false); } }
    let pref = shared.settings.lock().unwrap().screen.clone();
    shared.gate.collapsed.store(collapsed, Ordering::Relaxed);
    // An older page sends no size: the wake strip, as before.
    let size = island::clamp_collapsed((width.unwrap_or(island::STRIP_W), height.unwrap_or(island::STRIP_H)));
    *shared.gate.collapsed_size.lock().unwrap() = size;
    // The poll stops first: a tick of it after this could make the closed
    // island click-through again (see spawn_cursor_poll).
    if collapsed {
        shared.gate.set_active(false);
    }
    island::apply_geometry(&app, &pref, collapsed.then_some(size));
    // The closed island must always take the mouse, and a resize invalidates the flag.
    // Linux keeps a live background controller. Its input region is empty while collapsed.
    let keep_controller = cfg!(target_os="linux") || shared.settings.lock().unwrap().companion_mode;
    if keep_controller { if let Some(win) = island::window(&app) { let _ = win.show(); } }
    island::refresh_click_through(&app, &shared.gate);
    shared.gate.set_active(!collapsed&&!cfg!(target_os="linux"));
    platform::set_pointer_watch(!collapsed);
}

/// The front end pushes the island shape; Rust decides click-through from it.
#[tauri::command]
fn set_island_rect(app: AppHandle, shared: State<Shared>, x: f64, y: f64, width: f64, height: f64) {
    shared.gate.set_rect(island::IslandRect { x, y, w: width, h: height });
    // Without the cursor poll the input region is the click-through: it follows the island.
    if !platform::CURSOR_POLL {
        island::refresh_click_through(&app, &shared.gate);
    }
}

#[tauri::command]
fn focus_window(app: AppHandle, focused: bool) {
    let Some(win) = island::window(&app) else { return };
    platform::set_activating(&win, focused);
    if focused {
        let _ = win.set_focus();
    }
}

#[tauri::command]
fn reposition(app: AppHandle, shared: State<Shared>) {
    if shared.gate.collapsed.load(Ordering::Relaxed) && (cfg!(target_os="linux")||shared.settings.lock().unwrap().companion_mode) { return; }
    let pref = shared.settings.lock().unwrap().screen.clone();
    let collapsed = shared.gate.collapsed.load(Ordering::Relaxed);
    let size = *shared.gate.collapsed_size.lock().unwrap();
    island::apply_geometry(&app, &pref, collapsed.then_some(size));
}

/// The panel is laid out in CSS px against the window's own scale. If the webview
/// reports a different devicePixelRatio (it ends up bigger than the window and gets
/// cut), correct its zoom so one CSS px is one logical px again.
#[tauri::command]
fn fit_zoom(app: AppHandle, dpr: f64) -> bool {
    let Some(win) = island::window(&app) else { return false };
    let scale = win.scale_factor().unwrap_or(1.0);
    static ZOOM: std::sync::Mutex<f64> = std::sync::Mutex::new(1.0);
    let mut zoom = ZOOM.lock().unwrap();
    if let Some(new_zoom) = island::calculate_zoom_correction(*zoom, scale, dpr) {
        *zoom = new_zoom;
        log::line(format!("webview dpr {dpr} != window scale {scale} — setting zoom {new_zoom:.3}"));
        let _ = win.set_zoom(new_zoom);
        true
    } else {
        false
    }
}


/// The displays the island can be pinned to, for Settings.
#[tauri::command]
fn list_monitors(app: AppHandle) -> Vec<island::MonitorChoice> {
    island::monitor_choices(&app)
}

#[tauri::command]
fn open_url(url: String) {
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return;
    }
    platform::open_url(&url);
}

/// Opens a GitLab link only when it belongs to the configured instance. This
/// also covers self-hosted installations without exposing their token.
#[tauri::command]
fn open_gitlab_url(url: String) {
    let base = secrets::get("gitlab-url").unwrap_or_else(|| "https://gitlab.com".into());
    let (Ok(target), Ok(instance)) = (reqwest::Url::parse(&url), reqwest::Url::parse(base.trim())) else { return };
    if is_forge_instance_url(&target, &instance) {
        open_url(url);
    }
}

fn is_forge_instance_url(target: &reqwest::Url, instance: &reqwest::Url) -> bool {
    if !matches!(target.scheme(), "http" | "https")
        || target.scheme() != instance.scheme()
        || target.host_str() != instance.host_str()
        || target.port_or_known_default() != instance.port_or_known_default()
    {
        return false;
    }
    let base = instance.path().trim_end_matches('/');
    base.is_empty() || target.path() == base || target.path().starts_with(&format!("{base}/"))
}

/// The configured Gitea address is a credential-store value, so the island
/// asks Rust to open it instead of ever receiving it.
#[tauri::command]
fn open_gitea() {
    if let Some(url) = secrets::get("gitea-url") {
        open_url(url);
    }
}

#[tauri::command]
fn open_gitea_url(url: String) {
    let (Ok(target), Some(base)) = (reqwest::Url::parse(&url), secrets::get("gitea-url")) else { return };
    let Ok(instance) = reqwest::Url::parse(&base) else { return };
    if is_forge_instance_url(&target, &instance) {
        open_url(url);
    }
}

/// "Open terminal" opens the working folder in VS Code when `code` is on PATH,
/// and falls back to the file manager otherwise.
#[tauri::command]
fn open_in_vscode(path: Option<String>) -> bool {
    // No shell anywhere near this. The path is a project folder chosen by
    // whoever is using Claude Code, and a shell would happily read `&`, `^`, `%`
    // or `$` in a folder name as syntax. Finding the launcher ourselves and
    // handing the path over as a separate argument keeps it a path.
    let path = path.filter(|p| !p.is_empty());
    // It arrives in a hook payload: only an existing folder, given by its full
    // path, goes any further. `code` would read `--something` as an option, and
    // xdg-open would launch a file with whatever handles its type.
    if let Some(p) = path.as_deref() {
        let p = std::path::Path::new(p);
        if !(p.is_absolute() && p.is_dir()) {
            return false;
        }
    }
    if let Some(code) = platform::find_on_path("code") {
        let mut cmd = Command::new(code);
        if let Some(p) = path.as_deref() {
            cmd.arg(p);
        }
        if platform::no_console(&mut cmd).spawn().is_ok() {
            return true;
        }
    }
    if let Some(p) = path.as_deref() {
        platform::reveal_folder(p);
    }
    false
}

/// "Open terminal": brings forward the terminal or editor window the session
/// runs in, when it was found (see session_window.rs); otherwise opens the
/// folder in VS Code, as before.
#[tauri::command]
fn open_session(session_id: Option<String>, path: Option<String>) -> bool {
    let Some(session) = session_id.as_deref().and_then(|id| session_window::lookup(None, id)) else {
        return open_in_vscode(path);
    };
    let owners = session.owners;
    let folder = path.as_deref().map(session_window::folder_name).unwrap_or(&session.folder).to_string();
    #[cfg(windows)]
    {
        if platform::focus_session_window(&owners, &folder) {
            return true;
        }
        open_in_vscode(path)
    }
    // Linux asks the display server, KWin or the terminal, which can take a
    // moment: never on the UI thread a sync command runs on. VS Code still
    // opens when none of them could bring the window forward.
    #[cfg(target_os = "linux")]
    {
        std::thread::spawn(move || {
            if !platform::focus_session_window(&owners, &folder) {
                open_in_vscode(path);
            }
        });
        true
    }
}

/// The Claude Desktop pill's target: the Claude app (Windows, and Linux with
/// Anthropic's .deb).
#[tauri::command]
fn open_claude_desktop() -> bool {
    platform::open_claude_desktop()
}

/// The file behind a live diff, if it may be handed to the editor: an existing
/// regular file given by its full path. Anything else — a relative path, a
/// folder, a path `code` could read as an option — goes no further.
fn diff_file(path: &str) -> Option<&std::path::Path> {
    let p = std::path::Path::new(path);
    (p.is_absolute() && p.is_file()).then_some(p)
}

/// The diff card's ↗: opens the edited file in VS Code when `code` is on PATH,
/// otherwise shows its folder. The file itself is never opened by its type —
/// xdg-open or Explorer would run a script that Claude just wrote.
#[tauri::command]
fn open_file_in_vscode(path: String) -> bool {
    let Some(file) = diff_file(&path) else { return false };
    if let Some(code) = platform::find_on_path("code") {
        let mut cmd = Command::new(code);
        cmd.arg(file);
        if platform::no_console(&mut cmd).spawn().is_ok() {
            return true;
        }
    }
    if let Some(folder) = file.parent().filter(|d| d.is_dir()) {
        platform::reveal_folder(&folder.to_string_lossy());
    }
    false
}

#[tauri::command]
fn quit_app(app: AppHandle) {
    app.exit(0);
}

/// Tray → Pause. Paused means paused: the pollers stop talking to the network,
/// not just the island stopping showing things.
#[tauri::command]
fn set_paused(app:AppHandle,paused: bool) {
    integrations::set_paused(paused);
    if paused{pet_chat::pet_chat_hide(app);}
}

// ── Claude Code hooks ─────────────────────────────────────────────────────────

#[tauri::command]
fn hooks_status() -> HookStatus {
    hooks::status()
}

/// Pill ID → whether that agent's hooks reach Coucou. Read-only.
#[tauri::command]
fn agent_hooks_status() -> std::collections::HashMap<String, bool> {
    agent_hooks::status()
}

/// Returns the diff the user has to look at before anything is written.
#[tauri::command]
fn hooks_preview(install: bool) -> Result<HookPreview, String> {
    hooks::preview(install)
}

/// Only ever called from an explicit click in the settings window.
#[tauri::command]
fn hooks_apply(
    app: AppHandle,
    shared: State<Shared>,
    install: bool,
    fingerprint: String,
) -> Result<String, String> {
    // The fingerprint comes from the preview the user actually looked at, so a
    // settings.json that changed in between is refused rather than overwritten.
    let backup = hooks::write(install, &fingerprint)?;
    settings::update_with(&shared.settings, |next| next.hooks_installed = install,
        settings::save, |fresh| { let _ = app.emit("settings-changed", fresh); })
        .map_err(|err| format!("{} Os hooks já foram alterados; não repitas a aplicação para resolver esta falha. Cópia anterior: {backup}",
            settings::save_error("Não foi possível confirmar o estado guardado dos hooks", &err)))?;
    Ok(backup)
}

// ── Other agents' hooks and plugins ──────────────────────────────────────────

#[tauri::command]
fn agent_hooks_list() -> Vec<agents::AgentStatus> {
    agents::list()
}

/// The diff the user has to look at before anything is written.
#[tauri::command]
fn agent_hooks_preview(agent: String, install: bool) -> Result<config_file::Plan, String> {
    agents::preview(&agent, install)
}

/// Only ever called from an explicit click in the settings window, with the
/// fingerprint of the preview the user looked at.
#[tauri::command]
fn agent_hooks_apply(agent: String, install: bool, fingerprint: String) -> Result<String, String> {
    let backups = agents::apply(&agent, install, &fingerprint)?;
    let done = if install { "installed" } else { "removed" };
    log::line(format!("agent hooks {done} for {agent}"));
    Ok(backups)
}

// ── Plan usage ────────────────────────────────────────────────────────────────

/// The diff of putting the plan usage relay into (or taking it out of) the
/// status line, before anything is written.
#[tauri::command]
fn status_line_preview(install: bool) -> Result<HookPreview, String> {
    hooks::status_line_preview(install)
}

/// Only ever called from an explicit click in the settings window.
#[tauri::command]
fn status_line_apply(
    app: AppHandle,
    shared: State<Shared>,
    install: bool,
    fingerprint: String,
) -> Result<String, String> {
    let backup = hooks::status_line_write(install, &fingerprint)?;
    settings::update_with(&shared.settings, |next| {
        next.plan_relay_installed = install;
        // As on the Mac: taking the relay out turns the pill off with it.
        if !install {
            next.show_plan_in_notch = false;
            next.show_plan_in_compact_island = false;
        }
    }, settings::save, |fresh| { let _ = app.emit("settings-changed", fresh); })
        .map_err(|err| format!("{} O relay já foi alterado; não repitas a aplicação para resolver esta falha. Cópia anterior: {backup}",
            settings::save_error("Não foi possível confirmar o estado guardado do relay", &err)))?;
    Ok(backup)
}

/// Codex plan usage, asked of the Codex CLI (`codex app-server`) when its pill
/// shows. Off the main thread: it can take a few seconds.
#[tauri::command]
async fn codex_plan_usage() -> Option<serde_json::Value> {
    tauri::async_runtime::spawn_blocking(codex_plan::read).await.ok().flatten()
}

#[tauri::command]
async fn approval_decision(window:tauri::WebviewWindow,app: AppHandle, request_id: String, decision: String)->bool {
    #[cfg(target_os="linux")]
    let accepted=pipe::answer_from_card(app.clone(),window,request_id.clone(),decision.clone()).await;
    #[cfg(not(target_os="linux"))]
    let accepted={let _=window;pipe::answer(&app,&request_id,&decision);true};
    if accepted{recap::record_decision(&app,&request_id,&decision);}
    accepted
}

/// An option picked on the island for a question Claude Code asked.
#[tauri::command]
async fn approval_answer(
    window:tauri::WebviewWindow,
    app: AppHandle,
    request_id: String,
    answers: std::collections::HashMap<String, serde_json::Value>,
)->bool {
    #[cfg(target_os="linux")]
    let accepted=pipe::answer_question_from_card(app.clone(),window,request_id.clone(),answers).await;
    #[cfg(not(target_os="linux"))]
    let accepted={let _=window;pipe::answer_question(&app,&request_id,&answers);true};
    // An answered question is not an Allow / Deny: nothing for the recap.
    if accepted{recap::forget_request(&app,&request_id);}
    accepted
}

/// The island has the card on screen, so the long wait for a human may begin.
/// Until this arrives the relay only waits a few hundred milliseconds, which is
/// what stops a paused or unresponsive island from freezing Claude Code.
#[tauri::command]
fn approval_ack(app: AppHandle, request_id: String) {
    pipe::acknowledge(&app, &request_id);
}

/// Nobody can act on this request — the island is paused, or another card is
/// already up. Claude Code falls back to asking in the terminal immediately.
#[tauri::command]
fn approval_decline(app: AppHandle, request_id: String) {
    recap::forget_request(&app, &request_id);
    pipe::decline(&app, &request_id);
}

// ── Chat, files and secrets ───────────────────────────────────────────────────

/// One chat turn with the provider picked in the chat view. API keys and any
/// file bytes stay on the Rust side.
#[tauri::command]
async fn chat_send(
    window:tauri::WebviewWindow,
    app: AppHandle,
    shared: State<'_, Shared>,
    chat: State<'_, Chat>,
    query: String,
    context: Option<ChatContext>,
    provider: Option<String>,
    conversation_id:Option<String>,
    selected_model:Option<String>,
    document_sequence:Option<u64>,
    memory_decision:Option<pet_memory::context_model::Decision>,
) -> Result<ChatReply, tauri::ipc::InvokeError> {
    settings::effect_allowed()?;
    let provider=provider.unwrap_or_else(||shared.settings.lock().unwrap().chat_provider.clone());
    let provider=if provider.is_empty(){"anthropic".to_string()}else{provider};
    if provider=="integration_spotify" {return Err("O Spoty controla música e som e não inicia conversas com modelos.".into());}
    if !crate::pet_config::service(&provider) && !["anthropic","openai","google","openrouter","codex","copilot","antigravity","gemini-cli","claude-cli","ollama","lmstudio","custom"].contains(&provider.as_str()) { return Err("Unknown chat provider".into()); }
    crate::cli_relay::require_configured_route(&shared.settings.lock().unwrap(), &provider)?;
    // Admission precedes the effective model snapshot. A model ACK that wins
    // the race is visible here; an admitted turn prevents a later selection.
    let _conversation=chat.reserve_conversation(&provider,conversation_id.as_deref()).map_err(|message| {
        if message == chat::BUSY_ERROR {
            return tauri::ipc::InvokeError::from(serde_json::json!({
                "code": "chatAdmissionBusy",
                "message": "O recurso do modelo está ocupado. Tenta enviar novamente quando estiver livre."
            }));
        }
        message.into()
    })?;
    let mut settings=shared.settings.lock().unwrap().clone();settings.chat_provider=provider;
    if matches!(&context,Some(ChatContext::File{..}))&&document_sequence.is_none(){return Err("Volta a entregar este documento à conversa antes de o enviar.".into());}
    #[cfg(target_os="linux")]let memory_context_hash=if memory_decision.is_some(){Some(pet_memory::context::request_context_hash(context.as_ref(),document_sequence).map_err(|_|"O contexto do pedido mudou ou excede o limite da revisão de memória.")?)}else{None};
    let context=context.map(|context|pet_documents::checked_context(&settings.chat_provider,&chat.conversation_id(&settings.chat_provider)?,context,document_sequence)).transpose()?;
    if let Some(model)=selected_model {
        chat.select_reserved_model(&mut settings,model)?;
    }
    #[cfg(target_os="linux")]let memory=memory_decision.map(|decision|pet_memory::manual::accept(window.label(),&chat,&settings,&query,memory_context_hash.as_deref().ok_or("Falta a revisão do contexto deste pedido.")?,decision)).transpose()?;
    #[cfg(target_os="linux")]let channel=match memory{Some(memory)=>chat.with_selected_memory(memory),None=>chat.inner().clone()};
    #[cfg(not(target_os="linux"))]let channel={let _=window;if memory_decision.is_some(){return Err("O contexto de memória ainda não está disponível nesta plataforma.".into());}chat.inner().clone()};
    Ok(chat::send(&app, &channel, &settings, query, context).await?)
}

/// The models a provider offers, for the picker in the chat view. Only asked
/// once the user picked that provider, and only with its key or address.
#[tauri::command]
async fn chat_models(shared: State<'_, Shared>, provider: String) -> Result<Vec<ModelInfo>, String> {
    settings::effect_allowed()?;
    let settings = shared.settings.lock().unwrap().clone();
    chat::models(&settings, &provider).await
}

/// The Claude API settings use their own key even when chat uses a CLI plan.
#[tauri::command]
async fn claude_api_models() -> Result<Vec<ModelInfo>, String> {
    settings::effect_allowed()?;
    claude::available_models().await
}

/// Settings → Local models → Connect: does the server answer, and with which models?
#[tauri::command]
async fn local_connect(provider: String, url: String) -> Result<local_chat::Connected, String> {
    local_chat::connect(&provider, &url).await
}

/// Stores the custom server's key for the address typed next to it; it is only
/// ever sent to that address.
#[tauri::command]
fn local_set_key(url: String, key: String, provider:Option<String>) -> Result<(), String> {
    match provider.as_deref(){None|Some("custom")=>local_chat::set_custom_key(&url,&key),Some(provider)=>local_chat::set_server_key(provider,&url,&key)}
}

#[tauri::command]
async fn chat_reset(app:AppHandle,chat: State<'_,Chat>, provider: Option<String>)->Result<Option<chat::ConversationView>,String> {
    let chat=chat.inner().clone();tauri::async_runtime::spawn_blocking(move||{
    if let Some(provider) = provider {
        chat.reset_provider(&provider)?;
        pet_documents::invalidate(&app,Some(&provider));
        let view=chat.conversation(&provider)?;let _=app.emit("assistant-history-changed",&provider);Ok(Some(view))
    } else { chat.reset_checked()?;pet_documents::invalidate(&app,None);pet_chat::pet_chat_hide(app);Ok(None) }
    }).await.map_err(|_|"Não foi possível criar a conversa.".to_string())?
}

#[tauri::command]
async fn chat_cancel(chat: State<'_,Chat>, provider: Option<String>,conversation_id:Option<String>,turn:Option<u64>)->Result<bool,String> {
    let chat=chat.inner().clone();tauri::async_runtime::spawn_blocking(move||{
    if let Some(provider)=provider {chat.cancel_conversation(&provider,conversation_id.as_deref(),turn)} else {chat.cancel();true}
    }).await.map_err(|_|"Não foi possível confirmar a interrupção.".to_string())
}

#[tauri::command]
async fn chat_history(chat: State<'_,Chat>, provider:String)->Result<Vec<serde_json::Value>,String> {let chat=chat.inner().clone();tauri::async_runtime::spawn_blocking(move||chat.history(&provider)).await.map_err(|_|"Não foi possível consultar o histórico.".to_string())}

#[tauri::command]
async fn chat_conversation(chat:State<'_,Chat>,provider:String)->Result<chat::ConversationView,String> {let chat=chat.inner().clone();tauri::async_runtime::spawn_blocking(move||chat.conversation(&provider)).await.map_err(|_|"Não foi possível consultar a conversa.".to_string())?}

#[tauri::command]
async fn chat_read_conversation(chat:State<'_,Chat>,provider:String,id:String)->Result<chat::ConversationView,String> {let chat=chat.inner().clone();tauri::async_runtime::spawn_blocking(move||chat.read_conversation(&provider,&id)).await.map_err(|_|"Não foi possível consultar a conversa.".to_string())?}

#[tauri::command]
async fn chat_conversations(chat:State<'_,Chat>,provider:String,query:Option<String>)->Result<Vec<chat::ConversationSummary>,String> {let chat=chat.inner().clone();tauri::async_runtime::spawn_blocking(move||chat.conversations(&provider,query.as_deref().unwrap_or(""))).await.map_err(|_|"Não foi possível consultar as conversas.".to_string())?}

#[tauri::command]
async fn chat_restore_conversation(app:AppHandle,chat:State<'_,Chat>,provider:String,id:String)->Result<chat::ConversationView,String> {
    let chat=chat.inner().clone();tauri::async_runtime::spawn_blocking(move||{
    let view=chat.restore_conversation(&provider,&id)?;pet_documents::invalidate(&app,Some(&provider));let _=app.emit("assistant-history-changed",provider);Ok(view)
    }).await.map_err(|_|"Não foi possível retomar a conversa.".to_string())?
}

/// Copies a dropped file into the inbox and reports its name back.
#[tauri::command]
async fn ingest_file(app:AppHandle,window:tauri::WebviewWindow,path: String,provider:Option<String>,conversation_id:Option<String>,drop_id:Option<String>) -> Result<pet_documents::Attachment, String> {
    if ![island::WINDOW_LABEL,companions::LABEL,pet_chat::LABEL,pet_control::LABEL].contains(&window.label()){return Err("Entrega o documento diretamente ao pet.".into());}
    let provider=provider.unwrap_or_else(||app.state::<Shared>().settings.lock().unwrap().chat_provider.clone());
    pet_documents::ingest(&app,provider,path,conversation_id,drop_id.ok_or("O documento não tem uma entrega ativa. Volta a arrastá-lo para o pet.")?).await
}

/// The island may only ask whether a key exists — never read it.
#[tauri::command]
fn secret_present(key: String) -> bool {
    secrets::present(&key)
}

/// Whether Claude can answer: an API key, or else the user's own Claude Code.
#[tauri::command]
fn claude_ready() -> bool {
    claude::ready()
}

/// Settings → Chat → Your AI subscriptions: each provider's switch and
/// whether its terminal tool is installed (looked up again on every call).
#[tauri::command]
fn subscription_status(shared: State<Shared>) -> Vec<cli_relay::Status> {
    let settings = shared.settings.lock().unwrap().clone();
    cli_relay::status(&settings)
}

/// Discard the selected legacy binding only after a deliberate user action
/// and a committed settings write.
#[tauri::command]
fn subscription_set(app: AppHandle, shared: State<Shared>, provider: String, on: bool) -> Result<Vec<cli_relay::Status>, String> {
    if on {
        return Err("Seleciona a conta no pet correspondente.".into());
    }
    let next = settings::update_checked_with(&shared.settings,
        |next| cli_relay::clear_binding(next, &provider),
        settings::save,
        |next| { let _ = app.emit("settings-changed", next); },
    ).map_err(|error| settings::save_error("Não foi possível confirmar a ligação", &error))?;
    Ok(cli_relay::status(&next))
}

#[tauri::command]
fn secret_set(app: AppHandle, key: String, value: String) -> Result<(), String> {
    // Bound to its server's address: only local_set_key may store it.
    if matches!(key.as_str(),local_chat::CUSTOM_KEY|local_chat::LMSTUDIO_KEY) {
        return Err("use local_set_key".into());
    }
    let before = (key == "github-token").then(|| secrets::get(&key));
    secrets::set(&key, &value)?;
    if key == claude::KEY {
        voice::sync(&app);
    }
    if let Some(before) = before {
        if secrets::get(&key) != before {
            integrations::github_token_changed(&app);
        }
    }
    if key == "gitea-token" || key == "gitea-url" {
        integrations::gitea_credentials_changed(&app);
    }
    if key == "n8n-api-key" || key == "n8n-url" {
        integrations::n8n_credentials_changed(&app);
    }
    let _ = app.emit("secrets-changed", &key);
    Ok(())
}

#[tauri::command]
fn secret_clear(app: AppHandle, key: String) -> Result<(), String> {
    let had = key == "github-token" && secrets::present(&key);
    match key.as_str(){local_chat::LMSTUDIO_KEY=>local_chat::clear_lmstudio_key(),local_chat::CUSTOM_KEY=>local_chat::clear_custom_key(),_=>secrets::clear(&key)}?;
    if key == claude::KEY {
        voice::sync(&app);
    }
    if had {
        integrations::github_token_changed(&app);
    }
    if key == "gitea-token" || key == "gitea-url" {
        integrations::gitea_credentials_changed(&app);
    }
    if key == "n8n-api-key" || key == "n8n-url" {
        integrations::n8n_credentials_changed(&app);
    }
    let _ = app.emit("secrets-changed", &key);
    Ok(())
}

/// Opens the configured n8n instance — the URL lives in the Credential Manager.
#[tauri::command]
fn open_n8n() {
    if let Some(url) = secrets::get("n8n-url") {
        open_url(url);
    }
}

/// Refresh buttons in the integration cards.
#[tauri::command]
async fn refresh_integration(app: AppHandle, id: String) {
    integrations::poll_once(app, &id).await;
}

/// The GitHub card was opened: refetch its `section` ("pulse" or "activity")
/// if it is stale. The pollers still decline while the pill is off or paused.
#[tauri::command]
fn github_refresh(section: String) {
    integrations::github_refresh_if_stale(&section);
}

/// Lets the island write to the same log as the Rust side.
#[tauri::command]
fn log_line(message: String) {
    log::line(format!("ui  {message}"));
}

// ── Global shortcuts ──────────────────────────────────────────────────────────

/// How each global shortcut went: registered, taken by another app, and so on.
#[tauri::command]
fn shortcuts_status(app: AppHandle) -> shortcuts::Report {
    shortcuts::status(&app)
}

/// Settings is recording a new combination: let go of ours meanwhile, so the
/// keys reach the recorder instead of running an action. `false` takes them back.
#[tauri::command]
async fn shortcuts_suspend(app:AppHandle,suspended:bool)->Result<(),String>{
    if suspended{shortcuts::revoke(&app);}
    tauri::async_runtime::spawn_blocking(move||{
        if suspended{shortcuts::finish_suspend(&app);}else{
            let stored={let shared=app.state::<Shared>();let s=shared.settings.lock().unwrap();s.shortcuts.clone()};
            shortcuts::apply(&app,&stored);
        }
    }).await.map_err(|_|"O executor dos atalhos terminou sem confirmação; consulta o estado antes de repetir.".to_string())
}

// ── Settings window ───────────────────────────────────────────────────────────

/// WebView2 allows exactly one browser environment per app, and its options are
/// fixed by whichever webview is created first. Every window must therefore ask
/// for the *same* arguments as the island (see `additionalBrowserArgs` in
/// tauri.conf.json) — a mismatch makes the second window come up blank, with no
/// error anywhere.
pub(crate) const BROWSER_ARGS: &str = "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection --autoplay-policy=no-user-gesture-required";

/// In a dev build the pages are served by Vite, so the second window needs the
/// absolute dev URL; a bundled build resolves it inside the app bundle.
fn settings_page_url(app: &AppHandle) -> WebviewUrl {
    #[cfg(dev)]
    if let Some(mut base) = app.config().build.dev_url.clone() {
        base.set_path("/settings.html");
        return WebviewUrl::External(base);
    }
    let _ = app;
    WebviewUrl::App("settings.html".into())
}

/// The Coucou window (Flow dictation, the Notetaker and every setting of the
/// island), labelled "settings" since it grew out of the settings window.
pub const HUB_LABEL: &str = "settings";

/// The Coucou window is created hidden at launch and only ever shown and
/// hidden afterwards. A WebView2 window created later — on the main thread or
/// not — silently comes up blank in this app, so the window that works is the
/// one that exists before the island's webview does.
fn create_settings_window(app: &AppHandle) {
    let url = settings_page_url(app);
    match WebviewWindowBuilder::new(app, HUB_LABEL, url)
        .additional_browser_args(BROWSER_ARGS)
        .title("Coucou")
        .inner_size(1100.0, 720.0)
        .min_inner_size(820.0, 560.0)
        .resizable(true)
        .visible(false)
        .center()
        .build()
    {
        Ok(win) => {
            settings::review::register_window(&win);
            let this = win.clone();
            win.on_window_event(move |event| match event {
                // Closing it must only hide it, or it could never be reopened.
                tauri::WindowEvent::CloseRequested { api, .. } => {
                    api.prevent_close();
                    let _ = this.hide();
                    set_hub_shown(&this, false);
                    webview_memory::set_low(&this, true);
                }
                // Minimised (a 0×0 resize on Windows) or back from it.
                tauri::WindowEvent::Resized(_) | tauri::WindowEvent::Focused(true) => {
                    let on = this.is_visible().unwrap_or(false) && !this.is_minimized().unwrap_or(false);
                    set_hub_shown(&this, on);
                }
                _ => {}
            });
            webview_memory::set_low(&win, true); // created hidden
        }
        Err(err) => log::line(format!("Coucou window failed: {err}")),
    }
}

/// Whether the Coucou window is on screen (shown and not minimised). Its page
/// animates its canvases only then (hub/hero.ts): WebKitGTK can keep
/// `document.visibilityState` at "visible" for a hidden window, and its
/// animation loop then kept a core busy with the window closed (#792).
static HUB_SHOWN: AtomicBool = AtomicBool::new(false);

fn set_hub_shown(win: &tauri::WebviewWindow, shown: bool) {
    if HUB_SHOWN.swap(shown, Ordering::Relaxed) != shown {
        let _ = win.emit_to(HUB_LABEL, "hub-visible", shown);
    }
}

/// Whether the Coucou window is on screen, for what only it shows.
pub(crate) fn hub_is_shown() -> bool {
    HUB_SHOWN.load(Ordering::Relaxed)
}

/// The page asks once at load, in case it missed the event.
#[tauri::command]
fn hub_shown() -> bool {
    HUB_SHOWN.load(Ordering::Relaxed)
}

pub fn show_settings_window(app: &AppHandle) {
    show_hub(app, Some("general"));
}

/// Shows the Coucou window, on `page` when given ("dictation", "notes",
/// "settings", "general", "shortcuts"…).
// Latest transient UI destination, retained across frontend listener startup.
// No authority, profile mutation or scheduler; only the addressed Hub reads it.
static HUB_REQUESTED_PAGE: std::sync::Mutex<Option<String>>=std::sync::Mutex::new(None);
#[tauri::command]
fn hub_requested_page(window:tauri::WebviewWindow)->Result<Option<String>,String>{
 if window.label()!=HUB_LABEL{return Err("Esta navegação pertence à janela Coucou.".into());}
 HUB_REQUESTED_PAGE.lock().map(|page|page.clone()).map_err(|_|"A navegação está indisponível.".into())
}
pub fn show_hub(app: &AppHandle, page: Option<&str>) {
    let Some(win) = app.get_webview_window(HUB_LABEL) else {
        // Creating it at startup can fail on some machines (WebView2
        // 0x80070578, #775): try again now, on the main thread, where
        // window creation can't deadlock a command.
        log::line("Coucou window missing, creating it again");
        let handle = app.clone();
        let _ = app.run_on_main_thread(move || {
            create_settings_window(&handle);
            if let Some(win) = handle.get_webview_window(HUB_LABEL) {
                webview_memory::set_low(&win, false);
                let _ = win.show();
                let _ = win.set_focus();
                set_hub_shown(&win, true);
            }
        });
        return;
    };
    if let Some(page) = page.filter(|s|s.len()<=256&&!s.chars().any(char::is_control)) {
        if let Ok(mut pending)=HUB_REQUESTED_PAGE.lock(){*pending=Some(page.to_string());}
        let _ = win.emit("hub-page", page.to_string());
    }
    webview_memory::set_low(&win, false);
    let _ = win.unminimize();
    let _ = win.show();
    let _ = win.emit("hub-visible", true);
    let _ = win.set_focus();
    set_hub_shown(&win, true);
}

/// The argument the login item starts Coucou with.
const AUTOSTART_ARG: &str = "--autostart";

/// Coucou started with the computer, not opened by the user: the window stays hidden.
pub fn launched_at_login() -> bool {
    std::env::args().any(|a| a == AUTOSTART_ARG)
}

#[tauri::command]
fn open_settings_window(app: AppHandle, page: Option<String>) {
    show_hub(&app, Some(page.as_deref().unwrap_or("general")));
}

fn voice_request(args: &[String]) -> bool {
    args.iter().any(|arg| arg == "--voice-session")
}

pub fn run() {
    #[cfg(target_os="linux")]
    if flow::clipboard_read::entry(){return;}
    #[cfg(target_os="linux")]
    if flow::clipboard_write::entry(){return;}
    #[cfg(target_os="linux")]
    if pet_calendar::helper::entry() {return;}
    if gravity_hook::maybe_run() {return;}
    if agents::gravity_config_cli() {return;}
    let context=tauri::generate_context!();
    #[cfg(target_os="linux")]
    if pet_data::restore_cli::entry(&context.config().identifier){return;}
    #[cfg(target_os="linux")]
    if pet_data::backup_cli::entry(&context.config().identifier){return;}
    platform::prepare_environment();
    let gate = Arc::new(PollGate::new());

    let mut builder = tauri::Builder::default()
        .manage(startup_requests::Requests::initial(&std::env::args().collect::<Vec<_>>()))
        .plugin(tauri_plugin_single_instance::init(|app, argv, _cwd| {
            startup_requests::receive(app,&argv);
        }))
        .plugin(navigation::plugin())
        .plugin(tauri_plugin_autostart::init(MacosLauncher::LaunchAgent, Some(vec![AUTOSTART_ARG])));
    // Where no global shortcut can work, the plugin isn't even started.
    if platform::global_shortcuts_blocked().is_none() {
        builder = builder.plugin(shortcuts::plugin());
    }

    builder
        .manage(Pending::default())
        .manage(account_usage::Runtime::default())
        .manage(shortcuts::Registry::default())
        .invoke_handler(tauri::generate_handler![
            boot,
<<<<<<< HEAD
            startup_requests::dispatch_primary_shortcut,
||||||| eec7a571
=======
            mail::mail_refresh,
            mail::mail_more,
            mail::mail_search,
            mail::mail_detail,
            mail::mail_open,
            mail::mail_act,
            mail::mail_triage,
            mail::mail_triage_set,
            mail::mail_journal_clear,
            mail::mail_undo,
            mail::mail_plan_show,
            mail::mail_plan_test,
            mail::mail_plan_start,
            mail::mail_plan_cancel,
>>>>>>> 5fce3d31d7af17a7270ab9f48bedf2537b6345ca
            save_settings,
            settings_io_status,
            settings::review::settings_review_prepare,
            settings::review::settings_review_apply,
            settings::review::settings_review_cancel,
            pet_autostart_settings_patch,
            pet_autostart_settings::native::pet_autostart_review_prepare,
            pet_autostart_settings::native::pet_autostart_review_apply,
            pet_autostart_settings::native::pet_autostart_review_cancel,
            pet_autostart_settings::native::pet_autostart_review_status,
            pet_center_settings_patch,
            pet_roster_settings_patch,
            pet_model::pet_model_select,
            pet_usage::pet_usage,
            account_usage::pet_account_usage,
            account_usage::pet_account_usage_refresh,
            pet_observability::pet_observability,
            pet_observability::pet_session_lookup,
            set_system_languages,
            set_collapsed,
            set_island_rect,
            focus_window,
            reposition,
            fit_zoom,
            hub_shown,
            list_monitors,
            open_url,
            open_gitlab_url,
            open_gitea,
            open_gitea_url,
            open_in_vscode,
            open_session,
            launch::launch_session,
            launch::pick_folder,
            open_claude_desktop,
            open_file_in_vscode,
            quit_app,
            hooks_status,
            agent_hooks_status,
            hooks_preview,
            hooks_apply,
            agent_hooks_list,
            agent_hooks_preview,
            agent_hooks_apply,
            status_line_preview,
            status_line_apply,
            codex_plan_usage,
            approval_decision,
            approval_answer,
            approval_ack,
            pipe::approval_presented,
            pipe::external_approvals::relay_external_approval_status,
            pipe::external_approvals::relay_external_approval_set,
            approval_decline,
            agy_approvals::agy_approvals_status,
            agy_approvals::agy_approvals_set_enabled,
            log_line,
            chat_send,
            chat_models,
            cli_chat::assistant_set_workspace,
            cli_chat::cli_agent_answer,
            cli_chat::cli_agent_pending,
            claude_api_models,
            local_connect,
            local_set_key,
            chat_reset,
            chat_cancel,
            chat_history,
            chat_conversation,
            chat_read_conversation,
            chat_conversations,
            chat_restore_conversation,
            conversation_purge::chat_purge_review,
            conversation_purge::chat_purge_commit,
            conversation_purge::chat_purge_cancel,
            conversation_purge::chat_purge_recoveries,
            conversation_purge::chat_purge_recovery_review,
            pet_management::pet_management,
            pet_management::pet_cached_usage,
            pet_management::station_history::pet_station_history,
            pet_management::pet_focus_session,
            pet_panel::pet_panel_open,
            pet_panel::pet_panel_hide,
            pet_panel::pet_panel_context,
            pet_config::pet_configuration,
            pet_capabilities::pet_capabilities_snapshot,
            pet_capabilities::pet_capabilities_target,
            pet_runtime::rules::recovery_api::pet_runtime_rule_probe_recovery_prepare,
            pet_runtime::rules::recovery_api::pet_runtime_rule_probe_recovery_confirm,
            pet_runtime::rules::intent_retirement_api::pet_runtime_rule_intent_retirement_prepare,
            pet_runtime::rules::intent_retirement_api::pet_runtime_rule_intent_retirement_confirm,
            pet_runtime::rules::succession_api::pet_runtime_rule_succession_prepare,
            pet_runtime::rules::succession_api::pet_runtime_rule_succession_confirm,
            pet_runtime::rules::revision_api::pet_runtime_rule_revision_prepare,
            pet_runtime::rules::revision_api::pet_runtime_rule_revision_confirm,
            pet_runtime::rules::authority_api::pet_runtime_rule_authority_prepare,
            pet_runtime::rules::authority_api::pet_runtime_rule_authority_confirm,
            pet_runtime::rules::authority_api::pet_runtime_rule_authority_status,
            pet_runtime::rules::authority_api::pet_runtime_rule_authority_revoke,
            pet_runtime::rules::occurrences::pet_runtime_rule_occurrence_admit,
            pet_runtime::rules::calendar_materialization::pet_runtime_rule_calendar_prepare,
            #[cfg(target_os="linux")]
            pet_runtime::project_goal_observation::pet_runtime_project_goal_observation_prepare,
            pet_runtime::rules::pet_runtime_rules,
            pet_runtime::rules::pet_runtime_rule_save,
            pet_runtime::rules::pet_runtime_rule_preview,
            pet_runtime::pet_runtime_create,
            pet_runtime::pet_runtime_create_deterministic,
            pet_runtime::pet_runtime_list,
            pet_runtime::pet_runtime_read,
            pet_runtime::pet_runtime_reconcile,
            pet_runtime::pet_runtime_history,
            pet_runtime::pet_runtime_prepare_funded_goal,
            pet_runtime::pet_runtime_prepare_recursive_funded_goal,
            pet_runtime::pet_runtime_prepare_received_result_goal,
            pet_runtime::pet_runtime_confirm_received_result_goal,
            pet_runtime::pet_runtime_confirm_funded_goal,
            pet_runtime::pet_runtime_confirm_recursive_funded_goal,
            pet_runtime::pet_runtime_prepare_received_goal,
            pet_runtime::pet_runtime_received_work,
            pet_runtime::pet_runtime_work_report_draft,
            #[cfg(target_os="linux")]
            pet_runtime::project_decision::pet_runtime_project_decision_read,
            #[cfg(target_os="linux")]
            pet_runtime::project_decision::pet_runtime_project_decision_prepare,
            #[cfg(target_os="linux")]
            pet_runtime::project_decision::pet_runtime_project_decision_confirm,
            #[cfg(target_os="linux")]
            pet_runtime::project_decision::pet_runtime_project_decision_cancel,
            pet_runtime::pet_runtime_delegations,
            pet_runtime::pet_runtime_peer_feedback,
            pet_runtime::pet_runtime_prepare_delegation_withdrawal,
            pet_runtime::pet_runtime_confirm_delegation_withdrawal,
            pet_runtime::pet_runtime_prepare_delegation_branch,
            pet_runtime::pet_runtime_confirm_delegation_branch,
            pet_runtime::pet_runtime_confirm_received_goal,
            pet_runtime::pet_runtime_prepare_restored_future,
            pet_runtime::pet_runtime_confirm_restored_future,
            pet_runtime::pet_runtime_prepare_retirement,
            pet_runtime::pet_runtime_confirm_retirement,
            pet_runtime::pet_runtime_prepare_recovery,
            pet_runtime::pet_runtime_prepare_peer_resume,
            pet_runtime::pet_runtime_confirm_recovery,
            pet_runtime::pet_runtime_mutate,
            pet_runtime::pet_runtime_import_legacy,
            pet_runtime::pet_runtime_prepare_context,
            pet_runtime::pet_runtime_context_read,
            pet_runtime::pet_runtime_prepare_deterministic,
            pet_runtime::pet_runtime_prepare_system,
            pet_runtime::pet_runtime_prepare_result_disclosure,
            pet_runtime::pet_runtime_prepare_deterministic_continuation,
            pet_runtime::pet_runtime_verify_deterministic,
            pet_runtime::pet_runtime_prepare_admission,
            pet_runtime::pet_runtime_prepare_continuation,
            pet_runtime::pet_runtime_prepare_planning,
            pet_runtime::pet_runtime_start_driver,
            pet_runtime::pet_runtime_driver_status,
            pet_runtime::pet_runtime_confirm_admission,
            pet_runtime::pet_runtime_admission_status,
            pet_runtime::pet_runtime_claim,
            pet_runtime::pet_runtime_claim_status,
            pet_runtime::pet_runtime_release_claim,
            pet_runtime::pet_runtime_close_deterministic,
            pet_runtime::pet_runtime_native_plan_revisions,
            pet_runtime::pet_runtime_prepare_native_plan_revision,
            pet_runtime::pet_runtime_confirm_native_plan_revision,
            pet_runtime::pet_runtime_ack_native_plan_revision,
            pet_runtime::pet_runtime_abandon_native_plan_revision,
            pet_runtime::pet_runtime_respond_once,
            pet_runtime::pet_runtime_result,
            pet_runtime::pet_runtime_pending_messages,
            pet_runtime::pet_runtime_prepare_message_retirement,
            pet_runtime::pet_runtime_confirm_message_retirement,
            pet_runtime::pet_runtime_prepare_message,
            pet_runtime::pet_runtime_confirm_message,
            pet_runtime::pet_runtime_message_result,
            pet_runtime::pet_runtime_message_inbox,
            pet_runtime::pet_runtime_prepare_step,
            pet_runtime::pet_runtime_confirm_step,
            pet_runtime::pet_runtime_run_step,
            pet_runtime::pet_runtime_step_result,
            pet_runtime::pet_runtime_recover_step,
            pet_runtime::pet_runtime_prepare_recipe,
            pet_runtime::pet_runtime_request_recipe,
            pet_runtime::pet_runtime_goal_pending,
            pet_runtime::pet_runtime_goal_answer,
            pet_runtime::pet_runtime_refresh_readiness,
            pet_runtime::pet_runtime_confirm_recipe,
            pet_runtime::pet_runtime_run_recipe,
            pet_runtime::pet_runtime_recipe_progress,
            pet_runtime::pet_runtime_complete_recipe,
            pet_config::pet_roster,
            pet_config::pet_configuration_save,
            pet_config::pet_inference_set,
            pet_config::system_access::pet_system_access_set,
            pet_audio::pet_sound_snapshot,
            pet_health::pet_health_snapshot,
            pet_health::pet_health_baseline,
            pet_host_inventory::pet_host_inventory,
            pet_host_packages::pet_host_rpm_packages,
            pet_audio::pet_sound_control,
            pet_sources::pet_source_configuration,
            pet_sources::pet_source_configuration_save,
            pet_memory::pet_memory_list,
            pet_memory::pet_memory_mutate,
            pet_memory::projects::pet_memory_project_list,
            pet_memory::projects::pet_memory_project_mutate,
            pet_draft_mode,
            #[cfg(target_os="linux")]pet_drafts::pet_draft_read,
            #[cfg(target_os="linux")]pet_drafts::pet_draft_write,
            #[cfg(target_os="linux")]pet_drafts::pet_draft_import,
            #[cfg(target_os="linux")]pet_drafts::pet_draft_list,
            #[cfg(target_os="linux")]pet_drafts::pet_draft_recovery_review,
            #[cfg(target_os="linux")]pet_drafts::pet_draft_recovery_copy,
            #[cfg(target_os="linux")]pet_drafts::pet_draft_sources,
            #[cfg(target_os="linux")]pet_drafts::pet_draft_reconcile_review,
            #[cfg(target_os="linux")]pet_drafts::pet_draft_reconcile_commit,
            #[cfg(target_os="linux")]pet_memory::manual::pet_memory_context_prepare,
            #[cfg(target_os="linux")]pet_memory::manual::pet_memory_context_cancel,
            assistant_tasks::assistant_tasks,
            assistant_tasks::assistant_cancel_task,
            assistant_tasks::assistant_resume_task,
            ingest_file,
            pet_files::pet_mail_draft,
            pet_documents::pet_document_context,
            pet_documents::pet_document_contexts,
            pet_documents::pet_document_inventory,
            pet_documents::pet_document_review,
            pet_documents::pet_document_renew,
            pet_documents::pet_document_review_cancel,
            pet_documents::pet_document_retention_inventory,
            pet_documents::pet_document_purge_review,
            pet_documents::pet_document_purge_recovery_review,
            pet_documents::pet_document_purge_commit,
            pet_documents::pet_document_purge_cancel,
            pet_documents::pet_document_ingest_drop,
            pet_documents::pet_document_remove,
            pet_documents::pet_document_clear,
            pet_documents::pet_document_cancel_drop,
            secret_present,
            claude_ready,
            subscription_status,
            subscription_set,
            secret_set,
            secret_clear,
            refresh_integration,
            github_refresh,
            open_n8n,
            open_settings_window,
            hub_requested_page,
            set_paused,
            shortcuts_status,
            shortcuts::review::shortcuts_review_prepare,
            shortcuts::review::shortcuts_review_prepare_current_scope,
            shortcuts::review::shortcuts_review_inspect,
            shortcuts::review::shortcuts_review_cancel,
            shortcuts::review::shortcuts_review_apply,
            shortcuts::review::reconciliation::shortcuts_reconcile_prepare,shortcuts::review::reconciliation::shortcuts_reconcile_inspect,shortcuts::review::reconciliation::shortcuts_reconcile_apply,
            shortcuts::review::shortcuts_review_status,
            #[cfg(target_os="linux")]
            shortcuts::preferences::shortcuts_settings_patch,
            shortcuts_suspend,
            phone_link::phone_link_status,
            phone_link::phone_link_set_enabled,
            phone_link::phone_link_pairing,
            phone_link::phone_link_new_pairing,
            phone_link::phone_link_publish,
            phone_link::phone_link_publish_question,
            phone_link::phone_link_publish_prefs,
            phone_link::phone_answers_status,
            phone_link::phone_answers_set_enabled,
            phone_link::phone_diffs_status,
            phone_link::phone_diffs_set_enabled,
            phone_link::phone_link_send_diff,
            phone_link::phone_usage_status,
            phone_link::phone_usage_set_enabled,
            phone_link::phone_recap_status,
            phone_link::phone_recap_set_enabled,
            phone_link::phone_relay_status,
            phone_link::phone_relay_set,
            phone_link::phone_relay_set_access,
            phone_link::phone_link_publish_usage,
            phone_link::phone_link_publish_recap,
            phone_link::phone_services_status,
            phone_link::phone_services_set,
            phone_link::phone_link_publish_services,
            phone_link::phone_details_status,
            phone_link::phone_details_set_enabled,
            phone_link::phone_chat_status,
            phone_link::phone_chat_set_enabled,
            phone_link::phone_chat_set_models,
            recap::recap_history,
            recap::recap_prefs,
            recap::recap_set_enabled,
            recap::recap_set_hide_projects,
            recap::recap_mark_shown,
            recap::recap_clear,
            recap::recap_save_png,
            recap::recap_reveal_saved,
            companions::companions_configure,
            pet_control::pet_control_configure,
            pet_control::pet_control_open,
            pet_system::pet_system_panel,
            pet_system::pet_system_status,
            pet_system::pet_system_tray,
            pet_audio::pet_audio_snapshot,
            pet_audio::pet_audio_control,
            pet_audio::pet_system_audio_snapshot,
            pet_audio::pet_system_audio_control,
            pet_control::pet_control_input,
            pet_control::pet_control_context,
            pet_native_binding::pet_control_navigation_context,
            pet_native_binding::pet_control_navigate,
            pet_bluetooth::pet_system_bluetooth_read,
            pet_native_network::pet_system_network_read,
            pet_native_network::pet_system_network_view,
            pet_native_network::pet_system_network_scan,
            pet_native_network::pet_system_network_enable_wifi,
            pet_native_network::pet_system_network_disable_wifi,
            pet_native_network::pet_system_network_ticket,
            pet_native_network::pet_system_network_cancel,
            pet_chat::pet_chat_open,
            pet_chat::pet_chat_context,
            pet_chat::pet_chat_hide,
            pet_chat::pet_chat_layout,
            pet_chat::pet_chat_rect,
            pet_chat::pet_chat_pointer,
            session_chat_adapter::session_chat_list,
            session_chat_adapter::session_chat_history,
            session_chat_adapter::session_chat_send,
            session_chat_adapter::session_chat_cancel,
            session_chat_adapter::session_chat_managed_create,
            session_chat_adapter::session_chat_managed_list,
            session_chat_adapter::session_chat_managed_inspect,
            session_chat_adapter::session_chat_managed_open,
            session_chat_adapter::session_chat_managed_release,
            companions::companions_input,
            companions::companions_open,
            companions::companions_anchor,
            pet_presence::companions_presence,
            desktop::desktop_mochi_info,
            desktop::desktop_mochi_pick_up,
            desktop::desktop_mochi_carry,
            desktop::desktop_mochi_carry_end,
            desktop::desktop_mochi_drag_begin,
            desktop::desktop_mochi_drag_move,
            desktop::desktop_mochi_drag_end,
            desktop::desktop_mochi_fly_out,
            desktop::desktop_mochi_fly_home,
            desktop::desktop_mochi_set_asleep,
            sounds::custom_sounds,
            sounds::custom_sound,
            sounds::reveal_sounds_folder,
            sounds::reload_sounds,
            spotify::spotify_refresh,
            spotify::spotify_control,
            spotify::spotify_play_item,
            spotify::spotify_open,
            spotify::spotify_installed,
            whatsapp::whatsapp_island,
            whatsapp::whatsapp_open,
            whatsapp::whatsapp_close,
            whatsapp::whatsapp_open_app,
            whatsapp::whatsapp_send,
            whatsapp::whatsapp_ignore,
            whatsapp::whatsapp_unignore,
            whatsapp::whatsapp_settings,
            whatsapp::whatsapp_set_options,
            whatsapp::whatsapp_save_gateway,
            whatsapp::whatsapp_test,
            whatsapp::whatsapp_install,
            flow::flow_status,
            flow::flow_set_prefs,
            flow::flow_history,
            flow::flow_delete,
            flow::flow_clear,
            flow::flow_stats,
            flow::flow_words,
            flow::flow_set_words,
            flow::flow_snippets,
            flow::flow_set_snippets,
            flow::flow_styles,
            flow::flow_set_styles,
            flow::flow_running_apps,
            flow::flow_copy,
            flow::flow_copy_last,
            flow::flow_paste_again,
            flow::flow_models_download,
            flow::flow_models_remove,
            flow::pill_state,
            flow::pill_hot,
            flow::pill_hover,
            flow::pill_action,
            notes::notes_state,
            notes::notes_start,
            notes::notes_stop,
            notes::notes_rename,
            notes::notes_rename_speaker,
            notes::notes_toggle_todo,
            notes::notes_delete,
            notes::notes_summarize,
            notes::notes_retry,
            notes::notes_markdown,
            notes::notes_export,
            voice::voice_done,
            voice::voice_say_native,
            voice::voice_preview,
            voice::session::voice_session_toggle,
            voice::session::voice_session_start,
            voice::session::voice_learn_alias,
            update::update_status,
            update::update_set_consent,
            update::update_check,
            update::update_shown,
            update::update_show,
            update::update_later,
            tray::tray_update_hint,
            update::update_dismiss,
            update::update_install,
            update::update_open_page,
        ])
        .setup(move |app| {
            let handle = app.handle().clone();
            #[cfg(target_os="linux")]
            let loaded=pet_data::bootstrap::install(&handle)?;
            #[cfg(not(target_os="linux"))]
            let loaded=settings::load();
            i18n::set_picked(&loaded.language);
            let current_settings=Arc::new(Mutex::new(loaded.clone()));
            settings::install_effect_source(&current_settings)?;
            // Initialize the existing profile once, outside resource/chat
            // locks. Failure leaves local inference unavailable and visible
            // through its usual configuration diagnostics.
            let _=pet_config::read();
            app.manage(Shared {settings:current_settings.clone(),gate:gate.clone()});
            app.manage(Chat::persistent(platform::data_dir().join("assistant").join("conversations.json")).with_resource_settings(current_settings));
            app.manage(recap::load());
            pet_native_binding::setup(&handle,loaded.pet_system_center);
            pet_observability::runtime::start(&handle);
            app.manage(phone_link::PhoneLink::new(handle.clone()));
            tray::build(&handle)?;
            // Before the island: see create_settings_window.
            create_settings_window(&handle);
            pet_panel::create(&handle);
            // Same rule for Mochi's desktop window and the dictation pill.
            desktop::setup(&handle);
            companions::setup(&handle);
            pet_control::create(&handle);
            pet_chat::setup(&handle);
            pet_presence::setup(&handle);
            flow::setup(&handle);
            notes::setup(&handle);
            #[cfg(target_os="linux")]pet_runtime::start(handle.clone());

            if let Some(win) = island::window(&handle) {
                #[cfg(target_os="linux")]if let Err(error)=linux_documents::install(&win){log::line(error);}
                // Where Tauri takes the drop itself (Linux), its paths are the
                // ones ingest_file may copy (files.rs).
                win.on_window_event(|event| {
                    if let tauri::WindowEvent::DragDrop(tauri::DragDropEvent::Drop { paths, .. }) = event {
                        files::allow_dropped(paths.iter().map(|p| p.to_string_lossy().to_string()));
                    }
                });
                #[cfg(target_os="linux")]platform::set_pointer_watch(false);
                platform::make_non_activating(&win);
                #[cfg(windows)]
                webview_drop::install(&handle);
                island::apply_geometry(&handle, &loaded.screen, None);
                let _ = win.show();
            }
            gate.collapsed.store(cfg!(target_os="linux"), Ordering::Relaxed);
            // Nothing drawn yet, so nothing takes the mouse until the page
            // reports the island's shape.
            if !platform::CURSOR_POLL {
                island::refresh_click_through(&handle, &gate);
            }
            #[cfg(target_os="linux")]island::spawn_display_watch(handle.clone());
            #[cfg(not(target_os="linux"))]{
                gate.set_active(true);
                island::spawn_cursor_poll(handle.clone(), gate.clone());
            }

            log::line(format!("--- Coucou {} started ---", env!("CARGO_PKG_VERSION")));
            hooks::ensure_hook_exe(&handle);
            pipe::start(handle.clone());
            phone_link::start_if_enabled(&handle);
            integrations::start(handle.clone());
            mail::start(handle.clone());
            spotify::sync(&handle, &loaded.active_integrations);
            // WhatsApp (experimental): nothing runs unless it is turned on and its pill is active.
            whatsapp::start(&handle, &loaded.active_integrations);
            shortcuts::apply(&handle, &loaded.shortcuts);
            update::start(handle.clone());
            // Registration is an explicit reviewed effect on Linux. Startup
            // only observes; drift or a missing outcome never triggers replay.
            #[cfg(target_os="linux")]if loaded.autostart{
                if pet_autostart::native::native_plan(true).map(|p|p.already_matches()).unwrap_or(false)==false{
                    log::line("O registo de arranque difere da preferência ou não pôde ser observado; requer revisão explícita, sem reescrita no arranque.");
                }
            }
            #[cfg(not(target_os="linux"))]if loaded.autostart{let _=pet_autostart::set(&handle,true);}
            let open_window = flow::get(&handle).map(|f| f.store.lock().unwrap().prefs.open_at_launch).unwrap_or(true);
            let arguments = std::env::args().collect::<Vec<_>>();
            let voice_requested = voice_request(&arguments);
            let preview_requested = arguments.iter().any(|arg| arg == "--voice-preview");
            if open_window && !launched_at_login() && !voice_requested && !preview_requested {
                show_hub(&handle, None);
            }
            startup_requests::ready(&handle);
            Ok(())
        })
        .build(context)
        .expect("error while building Coucou")
        .run(|app, event| {
            // Withdraw the phone link's announcement on the local network before the process ends.
            if let tauri::RunEvent::Exit = event {
                #[cfg(target_os="linux")]
                flow::clipboard_write::shutdown(app);
                pet_native_binding::shutdown(app);
                pet_system::release_on_exit();
                phone_link::stop_on_exit(app);
                notes::shutdown(app);
                pet_observability::runtime::shutdown_on_exit(app);
                // GOWA started by Coucou stops with it; the conversations were only in memory.
                whatsapp::shutdown();
            }
        });
}

#[cfg(test)]
mod tests {
    use super::{diff_file, is_forge_instance_url};

    #[test]
    fn forge_links_stay_on_the_configured_instance() {
        let instance = reqwest::Url::parse("https://git.example.com/team/").unwrap();
        assert!(is_forge_instance_url(
            &reqwest::Url::parse("https://git.example.com/team/me/project").unwrap(),
            &instance,
        ));
        assert!(!is_forge_instance_url(
            &reqwest::Url::parse("https://git.example.com/other/project").unwrap(),
            &instance,
        ));
        assert!(!is_forge_instance_url(
            &reqwest::Url::parse("https://evil.example/team/me/project").unwrap(),
            &instance,
        ));
    }

    #[test]
    fn voice_cli_routes_only_explicit_requests() {
        let args = |words: &[&str]| words.iter().map(|word| word.to_string()).collect::<Vec<_>>();
        assert!(super::voice_request(&args(&["coucou", "--voice-session"])));
        assert!(!super::voice_request(&args(&["coucou", "--shortcut", "voiceTalk"])));
        assert!(!super::voice_request(&args(&["coucou", "--shortcut", "openChat"])));
        assert!(!super::voice_request(&args(&["coucou", "voiceTalk"])));
        assert!(!super::voice_request(&args(&["coucou", "--voice-preview"])));
    }

    #[test]
    fn only_an_existing_file_by_its_full_path_reaches_the_editor() {
        let dir = std::env::temp_dir().join(format!("coucou-diff-file-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("edited.ts");
        std::fs::write(&file, "x").unwrap();

        assert!(diff_file(&file.to_string_lossy()).is_some());
        // A folder, a missing file, a relative path or an option never pass.
        assert!(diff_file(&dir.to_string_lossy()).is_none());
        assert!(diff_file(&dir.join("missing.ts").to_string_lossy()).is_none());
        assert!(diff_file("edited.ts").is_none());
        assert!(diff_file("--help").is_none());
        assert!(diff_file("").is_none());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
