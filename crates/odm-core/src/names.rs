use std::path::{Path, PathBuf};

use reqwest::{
    Url,
    header::{CONTENT_DISPOSITION, HeaderMap},
};

const RESERVED: [&str; 4] = ["con", "prn", "aux", "nul"];

const MAX_CHARS: usize = 180;

/// The usual extension of a file type, for links whose name has none.
const MIME_EXT: [(&str, &str); 32] = [
    ("video/mp4", "mp4"),
    ("video/webm", "webm"),
    ("video/x-matroska", "mkv"),
    ("video/quicktime", "mov"),
    ("audio/mpeg", "mp3"),
    ("audio/mp4", "m4a"),
    ("audio/ogg", "ogg"),
    ("audio/wav", "wav"),
    ("audio/x-wav", "wav"),
    ("audio/flac", "flac"),
    ("audio/aac", "aac"),
    ("image/jpeg", "jpg"),
    ("image/png", "png"),
    ("image/gif", "gif"),
    ("image/webp", "webp"),
    ("image/avif", "avif"),
    ("image/svg+xml", "svg"),
    ("image/x-icon", "ico"),
    ("application/pdf", "pdf"),
    ("application/zip", "zip"),
    ("application/x-rar-compressed", "rar"),
    ("application/vnd.rar", "rar"),
    ("application/x-7z-compressed", "7z"),
    ("application/x-msdownload", "exe"),
    ("application/x-msi", "msi"),
    ("application/epub+zip", "epub"),
    ("application/json", "json"),
    ("text/csv", "csv"),
    ("model/gltf-binary", "glb"),
    ("model/gltf+json", "gltf"),
    ("model/stl", "stl"),
    ("model/obj", "obj"),
];

/// Lower-case extension without the dot, or "".
pub fn ext_of(name: &str) -> String {
    match name.rsplit_once('.') {
        Some((_, e))
            if (1..=14).contains(&e.len()) && e.bytes().all(|b| b.is_ascii_alphanumeric()) =>
        {
            e.to_ascii_lowercase()
        }
        _ => String::new(),
    }
}

/// The file's name, and whether the server gave it (otherwise it comes from the address).
pub fn file_name_from(url: &Url, headers: &HeaderMap, mime: &str) -> (String, bool) {
    let given = headers
        .get(CONTENT_DISPOSITION)
        .and_then(|v| disposition_name(v.as_bytes()));
    let by_server = given.is_some();
    let mut name = given.map_or_else(|| file_name_from_url(url), |n| sanitize_file_name(&n));
    if ext_of(&name).is_empty()
        && let Some((_, ext)) = MIME_EXT.iter().find(|(m, _)| m.eq_ignore_ascii_case(mime))
    {
        name = format!("{name}.{ext}");
    }
    (name, by_server)
}

fn disposition_name(value: &[u8]) -> Option<String> {
    // most servers send UTF-8 here, old ones Latin-1
    let text = String::from_utf8(value.to_vec())
        .unwrap_or_else(|e| e.as_bytes().iter().map(|b| *b as char).collect());
    let param = |wanted: &str| {
        split_params(&text).into_iter().find_map(|p| {
            let (k, v) = p.split_once('=')?;
            k.trim()
                .eq_ignore_ascii_case(wanted)
                .then(|| v.trim().trim_matches('"').to_string())
        })
    };
    let extended = param("filename*").and_then(|v| {
        let (charset, rest) = v.split_once('\'')?;
        let encoded = rest.split_once('\'')?.1;
        (charset.is_empty() || charset.eq_ignore_ascii_case("utf-8"))
            .then(|| percent_decode(encoded))
    });
    extended
        .or_else(|| param("filename"))
        .filter(|n| !n.is_empty())
}

/// Splits at `;`, but not inside quotes.
fn split_params(s: &str) -> Vec<&str> {
    let (mut out, mut from, mut quoted) = (vec![], 0, false);
    for (i, c) in s.char_indices() {
        match c {
            '"' => quoted = !quoted,
            ';' if !quoted => {
                out.push(&s[from..i]);
                from = i + 1;
            }
            _ => {}
        }
    }
    out.push(&s[from..]);
    out
}

/// Makes a name that Windows accepts.
pub fn sanitize_file_name(name: &str) -> String {
    let clean: String = name
        .chars()
        .map(|c| {
            if c.is_control() || r#"<>:"/\|?*"#.contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    let mut out = clean
        .trim_matches(|c: char| c == '.' || c.is_whitespace())
        .to_string();
    let stem = out.split('.').next().unwrap_or("").to_ascii_lowercase();
    let is_port = (stem.starts_with("com") || stem.starts_with("lpt"))
        && stem.len() == 4
        && stem.ends_with(|c: char| c.is_ascii_digit());
    if RESERVED.contains(&stem.as_str()) || is_port {
        out.insert(0, '_');
    }
    if out.chars().count() > MAX_CHARS {
        let ext = ext_of(&out);
        let keep = MAX_CHARS - ext.len() - 1;
        out = out.chars().take(keep).collect::<String>().trim_end().into();
        if !ext.is_empty() {
            out = format!("{out}.{ext}");
        }
    }
    if out.is_empty() {
        "download".into()
    } else {
        out
    }
}

pub fn file_name_from_url(url: &Url) -> String {
    let last = url
        .path_segments()
        .and_then(|mut s| s.rfind(|p| !p.is_empty()))
        .unwrap_or("");
    sanitize_file_name(&percent_decode(last))
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = (b[i] == b'%').then(|| b.get(i + 1..i + 3)).flatten();
        let byte = hex
            .and_then(|h| std::str::from_utf8(h).ok())
            .and_then(|h| u8::from_str_radix(h, 16).ok());
        out.push(byte.unwrap_or(b[i]));
        i += if byte.is_some() { 3 } else { 1 };
    }
    String::from_utf8(out).unwrap_or_else(|_| s.to_string())
}

/// `name.ext`, or `name (1).ext`, `name (2).ext`… when it is taken.
pub fn unique_path(path: &Path) -> PathBuf {
    free_path(path, |p| p.exists())
}

/// The same with another idea of "taken".
pub fn free_path(path: &Path, taken: impl Fn(&Path) -> bool) -> PathBuf {
    if !taken(path) {
        return path.to_path_buf();
    }
    let stem = path
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let ext = path
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();
    (1..)
        .map(|i| path.with_file_name(format!("{stem} ({i}){ext}")))
        .find(|p| !taken(p))
        .unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_safe_on_windows() {
        assert_eq!(sanitize_file_name("a/b:c?.zip"), "a_b_c_.zip");
        assert_eq!(sanitize_file_name("con.txt"), "_con.txt");
        assert_eq!(sanitize_file_name(" .. "), "download");
        let name = |u: &str| file_name_from_url(&u.parse().unwrap());
        assert_eq!(
            name("https://x.test/a/%D9%85%D9%84%D9%81.zip?q=1"),
            "ملف.zip"
        );
        assert_eq!(name("https://x.test/a/%2e%2e%5cevil.exe"), "_evil.exe");
        assert_eq!(name("https://x.test/"), "download");
        let long = sanitize_file_name(&format!("{}.zip", "م".repeat(300)));
        assert_eq!((long.chars().count(), ext_of(&long).as_str()), (180, "zip"));
    }

    #[test]
    fn names_given_by_the_server() {
        let name = |cd: &[u8], mime: &str| {
            let mut h = HeaderMap::new();
            h.insert(CONTENT_DISPOSITION, cd.try_into().unwrap());
            file_name_from(&"https://x.test/get".parse().unwrap(), &h, mime)
        };
        let given = |s: &str| (s.to_string(), true);
        assert_eq!(
            name(b"attachment; filename=\"a; b.zip\"", ""),
            given("a; b.zip")
        );
        assert_eq!(
            name(
                b"attachment; filename=\"x.zip\"; filename*=UTF-8''%D9%85.zip",
                ""
            ),
            given("م.zip")
        );
        assert_eq!(
            name("attachment; filename=\"ملف.pdf\"".as_bytes(), ""),
            given("ملف.pdf")
        );
        assert_eq!(
            name(b"attachment; filename=\"..\\..\\x.exe\"", ""),
            given("_.._x.exe")
        );
        assert_eq!(
            name(b"inline", "application/pdf"),
            ("get.pdf".into(), false)
        );
    }
}
