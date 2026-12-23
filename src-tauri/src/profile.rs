//! Where ODM keeps its data, and the first start of a test build.
use std::{
    fs,
    path::{Path, PathBuf},
};

use serde_json::Value;

use crate::channel::{BETA, SHORT};

pub fn data_dir() -> PathBuf {
    // for automatic tests
    if let Some(dir) = std::env::var_os("ODM_DATA_DIR") {
        return dir.into();
    }
    dirs::config_dir()
        .expect("every account has a settings folder")
        .join(SHORT)
}

/// The first start of a test build: takes a copy of the real ODM's settings and finished downloads. The real
/// ODM's files are only read. Unfinished downloads stay there: two programs must not write one file.
pub fn copy_from_real_odm(data: &Path) -> Option<PathBuf> {
    if !BETA || data.exists() {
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
