use crate::model::{Result, Settings};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde::Serialize;
use std::{
    ffi::c_void,
    io::{Read, Write},
    mem::{size_of, zeroed},
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    ptr::{null, null_mut},
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{
        CloseHandle, GetLastError, LocalFree, ERROR_NO_MORE_FILES, HANDLE, HWND,
        INVALID_HANDLE_VALUE, LPARAM, POINT, RECT,
    },
    Graphics::Gdi::*,
    Security::Cryptography::{
        CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    },
    System::{
        Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
            TH32CS_SNAPPROCESS,
        },
        Power::{SetThreadExecutionState, ES_CONTINUOUS, ES_SYSTEM_REQUIRED},
        Threading::{
            CreateMutexW, OpenProcess, QueryFullProcessImageNameW, SetPriorityClass,
            BELOW_NORMAL_PRIORITY_CLASS, IDLE_PRIORITY_CLASS, NORMAL_PRIORITY_CLASS,
            PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SET_INFORMATION,
        },
    },
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

#[link(name = "user32")]
extern "system" {
    fn PrintWindow(window: HWND, dc: HDC, flags: u32) -> i32;
}

fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain([0]).collect()
}

pub fn crypt(bytes: &[u8], protect: bool) -> Result<Vec<u8>> {
    let input = CRYPT_INTEGER_BLOB {
        cbData: bytes.len().try_into().map_err(|_| "Cofre grande demais.")?,
        pbData: bytes.as_ptr() as *mut u8,
    };
    let mut output = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: null_mut(),
    };
    let success = unsafe {
        if protect {
            CryptProtectData(
                &input,
                null(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        } else {
            CryptUnprotectData(
                &input,
                null_mut(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        }
    };
    if success == 0 || output.pbData.is_null() {
        return Err("Este usuário do Windows não conseguiu abrir ou proteger o cofre.".into());
    }
    let result =
        unsafe { std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec() };
    unsafe {
        LocalFree(output.pbData.cast());
    }
    Ok(result)
}

pub struct NamedObjects(Vec<usize>);

impl NamedObjects {
    pub fn acquire(names: &[&str], require_new: bool) -> Result<Self> {
        let mut objects = Self(Vec::new());
        for name in names {
            let name = wide(name);
            let handle = unsafe { CreateMutexW(null(), 0, name.as_ptr()) };
            let error = unsafe { GetLastError() };
            if handle.is_null() {
                return Err(format!(
                    "O Windows recusou o acesso à trava do Roblox (código {error})."
                ));
            }
            objects.0.push(handle as usize);
            if require_new && error == 183 {
                return Err("IdleStrap já está aberto.".into());
            }
        }
        Ok(objects)
    }

    pub fn roblox(primary: &str, compatibility: &str) -> Result<Self> {
        // Keep the same Windows object types as the working multi-client launcher.
        Self::acquire(&[primary, compatibility], false)
    }
}

impl Drop for NamedObjects {
    fn drop(&mut self) {
        for handle in self.0.drain(..) {
            unsafe {
                CloseHandle(handle as HANDLE);
            }
        }
    }
}

#[derive(Serialize)]
pub struct Version {
    pub path: String,
    pub source: String,
    pub name: String,
}

pub fn versions() -> Vec<Version> {
    let Some(local) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from) else {
        return Vec::new();
    };
    let mut found = Vec::new();
    for source in ["Roblox", "Bloxstrap", "Fishstrap", "Voidstrap"] {
        let Ok(entries) = std::fs::read_dir(local.join(source).join("Versions")) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path().join("RobloxPlayerBeta.exe");
            if !path.is_file() {
                continue;
            }
            let modified = path.metadata().and_then(|info| info.modified()).ok();
            found.push((
                modified,
                Version {
                    path: path.to_string_lossy().into(),
                    source: source.into(),
                    name: entry.file_name().to_string_lossy().into(),
                },
            ));
        }
    }
    found.sort_by(|left, right| right.0.cmp(&left.0));
    found.into_iter().map(|(_, version)| version).collect()
}

pub fn choose_version(path: &str) -> Result<PathBuf> {
    let versions = versions();
    let version = if path.is_empty() {
        versions
            .iter()
            .find(|version| version.source == "Roblox")
            .or(versions.first())
    } else {
        versions.iter().find(|version| version.path == path)
    };
    version
        .map(|version| PathBuf::from(&version.path))
        .ok_or_else(|| "RobloxPlayerBeta.exe não encontrado na instalação escolhida.".into())
}

pub fn open_path(path: &Path) -> Result<()> {
    std::process::Command::new("explorer.exe")
        .arg(path)
        .spawn()
        .map(|_| ())
        .map_err(|_| "O Windows não conseguiu abrir o destino.".into())
}

type Handle = usize;

pub fn windows() -> Vec<(u32, Handle)> {
    unsafe extern "system" fn visit(hwnd: HWND, state: LPARAM) -> i32 {
        if IsWindowVisible(hwnd) != 0 && GetWindow(hwnd, GW_OWNER).is_null() {
            let mut pid = 0;
            GetWindowThreadProcessId(hwnd, &mut pid);
            if pid != 0 {
                (*(state as *mut Vec<(u32, Handle)>)).push((pid, hwnd as Handle));
            }
        }
        1
    }
    let mut output = Vec::new();
    unsafe {
        EnumWindows(
            Some(visit),
            &mut output as *mut Vec<(u32, Handle)> as LPARAM,
        );
    }
    output
}

pub fn preview_windows() -> Vec<(u32, Handle)> {
    let mut found = Vec::new();
    for (pid, window) in windows() {
        if found.iter().any(|(seen, _)| *seen == pid) || title(window).is_empty() {
            continue;
        }
        if is_roblox_window(pid, window) {
            found.push((pid, window));
        }
    }
    found.sort_unstable();
    found
}

pub fn title(window: Handle) -> String {
    let mut buffer = [0u16; 256];
    let count = unsafe { GetWindowTextW(window as HWND, buffer.as_mut_ptr(), buffer.len() as i32) };
    String::from_utf16_lossy(&buffer[..count.max(0) as usize])
}

pub fn rename(window: Handle, value: &str) {
    unsafe {
        SetWindowTextW(window as HWND, wide(value).as_ptr());
    }
}

pub fn is_hung(window: Handle) -> bool {
    unsafe { IsHungAppWindow(window as HWND) != 0 }
}

pub fn focus(window: Handle) -> Result<()> {
    let window = window as HWND;
    unsafe {
        if IsIconic(window) != 0 {
            ShowWindow(window, SW_RESTORE);
        }
        SetForegroundWindow(window);
        if GetForegroundWindow() == window {
            Ok(())
        } else {
            Err("O Windows recusou a troca de foco. Clique na janela do jogo.".into())
        }
    }
}

pub fn close(window: Handle) -> Result<()> {
    if unsafe { PostMessageW(window as HWND, WM_CLOSE, 0, 0) } != 0 {
        Ok(())
    } else {
        Err("A janela não aceitou o pedido de fechamento.".into())
    }
}

pub fn priority(pid: u32, value: &str) -> Result<()> {
    let class = match value {
        "below" => BELOW_NORMAL_PRIORITY_CLASS,
        "idle" => IDLE_PRIORITY_CLASS,
        _ => NORMAL_PRIORITY_CLASS,
    };
    unsafe {
        let process = OpenProcess(PROCESS_SET_INFORMATION, 0, pid);
        if process.is_null() {
            return Err("O Windows recusou o acesso à prioridade do processo.".into());
        }
        let changed = SetPriorityClass(process, class) != 0;
        CloseHandle(process);
        if !changed {
            return Err("O Windows recusou a alteração de prioridade.".into());
        }
    }
    Ok(())
}

pub fn overlay_hotkey(toggle: impl Fn() + Send + 'static) {
    std::thread::spawn(move || unsafe {
        let id = 1;
        if RegisterHotKey(
            null_mut(),
            id,
            MOD_CONTROL | MOD_SHIFT | MOD_NOREPEAT,
            b'O' as u32,
        ) == 0
        {
            return;
        }
        let mut message: MSG = zeroed();
        while GetMessageW(&mut message, null_mut(), WM_HOTKEY, WM_HOTKEY) > 0 {
            if message.wParam == id as usize {
                toggle();
            }
        }
        UnregisterHotKey(null_mut(), id);
    });
}

pub fn shift_held() -> bool {
    unsafe { GetAsyncKeyState(VK_SHIFT as i32) < 0 }
}

#[derive(Serialize)]
pub struct Monitor {
    pub id: usize,
    pub width: i32,
    pub height: i32,
    pub x: i32,
    pub y: i32,
}

fn monitor_rects() -> Vec<RECT> {
    unsafe extern "system" fn visit(monitor: HMONITOR, _: HDC, _: *mut RECT, state: LPARAM) -> i32 {
        let mut info: MONITORINFO = zeroed();
        info.cbSize = size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(monitor, &mut info) != 0 {
            (*(state as *mut Vec<RECT>)).push(info.rcWork);
        }
        1
    }
    let mut output = Vec::new();
    unsafe {
        EnumDisplayMonitors(
            null_mut(),
            null(),
            Some(visit),
            &mut output as *mut Vec<RECT> as LPARAM,
        );
    }
    output
}

pub fn monitors() -> Vec<Monitor> {
    monitor_rects()
        .into_iter()
        .enumerate()
        .map(|(id, rect)| Monitor {
            id,
            width: rect.right - rect.left,
            height: rect.bottom - rect.top,
            x: rect.left,
            y: rect.top,
        })
        .collect()
}

pub fn grid(windows: &[Handle], monitor_ids: &[usize]) -> Result<()> {
    if windows.is_empty() {
        return Err("Nenhuma janela rastreada para organizar.".into());
    }
    let available = monitor_rects();
    let mut selected = monitor_ids.to_vec();
    selected.sort_unstable();
    selected.dedup();
    let monitors: Vec<_> = if selected.is_empty() {
        available.iter().collect()
    } else {
        selected
            .iter()
            .filter_map(|id| available.get(*id))
            .collect()
    };
    if monitors.is_empty() {
        return Err("Selecione um monitor disponível.".into());
    }
    for (index, rect) in monitors.iter().enumerate() {
        let group: Vec<_> = windows.iter().skip(index).step_by(monitors.len()).collect();
        if group.is_empty() {
            continue;
        }
        let columns = (group.len() as f64).sqrt().ceil() as i32;
        let rows = group.len().div_ceil(columns as usize) as i32;
        let width = (rect.right - rect.left) / columns;
        let height = (rect.bottom - rect.top) / rows;
        for (cell, window) in group.into_iter().enumerate() {
            let hwnd = *window as HWND;
            unsafe {
                if IsIconic(hwnd) != 0 || IsZoomed(hwnd) != 0 {
                    ShowWindow(hwnd, SW_RESTORE);
                }
                SetWindowPos(
                    hwnd,
                    null_mut(),
                    rect.left + cell as i32 % columns * width,
                    rect.top + cell as i32 / columns * height,
                    width,
                    height,
                    SWP_NOACTIVATE | SWP_NOZORDER,
                );
            }
        }
    }
    Ok(())
}

pub fn awake(active: bool) {
    unsafe {
        SetThreadExecutionState(ES_CONTINUOUS | if active { ES_SYSTEM_REQUIRED } else { 0 });
    }
}

fn input_key(key: u16, flags: u32) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: key,
                wScan: 0,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

fn input_mouse(flags: u32) -> INPUT {
    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx: 0,
                dy: 0,
                mouseData: 0,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

fn afk_key_inputs(key: &str) -> [INPUT; 2] {
    let key = match key {
        "Shift" => VK_SHIFT,
        "W" => b'W' as u16,
        "A" => b'A' as u16,
        "S" => b'S' as u16,
        "D" => b'D' as u16,
        _ => VK_SPACE,
    };
    [input_key(key, 0), input_key(key, KEYEVENTF_KEYUP)]
}

fn afk_click_inputs() -> [INPUT; 2] {
    [
        input_mouse(MOUSEEVENTF_LEFTDOWN),
        input_mouse(MOUSEEVENTF_LEFTUP),
    ]
}

pub fn roblox_is_running() -> Result<bool> {
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snapshot == INVALID_HANDLE_VALUE {
        return Err("Não foi possível verificar os processos do Roblox.".into());
    }
    let mut entry = PROCESSENTRY32W {
        dwSize: size_of::<PROCESSENTRY32W>() as u32,
        ..unsafe { zeroed() }
    };
    let mut more = unsafe { Process32FirstW(snapshot, &mut entry) };
    let result = loop {
        if more == 0 {
            break if unsafe { GetLastError() } == ERROR_NO_MORE_FILES {
                Ok(false)
            } else {
                Err("Não foi possível verificar todos os processos do Roblox.".into())
            };
        }
        let end = entry
            .szExeFile
            .iter()
            .position(|&ch| ch == 0)
            .unwrap_or(entry.szExeFile.len());
        let name = String::from_utf16_lossy(&entry.szExeFile[..end]);
        if matches!(
            name.to_ascii_lowercase().as_str(),
            "robloxplayerbeta.exe" | "robloxplayerlauncher.exe" | "windows10universal.exe"
        ) {
            break Ok(true);
        }
        more = unsafe { Process32NextW(snapshot, &mut entry) };
    };
    unsafe {
        CloseHandle(snapshot);
    }
    result
}

fn click_point(width: i32, height: i32, x: u16, y: u16) -> POINT {
    POINT {
        x: ((i64::from(width) - 1) * i64::from(x.min(1000)) / 1000) as i32,
        y: ((i64::from(height) - 1) * i64::from(y.min(1000)) / 1000) as i32,
    }
}

pub fn anti_afk(
    pid: u32,
    window: Handle,
    settings: &Settings,
    x: Option<u16>,
    y: Option<u16>,
) -> Result<()> {
    let hwnd = window as HWND;
    let mut owner = 0;
    if unsafe { GetWindowThreadProcessId(hwnd, &mut owner) } == 0 || owner != pid {
        return Err("A janela vinculada à conta não está disponível.".into());
    }
    if unsafe { IsIconic(hwnd) } != 0 || is_hung(window) {
        return Err("Janela minimizada ou sem resposta.".into());
    }
    let previous = unsafe { GetForegroundWindow() };
    let mut cursor = POINT { x: 0, y: 0 };
    let has_cursor = unsafe { GetCursorPos(&mut cursor) } != 0;
    if settings.afk_click && !has_cursor {
        return Err("Cursor indisponível.".into());
    }
    if unsafe {
        [
            VK_CONTROL,
            VK_MENU,
            VK_SHIFT,
            VK_LWIN,
            VK_RWIN,
            VK_LBUTTON,
            VK_RBUTTON,
            VK_MBUTTON,
            VK_SPACE,
            b'W' as u16,
            b'A' as u16,
            b'S' as u16,
            b'D' as u16,
        ]
        .iter()
        .any(|key| GetAsyncKeyState(*key as i32) < 0)
    } {
        return Err("Entrada do usuário em andamento.".into());
    }
    focus(window)?;
    let mut moved = None;
    let result = (|| {
        let input = if settings.afk_click {
            let mut rect: RECT = unsafe { zeroed() };
            if unsafe { GetClientRect(hwnd, &mut rect) } == 0 || rect.right <= 0 || rect.bottom <= 0
            {
                return Err("Área de clique indisponível.".into());
            }
            let mut point = click_point(
                rect.right,
                rect.bottom,
                x.unwrap_or(settings.click_x),
                y.unwrap_or(settings.click_y),
            );
            if unsafe { ClientToScreen(hwnd, &mut point) } == 0
                || unsafe { GetAncestor(WindowFromPoint(point), GA_ROOT) } != hwnd
                || unsafe { SetCursorPos(point.x, point.y) } == 0
            {
                return Err("O ponto de clique está coberto ou fora do jogo.".into());
            }
            moved = Some(point);
            afk_click_inputs()
        } else {
            afk_key_inputs(&settings.afk_key)
        };
        if unsafe { GetForegroundWindow() } != hwnd {
            return Err("A janela perdeu o foco.".into());
        }
        let sent = unsafe { SendInput(2, input.as_ptr(), size_of::<INPUT>() as i32) };
        if sent == 1 {
            unsafe {
                SendInput(1, &input[1], size_of::<INPUT>() as i32);
            }
        }
        if sent == 2 {
            Ok(())
        } else {
            Err("O Windows recusou a entrada.".into())
        }
    })();
    unsafe {
        if let Some(point) = moved {
            let mut current = POINT { x: 0, y: 0 };
            if GetCursorPos(&mut current) != 0 && current.x == point.x && current.y == point.y {
                SetCursorPos(cursor.x, cursor.y);
            }
        }
        if previous != hwnd && !previous.is_null() && GetForegroundWindow() == hwnd {
            SetForegroundWindow(previous);
        }
    }
    result
}

const CAPTURE_OUTPUT_LIMIT: u64 = 1024 * 1024;

pub fn capture_isolated(pid: u32, window: Handle) -> Result<String> {
    let executable =
        std::env::current_exe().map_err(|_| "IdleStrap não encontrou o executável da captura.")?;
    let mut command = Command::new(executable);
    command.args(["--capture-window", &pid.to_string(), &window.to_string()]);
    let bytes = run_capture_worker(command, Duration::from_secs(3))?;
    serde_json::from_slice::<Result<String>>(&bytes)
        .map_err(|_| "A captura retornou dados inválidos.")?
}

fn run_capture_worker(mut command: Command, timeout: Duration) -> Result<Vec<u8>> {
    let mut child = command
        .creation_flags(0x08000000)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "Não foi possível iniciar a captura.")?;
    let output = child
        .stdout
        .take()
        .expect("capture worker has piped stdout");
    let reader = std::thread::Builder::new().spawn(move || {
        let mut bytes = Vec::new();
        output
            .take(CAPTURE_OUTPUT_LIMIT + 1)
            .read_to_end(&mut bytes)?;
        Ok::<_, std::io::Error>(bytes)
    });
    let Ok(reader) = reader else {
        let _ = child.kill();
        let _ = child.wait();
        return Err("Não foi possível ler a saída da captura.".into());
    };
    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => break Ok(()),
            Ok(Some(_)) => break Err("A captura foi encerrada pelo Windows."),
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(20)),
            Ok(None) => break Err("A janela excedeu o tempo de captura."),
            Err(_) => break Err("Não foi possível consultar a captura."),
        }
    };
    if status.is_err() {
        let _ = child.kill();
        let _ = child.wait();
    }
    let bytes = reader.join();
    status?;
    let bytes = bytes
        .ok()
        .and_then(|result| result.ok())
        .ok_or("Não foi possível ler a saída da captura.")?;
    if bytes.len() as u64 > CAPTURE_OUTPUT_LIMIT {
        return Err("A prévia excedeu o tamanho máximo.".into());
    }
    Ok(bytes)
}

pub fn capture_worker(pid: Option<u32>, window: Option<Handle>) {
    let frame = match (pid, window) {
        (Some(pid), Some(window)) if is_roblox_window(pid, window) => capture(window),
        _ => Err("A janela do Roblox não está mais disponível.".into()),
    };
    let mut stdout = std::io::stdout().lock();
    if serde_json::to_writer(&mut stdout, &frame).is_ok() {
        let _ = stdout.flush();
    }
}

pub fn is_roblox_window(pid: u32, window: Handle) -> bool {
    let mut owner = 0;
    if unsafe { GetWindowThreadProcessId(window as HWND, &mut owner) } == 0 || owner != pid {
        return false;
    }
    let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if process.is_null() {
        return false;
    }
    let mut path = vec![0u16; 32768];
    let mut size = path.len() as u32;
    let found = unsafe { QueryFullProcessImageNameW(process, 0, path.as_mut_ptr(), &mut size) };
    unsafe {
        CloseHandle(process);
    }
    if found == 0 {
        return false;
    }
    let path = String::from_utf16_lossy(&path[..size as usize]);
    Path::new(&path)
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.eq_ignore_ascii_case("RobloxPlayerBeta.exe"))
}

fn capture(window: Handle) -> Result<String> {
    let hwnd = window as HWND;
    if is_hung(window) || unsafe { IsIconic(hwnd) } != 0 {
        return Err("A janela está minimizada ou sem resposta.".into());
    }
    let mut rect: RECT = unsafe { zeroed() };
    if unsafe { GetClientRect(hwnd, &mut rect) } == 0
        || !(1..=4096).contains(&rect.right)
        || !(1..=4096).contains(&rect.bottom)
    {
        return Err("Tamanho da janela indisponível.".into());
    }
    let (width, height) = (rect.right, rect.bottom);
    let bytes = unsafe {
        let screen = GetDC(hwnd);
        if screen.is_null() {
            return Err("O Windows recusou a captura.".into());
        }
        let dc = CreateCompatibleDC(screen);
        let mut info: BITMAPINFO = zeroed();
        info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        info.bmiHeader.biWidth = width;
        info.bmiHeader.biHeight = -height;
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        let mut bits: *mut c_void = null_mut();
        let bitmap = CreateDIBSection(screen, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        let mut bytes = Vec::new();
        if !dc.is_null() && !bitmap.is_null() && !bits.is_null() {
            let old = SelectObject(dc, bitmap);
            if !old.is_null() {
                let length = width as usize * height as usize * 4;
                for attempt in 0..3 {
                    std::ptr::write_bytes(bits.cast::<u8>(), 0, length);
                    let drawn = if attempt < 2 {
                        PrintWindow(hwnd, dc, [3, 1][attempt]) != 0
                    } else {
                        SendMessageTimeoutW(
                            hwnd,
                            WM_PRINTCLIENT,
                            dc as usize,
                            (PRF_CLIENT | PRF_ERASEBKGND) as isize,
                            SMTO_ABORTIFHUNG | SMTO_BLOCK,
                            250,
                            null_mut(),
                        ) != 0
                    };
                    if drawn {
                        let frame = std::slice::from_raw_parts(bits.cast::<u8>(), length);
                        if frame.chunks_exact(4).any(|pixel| pixel[..3] != [0, 0, 0]) {
                            bytes = frame.to_vec();
                            break;
                        }
                    }
                }
            }
            if !old.is_null() {
                SelectObject(dc, old);
            }
        }
        if !bitmap.is_null() {
            DeleteObject(bitmap);
        }
        if !dc.is_null() {
            DeleteDC(dc);
        }
        ReleaseDC(hwnd, screen);
        bytes
    };
    if bytes.is_empty() || bytes.chunks_exact(4).all(|pixel| pixel[..3] == [0, 0, 0]) {
        return Err("O Roblox não entregou imagem desta janela. Tente no modo janela.".into());
    }
    let rgb: Vec<_> = bytes
        .chunks_exact(4)
        .flat_map(|pixel| [pixel[2], pixel[1], pixel[0]])
        .collect();
    let image =
        image::RgbImage::from_raw(width as u32, height as u32, rgb).ok_or("Imagem inválida.")?;
    let scaled = image::DynamicImage::ImageRgb8(image)
        .thumbnail(720, 480)
        .to_rgb8();
    let mut jpeg = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 65)
        .encode_image(&scaled)
        .map_err(|_| "Falha ao codificar a prévia.")?;
    Ok(format!("data:image/jpeg;base64,{}", STANDARD.encode(jpeg)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capture_worker_timeout_releases_the_pipe_for_the_next_capture() {
        let mut command = Command::new(std::env::current_exe().unwrap());
        command
            .args(["--exact", "native::tests::capture_worker_wait_fixture"])
            .env("IDLESTRAP_TEST_CAPTURE_WAIT", "1");
        assert!(run_capture_worker(command, Duration::from_millis(250))
            .unwrap_err()
            .contains("tempo"));

        let mut command = Command::new(std::env::current_exe().unwrap());
        command.args(["--exact", "native::tests::capture_worker_wait_fixture"]);
        assert!(!run_capture_worker(command, Duration::from_secs(3))
            .unwrap()
            .is_empty());
    }

    #[test]
    fn capture_worker_wait_fixture() {
        if std::env::var_os("IDLESTRAP_TEST_CAPTURE_WAIT").is_some() {
            std::thread::sleep(Duration::from_secs(10));
        }
    }

    #[test]
    fn named_object_single_instance_has_scoped_lifetime() {
        let name = format!("Local\\IdleStrap.Test.{}", std::process::id());
        let first = NamedObjects::acquire(&[&name], true).unwrap();
        assert!(NamedObjects::acquire(&[&name], true).is_err());
        drop(first);
        assert!(NamedObjects::acquire(&[&name], true).is_ok());
    }

    #[test]
    fn multi_client_handles_keep_the_compatibility_pair_alive() {
        let prefix = format!("Local\\IdleStrap.Test.Sync.{}", std::process::id());
        let mutex = format!("{prefix}.Mutex");
        let compatibility = format!("{prefix}.Compatibility");
        let owner = NamedObjects::roblox(&mutex, &compatibility).unwrap();
        assert!(NamedObjects::acquire(&[&compatibility], true).is_err());
        let restored = NamedObjects::roblox(&mutex, &compatibility).unwrap();
        drop(owner);
        assert!(NamedObjects::acquire(&[&compatibility], true).is_err());
        drop(restored);
        assert!(NamedObjects::acquire(&[&compatibility], true).is_ok());
    }

    #[test]
    fn no_window_grid_has_no_side_effects() {
        assert!(grid(&[], &[]).is_err());
    }

    #[test]
    #[ignore = "requires an interactive Windows desktop"]
    fn captures_pixels_from_a_native_test_window() {
        unsafe extern "system" fn paint(
            window: HWND,
            message: u32,
            wparam: usize,
            lparam: isize,
        ) -> isize {
            if message == WM_PAINT {
                let mut paint: PAINTSTRUCT = zeroed();
                let dc = BeginPaint(window, &mut paint);
                FillRect(dc, &paint.rcPaint, GetStockObject(WHITE_BRUSH).cast());
                EndPaint(window, &paint);
                return 0;
            }
            if matches!(message, WM_PRINT | WM_PRINTCLIENT) {
                let mut rect: RECT = zeroed();
                GetClientRect(window, &mut rect);
                FillRect(wparam as HDC, &rect, GetStockObject(WHITE_BRUSH).cast());
                return 0;
            }
            DefWindowProcW(window, message, wparam, lparam)
        }
        let class = wide("IdleStrap.NativePreviewTest");
        let caption = wide("IdleStrap preview test");
        let hwnd = unsafe {
            #[link(name = "kernel32")]
            extern "system" {
                fn GetModuleHandleW(name: *const u16) -> windows_sys::Win32::Foundation::HINSTANCE;
            }
            let instance = GetModuleHandleW(null());
            let mut definition: WNDCLASSW = zeroed();
            definition.lpszClassName = class.as_ptr();
            definition.lpfnWndProc = Some(paint);
            definition.hInstance = instance;
            assert_ne!(RegisterClassW(&definition), 0);
            CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                class.as_ptr(),
                caption.as_ptr(),
                WS_POPUP | WS_VISIBLE,
                35,
                35,
                180,
                100,
                null_mut(),
                null_mut(),
                instance,
                null(),
            )
        };
        assert!(!hwnd.is_null());
        unsafe {
            UpdateWindow(hwnd);
        }
        let result = (|| {
            assert!(windows().iter().any(|(_, handle)| *handle == hwnd as usize));
            let frame = capture(hwnd as usize)?;
            assert!(frame.starts_with("data:image/jpeg;base64,/9j/"));
            Ok::<_, String>(())
        })();
        unsafe {
            DestroyWindow(hwnd);
        }
        result.unwrap();
    }
}
#[test]
fn afk_coordinates_stay_inside_the_window_and_reject_missing_targets() {
    let bottom = click_point(320, 240, 1000, 1000);
    assert_eq!((bottom.x, bottom.y), (319, 239));
    let center = click_point(321, 241, 500, 500);
    assert_eq!((center.x, center.y), (160, 120));
    assert!(anti_afk(std::process::id(), 0, &Settings::default(), None, None).is_err());
}

#[test]
fn afk_input_pairs_press_and_release_the_same_key_or_button() {
    let keyboard = afk_key_inputs("Shift");
    let mouse = afk_click_inputs();
    assert!(keyboard.iter().all(|input| input.r#type == INPUT_KEYBOARD));
    assert!(mouse.iter().all(|input| input.r#type == INPUT_MOUSE));
    unsafe {
        assert_eq!(keyboard[0].Anonymous.ki.wVk, VK_SHIFT);
        assert_eq!(keyboard[0].Anonymous.ki.dwFlags, 0);
        assert_eq!(keyboard[1].Anonymous.ki.wVk, VK_SHIFT);
        assert_eq!(keyboard[1].Anonymous.ki.dwFlags, KEYEVENTF_KEYUP);
        assert_eq!(mouse[0].Anonymous.mi.dwFlags, MOUSEEVENTF_LEFTDOWN);
        assert_eq!(mouse[1].Anonymous.mi.dwFlags, MOUSEEVENTF_LEFTUP);
    }
}
