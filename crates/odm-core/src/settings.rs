use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::{RwLock, RwLockReadGuard},
};

use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Map, Value};

use crate::{Category, Paired, categories, now_ms};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Schedule {
    pub enabled: bool,
    /// "daily" or "once"
    pub mode: String,
    pub start_time: String,
    pub stop_enabled: bool,
    pub stop_time: String,
    /// 0 = Sunday
    pub days: Vec<u8>,
    /// yyyy-mm-dd, for "once"
    pub date: String,
    /// "nothing", "exit", "sleep" or "shutdown"
    pub after_done: String,
}

impl Default for Schedule {
    fn default() -> Self {
        Self {
            enabled: false,
            mode: "daily".into(),
            start_time: "02:00".into(),
            stop_enabled: false,
            stop_time: "07:00".into(),
            days: (0..7).collect(),
            date: String::new(),
            after_done: "nothing".into(),
        }
    }
}

/// `settings.json`, in the same format as ODM 1.x.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub theme: String,
    pub download_root: String,
    pub use_category_folders: bool,
    pub categories: Vec<Category>,
    pub connections: f64,
    pub max_active: f64,
    #[serde(rename = "speedLimitKB")]
    pub speed_limit_kb: f64,
    pub retries: f64,
    pub confirm_new: bool,
    pub show_progress_window: bool,
    pub close_progress_on_complete: bool,
    pub minimize_to_tray: bool,
    pub start_with_windows: bool,
    pub notify_on_complete: bool,
    pub clipboard_watch: bool,
    pub prevent_sleep: bool,
    pub auto_check_updates: bool,
    pub port: u16,
    pub paired_browsers: Vec<Paired>,
    pub scheduler: Schedule,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: "system".into(),
            download_root: String::new(),
            use_category_folders: true,
            categories: categories::core(),
            connections: 8.0,
            max_active: 3.0,
            speed_limit_kb: 0.0,
            retries: 8.0,
            confirm_new: true,
            show_progress_window: true,
            close_progress_on_complete: false,
            minimize_to_tray: true,
            start_with_windows: false,
            notify_on_complete: true,
            clipboard_watch: false,
            prevent_sleep: true,
            auto_check_updates: true,
            port: 6812,
            paired_browsers: vec![],
            scheduler: Schedule::default(),
        }
    }
}

impl Settings {
    pub fn connections(&self) -> usize {
        (self.connections as usize).clamp(1, 32)
    }

    pub fn limit_bytes(&self) -> u64 {
        (self.speed_limit_kb.max(0.0) * 1024.0) as u64
    }

    pub fn category_dir(&self, id: &str) -> PathBuf {
        let root = PathBuf::from(&self.download_root);
        if !self.use_category_folders {
            return root;
        }
        let folder = self
            .categories
            .iter()
            .find(|c| c.id == id)
            .map_or("Other", |c| &c.folder);
        root.join(folder) // a folder can also be an absolute path
    }

    /// `patch` replaces whole top-level values, like the options window sends them. A value of the wrong
    /// type is an error, and nothing changes.
    fn patched(&self, patch: Map<String, Value>) -> Result<Self, String> {
        let mut all = serde_json::to_value(self).map_err(|e| e.to_string())?;
        let map = all.as_object_mut().expect("settings are an object");
        map.extend(patch.into_iter().filter(|(_, v)| !v.is_null()));
        serde_json::from_value(all).map_err(|e| format!("Bad setting: {e}"))
    }

    fn repair(&mut self, default_root: &Path) {
        if self.download_root.trim().is_empty() {
            self.download_root = default_root.display().to_string();
        }
        // lists saved by an older version miss the new built-in categories
        for c in categories::core() {
            if let Some(mine) = self.categories.iter_mut().find(|x| x.id == c.id) {
                mine.core = true;
                if mine.icon.is_empty() {
                    mine.icon = c.icon;
                }
                if mine.color.is_empty() {
                    mine.color = c.color;
                }
            } else {
                let at = self
                    .categories
                    .iter()
                    .position(|x| x.id == "other")
                    .unwrap_or(self.categories.len());
                self.categories.insert(at, c);
            }
        }
        for c in &mut self.categories {
            c.enabled.get_or_insert(true);
        }
    }
}

pub struct SettingsStore {
    file: PathBuf,
    default_root: PathBuf,
    now: RwLock<Settings>,
}

impl SettingsStore {
    pub fn load(data_dir: &Path, default_root: PathBuf) -> Self {
        let file = data_dir.join("settings.json");
        let saved: Map<String, Value> = read_json(&file).unwrap_or_default();
        // one bad value must not throw away the others
        let mut settings = Settings::default();
        for (key, value) in saved {
            if let Ok(s) = settings.patched(Map::from_iter([(key, value)])) {
                settings = s;
            }
        }
        settings.repair(&default_root);
        Self {
            file,
            default_root,
            now: RwLock::new(settings),
        }
    }

    pub fn get(&self) -> RwLockReadGuard<'_, Settings> {
        self.now.read().expect("no panics while locked")
    }

    pub fn change(&self, f: impl FnOnce(&mut Settings)) -> Result<(), String> {
        let copy = {
            let mut s = self.now.write().expect("no panics while locked");
            f(&mut s);
            s.clone()
        };
        write_json(&self.file, &copy).map_err(|e| format!("Settings could not be saved: {e}"))
    }

    /// From the options window. Connected browsers are changed only by pairing.
    pub fn patch(&self, patch: Value) -> Result<Settings, String> {
        let Value::Object(mut patch) = patch else {
            return Err("Bad settings".into());
        };
        patch.remove("pairedBrowsers");
        let mut next = self.get().patched(patch)?;
        next.repair(&self.default_root);
        self.change(|s| *s = next.clone())?;
        Ok(next)
    }
}

/// None = there is no file. A damaged file is kept under another name instead of being overwritten.
pub(crate) fn read_json<T: DeserializeOwned>(file: &Path) -> Option<T> {
    let bytes = fs::read(file).ok()?;
    match serde_json::from_slice(&bytes) {
        Ok(v) => Some(v),
        Err(_) => {
            let mut kept = file.as_os_str().to_owned();
            kept.push(format!(".damaged-{}", now_ms()));
            let _ = fs::copy(file, kept);
            None
        }
    }
}

/// Written next to the file and then swapped, so a crash never leaves half a file.
pub(crate) fn write_json(file: &Path, value: &impl Serialize) -> io::Result<()> {
    use io::Write;
    if let Some(dir) = file.parent() {
        fs::create_dir_all(dir)?;
    }
    let mut tmp = file.as_os_str().to_owned();
    tmp.push(".tmp");
    let mut out = fs::File::create(&tmp)?;
    out.write_all(&serde_json::to_vec_pretty(value)?)?;
    out.sync_all()?;
    drop(out);
    fs::rename(tmp, file)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("odm-settings-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn reads_settings_of_odm_1() {
        let d = dir("v1");
        let old = json!({ "theme": "dark", "connections": 16, "retries": "many", "speedLimitKB": 100,
            "categories": [{ "id": "video", "name": "Films", "folder": "Films", "ext": ["mp4"] }],
            "scheduler": { "enabled": true, "days": [1] },
            "pairedBrowsers": [{ "id": "x", "browser": "Chrome", "origin": "o", "added": 5 }] });
        fs::write(d.join("settings.json"), old.to_string()).unwrap();
        let store = SettingsStore::load(&d, "/dl".into());
        let s = store.get().clone();
        assert_eq!(
            (s.theme.as_str(), s.connections, s.retries),
            ("dark", 16.0, 8.0)
        );
        assert_eq!(
            (s.categories.len(), s.categories[0].icon.as_str()),
            (10, "video")
        );
        assert_eq!(s.categories.last().unwrap().id, "other");
        assert_eq!(
            (s.scheduler.days.as_slice(), s.scheduler.stop_time.as_str()),
            ([1].as_slice(), "07:00")
        );
        assert_eq!(s.category_dir("video"), Path::new("/dl").join("Films"));

        let after = store
            .patch(json!({ "maxActive": 5, "pairedBrowsers": [] }))
            .unwrap();
        assert_eq!((after.max_active, after.paired_browsers.len()), (5.0, 1));
        assert!(store.patch(json!({ "maxActive": "x" })).is_err());
        let again = SettingsStore::load(&d, "/dl".into());
        assert_eq!(
            (again.get().max_active, again.get().theme.as_str()),
            (5.0, "dark")
        );
    }

    #[test]
    fn a_damaged_file_is_kept() {
        let d = dir("bad");
        fs::write(d.join("settings.json"), "{ \"theme\": \"da").unwrap();
        SettingsStore::load(&d, "/dl".into())
            .change(|_| {})
            .unwrap();
        assert_eq!(fs::read_dir(&d).unwrap().count(), 2);
    }
}
