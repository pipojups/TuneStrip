//! Красивое окно без рамки: общий каркас для настроек и установщика.
use crate::config;
use crate::gfx::*;
use crate::sys;
use serde_json::json;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::*;
use windows::Win32::UI::Controls::Dialogs::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const M: f32 = 18.0;
pub const ACCENT: &str = "#9384ff";

pub enum Action {
    None,
    Close,
    /// Таскать окно мышкой.
    Move,
    /// Спросить цвет и записать в эту настройку.
    Color(&'static str),
}

pub struct Mouse {
    pub at: Option<(f32, f32)>,
    pub down: bool,
}

impl Mouse {
    pub fn over(&self, b: R) -> bool {
        self.at.map_or(false, |p| b.has(p))
    }
}

pub trait View {
    fn size(&self) -> (f32, f32);
    fn paint(&mut self, p: &Painter, m: &Mouse);
    fn press(&mut self, _p: (f32, f32)) -> Action {
        Action::None
    }
    fn drag(&mut self, _p: (f32, f32)) {}
    fn release(&mut self, _p: (f32, f32)) -> Action {
        Action::None
    }
}

struct Host {
    g: Rc<Gfx>,
    view: Box<dyn View>,
    surface: Surface,
    mouse: Mouse,
    alpha: f32,
    quit: bool,
    dump: Option<String>,
}

thread_local! {
    static HOSTS: RefCell<HashMap<isize, Rc<RefCell<Host>>>> = RefCell::new(HashMap::new());
}

fn host(hwnd: HWND) -> Option<Rc<RefCell<Host>>> {
    HOSTS.with(|h| h.borrow().get(&(hwnd.0 as isize)).cloned())
}

impl Host {
    fn local(&self, lp: LPARAM) -> (f32, f32) {
        let (x, y) = sys::xy(lp);
        (x as f32 / self.surface.scale - M, y as f32 / self.surface.scale - M)
    }

    fn paint(&mut self, hwnd: HWND) {
        let (w, h) = self.view.size();
        let (view, mouse) = (&mut self.view, &self.mouse);
        self.surface.paint(&self.g, |p| {
            let b = r(0.0, 0.0, w, h);
            p.offset(M, M);
            for i in 0..12 {
                let d = 14.0 - i as f32;
                p.rrect(b.inset(-d).shift(0.0, 3.0), 18.0 + d, Rgba::BLACK.a(0.028));
            }
            p.rrect_grad(b, 18.0, (0.0, 0.0), (w * 0.4, h), &[
                (0.0, Rgba::hex("#2b2638")),
                (0.5, Rgba::hex("#1b1923")),
                (1.0, Rgba::hex("#14131a")),
            ]);
            p.border_grad(b, 18.0, 1.0, (0.0, 0.0), (w, h), &[
                (0.0, Rgba::WHITE.a(0.34)),
                (0.5, Rgba::WHITE.a(0.07)),
                (1.0, Rgba::WHITE.a(0.16)),
            ]);
            view.paint(p, mouse);
        });
        self.alpha = (self.alpha + 0.12).min(1.0);
        let mut b = RECT::default();
        unsafe {
            let _ = GetWindowRect(hwnd, &mut b);
        }
        self.surface.present(hwnd, b.left, b.top, (self.alpha * 255.0) as u8);
        if let Some(path) = &self.dump {
            self.surface.dump(path, None);
        }
    }
}

/// Открывает окно по центру экрана. quit: вместе с ним завершается программа.
pub fn show(g: Rc<Gfx>, title: &str, view: Box<dyn View>, quit: bool) -> Result<HWND> {
    unsafe {
        let instance = GetModuleHandleW(None)?;
        let class = WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: instance.into(),
            lpszClassName: w!("TuneStripPanel"),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            hIcon: LoadIconW(instance, PCWSTR(1 as *const u16)).unwrap_or_default(),
            ..Default::default()
        };
        RegisterClassW(&class);
        let (w, h) = view.size();
        let (w, h) = (w + 2.0 * M, h + 2.0 * M);
        // на маленьком экране окно ужимается, чтобы влезть целиком
        let scale = sys::scale().min(GetSystemMetrics(SM_CYSCREEN) as f32 / h);
        let surface = Surface::new(&g, w, h, scale)?;
        let (pw, ph) = ((w * scale) as i32, (h * scale) as i32);
        let x = (GetSystemMetrics(SM_CXSCREEN) - pw) / 2;
        let y = (GetSystemMetrics(SM_CYSCREEN) - ph) / 2;
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | if quit { WS_EX_APPWINDOW } else { WS_EX_TOPMOST | WS_EX_TOOLWINDOW },
            class.lpszClassName,
            &HSTRING::from(title),
            WS_POPUP | WS_SYSMENU | WS_MINIMIZEBOX,
            x,
            y.max(0),
            pw,
            ph,
            None,
            None,
            instance,
            None,
        )?;
        let dump = std::env::var("TUNESTRIP_DUMP_UI").ok();
        let mut h = Host { g, view, surface, mouse: Mouse { at: None, down: false }, alpha: 0.0, quit, dump };
        h.paint(hwnd);
        HOSTS.with(|m| m.borrow_mut().insert(hwnd.0 as isize, Rc::new(RefCell::new(h))));
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);
        SetTimer(hwnd, 1, 16, None);
        Ok(hwnd)
    }
}

fn pick_color(hwnd: HWND, key: &'static str) {
    let c = Rgba::hex(&config::color(key));
    let part = |v: f32| (v * 255.0).round() as u32;
    let mut custom = [COLORREF(0xffffff); 16];
    let mut cc = CHOOSECOLORW {
        lStructSize: std::mem::size_of::<CHOOSECOLORW>() as u32,
        hwndOwner: hwnd,
        rgbResult: COLORREF(part(c.0) | part(c.1) << 8 | part(c.2) << 16),
        lpCustColors: custom.as_mut_ptr(),
        Flags: CC_RGBINIT | CC_FULLOPEN,
        ..Default::default()
    };
    if unsafe { ChooseColorW(&mut cc) }.as_bool() {
        let v = cc.rgbResult.0;
        if key == "back" {
            config::put("grey", json!(false));
            config::put("cover_back", json!(false));
        }
        if key == "slider" {
            config::put("cover_color", json!(false));
        }
        config::set(key, json!(format!("#{:02x}{:02x}{:02x}", v & 255, v >> 8 & 255, v >> 16 & 255)));
    }
}

fn act(hwnd: HWND, action: Action) {
    unsafe {
        match action {
            Action::None => {}
            Action::Close => {
                let _ = DestroyWindow(hwnd);
            }
            Action::Move => {
                let _ = ReleaseCapture();
                SendMessageW(hwnd, WM_NCLBUTTONDOWN, WPARAM(HTCAPTION as usize), LPARAM(0));
            }
            Action::Color(key) => pick_color(hwnd, key),
        }
    }
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let Some(h) = host(hwnd) else { return DefWindowProcW(hwnd, msg, wp, lp) };
    match msg {
        WM_TIMER => {
            if let Ok(mut h) = h.try_borrow_mut() {
                h.paint(hwnd);
            }
        }
        WM_LBUTTONDOWN => {
            SetCapture(hwnd);
            let action = h.try_borrow_mut().map(|mut h| {
                let p = h.local(lp);
                h.mouse.down = true;
                h.view.press(p)
            });
            if let Ok(a) = action {
                if matches!(a, Action::Move) {
                    if let Ok(mut h) = h.try_borrow_mut() {
                        h.mouse.down = false;
                    }
                }
                act(hwnd, a);
            }
        }
        WM_MOUSEMOVE => {
            if let Ok(mut h) = h.try_borrow_mut() {
                let p = h.local(lp);
                h.mouse.at = Some(p);
                if h.mouse.down {
                    h.view.drag(p);
                }
            }
            let mut e = TRACKMOUSEEVENT {
                cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: hwnd,
                dwHoverTime: 0,
            };
            let _ = TrackMouseEvent(&mut e);
        }
        0x02A3 => {
            if let Ok(mut h) = h.try_borrow_mut() {
                h.mouse.at = None;
            }
        }
        WM_LBUTTONUP => {
            let _ = ReleaseCapture();
            let action = h.try_borrow_mut().map(|mut h| {
                let p = h.local(lp);
                if std::mem::take(&mut h.mouse.down) {
                    h.view.release(p)
                } else {
                    Action::None
                }
            });
            if let Ok(a) = action {
                act(hwnd, a);
            }
        }
        WM_KEYDOWN if wp.0 == VK_ESCAPE.0 as usize && !h.borrow().quit => {
            let _ = DestroyWindow(hwnd);
        }
        WM_DESTROY => {
            let _ = KillTimer(hwnd, 1);
            HOSTS.with(|m| m.borrow_mut().remove(&(hwnd.0 as isize)));
            if h.borrow().quit {
                PostQuitMessage(0);
            }
        }
        _ => return DefWindowProcW(hwnd, msg, wp, lp),
    }
    LRESULT(0)
}

// ---------- детали ----------
pub fn close_button(p: &Painter, b: R, m: &Mouse) {
    let (x, y) = b.center();
    p.circle(x, y, b.w / 2.0, Rgba::WHITE.a(if m.over(b) { 0.2 } else { 0.08 }));
    for k in [-1.0, 1.0] {
        p.line((x - 3.6, y - 3.6 * k), (x + 3.6, y + 3.6 * k), 1.5, Rgba::WHITE.a(0.85));
    }
}

pub fn button(p: &Painter, b: R, text: &str, main: bool, m: &Mouse) {
    let over = m.over(b);
    let b = if over && m.down { b.inset(1.0) } else { b };
    let radius = b.h / 2.0;
    if main {
        let c = Rgba::hex(ACCENT);
        let c = if over { c.mix(Rgba::WHITE, 0.16) } else { c };
        p.rrect_grad(b, radius, (0.0, b.y), (0.0, b.y + b.h), &[(0.0, c.mix(Rgba::WHITE, 0.18)), (1.0, c)]);
        p.text(text, b, 14.0, true, Align::Center, Rgba::hex("#0d0a1c"));
    } else {
        p.rrect(b, radius, Rgba::WHITE.a(if over { 0.16 } else { 0.08 }));
        p.text(text, b, 13.0, false, Align::Center, Rgba::WHITE.a(0.92));
    }
}

/// Кнопка, которая остаётся включённой.
pub fn chip(p: &Painter, b: R, text: &str, on: bool, m: &Mouse) {
    let hot = if m.over(b) { 0.06 } else { 0.0 };
    let accent = Rgba::hex(ACCENT);
    p.rrect(b, 11.0, if on { accent.a(0.2 + hot) } else { Rgba::WHITE.a(0.07 + hot) });
    p.border(b, 11.0, 1.0, if on { accent.a(0.9) } else { Rgba::WHITE.a(0.1) });
    p.text(text, b, 12.5, on, Align::Center, Rgba::WHITE.a(if on { 1.0 } else { 0.62 }));
}

/// Логотип: плитка с кнопкой и волной.
pub fn logo(p: &Painter, b: R) {
    p.rrect_grad(b, b.w * 0.28, (b.x, b.y), (b.x + b.w, b.y + b.h), &[
        (0.0, Rgba::hex("#b08cff")),
        (1.0, Rgba::hex("#4f6bff")),
    ]);
    p.border(b, b.w * 0.28, 1.0, Rgba::WHITE.a(0.35));
    let (x, y) = b.center();
    for (i, h) in [0.14, 0.30, 0.20, 0.34, 0.12].iter().enumerate() {
        let x = x + (i as f32 - 2.0) * b.w * 0.14;
        p.line((x, y - b.h * h), (x, y + b.h * h), b.w * 0.075, Rgba::WHITE);
    }
}
