use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::ext_of;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Category {
    pub id: String,
    pub name: String,
    pub folder: String,
    pub icon: String,
    pub color: String,
    pub ext: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub badge: Option<String>,
    #[serde(rename = "minMB", skip_serializing_if = "Option::is_none")]
    pub min_mb: Option<f64>,
    #[serde(rename = "maxMB", skip_serializing_if = "Option::is_none")]
    pub max_mb: Option<f64>,
    pub core: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
}

fn data() -> Value {
    serde_json::from_str(include_str!("categories.json")).expect("checked by a test")
}

pub fn core() -> Vec<Category> {
    serde_json::from_value(data()["core"].take()).expect("checked by a test")
}

/// Ready-made categories, icons and colours for the category manager.
pub fn library() -> Value {
    let mut all = data();
    all.as_object_mut()
        .expect("checked by a test")
        .remove("core");
    all
}

/// The most specific enabled category: the user's before the built-in ones, size rules before plain
/// lists, then the shortest list of extensions.
pub fn categorize(file_name: &str, mime: &str, categories: &[Category], size: i64) -> String {
    let ext = ext_of(file_name.split(['?', '#']).next().unwrap_or(""));
    let usable = || {
        categories
            .iter()
            .filter(|c| c.enabled != Some(false) && c.id != "other")
    };
    let mb = (size > 0).then_some(size as f64 / 1_048_576.0);
    let has_size_rule = |c: &Category| c.min_mb.is_some() || c.max_mb.is_some();
    let size_ok = |c: &Category| {
        // unknown size: decided again once the server tells it
        !has_size_rule(c)
            || mb.is_some_and(|mb| {
                c.min_mb.is_none_or(|min| mb >= min) && c.max_mb.is_none_or(|max| mb <= max)
            })
    };
    if !ext.is_empty() {
        let score = |c: &Category| {
            let own = if c.core { 0 } else { 1000 };
            let sized = if has_size_rule(c) { 500 } else { 0 };
            own + sized - c.ext.len().min(400) as i32
        };
        let mut best: Option<&Category> = None;
        for c in usable().filter(|c| c.ext.contains(&ext) && size_ok(c)) {
            if best.is_none_or(|b| score(c) > score(b)) {
                best = Some(c);
            }
        }
        if let Some(c) = best {
            return c.id.clone();
        }
    }
    by_mime(&mime.to_ascii_lowercase())
        .filter(|id| usable().any(|c| c.id == *id))
        .unwrap_or("other")
        .into()
}

fn by_mime(mime: &str) -> Option<&'static str> {
    let has = |words: &[&str]| words.iter().any(|w| mime.contains(w));
    let id = match mime.split('/').next().unwrap_or("") {
        "video" => "video",
        "audio" => "audio",
        "image" => "image",
        "model" => "model",
        _ if has(&["pdf"]) => "pdf",
        // before "zip": the names of Office types do not contain it, but this order keeps them safe
        _ if has(&[
            "msword",
            "ms-excel",
            "ms-powerpoint",
            "officedocument",
            "opendocument",
            "rtf",
            "text/csv",
        ]) =>
        {
            "document"
        }
        _ if has(&["zip", "rar", "7z", "x-tar", "compressed"]) => "compressed",
        _ if has(&["msdownload", "x-msi", "portable-executable"]) => "program",
        _ if has(&["text/html"]) => "webpage",
        _ => return None,
    };
    Some(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_the_most_specific() {
        let mut c = core();
        assert_eq!(c.len(), 10);
        let lib: Vec<Category> = serde_json::from_value(library()["library"].take()).unwrap();
        let of = |name: &str, mime: &str, c: &[Category], size| categorize(name, mime, c, size);
        assert_eq!(of("a.PSD", "", &c, -1), "image");
        assert_eq!(of("a.mkv", "", &c, 800 << 20), "video");
        c.extend(
            lib.into_iter()
                .filter(|x| ["psd", "movies"].contains(&x.id.as_str())),
        );
        assert_eq!(of("a.PSD", "", &c, -1), "psd");
        assert_eq!(of("a.mkv", "", &c, 800 << 20), "movies");
        assert_eq!(of("a.mkv", "", &c, 5 << 20), "video");
        assert_eq!(of("a.mkv", "", &c, -1), "video");
        assert_eq!(of("get", "application/zip", &c, -1), "compressed");
        assert_eq!(of("get", "", &c, -1), "other");
        c[0].enabled = Some(false);
        assert_eq!(of("a.mkv", "video/mp4", &c, 1), "other");
    }
}
