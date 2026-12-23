//! Omni Download Manager with windows drawn by Rust itself: no web pages, no browser engine.
#![cfg_attr(windows, windows_subsystem = "windows")]
// the tray and the single instance exist on Windows only
#![cfg_attr(not(windows), allow(dead_code))]

mod assets;
mod channel;
mod format;
mod main_window;
mod native;
// shared with the Tauri version for as long as both exist
#[allow(dead_code)]
#[path = "../../src-tauri/src/platform.rs"]
mod platform;
#[path = "../../src-tauri/src/profile.rs"]
mod profile;
mod shell;
mod theme;

use std::sync::{Arc, atomic::Ordering::Relaxed};

use gpui_kit::{
    AnyWindowHandle, App, AppContext, AsyncApp, Bounds, Entity, QuitMode, Task, TitlebarOptions,
    WindowBackgroundAppearance, WindowBounds, WindowOptions, px, size,
};
use main_window::MainWindow;
use shell::Command;

/// Without a console, this file is the only trace of a crash.
fn keep_crash_log() {
    let usual = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let place = info.location().map(ToString::to_string).unwrap_or_default();
        let text = format!(
            "ODM {} stopped at {place}: {}\n",
            env!("CARGO_PKG_VERSION"),
            info.payload_as_str().unwrap_or("")
        );
        let _ = std::fs::write(profile::data_dir().join("crash.txt"), text);
        usual(info);
    }));
}

type Open = (AnyWindowHandle, Entity<MainWindow>);

fn open_main(
    core: Arc<odm_core::App>,
    tell: shell::Sender,
    cx: &mut App,
) -> Task<gpui_kit::Result<Open>> {
    let bounds = Bounds::centered(None, size(px(1240.), px(760.)), cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        window_min_size: Some(size(px(860.), px(520.))),
        titlebar: Some(TitlebarOptions {
            title: Some(channel::NAME.into()),
            appears_transparent: true,
            traffic_light_position: None,
        }),
        window_background: if platform::is_win11() {
            WindowBackgroundAppearance::MicaBackdrop
        } else {
            WindowBackgroundAppearance::Opaque
        },
        // progress in a window that is not in front is as smooth as in front
        inactive_frame_interval: None,
        ..WindowOptions::default()
    };
    gpui_kit::open_window(options, cx, move |window, cx| {
        cx.new(|cx| MainWindow::new(core, tell, window, cx))
    })
}

/// Handles everything that comes from outside the window, for as long as ODM runs.
async fn serve(
    core: Arc<odm_core::App>,
    tell: shell::Sender,
    commands: async_channel::Receiver<Command>,
    cx: &mut AsyncApp,
) {
    let tray = native::tray(tell.clone());
    let mut open: Option<Open> = None;
    if !std::env::args().any(|a| a == "--hidden") {
        open = cx
            .update(|cx| open_main(core.clone(), tell.clone(), cx))
            .await
            .ok();
    }
    while let Ok(command) = commands.recv().await {
        let m = &core.manager;
        match command {
            Command::Show => {
                let there = open.as_ref().is_some_and(|(w, _)| {
                    w.update(cx, |_, window, _| native::bring_to_front(window))
                        .is_ok()
                });
                if !there {
                    open = cx
                        .update(|cx| open_main(core.clone(), tell.clone(), cx))
                        .await
                        .ok();
                }
            }
            Command::StartQueue => m.start_queue(),
            Command::PauseAll => m.pause_all(),
            Command::Quit => {
                m.shutdown().await;
                cx.update(|cx| cx.quit());
                return;
            }
            Command::ListChanged => {
                shell::LIST_WAITING.store(false, Relaxed);
                let n = m.active_count();
                platform::keep_awake(n > 0 && core.settings.get().prevent_sleep);
                if let Some(t) = &tray {
                    let _ = t.set_tooltip(Some(if n > 0 {
                        format!("ODM — {n} downloading")
                    } else {
                        channel::NAME.to_string()
                    }));
                }
                update(&mut open, cx, |w, cx| w.reload(cx));
            }
            Command::Progress(list, speed) => {
                update(&mut open, cx, |w, cx| w.progress(list, speed, cx))
            }
            Command::QueueChanged => update(&mut open, cx, |w, cx| w.reload(cx)),
        }
    }
}

fn update(
    open: &mut Option<Open>,
    cx: &mut AsyncApp,
    f: impl FnOnce(&mut MainWindow, &mut gpui_kit::Context<MainWindow>),
) {
    if let Some((w, view)) = open {
        // a closed window gives its memory back
        if w.update(cx, |_, _, cx| view.update(cx, f)).is_err() {
            *open = None;
        }
    }
}

fn main() {
    keep_crash_log();
    let (tell, commands) = async_channel::unbounded();
    if !native::first_instance(tell.clone()) {
        return;
    }
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .expect("Windows can start threads");
    // the windows' thread may start work in the engine
    let _inside = runtime.enter();
    let core = shell::start(&tell).expect("the data folder can be made");
    gpui_kit::platform::application()
        .with_assets(assets::Assets)
        .with_quit_mode(QuitMode::Explicit)
        .run(move |cx| {
            gpui_kit::init(cx);
            cx.spawn(async move |cx| serve(core, tell, commands, cx).await)
                .detach();
        });
}
