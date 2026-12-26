//! Окно настроек. Всё меняется сразу, прямо на полоске.
use crate::config::{self, t};
use crate::gfx::*;
use crate::ui::{self, Action, Mouse, View, ACCENT};
use crate::media::NAMES;
use crate::{bar, setup, sys};
use serde_json::json;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{IsWindow, SetForegroundWindow};

const W: f32 = 340.0;
const X: f32 = 20.0;
const IN: f32 = W - 2.0 * X;
const SWATCHES: [&str; 7] = ["#2a2438", "#8e8e93", "#0a84ff", "#9b4dff", "#ff4da6", "#ff453a", "#30d158"];
const ROWS: f32 = 370.0;
const ROW: f32 = 32.0;
const COUNT: usize = 10;

thread_local! {
    static GFX: RefCell<Option<Rc<Gfx>>> = RefCell::new(None);
    static OPEN: Cell<isize> = Cell::new(0);
}

pub fn init(g: Rc<Gfx>) {
    GFX.with(|x| *x.borrow_mut() = Some(g));
}

pub fn is_open() -> bool {
    let h = HWND(OPEN.with(|o| o.get()) as *mut _);
    unsafe { !h.0.is_null() && IsWindow(h).as_bool() }
}

pub fn open() {
    if is_open() {
        unsafe {
            let _ = SetForegroundWindow(HWND(OPEN.with(|o| o.get()) as *mut _));
        }
        return;
    }
    let Some(g) = GFX.with(|x| x.borrow().clone()) else { return };
    let view = Settings { active: None, knobs: [None; 7] };
    if let Ok(h) = ui::show(g, "TuneStrip", Box::new(view), false) {
        OPEN.with(|o| o.set(h.0 as isize));
    }
}

struct Settings {
    /// Какой ползунок тащим.
    active: Option<usize>,
    /// Где сейчас кружки переключателей (для плавности).
    knobs: [Option<f32>; 7],
}

/// Настройка, обычное значение, от, до, шаг, место в окне.
const SLIDERS: [(&str, f32, f32, f32, f32, f32); 4] = [
    ("size", 100.0, 60.0, 200.0, 5.0, 146.0),
    ("text_size", 100.0, 80.0, 160.0, 5.0, 186.0),
    ("opacity", 30.0, 0.0, 100.0, 1.0, 226.0),
    ("blur", 10.0, 0.0, 30.0, 1.0, 266.0),
];
const TOGGLES: [(&str, bool); 7] =
    [("cover_color", true), ("cover_back", true), ("dock", false), ("dock_hide", true), ("on_screenshots", false), ("autostart", true), ("locked", true)];
const COLORS: [&str; 3] = ["text", "buttons", "slider"];

fn close() -> R {
    r(W - X - 26.0, 17.0, 26.0, 26.0)
}
fn segments(i: usize) -> R {
    let bottom = ROWS + ROW * COUNT as f32 + 56.0;
    if i == 2 {
        return r(X, bottom, IN / 2.0 + 10.0, 34.0);
    }
    r(X, [56.0, 98.0][i], IN, 34.0)
}
fn reset() -> R {
    r(X + IN / 2.0 + 18.0, ROWS + ROW * COUNT as f32 + 56.0, IN / 2.0 - 18.0, 34.0)
}
fn service(i: usize) -> R {
    let w = [84.0, 112.0, 92.0];
    r(X + w[..i].iter().sum::<f32>() + 6.0 * i as f32, ROWS + ROW * COUNT as f32 + 13.0, w[i], 34.0)
}
fn swatch(i: usize) -> R {
    r(X + i as f32 * (IN - 28.0) / 7.0, 328.0, 28.0, 28.0)
}
fn row(i: usize) -> R {
    r(X, ROWS + ROW * i as f32, IN, ROW)
}
fn slider(i: usize) -> R {
    r(X, SLIDERS[i].5 + 18.0, IN, 22.0)
}

impl Settings {
    fn chosen(&self, i: usize) -> bool {
        // true = выбрана правая половина
        match i {
            0 => !config::glass(),
            1 => bar::is_vertical(),
            _ => config::russian(),
        }
    }

    fn slide(&self, i: usize, p: (f32, f32)) {
        let b = slider(i);
        let share = ((p.0 - b.x - 8.0) / (b.w - 16.0)).clamp(0.0, 1.0);
        let (key, _, min, max, step, _) = SLIDERS[i];
        config::put(key, json!((((min + share * (max - min)) / step).round() * step) as i64));
    }
}

impl View for Settings {
    fn size(&self) -> (f32, f32) {
        (W, ROWS + ROW * COUNT as f32 + 106.0)
    }

    fn paint(&mut self, p: &Painter, m: &Mouse) {
        let white = Rgba::WHITE;
        let dim = white.a(0.62);
        p.text(t("Settings", "Настройки"), r(X, 16.0, 220.0, 28.0), 18.0, true, Align::Left, white);
        ui::close_button(p, close(), m);

        let names = [
            ("Liquid Glass", t("Plain", "Обычный")),
            (t("Horizontal", "Горизонтально"), t("Vertical", "Вертикально")),
            ("English", "Русский"),
        ];
        for (i, (a, b)) in names.iter().enumerate() {
            let s = segments(i);
            // на панели задач направление выбирает сама панель
            let auto = i == 1 && config::flag("dock", false);
            let (white, dim) = if auto { (white.a(0.4), white.a(0.25)) } else { (white, dim) };
            p.rrect(s, 11.0, Rgba::BLACK.a(0.3));
            let right = self.chosen(i);
            let half = |k: bool| r(s.x + if k { s.w / 2.0 } else { 0.0 }, s.y, s.w / 2.0, s.h);
            p.rrect(half(right).inset(3.0), 8.0, white.a(0.17));
            p.border(half(right).inset(3.0), 8.0, 1.0, white.a(0.12));
            for (k, text) in [(false, a), (true, b)] {
                let c = if k == right { white } else { dim };
                p.text(text, half(k), 13.0, k == right, Align::Center, c);
            }
        }

        let titles = [t("Size", "Размер"), t("Text size", "Размер текста"), t("Background density", "Плотность фона"), t("Blur", "Размытие")];
        for (i, (key, default, min, max, _, y)) in SLIDERS.iter().enumerate() {
            let v = config::number(key, *default, *max).max(*min);
            p.text(titles[i], r(X, *y, IN, 16.0), 13.0, false, Align::Left, white.a(0.9));
            p.text(&format!("{}{}", v as i32, if i < 2 { "%" } else { "" }), r(X, *y, IN, 16.0), 13.0, true, Align::Right, dim);
            let b = slider(i);
            let cy = b.y + b.h / 2.0;
            let (a, z) = (b.x + 8.0, b.x + b.w - 8.0);
            let k = a + (z - a) * (v - min) / (max - min);
            let hot = m.over(b) || self.active == Some(i);
            p.line((a, cy), (z, cy), 5.0, white.a(0.14));
            p.line((a, cy), (k, cy), 5.0, Rgba::hex(ACCENT));
            p.circle(k, cy + 1.0, if hot { 9.0 } else { 8.0 }, Rgba::BLACK.a(0.35));
            p.circle(k, cy, if hot { 8.5 } else { 7.5 }, white);
        }

        p.text(t("Background color", "Цвет фона"), r(X, 307.0, IN, 16.0), 13.0, false, Align::Left, white.a(0.9));
        let back = config::color("back");
        for i in 0..8 {
            let b = swatch(i);
            let (x, y) = b.center();
            let grow = if m.over(b) { 1.0 } else { 0.0 };
            let custom = !SWATCHES.contains(&back.as_str());
            // пока цвет берётся из обложки, ни один кружок не выбран
            let on = !config::flag("cover_back", true) && SWATCHES.get(i).map_or(custom, |s| *s == back);
            if on {
                p.circle(x, y, 14.5, white);
                p.circle(x, y, 12.5, Rgba::hex("#1b1923"));
            }
            let size = if on { 10.5 } else { 11.5 + grow };
            match SWATCHES.get(i) {
                Some(s) => p.circle(x, y, size, Rgba::hex(s).mix(white, if i == 0 { 0.12 } else { 0.0 })),
                None => {
                    p.circle(x, y, size, if custom { Rgba::hex(&back) } else { white.a(0.14) });
                    p.line((x - 4.0, y), (x + 4.0, y), 1.6, white);
                    p.line((x, y - 4.0), (x, y + 4.0), 1.6, white);
                }
            }
        }

        let card = r(X, ROWS, IN, ROW * COUNT as f32);
        p.rrect(card, 13.0, white.a(0.055));
        let rows = [
            t("Text color", "Цвет надписи"),
            t("Button color", "Цвет кнопок"),
            t("Slider color", "Цвет ползунков"),
            t("Progress color from cover", "Цвет трека из обложки"),
            t("Bar color from cover", "Цвет полоски из обложки"),
            t("Attach to the taskbar", "Прикрепить к панели задач"),
            t("Hide together with the taskbar", "Прятаться вместе с ней"),
            t("Visible in screenshots", "Видно на скриншотах"),
            t("Start with Windows", "Запускать вместе с Windows"),
            t("Lock position", "Не двигать мышкой"),
        ];
        for (i, text) in rows.iter().enumerate() {
            let b = row(i);
            let off = i == 6 && !config::flag("dock", false);
            let white = if off { white.a(0.4) } else { white };
            if m.over(b) && !off {
                p.rrect(b.inset(2.0), 11.0, white.a(0.06));
            }
            if i > 0 {
                p.line((b.x + 14.0, b.y), (b.x + b.w - 14.0, b.y), 0.6, white.a(0.08));
            }
            p.text(text, b.shift(14.0, 0.0), 13.0, false, Align::Left, white.a(0.92));
            let y = b.y + b.h / 2.0;
            if i < 3 {
                let chip = r(b.x + b.w - 46.0, y - 9.0, 32.0, 18.0);
                p.rrect(chip, 9.0, Rgba::hex(&config::color(COLORS[i])));
                p.border(chip, 9.0, 1.0, white.a(0.35));
            } else {
                let (key, default) = TOGGLES[i - 3];
                let to = if config::flag(key, default) { 1.0 } else { 0.0 };
                let k = self.knobs[i - 3].get_or_insert(to);
                *k += (to - *k) * 0.3;
                let pill = r(b.x + b.w - 50.0, y - 10.0, 36.0, 20.0);
                p.rrect(pill, 10.0, white.a(0.2).mix(Rgba::hex(ACCENT).a(if off { 0.35 } else { 1.0 }), *k));
                p.circle(pill.x + 10.0 + 16.0 * *k, y, 7.8, white);
            }
        }
        let on = config::services();
        for i in 0..3 {
            ui::chip(p, service(i), NAMES[i], on[i], m);
        }
        ui::button(p, reset(), t("Reset look", "Сбросить вид"), false, m);
    }

    fn press(&mut self, p: (f32, f32)) -> Action {
        for i in 0..SLIDERS.len() {
            if slider(i).has(p) {
                self.active = Some(i);
                self.slide(i, p);
                return Action::None;
            }
        }
        if p.1 < 50.0 && !close().has(p) {
            return Action::Move;
        }
        Action::None
    }

    fn drag(&mut self, p: (f32, f32)) {
        if let Some(i) = self.active {
            self.slide(i, p);
        }
    }

    fn release(&mut self, p: (f32, f32)) -> Action {
        if self.active.take().is_some() {
            config::save();
            return Action::None;
        }
        if close().has(p) {
            return Action::Close;
        }
        for i in 0..3 {
            let s = segments(i);
            if s.has(p) {
                let right = p.0 > s.x + s.w / 2.0;
                match i {
                    0 => config::set("style", json!(if right { "plain" } else { "glass" })),
                    1 if config::flag("dock", false) => {}
                    1 => bar::change_layout(right),
                    _ => config::set("lang", json!(if right { "ru" } else { "en" })),
                }
                return Action::None;
            }
        }
        for i in 0..8 {
            if swatch(i).has(p) {
                let Some(color) = SWATCHES.get(i) else { return Action::Color("back") };
                config::put("back", json!(color));
                config::put("grey", json!(i == 1));
                config::put("cover_back", json!(false));
                if i > 0 && config::number("opacity", 30.0, 100.0) < 40.0 {
                    config::put("opacity", json!(40)); // иначе цвет почти не видно
                }
                config::save();
                return Action::None;
            }
        }
        for i in 0..COUNT {
            if row(i).has(p) {
                if i < 3 {
                    return Action::Color(COLORS[i]);
                }
                let (key, default) = TOGGLES[i - 3];
                if key == "dock_hide" && !config::flag("dock", false) {
                    return Action::None;
                }
                config::set(key, json!(!config::flag(key, default)));
                if key == "autostart" {
                    sys::apply_autostart(config::flag(key, default));
                }
            }
        }
        for i in 0..3 {
            if service(i).has(p) {
                config::flip_service(i);
                // Spotify включили впервые: его ещё надо подключить
                if i == 0 && config::services()[0] && !setup::connected() {
                    sys::run_self("--repair");
                }
            }
        }
        if reset().has(p) {
            config::reset_look();
        }
        Action::None
    }
}
