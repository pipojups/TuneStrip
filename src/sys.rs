//! Мелочи Windows: пути, процессы, реестр, ярлыки.
use std::path::{Path, PathBuf};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::LibraryLoader::*;
use windows::Win32::System::Registry::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub fn env_dir(name: &str) -> PathBuf {
    PathBuf::from(std::env::var(name).unwrap_or_default())
}

pub fn install_dir() -> PathBuf {
    env_dir("LOCALAPPDATA").join("Programs").join("TuneStrip")
}

pub fn installed_exe() -> PathBuf {
    install_dir().join("TuneStrip.exe")
}

/// Программа раньше называлась SpotifyBar.
pub fn old_exe() -> PathBuf {
    env_dir("LOCALAPPDATA").join("Programs").join("SpotifyBar").join("SpotifyBar.exe")
}

pub fn spotify_exe() -> PathBuf {
    env_dir("APPDATA").join("Spotify").join("Spotify.exe")
}

pub fn same_file(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

pub fn open(target: &str, args: &str) {
    unsafe {
        ShellExecuteW(None, w!("open"), &HSTRING::from(target), &HSTRING::from(args), None, SW_SHOWNORMAL);
    }
}

pub fn open_spotify() {
    let exe = spotify_exe();
    if exe.exists() {
        open(&exe.to_string_lossy(), "");
    } else {
        open("spotify:", "");
    }
}

pub fn run_self(args: &str) {
    if let Ok(exe) = std::env::current_exe() {
        open(&exe.to_string_lossy(), args);
    }
}

pub fn scale() -> f32 {
    unsafe {
        let dc = GetDC(None);
        let dpi = GetDeviceCaps(dc, LOGPIXELSX);
        ReleaseDC(None, dc);
        (dpi as f32 / 96.0).max(1.0)
    }
}

pub fn xy(lp: LPARAM) -> (i32, i32) {
    (lp.0 as i16 as i32, (lp.0 >> 16) as i16 as i32)
}

pub fn cursor() -> (i32, i32) {
    let mut p = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut p);
    }
    (p.x, p.y)
}

pub fn shift_down() -> bool {
    unsafe { GetKeyState(VK_SHIFT.0 as i32) < 0 }
}

/// Тёмные системные меню.
pub fn dark_menus() {
    unsafe {
        if let Ok(lib) = LoadLibraryW(w!("uxtheme.dll")) {
            if let Some(f) = GetProcAddress(lib, PCSTR(135 as *const u8)) {
                let f: extern "system" fn(i32) -> i32 = std::mem::transmute(f);
                f(2);
            }
            if let Some(f) = GetProcAddress(lib, PCSTR(136 as *const u8)) {
                let f: extern "system" fn() = std::mem::transmute(f);
                f();
            }
        }
    }
}

pub fn process_path(pid: u32) -> String {
    unsafe {
        let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return String::new() };
        let mut buf = [0u16; 520];
        let mut n = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut n);
        let _ = CloseHandle(h);
        if ok.is_ok() {
            String::from_utf16_lossy(&buf[..n as usize])
        } else {
            String::new()
        }
    }
}

/// Закрывает запущенную из папки установки полоску.
pub fn stop_bar() {
    let targets = [installed_exe(), old_exe()].map(|p| p.to_string_lossy().to_lowercase());
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return };
        let mut e = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(snap, &mut e).is_ok();
        while more {
            let pid = e.th32ProcessID;
            if pid != GetCurrentProcessId() && targets.contains(&process_path(pid).to_lowercase()) {
                if let Ok(h) = OpenProcess(PROCESS_TERMINATE | PROCESS_SYNCHRONIZE, false, pid) {
                    let _ = TerminateProcess(h, 0);
                    WaitForSingleObject(h, 3000);
                    let _ = CloseHandle(h);
                }
            }
            more = Process32NextW(snap, &mut e).is_ok();
        }
        let _ = CloseHandle(snap);
    }
}

// ---------- реестр ----------
const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const APP: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\TuneStrip";
const OLD_APP: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\SpotifyBar";

fn reg_text(key: &str, name: &str, value: &str) -> bool {
    let data = HSTRING::from(value);
    unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            &HSTRING::from(key),
            &HSTRING::from(name),
            REG_SZ.0,
            Some(data.as_ptr() as *const _),
            (data.len() as u32 + 1) * 2,
        )
        .is_ok()
    }
}

pub fn apply_autostart(on: bool) {
    if on {
        reg_text(RUN, "TuneStrip", &format!("\"{}\" --autostart", installed_exe().display()));
    } else {
        unsafe {
            let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(RUN), w!("TuneStrip"));
        }
    }
}

pub fn register_app() -> bool {
    let exe = installed_exe().display().to_string();
    let size = std::fs::metadata(installed_exe()).map_or(0, |m| m.len() / 1024) as u32;
    unsafe {
        for (name, value) in [("EstimatedSize", size), ("NoModify", 1), ("NoRepair", 1)] {
            let _ = RegSetKeyValueW(
                HKEY_CURRENT_USER,
                &HSTRING::from(APP),
                &HSTRING::from(name),
                REG_DWORD.0,
                Some(&value as *const u32 as *const _),
                4,
            );
        }
    }
    reg_text(APP, "DisplayName", "TuneStrip")
        && reg_text(APP, "DisplayVersion", env!("CARGO_PKG_VERSION"))
        && reg_text(APP, "Publisher", "pipojups")
        && reg_text(APP, "DisplayIcon", &exe)
        && reg_text(APP, "InstallLocation", &install_dir().display().to_string())
        && reg_text(APP, "UninstallString", &format!("\"{exe}\" --uninstall"))
}

pub fn unregister_app() {
    unsafe {
        let _ = RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(APP));
    }
}

/// Убирает следы SpotifyBar: ярлыки, автозапуск, запись в списке программ и сам exe.
pub fn remove_old() {
    unsafe {
        let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(RUN), w!("spotify_bar"));
        let _ = RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(OLD_APP));
    }
    for p in shortcut_paths().into_iter().flatten() {
        let _ = std::fs::remove_file(p.with_file_name("SpotifyBar.lnk"));
    }
    let _ = std::fs::remove_file(old_exe());
    if let Some(dir) = old_exe().parent() {
        let _ = std::fs::remove_dir(dir); // удалится, только если пустая
    }
}

// ---------- ярлыки ----------
fn known(id: &GUID) -> Option<PathBuf> {
    unsafe {
        let p = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as *const _));
        s.map(PathBuf::from)
    }
}

pub fn shortcut_paths() -> [Option<PathBuf>; 2] {
    [&FOLDERID_Programs, &FOLDERID_Desktop].map(|id| known(id).map(|d| d.join("TuneStrip.lnk")))
}

/// Ярлык с таким именем в меню «Пуск» или на панели задач.
pub fn find_shortcut(name: &str) -> Option<PathBuf> {
    let file = format!("{name}.lnk");
    let start = known(&FOLDERID_Programs)?;
    let pinned = env_dir("APPDATA").join(r"Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar");
    let mut dirs = vec![pinned, start.clone()];
    dirs.extend(std::fs::read_dir(start).ok()?.flatten().map(|e| e.path()).filter(|p| p.is_dir()));
    dirs.into_iter().map(|d| d.join(&file)).find(|p| p.exists())
}

pub fn make_shortcut(at: &Path) -> Result<()> {
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        link.SetPath(&HSTRING::from(installed_exe().as_os_str()))?;
        link.SetWorkingDirectory(&HSTRING::from(install_dir().as_os_str()))?;
        link.SetDescription(w!("TuneStrip"))?;
        let file: IPersistFile = link.cast()?;
        file.Save(&HSTRING::from(at.as_os_str()), true)
    }
}
