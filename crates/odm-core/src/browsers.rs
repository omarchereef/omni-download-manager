//! Finds installed browsers and helps to install the extension into them.
use std::{
    env, fs, io,
    path::{Path, PathBuf},
};

use serde::Serialize;

struct Browser {
    id: &'static str,
    name: &'static str,
    firefox: bool,
    page: &'static str,
    /// below Program Files, Program Files (x86) or AppData\Local
    paths: &'static [&'static str],
}

const BROWSERS: [Browser; 7] = [
    Browser {
        id: "chrome",
        name: "Google Chrome",
        firefox: false,
        page: "chrome://extensions",
        paths: &["Google/Chrome/Application/chrome.exe"],
    },
    Browser {
        id: "edge",
        name: "Microsoft Edge",
        firefox: false,
        page: "edge://extensions",
        paths: &["Microsoft/Edge/Application/msedge.exe"],
    },
    Browser {
        id: "opera",
        name: "Opera",
        firefox: false,
        page: "opera://extensions",
        paths: &[
            "Programs/Opera/opera.exe",
            "Programs/Opera/launcher.exe",
            "Opera/opera.exe",
        ],
    },
    Browser {
        id: "operagx",
        name: "Opera GX",
        firefox: false,
        page: "opera://extensions",
        paths: &[
            "Programs/Opera GX/opera.exe",
            "Programs/Opera GX/launcher.exe",
        ],
    },
    Browser {
        id: "brave",
        name: "Brave",
        firefox: false,
        page: "brave://extensions",
        paths: &["BraveSoftware/Brave-Browser/Application/brave.exe"],
    },
    Browser {
        id: "vivaldi",
        name: "Vivaldi",
        firefox: false,
        page: "vivaldi://extensions",
        paths: &["Vivaldi/Application/vivaldi.exe"],
    },
    Browser {
        id: "firefox",
        name: "Mozilla Firefox",
        firefox: true,
        page: "about:debugging#/runtime/this-firefox",
        paths: &["Mozilla Firefox/firefox.exe"],
    },
];

#[derive(Clone, Serialize)]
pub struct Found {
    pub id: &'static str,
    pub name: &'static str,
    pub engine: &'static str,
    pub installed: bool,
    pub exe: PathBuf,
}

#[derive(Clone, Serialize)]
pub struct Installed {
    pub folder: PathBuf,
    pub target: PathBuf,
    pub page: &'static str,
    pub engine: &'static str,
    pub launched: bool,
    pub name: &'static str,
}

fn engine(b: &Browser) -> &'static str {
    if b.firefox { "firefox" } else { "chromium" }
}

fn exe(b: &Browser) -> Option<PathBuf> {
    if !cfg!(windows) {
        return None;
    }
    ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"]
        .iter()
        .filter_map(env::var_os)
        .flat_map(|root| b.paths.iter().map(move |p| Path::new(&root).join(p)))
        .find(|p| p.exists())
}

pub fn detect() -> Vec<Found> {
    BROWSERS
        .iter()
        .map(|b| {
            let exe = exe(b);
            Found {
                id: b.id,
                name: b.name,
                engine: engine(b),
                installed: exe.is_some(),
                exe: exe.unwrap_or_default(),
            }
        })
        .collect()
}

fn copy_dir(from: &Path, to: &Path) -> io::Result<()> {
    fs::create_dir_all(to)?;
    for e in fs::read_dir(from)? {
        let e = e?;
        let to = to.join(e.file_name());
        if e.file_type()?.is_dir() {
            copy_dir(&e.path(), &to)?;
        } else {
            fs::copy(e.path(), to)?;
        }
    }
    Ok(())
}

fn replace_dir(from: &Path, to: &Path) -> io::Result<()> {
    if to.exists() {
        fs::remove_dir_all(to)?;
    }
    copy_dir(from, to)
}

/// Copies the extension to a folder that stays, and opens the browser's extensions page. Browsers don't
/// allow a silent install, so the last click ("Load unpacked") is the user's.
pub fn install(id: &str, resources: &Path, data: &Path) -> Result<Installed, String> {
    let b = BROWSERS
        .iter()
        .find(|b| b.id == id)
        .ok_or("Unknown browser")?;
    let folder = data.join("extension").join(engine(b));
    replace_dir(&resources.join("extension").join(engine(b)), &folder)
        .map_err(|e| format!("The extension could not be copied: {e}"))?;
    let launched =
        exe(b).is_some_and(|exe| std::process::Command::new(exe).arg(b.page).spawn().is_ok());
    Ok(Installed {
        target: if b.firefox {
            folder.join("manifest.json")
        } else {
            folder.clone()
        },
        folder,
        page: b.page,
        engine: engine(b),
        launched,
        name: b.name,
    })
}

/// After an update of ODM: refreshes the copies made by `install`. True when one changed.
pub fn refresh(resources: &Path, data: &Path) -> bool {
    let version = |dir: &Path| {
        let text = fs::read(dir.join("manifest.json")).ok()?;
        let m: serde_json::Value = serde_json::from_slice(&text).ok()?;
        Some(m["version"].as_str()?.to_string())
    };
    let mut updated = false;
    for kind in ["chromium", "firefox"] {
        let (from, to) = (
            resources.join("extension").join(kind),
            data.join("extension").join(kind),
        );
        if let (Some(new), Some(old)) = (version(&from), version(&to))
            && new != old
        {
            updated |= replace_dir(&from, &to).is_ok();
        }
    }
    updated
}
