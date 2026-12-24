//! Omni Download Manager with windows drawn by Rust itself: no web pages, no browser engine.
#![cfg_attr(windows, windows_subsystem = "windows")]
// the tray and the single instance exist on Windows only
#![cfg_attr(not(windows), allow(dead_code))]

mod assets;
mod channel;
mod format;
mod look;
mod main_window;
mod native;
// shared with the Tauri version for as long as both exist
#[allow(dead_code)]
#[path = "../../src-tauri/src/platform.rs"]
mod platform;
#[path = "../../src-tauri/src/profile.rs"]
mod profile;
mod shell;
mod small;
mod theme;
mod thumbs;
mod ui;
mod view;

use std::{
    collections::HashMap,
    sync::{Arc, atomic::Ordering::Relaxed},
    time::Duration,
};

use gpui_kit::{
    AnyWindowHandle, App, AppContext, AsyncApp, Context, QuitMode, Task, Window, px, size,
};
use main_window::{MainWindow, options::Tab};
use odm_core::View;
use shell::{Command, Shell};
use small::{InfoWindow, Open, PairWindow, ProgressWindow, open_info, open_pair, open_progress};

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

fn open_main(core: Arc<Shell>, cx: &mut App) -> Task<gpui_kit::Result<Open<MainWindow>>> {
    let least = size(px(900.), px(560.));
    let mut best = size(px(1240.), px(760.));
    // small screens: leave room for the taskbar
    if let Some(screen) = cx.primary_display() {
        let room = screen.bounds().size;
        best.width = best.width.min(room.width - px(24.)).max(least.width);
        best.height = best.height.min(room.height - px(72.)).max(least.height);
    }
    let options = look::options(channel::NAME, best, Some(least), cx);
    gpui_kit::open_window(options, cx, move |window, cx| {
        cx.new(|cx| MainWindow::new(core, window, cx))
    })
}

/// The windows that are open now. A closed one gives its memory back.
struct Windows {
    core: Arc<Shell>,
    main: Option<Open<MainWindow>>,
    infos: Vec<Open<InfoWindow>>,
    /// by the id of the download
    progress: HashMap<String, Open<ProgressWindow>>,
    pair: Option<Open<PairWindow>>,
}

/// False when the window is closed.
fn update<V: 'static>(
    (window, view): &Open<V>,
    cx: &mut AsyncApp,
    f: impl FnOnce(&mut V, &mut Window, &mut Context<V>),
) -> bool {
    window
        .update(cx, |_, window, cx| {
            view.update(cx, |v, cx| f(v, window, cx))
        })
        .is_ok()
}

/// Some calls to Windows handle other messages before they return, and those can bring us here while the
/// app is still in use further up. Every window would then look closed, so wait until it is free.
async fn until_free(any: AnyWindowHandle, cx: &mut AsyncApp) {
    while let Err(e) = any.update(cx, |_, _, _| {}) {
        if !e.is::<std::cell::BorrowMutError>() {
            return;
        }
        cx.background_executor()
            .timer(Duration::from_millis(5))
            .await;
    }
}

impl Windows {
    fn in_main(
        &mut self,
        cx: &mut AsyncApp,
        f: impl FnOnce(&mut MainWindow, &mut Window, &mut Context<MainWindow>),
    ) -> bool {
        let there = self.main.as_ref().is_some_and(|w| update(w, cx, f));
        if !there {
            self.main = None;
        }
        there
    }

    async fn show_main(&mut self, cx: &mut AsyncApp) {
        if !self.in_main(cx, |_, window, _| native::bring_to_front(window)) {
            let core = self.core.clone();
            self.main = cx.update(|cx| open_main(core, cx)).await.ok();
        }
    }

    async fn show_progress(&mut self, id: String, cx: &mut AsyncApp) {
        if let Some(w) = self.progress.get(&id)
            && update(w, cx, |_, window, _| native::bring_to_front(window))
        {
            return;
        }
        let Some(item) = self.core.manager.get(&id) else {
            return;
        };
        let core = self.core.clone();
        if let Ok(w) = cx.update(|cx| open_progress(core, item, cx)).await {
            self.progress.insert(id, w);
        }
    }

    async fn show_pair(&mut self, cx: &mut AsyncApp) {
        let front = |w| update(w, cx, |_, window, _| native::bring_to_front(window));
        if self.pair.as_ref().is_some_and(front) {
            return;
        }
        if let Some(who) = self.core.pairing.pending() {
            let core = self.core.clone();
            self.pair = cx.update(|cx| open_pair(core, who, cx)).await.ok();
        }
    }

    fn list_changed(&mut self, cx: &mut AsyncApp) {
        self.in_main(cx, |w, _, cx| w.reload(cx));
        let m = self.core.manager.clone();
        self.progress.retain(|id, w| {
            let item = m.get(id);
            update(w, cx, |w, window, cx| w.show(item, window, cx))
        });
    }

    fn progressed(&mut self, list: Vec<View>, speed: f64, cx: &mut AsyncApp) {
        for v in &list {
            if let Some(w) = self.progress.get(&v.id)
                && !update(w, cx, |w, window, cx| w.show(Some(v.clone()), window, cx))
            {
                self.progress.remove(&v.id);
            }
        }
        self.in_main(cx, |w, _, cx| w.progress(list, speed, cx));
    }

    fn look(&mut self, cx: &mut AsyncApp) {
        self.in_main(cx, |w, window, cx| w.look(window, cx));
        self.infos
            .retain(|w| update(w, cx, |w, window, cx| w.look(window, cx)));
        self.progress
            .retain(|_, w| update(w, cx, |w, window, cx| w.look(window, cx)));
        self.pair
            .take_if(|w| !update(w, cx, |w, window, cx| w.look(window, cx)));
    }
}

/// Handles everything that comes from outside the windows, for as long as ODM runs.
async fn serve(
    core: Arc<Shell>,
    tell: shell::Sender,
    commands: async_channel::Receiver<Command>,
    cx: &mut AsyncApp,
) {
    let tray = native::tray(tell);
    let mut w = Windows {
        core: core.clone(),
        main: None,
        infos: vec![],
        progress: HashMap::new(),
        pair: None,
    };
    if !std::env::args().any(|a| a == "--hidden") {
        w.show_main(cx).await;
    }
    while let Ok(command) = commands.recv().await {
        let small = w.progress.values().map(|w| w.0);
        if let Some(any) = w.main.iter().map(|w| w.0).chain(small).next() {
            until_free(any, cx).await;
        }
        let m = &core.manager;
        match command {
            Command::Show => w.show_main(cx).await,
            Command::ShowInfo(d) => {
                let core = core.clone();
                w.infos.retain(|w| update(w, cx, |_, _, _| {}));
                if let Ok(info) = cx.update(|cx| open_info(core, *d, cx)).await {
                    w.infos.push(info);
                }
            }
            Command::ShowProgress(id) => w.show_progress(id, cx).await,
            Command::CloseProgress(id) => {
                if let Some(w) = w.progress.remove(&id) {
                    update(&w, cx, |_, window, _| window.remove_window());
                }
            }
            Command::ShowPair => w.show_pair(cx).await,
            Command::ShowUpdates => {
                w.show_main(cx).await;
                w.in_main(cx, |w, window, cx| w.options(Tab::Updates, window, cx));
            }
            Command::Reveal(path) => cx.update(|cx| cx.reveal_path(&path)),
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
                w.list_changed(cx);
            }
            Command::Progress(list, speed) => w.progressed(list, speed, cx),
            Command::QueueChanged => w.list_changed(cx),
            Command::StateChanged => {
                w.in_main(cx, |w, _, cx| w.state_changed(cx));
            }
            Command::ThemeChanged => w.look(cx),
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
