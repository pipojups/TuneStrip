//! Установка, починка и удаление. Всё в одном exe.
use crate::config::{self, t};
use crate::gfx::*;
use crate::link::download;
use crate::media::NAMES;
use crate::sys;
use crate::ui::{self, Action, Mouse, View, ACCENT};
use sha2::{Digest, Sha256};
use std::fs;
use std::io::Write;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};

const EXTENSION: &str = include_str!("../assets/spotifybar.js");
const LICENSES: &str = concat!(include_str!("../LICENSE"), "\n\n", include_str!("../THIRD_PARTY_LICENSES.txt"));
const NO_WINDOW: u32 = 0x0800_0000;

#[derive(Clone, Copy, PartialEq)]
pub enum Mode {
    Install,
    Repair,
    Uninstall,
}

#[derive(Clone, PartialEq)]
enum Phase {
    Ready,
    Working,
    Done,
    Failed(String),
}

struct Shared {
    phase: Phase,
    step: String,
    progress: f32,
}

type Res<T> = Result<T, String>;

struct Job {
    shared: Arc<Mutex<Shared>>,
    log: fs::File,
}

fn log_path() -> PathBuf {
    std::env::temp_dir().join("TuneStrip_setup.log")
}

fn spice() -> PathBuf {
    sys::env_dir("LOCALAPPDATA").join("spicetify").join("spicetify.exe")
}

/// Расширение на месте внутри самого Spotify, а не только в папке Spicetify?
pub fn connected() -> bool {
    let xpui = sys::env_dir("APPDATA").join(r"Spotify\Apps\xpui");
    let page = fs::read_to_string(xpui.join("index.html")).unwrap_or_default();
    let file = fs::read_to_string(xpui.join(r"extensions\spotifybar.js")).unwrap_or_default();
    page.contains("extensions/spotifybar.js") && code(&file) == code(EXTENSION)
}

/// Расширение без первой строки с пояснением: из-за неё Spotify переделывать не нужно.
fn code(s: &str) -> &str {
    s.trim().split_once('\n').map_or("", |x| x.1.trim())
}

impl Job {
    fn step(&mut self, progress: f32, text: &str) {
        let _ = writeln!(self.log, "== {text}");
        let mut s = self.shared.lock().unwrap();
        s.progress = progress;
        s.step = text.into();
    }

    /// Запускает программу без окна; вывод уходит в журнал.
    fn run(&mut self, exe: &Path, args: &[&str]) -> Res<(bool, String)> {
        let _ = writeln!(self.log, "> {} {}", exe.display(), args.join(" "));
        let out_path = std::env::temp_dir().join("TuneStrip_cmd.log");
        let out = fs::File::create(&out_path).map_err(|e| e.to_string())?;
        let err = out.try_clone().map_err(|e| e.to_string())?;
        let mut child = Command::new(exe)
            .args(args)
            .stdin(Stdio::null())
            .stdout(out)
            .stderr(err)
            .creation_flags(NO_WINDOW)
            .spawn()
            .map_err(|e| format!("{}: {e}", exe.display()))?;
        let start = Instant::now();
        let ok = loop {
            if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
                break status.success();
            }
            if start.elapsed() > Duration::from_secs(240) {
                let _ = child.kill();
                let _ = writeln!(self.log, "timeout");
                break false;
            }
            std::thread::sleep(Duration::from_millis(100));
        };
        let text = String::from_utf8_lossy(&fs::read(&out_path).unwrap_or_default()).into_owned();
        let _ = fs::remove_file(&out_path);
        let _ = writeln!(self.log, "{text}\n[ok: {ok}]");
        Ok((ok, text))
    }

    fn powershell(&mut self, script: &str) -> Res<(bool, String)> {
        let exe = sys::env_dir("SystemRoot").join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
        self.run(&exe, &["-NoProfile", "-NonInteractive", "-Command", script])
    }

    /// Останавливает прошлую полоску, в том числе старую на Python.
    fn stop_old(&mut self) {
        sys::stop_bar();
        let _ = self.powershell(
            "Get-CimInstance Win32_Process | Where-Object { $_.Name -like 'py*' -and $_.CommandLine -like '*spotify_bar*.pyw*' } \
             | ForEach-Object { Stop-Process -Id $_.ProcessId -Force }",
        );
    }

    fn spotify(&mut self) -> Res<()> {
        let prefs = sys::env_dir("APPDATA").join("Spotify").join("prefs");
        if sys::spotify_exe().exists() && prefs.exists() {
            return Ok(());
        }
        if !sys::spotify_exe().exists() {
            let packages = sys::env_dir("LOCALAPPDATA").join("Packages").join("SpotifyAB.SpotifyMusic_zpdnekdrzrea0");
            if packages.exists() {
                return Err(t(
                    "Spotify from Microsoft Store is not supported. Uninstall it in Windows Settings, then press Retry: the regular Spotify will be installed.",
                    "Spotify из Microsoft Store не подходит. Удали его в «Параметрах» Windows и нажми «Повторить»: поставится обычный Spotify.",
                )
                .into());
            }
            self.step(0.10, t("Downloading Spotify…", "Скачиваю Spotify…"));
            let file = std::env::temp_dir().join("SpotifySetup.exe");
            let path = file.to_string_lossy().into_owned();
            download("https://download.scdn.co/SpotifySetup.exe", &path).map_err(|e| net("Spotify", &e.to_string()))?;
            let check = format!(
                "$s = Get-AuthenticodeSignature -LiteralPath '{}'; if ($s.Status -ne 'Valid' -or $s.SignerCertificate.Subject -notmatch 'O=Spotify') {{ exit 1 }}",
                path.replace('\'', "''")
            );
            if !self.powershell(&check)?.0 {
                return Err(t("The Spotify installer has a wrong signature.", "У установщика Spotify неверная подпись.").into());
            }
            self.step(0.15, t("Installing Spotify…", "Устанавливаю Spotify…"));
            Command::new(&file).spawn().map_err(|e| e.to_string())?;
        } else {
            sys::open_spotify();
        }
        self.step(0.20, t("Waiting for Spotify. Log in if it asks", "Жду Spotify. Если попросит, войди в аккаунт"));
        let start = Instant::now();
        while !(sys::spotify_exe().exists() && prefs.exists()) {
            if start.elapsed() > Duration::from_secs(600) {
                return Err(t("Spotify did not start. Open it once and press Retry.", "Spotify так и не запустился. Открой его один раз и нажми «Повторить».").into());
            }
            std::thread::sleep(Duration::from_secs(1));
        }
        std::thread::sleep(Duration::from_secs(5));
        Ok(())
    }

    fn get_spicetify(&mut self) -> Res<()> {
        self.step(0.35, t("Downloading Spicetify…", "Скачиваю Spicetify…"));
        let tmp = std::env::temp_dir().join("TuneStrip_spicetify");
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).map_err(|e| e.to_string())?;
        let json = tmp.join("latest.json");
        let api = "https://api.github.com/repos/spicetify/cli/releases/latest";
        download(api, &json.to_string_lossy()).map_err(|e| net("Spicetify", &e.to_string()))?;
        let data: serde_json::Value =
            serde_json::from_slice(&fs::read(&json).map_err(|e| e.to_string())?).map_err(|e| net("Spicetify", &e.to_string()))?;
        let arch = if std::env::var("PROCESSOR_ARCHITEW6432").or(std::env::var("PROCESSOR_ARCHITECTURE")).as_deref() == Ok("ARM64") {
            "windows-arm64.zip"
        } else {
            "windows-x64.zip"
        };
        let asset = data["assets"]
            .as_array()
            .and_then(|a| a.iter().find(|a| a["name"].as_str().map_or(false, |n| n.ends_with(arch))))
            .ok_or_else(|| net("Spicetify", "no release file"))?;
        let url = asset["browser_download_url"].as_str().unwrap_or("");
        if !url.starts_with("https://github.com/spicetify/cli/") {
            return Err(net("Spicetify", "unexpected address"));
        }
        let zip = tmp.join("spicetify.zip");
        download(url, &zip.to_string_lossy()).map_err(|e| net("Spicetify", &e.to_string()))?;
        let hash: String =
            Sha256::digest(fs::read(&zip).map_err(|e| e.to_string())?).iter().map(|b| format!("{b:02x}")).collect();
        if asset["digest"].as_str() != Some(&format!("sha256:{hash}")) {
            return Err(t("Spicetify was downloaded with errors. Press Retry.", "Spicetify скачался с ошибкой. Нажми «Повторить».").into());
        }
        let dir = spice().parent().unwrap().to_path_buf();
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let tar = sys::env_dir("SystemRoot").join(r"System32\tar.exe");
        let (ok, _) = self.run(&tar, &["-xf", &zip.to_string_lossy(), "-C", &dir.to_string_lossy()])?;
        let _ = fs::remove_dir_all(&tmp);
        if !ok || !spice().exists() {
            return Err(t(
                "Could not unpack Spicetify. The antivirus may have blocked it.",
                "Не получилось распаковать Spicetify. Возможно, его заблокировал антивирус.",
            )
            .into());
        }
        Ok(())
    }

    fn apply(&mut self, tries: &[&[&str]]) -> Res<bool> {
        for args in tries {
            if self.run(&spice(), args)?.0 && connected() {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn connect(&mut self) -> Res<()> {
        let fresh = !spice().exists();
        if fresh {
            self.get_spicetify()?;
        }
        self.step(0.60, t("Connecting to Spotify… It may restart", "Подключаю к Spotify… Он может перезапуститься"));
        let dir = sys::env_dir("APPDATA").join("spicetify").join("Extensions");
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        fs::write(dir.join("spotifybar.js"), EXTENSION).map_err(|e| e.to_string())?;
        let (_, list) = self.run(&spice(), &["config", "extensions"])?;
        if !list.contains("spotifybar.js") {
            self.run(&spice(), &["config", "extensions", "spotifybar.js"])?;
        }
        if self.apply(&[&["apply"], &["backup", "apply"], &["restore", "backup", "apply"]])? {
            return Ok(());
        }
        // Spotify мог обновиться, а Spicetify отстать
        if !fresh {
            self.get_spicetify()?;
            self.step(0.75, t("Trying again with new Spicetify…", "Пробую ещё раз с новым Spicetify…"));
            if self.apply(&[&["restore", "backup", "apply"], &["backup", "apply"]])? {
                return Ok(());
            }
        }
        Err(t(
            "Could not connect to Spotify. If Spotify has just updated, Spicetify may not support it yet: try again in a few days.",
            "Не получилось подключиться к Spotify. Если Spotify только что обновился, Spicetify мог ещё не успеть: попробуй через пару дней.",
        )
        .into())
    }

    fn files(&mut self, desktop: bool) -> Res<()> {
        self.step(0.88, t("Installing TuneStrip…", "Устанавливаю TuneStrip…"));
        let me = std::env::current_exe().map_err(|e| e.to_string())?;
        let exe = sys::installed_exe();
        if !sys::same_file(&me, &exe) {
            fs::create_dir_all(sys::install_dir()).map_err(|e| e.to_string())?;
            let mut result = fs::copy(&me, &exe);
            for _ in 0..10 {
                if result.is_ok() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(300)); // старый exe ещё закрывается
                result = fs::copy(&me, &exe);
            }
            result.map_err(|e| e.to_string())?;
        }
        let [menu, desk] = sys::shortcut_paths();
        if let Some(p) = menu {
            sys::make_shortcut(&p).map_err(|e| e.to_string())?;
        }
        if let (Some(p), true) = (desk, desktop) {
            sys::make_shortcut(&p).map_err(|e| e.to_string())?;
        }
        let _ = fs::write(sys::install_dir().join("LICENSES.txt"), LICENSES);
        config::save(); // настройки SpotifyBar переезжают в новый файл
        sys::register_app();
        sys::remove_old();
        sys::apply_autostart(config::flag("autostart", true));
        // старая версия на Python больше не нужна
        let old = sys::env_dir("LOCALAPPDATA").join("SpotifyBar");
        let _ = fs::remove_file(old.join("spotify_bar.pyw"));
        let _ = fs::remove_dir(old); // удалится, только если пустая
        Ok(())
    }

    fn work(&mut self, mode: Mode, desktop: bool) -> Res<()> {
        if mode == Mode::Uninstall {
            self.step(0.2, t("Disconnecting from Spotify…", "Отключаю от Spotify…"));
            self.stop_old();
            let ours = sys::env_dir("APPDATA").join(r"spicetify\Extensions\spotifybar.js").exists();
            if spice().exists() && (ours || connected()) {
                self.run(&spice(), &["config", "extensions", "spotifybar.js-"])?;
                self.run(&spice(), &["apply"])?;
            }
            for file in [r"spicetify\Extensions\spotifybar.js", r"Spotify\Apps\xpui\extensions\spotifybar.js"] {
                let _ = fs::remove_file(sys::env_dir("APPDATA").join(file));
            }
            self.step(0.8, t("Removing files…", "Удаляю файлы…"));
            for p in sys::shortcut_paths().into_iter().flatten() {
                let _ = fs::remove_file(p);
            }
            sys::apply_autostart(false);
            sys::unregister_app();
            sys::remove_old();
            return Ok(());
        }
        self.step(0.04, t("Getting ready…", "Готовлюсь…"));
        self.stop_old();
        // YouTube Music и SoundCloud работают через саму Windows, для них ставить нечего
        // и уже подключённый Spotify при обновлении не трогаем
        if mode == Mode::Repair || (config::services()[0] && !connected()) {
            self.spotify()?;
            self.connect()?;
        }
        if mode == Mode::Install {
            self.files(desktop)?;
        }
        self.step(0.97, t("Starting…", "Запускаю…"));
        sys::open(&sys::installed_exe().to_string_lossy(), "");
        std::thread::sleep(Duration::from_millis(800));
        Ok(())
    }
}

fn net(what: &str, detail: &str) -> String {
    format!(
        "{} {what}. {} ({detail})",
        t("Could not download", "Не получилось скачать"),
        t("Check the internet and press Retry.", "Проверь интернет и нажми «Повторить».")
    )
}

pub struct Setup {
    mode: Mode,
    shared: Arc<Mutex<Shared>>,
    desktop: bool,
    shown: f32,
    time: f32,
}

const W: f32 = 440.0;
const H: f32 = 440.0;

impl Setup {
    pub fn new(mode: Mode) -> Setup {
        let shared = Shared { phase: Phase::Ready, step: String::new(), progress: 0.0 };
        let s = Setup { mode, shared: Arc::new(Mutex::new(shared)), desktop: true, shown: 0.0, time: 0.0 };
        if mode == Mode::Repair {
            s.start();
        }
        s
    }

    fn start(&self) {
        {
            let mut s = self.shared.lock().unwrap();
            s.phase = Phase::Working;
            s.progress = 0.0;
        }
        let (shared, mode, desktop) = (self.shared.clone(), self.mode, self.desktop);
        std::thread::spawn(move || {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            }
            let result = fs::File::create(log_path())
                .map_err(|e| e.to_string())
                .and_then(|log| Job { shared: shared.clone(), log }.work(mode, desktop));
            let mut s = shared.lock().unwrap();
            s.phase = match result {
                Ok(()) => Phase::Done,
                Err(e) => Phase::Failed(e),
            };
            s.progress = 1.0;
        });
    }

    fn main_button(&self) -> R {
        r(110.0, H - 84.0, W - 220.0, 44.0)
    }
    fn close(&self) -> R {
        r(W - 44.0, 18.0, 26.0, 26.0)
    }
    fn service(&self, i: usize) -> R {
        r(48.0 + 117.0 * i as f32, 202.0, 110.0, 36.0)
    }
    fn check(&self) -> R {
        r(120.0, H - 126.0, 200.0, 26.0)
    }
}

/// Простой перенос по словам.
fn wrap(p: &Painter, text: &str, width: f32, size: f32) -> Vec<String> {
    let mut lines = vec![String::new()];
    for word in text.split_whitespace() {
        let last = lines.last_mut().unwrap();
        let next = if last.is_empty() { word.to_string() } else { format!("{last} {word}") };
        if p.measure(&next, size, false) > width && !last.is_empty() {
            lines.push(word.into());
        } else {
            *last = next;
        }
    }
    lines
}

impl View for Setup {
    fn size(&self) -> (f32, f32) {
        (W, H)
    }

    fn paint(&mut self, p: &Painter, m: &Mouse) {
        self.time += 0.016;
        let (phase, step, progress) = {
            let s = self.shared.lock().unwrap();
            (s.phase.clone(), s.step.clone(), s.progress)
        };
        self.shown += (progress - self.shown) * 0.08;
        let white = Rgba::WHITE;
        let working = phase == Phase::Working;
        if !working {
            ui::close_button(p, self.close(), m);
        }
        let float = if working { (self.time * 3.0).sin() * 3.0 } else { 0.0 };
        for i in 0..8 {
            let d = 24.0 - i as f32 * 3.0;
            p.rrect(r(W / 2.0 - 34.0, 40.0 + float, 68.0, 68.0).inset(-d), 19.0 + d, Rgba::hex(ACCENT).a(0.022));
        }
        ui::logo(p, r(W / 2.0 - 34.0, 40.0 + float, 68.0, 68.0));

        let removing = self.mode == Mode::Uninstall;
        let title = match &phase {
            Phase::Ready if removing => t("Remove TuneStrip?", "Удалить TuneStrip?"),
            Phase::Ready => "TuneStrip",
            Phase::Working if removing => t("Removing", "Удаляю"),
            Phase::Working if self.mode == Mode::Repair => t("Repairing", "Чиню"),
            Phase::Working => t("Installing", "Устанавливаю"),
            Phase::Done if removing => t("Removed", "Удалено"),
            Phase::Done => t("Done!", "Готово!"),
            Phase::Failed(_) => t("It did not work", "Не получилось"),
        };
        p.text(title, r(0.0, 124.0, W, 34.0), 24.0, true, Align::Center, white);
        let body: String = match &phase {
            Phase::Ready if removing => t(
                "The bar and its connection to your music will be removed. Spotify and Spicetify will stay.",
                "Полоска и её связь с музыкой исчезнут. Сам Spotify и Spicetify останутся.",
            )
            .into(),
            Phase::Ready => t(
                "Where do you listen to music? You can choose several.",
                "Где ты слушаешь музыку? Можно выбрать несколько.",
            )
            .into(),
            Phase::Working => String::new(),
            Phase::Done if removing => t("The bar is gone. See you!", "Полоски больше нет. Пока!").into(),
            Phase::Done => t(
                "The bar appears when your music is open. Right click it for settings.",
                "Полоска появляется, когда открыта музыка. Правый клик по ней: меню и настройки.",
            )
            .into(),
            Phase::Failed(e) => e.clone(),
        };
        for (i, line) in wrap(p, &body, W - 80.0, 13.5).iter().enumerate() {
            p.text(line, r(40.0, 168.0 + 20.0 * i as f32, W - 80.0, 20.0), 13.5, false, Align::Center, white.a(0.72));
        }
        match phase {
            Phase::Working => {
                p.text(&step, r(20.0, 182.0, W - 40.0, 22.0), 13.5, false, Align::Center, white.a(0.72));
                let b = r(60.0, 232.0, W - 120.0, 8.0);
                p.rrect(b, 4.0, white.a(0.12));
                let fill = r(b.x, b.y, (b.w * self.shown).max(8.0), b.h);
                p.rrect_grad(fill, 4.0, (b.x, 0.0), (b.x + b.w, 0.0), &[(0.0, Rgba::hex("#c9bcff")), (1.0, Rgba::hex(ACCENT))]);
                let x = b.x + (self.time * 0.7 % 1.0) * fill.w;
                p.circle(x, b.y + 4.0, 3.0, white.a(0.75));
                p.text(&format!("{}%", (self.shown * 100.0) as i32), r(0.0, 250.0, W, 20.0), 12.0, true, Align::Center, white.a(0.5));
            }
            Phase::Ready => {
                if !removing {
                    let on = config::services();
                    for i in 0..3 {
                        ui::chip(p, self.service(i), NAMES[i], on[i], m);
                    }
                    let note = if on[0] {
                        t(
                            "For Spotify, Spicetify will be installed: an unofficial add-on that modifies the Spotify app.",
                            "Для Spotify поставится Spicetify: это неофициальное дополнение, оно меняет приложение Spotify.",
                        )
                    } else {
                        t("Nothing else needs to be installed.", "Ничего лишнего ставить не нужно.")
                    };
                    for (i, line) in wrap(p, note, W - 90.0, 12.0).iter().enumerate() {
                        p.text(line, r(45.0, 252.0 + 17.0 * i as f32, W - 90.0, 17.0), 12.0, false, Align::Center, white.a(0.5));
                    }
                    let c = self.check();
                    let k = r(c.x, c.y + 4.0, 18.0, 18.0);
                    p.rrect(k, 5.0, if self.desktop { Rgba::hex(ACCENT) } else { white.a(0.14) });
                    if self.desktop {
                        let dark = Rgba::hex("#0d0a1c");
                        p.line((k.x + 4.5, k.y + 9.5), (k.x + 7.8, k.y + 12.8), 2.0, dark);
                        p.line((k.x + 7.8, k.y + 12.8), (k.x + 13.5, k.y + 5.8), 2.0, dark);
                    }
                    p.text(t("Shortcut on the desktop", "Ярлык на рабочем столе"), r(c.x + 27.0, c.y, 190.0, c.h), 13.0, false, Align::Left, white.a(0.85));
                }
                ui::button(p, self.main_button(), if removing { t("Remove", "Удалить") } else { t("Install", "Установить") }, !removing, m);
            }
            Phase::Done => ui::button(p, self.main_button(), t("Close", "Закрыть"), true, m),
            Phase::Failed(_) => {
                ui::button(p, self.main_button(), t("Retry", "Повторить"), true, m);
                let log = format!("{}: {}", t("Log", "Журнал"), log_path().display());
                p.text(&log, r(0.0, H - 30.0, W, 16.0), 9.5, false, Align::Center, white.a(0.4));
            }
        }
    }

    fn press(&mut self, p: (f32, f32)) -> Action {
        if p.1 < 110.0 && !self.close().has(p) {
            return Action::Move;
        }
        Action::None
    }

    fn release(&mut self, p: (f32, f32)) -> Action {
        let phase = self.shared.lock().unwrap().phase.clone();
        if phase == Phase::Working {
            return Action::None;
        }
        if self.close().has(p) {
            self.finish(&phase);
            return Action::Close;
        }
        if phase == Phase::Ready && self.mode == Mode::Install && self.check().has(p) {
            self.desktop = !self.desktop;
        }
        if phase == Phase::Ready && self.mode == Mode::Install {
            if let Some(i) = (0..3).find(|i| self.service(*i).has(p)) {
                config::flip_service(i);
                return Action::None;
            }
        }
        if self.main_button().has(p) {
            if phase == Phase::Done {
                self.finish(&phase);
                return Action::Close;
            }
            self.shown = 0.0;
            self.start();
        }
        Action::None
    }
}

impl Setup {
    /// После удаления стираем и сам exe: пока он запущен, Windows не даёт.
    fn finish(&self, phase: &Phase) {
        if self.mode != Mode::Uninstall || *phase != Phase::Done {
            return;
        }
        let dir = sys::install_dir();
        if std::env::current_exe().map_or(false, |e| sys::same_file(&e, &sys::installed_exe())) {
            let cmd = format!("/c ping -n 3 127.0.0.1 >nul & rmdir /s /q \"{}\"", dir.display());
            let _ = Command::new("cmd.exe").raw_arg(cmd).current_dir(std::env::temp_dir()).creation_flags(NO_WINDOW).spawn();
        }
    }
}
