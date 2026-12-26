//! Сама полоска: окно, стекло, кнопки, меню.
use crate::config::{self, t};
use crate::gfx::*;
use crate::link::Link;
use crate::media::{self, NAMES};
use crate::{settings, sys};
use serde_json::{json, Value};
use std::cell::{Cell, RefCell};
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::*;
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Поля вокруг полоски под тень.
const M: f32 = 8.0;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Zone {
    Previous,
    Toggle,
    Next,
    Seek,
    Volume,
    Name,
}

struct Layout {
    w: f32,
    h: f32,
    cover: R,
    name: R,
    previous: R,
    toggle: R,
    next: R,
    elapsed: R,
    seek: R,
    total: R,
    speaker: R,
    volume: R,
    percent: R,
}

/// k - во сколько раз увеличен текст: длина полоски та же, место под цифры отдают ползунки.
fn layout(vertical: bool, h: f32, k: f32) -> Layout {
    let none = R::default();
    if vertical {
        return Layout {
            w: 40.0,
            h: 366.0,
            cover: r(6.0, 6.0, 28.0, 28.0),
            name: r(0.0, 0.0, 40.0, 38.0),
            previous: r(0.0, 40.0, 40.0, 28.0),
            toggle: r(0.0, 68.0, 40.0, 32.0),
            next: r(0.0, 100.0, 40.0, 28.0),
            elapsed: none,
            seek: r(0.0, 132.0, 40.0, 98.0),
            total: none,
            speaker: none,
            volume: r(0.0, 236.0, 40.0, 98.0),
            percent: r(0.0, 336.0, 40.0, 20.0),
        };
    }
    let c = h - 8.0;
    let time = 34.0 * k;
    Layout {
        w: 548.0,
        h,
        cover: r(5.0, 4.0, c, c),
        name: r(12.0 + c, 0.0, 152.0 - c, h),
        previous: r(170.0, 0.0, 26.0, h),
        toggle: r(196.0, 0.0, 32.0, h),
        next: r(228.0, 0.0, 26.0, h),
        elapsed: r(256.0, 0.0, time, h),
        seek: r(258.0 + time, 0.0, 174.0 - 2.0 * time, h),
        total: r(434.0 - time, 0.0, time, h),
        speaker: r(436.0, 0.0, 16.0, h),
        volume: r(450.0, 0.0, 94.0 - time, h),
        percent: r(542.0 - time, 0.0, time, h),
    }
}

/// Панель задач на одном из экранов.
#[derive(Clone, Copy)]
struct Taskbar {
    hwnd: HWND,
    rect: RECT,
    screen: RECT,
    main: bool,
}

impl Taskbar {
    fn all() -> Vec<Taskbar> {
        let mut list = Vec::new();
        unsafe {
            for (class, main) in [(w!("Shell_TrayWnd"), true), (w!("Shell_SecondaryTrayWnd"), false)] {
                let mut after = HWND::default();
                while let Ok(h) = FindWindowExW(None, after, class, None) {
                    if h.0.is_null() {
                        break;
                    }
                    list.extend(Taskbar::read(h, main));
                    after = h;
                }
            }
        }
        list
    }

    fn read(hwnd: HWND, main: bool) -> Option<Taskbar> {
        let mut rect = RECT::default();
        let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        unsafe {
            GetWindowRect(hwnd, &mut rect).ok()?;
            // спрятанная панель почти целиком за краем, поэтому для главной экран берём главный
            let m = if main {
                MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY)
            } else {
                MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST)
            };
            if !GetMonitorInfoW(m, &mut info).as_bool() || !IsWindowVisible(hwnd).as_bool() {
                return None;
            }
        }
        Some(Taskbar { hwnd, rect, screen: info.rcMonitor, main })
    }

    fn vertical(&self) -> bool {
        self.rect.bottom - self.rect.top > self.rect.right - self.rect.left
    }

    fn thickness(&self) -> i32 {
        (self.rect.bottom - self.rect.top).min(self.rect.right - self.rect.left)
    }

    /// Начало и конец панели вдоль края экрана.
    fn span(&self) -> (i32, i32) {
        if self.vertical() {
            (self.rect.top, self.rect.bottom)
        } else {
            (self.rect.left, self.rect.right)
        }
    }

    fn hidden(&self) -> bool {
        let (r, s) = (self.rect, self.screen);
        let seen = (r.bottom.min(s.bottom) - r.top.max(s.top)).min(r.right.min(s.right) - r.left.max(s.left));
        seen < 6.min(self.thickness())
    }

    /// Где панель стоит, когда она выехала.
    fn shown(&self) -> Taskbar {
        let (mut r, s, d) = (self.rect, self.screen, self.thickness());
        if self.vertical() {
            r.left = if r.left + r.right < s.left + s.right { s.left } else { s.right - d };
            r.right = r.left + d;
        } else {
            r.top = if r.top + r.bottom < s.top + s.bottom { s.top } else { s.bottom - d };
            r.bottom = r.top + d;
        }
        Taskbar { rect: r, ..*self }
    }

    /// Начало значков у часов: рядом с ними полоска встаёт сама.
    fn tray(&self) -> i32 {
        let end = self.span().1;
        let mut r = RECT::default();
        let found = unsafe {
            FindWindowExW(self.hwnd, None, w!("TrayNotifyWnd"), None).map_or(false, |h| GetWindowRect(h, &mut r).is_ok())
        };
        let start = if self.vertical() { r.top } else { r.left };
        if found && start > self.span().0 && start < end {
            start
        } else {
            end - 200
        }
    }

    /// Панель вылезла поверх полоски?
    fn above(&self, hwnd: HWND) -> bool {
        let mut h = hwnd;
        for _ in 0..300 {
            match unsafe { GetWindow(h, GW_HWNDPREV) } {
                Ok(next) if !next.0.is_null() => h = next,
                _ => return false,
            }
            if h == self.hwnd {
                return true;
            }
        }
        false
    }
}

/// Пустые куски панели (начало, конец): там, где вдоль неё ничего не нарисовано.
fn empty_runs(px: &Pixels, vertical: bool) -> Vec<(i32, i32)> {
    let (len, across) = if vertical { (px.h, px.w) } else { (px.w, px.h) };
    let at = |i: usize, j: usize| {
        let (x, y) = if vertical { (j, i) } else { (i, j) };
        let k = (y * px.w + x) * 4;
        [px.data[k] as i32, px.data[k + 1] as i32, px.data[k + 2] as i32]
    };
    let mut runs = Vec::new();
    let mut start = None;
    let mut before = [0; 3];
    for i in 0..=len {
        let mut empty = i < len;
        if empty {
            let (mut low, mut high) = ([255; 3], [0; 3]);
            for j in 5..across.saturating_sub(5) {
                let c = at(i, j);
                for k in 0..3 {
                    low[k] = low[k].min(c[k]);
                    high[k] = high[k].max(c[k]);
                }
            }
            let now = at(i, across / 2);
            empty = (0..3).all(|k| high[k] - low[k] <= 24 && (start.is_none() || (now[k] - before[k]).abs() <= 10));
            before = now;
        }
        match (empty, start) {
            (true, None) => start = Some(i as i32),
            (false, Some(s)) => {
                if i as i32 - s > 24 {
                    runs.push((s, i as i32));
                }
                start = None;
            }
            _ => {}
        }
    }
    runs
}

pub fn is_vertical() -> bool {
    with(|b| b.vertical).unwrap_or_else(|| config::flag("vertical", false))
}

/// Начало и конец дорожки ползунка.
fn track(z: R, vertical: bool) -> ((f32, f32), (f32, f32)) {
    let (cx, cy) = z.center();
    if vertical {
        ((cx, z.y + z.h - 8.0), (cx, z.y + 8.0))
    } else {
        ((z.x + 7.0, cy), (z.x + z.w - 7.0, cy))
    }
}

/// Всё, что нужно, чтобы нарисовать кадр.
struct Frame<'a> {
    title: String,
    artist: String,
    cover: Option<Arc<(Pixels, Rgba)>>,
    playing: bool,
    position: f64,
    duration: f64,
    level: f32,
    hover: [f32; 5],
    pressed: Option<Zone>,
    scroll: f32,
    /// Цвет фона и взят ли он из обложки.
    tint: Rgba,
    colored: bool,
    back: Option<&'a Pixels>,
}

fn clock(ms: f64) -> String {
    let s = (ms / 1000.0).max(0.0) as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

fn draw(p: &Painter, l: &Layout, vertical: bool, f: &Frame) {
    let glass = config::glass();
    let opacity = config::number("opacity", 30.0, 100.0);
    let visible = (opacity / 15.0).min(1.0);
    let body = r(M, M, l.w, l.h);
    let radius = if glass { l.w.min(l.h) / 2.0 } else { 9.0 };
    let tint = f.tint;
    // цвет обложки должен быть заметен и при небольшой плотности
    let density = if f.colored { (opacity / 100.0).sqrt() } else { opacity / 100.0 };

    // тень
    for i in 0..5 {
        let d = 5.0 - i as f32;
        p.rrect(body.inset(-d).shift(0.0, 1.0), radius + d, Rgba::BLACK.a(0.035 * visible));
    }
    // стекло
    match f.back {
        Some(px) => {
            p.image(px, r(0.0, 0.0, l.w + 2.0 * M, l.h + 2.0 * M), body, radius, visible);
            p.rrect(body, radius, tint.a(density));
        }
        None => p.rrect(body, radius, tint.a((0.6 + opacity / 250.0) * visible)),
    }
    if glass {
        let (top, bottom) = ((0.0, body.y), (0.0, body.y + body.h));
        p.rrect_grad(body, radius, top, bottom, &[
            (0.0, Rgba::WHITE.a(0.20 * visible)),
            (0.45, Rgba::WHITE.a(0.05 * visible)),
            (0.55, Rgba::WHITE.a(0.0)),
            (1.0, Rgba::WHITE.a(0.10 * visible)),
        ]);
        // свет падает из левого верхнего и правого нижнего углов
        p.border_grad(body, radius, 1.0, (body.x, body.y), (body.x + body.w, body.y + body.h), &[
            (0.0, Rgba::WHITE.a(0.75 * visible)),
            (0.35, Rgba::WHITE.a(0.18 * visible)),
            (0.65, Rgba::WHITE.a(0.18 * visible)),
            (1.0, Rgba::WHITE.a(0.65 * visible)),
        ]);
    } else {
        p.border(body, radius, 1.0, Rgba::WHITE.a(0.12 * visible));
    }

    let at = |z: R| z.shift(M, M);
    let text = Rgba::hex(&config::color("text"));
    let buttons = Rgba::hex(&config::color("buttons"));
    let slider = Rgba::hex(&config::color("slider"));
    let shade = Rgba::BLACK.a(0.35 * if text.luma() > 0.4 { 1.0 } else { 0.0 });
    let big = text_size();
    let label = |s: &str, z: R, size: f32, bold: bool, align: Align, c: Rgba| {
        p.text(s, z.shift(0.0, 1.0), size, bold, align, shade.a(c.3));
        p.text(s, z, size, bold, align, c);
    };

    // обложка
    let c = at(l.cover);
    let round = if glass && !vertical { c.w / 2.0 } else { 7.0 };
    p.rrect(c.inset(-1.0).shift(0.0, 1.0), round + 1.0, Rgba::BLACK.a(0.25));
    match &f.cover {
        Some(cover) => p.image(&cover.0, c, c, round, 1.0),
        None => {
            p.rrect(c, round, buttons.a(0.2));
            label("♪", c, 13.0, true, Align::Center, buttons);
        }
    }
    p.border(c, round, 1.0, Rgba::WHITE.a(0.25));

    // название и артист
    if !vertical {
        let z = at(l.name);
        let title_w = p.measure(&f.title, 12.5 * big, true);
        let artist = if f.artist.is_empty() { String::new() } else { format!("   {}", f.artist) };
        let full = title_w + p.measure(&artist, 12.0 * big, false);
        let fits = full <= z.w;
        let gap = 44.0;
        // постояли три секунды, проехали круг, снова постояли
        let run = if fits { 0.0 } else { (f.scroll % (full + gap + 90.0) - 90.0).max(0.0) };
        let mut copies = vec![-run];
        if !fits {
            copies.push(full + gap - run);
        }
        for x in copies {
            for (dy, a, b) in [(1.0, shade, shade), (0.0, text, text.a(0.68))] {
                let z = z.shift(0.0, dy);
                p.text_faded(&f.title, z, x, run > 0.0, 12.5 * big, true, a);
                if !artist.is_empty() {
                    p.text_faded(&artist, z, x + title_w, run > 0.0, 12.0 * big, false, b);
                }
            }
        }
    }

    // кнопки
    for (zone, z, k, hover) in [(Zone::Previous, l.previous, -1.0, f.hover[0]), (Zone::Next, l.next, 1.0, f.hover[2])] {
        let (x, y) = at(z).center();
        let s = if f.pressed == Some(zone) { 0.86 } else { 1.0 };
        p.circle(x, y, 12.0 * s, buttons.a(0.24 * hover));
        for (dy, c) in [(1.0, Rgba::BLACK.a(0.3)), (0.0, buttons.a(0.85 + 0.15 * hover))] {
            let y = y + dy;
            p.poly(&[(x - 4.5 * k * s, y - 4.5 * s), (x - 4.5 * k * s, y + 4.5 * s), (x + 2.5 * k * s, y)], 1.5, c);
            p.line((x + 4.6 * k * s, y - 4.4 * s), (x + 4.6 * k * s, y + 4.4 * s), 2.0, c);
        }
    }
    let (x, y) = at(l.toggle).center();
    let s = if f.pressed == Some(Zone::Toggle) { 0.88 } else { 1.0 + 0.08 * f.hover[1] };
    p.circle(x, y + 1.0, 11.5 * s, Rgba::BLACK.a(0.25));
    p.circle(x, y, 11.0 * s, buttons);
    let dark = if buttons.luma() > 0.5 { Rgba::hex("#14121a") } else { Rgba::WHITE };
    if f.playing {
        for dx in [-2.7, 2.7] {
            p.line((x + dx * s, y - 3.4 * s), (x + dx * s, y + 3.4 * s), 2.6, dark);
        }
    } else {
        p.poly(&[(x - 2.7 * s, y - 4.2 * s), (x - 2.7 * s, y + 4.2 * s), (x + 4.5 * s, y)], 1.8, dark);
    }

    // ползунки
    let bar = |z: R, share: f32, hover: f32, color: Rgba| {
        let (a, b) = track(at(z), vertical);
        let share = share.clamp(0.0, 1.0);
        let knob = (a.0 + (b.0 - a.0) * share, a.1 + (b.1 - a.1) * share);
        let width = 4.0 + hover;
        p.line(a, b, width + 1.5, Rgba::BLACK.a(0.16));
        p.line(a, b, width, slider.a(0.28));
        p.line(a, knob, width, color);
        let size = 3.6 + 2.4 * hover;
        p.circle(knob.0, knob.1 + 0.8, size + 0.8, Rgba::BLACK.a(0.28));
        p.circle(knob.0, knob.1, size, Rgba::WHITE.mix(slider, 0.6));
    };
    let accent = match &f.cover {
        Some(cover) if config::flag("cover_color", true) => cover.1,
        _ => slider,
    };
    let progress = if f.duration > 0.0 { (f.position / f.duration) as f32 } else { 0.0 };
    bar(l.seek, progress, f.hover[3], accent);
    bar(l.volume, f.level / 100.0, f.hover[4], slider);
    if !vertical {
        let dim = text.a(0.85);
        let size = if f.duration >= 3_600_000.0 { 8.5 } else { 10.5 } * big;
        label(&clock(f.position), at(l.elapsed), size, false, Align::Right, dim);
        label(&clock(f.duration), at(l.total), size, false, Align::Left, dim);
        // динамик
        let (x, y) = at(l.speaker).center();
        for (dy, c) in [(1.0, Rgba::BLACK.a(0.3)), (0.0, buttons.a(0.9))] {
            let y = y + dy;
            p.poly(&[(x - 5.5, y - 1.8), (x - 3.2, y - 1.8), (x - 0.4, y - 4.4), (x - 0.4, y + 4.4), (x - 3.2, y + 1.8), (x - 5.5, y + 1.8)], 1.0, c);
            if f.level < 0.5 {
                p.line((x + 2.2, y - 1.8), (x + 5.6, y + 1.8), 1.3, c);
                p.line((x + 5.6, y - 1.8), (x + 2.2, y + 1.8), 1.3, c);
            } else {
                p.wave(x - 0.6, y, 3.6, 1.3, c);
                if f.level > 50.0 {
                    p.wave(x - 0.6, y, 6.2, 1.3, c);
                }
            }
        }
    }
    label(&format!("{}%", f.level.round()), at(l.percent), 10.5 * if vertical { big.min(1.2) } else { big }, true, Align::Center, text);
}

/// Найденное на панели пустое место.
#[derive(Clone, Copy)]
struct Spot {
    /// Размеры панели, для которой искали.
    kind: (i32, i32, bool),
    /// Полная длина полоски и во сколько раз её пришлось ужать.
    full: i32,
    fit: f32,
    at: i32,
}

#[derive(Clone, Copy, PartialEq)]
enum Backdrop {
    /// Снимаем экран постоянно.
    Live,
    /// Держим прежний снимок.
    Still,
    /// Без снимка, просто цвет.
    Flat,
}

struct Bar {
    hwnd: HWND,
    /// Панель, которой принадлежит окно полоски.
    owner: HWND,
    g: Rc<Gfx>,
    link: Arc<Link>,
    grab: Grabber,
    surface: Option<Surface>,
    scale: f32,
    height: f32,
    /// Высота, когда полоска стоит сама по себе.
    free_height: f32,
    /// Во сколько раз увеличен текст.
    text: f32,
    dock: Option<Taskbar>,
    docked: bool,
    spot: Option<Spot>,
    /// Меню открыто: полоска пока не прячется.
    hold: bool,
    /// Ещё столько кадров следим за панелью вдвое чаще: она едет.
    moving: u32,
    vertical: bool,
    pos: (i32, i32),
    wanted: bool,
    alpha: f32,
    /// Левый верхний угол чужого экрана, куда полоска ушла от полного экрана.
    guest: Option<(i32, i32)>,
    live: bool,
    /// Сейчас полоска не попадает на снимки экрана.
    excluded: bool,
    /// Место, для которого снят неподвижный фон, и сколько кадров ждать до съёмки.
    frozen: Option<(i32, i32, i32)>,
    settle: u32,
    playing: bool,
    level: f32,
    touched: Option<Instant>,
    toggled: Option<Instant>,
    position: f64,
    sought: Option<Instant>,
    pressed: Option<Zone>,
    drag: Option<(i32, i32)>,
    dragged: bool,
    mouse: Option<(f32, f32)>,
    hover: [f32; 5],
    name: String,
    scroll: f32,
    tint: Option<Rgba>,
    raw: Option<Pixels>,
    back: Option<Pixels>,
    back_key: u64,
    last: u64,
    ticks: u32,
    started: Instant,
    dump: Option<String>,
}

/// Цвет обложки для фона: притемняем, чтобы на нём читалась светлая надпись.
fn cover_tint(c: Rgba) -> Rgba {
    if c == Rgba::WHITE {
        return Rgba::hex("#4a4a52"); // чёрно-белая обложка
    }
    if Rgba::hex(&config::color("text")).luma() < 0.4 {
        return c;
    }
    // убираем часть белого, чтобы цвет был сочнее
    let white = c.0.min(c.1).min(c.2) * 0.7;
    let c = Rgba(c.0 - white, c.1 - white, c.2 - white, 1.0);
    c.mix(Rgba::BLACK, (1.0 - 0.32 / c.luma().max(0.01)).clamp(0.0, 0.7))
}

/// Размер из настроек: 1 = обычный.
fn size() -> f32 {
    config::number("size", 100.0, 200.0).max(60.0) / 100.0
}

fn text_size() -> f32 {
    config::number("text_size", 100.0, 160.0).max(80.0) / 100.0
}

fn recent(t: Option<Instant>) -> bool {
    t.map_or(false, |t| t.elapsed() < Duration::from_millis(1500))
}

thread_local! {
    static BAR: RefCell<Option<Bar>> = RefCell::new(None);
}

fn with<T>(f: impl FnOnce(&mut Bar) -> T) -> Option<T> {
    BAR.with(|b| b.try_borrow_mut().ok().and_then(|mut b| b.as_mut().map(f)))
}

impl Bar {
    fn layout(&self) -> Layout {
        layout(self.vertical, self.height, self.text)
    }

    fn zone(&self, p: (f32, f32)) -> Option<Zone> {
        let l = self.layout();
        [
            (Zone::Previous, l.previous),
            (Zone::Toggle, l.toggle),
            (Zone::Next, l.next),
            (Zone::Seek, l.seek),
            (Zone::Volume, l.volume),
            (Zone::Name, r(0.0, 0.0, l.w, l.h)),
        ]
        .into_iter()
        .find(|(_, z)| z.has(p))
        .map(|(n, _)| n)
    }

    fn share(&self, zone: Zone, p: (f32, f32)) -> f32 {
        let l = self.layout();
        let (a, b) = track(if zone == Zone::Seek { l.seek } else { l.volume }, self.vertical);
        let v = if self.vertical { (p.1 - a.1) / (b.1 - a.1) } else { (p.0 - a.0) / (b.0 - a.0) };
        v.clamp(0.0, 1.0)
    }

    fn local(&self, lp: LPARAM) -> (f32, f32) {
        let (x, y) = sys::xy(lp);
        (x as f32 / self.scale - M, y as f32 / self.scale - M)
    }

    fn set_volume(&mut self, value: f32) {
        self.level = value.round().clamp(0.0, 100.0);
        self.touched = Some(Instant::now());
        self.link.send("volume", json!(self.level as i64));
    }

    fn command(&mut self, zone: Zone) {
        let name = match zone {
            Zone::Previous => "previous",
            Zone::Next => "next",
            _ => {
                self.playing = !self.playing;
                self.toggled = Some(Instant::now());
                "toggle"
            }
        };
        self.link.send(name, Value::Null);
    }

    fn slide(&mut self, zone: Zone, p: (f32, f32)) {
        let share = self.share(zone, p);
        if zone == Zone::Volume {
            self.set_volume(share * 100.0);
        } else {
            let duration = self.link.now().lock().unwrap().duration;
            self.position = share as f64 * duration;
        }
    }

    fn press(&mut self, p: (f32, f32)) {
        let Some(zone) = self.zone(p) else { return };
        self.pressed = Some(zone);
        self.dragged = false;
        match zone {
            Zone::Seek | Zone::Volume => self.slide(zone, p),
            Zone::Name if !config::flag("locked", true) => {
                let c = sys::cursor();
                self.drag = Some((c.0 - self.pos.0, c.1 - self.pos.1));
            }
            _ => {}
        }
    }

    fn motion(&mut self, p: (f32, f32)) {
        self.mouse = Some(p);
        if let Some(d) = self.drag {
            let c = sys::cursor();
            let to = (c.0 - d.0, c.1 - d.1);
            if self.dragged || (to.0 - self.pos.0).abs() + (to.1 - self.pos.1).abs() > 3 {
                self.dragged = true;
                if self.docked {
                    // едем только вдоль панели; на другом экране пересаживаемся на его панель
                    let on = |t: &Taskbar| c.0 >= t.screen.left && c.0 < t.screen.right && c.1 >= t.screen.top && c.1 < t.screen.bottom;
                    if let Some(bar) = Taskbar::all().into_iter().find(on) {
                        config::put("dock_second", json!(!bar.main));
                        self.dock = Some(bar);
                    }
                    if let Some(bar) = self.dock {
                        let at = if bar.vertical() { to.1 } else { to.0 } - bar.span().0;
                        config::put("dock_at", json!(at));
                    }
                } else {
                    self.pos = to;
                }
            }
        } else if let Some(zone @ (Zone::Seek | Zone::Volume)) = self.pressed {
            self.slide(zone, p);
        }
    }

    fn release(&mut self, p: (f32, f32)) {
        let pressed = self.pressed.take();
        match pressed {
            Some(Zone::Seek) => {
                self.sought = Some(Instant::now());
                self.link.send("seek", json!(self.position as i64));
            }
            Some(z @ (Zone::Previous | Zone::Toggle | Zone::Next)) if self.zone(p) == Some(z) => self.command(z),
            _ => {}
        }
        if self.drag.take().is_some() && self.dragged {
            if self.docked {
                config::put("dock_at", json!(self.dock_at()));
                config::save();
            } else if self.guest.is_none() {
                config::set_point("pos", self.pos);
            }
        }
    }

    /// Отступ от начала панели с учётом её краёв.
    fn dock_at(&self) -> i32 {
        let Some(bar) = self.dock else { return 0 };
        let l = self.layout();
        let len = (if self.vertical { l.h } else { l.w } * self.scale) as i32;
        let (start, end) = bar.span();
        let auto = self.spot.map_or(bar.tray() - start - len - 8, |s| s.at);
        let at = config::get("dock_at").and_then(|v| v.as_i64()).map_or(auto, |v| v as i32);
        at.min(end - start - len).max(0)
    }

    /// Ищем на панели место, где полоска не закроет значки.
    fn find_spot(&mut self) {
        let Some(bar) = self.dock else { return };
        if !self.excluded || bar.rect != bar.shown().rect || config::get("dock_at").is_some() {
            return;
        }
        let l = self.layout();
        let now = self.spot.map_or(1.0, |s| s.fit);
        let full = (if self.vertical { l.h } else { l.w } * self.scale / now).round() as i32;
        let r = bar.rect;
        let Some(px) = Grabber::new().grab(r.left, r.top, r.right - r.left, r.bottom - r.top) else { return };
        let runs = empty_runs(&px, bar.vertical());
        let kind = (r.right - r.left, r.bottom - r.top, bar.main);
        if let Some(s) = self.spot {
            // старое место ещё годится: не прыгаем
            let inside = |r: &(i32, i32)| r.0 <= s.at + 2 && r.1 >= s.at + full - 2;
            if s.kind == kind && (s.full - full).abs() < 3 && s.fit == 1.0 && runs.iter().any(inside) {
                return;
            }
        }
        let tray = bar.tray() - bar.span().0;
        let fits = runs.iter().filter(|r| r.1 - r.0 >= full + 12);
        let best = fits.min_by_key(|r| (tray - r.1).abs()).or_else(|| runs.iter().max_by_key(|r| r.1 - r.0));
        if let Some(run) = best {
            // чуть-чуть не влезает: немного ужимаемся, чтобы не закрыть значки
            let fit = ((run.1 - run.0 - 12) as f32 / full as f32).clamp(0.7, 1.0);
            let len = (full as f32 * fit) as i32;
            let end = run.1 - len - 6;
            let at = if end >= run.0 || run.0 >= 40 { end } else { run.0 + 6 };
            self.spot = Some(Spot { kind, full, fit, at });
        }
    }

    /// Держать полоску на виду, даже если панель спряталась.
    fn stay(&self) -> bool {
        self.hold || self.drag.is_some() || settings::is_open() || !config::flag("dock_hide", true)
    }

    /// Прикреплённая полоска: место, размер и видимость берём у панели задач.
    fn follow(&mut self) {
        let Some(old) = self.dock else { return };
        let Some(bar) = Taskbar::read(old.hwnd, old.main) else {
            self.dock = None; // проводник перезапустился
            return;
        };
        if bar.rect != old.rect {
            self.moving = 20;
        }
        self.dock = Some(bar);
        let vertical = bar.vertical();
        let room = bar.thickness() as f32 - 2.0;
        let base = sys::scale();
        // под толщину панели: мелкая, обычная или крупная
        let height = if vertical { self.free_height } else { (room / base).clamp(26.0, 36.0) };
        let across = if vertical { 40.0 } else { height };
        let mut scale = (base * size()).min(room / across);
        if config::get("dock_at").is_none() {
            scale *= self.spot.map_or(1.0, |s| s.fit);
        }
        if vertical != self.vertical || scale != self.scale || height != self.height {
            self.vertical = vertical;
            self.scale = scale;
            self.height = height;
            self.surface = None;
            self.raw = None;
        }
        let place = if self.stay() { bar.shown() } else { bar };
        let at = self.dock_at() + bar.span().0;
        let gap = (bar.thickness() - (across * scale) as i32) / 2;
        let pos = if vertical { (place.rect.left + gap, at) } else { (at, place.rect.top + gap) };
        if pos != self.pos {
            self.pos = pos;
            // сначала просто сдвигаем окно, перерисуется оно чуть позже
            let shift = (M * self.scale).round() as i32;
            unsafe {
                let flags = SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE;
                let _ = SetWindowPos(self.hwnd, None, pos.0 - shift, pos.1 - shift, 0, 0, flags);
            }
        }
    }

    /// Выбираем панель: ту, где полоску оставили, а если там игра - на другом экране.
    fn choose(&mut self) {
        let second = config::flag("dock_second", false);
        let mut list = Taskbar::all();
        list.sort_by_key(|t| t.main == second);
        if list.is_empty() {
            self.dock = None;
            return;
        }
        match list.into_iter().find(|t| !fullscreen_on(t.screen)) {
            Some(t) => {
                if self.dock.map_or(true, |d| d.hwnd != t.hwnd) {
                    self.dock = Some(t);
                }
            }
            None => self.wanted = false, // везде полный экран
        }
    }

    fn home(&self) -> (i32, i32) {
        if config::flag("vertical", false) {
            (0, (self.free_height * self.scale) as i32 + 8)
        } else {
            (0, 1)
        }
    }

    /// Открывая «Пуск», Windows поднимает панель задач на слой выше обычных окон.
    /// Если полоска принадлежит панели, она поднимается вместе с ней, а не остаётся под ней.
    fn belong(&mut self) {
        let owner = self.dock.map_or(HWND::default(), |d| d.hwnd);
        if owner != self.owner {
            self.owner = owner;
            unsafe {
                SetWindowLongPtrW(self.hwnd, GWLP_HWNDPARENT, owner.0 as isize);
            }
        }
    }

    fn exclude(&mut self, on: bool) {
        if self.live && self.excluded != on {
            let mode = if on { WDA_EXCLUDEFROMCAPTURE } else { WDA_NONE };
            if unsafe { SetWindowDisplayAffinity(self.hwnd, mode) }.is_ok() {
                self.excluded = on;
            }
        }
    }

    /// Откуда брать фон под стеклом. Если полоску видно на скриншотах, она сняла бы сама себя,
    /// поэтому на панели задач фон снимается один раз для каждого места, а в других местах стекла нет.
    fn backdrop(&mut self, l: &Layout) -> Backdrop {
        if !self.live {
            return Backdrop::Flat;
        }
        if !config::flag("on_screenshots", false) {
            self.frozen = None;
            self.settle = 0;
            self.exclude(true);
            return Backdrop::Live;
        }
        if self.dock.is_none() {
            self.frozen = None;
            self.settle = 0;
            self.exclude(false);
            return Backdrop::Flat;
        }
        let place = (self.pos.0, self.pos.1, (l.w * self.scale) as i32);
        if self.frozen == Some(place) && self.raw.is_some() {
            self.exclude(false);
            return Backdrop::Still;
        }
        if self.moving > 0 || self.drag.is_some() {
            return Backdrop::Still;
        }
        // на миг прячемся от снимков, ждём, пока Windows это учтёт, и снимаем фон
        if !self.excluded {
            self.exclude(true);
            self.settle = 5;
        }
        if self.settle > 0 {
            self.settle -= 1;
            return Backdrop::Still;
        }
        self.frozen = Some(place);
        Backdrop::Live
    }

    /// Раз в полсекунды: открыт ли плеер, не заняла ли экран игра.
    fn slow(&mut self) {
        let on = config::services();
        let before = self.link.active();
        self.wanted = self.link.pick(on, on[0] && spotify_open());
        if self.link.active() != before {
            (self.touched, self.toggled, self.sought) = (None, None, None);
        }
        if self.docked {
            if self.wanted && self.drag.is_none() {
                self.choose();
                if self.ticks % 45 == 1 || self.spot.is_none() {
                    self.find_spot();
                }
            }
            self.guest = None;
            return;
        }
        if !self.wanted || self.drag.is_some() {
            return;
        }
        let list = monitors();
        let saved = config::point("pos", self.home());
        let middle = (saved.0 + (self.layout().w * self.scale / 2.0) as i32, saved.1 + 16);
        let own = list.iter().position(|s| holds(s, middle)).unwrap_or(0);
        let busy: Vec<bool> = list.iter().map(|s| fullscreen_on(*s)).collect();
        let Some(to) = free_screen(own, &busy) else {
            self.wanted = false; // везде полный экран
            return;
        };
        let guest = (to != own).then(|| (list[to].left, list[to].top));
        if guest != self.guest {
            self.guest = guest;
            self.pos = saved;
            if guest.is_some() {
                let (from, s) = (list[own], list[to]);
                let (w, h) = ((self.layout().w * self.scale) as i32, (self.height * self.scale) as i32);
                self.pos = (
                    (s.left + saved.0 - from.left).min(s.right - w).max(s.left),
                    (s.top + saved.1 - from.top).min(s.bottom - h).max(s.top),
                );
            }
        }
    }

    fn tick(&mut self) {
        self.ticks = self.ticks.wrapping_add(1);
        if self.text != text_size() {
            self.text = text_size();
            self.surface = None;
            self.raw = None;
            self.last = 0;
        }
        let docked = config::flag("dock", false);
        let switched = docked != self.docked;
        self.docked = docked;
        if self.ticks % 15 == 1 || switched {
            self.slow();
        }
        if docked && self.dock.is_some() {
            self.follow();
        } else {
            self.dock = None;
            let (vertical, scale) = (config::flag("vertical", false), sys::scale() * size());
            if switched || vertical != self.vertical || scale != self.scale {
                if switched || vertical != self.vertical {
                    self.vertical = vertical;
                    self.pos = config::point("pos", self.home());
                    self.guest = None;
                }
                self.scale = scale;
                self.height = self.free_height;
                self.surface = None;
                self.raw = None;
            }
        }
        self.belong();
        // пока панель едет, не отстаём от неё
        let fast = self.moving > 0;
        self.moving = self.moving.saturating_sub(1);
        if fast != (self.moving > 0) || self.moving == 19 {
            unsafe {
                SetTimer(self.hwnd, 1, if self.moving > 0 { 10 } else { 33 }, None);
            }
        }

        let gone = self.dock.map_or(false, |d| d.hidden()) && !self.stay();
        let to = if self.wanted && !gone { 1.0 } else { 0.0 };
        if self.alpha != to {
            if self.alpha == 0.0 {
                unsafe {
                    let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
                }
                self.last = 0;
            }
            // вместе с панелью полоска выезжает, а не проявляется
            let step = if self.dock.is_some() && self.wanted { 1.0 } else { 0.14 };
            self.alpha = (self.alpha + if to > self.alpha { step } else { -step }).clamp(0.0, 1.0);
            if self.alpha == 0.0 {
                unsafe {
                    let _ = ShowWindow(self.hwnd, SW_HIDE);
                }
            }
        }
        if self.alpha == 0.0 {
            return;
        }
        let raise = match self.dock {
            Some(d) => d.above(self.hwnd),
            None => self.ticks % 9 == 0,
        };
        if raise {
            unsafe {
                let _ = SetWindowPos(self.hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            }
        }

        // что играет
        let (mut title, artist, cover, duration, linked);
        {
            let s = self.link.now().lock().unwrap();
            linked = s.seen.map_or(false, |t| t.elapsed() < Duration::from_secs(8));
            title = s.title.clone();
            artist = if linked { s.artist.clone() } else { String::new() };
            cover = if linked { s.cover.clone() } else { None };
            duration = s.duration;
            if !recent(self.toggled) {
                self.playing = s.playing && linked;
            }
            if self.pressed != Some(Zone::Seek) && !recent(self.sought) {
                let since = s.seen.map_or(0.0, |t| t.elapsed().as_secs_f64() * 1000.0);
                self.position = (s.position + if self.playing { since } else { 0.0 }).min(s.duration);
            }
            if !recent(self.touched) && self.pressed != Some(Zone::Volume) && s.seen.is_some() {
                self.level = s.volume as f32;
            }
        }
        if !linked {
            title = if self.started.elapsed() < Duration::from_secs(15) {
                t("Connecting…", "Подключаюсь…")
            } else {
                t("No link to Spotify", "Нет связи со Spotify")
            }
            .into();
        } else if title.is_empty() {
            title = t("Nothing playing", "Ничего не играет").into();
        }
        let name = format!("{title}\n{artist}");
        if name != self.name {
            self.name = name;
            self.scroll = 0.0;
        }
        self.scroll += 1.0;

        // плавная подсветка под мышкой
        let zone = self.pressed.or_else(|| self.mouse.and_then(|p| self.zone(p)));
        for (i, z) in [Zone::Previous, Zone::Toggle, Zone::Next, Zone::Seek, Zone::Volume].iter().enumerate() {
            let to = if zone == Some(*z) { 1.0 } else { 0.0 };
            let v = self.hover[i] + (to - self.hover[i]) * 0.35;
            self.hover[i] = if (v - to).abs() < 0.02 { to } else { v };
        }

        // цвет фона: из обложки или выбранный руками; меняется плавно
        let colored = config::flag("cover_back", true) && cover.is_some();
        let grey = config::flag("grey", false) && !config::flag("cover_back", true);
        let goal = match &cover {
            Some(c) if colored => cover_tint(c.1),
            _ if grey => Rgba::hex("#96969b"),
            _ => Rgba::hex(&config::color("back")),
        };
        let now = self.tint.unwrap_or(goal);
        let far = (now.0 - goal.0).abs() + (now.1 - goal.1).abs() + (now.2 - goal.2).abs();
        let tint = if far < 0.012 { goal } else { now.mix(goal, 0.12) };
        self.tint = Some(tint);

        // фон под полоской
        let l = self.layout();
        let (w, h) = (l.w + 2.0 * M, l.h + 2.0 * M);
        if self.surface.is_none() {
            self.surface = Surface::new(&self.g, w, h, self.scale).ok();
        }
        let shift = (M * self.scale).round() as i32;
        let (x, y) = (self.pos.0 - shift, self.pos.1 - shift);
        let mut hash = DefaultHasher::new();
        let backdrop = self.backdrop(&l);
        if backdrop != Backdrop::Flat {
            let still = self.frozen.is_some();
            let due = still || (self.ticks % 2 == 0 && self.moving == 0) || self.raw.is_none() || self.drag.is_some();
            if backdrop == Backdrop::Live && due {
                let (pw, ph) = ((w * self.scale).ceil() as i32, (h * self.scale).ceil() as i32);
                self.raw = self.grab.grab(x, y, pw, ph);
            }
            let radius = config::number("blur", 10.0, 30.0) * self.scale;
            if let Some(raw) = &self.raw {
                raw.data.hash(&mut hash);
                (radius as u32, grey, config::glass()).hash(&mut hash);
                let key = hash.finish();
                if key != self.back_key || self.back.is_none() {
                    let mut px = raw.clone();
                    blur(&mut px, (radius * 0.6).round() as usize);
                    if grey {
                        saturate(&mut px, 0.0);
                    } else if config::glass() {
                        saturate(&mut px, 1.5);
                    }
                    self.back = Some(px);
                    self.back_key = key;
                }
            }
        } else {
            self.back = None;
            self.raw = None;
        }

        let frame = Frame {
            title,
            artist,
            cover,
            playing: self.playing,
            position: self.position,
            duration,
            level: self.level,
            hover: self.hover,
            pressed: self.pressed,
            scroll: self.scroll,
            tint,
            colored,
            back: self.back.as_ref(),
        };
        // перерисовываем только если что-то поменялось
        let overflow = !self.vertical && frame.title.chars().count() + frame.artist.chars().count() > 14;
        let look = ["style", "opacity", "text", "buttons", "slider", "back", "cover_color"].map(config::get);
        format!(
            "{x} {y} {} {} {:?} {} {} {:?} {} {} {:?} {look:?} {tint:?} {colored}",
            self.name,
            self.playing,
            self.hover,
            (self.position / 250.0) as i64,
            self.level,
            self.pressed,
            self.alpha,
            if overflow { self.scroll } else { 0.0 },
            frame.cover.as_ref().map(Arc::as_ptr),
        )
        .hash(&mut hash);
        let key = hash.finish();
        if key == self.last {
            return;
        }
        self.last = key;
        if let Some(s) = &self.surface {
            s.paint(&self.g, |p| draw(p, &l, self.vertical, &frame));
            s.present(self.hwnd, x, y, (self.alpha * 255.0) as u8);
            if let (Some(path), true) = (&self.dump, self.ticks % 8 == 0) {
                s.dump(path, self.raw.as_ref());
            }
        }
    }
}

// ---------- меню ----------
fn menu(hwnd: HWND) {
    let shift = sys::shift_down();
    if config::flag("menu_locked", false) && !shift {
        return;
    }
    let Some((vertical, link, w, h, pos)) = with(|b| {
        b.mouse = None;
        b.hold = true;
        let l = b.layout();
        (b.vertical, b.link.clone(), (l.w * b.scale) as i32, (l.h * b.scale) as i32, b.pos)
    }) else {
        return;
    };
    let docked = config::flag("dock", false);
    let locked = config::flag("locked", true);
    unsafe {
        let Ok(m) = CreatePopupMenu() else { return };
        let add = |id: usize, text: &str, checked: bool| {
            let flags = MF_STRING | if checked { MF_CHECKED } else { MF_UNCHECKED };
            let _ = AppendMenuW(m, flags, id, &HSTRING::from(text));
        };
        let line = || {
            let _ = AppendMenuW(m, MF_SEPARATOR, 0, None);
        };
        add(1, t("Play / pause", "Играть / пауза"), false);
        add(2, t("Next track", "Следующий трек"), false);
        add(3, t("Previous track", "Предыдущий трек"), false);
        let on = config::services();
        for i in (0..3).filter(|i| on[*i]) {
            add(40 + i, &format!("{} {}", t("Open", "Открыть"), NAMES[i]), false);
        }
        line();
        add(5, t("Settings…", "Настройки…"), false);
        if !docked {
            add(6, t("Horizontal", "Горизонтальная"), !vertical);
            add(7, t("Vertical", "Вертикальная"), vertical);
        }
        line();
        add(14, t("Attach to the taskbar", "Прикрепить к панели задач"), docked);
        if docked {
            add(15, t("Hide together with the taskbar", "Прятаться вместе с ней"), config::flag("dock_hide", true));
        }
        add(9, t("Move with the mouse", "Двигать мышкой"), !locked);
        if !locked {
            add(16, t("Save position", "Сохранить позицию"), false);
        }
        add(8, t("Reset position", "Вернуть на место"), false);
        line();
        add(10, t("Lock menu (open: Shift+right click)", "Заблокировать меню (открыть: Shift+ПКМ)"), config::flag("menu_locked", false));
        add(17, t("Visible in screenshots", "Видно на скриншотах"), config::flag("on_screenshots", false));
        add(11, t("Start with Windows", "Запускать вместе с Windows"), config::flag("autostart", true));
        line();
        if on[0] {
            add(12, t("Repair link to Spotify", "Починить связь со Spotify"), false);
        }
        add(13, t("Close bar", "Закрыть полоску"), false);

        let c = sys::cursor();
        // меню открываем в ту сторону, где есть место
        let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(MonitorFromPoint(POINT { x: c.0, y: c.1 }, MONITOR_DEFAULTTONEAREST), &mut info);
        let s = info.rcMonitor;
        let (mut x, mut y, mut side) = (c.0, c.1, TPM_LEFTALIGN);
        if vertical {
            let right = pos.0 + w / 2 > (s.left + s.right) / 2;
            x = if right { pos.0 - 4 } else { pos.0 + w + 4 };
            side = if right { TPM_RIGHTALIGN } else { TPM_LEFTALIGN };
        } else {
            let low = pos.1 + h / 2 > (s.top + s.bottom) / 2;
            y = if low { pos.1 - 4 } else { pos.1 + h + 4 };
            side = if low { TPM_BOTTOMALIGN } else { side };
        }
        let _ = SetForegroundWindow(hwnd);
        let id = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON | side, x, y, 0, hwnd, None).0;
        let _ = PostMessageW(hwnd, WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(m);
        with(|b| b.hold = false);
        let flip = |key: &str, default: bool| config::set(key, json!(!config::flag(key, default)));
        match id {
            1 => {
                with(|b| b.command(Zone::Toggle));
            }
            2 => link.send("next", Value::Null),
            3 => link.send("previous", Value::Null),
            40..=42 => open_player(id as usize - 40),
            5 => settings::open(),
            6 | 7 => change_layout(id == 7),
            8 => {
                if docked {
                    config::remove("dock_at");
                    config::remove("dock_second");
                    config::save();
                } else {
                    with(|b| {
                        b.pos = b.home();
                        config::set_point("pos", b.pos);
                    });
                }
            }
            14 => flip("dock", false),
            15 => flip("dock_hide", true),
            17 => flip("on_screenshots", false),
            16 => config::set("locked", json!(true)), // само место уже записано, когда отпустили мышку
            9 => flip("locked", true),
            10 => flip("menu_locked", false),
            11 => {
                flip("autostart", true);
                sys::apply_autostart(config::flag("autostart", true));
            }
            12 => sys::run_self("--repair"),
            13 => {
                CLOSING.set(true);
                let _ = DestroyWindow(hwnd);
            }
            _ => {}
        }
    }
}

/// У горизонтальной и вертикальной полоски свои места на экране.
pub fn change_layout(vertical: bool) {
    if vertical == config::flag("vertical", false) {
        return;
    }
    let default = if vertical { (0, 38) } else { (0, 1) };
    let now = config::point("pos", (0, 1));
    let other = config::point("pos_other", default);
    config::put("pos", json!([other.0, other.1]));
    config::put("pos_other", json!([now.0, now.1]));
    config::set("vertical", json!(vertical));
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_TIMER => {
            with(|b| b.tick());
        }
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
            let name = with(|b| {
                let p = b.local(lp);
                b.press(p);
                b.pressed == Some(Zone::Name)
            });
            SetCapture(hwnd);
            if msg == WM_LBUTTONDBLCLK && name == Some(true) {
                open_player(with(|b| b.link.active()).unwrap_or(0));
            }
        }
        WM_MOUSEMOVE => {
            with(|b| {
                let p = b.local(lp);
                b.motion(p);
            });
            let mut e = TRACKMOUSEEVENT {
                cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: hwnd,
                dwHoverTime: 0,
            };
            let _ = TrackMouseEvent(&mut e);
        }
        WM_MOUSELEAVE_ => {
            with(|b| b.mouse = None);
        }
        WM_LBUTTONUP => {
            with(|b| {
                let p = b.local(lp);
                b.release(p);
            });
            let _ = ReleaseCapture();
        }
        WM_MOUSEWHEEL => {
            let up = (wp.0 >> 16) as i16 > 0;
            with(|b| b.set_volume(b.level + if up { 5.0 } else { -5.0 }));
        }
        WM_RBUTTONUP => menu(hwnd),
        WM_DISPLAYCHANGE => {
            with(|b| {
                b.raw = None;
                b.last = 0;
            });
        }
        WM_CLOSE => {
            CLOSING.set(true);
            let _ = DestroyWindow(hwnd);
        }
        WM_DESTROY if CLOSING.get() => PostQuitMessage(0),
        // проводник перезапустился и забрал полоску вместе с панелью: заводим новое окно
        WM_DESTROY => {
            SetTimer(None, 0, 300, Some(revive));
        }
        _ => return DefWindowProcW(hwnd, msg, wp, lp),
    }
    LRESULT(0)
}

thread_local! {
    /// Полоску закрывает сам человек.
    static CLOSING: Cell<bool> = const { Cell::new(false) };
}

unsafe fn create_window() -> Result<HWND> {
    CreateWindowExW(
        WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
        w!("TuneStripWindow"),
        w!("TuneStrip"),
        WS_POPUP,
        0,
        0,
        10,
        10,
        None,
        None,
        GetModuleHandleW(None)?,
        None,
    )
}

unsafe extern "system" fn revive(_: HWND, _: u32, id: usize, _: u32) {
    let done = with(|b| {
        let Ok(hwnd) = create_window() else { return false };
        b.hwnd = hwnd;
        b.owner = HWND::default();
        b.dock = None;
        b.live = SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE).is_ok();
        b.excluded = b.live;
        b.frozen = None;
        b.raw = None;
        b.alpha = 0.0;
        b.last = 0;
        b.moving = 0;
        b.pressed = None;
        b.drag = None;
        b.mouse = None;
        SetTimer(hwnd, 1, 33, None);
        true
    });
    if done == Some(true) {
        let _ = KillTimer(None, id);
    }
}

const WM_MOUSELEAVE_: u32 = 0x02A3;

pub fn run(g: Rc<Gfx>, link: Arc<Link>) -> Result<()> {
    unsafe {
        sys::dark_menus();
        let instance = GetModuleHandleW(None)?;
        let class = WNDCLASSW {
            style: CS_DBLCLKS,
            lpfnWndProc: Some(proc),
            hInstance: instance.into(),
            lpszClassName: w!("TuneStripWindow"),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            ..Default::default()
        };
        RegisterClassW(&class);
        let hwnd = create_window()?;
        // без этого полоска размывала бы саму себя
        let live = SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE).is_ok();
        let scale = sys::scale();
        // если сверху экрана есть чужая полоса, вписываемся в неё
        let mut work = RECT::default();
        let _ = SystemParametersInfoW(SPI_GETWORKAREA, 0, Some(&mut work as *mut _ as *mut _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
        let top = work.top as f32 / scale;
        let height = if (26.0..=60.0).contains(&top) { top - 2.0 } else { 32.0 };
        // новичкам ставим полоску на панель задач, у остальных ничего не меняем
        if config::get("dock").is_none() {
            config::set("dock", json!(config::get("pos").is_none()));
        }
        let mut bar = Bar {
            hwnd,
            owner: HWND::default(),
            g,
            link,
            grab: Grabber::new(),
            surface: None,
            scale: scale * size(),
            height,
            free_height: height,
            text: text_size(),
            dock: None,
            docked: false,
            spot: None,
            hold: false,
            moving: 0,
            vertical: config::flag("vertical", false),
            pos: (0, 1),
            wanted: false,
            alpha: 0.0,
            guest: None,
            live,
            excluded: live,
            frozen: None,
            settle: 0,
            playing: false,
            level: 50.0,
            touched: None,
            toggled: None,
            position: 0.0,
            sought: None,
            pressed: None,
            drag: None,
            dragged: false,
            mouse: None,
            hover: [0.0; 5],
            name: String::new(),
            scroll: 0.0,
            tint: None,
            raw: None,
            back: None,
            back_key: 0,
            last: 0,
            ticks: 0,
            started: Instant::now(),
            dump: std::env::var("TUNESTRIP_DUMP").ok(),
        };
        bar.pos = config::point("pos", bar.home());
        BAR.with(|b| *b.borrow_mut() = Some(bar));
        SetTimer(hwnd, 1, 33, None);
    }
    Ok(())
}

// ---------- что происходит на экране ----------
unsafe extern "system" fn each_window(hwnd: HWND, data: LPARAM) -> BOOL {
    let f = &mut *(data.0 as *mut &mut dyn FnMut(HWND) -> bool);
    f(hwnd).into()
}

/// Обходит окна сверху вниз, пока f возвращает true.
pub fn windows(mut f: impl FnMut(HWND) -> bool) {
    let mut f: &mut dyn FnMut(HWND) -> bool = &mut f;
    unsafe {
        let _ = EnumWindows(Some(each_window), LPARAM(&mut f as *mut _ as isize));
    }
}

fn class_name(hwnd: HWND) -> String {
    let mut buf = [0u16; 64];
    let n = unsafe { GetClassNameW(hwnd, &mut buf) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

pub fn open_player(i: usize) {
    if i == 0 {
        sys::open_spotify();
    } else {
        media::open(i);
    }
}

/// Есть ли на экране или в панели задач окно Spotify.
pub fn spotify_open() -> bool {
    let mut found = false;
    windows(|h| unsafe {
        if IsWindowVisible(h).as_bool() && GetWindowTextLengthW(h) > 0 && class_name(h).starts_with("Chrome_WidgetWin") {
            let mut pid = 0;
            GetWindowThreadProcessId(h, Some(&mut pid));
            found = sys::process_path(pid).to_lowercase().ends_with("\\spotify.exe");
        }
        !found
    });
    found
}

/// Все экраны, главный первый.
fn monitors() -> Vec<RECT> {
    unsafe extern "system" fn each(m: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> BOOL {
        let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        if GetMonitorInfoW(m, &mut info).as_bool() {
            (*(data.0 as *mut Vec<(bool, RECT)>)).push((info.dwFlags & 1 != 0, info.rcMonitor));
        }
        true.into()
    }
    let mut list: Vec<(bool, RECT)> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(each), LPARAM(&mut list as *mut _ as isize));
    }
    list.sort_by_key(|m| !m.0);
    list.into_iter().map(|m| m.1).collect()
}

fn holds(s: &RECT, p: (i32, i32)) -> bool {
    s.left <= p.0 && p.0 < s.right && s.top <= p.1 && p.1 < s.bottom
}

/// Свой экран, а если он занят полным экраном - первый свободный. None: заняты все.
fn free_screen(own: usize, busy: &[bool]) -> Option<usize> {
    std::iter::once(own).chain(0..busy.len()).find(|&i| busy.get(i) == Some(&false))
}

/// Первое настоящее окно на этом экране занимает его весь?
fn fullscreen_on(screen: RECT) -> bool {
    let mut result = false;
    windows(|h| unsafe {
        if !IsWindowVisible(h).as_bool() || IsIconic(h).as_bool() {
            return true;
        }
        let mut cloaked = 0u32; // скрытые окна Windows, которые числятся видимыми
        let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut cloaked as *mut _ as *mut _, 4);
        let mut pid = 0;
        GetWindowThreadProcessId(h, Some(&mut pid));
        // прозрачные оверлеи, служебные окошки и мы сами не в счёт
        if cloaked != 0 || pid == GetCurrentProcessId() || GetWindowLongW(h, GWL_EXSTYLE) & (0x20 | 0x80) != 0 {
            return true;
        }
        let mut b = RECT::default();
        let _ = GetWindowRect(h, &mut b);
        let (cx, cy) = ((b.left + b.right) / 2, (b.top + b.bottom) / 2);
        let inside = screen.left <= cx && cx < screen.right && screen.top <= cy && cy < screen.bottom;
        if !inside || b.bottom - b.top < 200 {
            return true;
        }
        // просто развёрнутое окно: если панель задач прячется, оно тоже во весь экран
        if IsZoomed(h).as_bool() && GetWindowLongW(h, GWL_STYLE) as u32 & (WS_CAPTION.0 | WS_THICKFRAME.0) != 0 {
            return false;
        }
        result = !matches!(class_name(h).as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd")
            && b.left <= screen.left
            && b.top <= screen.top
            && b.right >= screen.right
            && b.bottom >= screen.bottom;
        false
    });
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rc(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
        RECT { left, top, right, bottom }
    }

    /// Панель прячется к любому краю любого экрана (Windows 10 так умеет).
    #[test]
    fn taskbar_edges() {
        for (sx, sy) in [(0, 0), (1920, 0), (-1920, 200)] {
            let screen = rc(sx, sy, sx + 1920, sy + 1080);
            for d in [30, 32, 40, 48, 62, 80] {
                let cases = [
                    (rc(sx, sy + 1078, sx + 1920, sy + 1078 + d), rc(sx, sy + 1080 - d, sx + 1920, sy + 1080)),
                    (rc(sx, sy + 2 - d, sx + 1920, sy + 2), rc(sx, sy, sx + 1920, sy + d)),
                    (rc(sx + 2 - d, sy, sx + 2, sy + 1080), rc(sx, sy, sx + d, sy + 1080)),
                    (rc(sx + 1918, sy, sx + 1918 + d, sy + 1080), rc(sx + 1920 - d, sy, sx + 1920, sy + 1080)),
                ];
                for (away, home) in cases {
                    let bar = Taskbar { hwnd: HWND::default(), rect: away, screen, main: true };
                    assert!(bar.hidden());
                    assert_eq!(bar.shown().rect, home);
                    assert!(!bar.shown().hidden());
                    assert_eq!(bar.shown().shown().rect, home);
                }
            }
        }
    }

    #[test]
    fn screens() {
        assert_eq!(free_screen(0, &[false]), Some(0));
        assert_eq!(free_screen(0, &[true]), None);
        assert_eq!(free_screen(0, &[true, false]), Some(1));
        assert_eq!(free_screen(1, &[false, true]), Some(0));
        assert_eq!(free_screen(1, &[false, false]), Some(1));
        assert_eq!(free_screen(0, &[true, true, false]), Some(2));
        assert_eq!(free_screen(2, &[true, false, true]), Some(1));
        assert_eq!(free_screen(1, &[true, true, true]), None);
        assert_eq!(free_screen(0, &[]), None);
    }

    #[test]
    fn empty_places() {
        let (w, h) = (400usize, 40usize);
        let mut px = Pixels { w, h, data: vec![40; w * h * 4] };
        for y in 10..30 {
            for x in 150..180 {
                px.data[(y * w + x) * 4] = 250; // значок
            }
        }
        assert_eq!(empty_runs(&px, false), vec![(0, 150), (180, 400)]);
        let mut turned = Pixels { w: h, h: w, data: vec![40; w * h * 4] };
        for y in 150..180 {
            for x in 10..30 {
                turned.data[(y * h + x) * 4] = 250;
            }
        }
        assert_eq!(empty_runs(&turned, true), vec![(0, 150), (180, 400)]);
    }
}
