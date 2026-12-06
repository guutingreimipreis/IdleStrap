use crate::{model::Result, native, sessions::Shared};
use std::time::{Duration, Instant};
use tauri::{AppHandle, State};
use tauri_plugin_updater::{Update, UpdaterExt};
use tokio::sync::Mutex;

#[derive(Default)]
pub struct AvailableUpdate(Mutex<Option<Update>>);

#[tauri::command]
pub async fn check_for_update(
    app: AppHandle,
    available: State<'_, AvailableUpdate>,
) -> Result<Option<String>> {
    let mut pending = available.0.try_lock().map_err(|_| "Já existe uma atualização em andamento.")?;
    *pending = None;
    let updater = app.updater_builder().timeout(Duration::from_secs(30)).build()
        .map_err(|_| "O serviço de atualização está indisponível.")?;
    *pending = updater.check().await.map_err(|_| {
        "Não foi possível verificar atualizações. Confira a conexão e tente novamente."
    })?;
    Ok(pending.as_ref().map(|update| update.version.clone()))
}

#[tauri::command]
pub async fn install_update(
    available: State<'_, AvailableUpdate>,
    shared: State<'_, Shared>,
) -> Result<()> {
    let mut pending = available.0.try_lock().map_err(|_| "Já existe uma atualização em andamento.")?;
    let update = pending.as_ref().ok_or("Busque atualizações novamente.")?;
    let bytes = update.download(|_, _| {}, || {}).await.map_err(|_| {
        "O download falhou ou a assinatura do instalador não pôde ser verificada."
    })?;
    shared.0.runtime.lock().unwrap().close_all_roblox();
    let graceful_deadline = Instant::now() + Duration::from_secs(8);
    let deadline = graceful_deadline + Duration::from_secs(4);
    let mut forced = false;
    loop {
        {
            let mut runtime = shared.0.runtime.lock().unwrap();
            let game_open = native::windows().into_iter()
                .any(|(pid, window)| native::is_roblox_window(pid, window));
            if !runtime.tracked() && !game_open {
                update.install(bytes).map_err(|_| "Não foi possível iniciar a instalação da atualização.".to_string())?;
                *pending = None;
                return Ok(());
            }
            if !forced && Instant::now() >= graceful_deadline {
                runtime.finish_closing_tracked_roblox()?;
                forced = true;
            }
        }
        if Instant::now() >= deadline {
            return Err("O Roblox ainda está aberto. Feche as janelas restantes e tente de novo.".into());
        }
        tokio::time::sleep(Duration::from_millis(300)).await;
    }
}
