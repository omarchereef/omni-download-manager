//! The main window and the small ones (file info, progress, "connect this browser?").
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use odm_core::Described;
use tauri::{
    AppHandle, LogicalSize, Manager as _, WebviewUrl, WebviewWindow, WebviewWindowBuilder, Window,
    utils::config::WindowEffectsConfig,
    webview::PageLoadEvent,
    window::{Color, Effect, EffectsBuilder},
};

use crate::{
    channel::{BETA, NAME},
    platform, shell,
};

struct Look<'a> {
    label: &'a str,
    page: &'a str,
    size: (f64, f64),
    main: bool,
    on_top: bool,
}

const MIN_MAIN: (f64, f64) = (900.0, 560.0);

/// Must not run on the main thread, except while the app starts.
fn open(app: &AppHandle, look: &Look) {
    let mut size = look.size;
    if look.main
        && let Ok(Some(m)) = app.primary_monitor()
    {
        // small screens: leave room for the taskbar
        let screen = m.work_area().size.to_logical::<f64>(m.scale_factor());
        size = (
            size.0.min(screen.width - 24.0).max(MIN_MAIN.0),
            size.1.min(screen.height - 24.0).max(MIN_MAIN.1),
        );
    }
    let url = WebviewUrl::App(look.page.into());
    let mut b = WebviewWindowBuilder::new(app, look.label, url)
        .title(NAME)
        .inner_size(size.0, size.1)
        .decorations(false)
        .shadow(true)
        .visible(false)
        .resizable(look.main)
        .maximizable(look.main)
        .always_on_top(look.on_top)
        .center()
        // links and pictures can be dropped on the page
        .disable_drag_drop_handler()
        .initialization_script(include_str!("bridge.js"))
        // only ODM's own pages, whatever happens inside them
        .on_navigation(|u| u.scheme() == "tauri" || matches!(u.host_str(), Some("tauri.localhost")))
        .on_page_load(|w, e| {
            if e.event() == PageLoadEvent::Finished {
                let _ = w.show();
                let _ = w.set_focus();
            }
        });
    if look.main {
        b = b.min_inner_size(MIN_MAIN.0, MIN_MAIN.1);
    } else {
        // some systems give windows of a fixed size their own default size
        b = b
            .min_inner_size(look.size.0, look.size.1)
            .max_inner_size(look.size.0, look.size.1);
    }
    let test = |what: &str| BETA && std::env::var("ODM_TEST_LOOK").is_ok_and(|v| v.contains(what));
    b = if platform::is_win11() && !test("opaque") {
        b.transparent(true).effects(backdrop(shell::is_dark(app)))
    } else if shell::is_dark(app) {
        b.background_color(Color(0x20, 0x20, 0x20, 255))
    } else {
        b.background_color(Color(0xf3, 0xf3, 0xf3, 255))
    };
    // lets test/e2e/windows.js use the windows of a test build like a person would
    if BETA && let Ok(port) = std::env::var("ODM_TEST_PORT") {
        b = b.additional_browser_args(&format!("--remote-debugging-port={port}"));
    }
    match b.build() {
        #[cfg(windows)]
        Ok(w) if test("frame") => {
            if let Ok(h) = w.hwnd() {
                platform::extend_frame(h.0, false);
            }
        }
        Ok(_) => {}
        Err(e) => eprintln!("The window {} could not be opened: {e}", look.label),
    }
}

/// Windows 11's Mica. It does not follow the theme chosen in ODM by itself.
fn backdrop(dark: bool) -> WindowEffectsConfig {
    let mica = if dark {
        Effect::MicaDark
    } else {
        Effect::MicaLight
    };
    EffectsBuilder::new().effect(mica).build()
}

pub fn set_backdrop(app: &AppHandle, dark: bool) {
    if platform::is_win11() {
        for w in app.webview_windows().values() {
            let _ = w.set_effects(backdrop(dark));
        }
    }
}

/// False when the window is dark but white shows through its pages.
pub fn has_backdrop(w: &WebviewWindow) -> bool {
    static MISSING: AtomicBool = AtomicBool::new(false);
    if !platform::is_win11() || !shell::is_dark(w.app_handle()) || MISSING.load(Relaxed) {
        return !MISSING.load(Relaxed);
    }
    if !w.is_visible().unwrap_or(false) || w.is_minimized().unwrap_or(true) {
        return true;
    }
    let (Ok(at), Ok(size)) = (w.inner_position(), w.inner_size()) else {
        return true;
    };
    // the middle of the top edge: nothing is ever drawn there
    let white = platform::screen_colour(at.x + size.width as i32 / 2, at.y + 4)
        .is_some_and(|rgb| rgb.iter().all(|c| *c > 200));
    MISSING.store(white, Relaxed);
    !white
}

/// Resizes a small window and keeps all of it on the screen.
pub fn resize(w: &WebviewWindow, size: LogicalSize<f64>) {
    // small windows have a fixed size, which has to move with it
    let _ = w.set_min_size(None::<LogicalSize<f64>>);
    let _ = w.set_max_size(None::<LogicalSize<f64>>);
    let _ = w.set_size(size);
    let (Ok(Some(m)), Ok(at)) = (w.current_monitor(), w.outer_position()) else {
        return;
    };
    let bottom = m.work_area().position.y + m.work_area().size.height as i32;
    let height = size.to_physical::<i32>(m.scale_factor()).height;
    let y = (bottom - height).max(m.work_area().position.y);
    if at.y > y {
        let _ = w.set_position(tauri::PhysicalPosition::new(at.x, y));
    }
}

/// True when the window was already there.
fn bring_back(app: &AppHandle, label: &str) -> bool {
    let Some(w) = app.get_webview_window(label) else {
        return false;
    };
    let _ = w.unminimize();
    let _ = w.show();
    let _ = w.set_focus();
    true
}

pub fn show_main(app: &AppHandle) {
    if !bring_back(app, "main") {
        open(
            app,
            &Look {
                label: "main",
                page: "renderer/index.html",
                size: (1240.0, 760.0),
                main: true,
                on_top: false,
            },
        );
    }
}

pub fn show_info(app: &AppHandle, d: Described) {
    let shell = shell::of(app);
    let token = shell.next_window.fetch_add(1, Relaxed).to_string();
    shell
        .asked
        .lock()
        .expect("no panics while locked")
        .insert(token.clone(), d);
    open(
        app,
        &Look {
            label: &format!("info-{token}"),
            page: &format!("renderer/newdl.html?t={token}"),
            size: (600.0, 372.0),
            main: false,
            on_top: true,
        },
    );
}

pub fn show_progress(app: &AppHandle, id: &str) {
    let label = format!("progress-{id}");
    if !bring_back(app, &label) {
        open(
            app,
            &Look {
                label: &label,
                page: &format!("renderer/progress.html?id={id}"),
                size: (560.0, 286.0),
                main: false,
                on_top: false,
            },
        );
    }
}

pub fn close_progress(app: &AppHandle, id: &str) {
    if let Some(w) = app.get_webview_window(&format!("progress-{id}")) {
        let _ = w.close();
    }
}

pub fn show_pair(app: &AppHandle) {
    if !bring_back(app, "pair") {
        open(
            app,
            &Look {
                label: "pair",
                page: "renderer/pair.html",
                size: (480.0, 272.0),
                main: false,
                on_top: true,
            },
        );
    }
}

pub fn closed(window: &Window) {
    let Some(shell) = window.try_state::<shell::Shell>() else {
        return;
    };
    if let Some(token) = window.label().strip_prefix("info-") {
        shell
            .asked
            .lock()
            .expect("no panics while locked")
            .remove(token);
    }
    // closed without an answer = no
    if window.label() == "pair"
        && let Some(p) = shell.core.pairing.pending()
    {
        shell.core.pairing.answer(&p.id, false);
    }
}

pub fn toggle_maximized(w: &WebviewWindow) {
    if w.is_maximized().unwrap_or(false) {
        let _ = w.unmaximize();
    } else {
        let _ = w.maximize();
    }
}
