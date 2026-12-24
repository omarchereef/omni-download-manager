//! Where ODM keeps its data.
use std::path::{Path, PathBuf};

use crate::channel::SHORT;

pub fn data_dir() -> PathBuf {
    // for automatic tests
    if let Some(dir) = std::env::var_os("ODM_DATA_DIR") {
        return dir.into();
    }
    dirs::config_dir()
        .expect("every account has a settings folder")
        .join(SHORT)
}

/// ODM 1.x was a browser inside, and left that browser's caches here. `Local State` stays: it holds the key
/// for the cookies that 1.x saved.
pub fn remove_old_caches(data: &Path) {
    for name in [
        "Cache",
        "Code Cache",
        "DawnGraphiteCache",
        "DawnWebGPUCache",
        "GPUCache",
        "Shared Dictionary",
        "blob_storage",
    ] {
        let _ = std::fs::remove_dir_all(data.join(name));
    }
}
