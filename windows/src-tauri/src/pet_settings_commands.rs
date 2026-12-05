//! Tauri commands for pet settings (fork-only; registered in lib.rs).

use crate::*;

#[tauri::command]
pub(crate) fn settings_io_status(window:tauri::WebviewWindow)->Result<settings::IoStatus,String>{
    if ![HUB_LABEL,island::WINDOW_LABEL,"settings",companions::LABEL,pet_chat::LABEL,pet_control::LABEL,pet_panel::LABEL].contains(&window.label()){
        return Err("Abre a gestão ou a conversa do pet para consultar este estado.".into());
    }
    Ok(settings::effect_status())
}

#[tauri::command]
pub(crate) async fn pet_autostart_settings_patch(app:AppHandle,window:tauri::WebviewWindow,patch:pet_autostart_settings::Patch)->Result<pet_autostart_settings::Receipt,String>{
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
pub(crate) async fn pet_roster_settings_patch(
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
pub(crate) async fn pet_center_settings_patch(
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
