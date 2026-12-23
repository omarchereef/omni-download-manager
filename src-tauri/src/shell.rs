//! Connects the core to the desktop: notifications, tray, clipboard, updates and start-up.
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed},
    },
    time::Duration,
};

use odm_core::{
    AccountVault, App, AppConfig, Described, Event, Host, Manager, NewDownload, Paired, Scheduler,
    SettingsStore, Tools, Updater, ext_of, refresh_extension, serve,
};
use serde_json::{Value, json};
use tauri::{
    AppHandle, Emitter, Manager as _, State,
    menu::{MenuBuilder, MenuItemBuilder},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
};
use tauri_plugin_opener::OpenerExt;

use crate::{
    channel::{self, NAME, REPO, SHORT},
    platform, windows,
};

pub struct Shell {
    pub core: Arc<App>,
    pub updater: Arc<Updater>,
    pub data: PathBuf,
    pub resources: PathBuf,
    pub quitting: AtomicBool,
    /// 0 = the browser API has no port
    pub port: AtomicU32,
    /// downloads that wait for an answer in a "Download file info" window
    pub asked: Mutex<HashMap<String, Described>>,
    pub next_window: AtomicU64,
    pub thumbs: tokio::sync::Semaphore,
    list_waiting: AtomicBool,
    colours: Mutex<Value>,
}

pub fn of(app: &AppHandle) -> State<'_, Shell> {
    app.state::<Shell>()
}

/// Work for the async side, from any thread.
pub fn spawn(work: impl Future<Output = ()> + Send + 'static) {
    tauri::async_runtime::spawn(work);
}

struct Desktop(AppHandle);

impl Host for Desktop {
    fn notify(&self, title: &str, body: &str) {
        platform::notify(title, body, || {});
    }
    fn show_main(&self) {
        windows::show_main(&self.0);
    }
    fn show_info(&self, d: Described) {
        windows::show_info(&self.0, d);
    }
    fn show_progress(&self, id: &str) {
        windows::show_progress(&self.0, id);
    }
    fn ask_pair(&self, who: Paired) {
        let title = format!("Connect {} to ODM?", who.browser);
        // the question can open behind the browser
        self.notify(&title, "Answer in the ODM window.");
        windows::show_pair(&self.0);
    }
    fn quit(&self) {
        quit(&self.0);
    }
}

pub fn data_dir() -> PathBuf {
    // for automatic tests
    if let Some(dir) = std::env::var_os("ODM_DATA_DIR") {
        return dir.into();
    }
    dirs::config_dir()
        .expect("every account has a settings folder")
        .join(SHORT)
}

fn resources_dir() -> PathBuf {
    let exe = std::env::current_exe().unwrap_or_default();
    let installed = exe.parent().unwrap_or(Path::new("")).join("resources");
    if installed.exists() || !cfg!(debug_assertions) {
        installed
    } else {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
    }
}

/// The first start of a test build: takes a copy of the real ODM's settings and finished downloads. The real
/// ODM's files are only read. Unfinished downloads stay there: two programs must not write one file.
fn copy_from_real_odm(data: &Path) -> Option<PathBuf> {
    if !channel::BETA || data.exists() {
        return None;
    }
    let real =
        std::env::var_os("ODM_REAL_DIR").map_or_else(|| data.with_file_name("ODM"), PathBuf::from);
    let text = fs::read(real.join("settings.json")).ok()?;
    let mut s: Value = serde_json::from_slice(&text).ok()?;
    let map = s.as_object_mut()?;
    map.remove("pairedBrowsers");
    map.remove("scheduler");
    map.insert("startWithWindows".into(), false.into());
    fs::create_dir_all(data).ok()?;
    fs::write(data.join("settings.json"), s.to_string()).ok()?;
    // the media engine is big: the same files get a second name instead of a copy
    let tools = data.join("tools");
    let _ = fs::create_dir_all(&tools);
    for name in ["yt-dlp", "ffmpeg", "ffprobe", "deno"] {
        let name = format!("{name}{}", std::env::consts::EXE_SUFFIX);
        let _ = fs::hard_link(real.join("tools").join(&name), tools.join(&name));
    }
    Some(real.join("downloads.json"))
}

pub fn start(app: &AppHandle) -> Result<(), String> {
    let data = data_dir();
    let imported = copy_from_real_odm(&data);
    fs::create_dir_all(&data).map_err(|e| format!("{}: {e}", data.display()))?;
    platform::prepare_notifications(&data);
    if !channel::BETA {
        platform::take_over_autostart();
    }

    let downloads = dirs::download_dir()
        .or_else(dirs::home_dir)
        .unwrap_or_else(|| data.clone());
    let settings = Arc::new(SettingsStore::load(&data, downloads));
    let tools = Arc::new(Tools::new(data.join("tools")));
    let handle = app.clone();
    let manager = Manager::new(
        &data,
        settings.clone(),
        tools.clone(),
        Box::new(AccountVault::new(&data)),
        Box::new(|p| trash::delete(p).map_err(|e| e.to_string())),
        Box::new(move |e| on_event(&handle, e)),
    );
    if let Some(list) = imported {
        manager.import_completed(&list);
    }
    let host: Arc<dyn Host> = Arc::new(Desktop(app.clone()));
    let version = app.package_info().version.to_string();
    let config = AppConfig {
        version: version.clone(),
    };
    let core = Arc::new(App::new(
        config,
        settings.clone(),
        manager.clone(),
        tools,
        host.clone(),
    ));
    let handle = app.clone();
    let api = std::env::var("ODM_UPDATE_API").unwrap_or("https://api.github.com".into());
    let updater = Arc::new(Updater::new(
        &api,
        REPO,
        &version,
        data.join("update"),
        Box::new(move |s| {
            let _ = handle.emit("update-state", s);
        }),
    ));
    let scheduler = Arc::new(Scheduler::new(manager.clone(), settings.clone(), host));
    app.manage(Shell {
        core: core.clone(),
        updater,
        resources: resources_dir(),
        data,
        quitting: AtomicBool::new(false),
        port: AtomicU32::new(0),
        asked: Mutex::default(),
        next_window: AtomicU64::new(1),
        thumbs: tokio::sync::Semaphore::new(2),
        list_waiting: AtomicBool::new(false),
        colours: Mutex::new(Value::Null),
    });
    app.manage(scheduler.clone());

    spawn(manager.run());
    spawn(scheduler.run());
    apply_theme(app);
    tray(app).map_err(|e| e.to_string())?;
    if !std::env::args().any(|a| a == "--hidden") {
        windows::show_main(app);
    }
    let handle = app.clone();
    spawn(async move {
        let port = settings.get().port;
        let port = serve(core, port).await.unwrap_or(0);
        of(&handle).port.store(port.into(), Relaxed);
        let _ = handle.emit("port", port);
    });
    let handle = app.clone();
    spawn(async move {
        let shell = of(&handle);
        if refresh_extension(&shell.resources, &shell.data) {
            platform::notify(
                "Browser extension updated",
                "Reload ODM on your browser’s extensions page (or restart the browser), then choose Allow.",
                || {},
            );
        }
    });
    spawn(watch_clipboard(app.clone()));
    spawn(watch_updates(app.clone()));
    Ok(())
}

// ---------- what happens in the list ----------
fn on_event(app: &AppHandle, e: Event) {
    match e {
        Event::Changed => list_changed(app),
        Event::Progress(list, speed) => {
            let _ = app.emit("progress", json!({ "list": list, "speed": speed }));
        }
        Event::Queue(running) => {
            let _ = app.emit("queue", running);
        }
        Event::QueueDone => {
            if let Some(s) = app.try_state::<Arc<Scheduler>>() {
                s.queue_done();
            }
        }
        Event::Completed(v) => {
            let Some(shell) = app.try_state::<Shell>() else {
                return;
            };
            let s = shell.core.settings.get().clone();
            if s.notify_on_complete {
                let (app, path) = (app.clone(), v.save_path);
                platform::notify("Download complete", &v.file_name, move || {
                    let _ = app.opener().reveal_item_in_dir(&path);
                });
            }
            if s.close_progress_on_complete {
                let app = app.clone();
                spawn(async move {
                    tokio::time::sleep(Duration::from_millis(1500)).await;
                    windows::close_progress(&app, &v.id);
                });
            }
        }
        Event::Failed(v) => {
            let text = format!("{}\n{}", v.file_name, v.error);
            platform::notify("Download failed", &text, || {});
        }
    }
}

/// Many changes in a short time are sent to the windows as one.
fn list_changed(app: &AppHandle) {
    let Some(shell) = app.try_state::<Shell>() else {
        return;
    };
    if shell.list_waiting.swap(true, Relaxed) {
        return;
    }
    let app = app.clone();
    spawn(async move {
        tokio::time::sleep(Duration::from_millis(120)).await;
        let shell = of(&app);
        shell.list_waiting.store(false, Relaxed);
        let m = &shell.core.manager;
        if !app.webview_windows().is_empty() {
            let _ = app.emit("items", m.list());
        }
        let n = m.active_count();
        if let Some(t) = app.tray_by_id("main") {
            let _ = t.set_tooltip(Some(if n > 0 {
                format!("ODM — {n} downloading")
            } else {
                NAME.into()
            }));
        }
        platform::keep_awake(n > 0 && shell.core.settings.get().prevent_sleep);
    });
}

fn tray(app: &AppHandle) -> tauri::Result<()> {
    let item = |id: &str, text: &str| MenuItemBuilder::with_id(id, text).build(app);
    let menu = MenuBuilder::new(app)
        .item(&item("open", "Open ODM")?)
        .separator()
        .item(&item("queue", "Start queue")?)
        .item(&item("pause", "Pause all")?)
        .separator()
        .item(&item("exit", "Exit")?)
        .build()?;
    TrayIconBuilder::with_id("main")
        .icon(tauri::include_image!("../assets/tray.png"))
        .tooltip(NAME)
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, e| {
            let (app, id) = (app.clone(), e.id().0.clone());
            spawn(async move {
                let m = &of(&app).core.manager;
                match id.as_str() {
                    "open" => windows::show_main(&app),
                    "queue" => m.start_queue(),
                    "pause" => m.pause_all(),
                    "exit" => quit(&app),
                    _ => {}
                }
            });
        })
        .on_tray_icon_event(|tray, e| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = e
            {
                let app = tray.app_handle().clone();
                spawn(async move { windows::show_main(&app) });
            }
        })
        .build(app)?;
    Ok(())
}

pub fn quit(app: &AppHandle) {
    if of(app).quitting.swap(true, Relaxed) {
        return;
    }
    let app = app.clone();
    spawn(async move {
        of(&app).core.manager.shutdown().await;
        app.exit(0);
    });
}

// ---------- colours ----------
pub fn is_dark(app: &AppHandle) -> bool {
    match of(app).core.settings.get().theme.as_str() {
        "dark" => true,
        "light" => false,
        _ => platform::system_is_dark(),
    }
}

pub fn apply_theme(app: &AppHandle) {
    app.set_theme(match of(app).core.settings.get().theme.as_str() {
        "dark" => Some(tauri::Theme::Dark),
        "light" => Some(tauri::Theme::Light),
        _ => None,
    });
    send_colours(app);
}

/// Tells the windows about a new theme or accent colour.
pub fn send_colours(app: &AppHandle) {
    let Some(shell) = app.try_state::<Shell>() else {
        return;
    };
    let now = json!({ "dark": is_dark(app), "accent": platform::accent() });
    let last = std::mem::replace(
        &mut *shell.colours.lock().expect("no panics while locked"),
        now.clone(),
    );
    if last != now {
        windows::set_backdrop(app, now["dark"] == true);
        let _ = app.emit("theme", &now);
        let _ = app.emit("accent", &now["accent"]);
    }
}

// ---------- in the background ----------
const WATCHED: [&str; 24] = [
    "zip", "rar", "7z", "exe", "msi", "mp4", "mkv", "mp3", "pdf", "iso", "apk", "glb", "fbx",
    "obj", "blend", "docx", "xlsx", "pptx", "doc", "flac", "wav", "mov", "avi", "xls",
];

async fn watch_clipboard(app: AppHandle) {
    let mut last = None;
    loop {
        tokio::time::sleep(Duration::from_millis(1500)).await;
        if !of(&app).core.settings.get().clipboard_watch {
            last = None;
            continue;
        }
        let text = platform::read_clipboard().trim().to_string();
        let before = last.replace(text.clone());
        // what was there before ODM looked for the first time is not new
        if before.is_none_or(|b| b == text) || text.contains(char::is_whitespace) {
            continue;
        }
        let path = text.split(['?', '#']).next().unwrap_or("");
        let web = text.starts_with("http://") || text.starts_with("https://");
        if web && WATCHED.contains(&ext_of(path).as_str()) {
            let d = NewDownload {
                url: text,
                ..NewDownload::default()
            };
            let _ = of(&app).core.incoming(d, true, false).await;
        }
    }
}

async fn watch_updates(app: AppHandle) {
    let mut told = String::new();
    tokio::time::sleep(Duration::from_secs(8)).await;
    loop {
        if of(&app).core.settings.get().auto_check_updates {
            let state = of(&app).updater.check().await;
            if let ("available", Some(r)) = (state.status, state.latest)
                && r.version != told
            {
                told.clone_from(&r.version);
                let title = format!("ODM {} is available", r.version);
                let app = app.clone();
                platform::notify(&title, "Click to see what’s new and update.", move || {
                    let app = app.clone();
                    spawn(async move {
                        windows::show_main(&app);
                        tokio::time::sleep(Duration::from_millis(1200)).await;
                        let _ = app.emit("open-updates", true);
                    });
                });
            }
        }
        tokio::time::sleep(Duration::from_secs(3600)).await;
    }
}
