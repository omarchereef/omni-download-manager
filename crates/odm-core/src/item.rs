use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;

use crate::{Cookie, Part};

pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

/// JavaScript sends `null` where Rust expects a missing value.
pub fn from_js<T: DeserializeOwned>(mut v: Value) -> Result<T, String> {
    fn strip(v: &mut Value) {
        match v {
            Value::Object(m) => {
                m.retain(|_, v| !v.is_null());
                m.values_mut().for_each(strip);
            }
            Value::Array(a) => a.iter_mut().for_each(strip),
            _ => {}
        }
    }
    strip(&mut v);
    serde_json::from_value(v).map_err(|e| format!("Bad request: {e}"))
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    #[default]
    Http,
    /// handled by yt-dlp
    Media,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    #[default]
    Paused,
    Queued,
    Connecting,
    Downloading,
    Merging,
    Completed,
    Error,
}

/// A part of a video, in seconds.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Section {
    pub start: f64,
    pub end: f64,
}

/// A request for a download, from the browser extension or from ODM's own windows.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct NewDownload {
    pub url: String,
    pub kind: Kind,
    pub file_name: String,
    pub dir: String,
    pub category: String,
    pub size: f64,
    pub mime: String,
    pub referrer: String,
    pub page_url: String,
    pub description: String,
    pub thumbnail: String,
    pub user_agent: String,
    #[serde(skip_serializing)]
    pub cookies: Vec<Cookie>,
    pub queue: bool,
    pub start: Option<bool>,
    pub format_id: String,
    pub convert: String,
    pub ext: String,
    pub height: f64,
    /// "audio" or "video"
    pub kind_hint: String,
    pub section: Option<Section>,
    pub precise_cut: Option<bool>,
}

/// One line of `downloads.json`, in the same format as ODM 1.x.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Item {
    pub id: String,
    pub kind: Kind,
    pub url: String,
    pub final_url: String,
    pub file_name: String,
    pub save_path: PathBuf,
    pub dir: PathBuf,
    pub category: String,
    /// -1 = unknown
    pub size: f64,
    pub downloaded: f64,
    pub status: Status,
    pub error: String,
    pub created: i64,
    pub completed_at: i64,
    pub started_at: i64,
    pub active_ms: i64,
    pub resumable: bool,
    pub segments: Vec<Part>,
    pub referrer: String,
    pub page_url: String,
    pub headers: BTreeMap<String, String>,
    pub description: String,
    pub in_queue: bool,
    pub user_named: bool,
    pub user_dir: bool,
    pub thumbnail: String,
    pub mime: String,
    #[serde(skip)]
    pub cookies: Vec<Cookie>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub cookies_sealed: String,

    // media only
    pub format_id: String,
    pub convert: String,
    pub ext: String,
    pub height: f64,
    pub audio_only: bool,
    pub section: Option<Section>,
    pub precise_cut: bool,
    pub stem: String,
}

impl Item {
    pub fn folder(&self) -> &Path {
        if self.dir.as_os_str().is_empty() {
            self.save_path.parent().unwrap_or(Path::new(""))
        } else {
            &self.dir
        }
    }

    pub fn set_path(&mut self, path: PathBuf) {
        self.file_name = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        self.save_path = path;
    }
}

/// What the windows see of an item. No cookies, no headers.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct View {
    pub id: String,
    pub kind: Kind,
    pub url: String,
    pub file_name: String,
    pub save_path: PathBuf,
    pub dir: PathBuf,
    pub category: String,
    pub size: f64,
    pub downloaded: f64,
    pub status: Status,
    pub error: String,
    pub created: i64,
    pub completed_at: i64,
    pub started_at: i64,
    pub active_ms: i64,
    pub resumable: bool,
    pub speed: f64,
    pub eta: f64,
    pub in_queue: bool,
    pub thumbnail: String,
    pub mime: String,
    pub final_url: String,
    pub referrer: String,
    pub page_url: String,
    pub description: String,
    /// start, position and end as fractions of the file, then 1 when busy
    pub segments: Vec<[f64; 4]>,
    pub connections: usize,
}
