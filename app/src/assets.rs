//! ODM's icons: the same drawings as the web pages use.
use std::{borrow::Cow, collections::HashMap, sync::LazyLock};

use gpui_kit::{AssetSource, SharedString};

static ICONS: LazyLock<HashMap<String, String>> = LazyLock::new(|| {
    let line = include_str!("../../renderer/icons.js")
        .lines()
        .next()
        .unwrap_or("");
    let json = line
        .trim_start_matches("window.ICONS=")
        .trim_end_matches(';');
    serde_json::from_str(json).expect("checked by a test")
});

/// The marks on the window's own buttons, as Windows 11 draws them.
const CAPTION: [(&str, &str); 4] = [
    ("min", "<path d='M0 5.5h10' stroke='#000'/>"),
    (
        "max",
        "<rect x='.5' y='.5' width='9' height='9' rx='1.5' stroke='#000' fill='none'/>",
    ),
    (
        "restore",
        "<path d='M2.5 .5h5a2 2 0 0 1 2 2v5M1.8 2.5h4.4a1.3 1.3 0 0 1 1.3 1.3v4.4a1.3 1.3 0 0 1-1.3 1.3H1.8A1.3 1.3 0 0 1 .5 8.2V3.8A1.3 1.3 0 0 1 1.8 2.5z' stroke='#000' fill='none'/>",
    ),
    ("close", "<path d='M0 0l10 10M10 0L0 10' stroke='#000'/>"),
];

pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> gpui_kit::Result<Option<Cow<'static, [u8]>>> {
        let svg = |side: u8, body: &str| {
            format!(
                "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 {side} {side}'>{body}</svg>"
            )
        };
        let found = if let Some(name) = path.strip_prefix("odm/") {
            ICONS.get(name).map(|body| svg(20, body))
        } else if let Some(name) = path.strip_prefix("caption/") {
            CAPTION.iter().find(|c| c.0 == name).map(|c| svg(10, c.1))
        } else {
            None
        };
        Ok(found.map(|s| Cow::Owned(s.into_bytes())))
    }

    fn list(&self, _: &str) -> gpui_kit::Result<Vec<SharedString>> {
        Ok(vec![])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_icons_can_be_read() {
        for name in [
            "odm/add",
            "odm/heart_f",
            "odm/checkmark_circle_f",
            "caption/close",
        ] {
            assert!(Assets.load(name).unwrap().is_some(), "{name}");
        }
        for c in odm_core::Settings::default().categories {
            assert!(ICONS.contains_key(&c.icon), "{}", c.icon);
        }
    }
}
