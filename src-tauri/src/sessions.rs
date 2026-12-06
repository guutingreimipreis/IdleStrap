use crate::{
    model::{Account, Result, Settings, Store, Target},
    native,
    optimizer::{AltOptimizationConfig, Optimizer},
    roblox, webhook,
};
use serde::Serialize;
use std::{
    collections::{HashMap, VecDeque},
    io::{Read, Seek, SeekFrom},
    os::windows::process::CommandExt,
    path::PathBuf,
    process::{Child, Command},
    sync::{Arc, Mutex},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tokio::sync::Mutex as AsyncMutex;

#[derive(Clone)]
pub struct Shared(pub Arc<Inner>);

pub struct Inner {
    pub store: Mutex<Store>,
    pub runtime: Mutex<Runtime>,
    pub client: reqwest::Client,
    queue_lock: AsyncMutex<()>,
    capture_lock: Mutex<()>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Event {
    pub time: u64,
    pub kind: String,
    pub message: String,
}

struct ClientSession {
    process: Child,
    target: Option<Target>,
    started: Instant,
    wall: SystemTime,
    joined: bool,
    joined_place: Option<u64>,
    window: Option<usize>,
    renamed: Option<String>,
    hung: bool,
    afk: AfkSchedule,
    due_rejoin: Instant,
    close_intent: Option<CloseIntent>,
    attempts: u8,
    webhook_reported: bool,
    webhook_frame: Option<(Instant, String)>,
    last_capture_attempt: Option<Instant>,
    optimizer: Optimizer,
    optimization_config: AltOptimizationConfig,
    main_protected: bool,
    legacy_priority: bool,
}

impl ClientSession {
    fn awaiting_launch(&self) -> bool {
        !self.joined && (self.target.is_some() || self.window.is_none())
    }
}

#[derive(Default)]
struct AfkSchedule {
    due: Option<(Duration, Instant)>,
    last_error: Option<String>,
}

impl AfkSchedule {
    fn ready(&mut self, interval: Option<Duration>, now: Instant) -> bool {
        let Some(interval) = interval else {
            self.due = None;
            self.last_error = None;
            return false;
        };
        if let Some((previous, due)) = self.due {
            if previous == interval {
                return now >= due;
            }
        }
        self.due = Some((interval, now + interval));
        self.last_error = None;
        false
    }

    fn finish(&mut self, result: &Result<()>, now: Instant) -> bool {
        if let Some((interval, _)) = self.due {
            let delay = if result.is_ok() {
                interval
            } else {
                interval.min(Duration::from_secs(7))
            };
            self.due = Some((interval, now + delay));
        }
        let error = result.as_ref().err();
        let announce = error.is_none() || self.last_error.as_ref() != error;
        self.last_error = error.cloned();
        announce
    }
}

impl ClientSession {
    fn report_drop(
        &mut self,
        sender: &tokio::sync::mpsc::Sender<webhook::Incident>,
        config: &webhook::Config,
        account: &str,
        reason: &'static str,
        place: u64,
    ) -> bool {
        if !config.enabled || self.webhook_reported {
            return true;
        }
        self.webhook_reported = true;
        let image = self
            .webhook_frame
            .take()
            .filter(|(time, _)| config.screenshot && time.elapsed() <= Duration::from_secs(90))
            .map(|(_, frame)| frame);
        webhook::report(sender, config, account, reason, place, image)
    }
}

enum CloseIntent {
    Stop { deadline: Instant },
    Restart { plan: Restart, deadline: Instant, forced: bool },
    Abandoned,
}

const CLOSE_GRACE: Duration = Duration::from_secs(8);
const TERMINATION_GRACE: Duration = Duration::from_secs(5);

impl CloseIntent {
    fn stop(now: Instant) -> Self {
        Self::Stop { deadline: now + CLOSE_GRACE }
    }

    fn restart(plan: Restart, now: Instant) -> Self {
        Self::Restart { plan, deadline: now + CLOSE_GRACE, forced: false }
    }
}

#[derive(Clone, Copy)]
enum RestartKind {
    Reconnect,
    Rejoin,
}

impl RestartKind {
    fn enabled(self, settings: &Settings, account: &Account) -> bool {
        self.allowed(settings, account.main, account.reconnect)
    }

    fn allowed(self, settings: &Settings, main: bool, reconnect: bool) -> bool {
        match self {
            Self::Reconnect => settings.reconnect || reconnect,
            Self::Rejoin => settings.rejoin && !main,
        }
    }
}

#[derive(Clone)]
struct Restart {
    id: u64,
    target: Target,
    attempts: u8,
    due: Instant,
    kind: RestartKind,
}

impl Restart {
    fn after_failure(&self, now: Instant) -> Option<Self> {
        (self.attempts < 3).then(|| Self {
            attempts: self.attempts + 1,
            due: now + Duration::from_secs(10u64 << self.attempts),
            ..self.clone()
        })
    }
}

enum LaunchError {
    Local(String),
    Ticket(roblox::TicketError),
}

impl From<String> for LaunchError {
    fn from(message: String) -> Self {
        Self::Local(message)
    }
}

impl From<&str> for LaunchError {
    fn from(message: &str) -> Self {
        Self::Local(message.into())
    }
}

impl std::fmt::Display for LaunchError {
    fn fmt(&self, output: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Local(message) => output.write_str(message),
            Self::Ticket(error) => output.write_str(&error.message),
        }
    }
}

#[derive(Default)]
pub struct Runtime {
    clients: HashMap<u64, ClientSession>,
    restarts: Vec<Restart>,
    pub queue: Vec<u64>,
    generation: u64,
    pub events: VecDeque<Event>,
    multi: Option<native::NamedObjects>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionView {
    pub id: u64,
    pid: u32,
    target: Option<Target>,
    place: Option<u64>,
    pub status: &'static str,
    seconds: u64,
    window: bool,
}

impl Runtime {
    pub fn protect_main(&mut self, id: u64) -> Result<()> {
        if let Some(session) = self.clients.get_mut(&id) {
            session.optimizer.restore_defaults()?;
            if session.legacy_priority {
                native::priority(session.process.id(), "normal")?;
                session.legacy_priority = false;
            }
        }
        Ok(())
    }

    pub fn account_role(&mut self, id: u64, main: bool) {
        if let Some(session) = self.clients.get_mut(&id) {
            session.main_protected = main;
        }
    }

    pub fn optimization_changed(
        &mut self,
        id: u64,
        config: AltOptimizationConfig,
        restoring: bool,
    ) -> Result<()> {
        if let Some(session) = self.clients.get_mut(&id) {
            session.optimization_config = config;
            session.optimizer.changed();
            if restoring {
                session.optimizer.restore_defaults()?;
            }
        }
        Ok(())
    }

    pub fn restore_optimizations(&mut self) {
        for session in self.clients.values_mut() {
            let _ = session.optimizer.restore_defaults();
        }
    }

    pub fn record(&mut self, kind: &str, message: impl Into<String>) {
        self.events.push_front(Event {
            time: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs(),
            kind: kind.into(),
            message: message.into(),
        });
        self.events.truncate(160);
    }

    pub fn views(&self) -> Vec<SessionView> {
        let mut views: Vec<_> = self
            .clients
            .iter()
            .map(|(&id, session)| SessionView {
                id,
                pid: session.process.id(),
                target: session.target.clone(),
                place: session.joined_place,
                window: session.window.is_some(),
                status: match session.close_intent {
                    Some(CloseIntent::Abandoned) => "close-failed",
                    Some(_) => "restarting",
                    None if session.hung => "hung",
                    None if session.joined => "playing",
                    None if session.target.is_none() && session.window.is_some() => "frontpage",
                    None => "opening",
                },
                seconds: session.started.elapsed().as_secs(),
            })
            .collect();
        views.sort_by_key(|entry| entry.id);
        views
    }

    pub fn tracked(&self) -> bool {
        !self.clients.is_empty() || !self.queue.is_empty() || !self.restarts.is_empty()
    }

    pub fn pending_count(&self) -> usize {
        self.queue.len() + self.restarts.len()
    }

    pub fn can_cancel(&self) -> bool {
        !self.queue.is_empty()
            || !self.restarts.is_empty()
            || self
                .clients
                .values()
                .any(|session| matches!(session.close_intent, Some(CloseIntent::Restart { .. })))
    }

    pub fn cancel(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.queue.clear();
        self.restarts.clear();
        for session in self.clients.values_mut() {
            if matches!(session.close_intent, Some(CloseIntent::Restart { .. })) {
                session.close_intent = Some(CloseIntent::stop(Instant::now()));
            }
        }
        self.record("queue", "Fila cancelada.");
    }

    pub fn configure_multi(&mut self, enabled: bool) -> Result<()> {
        if enabled && self.multi.is_none() {
            self.multi = Some(native::NamedObjects::roblox(
                "ROBLOX_singletonMutex",
                "ROBLOX_singletonEvent",
            )?);
        } else if !enabled {
            self.multi = None;
        }
        Ok(())
    }

    pub fn multi_active(&self) -> bool {
        self.multi.is_some()
    }

    pub fn forget(&mut self, ids: &[u64]) {
        self.restarts.retain(|entry| !ids.contains(&entry.id));
    }

    fn checked_window(session: &mut ClientSession) -> Option<usize> {
        if !matches!(session.process.try_wait(), Ok(None)) {
            return None;
        }
        let pid = session.process.id();
        native::windows()
            .into_iter()
            .find(|(owner, _)| *owner == pid)
            .map(|(_, window)| window)
    }

    pub fn action(&mut self, id: u64, action: &str) -> Result<()> {
        let session = self
            .clients
            .get_mut(&id)
            .ok_or("Conta sem janela rastreada.")?;
        let window = Self::checked_window(session).ok_or("A janela ainda não está disponível.")?;
        match action {
            "focus" => {
                session.optimizer.reveal_window()?;
                native::focus(window)
            }
            "close" => {
                native::close(window)?;
                session.close_intent = Some(CloseIntent::stop(Instant::now()));
                Ok(())
            }
            _ => Err("Ação de janela desconhecida.".into()),
        }
    }

    pub fn close_all_roblox(&mut self) -> (usize, usize) {
        if self.can_cancel() {
            self.cancel();
        }
        let mut closed = std::collections::HashSet::new();
        let mut failed = std::collections::HashSet::new();
        for (pid, window) in native::windows() {
            if native::is_roblox_window(pid, window) {
                match native::close(window) {
                    Ok(()) => {
                        closed.insert(pid);
                    }
                    Err(_) => {
                        failed.insert(pid);
                    }
                }
            }
        }
        for session in self.clients.values_mut() {
            if closed.contains(&session.process.id()) {
                session.close_intent = Some(CloseIntent::stop(Instant::now()));
            }
        }
        failed.retain(|pid| !closed.contains(pid));
        self.record(
            "session",
            format!(
                "Fechamento solicitado para {} cliente(s) Roblox.",
                closed.len()
            ),
        );
        (closed.len(), failed.len())
    }

    pub fn finish_closing_tracked_roblox(&mut self) -> Result<()> {
        if self.can_cancel() {
            self.cancel();
        }
        let now = Instant::now();
        for session in self.clients.values_mut() {
            session.close_intent = Some(CloseIntent::stop(now));
            if session.process.try_wait().map_err(|error| error.to_string())?.is_none() {
                if let Err(error) = session.process.kill() {
                    if !matches!(session.process.try_wait(), Ok(Some(_))) {
                        return Err(format!("O Windows recusou o fechamento de um cliente do Roblox ({error})."));
                    }
                }
            }
        }
        Ok(())
    }

    pub fn grid(&mut self, monitors: &[usize]) -> Result<()> {
        let mut clients: Vec<_> = self.clients.iter_mut().collect();
        clients.sort_by_key(|(&id, _)| id);
        let windows: Vec<_> = clients
            .into_iter()
            .filter_map(|(_, session)| Self::checked_window(session))
            .collect();
        native::grid(&windows, monitors)
    }
}

impl Shared {
    pub fn new(store: Store) -> Self {
        Self(Arc::new(Inner {
            store: Mutex::new(store),
            runtime: Mutex::new(Runtime::default()),
            client: roblox::client(),
            queue_lock: AsyncMutex::new(()),
            capture_lock: Mutex::new(()),
        }))
    }

    pub fn account(&self, id: u64) -> Result<Account> {
        let store = self.0.store.lock().unwrap();
        store.ensure_available()?;
        store
            .data
            .accounts
            .iter()
            .find(|entry| entry.id == id)
            .cloned()
            .ok_or_else(|| "Conta não encontrada.".into())
    }

    pub fn capture(&self, id: u64) -> Result<String> {
        let (pid, window) = {
            let mut runtime = self.0.runtime.lock().unwrap();
            let session = runtime
                .clients
                .get_mut(&id)
                .ok_or("A janela não está disponível.")?;
            let window = Runtime::checked_window(session).ok_or("A janela não está disponível.")?;
            (session.process.id(), window)
        };
        self.capture_window(pid, window)
    }

    pub fn capture_window(&self, pid: u32, window: usize) -> Result<String> {
        let _capture = self
            .0
            .capture_lock
            .try_lock()
            .map_err(|_| "Outra prévia está sendo capturada.")?;
        native::capture_isolated(pid, window)
    }

    pub fn start(&self, ids: Vec<u64>, target: Option<Target>) -> Result<()> {
        if let Some(target) = &target {
            target.check()?;
        }
        let mut ids = ids;
        let mut seen = std::collections::HashSet::new();
        ids.retain(|id| seen.insert(*id));
        if ids.is_empty() {
            return Err("Selecione ao menos uma conta.".into());
        }
        let store = self.0.store.lock().unwrap();
        store.ensure_available()?;
        if ids
            .iter()
            .any(|id| !store.data.accounts.iter().any(|account| account.id == *id))
        {
            return Err("Seleção contém uma conta que não existe.".into());
        }
        let mut runtime = self.0.runtime.lock().unwrap();
        if !runtime.queue.is_empty() {
            return Err("Já existe um lançamento na fila.".into());
        }
        if !store.data.settings.multi && (ids.len() > 1 || !runtime.clients.is_empty()) {
            return Err("Ative Multi Roblox para abrir mais de uma conta.".into());
        }
        if ids.iter().any(|id| runtime.clients.contains_key(id)) {
            return Err("Uma das contas já está aberta.".into());
        }
        runtime.configure_multi(store.data.settings.multi)?;
        runtime.forget(&ids);
        runtime.queue = ids.clone();
        let generation = runtime.generation;
        runtime.record("queue", format!("{} conta(s) na fila.", ids.len()));
        drop(runtime);
        drop(store);
        let shared = self.clone();
        tauri::async_runtime::spawn(async move {
            let _sequence = shared.0.queue_lock.lock().await;
            let mut pending = ids.into_iter().peekable();
            while let Some(id) = pending.next() {
                if !shared.active(generation) {
                    return;
                }
                match shared.launch_one(id, target.as_ref(), None, generation).await {
                    Ok(()) => {
                        for _ in 0..75 {
                            if !shared.active(generation) {
                                return;
                            }
                            let waiting = shared
                                .0
                                .runtime
                                .lock()
                                .unwrap()
                                .clients
                                .get(&id)
                                .is_some_and(ClientSession::awaiting_launch);
                            if !waiting {
                                break;
                            }
                            tokio::time::sleep(Duration::from_secs(1)).await;
                        }
                    }
                    Err(error) => {
                        let mut runtime = shared.0.runtime.lock().unwrap();
                        if runtime.generation == generation {
                            runtime.record("error", format!("Conta {id}: {error}"));
                        }
                    }
                }
                {
                    let mut runtime = shared.0.runtime.lock().unwrap();
                    if runtime.generation == generation {
                        if runtime
                            .clients
                            .get(&id)
                            .is_some_and(ClientSession::awaiting_launch)
                        {
                            runtime.record(
                                "queue",
                                format!(
                                    "A conta {id} não confirmou a abertura a tempo. A fila seguirá."
                                ),
                            );
                        }
                        runtime.queue.retain(|queued| *queued != id);
                    }
                }
                if pending
                    .peek()
                    .and_then(|id| shared.account(*id).ok())
                    .is_some_and(|account| !account.main)
                {
                    tokio::time::sleep(Duration::from_secs(2)).await;
                }
            }
        });
        Ok(())
    }

    fn active(&self, generation: u64) -> bool {
        self.0.runtime.lock().unwrap().generation == generation
    }

    async fn launch_one(
        &self,
        id: u64,
        target: Option<&Target>,
        restart: Option<&Restart>,
        generation: u64,
    ) -> std::result::Result<(), LaunchError> {
        if !self.active(generation) {
            return Err("Lançamento cancelado.".into());
        }
        let account = self.account(id)?;
        let settings = self.0.store.lock().unwrap().data.settings.clone();
        if restart.is_some_and(|entry| !entry.kind.enabled(&settings, &account)) {
            return Err("A automação desta conta foi desativada.".into());
        }
        let version = settings.version;
        let executable = native::choose_version(&version)?;
        let ticket = roblox::ticket(&self.0.client, &account.session)
            .await
            .map_err(LaunchError::Ticket)?;
        let store = self.0.store.lock().unwrap();
        let latest = store
            .data
            .accounts
            .iter()
            .find(|entry| entry.id == id)
            .ok_or("Conta removida.")?;
        let settings = &store.data.settings;
        if restart.is_some_and(|entry| !entry.kind.enabled(settings, latest)) {
            return Err("A automação desta conta foi desativada.".into());
        }
        if latest.session != account.session {
            return Err("A sessão da conta mudou. Tente abrir novamente.".into());
        }
        let mut runtime = self.0.runtime.lock().unwrap();
        if runtime.generation != generation {
            return Err("Lançamento cancelado.".into());
        }
        if runtime.clients.contains_key(&id) || (!settings.multi && !runtime.clients.is_empty()) {
            return Err("Já há um cliente em execução.".into());
        }
        runtime.configure_multi(settings.multi)?;
        let mut command = Command::new(&executable);
        command.current_dir(executable.parent().ok_or("Pasta do Roblox inválida.")?);
        if let Some(target) = target {
            command
                .args(["--app", "-t", &ticket, "-j"])
                .arg(target.join_url());
        } else {
            let launch_time = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis();
            command.arg(format!(
                "roblox-player:1+launchmode:app+gameinfo:{ticket}+launchtime:{launch_time}+LaunchExp:InApp"
            ));
        }
        let wall = SystemTime::now();
        let process = command
            .creation_flags(0x08000000)
            .spawn()
            .map_err(|_| "Não foi possível iniciar o cliente Roblox.")?;
        let pid = process.id();
        let legacy_priority = !latest.main
            && settings.priority != "normal"
            && match native::priority(pid, &settings.priority) {
                Ok(()) => true,
                Err(error) => {
                    runtime.record("watcher", error);
                    false
                }
            };
        let started = Instant::now();
        runtime.clients.insert(
            id,
            ClientSession {
                process,
                target: target.cloned(),
                started,
                wall,
                joined: false,
                joined_place: None,
                window: None,
                renamed: None,
                hung: false,
                afk: AfkSchedule::default(),
                due_rejoin: started + Duration::from_secs(settings.rejoin_minutes * 60),
                close_intent: None,
                attempts: restart.map_or(0, |entry| entry.attempts),
                webhook_reported: false,
                webhook_frame: None,
                last_capture_attempt: None,
                optimizer: Optimizer::new(pid),
                optimization_config: latest.optimization.clone(),
                main_protected: latest.main,
                legacy_priority,
            },
        );
        let message = if target.is_some() {
            format!("Cliente iniciado para conta {id}.")
        } else {
            format!("Abrindo Frontpage para conta {id}.")
        };
        runtime.record("launch", message);
        drop(runtime);
        drop(store);
        if let Some(target) = target {
            let _ = self.0.store.lock().unwrap().update(|data| {
                data.recent.retain(|entry| entry != target);
                data.recent.insert(0, target.clone());
                data.recent.truncate(24);
                Ok(())
            });
        }
        Ok(())
    }
}

#[derive(Clone, Copy)]
struct LogSample {
    created: SystemTime,
    id: u64,
    place: u64,
    dropped: Option<&'static str>,
}

fn joined_sample(line: &str, created: SystemTime) -> Option<LogSample> {
    let (_, fields) = line.split_once("[FLog::GameJoinLoadTime]")?;
    let field = |name: &str| {
        fields.split_once(name)?
            .1
            .trim_start()
            .split(|c: char| !c.is_ascii_digit())
            .next()?
            .parse()
            .ok()
    };
    Some(LogSample {
        created,
        id: field("userid:")?,
        place: field("placeid:")?,
        dropped: None,
    })
}

fn disconnect_reason(line: &str) -> Option<&'static str> {
    if line.ends_with("[FLog::Network] Client has been disconnected with reason: Disconnected from game, please reconnect") {
        return Some("Cliente desconectado durante a sessão");
    }
    if line
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .any(|token| token == "ID_CONNECTION_LOST")
    {
        return Some("Conexão perdida");
    }
    let (_, value) = line.split_once("Disconnect reason:")?;
    let code = value
        .trim_start()
        .split(|c: char| !c.is_ascii_digit())
        .next()?;
    match code.parse::<u16>().ok()? {
        256 => Some("Cliente desconectado durante a sessão"),
        277 => Some("Conexão perdida"),
        267 => Some("Expulso do jogo"),
        288 => Some("Servidor desligado"),
        _ => None,
    }
}

const LOG_READ_BUDGET: u64 = 512 * 1024;
const LOG_LINE_LIMIT: usize = 16 * 1024;

struct LogCursor {
    created: SystemTime,
    offset: u64,
    sample: Option<LogSample>,
    pending: Vec<u8>,
    skipping_line: bool,
}

impl LogCursor {
    fn new(created: SystemTime) -> Self {
        Self { created, offset: 0, sample: None, pending: Vec::new(), skipping_line: false }
    }

    fn consume(&mut self, bytes: &[u8]) {
        for chunk in bytes.split_inclusive(|byte| *byte == b'\n') {
            let complete = chunk.ends_with(b"\n");
            if !self.skipping_line && self.pending.len() + chunk.len() <= LOG_LINE_LIMIT {
                if self.pending.is_empty() && complete {
                    update_log_sample(&mut self.sample, chunk, self.created);
                } else {
                    self.pending.extend_from_slice(chunk);
                    if complete {
                        update_log_sample(&mut self.sample, &self.pending, self.created);
                    }
                }
            } else {
                self.skipping_line = true;
            }
            if complete {
                self.pending.clear();
                self.skipping_line = false;
            }
        }
    }

    fn read_new(&mut self, path: &std::path::Path, length: u64) -> std::io::Result<Option<LogSample>> {
        if length < self.offset {
            *self = Self::new(self.created);
        }
        if self.offset < length {
            let mut file = std::fs::File::open(path)?;
            file.seek(SeekFrom::Start(self.offset))?;
            let mut bytes = Vec::new();
            file.take((length - self.offset).min(LOG_READ_BUDGET)).read_to_end(&mut bytes)?;
            self.consume(&bytes);
            self.offset += bytes.len() as u64;
        }
        Ok(self.sample.map(|mut sample| {
            // A newer join in the unread portion may supersede a previous drop.
            if self.offset < length {
                sample.dropped = None;
            }
            sample
        }))
    }
}

fn update_log_sample(sample: &mut Option<LogSample>, bytes: &[u8], created: SystemTime) {
    let decoded = String::from_utf8_lossy(bytes);
    let line = decoded.trim_end_matches(['\r', '\n']);
    if let Some(joined) = joined_sample(line, created) {
        *sample = Some(joined);
    } else if let Some(current) = sample {
        if line.ends_with("[FLog::SessionTransitionFSM] Entered play session.") {
            current.dropped = None;
        } else if let Some(reason) = disconnect_reason(line) {
            current.dropped = Some(reason);
        }
    }
}

#[cfg(test)]
fn log_sample(text: &str, created: SystemTime) -> Option<LogSample> {
    let mut cursor = LogCursor::new(created);
    cursor.consume(text.as_bytes());
    cursor.consume(b"\n");
    cursor.sample
}

type LogCache = HashMap<PathBuf, LogCursor>;

fn recent_logs(cache: &mut LogCache, earliest: SystemTime) -> Vec<LogSample> {
    let Some(local) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from) else {
        return Vec::new();
    };
    let Ok(files) = std::fs::read_dir(local.join("Roblox").join("logs")) else {
        return Vec::new();
    };
    let mut candidates: Vec<_> = files
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            let name = path.file_name()?.to_str()?;
            if !name.contains("_Player_") || name.contains("CrashHandler") || !name.ends_with(".log") {
                return None;
            }
            let metadata = entry.metadata().ok()?;
            let created = metadata.created().ok()?;
            let modified = metadata.modified().ok()?;
            (created >= earliest).then_some((modified, created, metadata.len(), path))
        })
        .collect();
    candidates.sort_by(|left, right| right.0.cmp(&left.0));
    candidates.truncate(32);
    let mut next_cache = LogCache::new();
    let mut samples = Vec::new();
    for (_, created, length, path) in candidates {
        let mut cursor = cache.remove(&path)
            .filter(|cursor| cursor.created == created)
            .unwrap_or_else(|| LogCursor::new(created));
        if let Ok(sample) = cursor.read_new(&path, length) {
            samples.extend(sample);
        }
        next_cache.insert(path, cursor);
    }
    *cache = next_cache;
    samples
}

fn session_log<'a>(logs: &'a [LogSample], id: u64, session: &ClientSession) -> Option<&'a LogSample> {
    logs.iter().find(|sample| {
        sample.id == id
            && sample.created >= session.wall
            && (session.joined || session.target.as_ref().is_none_or(|target| {
                target.follow != 0 || sample.place == target.place
            }))
    })
}

fn retry(id: u64, current: &ClientSession, now: Instant) -> Option<Restart> {
    Restart {
        id,
        target: current.target.clone()?,
        attempts: current.attempts,
        due: now,
        kind: RestartKind::Reconnect,
    }
    .after_failure(now)
}

fn exit_outcome(
    session: &mut ClientSession,
    id: u64,
    failed: bool,
    reason: Option<&'static str>,
    reconnect: bool,
    now: Instant,
) -> (&'static str, &'static str, Option<Restart>) {
    match session.close_intent.take() {
        Some(CloseIntent::Stop { .. } | CloseIntent::Abandoned) => {
            return ("session", "Cliente encerrado após pedido de fechamento", None);
        }
        Some(CloseIntent::Restart { plan, .. }) => {
            return ("session", "Cliente encerrado para retomada", Some(plan));
        }
        None => {}
    }
    let Some(reason) = reason.or(failed.then_some("Cliente encerrou com erro")) else {
        return ("session", "Cliente encerrado sem indicação de queda", None);
    };
    let plan = if reconnect {
        retry(id, session, now)
    } else {
        None
    };
    ("drop", reason, plan)
}

fn advance_close(
    session: &mut ClientSession,
    now: Instant,
    restart_allowed: bool,
    recovered: bool,
) -> Option<(&'static str, String)> {
    match session.close_intent.as_mut()? {
        CloseIntent::Restart { .. } if !restart_allowed => {
            session.close_intent = Some(CloseIntent::stop(now));
            Some(("session", "Retomada cancelada pela configuração da conta.".into()))
        }
        CloseIntent::Restart { plan, forced: false, .. }
            if recovered && matches!(plan.kind, RestartKind::Reconnect) =>
        {
            session.close_intent = None;
            Some(("session", "A conexão voltou antes do relançamento.".into()))
        }
        CloseIntent::Restart { forced, deadline, .. } if now >= *deadline && !*forced => {
            // The Child owns the original process handle, so a recycled PID cannot be terminated.
            match session.process.kill() {
                Ok(()) => {
                    *forced = true;
                    *deadline = now + TERMINATION_GRACE;
                    Some(("watcher", "Roblox demorou a fechar. Encerramento solicitado ao processo rastreado.".into()))
                }
                Err(_) if matches!(session.process.try_wait(), Ok(Some(_))) => None,
                Err(error) => {
                    session.close_intent = Some(CloseIntent::Abandoned);
                    Some(("error", format!("O Windows recusou o encerramento. Retomada interrompida ({error}).")))
                }
            }
        }
        CloseIntent::Restart { deadline, .. } | CloseIntent::Stop { deadline }
            if now >= *deadline =>
        {
            session.close_intent = Some(CloseIntent::Abandoned);
            Some(("error", "O Roblox não confirmou o fechamento dentro do prazo.".into()))
        }
        _ => None,
    }
}

pub fn watch(shared: Shared) {
    let webhook_queue = webhook::start(shared.clone());
    std::thread::spawn(move || {
        let mut awoken = false;
        let mut last_log_scan = Instant::now() - Duration::from_secs(5);
        let mut logs = Vec::new();
        let mut log_cache = LogCache::new();
        let mut next_frame = Instant::now();
        loop {
            std::thread::sleep(Duration::from_millis(950));
            let (settings, accounts, webhook_config) = {
                let store = shared.0.store.lock().unwrap();
                let accounts = store
                    .data
                    .accounts
                    .iter()
                    .map(|account| {
                        (
                            account.id,
                            (
                                account.main,
                                account.reconnect,
                                account.afk,
                                if account.alias.is_empty() {
                                    account.name.clone()
                                } else {
                                    account.alias.clone()
                                },
                                account.click_x,
                                account.click_y,
                            ),
                        )
                    })
                    .collect::<HashMap<_, _>>();
                (
                    store.data.settings.clone(),
                    accounts,
                    store.data.webhook.clone(),
                )
            };
            let now = Instant::now();
            let mut runtime = shared.0.runtime.lock().unwrap();
            let awake = settings.keep_awake
                && runtime.tracked()
                && (settings.afk
                    || settings.rejoin
                    || settings.reconnect
                    || accounts.values().any(|account| account.1));
            if awake != awoken {
                native::awake(awake);
                awoken = awake;
            }
            let mut exits: HashMap<_, _> = runtime
                .clients
                .iter_mut()
                .filter_map(|(&id, session)| {
                    session
                        .process
                        .try_wait()
                        .transpose()
                        .map(|exit| (id, exit))
                })
                .collect();
            if !exits.is_empty() || last_log_scan.elapsed() >= Duration::from_secs(3) {
                if let Some(earliest) = runtime.clients.values().map(|session| session.wall).min() {
                    logs = recent_logs(&mut log_cache, earliest);
                    last_log_scan = now;
                } else {
                    logs.clear();
                    log_cache.clear();
                }
            }
            let windows = if runtime.clients.is_empty() {
                Vec::new()
            } else {
                native::windows()
            };
            let mut ended = Vec::new();
            let mut events = Vec::new();
            let mut retries = Vec::new();
            for (&id, session) in &mut runtime.clients {
                let Some((main, own_reconnect, own_afk, label, x, y)) = accounts.get(&id) else {
                    ended.push(id);
                    continue;
                };
                let reconnect = settings.reconnect || *own_reconnect;
                let log = session_log(&logs, id, session);
                if let Some(log) = log {
                    session.joined_place = Some(log.place);
                    if !session.joined {
                        session.joined = true;
                        session.due_rejoin =
                            now + Duration::from_secs(settings.rejoin_minutes * 60);
                        events.push((
                            "launch",
                            format!("Conta {id} entrou no Place {}.", log.place),
                        ));
                    }
                    if session.started.elapsed() >= Duration::from_secs(120) {
                        session.attempts = 0;
                    }
                }
                let place = log.map_or_else(
                    || session.target.as_ref().map_or(0, |target| target.place),
                    |sample| sample.place,
                );
                let drop = log.and_then(|sample| sample.dropped);
                if !webhook_config.screenshot || !webhook_config.enabled {
                    session.webhook_frame = None;
                }
                match exits.remove(&id) {
                    Some(Ok(status)) => {
                        let (kind, reason, restart) =
                            exit_outcome(session, id, !status.success(), drop, reconnect, now);
                        ended.push(id);
                        events.push((kind, format!("Conta {id} · {reason}.")));
                        if kind == "drop"
                            && !session.report_drop(
                                &webhook_queue,
                                &webhook_config,
                                label,
                                reason,
                                place,
                            )
                        {
                            events.push((
                                "error",
                                "Fila de webhook cheia. Um aviso foi descartado.".into(),
                            ));
                        }
                        retries.extend(restart);
                        continue;
                    }
                    Some(Err(_)) => {
                        ended.push(id);
                        events.push((
                            "error",
                            format!("Conta {id} · não foi possível consultar o processo."),
                        ));
                        continue;
                    }
                    None => {}
                }
                if let Some(reason) = drop.filter(|_| session.close_intent.is_none()) {
                    if !session.report_drop(&webhook_queue, &webhook_config, label, reason, place) {
                        events.push((
                            "error",
                            "Fila de webhook cheia. Um aviso foi descartado.".into(),
                        ));
                    }
                }
                let pid = session.process.id();
                let interval = (settings.afk && *own_afk && session.joined)
                    .then_some(Duration::from_secs(settings.afk_seconds));
                let afk_due = session.afk.ready(interval, now);
                session.window = windows
                    .iter()
                    .find(|(owner, _)| *owner == pid)
                    .map(|(_, window)| *window);
                let restart_allowed = match &session.close_intent {
                    Some(CloseIntent::Restart { plan, .. }) => {
                        plan.kind.allowed(&settings, *main || session.main_protected, *own_reconnect)
                    }
                    _ => true,
                };
                if let Some((kind, message)) = advance_close(
                    session, now, restart_allowed, log.is_some_and(|sample| sample.dropped.is_none()),
                ) {
                    events.push((kind, format!("Conta {id} · {message}")));
                }
                if session.close_intent.is_some() {
                    continue;
                }
                if let Some(reason) = drop {
                    if let Some(plan) = retry(id, session, now).filter(|_| reconnect) {
                        if let Some(window) = session.window {
                            let _ = native::close(window);
                        }
                        session.close_intent = Some(CloseIntent::restart(plan, now));
                        events.push((
                            "drop",
                            format!("Conta {id} · {reason}. Reconexão agendada."),
                        ));
                    }
                    continue;
                }
                let ready = session.joined
                    || (session.window.is_some()
                        && session.started.elapsed() >= Duration::from_secs(15));
                if ready || session.main_protected {
                    if let Err(error) = session.optimizer.tick(
                        session.main_protected,
                        session.window,
                        &session.optimization_config,
                        now,
                    ) {
                        events.push(("watcher", format!("Otimização da conta {id}: {error}")));
                    }
                }
                let Some(window) = session.window else {
                    continue;
                };
                if settings.rename_windows {
                    let wanted = format!(
                        "{} · Roblox",
                        if settings.hide_names {
                            "Conta oculta"
                        } else {
                            label
                        }
                    );
                    if session.renamed.as_ref() != Some(&wanted) || native::title(window) != wanted
                    {
                        native::rename(window, &wanted);
                        session.renamed = Some(wanted);
                    }
                } else if let Some(previous) = session.renamed.take() {
                    if native::title(window) == previous {
                        native::rename(window, "Roblox");
                    }
                }
                let hung = native::is_hung(window);
                if hung && !session.hung {
                    events.push(("watcher", format!("Janela da conta {id} sem resposta.")));
                }
                session.hung = hung;
                if hung {
                    continue;
                }
                if let Some(target) = session.target.as_ref().filter(|_| {
                    settings.rejoin
                        && !*main
                        && !session.main_protected
                        && session.joined
                        && now >= session.due_rejoin
                }) {
                    let _ = native::close(window);
                    session.close_intent = Some(CloseIntent::restart(Restart {
                        id,
                        target: target.clone(),
                        attempts: 0,
                        due: now + Duration::from_secs(3),
                        kind: RestartKind::Rejoin,
                    }, now));
                    events.push(("rejoin", format!("Auto Rejoin agendado para conta {id}.")));
                    continue;
                }
                if afk_due {
                    let result = native::anti_afk(pid, window, &settings, *x, *y);
                    if session.afk.finish(&result, now) {
                        match result {
                            Ok(()) => {
                                events.push(("afk", format!("Entrada enviada à conta {id}.")))
                            }
                            Err(error) => events.push(("afk", format!("Conta {id} · {error}"))),
                        }
                    }
                }
            }
            for id in ended {
                runtime.clients.remove(&id);
            }
            for (kind, event) in events {
                runtime.record(kind, event);
            }
            runtime.restarts.extend(retries);
            runtime.restarts.retain(|entry| {
                accounts
                    .get(&entry.id)
                    .is_some_and(|account| entry.kind.allowed(&settings, account.0, account.1))
            });
            if webhook_config.enabled && webhook_config.screenshot && now >= next_frame {
                let candidate = runtime
                    .clients
                    .iter_mut()
                    .filter(|(_, session)| {
                        session.joined
                            && !session.hung
                            && !session.webhook_reported
                            && session.close_intent.is_none()
                            && session.window.is_some()
                            && session.last_capture_attempt.is_none_or(|last| {
                                now.duration_since(last) >= Duration::from_secs(15)
                            })
                    })
                    .min_by_key(|(_, session)| session.last_capture_attempt);
                if let Some((&id, session)) = candidate {
                    session.last_capture_attempt = Some(now);
                    next_frame = now + Duration::from_secs(4);
                    let shared = shared.clone();
                    let pid = session.process.id();
                    let started = session.started;
                    tauri::async_runtime::spawn_blocking(move || {
                        if let Ok(frame) = shared.capture(id) {
                            if let Some(session) =
                                shared.0.runtime.lock().unwrap().clients.get_mut(&id)
                            {
                                if session.process.id() == pid && session.started == started {
                                    session.webhook_frame = Some((Instant::now(), frame));
                                }
                            }
                        }
                    });
                }
            }
            if !runtime.queue.is_empty() {
                continue;
            }
            let Some(index) = runtime.restarts.iter().position(|entry| entry.due <= now) else {
                continue;
            };
            let restart = runtime.restarts.remove(index);
            let generation = runtime.generation;
            runtime.queue.push(restart.id);
            drop(runtime);
            let shared = shared.clone();
            tauri::async_runtime::spawn(async move {
                let _sequence = shared.0.queue_lock.lock().await;
                let result = shared
                    .launch_one(restart.id, Some(&restart.target), Some(&restart), generation)
                    .await;
                let mut runtime = shared.0.runtime.lock().unwrap();
                if runtime.generation == generation {
                    runtime.queue.retain(|id| *id != restart.id);
                    if let Err(error) = result {
                        let next = match &error {
                            LaunchError::Ticket(error) if error.retryable => {
                                restart.after_failure(Instant::now())
                            }
                            _ => None,
                        };
                        runtime.record(
                            "error",
                            format!("Retomada da conta {}: {error}", restart.id),
                        );
                        if let Some(next) = next {
                            let seconds = 10u64 << restart.attempts;
                            runtime.record(
                                "queue",
                                format!("Conta {} · nova tentativa em {seconds} s.", restart.id),
                            );
                            runtime.restarts.push(next);
                        }
                    }
                }
            });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn client_fixture(close_intent: Option<CloseIntent>) -> ClientSession {
        let now = Instant::now();
        let mut process = Command::new("cmd.exe")
            .args(["/d", "/c", "exit", "0"])
            .creation_flags(0x08000000)
            .spawn()
            .unwrap();
        assert!(process.wait().unwrap().success());
        ClientSession {
            optimizer: Optimizer::new(process.id()),
            process,
            target: Some(Target {
                place: 12,
                job: "job-a".into(),
                ..Target::default()
            }),
            started: now,
            wall: SystemTime::now(),
            joined: true,
            joined_place: Some(12),
            window: None,
            renamed: None,
            hung: false,
            afk: AfkSchedule::default(),
            due_rejoin: now,
            close_intent,
            attempts: 0,
            webhook_reported: false,
            webhook_frame: None,
            last_capture_attempt: None,
            optimization_config: AltOptimizationConfig::default(),
            main_protected: false,
            legacy_priority: false,
        }
    }

    #[test]
    fn frontpage_waits_for_a_window_and_has_no_reconnect_destination() {
        let mut session = client_fixture(None);
        session.joined = false;
        session.window = Some(1);
        assert!(session.awaiting_launch());

        session.target = None;
        assert!(!session.awaiting_launch());
        assert!(retry(1, &session, Instant::now()).is_none());

        session.window = None;
        assert!(session.awaiting_launch());
    }

    #[test]
    fn webhook_reports_a_disconnect_only_once_during_reconnect() {
        let mut session = client_fixture(None);
        let (tx, mut rx) = tokio::sync::mpsc::channel(2);
        let config = webhook::Config {
            enabled: true,
            screenshot: true,
            url: String::new(),
        };
        session.webhook_frame = Some((Instant::now(), "fixture frame".into()));
        assert!(session.report_drop(&tx, &config, "ContaTeste", "Conexão perdida", 12));
        assert!(session.report_drop(&tx, &config, "ContaTeste", "Cliente encerrou com erro", 12));
        let alert = rx.try_recv().unwrap();
        assert_eq!(alert.reason, "Conexão perdida");
        assert_eq!(alert.image.as_deref(), Some("fixture frame"));
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn cancel_keeps_manual_stops_and_suppresses_pending_relaunches() {
        let now = Instant::now();
        let mut runtime = Runtime::default();
        runtime
            .clients
            .insert(1, client_fixture(Some(CloseIntent::stop(now))));
        let restart = Restart {
            id: 2,
            target: Target::parse("12", "job-a").unwrap(),
            attempts: 0,
            due: now,
            kind: RestartKind::Rejoin,
        };
        runtime
            .clients
            .insert(2, client_fixture(Some(CloseIntent::restart(restart, now))));
        assert!(runtime.can_cancel());
        runtime.cancel();
        assert!(!runtime.can_cancel());
        for id in [1, 2] {
            let result = exit_outcome(
                runtime.clients.get_mut(&id).unwrap(),
                id,
                true,
                Some("Conexão perdida"),
                true,
                now,
            );
            assert_eq!(result.0, "session");
            assert!(result.2.is_none());
        }
    }

    #[test]
    fn expired_restart_closes_only_its_child_and_waits_for_exit_before_relaunching() {
        let now = Instant::now();
        let mut session = client_fixture(None);
        session.process = Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-Command", "Start-Sleep -Seconds 30"])
            .creation_flags(0x08000000)
            .spawn()
            .unwrap();
        let plan = retry(1, &session, now).unwrap();
        session.close_intent = Some(CloseIntent::restart(plan, now));
        assert!(advance_close(&mut session, now, true, false).is_none());
        assert!(session.process.try_wait().unwrap().is_none());

        let deadline = now + CLOSE_GRACE;
        let (kind, _) = advance_close(&mut session, deadline, true, false).unwrap();
        assert_eq!(kind, "watcher");
        assert!(advance_close(&mut session, deadline, true, false).is_none());
        let status = session.process.wait().unwrap();
        let (_, _, next) = exit_outcome(&mut session, 1, !status.success(), None, true, deadline);
        assert_eq!(next.unwrap().target.job, "job-a");
    }

    #[test]
    fn update_shutdown_cancels_the_queue_and_closes_the_tracked_child_without_relaunch() {
        let mut session = client_fixture(None);
        session.process = Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-Command", "Start-Sleep -Seconds 30"])
            .creation_flags(0x08000000)
            .spawn()
            .unwrap();
        let mut runtime = Runtime::default();
        runtime.queue.push(2);
        runtime.clients.insert(1, session);
        runtime.finish_closing_tracked_roblox().unwrap();
        assert!(!runtime.can_cancel());
        let session = runtime.clients.get_mut(&1).unwrap();
        assert!(!session.process.wait().unwrap().success());
        let (_, _, restart) = exit_outcome(session, 1, true, None, true, Instant::now());
        assert!(restart.is_none());
    }

    #[test]
    fn recovered_or_disabled_sessions_do_not_force_close_and_failed_close_expires_once() {
        let now = Instant::now();
        let mut session = client_fixture(None);
        let plan = retry(1, &session, now).unwrap();
        session.close_intent = Some(CloseIntent::restart(plan.clone(), now));
        assert_eq!(advance_close(&mut session, now + CLOSE_GRACE, true, true).unwrap().0, "session");
        assert!(session.close_intent.is_none());

        session.close_intent = Some(CloseIntent::restart(plan.clone(), now));
        assert_eq!(advance_close(&mut session, now + CLOSE_GRACE, false, false).unwrap().0, "session");
        assert!(matches!(session.close_intent, Some(CloseIntent::Stop { .. })));

        session.close_intent = Some(CloseIntent::Restart { plan, deadline: now, forced: true });
        assert_eq!(advance_close(&mut session, now, true, false).unwrap().0, "error");
        assert!(advance_close(&mut session, now + TERMINATION_GRACE, true, false).is_none());
        assert!(exit_outcome(&mut session, 1, true, Some("Conexão perdida"), true, now).2.is_none());
    }

    #[test]
    fn clean_exit_stays_closed_but_confirmed_drops_keep_the_destination() {
        let now = Instant::now();
        let mut session = client_fixture(None);
        let clean = exit_outcome(&mut session, 1, false, None, true, now);
        assert_eq!(clean.0, "session");
        assert!(clean.2.is_none());
        for outcome in [(false, Some("Conexão perdida")), (true, None)] {
            let result = exit_outcome(&mut session, 1, outcome.0, outcome.1, true, now);
            assert_eq!(result.0, "drop");
            let first = result.2.unwrap();
            assert_eq!(first.target.job, "job-a");
            let second = first.after_failure(now).unwrap();
            let third = second.after_failure(now).unwrap();
            assert_eq!(
                [first.due, second.due, third.due].map(|due| (due - now).as_secs()),
                [10, 20, 40]
            );
            assert!(third.after_failure(now).is_none());
        }
    }

    #[test]
    fn disconnect_code_matches_a_number_and_connection_loss_matches_a_token() {
        for prefix in [256, 267, 277, 288] {
            assert!(disconnect_reason(&format!("Disconnect reason: {prefix}, client")).is_some());
            assert!(disconnect_reason(&format!("Disconnect reason: {prefix}0")).is_none());
        }
        assert!(disconnect_reason("Status ID_CONNECTION_LOST.").is_some());
        assert!(disconnect_reason("Status ID_CONNECTION_LOST_OTHER.").is_none());
    }

    #[test]
    fn parses_join_and_drop_without_retaining_raw_lines() {
        let raw = "[FLog::GameJoinLoadTime] Report game_join_loadtime: placeid:19, userid:123, \nDisconnect reason: 277";
        let sample = log_sample(raw, SystemTime::now()).unwrap();
        assert_eq!(
            (sample.id, sample.place, sample.dropped),
            (123, 19, Some("Conexão perdida"))
        );
        assert!(log_sample("Disconnect reason: 277", SystemTime::now()).is_none());
    }

    #[test]
    fn matches_real_disconnect_and_clears_it_after_a_new_play_session() {
        let joined = "[FLog::GameJoinLoadTime] Report game_join_loadtime: placeid:19, userid:123,";
        let lost = "[FLog::Network] Client has been disconnected with reason: Disconnected from game, please reconnect";
        let time = SystemTime::now();
        assert_eq!(log_sample(&format!("{joined}\n{lost}\r\n"), time).unwrap().dropped,
            Some("Cliente desconectado durante a sessão"));
        assert!(log_sample(&format!("{joined}\n{lost}\n[FLog::SessionTransitionFSM] Entered play session."), time).unwrap().dropped.is_none());
        assert!(disconnect_reason("[FLog::CreatorOutput] Disconnected from game, please reconnect").is_none());
    }

    #[test]
    fn keeps_the_current_client_log_across_teleports_but_rejects_older_launches() {
        let mut session = client_fixture(None);
        session.joined = false;
        session.target = Some(Target { place: 19, ..Target::default() });
        let before = LogSample { created: session.wall - Duration::from_secs(30), id: 123, place: 19, dropped: Some("Conexão perdida") };
        let current = LogSample { created: session.wall, id: 123, place: 42, dropped: None };
        let logs = [before, current];
        assert!(session_log(&logs, 123, &session).is_none());
        session.joined = true;
        assert_eq!(session_log(&logs, 123, &session).unwrap().place, 42);
        assert!(session_log(&logs, 124, &session).is_none());
    }

    #[test]
    fn reads_a_split_disconnect_after_the_join_marker_has_left_the_old_tail() -> std::io::Result<()> {
        use std::io::Write;
        let directory = tempfile::tempdir()?;
        let path = directory.path().join("Player.log");
        let join = b"[FLog::GameJoinLoadTime] Report game_join_loadtime: placeid:19, userid:123,\r\n";
        std::fs::write(&path, join)?;
        let mut cursor = LogCursor::new(SystemTime::now());
        let initial = cursor.read_new(&path, join.len() as u64)?.unwrap();
        assert_eq!((initial.id, initial.place), (123, 19));

        let mut file = std::fs::OpenOptions::new().append(true).open(&path)?;
        file.write_all(&b"normal client activity\r\n".repeat(12_000))?;
        file.write_all(b"Disconnect reason: 25")?;
        let length = file.metadata()?.len();
        assert!(length > 192 * 1024);
        assert!(cursor.read_new(&path, length)?.unwrap().dropped.is_none());

        file.write_all(b"6\r\n")?;
        let updated = cursor.read_new(&path, file.metadata()?.len())?.unwrap();
        assert_eq!(updated.dropped, Some("Cliente desconectado durante a sessão"));

        file.write_all(b"[FLog::SessionTransitionFSM] Entered play session.\r\n")?;
        assert!(cursor.read_new(&path, file.metadata()?.len())?.unwrap().dropped.is_none());
        Ok(())
    }

    #[test]
    fn suppresses_old_drops_during_catch_up_and_resets_a_truncated_file() -> std::io::Result<()> {
        let directory = tempfile::tempdir()?;
        let path = directory.path().join("Player.log");
        let join = "[FLog::GameJoinLoadTime] Report game_join_loadtime: placeid:19, userid:123,\n";
        let contents = format!("{join}Disconnect reason: 277\n{}[FLog::SessionTransitionFSM] Entered play session.\n", "activity\n".repeat(65_000));
        std::fs::write(&path, &contents)?;
        let mut cursor = LogCursor::new(SystemTime::now());
        let length = contents.len() as u64;
        assert!(length > LOG_READ_BUDGET);
        assert!(cursor.read_new(&path, length)?.unwrap().dropped.is_none());
        assert!(cursor.offset < length);
        assert!(cursor.read_new(&path, length)?.unwrap().dropped.is_none());
        assert_eq!(cursor.offset, length);

        let contents = format!("{join}{}Disconnect reason: 277\n", "x".repeat(LOG_LINE_LIMIT));
        std::fs::write(&path, &contents)?;
        assert!(cursor.read_new(&path, contents.len() as u64)?.unwrap().dropped.is_none());
        Ok(())
    }

    #[test]
    fn cancel_clears_queue_and_retries() {
        let mut runtime = Runtime::default();
        runtime.queue.push(123);
        runtime.restarts.push(Restart {
            id: 123,
            target: Target::default(),
            attempts: 0,
            due: Instant::now(),
            kind: RestartKind::Reconnect,
        });
        runtime.cancel();
        assert!(runtime.queue.is_empty() && runtime.restarts.is_empty());
        assert_eq!(runtime.generation, 1);
    }
}
#[test]
fn afk_reschedules_when_the_user_changes_the_interval_and_retries_failures() {
    let now = Instant::now();
    let mut schedule = AfkSchedule::default();
    let secs = |value| Duration::from_secs(value);
    let short = Some(secs(15));
    assert!(!schedule.ready(Some(secs(240)), now));
    assert!(!schedule.ready(short, now + secs(1)));
    assert!(schedule.ready(short, now + secs(16)));
    let failure = Err("Entrada do usuário em andamento.".into());
    assert!(schedule.finish(&failure, now + secs(16)));
    assert!(!schedule.ready(short, now + secs(22)));
    assert!(schedule.ready(short, now + secs(23)));
    assert!(!schedule.finish(&failure, now + secs(23)));
    assert!(!schedule.ready(None, now + secs(26)));
    assert!(!schedule.ready(short, now + secs(27)));
    assert!(schedule.ready(short, now + secs(42)));
    assert!(schedule.finish(&Ok(()), now + secs(42)));
    assert!(!schedule.ready(short, now + secs(56)));
}
