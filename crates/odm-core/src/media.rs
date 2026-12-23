//! yt-dlp: lists every quality of a page or stream, and downloads the chosen one.
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    process::Stdio,
    sync::atomic::{AtomicU32, Ordering::Relaxed},
    time::{Duration, Instant},
};

use serde::Serialize;
use serde_json::Value;
use tokio::{
    io::{AsyncBufReadExt, AsyncRead, BufReader},
    process::Command,
    sync::mpsc,
};
use tokio_util::sync::CancellationToken;

use crate::{Cookie, Item, Tools, process, sanitize_file_name};

pub enum MediaEvent {
    Progress {
        downloaded: f64,
        total: f64,
        speed: f64,
        eta: f64,
    },
    Merging,
}

/// Deleted when it goes out of use.
struct CookieFile(PathBuf);

impl Drop for CookieFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

fn cookie_file(cookies: &[Cookie], dir: &Path) -> Option<CookieFile> {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    if cookies.is_empty() {
        return None;
    }
    let yes = |b| if b { "TRUE" } else { "FALSE" };
    let mut text = String::from("# Netscape HTTP Cookie File\n");
    for c in cookies {
        if [&c.name, &c.value, &c.domain, &c.path]
            .iter()
            .any(|s| s.contains(['\t', '\n', '\r']))
        {
            continue;
        }
        let bare = c.domain.trim_start_matches('.');
        let domain = if c.host_only {
            bare.to_string()
        } else {
            format!(".{bare}")
        };
        text += &format!(
            "{domain}\t{}\t{}\t{}\t{}\t{}\t{}\n",
            yes(!c.host_only),
            c.path,
            yes(c.secure),
            c.expiration_date as i64,
            c.name,
            c.value
        );
    }
    // in ODM's own folder, which other accounts of the PC can't read
    fs::create_dir_all(dir).ok()?;
    let path = dir.join(format!(
        "cookies-{}-{}.txt",
        std::process::id(),
        NEXT.fetch_add(1, Relaxed)
    ));
    let file = CookieFile(path);
    fs::write(&file.0, text).ok()?;
    Some(file)
}

fn ytdlp(tools: &Tools, user_agent: &str, referrer: &str, cookies: Option<&CookieFile>) -> Command {
    let mut c = process::command(tools.exe("yt-dlp"));
    c.args(["--ignore-config", "--no-warnings", "--no-playlist"])
        .args(["--color", "never", "--encoding", "utf-8"])
        .env("PYTHONIOENCODING", "utf-8")
        .env("PYTHONUTF8", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    if tools.exe("deno").exists() {
        c.arg("--js-runtimes")
            .arg(format!("deno:{}", tools.exe("deno").display()));
    }
    if tools.exe("ffmpeg").exists() {
        c.arg("--ffmpeg-location").arg(tools.dir());
    }
    if !user_agent.is_empty() {
        c.args(["--user-agent", user_agent]);
    }
    if !referrer.is_empty() {
        c.args(["--referer", referrer]);
    }
    if let Some(f) = cookies {
        c.arg("--cookies").arg(&f.0);
    }
    c
}

// ---------- listing ----------
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Format {
    pub kind: &'static str,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub id: String,
    /// a plain file: `url` is downloaded without yt-dlp
    pub direct: bool,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub url: String,
    pub label: String,
    pub tag: String,
    pub ext: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub convert: String,
    pub size: f64,
    pub approx: bool,
    pub height: f64,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Media {
    pub title: String,
    pub thumbnail: String,
    pub duration: f64,
    pub extractor: String,
    pub webpage: String,
    pub formats: Vec<Format>,
    pub source: String,
}

pub struct Ask<'a> {
    pub url: &'a str,
    pub cookies: &'a [Cookie],
    pub user_agent: &'a str,
    pub referrer: &'a str,
    pub prefer_audio: bool,
    pub timeout: Duration,
}

const AUDIO: [&str; 9] = [
    "mp3", "m4a", "aac", "ogg", "oga", "opus", "wav", "flac", "weba",
];

fn text<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key].as_str().unwrap_or("")
}
fn num(v: &Value, key: &str) -> f64 {
    v[key].as_f64().unwrap_or(0.0)
}
fn first(values: &[&str], otherwise: &str) -> String {
    values
        .iter()
        .find(|s| !s.is_empty())
        .unwrap_or(&otherwise)
        .to_string()
}
fn audio_only(f: &Value) -> bool {
    match text(f, "vcodec") {
        "none" => true,
        "" if AUDIO.contains(&text(f, "ext")) => true,
        _ => text(f, "resolution") == "audio only",
    }
}

pub async fn probe(tools: &Tools, ask: Ask<'_>) -> Result<Media, String> {
    let cookies = cookie_file(ask.cookies, tools.dir());
    let mut child = ytdlp(tools, ask.user_agent, ask.referrer, cookies.as_ref())
        .args(["-J", "--", ask.url])
        .spawn()
        .map_err(|e| format!("yt-dlp could not be started: {e}"))?;
    let (mut out, mut err) = (vec![], vec![]);
    let mut stdout = child.stdout.take().expect("piped");
    let mut stderr = child.stderr.take().expect("piped");
    let work = async {
        use tokio::io::AsyncReadExt;
        let _ = tokio::join!(stdout.read_to_end(&mut out), stderr.read_to_end(&mut err));
        child.wait().await
    };
    let status = match tokio::time::timeout(ask.timeout, work).await {
        Ok(s) => s.map_err(|e| e.to_string())?,
        Err(_) => {
            process::kill_tree(&mut child).await;
            return Err("Timed out while analyzing the media".into());
        }
    };
    if !status.success() {
        let err = String::from_utf8_lossy(&err);
        let line = err
            .lines()
            .find(|l| l.starts_with("ERROR:"))
            .or(err.lines().last());
        return Err(line.unwrap_or("yt-dlp failed").trim().to_string());
    }
    let info: Value =
        serde_json::from_slice(&out).map_err(|_| "yt-dlp gave an answer ODM can't read")?;
    Ok(choose_entry(&info, ask.url, ask.prefer_audio))
}

/// A page can hold several videos: take the first of the wanted kind.
fn choose_entry(info: &Value, url: &str, prefer_audio: bool) -> Media {
    let entries: Vec<&Value> = info["entries"]
        .as_array()
        .map(|e| e.iter().filter(|e| e.is_object()).collect())
        .unwrap_or_default();
    if text(info, "_type") != "playlist" || entries.is_empty() {
        return normalize(info, url);
    }
    let is_video = |e: &Value| match e["formats"].as_array() {
        Some(f) => f.iter().any(|f| !audio_only(f)),
        None => !audio_only(e),
    };
    let entry = entries
        .iter()
        .copied()
        .find(|e| is_video(e) != prefer_audio)
        .unwrap_or(entries[0]);
    let formats = entry["formats"].as_array();
    let only = match formats {
        Some(f) if f.len() > 1 => "",
        Some(f) if f.len() == 1 => text(&f[0], "url"),
        _ => text(entry, "url"),
    };
    // a page with several files: download the chosen file itself
    normalize(entry, if only.starts_with("http") { only } else { url })
}

/// Turns yt-dlp's long list into a short menu: one line per resolution, plus audio.
fn normalize(info: &Value, source: &str) -> Media {
    let duration = num(info, "duration");
    let single = [info.clone()];
    let all: &[Value] = match info["formats"].as_array() {
        Some(f) => f,
        None => &single,
    };
    let usable: Vec<&Value> = all
        .iter()
        .filter(|f| {
            let id = text(f, "format_id");
            let storyboard = id
                .strip_prefix("sb")
                .is_some_and(|r| r.starts_with(|c: char| c.is_ascii_digit()));
            !text(f, "url").is_empty()
                && !storyboard
                && !id.starts_with("mhtml")
                && text(f, "ext") != "mhtml"
                && text(f, "protocol") != "mhtml"
        })
        .collect();
    let size_of = |f: &Value| {
        [
            num(f, "filesize"),
            num(f, "filesize_approx"),
            num(f, "tbr") * 125.0 * duration,
        ]
        .into_iter()
        .find(|n| *n > 0.0)
        .unwrap_or(0.0)
        .round()
    };
    let rate = |f: &Value| {
        let abr = num(f, "abr");
        if abr > 0.0 { abr } else { num(f, "tbr") }
    };
    let best = |ok: &dyn Fn(&Value) -> bool| {
        let mut top: Option<&Value> = None;
        for &f in &usable {
            if audio_only(f)
                && text(f, "acodec") != "none"
                && ok(f)
                && top.is_none_or(|t| rate(f) > rate(t))
            {
                top = Some(f);
            }
        }
        top
    };
    let best_audio = best(&|_| true);
    let best_m4a = best(&|f| text(f, "ext") == "m4a").or(best_audio);

    let score = |f: &Value| {
        let codec = text(f, "vcodec");
        let mut n = num(f, "tbr");
        if text(f, "ext") == "mp4" {
            n += 1e7;
        }
        if codec.contains("avc") || codec.contains("h264") {
            n += 5e6;
        }
        if !matches!(text(f, "acodec"), "" | "none") {
            n += 1e6;
        }
        n
    };
    let mut by_height: BTreeMap<u32, &Value> = BTreeMap::new();
    for &f in usable.iter().filter(|f| !audio_only(f)) {
        by_height
            .entry(num(f, "height") as u32)
            .and_modify(|cur| {
                if score(f) > score(cur) {
                    *cur = f;
                }
            })
            .or_insert(f);
    }
    let mut formats = vec![];
    for (&h, &f) in by_height.iter().rev() {
        let mp4 = text(f, "ext") == "mp4";
        let audio = (text(f, "acodec") == "none")
            .then_some(if mp4 { best_m4a } else { best_audio })
            .flatten();
        let note = text(f, "format_note");
        let fps = num(f, "fps");
        formats.push(Format {
            kind: "video",
            id: match audio {
                Some(a) => format!("{}+{}", text(f, "format_id"), text(a, "format_id")),
                None => text(f, "format_id").into(),
            },
            label: match h {
                0 if note.is_empty()
                    || ["unknown", "default"].contains(&note.to_lowercase().as_str()) =>
                {
                    "Best quality".into()
                }
                0 => note.into(),
                _ if fps > 30.0 => format!("{h}p{}", fps.round()),
                _ => format!("{h}p"),
            },
            tag: match h {
                2160.. => "4K",
                1440.. => "2K",
                720.. => "HD",
                _ => "",
            }
            .into(),
            ext: if audio.is_some() {
                "mp4".into()
            } else {
                first(&[text(f, "ext")], "mp4")
            },
            size: size_of(f) + audio.map_or(0.0, size_of),
            approx: num(f, "filesize") <= 0.0,
            height: h.into(),
            ..Format::default()
        });
    }
    let mp3 = Format {
        kind: "audio",
        label: "MP3 audio".into(),
        ext: "mp3".into(),
        convert: "mp3".into(),
        approx: true,
        ..Format::default()
    };
    if let Some(a) = best_audio {
        let abr = num(a, "abr");
        formats.push(Format {
            id: text(a, "format_id").into(),
            tag: "Best".into(),
            size: size_of(a),
            ..mp3
        });
        formats.push(Format {
            kind: "audio",
            id: text(a, "format_id").into(),
            label: if abr > 0.0 {
                format!("Original audio {}k", abr.round())
            } else {
                "Original audio".into()
            },
            ext: text(a, "ext").into(),
            size: size_of(a),
            approx: num(a, "filesize") <= 0.0,
            ..Format::default()
        });
    } else if usable
        .iter()
        .any(|f| !audio_only(f) && text(f, "acodec") != "none")
    {
        // sources without a separate sound track: take it out of the best video
        formats.push(Format {
            id: "best".into(),
            tag: "Extract".into(),
            ..mp3
        });
    }
    Media {
        title: first(&[text(info, "title"), text(info, "id")], "media"),
        thumbnail: text(info, "thumbnail").into(),
        duration,
        extractor: first(&[text(info, "extractor_key"), text(info, "extractor")], ""),
        webpage: text(info, "webpage_url").into(),
        formats,
        source: source.into(),
    }
}

// ---------- files ----------
fn outputs(dir: &Path, stem: &str) -> Vec<(PathBuf, String)> {
    let Ok(list) = fs::read_dir(dir) else {
        return vec![];
    };
    list.flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let rest = name.strip_prefix(stem)?.strip_prefix('.')?.to_string();
            Some((e.path(), rest))
        })
        .collect()
}

/// Only yt-dlp's unfinished files of exactly this name (Title.f137.mp4, Title.mp4.part, Title.temp.mp4…).
pub fn leftovers(dir: &Path, stem: &str) -> Vec<PathBuf> {
    if stem.is_empty() {
        return vec![];
    }
    let word = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_alphanumeric() || c == '_');
    let track = |s: &str| {
        // every format id has a digit, "T.final.mp4" is somebody else's file
        s.strip_prefix('f').is_some_and(|r| {
            r.contains(|c: char| c.is_ascii_digit())
                && r.chars().all(|c| c.is_alphanumeric() || "_-".contains(c))
        })
    };
    let unfinished = |s: &str| s == "part" || s == "ytdl" || s.starts_with("part-Frag");
    let ours = |rest: &str| match rest.split('.').collect::<Vec<_>>()[..] {
        [a, b] => (word(a) && unfinished(b)) || ((track(a) || a == "temp") && word(b)),
        [a, b, c] => track(a) && word(b) && unfinished(c),
        _ => false,
    };
    outputs(dir, &safe_stem(stem))
        .into_iter()
        .filter(|(_, rest)| ours(rest))
        .map(|(p, _)| p)
        .collect()
}

fn find_output(dir: &Path, stem: &str) -> Option<PathBuf> {
    outputs(dir, stem)
        .into_iter()
        .filter(|(_, rest)| {
            !rest.contains('.') && !matches!(rest.as_str(), "part" | "ytdl" | "temp")
        })
        .map(|(p, _)| p)
        .max_by_key(|p| fs::metadata(p).map_or(0, |m| m.len()))
}

/// "%" has a meaning in yt-dlp's file names.
fn safe_stem(stem: &str) -> String {
    sanitize_file_name(stem).replace('%', "％")
}

// ---------- downloading ----------
fn arguments(it: &Item, connections: usize, limit: u64) -> Vec<String> {
    let mut a: Vec<String> = [
        "--newline",
        "--continue",
        "--no-mtime",
        // --print makes yt-dlp quiet, --progress brings the progress lines back
        "--progress",
        "--progress-template",
        "download:ODMP %(progress.downloaded_bytes)s %(progress.total_bytes)s %(progress.total_bytes_estimate)s %(progress.speed)s %(progress.eta)s",
        "--print",
        "after_move:ODMF %(filepath)s",
        "-N",
    ]
    .map(String::from)
    .into();
    a.push(connections.min(16).to_string());
    let mut add = |args: &[&str]| a.extend(args.iter().map(|s| s.to_string()));
    let out = it
        .folder()
        .join(safe_stem(&it.stem) + ".%(ext)s")
        .display()
        .to_string();
    add(&["-o", &out]);
    if limit > 0 {
        add(&["-r", &limit.to_string()]);
    }
    if let Some(s) = it.section {
        add(&[
            "--download-sections",
            &format!("*{:.2}-{:.2}", s.start, s.end),
        ]);
        let mut ff = String::new();
        if !it.audio_only && it.convert != "mp3" && it.precise_cut {
            // encoded again so the clip starts on a clean picture (a plain copy starts with blocks)
            add(&["--force-keyframes-at-cuts"]);
            ff += if it.ext == "webm" {
                "-c:v libvpx-vp9 -deadline realtime -cpu-used 8 -row-mt 1 -crf 30 -b:v 0 -c:a libopus -b:a 160k "
            } else {
                "-c:v libx264 -preset veryfast -crf 18 -pix_fmt yuv420p -c:a aac -b:a 192k "
            };
        }
        // ffmpeg does this part, and it reports the time written instead of yt-dlp's bytes
        add(&[
            "--downloader-args",
            &format!("ffmpeg_o:{ff}-progress pipe:1 -nostats"),
        ]);
    }
    let id = it.format_id.as_str();
    let h = it.height as u32;
    // then the closest equivalent: format ids can differ between a page and its stream
    let otherwise = if h > 0 {
        format!("bv*[height<={h}]+ba/b[height<={h}]/bv*+ba/b")
    } else {
        "bv*+ba/b".into()
    };
    let prefer = |rest: &str| {
        if id.is_empty() || id == "best" {
            rest.to_string()
        } else {
            format!("{id}/{rest}")
        }
    };
    if it.convert == "mp3" {
        add(&["-f", &prefer("bestaudio/best"), "-x"]);
        add(&["--audio-format", "mp3", "--audio-quality", "0"]);
    } else if it.audio_only {
        add(&["-f", &prefer("bestaudio/best")]);
    } else {
        add(&["-f", &prefer(&otherwise)]);
        if id.contains('+') {
            let to = if it.ext == "webm" { "webm" } else { "mp4" };
            add(&["--merge-output-format", to]);
        }
    }
    add(&["--", &it.url]);
    a
}

/// Reads yt-dlp's (and ffmpeg's) lines.
#[derive(Default)]
struct Reader {
    clip_len: f64,
    size: f64,
    /// video and sound are fetched one after the other: bytes of the finished ones
    base: f64,
    last: f64,
    last_total: f64,
    clip_since: Option<Instant>,
    clip_bytes: f64,
    path: Option<PathBuf>,
    error: String,
}

impl Reader {
    fn line(&mut self, line: &str) -> Option<MediaEvent> {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix("ODMP ") {
            let n: Vec<f64> = rest.split(' ').map(|x| x.parse().unwrap_or(0.0)).collect();
            let [got, total, estimate, speed, eta] = n[..] else {
                return None;
            };
            let total = if total > 0.0 { total } else { estimate };
            if got + 1024.0 < self.last {
                self.base += if self.last_total > 0.0 {
                    self.last_total
                } else {
                    self.last
                };
                self.last_total = 0.0;
            }
            self.last = got;
            if total > 0.0 {
                self.last_total = total;
            }
            return Some(MediaEvent::Progress {
                downloaded: self.base + got,
                total: (self.base + total).round(),
                speed,
                eta,
            });
        }
        if let Some(path) = line.strip_prefix("ODMF ") {
            self.path = Some(path.into());
        } else if let Some(e) = line.strip_prefix("ERROR:") {
            self.error = e.trim().into();
        } else if [
            "[Merger]",
            "[ExtractAudio]",
            "[VideoConvertor]",
            "[FixupM3u8]",
        ]
        .iter()
        .any(|t| line.contains(t))
        {
            return Some(MediaEvent::Merging);
        } else if self.clip_len > 0.0 {
            if let Some(n) = line.strip_prefix("total_size=") {
                self.clip_bytes = n.parse().unwrap_or(self.clip_bytes);
            } else if let Some(us) = line.strip_prefix("out_time_us=") {
                let written = us.parse::<f64>().unwrap_or(0.0) / 1e6;
                let done = (written / self.clip_len).clamp(0.0, 0.995);
                let secs = self
                    .clip_since
                    .get_or_insert_with(Instant::now)
                    .elapsed()
                    .as_secs_f64();
                return Some(MediaEvent::Progress {
                    downloaded: (done * self.size.max(0.0)).round(),
                    total: 0.0,
                    speed: if secs > 0.5 {
                        self.clip_bytes / secs
                    } else {
                        0.0
                    },
                    eta: if done > 0.01 && secs > 1.0 {
                        secs / done * (1.0 - done)
                    } else {
                        0.0
                    },
                });
            }
        }
        None
    }
}

async fn read_lines(from: impl AsyncRead + Unpin, to: mpsc::Sender<String>) {
    let (mut from, mut line) = (BufReader::new(from), vec![]);
    while matches!(from.read_until(b'\n', &mut line).await, Ok(n) if n > 0) {
        if to
            .send(String::from_utf8_lossy(&line).into_owned())
            .await
            .is_err()
        {
            return;
        }
        line.clear();
    }
}

/// Ok(None) = paused.
pub async fn run(
    tools: &Tools,
    it: Item,
    connections: usize,
    limit: u64,
    stop: CancellationToken,
    on_event: impl Fn(MediaEvent),
) -> Result<Option<PathBuf>, String> {
    if !tools.exe("yt-dlp").exists() {
        return Err("Media engine not installed — open Options › Media engine".into());
    }
    fs::create_dir_all(it.folder()).map_err(|e| e.to_string())?;
    let agent = it.headers.get("User-Agent").map_or("", String::as_str);
    let cookies = cookie_file(&it.cookies, tools.dir());
    let mut child = ytdlp(tools, agent, &it.referrer, cookies.as_ref())
        .args(arguments(&it, connections, limit))
        .spawn()
        .map_err(|e| format!("yt-dlp could not be started: {e}"))?;
    let (tx, mut lines) = mpsc::channel(256);
    tokio::spawn(read_lines(child.stdout.take().expect("piped"), tx.clone()));
    tokio::spawn(read_lines(child.stderr.take().expect("piped"), tx));
    let mut reader = Reader {
        clip_len: it.section.map_or(0.0, |s| s.end - s.start),
        size: it.size,
        ..Reader::default()
    };
    loop {
        tokio::select! {
            () = stop.cancelled() => {
                process::kill_tree(&mut child).await;
                return Ok(None);
            }
            line = lines.recv() => match line {
                Some(l) => if let Some(e) = reader.line(&l) { on_event(e) },
                None => break,
            },
        }
    }
    let status = child.wait().await.map_err(|e| e.to_string())?;
    if !status.success() {
        return Err(if reader.error.is_empty() {
            format!("yt-dlp stopped ({status})")
        } else {
            reader.error
        });
    }
    reader
        .path
        .filter(|p| p.exists())
        .or_else(|| find_output(it.folder(), &safe_stem(&it.stem)))
        .map(Some)
        .ok_or_else(|| "yt-dlp finished, but its file was not found".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn one_line_per_resolution() {
        let info = json!({ "title": "T", "duration": 10.0, "formats": [
            { "format_id": "sb0", "url": "x", "ext": "mhtml" },
            { "format_id": "a1", "url": "x", "ext": "webm", "vcodec": "none", "acodec": "opus", "abr": 160.0, "filesize": 200 },
            { "format_id": "a2", "url": "x", "ext": "m4a", "vcodec": "none", "acodec": "aac", "abr": 128.0, "filesize": 100 },
            { "format_id": "v1", "url": "x", "ext": "webm", "vcodec": "vp9", "acodec": "none", "height": 1080, "tbr": 9.0, "fps": 60 },
            { "format_id": "v2", "url": "x", "ext": "mp4", "vcodec": "avc1", "acodec": "none", "height": 1080, "filesize": 1000, "fps": 60 },
            { "format_id": "v3", "url": "x", "ext": "mp4", "vcodec": "avc1", "acodec": "aac", "height": 360, "tbr": 8.0 } ] });
        let m = normalize(&info, "src");
        let got: Vec<_> = m
            .formats
            .iter()
            .map(|f| (f.id.as_str(), f.label.as_str(), f.ext.as_str(), f.size))
            .collect();
        assert_eq!(
            got,
            [
                ("v2+a2", "1080p60", "mp4", 1100.0),
                ("v3", "360p", "mp4", 10000.0),
                ("a1", "MP3 audio", "mp3", 200.0),
                ("a1", "Original audio 160k", "webm", 200.0),
            ]
        );
    }

    #[test]
    fn adds_up_video_and_sound() {
        let mut r = Reader::default();
        let mut at = |l: &str| match r.line(l) {
            Some(MediaEvent::Progress {
                downloaded, total, ..
            }) => (downloaded, total),
            _ => panic!("no progress"),
        };
        assert_eq!(at("ODMP 500000 1000000 NA 10.5 3"), (5e5, 1e6));
        assert_eq!(at("ODMP 1000000 1000000 NA NA NA"), (1e6, 1e6));
        assert_eq!(
            at("ODMP 1024 NA 200000.0 NA NA"),
            (1_001_024.0, 1_200_000.0)
        );
        assert!(matches!(
            r.line("[Merger] Merging formats"),
            Some(MediaEvent::Merging)
        ));
        r.line("ODMF /tmp/ملف.mp4");
        assert_eq!(r.path.unwrap(), Path::new("/tmp/ملف.mp4"));
    }

    #[test]
    fn deletes_only_its_own_leftovers() {
        let dir = std::env::temp_dir().join(format!("odm-left-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let ours = [
            "T.f137.mp4",
            "T.mp4.part",
            "T.f137.mp4.part",
            "T.temp.mp4",
            "T.mp4.ytdl",
        ];
        let others = ["T.mp4", "T.srt", "T2.mp4.part", "T.v2.zip", "T.final.mp4"];
        for n in ours.iter().chain(&others) {
            fs::write(dir.join(n), "x").unwrap();
        }
        let mut found: Vec<_> = leftovers(&dir, "T")
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        found.sort();
        let mut want = ours.map(String::from);
        want.sort();
        assert_eq!(found, want);
        fs::remove_dir_all(dir).unwrap();
    }
}
