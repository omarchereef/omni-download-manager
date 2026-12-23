//! Which browser extensions may control ODM. Each one makes its own secret token and the user approves it once.
use std::{
    collections::HashSet,
    sync::{Arc, Mutex},
};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::{SettingsStore, http::hex, now_ms};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Paired {
    /// SHA-256 of the token; the token itself is never saved
    pub id: String,
    pub browser: String,
    pub origin: String,
    pub added: i64,
}

pub struct Pairing {
    settings: Arc<SettingsStore>,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    /// one question at a time
    pending: Option<Paired>,
    /// refused until ODM restarts: ids and origins
    blocked: HashSet<String>,
}

pub enum Answer {
    Allowed,
    Blocked,
    Pending,
    Busy,
    /// the user must be asked now
    Ask(Paired),
}

fn hash(token: &str) -> String {
    hex(&Sha256::digest(token))
}

impl Pairing {
    pub fn new(settings: Arc<SettingsStore>) -> Self {
        Self {
            settings,
            state: Mutex::default(),
        }
    }

    pub fn allowed(&self, token: &str) -> bool {
        let id = hash(token);
        !token.is_empty()
            && self
                .settings
                .get()
                .paired_browsers
                .iter()
                .any(|p| p.id == id)
    }

    /// The extension calls this again and again until the answer is no longer "pending".
    pub fn request(&self, token: &str, browser: &str, origin: &str) -> Result<Answer, String> {
        if token.len() != 64
            || !token
                .bytes()
                .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        {
            return Err("Bad pairing request".into());
        }
        if self.allowed(token) {
            return Ok(Answer::Allowed);
        }
        let id = hash(token);
        let mut s = self.state.lock().expect("no panics while locked");
        if s.blocked.contains(&id) || (!origin.is_empty() && s.blocked.contains(origin)) {
            return Ok(Answer::Blocked);
        }
        if let Some(p) = &s.pending {
            return Ok(if p.id == id {
                Answer::Pending
            } else {
                Answer::Busy
            });
        }
        let name: String = browser
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || " _.-".contains(*c))
            .take(40)
            .collect();
        let asked = Paired {
            id,
            browser: if name.is_empty() {
                "A browser".into()
            } else {
                name
            },
            origin: origin.into(),
            added: now_ms(),
        };
        s.pending = Some(asked.clone());
        Ok(Answer::Ask(asked))
    }

    pub fn pending(&self) -> Option<Paired> {
        self.state
            .lock()
            .expect("no panics while locked")
            .pending
            .clone()
    }

    /// The user's answer. Closing the question counts as "no".
    pub fn answer(&self, id: &str, allow: bool) {
        let asked = {
            let mut s = self.state.lock().expect("no panics while locked");
            let Some(p) = s.pending.take_if(|p| p.id == id) else {
                return;
            };
            if !allow {
                s.blocked.insert(p.id);
                if !p.origin.is_empty() {
                    s.blocked.insert(p.origin);
                }
                return;
            }
            p
        };
        let _ = self.settings.change(|s| s.paired_browsers.push(asked));
    }

    pub fn clear(&self) {
        self.state
            .lock()
            .expect("no panics while locked")
            .blocked
            .clear();
        let _ = self.settings.change(|s| s.paired_browsers.clear());
    }
}
