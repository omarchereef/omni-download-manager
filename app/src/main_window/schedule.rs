//! When the main queue starts and stops by itself.
use gpui_kit::{
    AnyElement, Context, Entity, FontWeight, SharedString, Window, component::input::InputState,
    div, prelude::*, px,
};
use odm_core::{Schedule, Status};
use serde_json::json;

use super::{
    MainWindow, Tone,
    dialogs::{Dialog, text, title},
};
use crate::{
    format::{is_date, name, time_of_day, today},
    ui::{
        button, check, choices, column, field, icon, labelled, panel, row, select, switch,
        two_lines,
    },
};

pub struct Plan {
    s: Schedule,
    start: Entity<InputState>,
    stop: Entity<InputState>,
    date: Entity<InputState>,
    at_once: u32,
}

const DAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
pub const AT_ONCE: [u32; 8] = [1, 2, 3, 4, 5, 6, 8, 10];
const MODES: [(&str, &str); 2] = [("daily", "On these days"), ("once", "Once")];
const AFTER: [(&str, &str); 4] = [
    ("nothing", "Do nothing"),
    ("exit", "Close ODM"),
    ("sleep", "Put the PC to sleep"),
    ("shutdown", "Shut down the PC"),
];

fn named(all: &'static [(&str, &str)]) -> Vec<(String, SharedString)> {
    all.iter()
        .map(|(v, l)| (v.to_string(), (*l).into()))
        .collect()
}

fn label(all: &[(&str, &'static str)], now: &str) -> &'static str {
    all.iter().find(|a| a.0 == now).unwrap_or(&all[0]).1
}

impl MainWindow {
    pub(super) fn ask_schedule(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (s, at_once) = {
            let s = self.core.settings.get();
            (s.scheduler.clone(), s.max_active as u32)
        };
        let mut text = |v: String, hint: &'static str| {
            cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder(hint)
                    .default_value(v)
            })
        };
        let date = if s.date.is_empty() {
            today()
        } else {
            s.date.clone()
        };
        self.dialog = Some(Dialog::Schedule(Plan {
            start: text(s.start_time.clone(), "02:00"),
            stop: text(s.stop_time.clone(), "07:00"),
            date: text(date, "2026-12-31"),
            s,
            at_once,
        }));
        cx.notify();
    }

    /// Gives the dialog back when something in it is wrong.
    pub(super) fn save_schedule(&mut self, mut p: Plan, cx: &mut Context<Self>) -> Option<Plan> {
        let read = |e: &Entity<InputState>| e.read(cx).value().trim().to_string();
        let (start, stop, date) = (read(&p.start), read(&p.stop), read(&p.date));
        let (Some(start), Some(stop)) = (time_of_day(&start), time_of_day(&stop)) else {
            self.toast(Tone::Bad, "Write the time like 02:30 or 14:00", cx);
            return Some(p);
        };
        if p.s.mode == "once" && !is_date(&date) {
            self.toast(Tone::Bad, "Write the date like 2026-12-31", cx);
            return Some(p);
        }
        p.s.start_time.clone_from(&start);
        p.s.stop_time = stop;
        p.s.date = date;
        let on = p.s.enabled;
        self.save(json!({ "scheduler": p.s, "maxActive": p.at_once }), cx);
        let text = if on {
            format!("Queue scheduled for {start}")
        } else {
            "Schedule saved".into()
        };
        self.toast(Tone::Good, text, cx);
        None
    }

    fn plan(&mut self, change: impl FnOnce(&mut Plan), cx: &mut Context<Self>) {
        if let Some(Dialog::Schedule(p)) = &mut self.dialog {
            change(p);
            cx.notify();
        }
    }

    pub(super) fn draw_schedule(
        &self,
        p: &Plan,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> (AnyElement, AnyElement) {
        let t = self.theme;
        let once = p.s.mode == "once";
        let now = |this: &Self, get: fn(&Plan) -> String| match &this.dialog {
            Some(Dialog::Schedule(p)) => get(p),
            _ => String::new(),
        };
        let mode = select(
            self,
            "mode",
            label(&MODES, &p.s.mode),
            move |this| {
                let mode = now(this, |p| p.s.mode.clone());
                choices(named(&MODES), &mode, |w: &mut Self, v, _, cx| {
                    w.plan(|p| p.s.mode = v, cx)
                })
            },
            cx,
        );
        let after = select(
            self,
            "after",
            label(&AFTER, &p.s.after_done),
            move |this| {
                let after = now(this, |p| p.s.after_done.clone());
                choices(named(&AFTER), &after, |w: &mut Self, v, _, cx| {
                    w.plan(|p| p.s.after_done = v, cx)
                })
            },
            cx,
        );
        let at_once = select(
            self,
            "at-once",
            p.at_once.to_string(),
            |this| {
                let Some(Dialog::Schedule(p)) = &this.dialog else {
                    return vec![];
                };
                let all = AT_ONCE.map(|n| (n, n.to_string().into()));
                choices(all, &p.at_once, |w: &mut Self, v, _, cx| {
                    w.plan(|p| p.at_once = v, cx)
                })
            },
            cx,
        );
        let days = row()
            .gap_1()
            .children(DAYS.iter().enumerate().map(|(i, day)| {
                let on = p.s.days.contains(&(i as u8));
                button(*day, &t, on)
                    .w(px(48.))
                    .px_0()
                    .text_size(px(12.))
                    .child(*day)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.plan(
                            |p| {
                                let day = i as u8;
                                if p.s.days.contains(&day) {
                                    p.s.days.retain(|d| *d != day);
                                } else {
                                    p.s.days.push(day);
                                }
                            },
                            cx,
                        )
                    }))
            }));
        let waiting: Vec<_> = self
            .items
            .values()
            .filter(|v| v.in_queue && v.status != Status::Completed)
            .collect();
        let names = waiting.iter().map(|v| {
            row()
                .flex_none()
                .gap_2()
                .h(px(28.))
                .child(self.tile_of(&v.category, 20.))
                .child(div().min_w_0().truncate().child(name(&v.file_name)))
        });
        let body = column()
            .id("schedule-body")
            .gap(px(14.))
            .p_6()
            .min_h_0()
            .overflow_y_scroll()
            .child(title("Scheduler"))
            .child(
                panel(&t)
                    .id("enabled")
                    .mb_0()
                    .child(icon("calendar_clock", 20., t.text))
                    .child(two_lines(
                        "Start the main queue automatically",
                        "Great for night-time downloading.",
                        &t,
                    ))
                    .child(switch(&t, p.s.enabled))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.plan(|p| p.s.enabled = !p.s.enabled, cx)
                    })),
            )
            .child(
                column()
                    .gap(px(14.))
                    .when(!p.s.enabled, |d| d.opacity(0.5))
                    .child(
                        row()
                            .items_end()
                            .gap_2()
                            .child(labelled("Repeat", mode.w(px(160.))))
                            .child(labelled("Start at", field(&p.start, &t, window, cx)).w(px(110.)))
                            .when(once, |d| {
                                d.child(
                                    labelled("Date", field(&p.date, &t, window, cx)).w(px(150.)),
                                )
                            }),
                    )
                    .when(!once, |d| d.child(days))
                    .child(
                        row()
                            .gap_2()
                            .child(
                                row()
                                    .id("stops")
                                    .w(px(160.))
                                    .gap(px(10.))
                                    .child(check(&t, p.s.stop_enabled))
                                    .child("Stop at")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.plan(|p| p.s.stop_enabled = !p.s.stop_enabled, cx)
                                    })),
                            )
                            .child(field(&p.stop, &t, window, cx).w(px(110.))),
                    )
                    .child(
                        row()
                            .gap_2()
                            .child(labelled("Downloads at the same time", at_once.w_full()).flex_1())
                            .child(labelled("When the queue finishes", after.w_full()).flex_1()),
                    ),
            )
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(format!("In the queue ({})", waiting.len())),
            )
            .child(
                column()
                    .id("waiting")
                    .max_h(px(112.))
                    .overflow_y_scroll()
                    .text_size(px(13.))
                    .text_color(t.text_2)
                    .when(waiting.is_empty(), |d| {
                        d.child(text(
                            "Nothing queued. Use “Download later”, or right-click a download → Add to queue.",
                            &t,
                        ))
                    })
                    .children(names),
            )
            .into_any_element();
        let start = button("start-now", &t, false)
            .child(icon("play_circle", 16., t.text))
            .child("Start queue now")
            .on_click(cx.listener(|this, _, window, cx| {
                this.close_dialog(window, cx);
                this.start_queue(cx);
            }))
            .into_any_element();
        let foot = self.foot(Some(start), "Save", true, Some("Cancel"), cx);
        (body, foot)
    }
}
