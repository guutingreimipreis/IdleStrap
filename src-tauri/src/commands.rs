use crate::{
    login::{Login, LoginStatus},
    model::{
        Account, Appearance, Checkpoint, Favorite, LaunchPreset, Result, Settings, Store, Target,
        Workspace,
    },
    native,
    optimizer::AltOptimizationConfig,
    roblox,
    sessions::{Event, SessionView, Shared},
};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, State};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountView {
    id: u64,
    name: String,
    alias: String,
    main: bool,
    reconnect: bool,
    afk: bool,
    click_x: Option<u16>,
    click_y: Option<u16>,
    optimization: AltOptimizationConfig,
}

impl From<&Account> for AccountView {
    fn from(account: &Account) -> Self {
        Self {
            id: account.id,
            name: account.name.clone(),
            alias: account.alias.clone(),
            main: account.main,
            reconnect: account.reconnect,
            afk: account.afk,
            click_x: account.click_x,
            click_y: account.click_y,
            optimization: account.optimization.clone(),
        }
    }
}

#[derive(Serialize)]
pub struct Snapshot {
    accounts: Vec<AccountView>,
    sessions: Vec<SessionView>,
    settings: Settings,
    appearance: Appearance,
    queue: Vec<u64>,
    events: Vec<Event>,
    favorites: Vec<Favorite>,
    recent: Vec<Target>,
    presets: Vec<LaunchPreset>,
    recovery: Option<String>,
    can_cancel: bool,
    login: LoginStatus,
    multi_active: bool,
    workspace: Workspace,
    checkpoint: Option<Checkpoint>,
    webhook: crate::webhook::WebhookView,
}

#[tauri::command]
pub fn snapshot(state: State<'_, Shared>, login: State<'_, Login>) -> Snapshot {
    let login = login.status();
    let store = state.inner().0.store.lock().unwrap();
    let runtime = state.inner().0.runtime.lock().unwrap();
    Snapshot {
        accounts: store.data.accounts.iter().map(AccountView::from).collect(),
        sessions: runtime.views(),
        settings: store.data.settings.clone(),
        appearance: store.data.appearance.clone(),
        queue: runtime.queue.clone(),
        events: runtime.events.iter().cloned().collect(),
        favorites: store.data.favorites.clone(),
        recent: store.data.recent.clone(),
        presets: store.data.presets.clone(),
        recovery: store.load_error.clone(),
        can_cancel: runtime.can_cancel(),
        login,
        multi_active: runtime.multi_active(),
        workspace: store.data.workspace.clone(),
        checkpoint: store.data.checkpoint.clone(),
        webhook: (&store.data.webhook).into(),
    }
}

#[tauri::command]
pub async fn add_account(state: State<'_, Shared>, session: String) -> Result<AccountView> {
    state.inner().0.store.lock().unwrap().ensure_available()?;
    let session = roblox::normalize_session(&session)?;
    let user = roblox::user(&state.inner().0.client, &session).await?;
    persist_account(state.inner(), user, session)
}

pub(crate) fn persist_account(
    state: &Shared,
    user: roblox::User,
    session: String,
) -> Result<AccountView> {
    state.0.store.lock().unwrap().update(|data| {
        let account = match data
            .accounts
            .iter_mut()
            .find(|account| account.id == user.id)
        {
            Some(account) => {
                account.session = session;
                account.name = user.name;
                account
            }
            None => {
                data.accounts.push(Account {
                    id: user.id,
                    name: user.name,
                    session,
                    afk: true,
                    ..Account::default()
                });
                data.accounts.last().unwrap()
            }
        };
        Ok(AccountView::from(&*account))
    })
}

#[tauri::command]
pub async fn account_photos(
    state: State<'_, Shared>,
    ids: Vec<u64>,
) -> Result<std::collections::HashMap<u64, Vec<String>>> {
    if ids.is_empty() || ids.len() > 50 {
        return Err("Solicite de 1 a 50 fotos por vez.".into());
    }
    let shared = state.inner();
    roblox::account_photos(&shared.0.client, &ids).await
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountEdit {
    id: u64,
    alias: String,
    main: bool,
    reconnect: bool,
    afk: bool,
    click_x: Option<u16>,
    click_y: Option<u16>,
}

#[tauri::command]
pub fn edit_account(state: State<'_, Shared>, edit: AccountEdit) -> Result<()> {
    if edit.alias.chars().count() > 48
        || edit.alias.chars().any(char::is_control)
        || edit.click_x.is_some_and(|x| x > 1000)
        || edit.click_y.is_some_and(|y| y > 1000)
        || edit.click_x.is_some() != edit.click_y.is_some()
    {
        return Err("Revise o apelido e o ponto de clique.".into());
    }
    let mut store = state.0.store.lock().unwrap();
    let mut runtime = state.0.runtime.lock().unwrap();
    if edit.main
        && store
            .data
            .accounts
            .iter()
            .any(|account| account.id == edit.id && !account.main)
    {
        runtime.protect_main(edit.id)?;
    }
    store.update(|data| {
        let account = data
            .accounts
            .iter_mut()
            .find(|account| account.id == edit.id)
            .ok_or("Conta não encontrada.")?;
        account.alias = edit.alias.trim().into();
        account.main = edit.main;
        account.reconnect = edit.reconnect;
        account.afk = edit.afk;
        account.click_x = edit.click_x;
        account.click_y = edit.click_y;
        Ok(())
    })?;
    runtime.account_role(edit.id, edit.main);
    Ok(())
}

#[tauri::command]
pub fn save_alt_optimization(
    state: State<'_, Shared>,
    id: u64,
    config: Option<AltOptimizationConfig>,
) -> Result<()> {
    let restoring = config.is_none();
    let config = config.unwrap_or_default();
    config.validate()?;
    let mut store = state.0.store.lock().unwrap();
    store.update(|data| {
        let account = data
            .accounts
            .iter_mut()
            .find(|account| account.id == id)
            .ok_or("Conta não encontrada.")?;
        if account.main {
            return Err("Conta Principal protegida (otimizações bloqueadas).".into());
        }
        account.optimization = config.clone();
        Ok(())
    })?;
    state
        .0
        .runtime
        .lock()
        .unwrap()
        .optimization_changed(id, config, restoring)
}

#[tauri::command]
pub fn remove_accounts(state: State<'_, Shared>, ids: Vec<u64>) -> Result<()> {
    let mut store = state.inner().0.store.lock().unwrap();
    let mut runtime = state.inner().0.runtime.lock().unwrap();
    if runtime
        .views()
        .iter()
        .any(|session| ids.contains(&session.id))
        || runtime.queue.iter().any(|id| ids.contains(id))
    {
        return Err("Feche as sessões e cancele a fila antes de remover as contas.".into());
    }
    store.update(|data| {
        data.accounts.retain(|entry| !ids.contains(&entry.id));
        for preset in &mut data.presets {
            preset.accounts.retain(|id| !ids.contains(id));
        }
        data.presets.retain(|preset| !preset.accounts.is_empty());
        Ok(())
    })?;
    runtime.forget(&ids);
    Ok(())
}

#[tauri::command]
pub async fn verify_account(state: State<'_, Shared>, id: u64) -> Result<roblox::User> {
    let account = state.account(id)?;
    roblox::user(&state.inner().0.client, &account.session).await
}

#[derive(Deserialize)]
#[serde(tag = "section", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum SettingsChange {
    Client {
        rename_windows: bool,
        hide_names: bool,
        version: String,
        priority: String,
    },
    Automation {
        afk: bool,
        afk_seconds: u64,
        afk_key: String,
        afk_click: bool,
        click_x: u16,
        click_y: u16,
        reconnect: bool,
        rejoin: bool,
        rejoin_minutes: u64,
        keep_awake: bool,
    },
}

#[tauri::command]
pub fn save_settings(state: State<'_, Shared>, change: SettingsChange) -> Result<()> {
    state.0.store.lock().unwrap().update(|data| {
        let settings = &mut data.settings;
        match change {
            SettingsChange::Client { rename_windows, hide_names, version, priority } => {
                if settings.version != version && !version.is_empty() {
                    native::choose_version(&version)?;
                }
                settings.rename_windows = rename_windows;
                settings.hide_names = hide_names;
                settings.version = version;
                settings.priority = priority;
            }
            SettingsChange::Automation {
                afk, afk_seconds, afk_key, afk_click, click_x, click_y, reconnect,
                rejoin, rejoin_minutes, keep_awake,
            } => {
                settings.afk = afk;
                settings.afk_seconds = afk_seconds;
                settings.afk_key = afk_key;
                settings.afk_click = afk_click;
                settings.click_x = click_x;
                settings.click_y = click_y;
                settings.reconnect = reconnect;
                settings.rejoin = rejoin;
                settings.rejoin_minutes = rejoin_minutes;
                settings.keep_awake = keep_awake;
            }
        }
        settings.validate()
    })
}

#[tauri::command]
pub fn set_multi(state: State<'_, Shared>, enabled: bool) -> Result<()> {
    update_settings(state.inner(), enabled, true, |settings| {
        settings.multi = enabled
    })
}

fn update_settings(
    state: &Shared,
    enabled: bool,
    explicit: bool,
    change: impl FnOnce(&mut Settings),
) -> Result<()> {
    let mut store = state.0.store.lock().unwrap();
    let mut runtime = state.0.runtime.lock().unwrap();
    let old = store.data.settings.multi;
    store.ensure_available()?;
    if old != enabled && runtime.tracked() {
        return Err("Feche as sessões e cancele a fila antes de alterar Multi Roblox.".into());
    }
    let already_active = runtime.multi_active();
    if enabled && (explicit || !old) {
        runtime.configure_multi(true)?;
    }
    let result = store.update(|data| {
        change(&mut data.settings);
        Ok(())
    });
    if result.is_ok() && !enabled {
        runtime.configure_multi(false)?;
    }
    if result.is_err() && enabled && !already_active {
        runtime.configure_multi(false)?;
    }
    result
}

pub fn restore_multi(state: &Shared) {
    let store = state.0.store.lock().unwrap();
    if store.load_error.is_none() && store.data.settings.multi {
        let mut runtime = state.0.runtime.lock().unwrap();
        if let Err(error) = runtime.configure_multi(true) {
            runtime.record(
                "error",
                format!("Multi Conta guardado, mas a reativação falhou. {error}"),
            );
        }
    }
}

pub fn save_checkpoint(state: &Shared) {
    let mut store = state.0.store.lock().unwrap();
    let runtime = state.0.runtime.lock().unwrap();
    let mut checkpoint = Checkpoint {
        pending: runtime.pending_count(),
        ..Checkpoint::default()
    };
    for view in runtime.views() {
        match view.status {
            "opening" => checkpoint.opening += 1,
            "playing" => checkpoint.playing += 1,
            _ => checkpoint.other += 1,
        }
    }
    let _ = store.update(|data| {
        data.checkpoint = (runtime.tracked()).then_some(checkpoint);
        Ok(())
    });
}

#[tauri::command]
pub fn save_workspace(state: State<'_, Shared>, mut workspace: Workspace) -> Result<()> {
    if workspace.input.len() > 8192
        || workspace.job.len() > 128
        || workspace.friend_username.len() > 100
        || workspace.catalog_query.chars().count() > 100
        || [
            &workspace.server_place,
            &workspace.server_order,
            &workspace.server_seats,
            &workspace.server_ping,
        ]
        .iter()
        .any(|value| value.len() > 40)
    {
        return Err("O rascunho da sessão é grande demais.".into());
    }
    let mut store = state.inner().0.store.lock().unwrap();
    store.update(|data| {
        workspace
            .selected
            .retain(|id| data.accounts.iter().any(|account| account.id == *id));
        data.workspace = workspace;
        Ok(())
    })
}

#[tauri::command]
pub async fn game_catalog(state: State<'_, Shared>, query: String, session_id: String) -> Result<Vec<roblox::Game>> {
    roblox::game_catalog(&state.0.client, &query, &session_id).await
}

#[tauri::command]
pub async fn game_details(state: State<'_, Shared>, places: Vec<u64>) -> Result<std::collections::HashMap<u64, roblox::Game>> {
    roblox::games_by_place(&state.0.client, places).await
}

#[tauri::command]
pub async fn account_presence(state: State<'_, Shared>) -> Result<Vec<roblox::AccountPresence>> {
    let ids: Vec<_> = {
        let store = state.0.store.lock().unwrap();
        store.ensure_available()?;
        store.data.accounts.iter().map(|account| account.id).collect()
    };
    roblox::account_presence(&state.0.client, &ids).await
}

#[tauri::command]
pub fn save_appearance(state: State<'_, Shared>, appearance: Appearance) -> Result<()> {
    appearance.validate()?;
    state.inner().0.store.lock().unwrap().update(|data| {
        data.appearance = appearance;
        Ok(())
    })
}

#[derive(Serialize)]
pub struct CloseReport {
    requested: usize,
    failed: usize,
}

#[tauri::command]
pub fn close_all_roblox(state: State<'_, Shared>) -> CloseReport {
    let (requested, failed) = state.inner().0.runtime.lock().unwrap().close_all_roblox();
    CloseReport { requested, failed }
}

#[tauri::command]
pub fn toggle_afk(state: State<'_, Shared>, enabled: bool) -> Result<()> {
    state.inner().0.store.lock().unwrap().update(|data| {
        data.settings.afk = enabled;
        Ok(())
    })
}

#[tauri::command]
pub async fn launch(
    state: State<'_, Shared>,
    ids: Vec<u64>,
    input: String,
    job: String,
    target: Option<Target>,
) -> Result<()> {
    let target = resolve_destination(state.inner(), &ids, &input, &job, target).await?;
    state.start(ids, Some(target))
}

#[tauri::command]
pub fn open_frontpage(state: State<'_, Shared>, id: u64) -> Result<()> {
    state.start(vec![id], None)
}

async fn resolve_destination(
    state: &Shared,
    ids: &[u64],
    input: &str,
    job: &str,
    target: Option<Target>,
) -> Result<Target> {
    let target = match target {
        Some(target) => target,
        None => match Target::parse(input, job) {
            Ok(target) => target,
            Err(error) => {
                let Some(link) = roblox::share_link(input) else {
                    return Err(error);
                };
                if !job.trim().is_empty() {
                    return Err("Remova o Job ID para abrir um convite.".into());
                }
                let account = state.account(
                    *ids.first()
                        .ok_or("Selecione uma conta para resolver o link.")?,
                )?;
                roblox::resolve_share(&state.0.client, &account.session, link).await?
            }
        },
    };
    target.check()?;
    Ok(target)
}

#[tauri::command]
pub async fn save_preset(
    state: State<'_, Shared>,
    label: String,
    ids: Vec<u64>,
    input: String,
    job: String,
    target: Option<Target>,
) -> Result<()> {
    let label = label.trim();
    if label.is_empty() || label.chars().count() > 64 || label.chars().any(char::is_control) {
        return Err("Dê um nome de até 64 caracteres ao perfil.".into());
    }
    let mut seen = std::collections::HashSet::new();
    let ids: Vec<_> = ids.into_iter().filter(|id| seen.insert(*id)).collect();
    if ids.is_empty() {
        return Err("Selecione pelo menos uma conta para salvar um perfil.".into());
    }
    let target = resolve_destination(state.inner(), &ids, &input, &job, target).await?;
    state.inner().0.store.lock().unwrap().update(|data| {
        if ids
            .iter()
            .any(|id| !data.accounts.iter().any(|account| account.id == *id))
        {
            return Err("Uma das contas selecionadas não está mais no cofre.".into());
        }
        if data
            .presets
            .iter()
            .any(|preset| preset.label.eq_ignore_ascii_case(label))
        {
            return Err("Já existe um perfil com esse nome.".into());
        }
        if data.presets.len() >= 40 {
            return Err("Limite de 40 perfis atingido.".into());
        }
        data.presets.insert(
            0,
            LaunchPreset {
                label: label.into(),
                accounts: ids,
                target,
            },
        );
        Ok(())
    })
}

#[tauri::command]
pub fn remove_preset(state: State<'_, Shared>, label: String) -> Result<()> {
    state.inner().0.store.lock().unwrap().update(|data| {
        data.presets.retain(|entry| entry.label != label);
        Ok(())
    })
}
#[tauri::command]
pub fn cancel_queue(state: State<'_, Shared>) {
    state.inner().0.runtime.lock().unwrap().cancel();
}

#[tauri::command]
pub async fn find_servers(
    state: State<'_, Shared>,
    place: u64,
    seats: u32,
    order: String,
    max_ping: Option<u32>,
) -> Result<Vec<roblox::Server>> {
    roblox::servers(&state.inner().0.client, place, seats, &order, max_ping).await
}

#[tauri::command]
pub async fn follow_target(state: State<'_, Shared>, username: String) -> Result<Target> {
    let user = roblox::by_name(&state.inner().0.client, &username).await?;
    Ok(Target {
        follow: user.id,
        ..Target::default()
    })
}

#[tauri::command]
pub async fn friends(
    state: State<'_, Shared>,
    id: u64,
) -> Result<Vec<(roblox::User, roblox::Presence)>> {
    let account = state.account(id)?;
    let user = roblox::User {
        id,
        name: account.name,
        display_name: String::new(),
    };
    roblox::friends(&state.inner().0.client, &user, &account.session).await
}

#[tauri::command]
pub fn save_favorite(
    state: State<'_, Shared>,
    label: String,
    input: String,
    job: String,
    target: Option<Target>,
) -> Result<()> {
    let label = label.trim();
    if label.is_empty() || label.chars().count() > 64 {
        return Err("Use um nome de até 64 caracteres.".into());
    }
    let target = match target {
        Some(target) => target,
        None => Target::parse(&input, &job)?,
    };
    target.check()?;
    state.inner().0.store.lock().unwrap().update(|data| {
        data.favorites.retain(|favorite| favorite.label != label);
        if data.favorites.len() >= 120 {
            return Err("Limite de favoritos atingido.".into());
        }
        data.favorites.insert(
            0,
            Favorite {
                label: label.into(),
                target,
            },
        );
        Ok(())
    })
}

#[tauri::command]
pub fn remove_favorite(state: State<'_, Shared>, label: String) -> Result<()> {
    state.inner().0.store.lock().unwrap().update(|data| {
        data.favorites.retain(|entry| entry.label != label);
        Ok(())
    })
}

#[tauri::command]
pub fn window_action(state: State<'_, Shared>, id: u64, action: String) -> Result<()> {
    state.inner().0.runtime.lock().unwrap().action(id, &action)
}

#[tauri::command]
pub fn grid(state: State<'_, Shared>, monitors: Vec<usize>) -> Result<()> {
    state.inner().0.runtime.lock().unwrap().grid(&monitors)
}

#[tauri::command]
pub async fn capture(state: State<'_, Shared>, id: u64) -> Result<String> {
    let shared = state.inner().clone();
    capture_with_timeout(move || shared.capture(id)).await
}

#[tauri::command]
pub fn preview_windows() -> Vec<(u32, usize)> {
    native::preview_windows()
}

#[tauri::command]
pub async fn preview_frame(state: State<'_, Shared>, pid: u32, window: usize) -> Result<String> {
    let shared = state.inner().clone();
    capture_with_timeout(move || {
        if !native::preview_windows().contains(&(pid, window)) {
            return Err("A janela do Roblox não está mais disponível.".into());
        }
        shared.capture_window(pid, window)
    })
    .await
}

async fn capture_with_timeout(run: impl FnOnce() -> Result<String> + Send + 'static) -> Result<String> {
    let task = tauri::async_runtime::spawn_blocking(run);
    tokio::time::timeout(std::time::Duration::from_secs(5), task)
        .await
        .map_err(|_| "A captura excedeu o tempo de espera.")?
        .map_err(|_| "A tarefa de captura falhou.")?
}

#[derive(Serialize)]
pub struct Devices {
    versions: Vec<native::Version>,
    monitors: Vec<native::Monitor>,
}

#[tauri::command]
pub fn devices() -> Devices {
    Devices {
        versions: native::versions(),
        monitors: native::monitors(),
    }
}

#[tauri::command]
pub fn open_overlay(app: AppHandle, state: State<'_, Shared>) -> Result<()> {
    state.inner().0.store.lock().unwrap().ensure_available()?;
    let overlay = app
        .get_webview_window("overlay")
        .ok_or("Painel flutuante indisponível.")?;
    overlay
        .show()
        .map_err(|_| "Não foi possível exibir o painel flutuante.".into())
}

#[tauri::command]
pub fn backup(state: State<'_, Shared>) -> Result<String> {
    let store = state.inner().0.store.lock().unwrap();
    store.ensure_available()?;
    let directory = store
        .path
        .parent()
        .ok_or("Pasta local indisponível.")?
        .join("backups");
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    let file = directory.join(format!("idlestrap-{now}.dpapi"));
    Store::write(&file, &Store::encode(&store.data)?)?;
    Ok(file.to_string_lossy().into())
}

#[tauri::command]
pub fn restore(state: State<'_, Shared>, filename: String) -> Result<Option<String>> {
    let mut store = state.inner().0.store.lock().unwrap();
    let mut runtime = state.inner().0.runtime.lock().unwrap();
    if runtime.tracked() {
        return Err("Feche as sessões e cancele a fila antes de restaurar.".into());
    }
    let original = store.restore(std::path::Path::new(&filename))?;
    if !store.data.settings.multi {
        runtime.configure_multi(false)?;
    }
    Ok(original.map(|path| path.to_string_lossy().into_owned()))
}

#[tauri::command]
pub fn open_data(state: State<'_, Shared>) -> Result<()> {
    let store = state.inner().0.store.lock().unwrap();
    let dir = store.path.parent().ok_or("Pasta local indisponível.")?;
    std::fs::create_dir_all(dir).map_err(|_| "Não foi possível criar a pasta de dados.")?;
    native::open_path(dir)
}
