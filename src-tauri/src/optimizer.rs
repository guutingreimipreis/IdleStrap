use crate::model::Result;
use serde::{Deserialize, Serialize};
use std::{
    ffi::c_void,
    fs,
    mem::size_of,
    os::windows::fs::MetadataExt,
    path::Path,
    time::{Duration, Instant, SystemTime},
};
use windows::{
    core::{BOOL, PCWSTR},
    Win32::{
        Foundation::{CloseHandle, HANDLE, HWND, RECT},
        Graphics::Dwm::{DwmGetWindowAttribute, DwmSetWindowAttribute, DWMWA_CLOAK, DWMWA_CLOAKED},
        System::{JobObjects::*, ProcessStatus::K32EmptyWorkingSet, Threading::*},
        UI::WindowsAndMessaging::*,
    },
};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct AltOptimizationConfig {
    pub enable_ram_trim: bool,
    pub ram_trim_interval_secs: u64,
    pub enable_low_mem_priority: bool,
    pub enable_cpu_cap: bool,
    pub cpu_cap_percent: u32,
    pub enable_eco_qos: bool,
    pub boost_on_focus: bool,
    pub enable_window_shrink: bool,
    pub window_size: (i32, i32),
    pub enable_dwm_cloak: bool,
}

impl Default for AltOptimizationConfig {
    fn default() -> Self {
        Self {
            enable_ram_trim: false,
            ram_trim_interval_secs: 45,
            enable_low_mem_priority: false,
            enable_cpu_cap: false,
            cpu_cap_percent: 25,
            enable_eco_qos: false,
            boost_on_focus: true,
            enable_window_shrink: false,
            window_size: (320, 240),
            enable_dwm_cloak: false,
        }
    }
}

impl AltOptimizationConfig {
    fn enabled(&self) -> bool {
        self.enable_ram_trim
            || self.enable_low_mem_priority
            || self.enable_cpu_cap
            || self.enable_eco_qos
            || self.enable_window_shrink
            || self.enable_dwm_cloak
    }

    pub fn validate(&self) -> Result<()> {
        if !(15..=60).contains(&self.ram_trim_interval_secs)
            || !(5..=30).contains(&self.cpu_cap_percent)
            || !matches!(
                self.window_size,
                (160, 120) | (240, 180) | (320, 240) | (640, 480)
            )
        {
            return Err("Revise o intervalo de RAM, o limite de CPU e o tamanho da janela.".into());
        }
        Ok(())
    }
}

// Storing the handle value makes the owner movable across worker threads.
// Each Windows handle has exactly one owner, and is never duplicated here.
struct OwnedHandle(usize);
impl OwnedHandle {
    fn new(handle: HANDLE) -> Self {
        Self(handle.0 as usize)
    }
    fn raw(&self) -> HANDLE {
        HANDLE(self.0 as *mut c_void)
    }
}
impl Drop for OwnedHandle {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.raw()) };
    }
}

type WindowSize = (i32, i32);
struct ResizedWindow {
    hwnd: usize,
    original: WindowSize,
    applied: WindowSize,
}

#[derive(Default)]
pub struct Optimizer {
    pid: u32,
    process: Option<OwnedHandle>,
    job: Option<OwnedHandle>,
    cpu_rate: Option<u32>,
    cpu_blocked_by_job: bool,
    original_priority: Option<PROCESS_CREATION_FLAGS>,
    original_memory: Option<MEMORY_PRIORITY_INFORMATION>,
    original_power: Option<PROCESS_POWER_THROTTLING_STATE>,
    original_window: Option<ResizedWindow>,
    cloaked: Option<usize>,
    last_trim: Option<Instant>,
    retry_after: Option<Instant>,
}

fn result<T>(operation: &str, output: windows::core::Result<T>) -> Result<T> {
    output.map_err(|error| format!("{operation} (Windows {:#010x}).", error.code().0 as u32))
}

fn open(pid: u32, access: PROCESS_ACCESS_RIGHTS) -> Result<OwnedHandle> {
    result("Abrir processo da Alt", unsafe {
        OpenProcess(access, false, pid)
    })
    .map(OwnedHandle::new)
}

fn query<T>(handle: HANDLE, class: PROCESS_INFORMATION_CLASS, mut value: T) -> Result<T> {
    result("Ler configuração do processo", unsafe {
        GetProcessInformation(
            handle,
            class,
            (&mut value as *mut T).cast(),
            size_of::<T>() as u32,
        )
    })?;
    Ok(value)
}

fn managed_power() -> PROCESS_POWER_THROTTLING_STATE {
    PROCESS_POWER_THROTTLING_STATE {
        Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
        ..PROCESS_POWER_THROTTLING_STATE::default()
    }
}

fn power_state(handle: HANDLE) -> Result<Option<PROCESS_POWER_THROTTLING_STATE>> {
    let mut state = managed_power();
    let outcome = unsafe {
        GetProcessInformation(
            handle,
            ProcessPowerThrottling,
            (&mut state as *mut PROCESS_POWER_THROTTLING_STATE).cast(),
            size_of::<PROCESS_POWER_THROTTLING_STATE>() as u32,
        )
    };
    match outcome {
        Ok(()) => Ok(Some(state)),
        // Windows 10 may apply the policy but lacks the query. Restore its
        // system-managed policy for the child that IdleStrap started.
        Err(error) if error.code().0 as u32 == 0x80070057 => Ok(None),
        failed => result("Ler política de energia da Alt", failed).map(|_| None),
    }
}

fn set_power(handle: HANDLE, state: &PROCESS_POWER_THROTTLING_STATE) -> windows::core::Result<()> {
    unsafe {
        SetProcessInformation(
            handle,
            ProcessPowerThrottling,
            (state as *const PROCESS_POWER_THROTTLING_STATE).cast(),
            size_of::<PROCESS_POWER_THROTTLING_STATE>() as u32,
        )
    }
}

fn set<T>(handle: HANDLE, class: PROCESS_INFORMATION_CLASS, value: &T) -> Result<()> {
    result("Configurar processo", unsafe {
        SetProcessInformation(
            handle,
            class,
            (value as *const T).cast(),
            size_of::<T>() as u32,
        )
    })
}

fn cpu_rate(job: HANDLE, percent: u32) -> Result<()> {
    let config = JOBOBJECT_CPU_RATE_CONTROL_INFORMATION {
        ControlFlags: JOB_OBJECT_CPU_RATE_CONTROL_ENABLE | JOB_OBJECT_CPU_RATE_CONTROL_HARD_CAP,
        Anonymous: JOBOBJECT_CPU_RATE_CONTROL_INFORMATION_0 {
            CpuRate: percent * 100,
        },
    };
    result("Alterar teto de CPU", unsafe {
        SetInformationJobObject(
            job,
            JobObjectCpuRateControlInformation,
            (&config as *const JOBOBJECT_CPU_RATE_CONTROL_INFORMATION).cast(),
            size_of::<JOBOBJECT_CPU_RATE_CONTROL_INFORMATION>() as u32,
        )
    })
}

fn cloak(window: HWND, on: bool) -> Result<()> {
    let on = BOOL::from(on);
    result("Alterar visibilidade DWM", unsafe {
        DwmSetWindowAttribute(
            window,
            DWMWA_CLOAK,
            (&on as *const BOOL).cast(),
            size_of::<BOOL>() as u32,
        )
    })
}

fn resize(window: HWND, size: WindowSize) -> Result<()> {
    result("Redimensionar janela da Alt", unsafe {
        SetWindowPos(
            window,
            None,
            0,
            0,
            size.0,
            size.1,
            SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS,
        )
    })
}

impl Optimizer {
    pub fn new(pid: u32) -> Self {
        let mut optimizer = Self::default();
        optimizer.pid = pid;
        optimizer
    }

    fn process(&mut self) -> Result<HANDLE> {
        if self.process.is_none() {
            self.process = Some(open(
                self.pid,
                PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SET_INFORMATION,
            )?);
        }
        self.process
            .as_ref()
            .map(OwnedHandle::raw)
            .ok_or_else(|| "Processo indisponível.".into())
    }

    fn owned_window(&self, raw: usize) -> Option<HWND> {
        let hwnd = HWND(raw as *mut c_void);
        let mut pid = 0;
        let thread = unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
        (thread != 0 && pid == self.pid).then_some(hwnd)
    }

    fn cpu(&mut self, cap: Option<u32>) -> Result<()> {
        if cap.is_some() && self.cpu_blocked_by_job {
            return Ok(());
        }
        if cap.is_none() && self.job.is_none() && self.original_priority.is_none() {
            return Ok(());
        }
        if cap.is_none() {
            if let Some(job) = &self.job {
                if self.cpu_rate != Some(100) {
                    cpu_rate(job.raw(), 100)?;
                    self.cpu_rate = Some(100);
                }
            }
        }
        let handle = self.process()?;
        if let Some(cap) = cap {
            if self.job.is_none() {
                let member = open(
                    self.pid,
                    PROCESS_SET_QUOTA | PROCESS_TERMINATE | PROCESS_QUERY_LIMITED_INFORMATION,
                )?;
                let mut in_job = BOOL(0);
                result("Consultar Job Object existente", unsafe {
                    IsProcessInJob(member.raw(), None, &mut in_job)
                })?;
                if in_job.as_bool() {
                    self.cpu_blocked_by_job = true;
                    return Err("Teto de CPU indisponível nesta sessão. A Alt já pertence a um Job Object do Windows.".into());
                }
                let job = OwnedHandle::new(result("Criar Job Object", unsafe {
                    CreateJobObjectW(None, PCWSTR::null())
                })?);
                // Validate CPU rate control before irreversible assignment, with no termination limits.
                cpu_rate(job.raw(), cap)?;
                result("Associar o Job Object à Alt", unsafe {
                    AssignProcessToJobObject(job.raw(), member.raw())
                })?;
                self.job = Some(job);
                self.cpu_rate = Some(cap);
            }
            if self.original_priority.is_none() {
                let previous = unsafe { GetPriorityClass(handle) };
                if previous == 0 {
                    return Err("Não foi possível ler a prioridade da Alt.".into());
                }
                result("Reduzir prioridade da Alt", unsafe {
                    SetPriorityClass(handle, BELOW_NORMAL_PRIORITY_CLASS)
                })?;
                self.original_priority = Some(PROCESS_CREATION_FLAGS(previous));
            }
        } else if let Some(previous) = self.original_priority {
            result("Restaurar prioridade da Alt", unsafe {
                SetPriorityClass(handle, previous)
            })?;
            self.original_priority = None;
        }
        if let Some(job) = &self.job {
            let percent = cap.unwrap_or(100);
            if self.cpu_rate != Some(percent) {
                cpu_rate(job.raw(), percent)?;
                self.cpu_rate = Some(percent);
            }
        }
        Ok(())
    }

    fn memory(&mut self, enabled: bool) -> Result<()> {
        if enabled && self.original_memory.is_none() {
            let handle = self.process()?;
            let previous = query(
                handle,
                ProcessMemoryPriority,
                MEMORY_PRIORITY_INFORMATION::default(),
            )?;
            set(
                handle,
                ProcessMemoryPriority,
                &MEMORY_PRIORITY_INFORMATION {
                    MemoryPriority: MEMORY_PRIORITY_VERY_LOW,
                },
            )?;
            self.original_memory = Some(previous);
        } else if !enabled {
            if let Some(previous) = self.original_memory {
                set(self.process()?, ProcessMemoryPriority, &previous)?;
                self.original_memory = None;
            }
        }
        Ok(())
    }

    fn power(&mut self, enabled: bool) -> Result<()> {
        if enabled && self.original_power.is_none() {
            let handle = self.process()?;
            let previous = power_state(handle)?.unwrap_or_else(managed_power);
            let flags = PROCESS_POWER_THROTTLING_EXECUTION_SPEED
                | PROCESS_POWER_THROTTLING_IGNORE_TIMER_RESOLUTION;
            let mut state = PROCESS_POWER_THROTTLING_STATE {
                Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
                ControlMask: flags,
                StateMask: flags,
            };
            let applied = match set_power(handle, &state) {
                Err(error) if error.code().0 as u32 == 0x80070057 => {
                    state.ControlMask = PROCESS_POWER_THROTTLING_EXECUTION_SPEED;
                    state.StateMask = state.ControlMask;
                    set_power(handle, &state)
                }
                outcome => outcome,
            };
            result("Aplicar modo de eficiência da Alt", applied)?;
            self.original_power = Some(previous);
        } else if !enabled {
            if let Some(previous) = self.original_power {
                set(self.process()?, ProcessPowerThrottling, &previous)?;
                self.original_power = None;
            }
        }
        Ok(())
    }

    fn window_size(&mut self, window: Option<usize>, size: Option<(i32, i32)>) -> Result<()> {
        if let Some(previous) = &self.original_window {
            if let Some(applied) = size.filter(|_| window == Some(previous.hwnd)) {
                if previous.applied != applied {
                    if let Some(hwnd) = self.owned_window(previous.hwnd) {
                        resize(hwnd, applied)?;
                        self.original_window = Some(ResizedWindow {
                            applied,
                            ..*previous
                        });
                    }
                }
                return Ok(());
            }
            if let Some(hwnd) = self.owned_window(previous.hwnd) {
                resize(hwnd, previous.original)?;
            }
            self.original_window = None;
        }
        if let (Some(raw), Some(applied)) = (window, size) {
            let Some(hwnd) = self.owned_window(raw) else {
                return Ok(());
            };
            if unsafe { IsIconic(hwnd).as_bool() || IsZoomed(hwnd).as_bool() } {
                return Ok(());
            }
            let mut rect = RECT::default();
            result("Ler tamanho da janela", unsafe {
                GetWindowRect(hwnd, &mut rect)
            })?;
            resize(hwnd, applied)?;
            self.original_window = Some(ResizedWindow {
                hwnd: raw,
                original: (rect.right - rect.left, rect.bottom - rect.top),
                applied,
            });
        }
        Ok(())
    }

    fn window_visibility(&mut self, window: Option<usize>, hidden: bool) -> Result<()> {
        if let Some(old) = self.cloaked {
            if hidden && window == Some(old) {
                return Ok(());
            }
            if let Some(hwnd) = self.owned_window(old) {
                cloak(hwnd, false)?;
            }
            self.cloaked = None;
        }
        if let Some(raw) = window.filter(|_| hidden) {
            let Some(hwnd) = self.owned_window(raw) else {
                return Ok(());
            };
            let mut flags = 0u32;
            result("Consultar visibilidade DWM", unsafe {
                DwmGetWindowAttribute(
                    hwnd,
                    DWMWA_CLOAKED,
                    (&mut flags as *mut u32).cast(),
                    size_of::<u32>() as u32,
                )
            })?;
            if flags == 0 {
                cloak(hwnd, true)?;
                self.cloaked = Some(raw);
            }
        }
        Ok(())
    }

    pub fn tick(
        &mut self,
        main: bool,
        window: Option<usize>,
        config: &AltOptimizationConfig,
        now: Instant,
    ) -> Result<()> {
        if main || !config.enabled() {
            return self.restore_defaults();
        }
        config.validate()?;
        let focused = window
            .and_then(|raw| self.owned_window(raw))
            .is_some_and(|hwnd| hwnd == unsafe { GetForegroundWindow() });
        let boost = config.boost_on_focus && focused;
        if self.retry_after.is_some_and(|retry| now < retry) && !boost {
            return Ok(());
        }
        let was_blocked = self.cpu_blocked_by_job;
        let cpu = self.cpu((config.enable_cpu_cap && !boost).then_some(config.cpu_cap_percent));
        let blocked_now = !was_blocked && self.cpu_blocked_by_job;
        let actions = [
            self.memory(config.enable_low_mem_priority),
            self.power(config.enable_eco_qos && !boost),
            self.window_size(
                window,
                config.enable_window_shrink.then_some(config.window_size),
            ),
            self.window_visibility(window, config.enable_dwm_cloak && !focused),
            self.trim(config, focused, now),
        ];
        let outcome = actions
            .into_iter()
            .find_map(Result::err)
            .map_or(Ok(()), Err);
        let should_retry = outcome.is_err() || (cpu.is_err() && !blocked_now);
        self.retry_after = should_retry.then_some(now + Duration::from_secs(15));
        cpu.and(outcome)
    }

    pub fn changed(&mut self) {
        self.retry_after = None;
    }

    pub fn reveal_window(&mut self) -> Result<()> {
        self.window_visibility(None, false)
    }

    fn trim(&mut self, config: &AltOptimizationConfig, focused: bool, now: Instant) -> Result<()> {
        if !config.enable_ram_trim {
            self.last_trim = None;
            return Ok(());
        }
        let last = *self.last_trim.get_or_insert(now);
        if focused
            || now.saturating_duration_since(last)
                < Duration::from_secs(config.ram_trim_interval_secs)
        {
            return Ok(());
        }
        self.last_trim = Some(now);
        let handle = open(self.pid, PROCESS_QUERY_INFORMATION | PROCESS_SET_QUOTA)?;
        if !unsafe { K32EmptyWorkingSet(handle.raw()) }.as_bool() {
            return Err("O Windows recusou a liberação de memória residente da Alt.".into());
        }
        Ok(())
    }

    pub fn restore_defaults(&mut self) -> Result<()> {
        self.last_trim = None;
        [
            self.cpu(None),
            self.memory(false),
            self.power(false),
            self.window_size(None, None),
            self.window_visibility(None, false),
        ]
        .into_iter()
        .find_map(Result::err)
        .map_or(Ok(()), Err)
    }
}

impl Drop for Optimizer {
    fn drop(&mut self) {
        let _ = self.restore_defaults();
    }
}

fn clean_logs_in(directory: &Path, now: SystemTime) -> Result<usize> {
    const REPARSE_POINT: u32 = 0x400;
    let Some(parent) = directory.parent() else {
        return Err("Pasta de logs inválida.".into());
    };
    for path in [parent, directory] {
        let metadata = match fs::symlink_metadata(path) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(0),
            Err(_) => return Err("Não foi possível consultar a pasta de logs.".into()),
        };
        if !metadata.is_dir() || metadata.file_attributes() & REPARSE_POINT != 0 {
            return Err("A pasta de logs foi redirecionada.".into());
        }
    }
    let entries = fs::read_dir(directory).map_err(|_| "Não foi possível ler a pasta de logs.")?;
    let cutoff = Duration::from_secs(14 * 24 * 60 * 60);
    let mut removed = 0;
    for entry in entries.flatten() {
        let path = entry.path();
        if !path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("log"))
        {
            continue;
        }
        let Ok(metadata) = fs::symlink_metadata(&path) else {
            continue;
        };
        if metadata.is_file()
            && metadata.file_attributes() & REPARSE_POINT == 0
            && metadata
                .modified()
                .ok()
                .and_then(|time| now.duration_since(time).ok())
                .is_some_and(|age| age >= cutoff)
            && fs::remove_file(path).is_ok()
        {
            removed += 1;
        }
    }
    Ok(removed)
}

#[tauri::command]
pub fn clean_old_roblox_logs() -> Result<usize> {
    let root = std::env::var_os("LOCALAPPDATA").ok_or("Pasta local do Windows indisponível.")?;
    clean_logs_in(
        &std::path::PathBuf::from(root).join("Roblox").join("logs"),
        SystemTime::now(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::windows::process::CommandExt;
    use std::process::{Child, Command, Stdio};

    struct Fixture(Child);
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    #[test]
    fn main_is_untouched_and_alt_memory_is_reversible() -> Result<()> {
        let child = Fixture(
            Command::new("cmd.exe")
                .args(["/d", "/c", "pause"])
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .creation_flags(0x08000000)
                .spawn()
                .map_err(|error| error.to_string())?,
        );
        let pid = child.0.id();
        let process = open(pid, PROCESS_QUERY_LIMITED_INFORMATION)?;
        let before = query(
            process.raw(),
            ProcessMemoryPriority,
            MEMORY_PRIORITY_INFORMATION::default(),
        )?;
        let priority = unsafe { GetPriorityClass(process.raw()) };
        let config = AltOptimizationConfig {
            enable_low_mem_priority: true,
            ..Default::default()
        };
        let mut optimizer = Optimizer::new(pid);
        optimizer.tick(true, None, &config, Instant::now())?;
        let main = query(
            process.raw(),
            ProcessMemoryPriority,
            MEMORY_PRIORITY_INFORMATION::default(),
        )?;
        assert_eq!(main.MemoryPriority, before.MemoryPriority);
        optimizer.tick(false, None, &config, Instant::now())?;
        let low = query(
            process.raw(),
            ProcessMemoryPriority,
            MEMORY_PRIORITY_INFORMATION::default(),
        )?;
        assert_eq!(low.MemoryPriority, MEMORY_PRIORITY_VERY_LOW);
        optimizer.restore_defaults()?;
        let restored = query(
            process.raw(),
            ProcessMemoryPriority,
            MEMORY_PRIORITY_INFORMATION::default(),
        )?;
        assert_eq!(restored.MemoryPriority, before.MemoryPriority);
        assert_eq!(unsafe { GetPriorityClass(process.raw()) }, priority);
        let power = power_state(process.raw())?;
        optimizer.power(true)?;
        if let Some(efficient) = power_state(process.raw())? {
            assert_ne!(
                efficient.StateMask & PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
                0
            );
        }
        optimizer.restore_defaults()?;
        if let (Some(before), Some(restored)) = (power, power_state(process.raw())?) {
            assert_eq!(restored.ControlMask, before.ControlMask);
            assert_eq!(restored.StateMask, before.StateMask);
        }
        let mut in_job = BOOL(0);
        result("Consultar Job de teste", unsafe {
            IsProcessInJob(process.raw(), None, &mut in_job)
        })?;
        if !in_job.as_bool() {
            optimizer.cpu(Some(25))?;
            assert_eq!(
                unsafe { GetPriorityClass(process.raw()) },
                BELOW_NORMAL_PRIORITY_CLASS.0
            );
            optimizer.restore_defaults()?;
            assert_eq!(optimizer.cpu_rate, Some(100));
            assert_eq!(unsafe { GetPriorityClass(process.raw()) }, priority);
        }
        let mut attached = Optimizer::new(child.0.id());
        let config = AltOptimizationConfig {
            enable_cpu_cap: true,
            enable_low_mem_priority: true,
            ..AltOptimizationConfig::default()
        };
        let now = Instant::now();
        assert!(attached.tick(false, None, &config, now).unwrap_err().contains("Job Object"));
        assert!(attached.retry_after.is_none());
        attached.tick(false, None, &config, now)?;
        assert_eq!(
            query(process.raw(), ProcessMemoryPriority, MEMORY_PRIORITY_INFORMATION::default())?.MemoryPriority,
            MEMORY_PRIORITY_VERY_LOW,
        );
        attached.restore_defaults()?;
        Ok(())
    }

    #[test]
    fn deletes_only_old_top_level_logs_in_a_fixture() -> std::io::Result<()> {
        let root = tempfile::tempdir()?;
        let folder = root.path().join("logs");
        fs::create_dir(&folder)?;
        let now = SystemTime::now();
        let old = now - Duration::from_secs(15 * 24 * 60 * 60);
        for (name, time) in [("old.LOG", old), ("new.log", now), ("old.txt", old)] {
            fs::File::create(folder.join(name))?.set_modified(time)?;
        }
        assert_eq!(clean_logs_in(&folder, now), Ok(1));
        assert!(folder.join("new.log").exists());
        assert!(folder.join("old.txt").exists());
        Ok(())
    }
}
