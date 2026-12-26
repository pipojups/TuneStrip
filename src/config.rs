//! Настройки.
use serde_json::{json, Map, Value};
use std::cell::RefCell;
use std::path::PathBuf;

thread_local! {
    static CFG: RefCell<Map<String, Value>> = RefCell::new(load());
}

fn home(file: &str) -> PathBuf {
    PathBuf::from(std::env::var("USERPROFILE").unwrap_or_default()).join(file)
}

fn path() -> PathBuf {
    home(".tunestrip.json")
}

fn load() -> Map<String, Value> {
    // у тех, кто обновился со SpotifyBar, настройки лежат в старом файле
    std::fs::read_to_string(path())
        .or_else(|_| std::fs::read_to_string(home(".spotify_bar_v3.json")))
        .ok()
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default()
}

pub fn get(key: &str) -> Option<Value> {
    CFG.with(|c| c.borrow().get(key).cloned())
}

/// Меняет значение в памяти; на диск пишет save().
pub fn put(key: &str, value: Value) {
    CFG.with(|c| c.borrow_mut().insert(key.into(), value));
}

pub fn set(key: &str, value: Value) {
    put(key, value);
    save();
}

pub fn remove(key: &str) {
    CFG.with(|c| c.borrow_mut().remove(key));
}

pub fn save() {
    let text = CFG.with(|c| Value::Object(c.borrow().clone()).to_string());
    let tmp = path().with_extension("json.tmp");
    if std::fs::write(&tmp, text).is_ok() {
        let _ = std::fs::rename(&tmp, path());
    }
}

pub const LOOK: [(&str, &str); 6] = [
    ("style", "glass"),
    ("text", "#ffffff"),
    ("buttons", "#ffffff"),
    ("slider", "#ffffff"),
    ("back", "#2a2438"),
    ("", ""),
];

pub fn color(key: &str) -> String {
    let ok = |s: &String| s.len() == 7 && s.starts_with('#') && s[1..].bytes().all(|b| b.is_ascii_hexdigit());
    get(key)
        .and_then(|v| v.as_str().map(String::from))
        .filter(ok)
        .unwrap_or_else(|| LOOK.iter().find(|l| l.0 == key).map_or("#ffffff", |l| l.1).into())
}

pub fn glass() -> bool {
    get("style").map_or(true, |v| v != "plain")
}

pub fn number(key: &str, default: f32, max: f32) -> f32 {
    get(key).and_then(|v| v.as_f64()).map_or(default, |v| v as f32).clamp(0.0, max)
}

pub fn flag(key: &str, default: bool) -> bool {
    get(key).and_then(|v| v.as_bool()).unwrap_or(default)
}

/// Какие плееры выбраны: Spotify, YouTube Music, SoundCloud.
const SERVICES: [&str; 3] = ["spotify", "ytmusic", "soundcloud"];

pub fn services() -> [bool; 3] {
    let list = get("services");
    let on = SERVICES.map(|s| list.as_ref().and_then(|v| v.as_array()).map_or(false, |a| a.iter().any(|x| x == s)));
    if on.contains(&true) {
        on
    } else {
        [true, false, false]
    }
}

/// Включает или выключает плеер; последний выключить нельзя.
pub fn flip_service(i: usize) {
    let mut on = services();
    on[i] = !on[i];
    if on.contains(&true) {
        let names: Vec<&str> = (0..3).filter(|i| on[*i]).map(|i| SERVICES[i]).collect();
        set("services", json!(names));
    }
}

pub fn point(key: &str, default: (i32, i32)) -> (i32, i32) {
    let v = get(key);
    let at = |i: usize| v.as_ref()?.get(i)?.as_f64().map(|n| n as i32);
    match (at(0), at(1)) {
        (Some(x), Some(y)) => (x, y),
        _ => default,
    }
}

pub fn set_point(key: &str, p: (i32, i32)) {
    set(key, json!([p.0, p.1]));
}

pub fn reset_look() {
    for key in ["style", "text", "buttons", "slider", "back", "opacity", "blur", "grey", "cover_color", "cover_back"] {
        remove(key);
    }
    save();
}

pub fn russian() -> bool {
    // пока человек сам не выбрал, всё на английском
    get("lang").map_or(false, |v| v == "ru")
}

/// Строка на текущем языке.
pub fn t(en: &'static str, ru: &'static str) -> &'static str {
    if russian() {
        ru
    } else {
        en
    }
}
