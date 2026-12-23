//! Saves a web page (as the extension sees it) as a ZIP: index.html and assets/ (styles, scripts, images, fonts).
use std::{
    collections::{HashMap, HashSet, VecDeque},
    fs,
    io::{Cursor, Write},
    path::{Path, PathBuf},
    sync::LazyLock,
    time::Duration,
};

use futures_util::future::join_all;
use regex::{Captures, Regex};
use reqwest::{
    Client, Url,
    header::{CONTENT_TYPE, HeaderValue, USER_AGENT},
};
use serde::Deserialize;
use zip::{ZipWriter, write::SimpleFileOptions};

use crate::{
    Cookie, HeaderMap, ext_of, file_name_from_url, http, manager::add_referrer, sanitize_file_name,
    unique_path,
};

const MAX_FILES: usize = 600;
const MAX_SIZE: usize = 30 * 1024 * 1024;
const AT_ONCE: usize = 8;

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Snapshot {
    pub html: String,
    pub url: String,
    pub title: String,
    pub cookies: Vec<Cookie>,
    pub user_agent: String,
}

pub struct Saved {
    pub path: PathBuf,
    pub files: usize,
    pub failed: usize,
}

macro_rules! regex {
    ($name:ident, $re:literal) => {
        static $name: LazyLock<Regex> = LazyLock::new(|| Regex::new($re).expect("tested"));
    };
}
regex!(TAG, r#"(?i)<([a-z][\w-]*)\b[^>]*>"#);
regex!(
    ATTR,
    r#"(?i)\s(src|href|poster|srcset|data-src|style)\s*=\s*(?:"([^"]*)"|'([^']*)')"#
);
regex!(
    CSS_URL,
    r#"(?i)url\(\s*(?:"([^"]*)"|'([^']*)'|&quot;(.*?)&quot;|([^'")\s]+))\s*\)"#
);
regex!(CSS_IMPORT, r#"(?i)@import\s+(?:"([^"]+)"|'([^']+)')"#);
regex!(STYLE, r"(?is)(<style\b[^>]*>)(.*?)(</style>)");
regex!(SRCSET, r",\s+");
regex!(
    DROPPED,
    r#"(?i)\s(?:integrity|crossorigin|nonce)\s*=\s*(?:"[^"]*"|'[^']*'|[^\s>]+)"#
);
regex!(CHARSET, r"(?i)<meta[^>]+charset");
regex!(HEAD, r"(?i)<head[^>]*>");
regex!(DOCTYPE, r"(?i)^\s*<!DOCTYPE[^>]*>");
regex!(LINK_REL, r"(?i)rel\s*=\s*[^>]*(stylesheet|icon|preload)");

fn decode(s: &str) -> String {
    s.replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

/// The first group that took part in the match.
fn inner<'a>(c: &Captures<'a>) -> &'a str {
    c.iter().skip(1).flatten().next().map_or("", |m| m.as_str())
}

fn css_urls(css: &str) -> Vec<String> {
    CSS_URL
        .captures_iter(css)
        .chain(CSS_IMPORT.captures_iter(css))
        .map(|c| inner(&c).trim().to_string())
        .filter(|u| !u.is_empty() && !["data:", "blob:", "#"].iter().any(|p| u.starts_with(p)))
        .collect()
}

fn html_refs(html: &str) -> Vec<String> {
    let mut out = vec![];
    for t in TAG.captures_iter(html) {
        let (tag, all) = (t[1].to_ascii_lowercase(), &t[0]);
        if tag == "a" || (tag == "link" && !LINK_REL.is_match(all)) {
            continue;
        }
        for a in ATTR.captures_iter(all) {
            let value = decode(a.get(2).or(a.get(3)).map_or("", |m| m.as_str()));
            match a[1].to_ascii_lowercase().as_str() {
                "srcset" => out.extend(
                    SRCSET
                        .split(&value)
                        .filter_map(|p| p.split_whitespace().next().map(String::from)),
                ),
                "style" => out.extend(css_urls(&value)),
                "href" if tag != "link" => {}
                _ => out.push(value),
            }
        }
    }
    for s in STYLE.captures_iter(html) {
        out.extend(css_urls(&s[2]));
    }
    out
}

/// Addresses found so far, and the file each one became.
struct Assets {
    map: HashMap<String, Option<String>>,
    used: HashSet<String>,
    waiting: VecDeque<Url>,
}

fn absolute(link: &str, from: &Url) -> Option<Url> {
    let mut u = from.join(link).ok()?;
    u.set_fragment(None);
    matches!(u.scheme(), "http" | "https").then_some(u)
}

impl Assets {
    fn want(&mut self, link: &str, from: &Url) {
        if let Some(u) = absolute(link, from)
            && self.map.len() < MAX_FILES
            && !self.map.contains_key(u.as_str())
        {
            self.map.insert(u.to_string(), None);
            self.waiting.push_back(u);
        }
    }

    fn file(&self, link: &str, from: &Url) -> Option<&str> {
        self.map.get(absolute(link, from)?.as_str())?.as_deref()
    }

    fn name_for(&mut self, url: &Url, mime: &str) -> String {
        let mut name: String = file_name_from_url(url)
            .split_whitespace()
            .collect::<Vec<_>>()
            .join("_");
        let wanted = match mime {
            "text/css" => "css",
            m if m.contains("javascript") => "js",
            "image/png" => "png",
            "image/jpeg" => "jpg",
            "image/gif" => "gif",
            "image/webp" => "webp",
            "image/svg+xml" => "svg",
            "image/avif" => "avif",
            m if m.contains("icon") => "ico",
            m if m.contains("woff2") => "woff2",
            m if m.contains("woff") => "woff",
            "font/ttf" => "ttf",
            "font/otf" => "otf",
            _ => "",
        };
        let ext = ext_of(&name);
        if name.chars().count() > 80 {
            name = name.chars().take(70).collect::<String>() + "." + &ext;
        }
        if ext.is_empty() || (["css", "js"].contains(&wanted) && ext != wanted) {
            let add = if wanted.is_empty() { "bin" } else { wanted };
            name = format!("{}.{add}", name.trim_end_matches('.'));
        }
        let (stem, ext) = name.rsplit_once('.').expect("added above");
        let mut free = name.clone();
        let mut i = 1;
        while !self.used.insert(free.to_lowercase()) {
            free = format!("{stem}-{i}.{ext}");
            i += 1;
        }
        free
    }
}

async fn fetch(
    client: &Client,
    url: &Url,
    headers: &HeaderMap,
    cookies: &[Cookie],
) -> Option<(Vec<u8>, String)> {
    let work = async {
        let (mut res, _) = http::get(client, url, headers, cookies, None).await.ok()?;
        if !res.status().is_success() {
            return None;
        }
        let mime = res
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.split(';').next())
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        let mut data = vec![];
        while let Some(chunk) = res.chunk().await.ok()? {
            data.extend_from_slice(&chunk);
            if data.len() > MAX_SIZE {
                return None;
            }
        }
        Some((data, mime))
    };
    tokio::time::timeout(Duration::from_secs(60), work)
        .await
        .ok()?
}

/// Replaces every address in a style sheet. `prefix` is where the files are, seen from the style sheet.
fn local_css(css: &str, from: &Url, assets: &Assets, prefix: &str, quote: &str) -> String {
    let css = CSS_URL.replace_all(css, |c: &Captures| {
        let link = decode(inner(c).trim());
        if ["data:", "blob:", "#"].iter().any(|p| link.starts_with(p)) {
            return c[0].to_string();
        }
        let to = match assets.file(&link, from) {
            Some(f) => format!("{prefix}{f}"),
            None => match absolute(&link, from) {
                Some(u) => u.to_string(),
                None => return c[0].to_string(),
            },
        };
        format!("url({quote}{to}{quote})")
    });
    CSS_IMPORT
        .replace_all(&css, |c: &Captures| match assets.file(inner(c), from) {
            Some(f) => format!("@import {quote}{prefix}{f}{quote}"),
            None => c[0].to_string(),
        })
        .into_owned()
}

fn local_html(snap: &str, base: &Url, assets: &Assets) -> String {
    let swap = |link: &str| match assets.file(&decode(link), base) {
        Some(f) => format!("assets/{f}"),
        None => link.to_string(),
    };
    let html = STYLE.replace_all(snap, |c: &Captures| {
        let css = local_css(&c[2], base, assets, "assets/", "\"");
        format!("{}{css}{}", &c[1], &c[3])
    });
    let html = TAG.replace_all(&html, |t: &Captures| {
        if t[1].eq_ignore_ascii_case("a") {
            return t[0].to_string();
        }
        let tag = ATTR.replace_all(&t[0], |a: &Captures| {
            let (quote, value) = match a.get(2) {
                Some(v) => ('"', v.as_str()),
                None => ('\'', a.get(3).map_or("", |v| v.as_str())),
            };
            let new = match a[1].to_ascii_lowercase().as_str() {
                "srcset" => SRCSET
                    .split(value)
                    .map(|p| match p.trim().split_once(char::is_whitespace) {
                        Some((u, size)) => format!("{} {}", swap(u), size.trim()),
                        None => swap(p.trim()),
                    })
                    .collect::<Vec<_>>()
                    .join(", "),
                "style" => local_css(value, base, assets, "assets/", ""),
                _ => swap(value),
            };
            format!(" {}={quote}{new}{quote}", &a[1])
        });
        DROPPED.replace_all(&tag, "").into_owned()
    });
    let mut html = html.into_owned();
    if !CHARSET.is_match(&html)
        && let Some(at) = HEAD.find(&html).map(|m| m.end())
    {
        html.insert_str(at, "<meta charset=\"utf-8\">");
    }
    let at = DOCTYPE.find(&html).map_or(0, |m| m.end());
    let from = base.as_str().replace("--", "%2D%2D");
    html.insert_str(
        at,
        &format!("\n<!-- Saved by Omni Download Manager from {from} -->\n"),
    );
    html
}

pub async fn save(snap: Snapshot, dir: &Path) -> Result<Saved, String> {
    let base = Url::parse(&snap.url).map_err(|_| "Invalid link")?;
    let client = http::client().map_err(|e| e.to_string())?;
    let mut headers = HeaderMap::new();
    add_referrer(&mut headers, &snap.url);
    if let Ok(v) = HeaderValue::from_str(&snap.user_agent)
        && !snap.user_agent.is_empty()
    {
        headers.insert(USER_AGENT, v);
    }
    let mut assets = Assets {
        map: HashMap::new(),
        used: HashSet::new(),
        waiting: VecDeque::new(),
    };
    for r in html_refs(&snap.html) {
        assets.want(&r, &base);
    }
    let (mut files, mut failed) = (vec![], 0);
    // style sheets name more files, so this goes on until nothing new is found
    while !assets.waiting.is_empty() {
        let n = assets.waiting.len().min(AT_ONCE);
        let urls: Vec<Url> = assets.waiting.drain(..n).collect();
        let got = join_all(
            urls.iter()
                .map(|u| fetch(&client, u, &headers, &snap.cookies)),
        )
        .await;
        for (url, got) in urls.into_iter().zip(got) {
            let Some((data, mime)) = got else {
                failed += 1;
                continue;
            };
            let css = mime == "text/css" || ext_of(url.path()) == "css";
            let name = assets.name_for(&url, if css { "text/css" } else { &mime });
            if css {
                for u in css_urls(&String::from_utf8_lossy(&data)) {
                    assets.want(&u, &url);
                }
            }
            assets.map.insert(url.to_string(), Some(name.clone()));
            files.push((name, data, css.then_some(url)));
        }
    }

    let mut zip = ZipWriter::new(Cursor::new(vec![]));
    let mut put = |name: &str, data: &[u8]| -> Result<(), String> {
        zip.start_file(name, SimpleFileOptions::default())
            .map_err(|e| e.to_string())?;
        zip.write_all(data).map_err(|e| e.to_string())
    };
    put(
        "index.html",
        local_html(&snap.html, &base, &assets).as_bytes(),
    )?;
    let count = files.len() + 1;
    for (name, data, css_url) in files {
        let data = match css_url {
            Some(u) => local_css(&String::from_utf8_lossy(&data), &u, &assets, "", "\"").into(),
            None => data,
        };
        put(&format!("assets/{name}"), &data)?;
    }
    let bytes = zip.finish().map_err(|e| e.to_string())?.into_inner();

    let title = if snap.title.trim().is_empty() {
        base.host_str().unwrap_or("page")
    } else {
        snap.title.trim()
    };
    let title: String = sanitize_file_name(title).chars().take(120).collect();
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let path = unique_path(&dir.join(title.trim_end().to_string() + ".zip"));
    fs::write(&path, bytes).map_err(|e| e.to_string())?;
    Ok(Saved {
        path,
        files: count,
        failed,
    })
}
