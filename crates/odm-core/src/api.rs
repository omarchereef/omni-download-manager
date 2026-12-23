//! What the browser extension can ask for, and what every new download goes through.
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use base64::{Engine, prelude::BASE64_STANDARD};
use regex::Regex;
use reqwest::header::{HeaderValue, USER_AGENT};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::OnceCell;

use crate::{
    Cookie, HeaderMap, Kind, Manager, NewDownload, Paired, Pairing, SettingsStore, Tools, Url,
    categorize, file_name_from_url, from_js, http,
    item::Section,
    manager::{add_referrer, describe as describe_error},
    media::{self, Ask, Format, Media},
    pagesaver,
    pairing::Answer,
    sanitize_file_name, unique_path,
};

/// The windows and notifications, which this crate knows nothing about.
pub trait Host: Send + Sync {
    fn notify(&self, title: &str, body: &str);
    fn show_main(&self);
    /// "Download file info": asks before downloading
    fn show_info(&self, d: Described);
    fn show_progress(&self, id: &str);
    /// must end in `Pairing::answer`
    fn ask_pair(&self, who: Paired);
    fn quit(&self);
}

pub struct AppConfig {
    pub version: String,
}

pub struct App {
    pub config: AppConfig,
    pub settings: Arc<SettingsStore>,
    pub manager: Arc<Manager>,
    pub tools: Arc<Tools>,
    pub pairing: Pairing,
    pub host: Arc<dyn Host>,
    probes: Mutex<HashMap<String, (Instant, Probe)>>,
}

type Probe = Arc<OnceCell<Value>>;

/// A download that waits for the user's answer.
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Described {
    #[serde(flatten)]
    pub request: NewDownload,
    /// None = not known yet
    pub resumable: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub probe_error: Option<String>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Candidate {
    kind: String,
    #[serde(rename = "type")]
    media: String,
    url: String,
    ext: String,
    size: f64,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct ProbeRequest {
    page_url: String,
    src_url: String,
    title: String,
    media_kind: String,
    fb_video_ids: Vec<String>,
    candidates: Vec<Candidate>,
    cookies: Vec<Cookie>,
    user_agent: String,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct MediaRequest {
    direct: bool,
    url: String,
    format_id: String,
    convert: String,
    ext: String,
    size: f64,
    label: String,
    height: f64,
    kind: String,
    title: String,
    file_name: String,
    page_url: String,
    cookies: Vec<Cookie>,
    user_agent: String,
    thumbnail: String,
    section: Option<Section>,
    precise_cut: Option<bool>,
    duration: f64,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Batch {
    items: Vec<BatchItem>,
    subfolder: String,
    referrer: String,
    cookies: Vec<Cookie>,
    user_agent: String,
    category: String,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct BatchItem {
    url: String,
    file_name: String,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Shot {
    data_url: String,
    file_name: String,
    page_url: String,
    description: String,
}

fn is_web(url: &str) -> bool {
    Url::parse(url).is_ok_and(|u| matches!(u.scheme(), "http" | "https"))
}

fn or<'a>(a: &'a str, b: &'a str) -> &'a str {
    if a.is_empty() { b } else { a }
}

fn clock(secs: f64, sep: &str) -> String {
    let t = secs.round() as u64;
    [t / 3600, t % 3600 / 60, t % 60]
        .map(|n| format!("{n:02}"))
        .join(sep)
}

impl App {
    pub fn new(
        config: AppConfig,
        settings: Arc<SettingsStore>,
        manager: Arc<Manager>,
        tools: Arc<Tools>,
        host: Arc<dyn Host>,
    ) -> Self {
        Self {
            config,
            pairing: Pairing::new(settings.clone()),
            settings,
            manager,
            tools,
            host,
            probes: Mutex::default(),
        }
    }

    /// None = there is no such route.
    pub async fn call(
        &self,
        route: &str,
        body: Value,
        origin: &str,
    ) -> Option<Result<Value, String>> {
        Some(match route {
            "/api/ping" => Ok(json!({ "app": "ODM", "version": self.config.version,
                "engine": self.tools.has_ytdlp() })),
            "/api/pair" => self.pair(&body, origin),
            "/api/status" => Ok(json!({ "active": self.manager.active_count(),
                "speed": self.manager.total_speed() })),
            "/api/open" => {
                self.host.show_main();
                Ok(json!({ "ok": true }))
            }
            "/api/download" => self.download(body).await,
            "/api/download-batch" => self.batch(body),
            "/api/probe" => self.probe(body).await,
            "/api/media-download" => self.media_download(body).await,
            "/api/save-page" => self.save_page(body).await,
            "/api/save-image" => self.save_image(body),
            _ => return None,
        })
    }

    fn pair(&self, body: &Value, origin: &str) -> Result<Value, String> {
        let text = |k: &str| body[k].as_str().unwrap_or("");
        let status = match self
            .pairing
            .request(text("token"), text("browser"), origin)?
        {
            Answer::Allowed => "allowed",
            Answer::Blocked => "blocked",
            Answer::Pending => "pending",
            Answer::Busy => "busy",
            Answer::Ask(who) => {
                self.host.ask_pair(who);
                "pending"
            }
        };
        Ok(json!({ "status": status }))
    }

    fn category_dir(&self, id: &str) -> PathBuf {
        self.settings.get().category_dir(id)
    }

    /// Name, size, category and folder of a link. `ask_server` is false when the details came with the
    /// request: some links only work once.
    pub async fn describe(&self, mut d: NewDownload, ask_server: bool) -> Described {
        let (mut resumable, mut probe_error) = (None, None);
        if ask_server {
            resumable = Some(false);
            match self.ask_server(&d).await {
                Ok(info) => {
                    if d.file_name.is_empty() {
                        d.file_name = info.file_name;
                    }
                    d.size = info.size.map_or(-1.0, |n| n as f64);
                    d.mime = info.mime;
                    resumable = Some(info.resumable);
                }
                Err(e) => probe_error = Some(e),
            }
        }
        if d.file_name.is_empty() {
            d.file_name =
                Url::parse(&d.url).map_or_else(|_| "download".into(), |u| file_name_from_url(&u));
        }
        d.file_name = sanitize_file_name(&d.file_name);
        if d.size <= 0.0 {
            d.size = -1.0;
        }
        let s = self.settings.get();
        if d.category.is_empty() {
            d.category = categorize(&d.file_name, &d.mime, &s.categories, d.size as i64);
        }
        if d.dir.is_empty() {
            d.dir = s.category_dir(&d.category).display().to_string();
        }
        Described {
            request: d,
            resumable,
            probe_error,
        }
    }

    async fn ask_server(&self, d: &NewDownload) -> Result<crate::ServerInfo, String> {
        let url = Url::parse(&d.url).map_err(|_| "Invalid link")?;
        let mut h = HeaderMap::new();
        if let Ok(v) = HeaderValue::from_str(&d.user_agent)
            && !d.user_agent.is_empty()
        {
            h.insert(USER_AGENT, v);
        }
        add_referrer(&mut h, &d.referrer);
        let client = http::client().map_err(|e| describe_error(&e))?;
        http::probe(&client, &url, &h, &d.cookies)
            .await
            .map_err(|e| describe_error(&e))
    }

    /// Asks first when "Ask before downloading" is on. `quick`: small things, without a progress window.
    pub async fn incoming(
        &self,
        d: NewDownload,
        ask_server: bool,
        quick: bool,
    ) -> Result<Value, String> {
        if !is_web(&d.url) {
            return Err("Only http(s) links can be downloaded".into());
        }
        let (ask, show) = {
            let s = self.settings.get();
            (s.confirm_new, s.show_progress_window)
        };
        if ask {
            let d = self.describe(d, ask_server).await;
            self.host.show_info(d);
            return Ok(json!({ "ok": true, "dialog": true }));
        }
        let id = self.manager.add(d)?;
        if show && !quick {
            self.host.show_progress(&id);
        }
        Ok(json!({ "ok": true, "id": id }))
    }

    async fn download(&self, body: Value) -> Result<Value, String> {
        let from_browser = body["fromBrowser"].as_bool().unwrap_or(false);
        let quick = body["quick"].as_bool().unwrap_or(false);
        let r: NewDownload = from_js(body)?;
        let image = r.category == "image";
        let d = NewDownload {
            referrer: or(&r.referrer, &r.page_url).into(),
            thumbnail: if image { r.url.clone() } else { String::new() },
            url: r.url,
            file_name: r.file_name,
            page_url: r.page_url,
            cookies: r.cookies,
            user_agent: r.user_agent,
            mime: r.mime,
            size: r.size,
            category: r.category,
            ..NewDownload::default()
        };
        self.incoming(d, !from_browser, quick).await
    }

    /// Many files at once ("Extract images"): to the main queue, optionally in a folder named after the page.
    fn batch(&self, body: Value) -> Result<Value, String> {
        let b: Batch = from_js(body)?;
        let category = or(&b.category, "image").to_string();
        let mut dir = String::new();
        if !b.subfolder.is_empty() {
            let name: String = sanitize_file_name(&b.subfolder).chars().take(80).collect();
            let path = self.category_dir(&category).join(name.trim_end());
            dir = path.display().to_string();
        }
        let mut count = 0;
        for x in b.items.into_iter().filter(|x| is_web(&x.url)).take(2000) {
            let added = self.manager.add(NewDownload {
                url: x.url,
                file_name: x.file_name,
                dir: dir.clone(),
                category: category.clone(),
                referrer: b.referrer.clone(),
                page_url: b.referrer.clone(),
                cookies: b.cookies.clone(),
                user_agent: b.user_agent.clone(),
                queue: true,
                description: if b.subfolder.is_empty() {
                    String::new()
                } else {
                    format!("From {}", b.subfolder)
                },
                ..NewDownload::default()
            });
            count += usize::from(added.is_ok());
        }
        if count > 0 {
            self.manager.start_queue();
        }
        let s = if count == 1 { "" } else { "s" };
        self.host
            .notify("Images added", &format!("{count} image{s} downloading"));
        Ok(json!({ "ok": true, "count": count }))
    }

    async fn save_page(&self, body: Value) -> Result<Value, String> {
        let snap: pagesaver::Snapshot = from_js(body)?;
        if snap.html.is_empty() || snap.url.is_empty() {
            return Err("Nothing to save".into());
        }
        let url = snap.url.clone();
        let r = pagesaver::save(snap, &self.category_dir("webpage")).await?;
        let mut note = format!("Web page · {} files", r.files);
        if r.failed > 0 {
            note += &format!(" · {} could not be fetched", r.failed);
        }
        self.manager
            .add_completed(&url, &url, &r.path, "webpage", &note);
        Ok(json!({ "ok": true, "files": r.files, "failed": r.failed, "path": r.path }))
    }

    /// A picture of a video, taken by the extension.
    fn save_image(&self, body: Value) -> Result<Value, String> {
        let b: Shot = from_js(body)?;
        let (ext, data) = b
            .data_url
            .strip_prefix("data:image/")
            .and_then(|r| r.split_once(";base64,"))
            .ok_or("No image data")?;
        let ext = match ext {
            "png" | "webp" => ext,
            "jpeg" => "jpg",
            _ => return Err("No image data".into()),
        };
        let data = BASE64_STANDARD.decode(data).map_err(|_| "No image data")?;
        let dir = self.category_dir("image").join("Screenshots");
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let name = sanitize_file_name(or(&b.file_name, "Screenshot"));
        let path = unique_path(&dir.join(format!("{name}.{ext}")));
        fs::write(&path, data).map_err(|e| e.to_string())?;
        let note = or(&b.description, "Video screenshot");
        self.manager
            .add_completed(&b.page_url, &b.page_url, &path, "image", note);
        Ok(json!({ "ok": true, "path": path }))
    }

    async fn media_download(&self, body: Value) -> Result<Value, String> {
        let b: MediaRequest = from_js(body)?;
        let ext = or(&b.ext, "mp4").to_string();
        let title = sanitize_file_name(or(&b.title, "media"));
        let clip = b.section.filter(|s| s.end > s.start);
        // a part of a plain file still needs yt-dlp
        if b.direct && clip.is_none() {
            let d = NewDownload {
                url: b.url,
                file_name: or(&b.file_name, &format!("{title}.{ext}")).into(),
                referrer: b.page_url.clone(),
                page_url: b.page_url,
                cookies: b.cookies,
                user_agent: b.user_agent,
                size: b.size,
                thumbnail: b.thumbnail,
                ..NewDownload::default()
            };
            return self.incoming(d, true, false).await;
        }
        let (mut name, mut size, mut note) = (title, b.size, b.label);
        if let Some(c) = clip {
            name += &format!(" [{} - {}]", clock(c.start, "."), clock(c.end, "."));
            if b.duration > 0.0 {
                size = (size * (c.end - c.start) / b.duration).round();
            }
            note += &format!(" · part {}–{}", clock(c.start, ":"), clock(c.end, ":"));
        }
        let d = NewDownload {
            kind: Kind::Media,
            url: b.url,
            file_name: format!("{name}.{ext}"),
            format_id: b.format_id,
            convert: b.convert,
            ext,
            height: b.height,
            kind_hint: b.kind,
            section: clip,
            precise_cut: b.precise_cut,
            size,
            cookies: b.cookies,
            user_agent: b.user_agent,
            referrer: b.page_url.clone(),
            page_url: b.page_url,
            thumbnail: b.thumbnail,
            description: note,
            ..NewDownload::default()
        };
        self.incoming(d, false, false).await
    }

    // ---------- qualities of a video ----------
    /// The extension asks again whenever its menu opens, so answers are kept for ten minutes.
    async fn probe(&self, body: Value) -> Result<Value, String> {
        let r: ProbeRequest = from_js(body)?;
        let urls: Vec<_> = r.candidates.iter().map(|c| c.url.as_str()).collect();
        let key = format!("{}|{}|{}", r.page_url, r.src_url, urls.join(","));
        let cell = {
            let mut all = self.probes.lock().expect("no panics while locked");
            all.retain(|_, (t, _)| t.elapsed() < Duration::from_secs(600));
            all.entry(key.clone())
                .or_insert_with(|| (Instant::now(), Probe::default()))
                .1
                .clone()
        };
        let answer = cell.get_or_init(|| self.look_for_media(r)).await.clone();
        if answer["error"].is_string() {
            let mut all = self.probes.lock().expect("no panics while locked");
            all.remove(&key);
        }
        Ok(answer)
    }

    async fn look_for_media(&self, r: ProbeRequest) -> Value {
        let (mut found, mut problem): (Option<Media>, _) = (None, String::new());
        let engine = self.tools.has_ytdlp();
        if engine {
            for url in targets(&r) {
                let ask = Ask {
                    url: &url,
                    cookies: &r.cookies,
                    user_agent: &r.user_agent,
                    referrer: &r.page_url,
                    prefer_audio: r.media_kind == "audio",
                    timeout: Duration::from_secs(40),
                };
                match media::probe(&self.tools, ask).await {
                    Ok(m) if !m.formats.is_empty() => {
                        found = Some(m);
                        break;
                    }
                    Ok(_) => {}
                    Err(e) => problem = e,
                }
            }
        }
        let mut out = found.unwrap_or_default();
        if out.title.is_empty() {
            out.title = or(&r.title, "media").into();
        }
        // files the browser has seen, when yt-dlp found nothing of the wanted kind
        if !out.formats.iter().any(|f| f.kind == r.media_kind) {
            let files = r.candidates.iter().filter(|c| c.kind == "file");
            out.formats.extend(files.take(6).map(|c| {
                let audio = c.media == "audio";
                Format {
                    kind: if audio { "audio" } else { "video" },
                    direct: true,
                    url: c.url.clone(),
                    label: if audio { "Audio file" } else { "Video file" }.into(),
                    tag: "Direct".into(),
                    ext: or(&c.ext, "mp4").into(),
                    size: c.size,
                    ..Format::default()
                }
            }));
        }
        if out.formats.is_empty() {
            let text = if engine {
                or(&problem, "No downloadable media found")
            } else {
                "The media engine is not installed yet. Open ODM › Options › Media engine."
            };
            return json!({ "error": text, "engineMissing": !engine });
        }
        serde_json::to_value(out).unwrap_or_default()
    }

    /// From ODM's own "Add URL" window.
    pub async fn probe_media(&self, url: &str) -> Result<Media, String> {
        if !is_web(url) {
            return Err("Enter a link that starts with http:// or https://".into());
        }
        if !self.tools.has_ytdlp() {
            return Err("The media engine is not installed yet".into());
        }
        let ask = Ask {
            url,
            cookies: &[],
            user_agent: "",
            referrer: "",
            prefer_audio: false,
            timeout: Duration::from_secs(45),
        };
        media::probe(&self.tools, ask).await
    }

    /// Files the windows may show: finished downloads and their small pictures.
    pub fn may_show(&self, path: &Path, thumbs: &Path) -> bool {
        path.parent() == Some(thumbs) || self.manager.owns(path)
    }
}

/// Addresses to try, best first.
fn targets(r: &ProbeRequest) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    // Facebook's feed and messages aren't video pages: use the video ids seen on the network
    let facebook = ["facebook.com", "messenger.com"]
        .iter()
        .any(|h| r.page_url.contains(h));
    let video_page =
        Regex::new(r"/(videos|reel|watch|posts|share/[vr])\b|story\.php|[?&]v=").expect("tested");
    if facebook && !video_page.is_match(&r.page_url) {
        let ids = r
            .fb_video_ids
            .iter()
            .filter(|id| id.bytes().all(|b| b.is_ascii_digit()));
        out.extend(
            ids.take(2)
                .map(|id| format!("https://www.facebook.com/watch/?v={id}")),
        );
    } else {
        out.push(r.page_url.clone());
    }
    let streams = r
        .candidates
        .iter()
        .filter(|c| c.kind == "hls" || c.kind == "dash");
    out.extend(streams.take(2).map(|c| c.url.clone()));
    if !out.contains(&r.src_url) {
        out.push(r.src_url.clone());
    }
    out.retain(|u| is_web(u));
    out
}
