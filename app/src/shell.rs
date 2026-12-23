//! Runs the engine and carries what happens there to the window.
use std::{
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
};

use odm_core::{
    AccountVault, App, AppConfig, Described, Event, Host, Manager, Paired, SettingsStore, Tools,
    View,
};

use crate::{platform, profile};

/// Sent to the thread that draws the windows, from any other.
pub enum Command {
    Show,
    StartQueue,
    PauseAll,
    Quit,
    ListChanged,
    Progress(Vec<View>, f64),
    QueueChanged,
}
pub type Sender = async_channel::Sender<Command>;

/// A changed list is on its way to the window.
pub static LIST_WAITING: AtomicBool = AtomicBool::new(false);

struct Desktop(Sender);

impl Host for Desktop {
    fn notify(&self, title: &str, body: &str) {
        platform::notify(title, body, || {});
    }
    fn show_main(&self) {
        let _ = self.0.try_send(Command::Show);
    }
    // the windows for these are not made yet, and without the browser API nothing asks for them
    fn show_info(&self, _: Described) {}
    fn show_progress(&self, _: &str) {}
    fn ask_pair(&self, _: Paired) {}
    fn quit(&self) {
        let _ = self.0.try_send(Command::Quit);
    }
}

fn on_event(tell: &Sender, notify: bool, e: Event) {
    let _ = match e {
        // many changes in a short time are shown as one
        Event::Changed if LIST_WAITING.swap(true, Relaxed) => return,
        Event::Changed => tell.try_send(Command::ListChanged),
        Event::Progress(list, speed) => tell.try_send(Command::Progress(list, speed)),
        Event::Queue(_) => tell.try_send(Command::QueueChanged),
        Event::QueueDone => return,
        Event::Completed(v) => {
            if notify {
                platform::notify("Download complete", &v.file_name, || {});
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

/// Starts the engine. Has to run inside the tokio runtime.
pub fn start(tell: &Sender) -> Result<Arc<App>, String> {
    let data = profile::data_dir();
    let imported = profile::copy_from_real_odm(&data);
    std::fs::create_dir_all(&data).map_err(|e| format!("{}: {e}", data.display()))?;
    platform::prepare_notifications(&data);
    let downloads = dirs::download_dir()
        .or_else(dirs::home_dir)
        .unwrap_or_else(|| data.clone());
    let settings = Arc::new(SettingsStore::load(&data, downloads));
    let tools = Arc::new(Tools::new(data.join("tools")));
    let (to, for_events) = (tell.clone(), settings.clone());
    let manager = Manager::new(
        &data,
        settings.clone(),
        tools.clone(),
        Box::new(AccountVault::new(&data)),
        Box::new(|p: &Path| trash::delete(p).map_err(|e| e.to_string())),
        Box::new(move |e| on_event(&to, for_events.get().notify_on_complete, e)),
    );
    if let Some(list) = imported {
        manager.import_completed(&list);
    }
    tokio::spawn(manager.clone().run());
    let config = AppConfig {
        version: env!("CARGO_PKG_VERSION").into(),
    };
    let host: Arc<dyn Host> = Arc::new(Desktop(tell.clone()));
    Ok(Arc::new(App::new(config, settings, manager, tools, host)))
}
