//! yt-dlp, FFmpeg and Deno: downloaded once into ODM's own folder, so they can be updated without a new ODM.
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard},
};

use serde_json::{Value, json};

use crate::{http, manager::describe, process};

struct Source {
    key: &'static str,
    url: &'static str,
    /// where the publisher lists the SHA-256
    sums: &'static str,
    /// None = the download is the program itself
    pick: Option<&'static [&'static str]>,
}

macro_rules! github {
    ($rest:literal) => {
        concat!("https://github.com/", $rest)
    };
}

#[cfg(windows)]
const SOURCES: [Source; 3] = [
    Source {
        key: "ytdlp",
        url: github!("yt-dlp/yt-dlp/releases/latest/download/yt-dlp.exe"),
        sums: github!("yt-dlp/yt-dlp/releases/latest/download/SHA2-256SUMS"),
        pick: None,
    },
    Source {
        key: "ffmpeg",
        url: github!(
            "BtbN/FFmpeg-Builds/releases/download/latest/ffmpeg-master-latest-win64-gpl.zip"
        ),
        sums: github!("BtbN/FFmpeg-Builds/releases/download/latest/checksums.sha256"),
        pick: Some(&["ffmpeg.exe", "ffprobe.exe"]),
    },
    Source {
        key: "deno",
        url: github!("denoland/deno/releases/latest/download/deno-x86_64-pc-windows-msvc.zip"),
        sums: github!(
            "denoland/deno/releases/latest/download/deno-x86_64-pc-windows-msvc.zip.sha256sum"
        ),
        pick: Some(&["deno.exe"]),
    },
];

#[cfg(not(windows))]
const SOURCES: [Source; 3] = [
    Source {
        key: "ytdlp",
        url: github!("yt-dlp/yt-dlp/releases/latest/download/yt-dlp_linux"),
        sums: github!("yt-dlp/yt-dlp/releases/latest/download/SHA2-256SUMS"),
        pick: None,
    },
    Source {
        key: "ffmpeg",
        url: github!(
            "BtbN/FFmpeg-Builds/releases/download/latest/ffmpeg-master-latest-linux64-gpl.tar.xz"
        ),
        sums: github!("BtbN/FFmpeg-Builds/releases/download/latest/checksums.sha256"),
        pick: Some(&["ffmpeg", "ffprobe"]),
    },
    Source {
        key: "deno",
        url: github!("denoland/deno/releases/latest/download/deno-x86_64-unknown-linux-gnu.zip"),
        sums: github!(
            "denoland/deno/releases/latest/download/deno-x86_64-unknown-linux-gnu.zip.sha256sum"
        ),
        pick: Some(&["deno"]),
    },
];

pub struct Tools {
    dir: PathBuf,
    /// tool → how much of it is downloaded
    busy: Mutex<BTreeMap<&'static str, f64>>,
}

/// The sum of `file` in a list of sums, or the only sum there is.
fn find_sum(text: &str, file: &str) -> Option<String> {
    let sum = |l: &str| {
        l.split_whitespace()
            .find(|w| w.len() == 64 && w.bytes().all(|b| b.is_ascii_hexdigit()))
            .map(str::to_ascii_lowercase)
    };
    let named = text.lines().find(|l| {
        l.split_whitespace()
            .any(|w| w.trim_start_matches('*') == file)
    });
    let mut all = text.lines().filter_map(sum);
    named
        .and_then(sum)
        .or_else(|| all.next().filter(|_| all.next().is_none()))
}

fn find_files(dir: &Path, names: &[&str], found: &mut BTreeMap<String, PathBuf>) {
    for e in fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if e.path().is_dir() {
            find_files(&e.path(), names, found);
        } else if names.contains(&name.as_str()) {
            found.insert(name, e.path());
        }
    }
}

fn replace(from: &Path, to: &Path) -> Result<(), String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(from, fs::Permissions::from_mode(0o755));
    }
    fs::rename(from, to).map_err(|e| {
        format!("The old version is in use ({e}). Pause video downloads and try again.")
    })
}

impl Tools {
    pub fn new(dir: PathBuf) -> Self {
        Self {
            dir,
            busy: Mutex::default(),
        }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn exe(&self, name: &str) -> PathBuf {
        self.dir
            .join(format!("{name}{}", std::env::consts::EXE_SUFFIX))
    }

    fn installed(&self, key: &str) -> bool {
        self.exe(if key == "ytdlp" { "yt-dlp" } else { key })
            .exists()
    }

    fn busy(&self) -> MutexGuard<'_, BTreeMap<&'static str, f64>> {
        self.busy.lock().expect("no panics while locked")
    }

    pub fn has_ytdlp(&self) -> bool {
        self.installed("ytdlp")
    }

    pub fn status(&self) -> Value {
        let progress = self.busy().clone();
        let busy: BTreeMap<_, _> = progress.keys().map(|k| (*k, true)).collect();
        json!({ "ytdlp": self.installed("ytdlp"), "ffmpeg": self.installed("ffmpeg"), "deno": self.installed("deno"),
            "busy": busy, "progress": progress, "dir": self.dir })
    }

    /// `which`: "ytdlp", "ffmpeg", "deno", or "all" for the missing ones.
    pub async fn install(
        &self,
        which: &str,
        changed: impl Fn() + Send + Sync,
    ) -> Result<(), String> {
        let chosen: Vec<_> = SOURCES
            .iter()
            .filter(|s| s.key == which || (which == "all" && !self.installed(s.key)))
            .collect();
        let jobs = chosen.into_iter().map(|s| self.install_one(s, &changed));
        futures_util::future::join_all(jobs)
            .await
            .into_iter()
            .collect()
    }

    async fn install_one(
        &self,
        s: &Source,
        changed: &(impl Fn() + Send + Sync),
    ) -> Result<(), String> {
        if self.busy().contains_key(s.key) {
            return Ok(());
        }
        self.busy().insert(s.key, 0.0);
        changed();
        let work = self.dir.join(format!("_{}", s.key));
        let result = self.fetch(s, &work, changed).await;
        let _ = fs::remove_dir_all(&work);
        self.busy().remove(s.key);
        changed();
        result
    }

    async fn fetch(
        &self,
        s: &Source,
        work: &Path,
        changed: &(impl Fn() + Send + Sync),
    ) -> Result<(), String> {
        let _ = fs::remove_dir_all(work);
        fs::create_dir_all(work).map_err(|e| e.to_string())?;
        let client = http::client().map_err(|e| describe(&e))?;
        let file = s.url.rsplit('/').next().expect("urls have a file name");
        let sums = http::text(&client, s.sums)
            .await
            .map_err(|e| describe(&e))?;
        let sum = find_sum(&sums, file).ok_or_else(|| format!("No checksum found for {file}"))?;
        let archive = work.join(file);
        let progress = |p: f64| {
            let step = {
                let mut b = self.busy();
                let old = b.insert(s.key, p).unwrap_or(0.0);
                (p * 100.0) as u32 != (old * 100.0) as u32
            };
            if step {
                changed();
            }
        };
        http::fetch_verified(&client, s.url, &archive, &sum, progress)
            .await
            .map_err(|e| describe(&e))?;
        let Some(names) = s.pick else {
            return replace(&archive, &self.exe("yt-dlp"));
        };
        // Windows 10 and newer ship a tar that also opens .zip
        let program = if cfg!(windows) {
            PathBuf::from(std::env::var_os("SystemRoot").unwrap_or("C:\\Windows".into()))
                .join("System32\\tar.exe")
        } else if file.ends_with(".zip") {
            "unzip".into()
        } else {
            "tar".into()
        };
        let mut c = process::command(&program);
        if program.ends_with("unzip") {
            c.arg("-q").arg(&archive).arg("-d").arg(work);
        } else {
            c.arg("-xf").arg(&archive).arg("-C").arg(work);
        }
        let status = c.status().await.map_err(|e| e.to_string())?;
        if !status.success() {
            return Err(format!("{file} could not be unpacked ({status})"));
        }
        let mut found = BTreeMap::new();
        find_files(work, names, &mut found);
        for n in names {
            let from = found
                .get(*n)
                .ok_or_else(|| format!("{n} is missing in {file}"))?;
            replace(from, &self.dir.join(n))?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_every_publishers_list() {
        let (a, b) = ("a".repeat(64), "B".repeat(64));
        let list = format!("{a}  yt-dlp\n{b}  yt-dlp.exe\n");
        assert_eq!(find_sum(&list, "yt-dlp.exe"), Some(b.to_lowercase()));
        assert_eq!(find_sum(&list, "other"), None);
        let one = format!("Algorithm : SHA256\nHash      : {b}\nPath : C:\\a\\deno.zip\n");
        assert_eq!(find_sum(&one, "deno.zip"), Some(b.to_lowercase()));
    }
}
