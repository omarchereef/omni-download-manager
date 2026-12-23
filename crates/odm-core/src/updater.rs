//! New versions from GitHub Releases. The installer only runs when its SHA-256 is the one GitHub lists.
use std::{
    path::{Path, PathBuf},
    sync::Mutex,
};

use semver::Version;
use serde::{Deserialize, Serialize};

use crate::{http, manager::describe, now_ms};

#[derive(Clone, Debug, Serialize)]
pub struct Asset {
    pub name: String,
    pub url: String,
    pub size: u64,
    #[serde(skip)]
    sha256: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct Release {
    pub version: String,
    pub name: String,
    pub notes: String,
    pub url: String,
    pub date: String,
    pub asset: Option<Asset>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateState {
    /// idle, checking, uptodate, none, available, downloading, installing or error
    pub status: &'static str,
    pub current: String,
    pub latest: Option<Release>,
    pub progress: f64,
    pub error: String,
    pub checked_at: i64,
}

#[derive(Deserialize)]
struct ApiRelease {
    tag_name: String,
    name: Option<String>,
    body: Option<String>,
    html_url: String,
    published_at: Option<String>,
    #[serde(default)]
    assets: Vec<ApiAsset>,
}

#[derive(Deserialize)]
struct ApiAsset {
    name: String,
    browser_download_url: String,
    size: u64,
    digest: Option<String>,
}

pub struct Updater {
    latest_url: String,
    current: Version,
    work: PathBuf,
    state: Mutex<UpdateState>,
    changed: Box<dyn Fn(UpdateState) + Send + Sync>,
}

impl Updater {
    /// `api`: `https://api.github.com`, or a test server.
    pub fn new(
        api: &str,
        repo: &str,
        current: &str,
        work: PathBuf,
        changed: Box<dyn Fn(UpdateState) + Send + Sync>,
    ) -> Self {
        Self {
            latest_url: format!("{api}/repos/{repo}/releases/latest"),
            current: Version::parse(current).expect("Cargo checks the version"),
            work,
            state: Mutex::new(UpdateState {
                status: "idle",
                current: current.into(),
                latest: None,
                progress: 0.0,
                error: String::new(),
                checked_at: 0,
            }),
            changed,
        }
    }

    pub fn state(&self) -> UpdateState {
        self.state.lock().expect("no panics while locked").clone()
    }

    fn set(&self, f: impl FnOnce(&mut UpdateState)) -> UpdateState {
        let copy = {
            let mut s = self.state.lock().expect("no panics while locked");
            f(&mut s);
            s.clone()
        };
        (self.changed)(copy.clone());
        copy
    }

    pub async fn check(&self) -> UpdateState {
        if matches!(
            self.state().status,
            "checking" | "downloading" | "installing"
        ) {
            return self.state();
        }
        self.set(|s| {
            s.status = "checking";
            s.error.clear();
        });
        let result = self.latest().await;
        self.set(|s| match result {
            Ok(Some((release, newer))) => {
                s.status = if newer { "available" } else { "uptodate" };
                s.latest = Some(release);
                s.checked_at = now_ms();
            }
            Ok(None) => {
                s.status = "none";
                s.latest = None;
            }
            Err(e) => {
                s.status = "error";
                s.error = e;
            }
        })
    }

    async fn latest(&self) -> Result<Option<(Release, bool)>, String> {
        let client = http::client().map_err(|e| describe(&e))?;
        let text = match http::text(&client, &self.latest_url).await {
            Err(crate::Error::Status(s)) if s == 404 => return Ok(None),
            other => other.map_err(|e| describe(&e))?,
        };
        let r: ApiRelease =
            serde_json::from_str(&text).map_err(|_| "GitHub gave an unexpected answer")?;
        let version = r.tag_name.trim_start_matches(['v', 'V']).to_string();
        let newer = Version::parse(&version).is_ok_and(|v| v > self.current);
        let asset = r
            .assets
            .into_iter()
            .find(|a| a.name.starts_with("ODM-Setup-") && a.name.ends_with(".exe"))
            .and_then(|a| {
                let sha256 = a.digest?.strip_prefix("sha256:")?.to_string();
                Some(Asset {
                    name: a.name,
                    url: a.browser_download_url,
                    size: a.size,
                    sha256,
                })
            });
        let release = Release {
            name: r
                .name
                .filter(|n| !n.is_empty())
                .unwrap_or(format!("ODM {version}")),
            version,
            notes: r.body.unwrap_or_default(),
            url: r.html_url,
            date: r.published_at.unwrap_or_default(),
            asset,
        };
        Ok(Some((release, newer)))
    }

    /// Downloads and checks the installer. The caller runs it with /S and exits.
    pub async fn download(&self) -> Result<PathBuf, String> {
        let state = self.state();
        if matches!(state.status, "downloading" | "installing") {
            return Err("The update is already running".into());
        }
        let asset = state
            .latest
            .and_then(|l| l.asset)
            .ok_or("This release has no installer that ODM can check")?;
        self.set(|s| {
            s.status = "downloading";
            s.progress = 0.0;
            s.error.clear();
        });
        match self.fetch(&asset).await {
            Ok(file) => {
                self.set(|s| {
                    s.status = "installing";
                    s.progress = 1.0;
                });
                Ok(file)
            }
            Err(e) => {
                self.failed(&e);
                Err(e)
            }
        }
    }

    pub fn failed(&self, e: &str) {
        self.set(|s| {
            s.status = "error";
            s.error = e.into();
        });
    }

    async fn fetch(&self, asset: &Asset) -> Result<PathBuf, String> {
        std::fs::create_dir_all(&self.work).map_err(|e| e.to_string())?;
        let name = Path::new(&asset.name)
            .file_name()
            .ok_or("Bad installer name")?;
        let file = self.work.join(name);
        let client = http::client().map_err(|e| describe(&e))?;
        let progress = |p: f64| {
            // whole percents only, the windows don't need more
            if (p * 100.0) as u32 != (self.state().progress * 100.0) as u32 {
                self.set(|s| s.progress = p);
            }
        };
        http::fetch_verified(&client, &asset.url, &file, &asset.sha256, progress)
            .await
            .map_err(|e| describe(&e))?;
        Ok(file)
    }
}
