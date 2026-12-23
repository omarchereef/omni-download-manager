//! Starts and stops the main queue at set times, then optionally exits, sleeps or shuts down.
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

use chrono::{Datelike, Local, NaiveDateTime};

use crate::{Host, Manager, Schedule, SettingsStore, process};

#[derive(Default)]
struct State {
    last_start: String,
    last_stop: String,
    started_by_schedule: bool,
}

pub struct Scheduler {
    manager: Arc<Manager>,
    settings: Arc<SettingsStore>,
    host: Arc<dyn Host>,
    state: Mutex<State>,
}

#[derive(Debug, PartialEq)]
struct Due {
    start: bool,
    stop: bool,
}

fn due(s: &Schedule, now: NaiveDateTime) -> Due {
    let time = now.format("%H:%M").to_string();
    let day = if s.mode == "once" {
        s.date.is_empty() || s.date == now.format("%Y-%m-%d").to_string()
    } else {
        s.days
            .contains(&(now.weekday().num_days_from_sunday() as u8))
    };
    Due {
        start: s.enabled && day && s.start_time == time,
        stop: s.enabled && s.stop_enabled && s.stop_time == time,
    }
}

impl Scheduler {
    pub fn new(manager: Arc<Manager>, settings: Arc<SettingsStore>, host: Arc<dyn Host>) -> Self {
        Self {
            manager,
            settings,
            host,
            state: Mutex::default(),
        }
    }

    pub async fn run(self: Arc<Self>) {
        let mut every = tokio::time::interval(Duration::from_secs(15));
        loop {
            every.tick().await;
            self.tick(Local::now().naive_local());
        }
    }

    pub fn tick(&self, now: NaiveDateTime) {
        let due = due(&self.settings.get().scheduler, now);
        let minute = now.format("%Y-%m-%d %H:%M").to_string();
        let (start, stop) = {
            let mut s = self.state.lock().expect("no panics while locked");
            let start = due.start && s.last_start != minute;
            if start {
                s.last_start.clone_from(&minute);
                s.started_by_schedule = true;
            }
            let stop = due.stop && s.last_stop != minute;
            if stop {
                s.last_stop = minute;
            }
            (start, stop)
        };
        if start {
            self.host.notify("Scheduler", "Main queue started");
            self.manager.start_queue();
        }
        if stop {
            self.manager.stop_queue();
            self.host.notify("Scheduler", "Main queue stopped");
        }
    }

    /// Call when the queue has nothing left to do.
    pub fn queue_done(self: &Arc<Self>) {
        let was_ours = std::mem::take(
            &mut self
                .state
                .lock()
                .expect("no panics while locked")
                .started_by_schedule,
        );
        if !was_ours {
            return;
        }
        let (once, action) = {
            let s = &self.settings.get().scheduler;
            (s.mode == "once", s.after_done.clone())
        };
        if once {
            let _ = self.settings.change(|s| s.scheduler.enabled = false);
        }
        let (text, wait) = match action.as_str() {
            "exit" => ("Closing ODM…", 3),
            "sleep" => ("Your PC will sleep in 60 seconds.", 60),
            "shutdown" => ("Your PC will shut down in 60 seconds.", 60),
            _ => return,
        };
        self.host.notify("Queue finished", text);
        let me = self.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs(wait)).await;
            // something else started in the meantime: don't cut it off
            if me.manager.active_count() > 0 {
                return;
            }
            match action.as_str() {
                "exit" => me.host.quit(),
                other => process::power(other),
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_the_local_calendar() {
        let at = |s: &str| NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M:%S").unwrap();
        let yes = Due {
            start: true,
            stop: false,
        };
        let no = Due {
            start: false,
            stop: false,
        };
        let mut s = Schedule {
            enabled: true,
            start_time: "00:30".into(),
            ..Default::default()
        };
        // 2026-12-24 is a Thursday
        assert_eq!(due(&s, at("2026-12-24 00:30:14")), yes);
        assert_eq!(due(&s, at("2026-12-24 00:31:00")), no);
        s.days = vec![5];
        assert_eq!(due(&s, at("2026-12-24 00:30:00")), no);
        assert_eq!(due(&s, at("2026-12-25 00:30:00")), yes);
        s.mode = "once".into();
        s.date = "2026-12-24".into();
        assert_eq!(due(&s, at("2026-12-24 00:30:00")), yes);
        assert_eq!(due(&s, at("2026-12-25 00:30:00")), no);
        s.enabled = false;
        assert_eq!(due(&s, at("2026-12-24 00:30:00")), no);
    }
}
