//! Runs the engine and everything around it, and carries what happens there to the windows.
use std::{
    ops::Deref,
    path::{Path, PathBuf},
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, AtomicU16, Ordering::Relaxed},
    },
    time::Duration,
};

use odm_core::{
    AccountVault, App, AppConfig, Described, Event, Host, Manager, NewDownload, Paired, Scheduler,
    SettingsStore, Tools, Updater, View, ext_of, refresh_extension, serve,
};

use crate::{channel::REPO, platform, profile};

/// Sent to the thread that draws the windows, from any other.
pub enum Command {
    Show,
    /// "Download file info": asks before downloading
    ShowInfo(Box<Described>),
    ShowProgress(String),
    CloseProgress(String),
    ShowPair,
    ShowUpdates,
    Reveal(PathBuf),
    StartQueue,
    PauseAll,
    Quit,
    ListChanged,
    Progress(Vec<View>, f64),
    QueueChanged,
    /// the options, the media engine, the updates or the browser link
    StateChanged,
    ThemeChanged,
}
pub type Sender = async_channel::Sender<Command>;

/// A changed list is on its way to the window.
pub static LIST_WAITING: AtomicBool = AtomicBool::new(false);

pub struct Shell {
    core: Arc<App>,
    pub updater: Arc<Updater>,
    pub data: PathBuf,
    /// what is installed next to the program: the browser extensions
    pub resources: PathBuf,
    /// 0 = the browser link has no port
    pub port: AtomicU16,
    tell: Sender,
}

impl Deref for Shell {
    type Target = App;
    fn deref(&self) -> &App {
        &self.core
    }
}

impl Shell {
    pub fn tell(&self, c: Command) {
        let _ = self.tell.try_send(c);
    }

    /// From the options. The engine and Windows follow at once.
    pub fn save(self: &Arc<Self>, patch: serde_json::Value) -> Result<(), String> {
        let before = self.settings.get().clone();
        let now = self.settings.patch(patch)?;
        let manager = self.manager.clone();
        tokio::spawn(async move { manager.apply_settings().await });
        self.tell(Command::StateChanged);
        if now.theme != before.theme {
            self.tell(Command::ThemeChanged);
        }
        if now.start_with_windows != before.start_with_windows {
            platform::start_with_windows(now.start_with_windows)?;
        }
        Ok(())
    }

    /// Adds a download, with its progress window if the options say so.
    pub fn add(&self, d: NewDownload) -> Result<(), String> {
        let now = d.start != Some(false) && !d.queue;
        let id = self.manager.add(d)?;
        if now && self.settings.get().show_progress_window {
            self.tell(Command::ShowProgress(id));
        }
        Ok(())
    }

    pub async fn install_update(&self) -> Result<(), String> {
        let file = self.updater.download().await?;
        // silent: it closes ODM, replaces the files and starts the new version
        platform::run_installer(&file).inspect_err(|e| self.updater.failed(e))?;
        self.tell(Command::Quit);
        Ok(())
    }
}

struct Desktop(Sender);

impl Host for Desktop {
    fn notify(&self, title: &str, body: &str) {
        platform::notify(title, body, || {});
    }
    fn show_main(&self) {
        let _ = self.0.try_send(Command::Show);
    }
    fn show_info(&self, d: Described) {
        let _ = self.0.try_send(Command::ShowInfo(Box::new(d)));
    }
    fn show_progress(&self, id: &str) {
        let _ = self.0.try_send(Command::ShowProgress(id.into()));
    }
    fn ask_pair(&self, who: Paired) {
        let title = format!("Connect {} to ODM?", who.browser);
        // the question can open behind the browser
        self.notify(&title, "Answer in the ODM window.");
        let _ = self.0.try_send(Command::ShowPair);
    }
    fn quit(&self) {
        let _ = self.0.try_send(Command::Quit);
    }
}

fn on_event(tell: &Sender, settings: &SettingsStore, scheduler: Option<&Arc<Scheduler>>, e: Event) {
    let _ = match e {
        // many changes in a short time are shown as one
        Event::Changed if LIST_WAITING.swap(true, Relaxed) => return,
        Event::Changed => tell.try_send(Command::ListChanged),
        Event::Progress(list, speed) => tell.try_send(Command::Progress(list, speed)),
        Event::Queue(_) => tell.try_send(Command::QueueChanged),
        Event::QueueDone => {
            if let Some(s) = scheduler {
                s.queue_done();
            }
            return;
        }
        Event::Completed(v) => {
            let (notify, close) = {
                let s = settings.get();
                (s.notify_on_complete, s.close_progress_on_complete)
            };
            if notify {
                let (tell, path) = (tell.clone(), v.save_path);
                platform::notify("Download complete", &v.file_name, move || {
                    let _ = tell.try_send(Command::Reveal(path.clone()));
                });
            }
            if close {
                let tell = tell.clone();
                tokio::spawn(async move {
                    tokio::time::sleep(Duration::from_millis(1500)).await;
                    let _ = tell.try_send(Command::CloseProgress(v.id));
                });
            }
            return;
        }
        Event::Failed(v) => {
            let text = format!("{}\n{}", v.file_name, v.error);
            platform::notify("Download failed", &text, || {});
            return;
        }
    };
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

/// Starts the engine. Has to run inside the tokio runtime.
pub fn start(tell: &Sender) -> Result<Arc<Shell>, String> {
    let data = profile::data_dir();
    let imported = profile::copy_from_real_odm(&data);
    std::fs::create_dir_all(&data).map_err(|e| format!("{}: {e}", data.display()))?;
    platform::prepare_notifications(&data);
    let downloads = dirs::download_dir()
        .or_else(dirs::home_dir)
        .unwrap_or_else(|| data.clone());
    let settings = Arc::new(SettingsStore::load(&data, downloads));
    let tools = Arc::new(Tools::new(data.join("tools")));
    let scheduler: Arc<OnceLock<Arc<Scheduler>>> = Arc::default();
    let (to, for_events, at_end) = (tell.clone(), settings.clone(), scheduler.clone());
    let manager = Manager::new(
        &data,
        settings.clone(),
        tools.clone(),
        Box::new(AccountVault::new(&data)),
        Box::new(|p: &Path| trash::delete(p).map_err(|e| e.to_string())),
        Box::new(move |e| on_event(&to, &for_events, at_end.get(), e)),
    );
    if let Some(list) = imported {
        manager.import_completed(&list);
    }
    let version = env!("CARGO_PKG_VERSION");
    let host: Arc<dyn Host> = Arc::new(Desktop(tell.clone()));
    let config = AppConfig {
        version: version.into(),
    };
    let core = Arc::new(App::new(
        config,
        settings.clone(),
        manager.clone(),
        tools,
        host.clone(),
    ));
    let api = std::env::var("ODM_UPDATE_API").unwrap_or("https://api.github.com".into());
    let to = tell.clone();
    let updater = Updater::new(
        &api,
        REPO,
        version,
        data.join("update"),
        Box::new(move |_| {
            let _ = to.try_send(Command::StateChanged);
        }),
    );
    let shell = Arc::new(Shell {
        core: core.clone(),
        updater: Arc::new(updater),
        data,
        resources: resources_dir(),
        port: AtomicU16::new(0),
        tell: tell.clone(),
    });
    let sched = Arc::new(Scheduler::new(manager.clone(), settings.clone(), host));
    let _ = scheduler.set(sched.clone());

    tokio::spawn(manager.run());
    tokio::spawn(sched.run());
    let me = shell.clone();
    tokio::spawn(async move {
        let port = settings.get().port;
        me.port.store(serve(core, port).await.unwrap_or(0), Relaxed);
        me.tell(Command::StateChanged);
        if refresh_extension(&me.resources, &me.data) {
            platform::notify(
                "Browser extension updated",
                "Reload ODM on your browser’s extensions page (or restart the browser), then choose Allow.",
                || {},
            );
        }
    });
    tokio::spawn(watch_clipboard(shell.clone()));
    tokio::spawn(watch_updates(shell.clone()));
    Ok(shell)
}

// ---------- in the background ----------
const WATCHED: [&str; 24] = [
    "zip", "rar", "7z", "exe", "msi", "mp4", "mkv", "mp3", "pdf", "iso", "apk", "glb", "fbx",
    "obj", "blend", "docx", "xlsx", "pptx", "doc", "flac", "wav", "mov", "avi", "xls",
];

async fn watch_clipboard(shell: Arc<Shell>) {
    let mut last = None;
    loop {
        tokio::time::sleep(Duration::from_millis(1500)).await;
        if !shell.settings.get().clipboard_watch {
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
            let _ = shell.incoming(d, true, false).await;
        }
    }
}

async fn watch_updates(shell: Arc<Shell>) {
    let mut told = String::new();
    tokio::time::sleep(Duration::from_secs(8)).await;
    loop {
        if shell.settings.get().auto_check_updates {
            let state = shell.updater.check().await;
            if let ("available", Some(r)) = (state.status, state.latest)
                && r.version != told
            {
                told.clone_from(&r.version);
                let title = format!("ODM {} is available", r.version);
                let me = shell.clone();
                platform::notify(&title, "Click to see what’s new and update.", move || {
                    me.tell(Command::ShowUpdates);
                });
            }
        }
        tokio::time::sleep(Duration::from_secs(3600)).await;
    }
}
