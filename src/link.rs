//! Связь с плеерами. Spotify: расширение spotifybar.js само стучится на 127.0.0.1:8787.
use crate::gfx::{load_image, vivid, Pixels, Rgba};
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicU8, AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};
use windows::core::{s, w, HRESULT, HSTRING};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};

const ORIGIN: &str = "https://xpui.app.spotify.com";
const PORT: u16 = 8787;

#[derive(Default)]
pub struct State {
    pub title: String,
    pub artist: String,
    pub image: String,
    pub playing: bool,
    pub position: f64,
    pub duration: f64,
    pub volume: f64,
    pub seen: Option<Instant>,
    pub cover: Option<Arc<(Pixels, Rgba)>>,
    /// Когда заиграло: если играют двое, показываем того, кого включили позже.
    since: Option<Instant>,
    commands: Vec<Value>,
}

impl State {
    pub fn play(&mut self, on: bool) {
        if on && !self.playing {
            self.since = Some(Instant::now());
        }
        self.playing = on;
    }

    fn fresh(&self) -> bool {
        self.seen.map_or(false, |t| t.elapsed() < Duration::from_secs(5))
    }
}

/// Плееры по порядку: Spotify, YouTube Music, SoundCloud.
pub struct Link {
    pub states: [Mutex<State>; 3],
    /// Какие плееры включены в настройках, по биту на каждый.
    pub mask: AtomicU8,
    active: AtomicUsize,
    orders: Sender<(usize, String, Value)>,
    wake: Condvar,
}

impl Link {
    pub fn enabled(&self) -> [bool; 3] {
        let mask = self.mask.load(Ordering::Relaxed);
        [0, 1, 2].map(|i| mask & 1 << i != 0)
    }

    pub fn active(&self) -> usize {
        self.active.load(Ordering::Relaxed)
    }

    /// Плеер, который сейчас показан на полоске.
    pub fn now(&self) -> &Mutex<State> {
        &self.states[self.active()]
    }

    /// Выбирает, чью музыку показывать. false - ни один включённый плеер не открыт.
    pub fn pick(&self, enabled: [bool; 3], spotify: bool) -> bool {
        self.mask.store((0..3).map(|i| (enabled[i] as u8) << i).sum(), Ordering::Relaxed);
        let look = [0, 1, 2].map(|i| {
            let s = self.states[i].lock().unwrap();
            let alive = enabled[i] && if i == 0 { spotify } else { s.fresh() };
            (alive, (alive && s.playing && s.fresh()).then_some(s.since).flatten())
        });
        let now = self.active();
        let playing = (0..3).filter(|i| look[*i].1.is_some()).max_by_key(|i| look[*i].1);
        let next = playing.or_else(|| look[now].0.then_some(now)).or_else(|| (0..3).find(|i| look[*i].0));
        self.active.store(next.unwrap_or(now), Ordering::Relaxed);
        next.is_some()
    }

    pub fn send(&self, command: &str, value: Value) {
        let active = self.active();
        if active > 0 {
            let _ = self.orders.send((active, command.into(), value));
            return;
        }
        let mut s = self.states[0].lock().unwrap();
        // если Spotify не слушает, не копим нажатия
        if s.seen.map_or(true, |t| t.elapsed() > Duration::from_secs(3)) {
            return;
        }
        if command == "volume" || command == "seek" {
            s.commands.retain(|c| c[0] != command);
        }
        s.commands.push(json!([command, value]));
        self.wake.notify_all();
    }
}

/// None, если порт занят, то есть полоска уже запущена.
pub fn start() -> Option<Arc<Link>> {
    let listener = TcpListener::bind(("127.0.0.1", PORT)).ok()?;
    let (orders, inbox) = channel();
    let link = Arc::new(Link {
        states: Default::default(),
        mask: AtomicU8::new(1),
        active: AtomicUsize::new(0),
        orders,
        wake: Condvar::new(),
    });
    let shared = link.clone();
    std::thread::spawn(move || crate::media::watch(shared, inbox));
    let shared = link.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let link = shared.clone();
            std::thread::spawn(move || {
                let _ = serve(stream, &link);
            });
        }
    });
    let shared = link.clone();
    std::thread::spawn(move || covers(&shared));
    Some(link)
}

fn serve(mut stream: TcpStream, link: &Link) -> std::io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    let mut reader = BufReader::new(stream.try_clone()?).take(256 * 1024);
    let mut line = String::new();
    reader.read_line(&mut line)?;
    let post = line.starts_with("POST ");
    let (mut length, mut trusted) = (0usize, false);
    loop {
        line.clear();
        if reader.read_line(&mut line)? == 0 || line.trim().is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':') {
            match name.to_ascii_lowercase().as_str() {
                "content-length" => length = value.trim().parse().unwrap_or(0),
                "origin" => trusted = value.trim() == ORIGIN,
                _ => {}
            }
        }
    }
    if !post || !trusted || length > 64 * 1024 {
        return stream.write_all(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body)?;
    let data: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    let text = |key: &str| data[key].as_str().unwrap_or("").to_string();
    let num = |key: &str| data[key].as_f64().unwrap_or(0.0);

    let mut s = link.states[0].lock().unwrap();
    s.title = text("title");
    s.artist = text("artist");
    if data.get("artist").is_none() {
        // старое расширение от v12 присылает всё одной строкой
        if let Some((a, b)) = s.title.clone().rsplit_once(" • ") {
            s.title = a.into();
            s.artist = b.into();
        }
    }
    s.image = text("image");
    s.play(data["playing"].as_bool().unwrap_or(false));
    s.position = num("position");
    s.duration = num("duration");
    s.volume = num("volume");
    s.seen = Some(Instant::now());
    if s.commands.is_empty() {
        s = link.wake.wait_timeout(s, Duration::from_millis(500)).unwrap().0;
    }
    let answer = Value::Array(std::mem::take(&mut s.commands)).to_string();
    drop(s);
    write!(
        stream,
        "HTTP/1.1 200 OK\r\nAccess-Control-Allow-Origin: {ORIGIN}\r\nContent-Type: application/json\r\n\
         Content-Length: {}\r\nConnection: close\r\n\r\n{answer}",
        answer.len()
    )
}

/// spotify:image:<hex> -> адрес картинки; всё чужое отбрасываем.
fn cover_url(image: &str) -> Option<String> {
    let id = image.strip_prefix("spotify:image:").or_else(|| image.strip_prefix("https://i.scdn.co/image/"))?;
    (!id.is_empty() && id.bytes().all(|b| b.is_ascii_hexdigit())).then(|| format!("https://i.scdn.co/image/{id}"))
}

fn covers(link: &Link) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let mut current = String::new();
    loop {
        std::thread::sleep(Duration::from_millis(200));
        let image = link.states[0].lock().unwrap().image.clone();
        if image == current {
            continue;
        }
        let cover = cover_url(&image).and_then(|url| {
            let file = std::env::temp_dir().join("tunestrip_cover.img");
            let file = file.to_str()?;
            download(&url, file).ok()?;
            let px = load_image(file, 96).ok()?.0;
            let _ = std::fs::remove_file(file);
            let accent = vivid(&px);
            Some(Arc::new((px, accent)))
        });
        link.states[0].lock().unwrap().cover = cover;
        current = image;
    }
}

pub fn download(url: &str, file: &str) -> windows::core::Result<()> {
    type Fetch = extern "system" fn(*const u8, *const u16, *const u16, u32, *const u8) -> HRESULT;
    let (url, file) = (HSTRING::from(url), HSTRING::from(file));
    unsafe {
        let lib = LoadLibraryW(w!("urlmon.dll"))?;
        let f = GetProcAddress(lib, s!("URLDownloadToFileW")).ok_or_else(windows::core::Error::from_win32)?;
        let f: Fetch = std::mem::transmute(f);
        f(std::ptr::null(), url.as_ptr(), file.as_ptr(), 0, std::ptr::null()).ok()
    }
}