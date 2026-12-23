//! Omni Download Manager without its windows: everything here runs and is tested headless.
mod api;
mod browsers;
mod categories;
mod cookies;
mod engine;
mod http;
mod item;
mod limiter;
mod manager;
mod media;
mod names;
mod pagesaver;
mod pairing;
mod process;
mod scheduler;
mod server;
mod settings;
mod tools;
mod updater;
mod vault;

pub use api::{App, AppConfig, Described, Host};
pub use browsers::{
    Found as FoundBrowser, Installed as InstalledExtension, detect as detect_browsers,
    install as install_extension, refresh as refresh_extension,
};
pub use categories::{Category, categorize, library as category_library};
pub use cookies::{Cookie, cookie_header};
pub use engine::{Error, Job, OnServer, Outcome, Part, Progress, ServerInfo, download};
pub use http::picture;
pub use item::{Item, Kind, NewDownload, Status, View, from_js, now_ms};
pub use limiter::Limiter;
pub use manager::{Event, Manager, Vault};
pub use media::{Format, Media};
pub use names::{ext_of, file_name_from_url, free_path, sanitize_file_name, unique_path};
pub use pairing::{Paired, Pairing};
pub use reqwest::{Url, header::HeaderMap};
pub use scheduler::Scheduler;
pub use server::serve;
pub use settings::{Schedule, Settings, SettingsStore};
pub use tools::Tools;
pub use updater::{UpdateState, Updater};
pub use vault::AccountVault;
