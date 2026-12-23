//! `odmfile:` shows finished downloads (previews, video length) and their small pictures inside the windows.
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
};

use odm_core::ext_of;
use percent_encoding::percent_decode_str;
use tauri::{
    AppHandle,
    http::{Request, Response, StatusCode, header},
};

use crate::{platform, shell};

const MAX_CHUNK: u64 = 4 * 1024 * 1024;

fn mime(path: &Path) -> &'static str {
    match ext_of(&path.to_string_lossy()).as_str() {
        "jpg" | "jpeg" | "jfif" => "image/jpeg",
        "png" => "image/png",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "bmp" => "image/bmp",
        "avif" => "image/avif",
        "ico" => "image/x-icon",
        "svg" => "image/svg+xml",
        "mp4" | "m4v" | "mov" => "video/mp4",
        "webm" | "mkv" => "video/webm",
        "ogv" => "video/ogg",
        "mp3" => "audio/mpeg",
        "m4a" => "audio/mp4",
        "aac" => "audio/aac",
        "ogg" | "opus" => "audio/ogg",
        "wav" => "audio/wav",
        "flac" => "audio/flac",
        // never a web page
        _ => "application/octet-stream",
    }
}

fn range(value: &str, len: u64) -> Option<(u64, u64)> {
    let (a, b) = value.strip_prefix("bytes=")?.split_once('-')?;
    let last = len.checked_sub(1)?;
    let (from, to) = if a.is_empty() {
        (len.saturating_sub(b.parse().ok()?), last)
    } else {
        (a.parse().ok()?, b.parse().unwrap_or(last).min(last))
    };
    (from <= to).then_some((from, to))
}

pub fn serve(app: &AppHandle, req: &Request<Vec<u8>>) -> Response<Vec<u8>> {
    let empty = |code: StatusCode| {
        let mut r = Response::new(vec![]);
        *r.status_mut() = code;
        r
    };
    let path = percent_decode_str(req.uri().path().trim_start_matches('/'))
        .decode_utf8_lossy()
        .into_owned();
    let path = PathBuf::from(path);
    let shell = shell::of(app);
    if !shell.core.may_show(&path, &shell.data.join("thumbs")) {
        return empty(StatusCode::FORBIDDEN);
    }
    let read = || -> std::io::Result<Response<Vec<u8>>> {
        let mut f = File::open(&path)?;
        let len = f.metadata()?.len();
        let asked = req
            .headers()
            .get(header::RANGE)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| range(v, len));
        let mut res = Response::builder()
            .header(header::CONTENT_TYPE, mime(&path))
            .header(header::ACCEPT_RANGES, "bytes")
            .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff");
        let mut data = vec![];
        if let Some((from, to)) = asked {
            let to = to.min(from + MAX_CHUNK - 1);
            f.seek(SeekFrom::Start(from))?;
            f.take(to - from + 1).read_to_end(&mut data)?;
            res = res
                .status(StatusCode::PARTIAL_CONTENT)
                .header(header::CONTENT_RANGE, format!("bytes {from}-{to}/{len}"));
        } else {
            f.take(256 * 1024 * 1024).read_to_end(&mut data)?;
        }
        Ok(res.body(data).expect("valid headers"))
    };
    read().unwrap_or_else(|_| empty(StatusCode::NOT_FOUND))
}

/// A small JPG of a finished download, kept in the data folder.
pub async fn thumbnail(app: &AppHandle, id: &str) -> Option<PathBuf> {
    let shell = shell::of(app);
    let v = shell.core.manager.get(id)?;
    if v.completed_at == 0 {
        return None;
    }
    let made = std::fs::metadata(&v.save_path).ok()?.modified().ok()?;
    let made = made.duration_since(std::time::UNIX_EPOCH).ok()?.as_millis();
    let folder = shell.data.join("thumbs");
    let out = folder.join(format!("{id}-{made}.jpg"));
    if out.exists() {
        return Some(out);
    }
    let _turn = shell.thumbs.acquire().await.ok()?;
    let job = move || {
        std::fs::create_dir_all(folder).ok()?;
        platform::thumbnail(&v.save_path, 320)?
            .to_rgb8()
            .save(&out)
            .ok()?;
        Some(out)
    };
    tauri::async_runtime::spawn_blocking(job).await.ok()?
}
