//! TuneStrip. Один exe: запущен из папки установки - полоска, из любого другого места - установщик.
#![windows_subsystem = "windows"]
#![allow(clippy::too_many_arguments)]

mod bar;
mod config;
mod gfx;
mod link;
mod media;
mod settings;
mod setup;
mod sys;
mod ui;

use setup::{Mode, Setup};
use std::rc::Rc;
use windows::core::Result;
use windows::Win32::System::Com::*;
use windows::Win32::System::Threading::{GetCurrentProcess, TerminateProcess};
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::WindowsAndMessaging::*;

fn main() -> Result<()> {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_SYSTEM_AWARE);
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
    let arg = std::env::args().nth(1).unwrap_or_default();
    let installed = std::env::current_exe().map_or(false, |e| sys::same_file(&e, &sys::installed_exe()));
    let mode = match arg.as_str() {
        "--uninstall" => Some(Mode::Uninstall),
        "--repair" => Some(Mode::Repair),
        "--bar" => None,
        _ if installed => None,
        _ => Some(Mode::Install),
    };
    let g = Rc::new(gfx::Gfx::new()?);
    if let Some(mode) = mode {
        ui::show(g, "TuneStrip", Box::new(Setup::new(mode)), true)?;
    } else {
        // щёлкнули по ярлыку, а не автозапуск: заодно открываем плеер
        if arg != "--autostart" {
            let on = config::services();
            let open = |i: usize| if i == 0 { bar::spotify_open() } else { media::is_open(i) };
            if !(0..3).any(|i| on[i] && open(i)) {
                bar::open_player(on.iter().position(|x| *x).unwrap_or(0));
            }
        }
        let Some(link) = link::start() else { return Ok(()) };
        if installed {
            sys::apply_autostart(config::flag("autostart", true));
        }
        settings::init(g.clone());
        bar::run(g, link)?;
    }
    unsafe {
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        // настройки уже записаны; Direct2D падает, если освобождать его при обычном выходе
        let _ = TerminateProcess(GetCurrentProcess(), 0);
    }
    Ok(())
}
