//! How the list was shown the last time. Kept apart from the settings, which are the same in every ODM.
use odm_core::now_ms;
use serde_json::{Value, json};

use crate::{main_window::Sort, profile::data_dir};

#[derive(Clone, Copy, PartialEq)]
pub struct ListView {
    pub cards: bool,
    pub sort: Sort,
    pub ascending: bool,
    /// the offer to install the media engine was made
    pub asked_engine: bool,
}

const NAMES: [(Sort, &str); 8] = [
    (Sort::Created, "created"),
    (Sort::Completed, "completed"),
    (Sort::Name, "name"),
    (Sort::Size, "size"),
    (Sort::Type, "type"),
    (Sort::Progress, "status"),
    (Sort::Speed, "speed"),
    (Sort::Eta, "eta"),
];

impl ListView {
    pub fn load() -> Self {
        let text = std::fs::read(data_dir().join("view.json")).unwrap_or_default();
        let v: Value = serde_json::from_slice(&text).unwrap_or_default();
        let sort = NAMES.iter().find(|(_, n)| v["sort"] == *n);
        Self {
            cards: v["cards"] == true,
            sort: sort.map_or(Sort::Created, |s| s.0),
            ascending: v["ascending"] == true,
            asked_engine: v["askedEngine"] == true,
        }
    }

    pub fn save(self) {
        let sort = NAMES.iter().find(|(s, _)| *s == self.sort).map(|s| s.1);
        let v = json!({ "cards": self.cards, "sort": sort, "ascending": self.ascending, "askedEngine": self.asked_engine });
        let file = data_dir().join("view.json");
        let tmp = data_dir().join(format!("view-{}.tmp", now_ms()));
        if std::fs::write(&tmp, v.to_string()).is_ok() {
            let _ = std::fs::rename(tmp, file);
        }
    }
}
