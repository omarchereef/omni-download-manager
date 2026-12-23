use std::time::Duration;

use tokio::{
    sync::Mutex,
    time::{Instant, sleep},
};

/// Speed limit shared by every connection (and every download, when the same limiter is given to all).
pub struct Limiter {
    state: Mutex<State>,
}

struct State {
    bytes_per_sec: f64,
    allowance: f64,
    last: Instant,
}

impl Limiter {
    /// 0 = no limit.
    pub fn new(bytes_per_sec: u64) -> Self {
        let rate = bytes_per_sec as f64;
        Self {
            state: Mutex::new(State {
                bytes_per_sec: rate,
                allowance: rate / 4.0,
                last: Instant::now(),
            }),
        }
    }

    pub async fn set(&self, bytes_per_sec: u64) {
        self.state.lock().await.bytes_per_sec = bytes_per_sec as f64;
    }

    /// Waits until `n` more bytes are allowed.
    pub async fn take(&self, n: usize) {
        let wait = {
            let mut s = self.state.lock().await;
            if s.bytes_per_sec <= 0.0 {
                return;
            }
            let now = Instant::now();
            let earned = (now - s.last).as_secs_f64() * s.bytes_per_sec;
            s.last = now;
            // the allowance may go below zero: the debt is paid by waiting
            s.allowance = (s.allowance + earned).min(s.bytes_per_sec / 4.0) - n as f64;
            -s.allowance / s.bytes_per_sec
        };
        if wait > 0.0 {
            sleep(Duration::from_secs_f64(wait)).await;
        }
    }
}
