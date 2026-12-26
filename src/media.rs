//! YouTube Music и SoundCloud. Что играет, узнаём у самой Windows (там же, откуда его берут
//! медиаклавиши), громкость меняем в её микшере. В браузер ничего ставить не нужно.
use crate::gfx::{load_image, vivid, Pixels, Rgba};
use crate::link::{Link, State};
use crate::{bar, sys};
use serde_json::Value;
use std::sync::atomic::Ordering;
use std::sync::mpsc::Receiver;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use windows::core::{Interface, Result};
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session, GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionMediaProperties as Properties,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};
use windows::Storage::Streams::DataReader;
use windows::Win32::Foundation::HWND;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub const NAMES: [&str; 3] = ["Spotify", "YouTube Music", "SoundCloud"];
pub const YOUTUBE: usize = 1;
pub const SOUNDCLOUD: usize = 2;

const BROWSERS: [&str; 14] = [
    "chrome", "msedge", "firefox", "opera", "brave", "vivaldi", "browser", "arc", "zen", "librewolf", "waterfox", "chromium",
    "thorium", "floorp",
];

/// Окно браузера или отдельного приложения с музыкой.
struct Window {
    hwnd: HWND,
    title: String,
    exe: String,
    service: Option<usize>,
}

fn stem(exe: &str) -> &str {
    exe.rsplit('\\').next().unwrap_or("").trim_end_matches(".exe")
}

/// Чьё это окно, судя по заголовку: «Песня - YouTube Music — Mozilla Firefox».
fn by_title(title: &str) -> Option<usize> {
    let title = title.to_lowercase().replace([' ', '—', '–', '|'], " ").replace(" - ", "  ");
    title.split("  ").map(str::trim).find_map(|part| {
        if part.starts_with("youtube music") {
            Some(YOUTUBE)
        } else if part.starts_with("soundcloud") || part.ends_with("on soundcloud") {
            Some(SOUNDCLOUD)
        } else {
            None
        }
    })
}

/// Отдельные приложения называют себя сами.
fn by_app(name: &str) -> Option<usize> {
    let name = name.to_lowercase().replace([' ', '-', '_', '.'], "");
    // приложения, сделанные Chrome и Edge из сайта: в имени кусок адреса или номер
    if name.contains("youtubemusic") || name.contains("ytmusic") || name.contains("musicyout") || name.contains("cinhimbn") {
        Some(YOUTUBE)
    } else if name.contains("soundcloud") {
        Some(SOUNDCLOUD)
    } else {
        None
    }
}

fn windows() -> Vec<Window> {
    let mut list = Vec::new();
    bar::windows(|hwnd| unsafe {
        if IsWindowVisible(hwnd).as_bool() {
            let mut buf = [0u16; 512];
            let n = GetWindowTextW(hwnd, &mut buf).max(0) as usize;
            if n > 0 {
                let mut pid = 0;
                GetWindowThreadProcessId(hwnd, Some(&mut pid));
                let exe = sys::process_path(pid).to_lowercase();
                let app = by_app(stem(&exe));
                if app.is_some() || BROWSERS.contains(&stem(&exe)) {
                    let title = String::from_utf16_lossy(&buf[..n]);
                    let service = app.or_else(|| by_title(&title));
                    list.push(Window { hwnd, title, exe, service });
                }
            }
        }
        true
    });
    list
}

/// Показывает окно сервиса, а если его нет - открывает.
pub fn open(service: usize) {
    if let Some(w) = windows().into_iter().find(|w| w.service == Some(service)) {
        unsafe {
            if IsIconic(w.hwnd).as_bool() {
                let _ = ShowWindow(w.hwnd, SW_RESTORE);
            }
            let _ = SetForegroundWindow(w.hwnd);
        }
        return;
    }
    let site = if service == YOUTUBE { "https://music.youtube.com/" } else { "https://soundcloud.com/discover" };
    match sys::find_shortcut(NAMES[service]) {
        Some(p) => sys::open(&p.to_string_lossy(), ""),
        None => sys::open(site, ""),
    }
}

pub fn is_open(service: usize) -> bool {
    windows().iter().any(|w| w.service == Some(service))
}

/// Обложка из Windows и во сколько раз она шире своей высоты.
fn cover(p: &Properties) -> Result<(Pixels, f32, u64)> {
    let stream = p.Thumbnail()?.OpenReadAsync()?.get()?;
    let size = stream.Size()?.min(8 << 20) as u32;
    let reader = DataReader::CreateDataReader(&stream)?;
    let size = reader.LoadAsync(size)?.get()?;
    let mut bytes = vec![0u8; size as usize];
    reader.ReadBytes(&mut bytes)?;
    let file = std::env::temp_dir().join("tunestrip_media.img");
    let _ = std::fs::write(&file, &bytes);
    let image = load_image(&file.to_string_lossy(), 96);
    let _ = std::fs::remove_file(&file);
    let (px, ratio) = image?;
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    std::hash::Hash::hash(&bytes, &mut hash);
    Ok((px, ratio, std::hash::Hasher::finish(&hash)))
}

/// Громкость программы в микшере Windows. set: поменять, иначе только узнать.
fn volume(exe: &str, set: Option<f32>) -> Option<f32> {
    let mut level: Option<f32> = None;
    let mut each = || -> Result<()> {
        unsafe {
            let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let devices = all.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
            for i in 0..devices.GetCount()? {
                let Ok(manager) = devices.Item(i)?.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) else { continue };
                let list = manager.GetSessionEnumerator()?;
                for k in 0..list.GetCount()? {
                    let Ok(control) = list.GetSession(k)?.cast::<IAudioSessionControl2>() else { continue };
                    let Ok(pid) = control.GetProcessId() else { continue };
                    if pid == 0 || sys::process_path(pid).to_lowercase() != exe {
                        continue;
                    }
                    let simple: ISimpleAudioVolume = control.cast()?;
                    if let Some(v) = set {
                        simple.SetMasterVolume(v, std::ptr::null())?;
                    }
                    let v = simple.GetMasterVolume()?;
                    level = Some(level.map_or(v, |l| l.max(v)));
                }
            }
        }
        Ok(())
    };
    let _ = each();
    level
}

/// Песня, которую мы уже узнали.
struct Known {
    key: String,
    service: Option<usize>,
    since: Instant,
    tries: u32,
    ratio: Option<f32>,
    hash: u64,
    cover: Option<Arc<(Pixels, Rgba)>>,
}

struct Found {
    session: Session,
    exe: String,
}

struct Watcher {
    link: Arc<Link>,
    known: Vec<Known>,
    found: [Option<Found>; 3],
    level: [Option<f32>; 3],
    /// Когда песня этого плеера последний раз была у Windows.
    heard: [Option<Instant>; 3],
    ticks: u32,
}

/// Чья это песня. ratio - форма обложки: у музыки она квадратная, у обычных видео вытянутая.
fn owner(app: &str, title: &str, album: &str, ratio: Option<f32>, list: &[Window], enabled: [bool; 3]) -> Option<usize> {
    if let Some(s) = by_app(app) {
        return Some(s);
    }
    let lower = app.to_lowercase();
    // у Firefox вместо имени шестнадцатеричный номер
    let firefox = lower.len() == 16 && lower.bytes().all(|b| b.is_ascii_hexdigit());
    if !firefox && !BROWSERS.iter().any(|b| *b != "arc" && *b != "zen" && lower.contains(b)) {
        return None;
    }
    let mine: Vec<&Window> = list.iter().filter(|w| !title.is_empty() && w.title.contains(title)).collect();
    if let Some(s) = mine.iter().find_map(|w| w.service) {
        return Some(s);
    }
    if !mine.is_empty() {
        return None; // это вкладка с чем-то другим, например видео на YouTube
    }
    // вкладка спрятана за другой: судим по обложке и альбому
    if !ratio.map_or(false, |r| (0.9..=1.1).contains(&r)) {
        return None;
    }
    let guess = if album.is_empty() { SOUNDCLOUD } else { YOUTUBE };
    let open = |s: usize| enabled[s] && list.iter().any(|w| w.service == Some(s));
    match (open(YOUTUBE), open(SOUNDCLOUD)) {
        (true, false) => Some(YOUTUBE),
        (false, true) => Some(SOUNDCLOUD),
        _ => enabled[guess].then_some(guess),
    }
}

impl Watcher {
    fn look(&mut self, manager: &Manager) -> Result<()> {
        let enabled = self.link.enabled();
        let list = windows();
        self.ticks = self.ticks.wrapping_add(1);
        let mut found: [Option<(Found, Properties, usize, bool)>; 3] = Default::default();
        for session in manager.GetSessions()? {
            let app = session.SourceAppUserModelId()?.to_string_lossy();
            if app.to_lowercase().contains("spotify") {
                continue;
            }
            let Ok(p) = session.TryGetMediaPropertiesAsync().and_then(|o| o.get()) else { continue };
            let title = p.Title()?.to_string_lossy();
            if title.is_empty() {
                continue;
            }
            let album = p.AlbumTitle()?.to_string_lossy();
            let key = format!("{app}\n{title}\n{}", p.Artist()?);
            let at = match self.known.iter().position(|k| k.key == key) {
                Some(i) => i,
                None => {
                    if self.known.len() > 12 {
                        self.known.remove(0);
                    }
                    let (since, ratio, cover) = (Instant::now(), None, None);
                    self.known.push(Known { key, service: None, since, tries: 0, ratio, hash: 0, cover });
                    self.known.len() - 1
                }
            };
            let k = &mut self.known[at];
            // обложка часто приходит позже названия, поэтому проверяем несколько раз
            let wait = [0, 700, 2000, 5000];
            if (k.tries as usize) < wait.len() && k.since.elapsed() >= Duration::from_millis(wait[k.tries as usize]) {
                k.tries += 1;
                if let Ok((px, ratio, hash)) = cover(&p) {
                    k.ratio = Some(ratio);
                    if hash != k.hash {
                        k.hash = hash;
                        let accent = vivid(&px);
                        k.cover = Some(Arc::new((px, accent)));
                    }
                }
            }
            if k.service.is_none() {
                k.service = owner(&app, &title, &album, k.ratio, &list, enabled);
            }
            let Some(service) = k.service.filter(|s| enabled[*s]) else { continue };
            let playing = session.GetPlaybackInfo()?.PlaybackStatus()? == Status::Playing;
            if found[service].as_ref().map_or(true, |f| playing && !f.3) {
                let exe = exe_of(&app, &title, service, &list);
                found[service] = Some((Found { session, exe }, p, at, playing));
            }
        }
        for service in [YOUTUBE, SOUNDCLOUD] {
            let open = enabled[service] && list.iter().any(|w| w.service == Some(service));
            let state = &self.link.states[service];
            let Some((f, p, at, playing)) = found[service].take() else {
                self.found[service] = None;
                // между песнями Windows на миг теряет плеер, поэтому стираем не сразу
                if self.heard[service].map_or(true, |t| t.elapsed() > Duration::from_secs(3)) {
                    let mut s = state.lock().unwrap();
                    *s = State::default();
                    s.volume = (self.level[service].unwrap_or(1.0) * 100.0).round() as f64;
                    s.seen = open.then(Instant::now);
                }
                continue;
            };
            let time = f.session.GetTimelineProperties()?;
            let ms = |t: windows::Foundation::TimeSpan| t.Duration as f64 / 10_000.0;
            let duration = ms(time.EndTime()?) - ms(time.StartTime()?);
            let mut position = ms(time.Position()?);
            let updated = time.LastUpdatedTime()?.UniversalTime as f64 / 10_000.0;
            if playing && updated > 0.0 {
                let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs_f64() * 1000.0;
                position += (now + 11_644_473_600_000.0 - updated).max(0.0);
            }
            if self.ticks % 3 == 0 || self.level[service].is_none() {
                self.level[service] = volume(&f.exe, None).or(self.level[service]);
            }
            let (title, artist) = (p.Title()?.to_string_lossy(), p.Artist()?.to_string_lossy());
            let mut s = state.lock().unwrap();
            s.title = title;
            s.artist = artist;
            s.play(playing);
            s.duration = duration.max(0.0);
            s.position = position.clamp(0.0, s.duration);
            s.volume = (self.level[service].unwrap_or(1.0) * 100.0).round() as f64;
            s.cover = self.known[at].cover.clone();
            s.seen = Some(Instant::now());
            drop(s);
            self.heard[service] = Some(Instant::now());
            self.found[service] = Some(f);
        }
        Ok(())
    }

    fn command(&mut self, service: usize, name: &str, value: &Value) -> Result<()> {
        let Some(f) = &self.found[service] else { return Ok(()) };
        match name {
            "toggle" => f.session.TryTogglePlayPauseAsync()?.get()?,
            "next" => f.session.TrySkipNextAsync()?.get()?,
            "previous" => f.session.TrySkipPreviousAsync()?.get()?,
            "seek" => {
                let start = f.session.GetTimelineProperties()?.StartTime()?.Duration;
                f.session.TryChangePlaybackPositionAsync(start + value.as_i64().unwrap_or(0) * 10_000)?.get()?
            }
            "volume" => {
                let v = (value.as_f64().unwrap_or(100.0) / 100.0).clamp(0.0, 1.0) as f32;
                self.level[service] = volume(&f.exe, Some(v)).or(Some(v));
                true
            }
            _ => false,
        };
        Ok(())
    }
}

/// Какой программе крутить громкость.
fn exe_of(app: &str, title: &str, service: usize, list: &[Window]) -> String {
    let lower = app.to_lowercase();
    let named = |w: &&Window| lower.contains(stem(&w.exe)) || (lower.contains("edge") && stem(&w.exe) == "msedge");
    list.iter()
        .find(|w| w.service == Some(service) && w.title.contains(title))
        .or_else(|| list.iter().find(named))
        .or_else(|| list.iter().find(|w| w.service == Some(service)))
        .or_else(|| list.iter().find(|w| stem(&w.exe) == "firefox"))
        .map_or(String::new(), |w| w.exe.clone())
}

pub fn watch(link: Arc<Link>, orders: Receiver<(usize, String, Value)>) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let mut manager: Option<Manager> = None;
    let mut w = Watcher { link, known: Vec::new(), found: Default::default(), level: [None; 3], heard: [None; 3], ticks: 0 };
    loop {
        let on = w.link.mask.load(Ordering::Relaxed) & 0b110 != 0;
        if on {
            if manager.is_none() {
                manager = Manager::RequestAsync().and_then(|o| o.get()).ok();
            }
            if let Some(m) = &manager {
                if w.look(m).is_err() && w.ticks % 20 == 0 {
                    manager = None; // служба Windows могла перезапуститься
                }
            }
        }
        let Ok(first) = orders.recv_timeout(Duration::from_millis(if on { 300 } else { 700 })) else { continue };
        // ползунок шлёт много значений подряд: выполняем только последнее
        let mut batch = vec![first];
        batch.extend(orders.try_iter());
        for i in 0..batch.len() {
            let (service, name, value) = &batch[i];
            let slider = name == "volume" || name == "seek";
            if !(slider && batch[i + 1..].iter().any(|b| b.1 == *name && b.0 == *service)) {
                let _ = w.command(*service, name, value);
            }
        }
        std::thread::sleep(Duration::from_millis(60));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles() {
        for (title, service) in [
            ("YouTube Music — YouTube Music в Mozilla Firefox", Some(YOUTUBE)),
            ("Песня - YouTube Music - Google Chrome", Some(YOUTUBE)),
            ("Song | YouTube Music", Some(YOUTUBE)),
            ("Discover the top streamed music and songs online on Soundcloud — SoundCloud в Mozilla Firefox", Some(SOUNDCLOUD)),
            ("(1) ГЕЛИК?! Нет, что-то покруче! - YouTube — YouTube в Mozilla Firefox", None),
            ("Обзор YouTube Music и SoundCloud - YouTube - Google Chrome", None),
        ] {
            assert_eq!(by_title(title), service, "{title}");
        }
    }

    #[test]
    fn owners() {
        let win = |title: &str| Window { hwnd: HWND::default(), title: title.into(), exe: r"c:\firefox.exe".into(), service: by_title(title) };
        let ff = "308046B0AF4A39CB";
        let all = [true; 3];
        let list = [win("Видео - YouTube — YouTube в Mozilla Firefox"), win("Песня - YouTube Music — YouTube Music в Mozilla Firefox")];
        assert_eq!(owner(ff, "Песня", "", Some(1.0), &list, all), Some(YOUTUBE));
        assert_eq!(owner(ff, "Видео", "", Some(1.0), &list, all), None);
        assert_eq!(owner(ff, "Другое видео", "", Some(1.78), &list, all), None);
        assert_eq!(owner("Telegram.TelegramDesktop", "Песня", "", Some(1.0), &list, all), None);
        assert_eq!(owner("Chrome", "Трек", "Альбом", Some(1.0), &[], all), Some(YOUTUBE));
        assert_eq!(owner("Chrome", "Трек", "", Some(1.0), &[], all), Some(SOUNDCLOUD));
        assert_eq!(owner("Chrome", "Трек", "", Some(1.0), &[], [true, true, false]), None);
        assert_eq!(owner("Chrome.music.youtcom_/watch.Default", "Трек", "", None, &[], all), Some(YOUTUBE));
        assert_eq!(owner("com.github.th-ch.youtube-music", "Трек", "", None, &[], all), Some(YOUTUBE));
    }
}
