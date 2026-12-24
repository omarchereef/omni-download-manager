//! What the main window looks like.
use std::ops::Range;

use gpui_kit::{
    AnyElement, Context, Div, FontWeight, Hsla, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, ObjectFit, Pixels, Render, SharedString, Window, WindowControlArea,
    component::{input::Input, scroll::ScrollableElement},
    deferred, div, hsla, img,
    prelude::*,
    px, uniform_list,
};
use odm_core::{Status, View, ext_of};

use super::{Band, GROUPS, MainWindow, SORTS, Sort, Tone, belongs, is_active, options::Tab};
use crate::{
    channel::NAME,
    format::{bytes, date, eta, name, percent, speed},
    look,
    theme::{Theme, mix, parse},
    ui::{
        FONT, LOGO, Menu, Place, bar, busy_bar, button, caption, chip, choices, column, icon,
        icon_button, open_menu, row, segments, select, tile, tip,
    },
};

pub const ROW: f32 = 60.;
/// size, status, speed, time left, date added
const COLUMNS: [f32; 5] = [86., 184., 92., 100., 142.];

/// The name needs room: in a narrow window the columns at the right are left out.
fn columns(window: &Window) -> usize {
    // side bar, margins and the least a name needs
    let mut room = f32::from(window.viewport_size().width) - 252. - 60. - 220.;
    COLUMNS
        .iter()
        .take_while(|w| {
            room -= *w + 12.;
            room >= 0.
        })
        .count()
}

/// The least width of a card, and the room between two.
const CARD: f32 = 196.;
const GAP: f32 = 12.;
/// name, size or progress, and the room around them
const CARD_TEXT: f32 = 72.;

/// The side bar, and the room at both sides of the list.
pub const BESIDE_LIST: f32 = 252. + 1. + 32.;

/// How many cards stand next to each other, how wide they are, how high with their gap, and the gap.
pub fn card_grid(room: f32) -> (usize, f32, f32, f32) {
    let n = ((room + GAP) / (CARD + GAP)).floor().max(1.);
    let wide = ((room + GAP) / n - GAP).floor();
    (
        n as usize,
        wide,
        (wide * 0.625 + CARD_TEXT + GAP).round(),
        GAP,
    )
}

impl MainWindow {
    pub(super) fn category(&self, id: &str) -> Option<&odm_core::Category> {
        let find = |id: &str| self.categories.iter().find(|c| c.id == id);
        find(id).or_else(|| find("other"))
    }

    pub(super) fn tile_of(&self, category: &str, side: f32) -> Div {
        tile(self.category(category), side)
    }

    // ---------- title bar ----------
    fn title_bar(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let searching =
            gpui_kit::Focusable::focus_handle(self.search.read(cx), cx).is_focused(window);
        let search = row()
            .w(px(480.))
            .min_w(px(200.))
            .flex_shrink_1()
            .h(px(32.))
            .rounded(px(4.))
            .border_1()
            .border_color(t.control_stroke)
            .relative()
            .bg(if searching { t.card_solid } else { t.control })
            .when(!searching, |d| d.hover(|s| s.bg(t.control_hover)))
            .occlude()
            .pl(px(10.))
            .child(icon("search", 16., t.text_2))
            .child(Input::new(&self.search).appearance(false).cleanable(true))
            .child(
                // the line under a text field
                div()
                    .absolute()
                    .bottom_0()
                    .left(px(2.))
                    .right(px(2.))
                    .h(px(if searching { 2. } else { 1. }))
                    .bg(if searching {
                        t.accent
                    } else {
                        t.control_bottom
                    }),
            );
        let max = if window.is_maximized() {
            "restore"
        } else {
            "max"
        };
        row()
            .flex_none()
            .h(px(44.))
            .w_full()
            .window_control_area(WindowControlArea::Drag)
            .child(
                row()
                    .flex_1()
                    .min_w_0()
                    .pl(px(14.))
                    .gap_3()
                    .text_size(px(12.))
                    .text_color(t.text_2)
                    .child(img(LOGO.clone()).size(px(18.)).flex_none())
                    .child(div().truncate().child(NAME)),
            )
            .child(search)
            .child(
                row()
                    .flex_1()
                    .h_full()
                    .justify_end()
                    .child(caption("min", WindowControlArea::Min, "min", &t, window))
                    .child(caption("max", WindowControlArea::Max, max, &t, window))
                    .child(caption(
                        "close",
                        WindowControlArea::Close,
                        "close",
                        &t,
                        window,
                    )),
            )
    }

    // ---------- command bar ----------
    fn command_bar(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let wide = window.viewport_size().width > px(1180.);
        let is_open = |v: &View| !is_active(v.status) && v.status != Status::Completed;
        let resume = self.selection().any(is_open);
        let runs = |v: &View| is_active(v.status) || v.status == Status::Queued;
        let pause = self.selection().any(runs);
        let any_running = self.items.values().any(runs);
        let any_done = self.items.values().any(|v| v.status == Status::Completed);
        let queue = self.core.manager.is_queue_running();

        type Act = fn(&mut MainWindow, &mut Window, &mut Context<MainWindow>);
        let command = |mark: &'static str, label: &'static str, on: bool, act: Act| {
            let color = match (on, mark) {
                (false, _) => t.text_3,
                (true, "play") => t.success,
                _ => t.text,
            };
            row()
                .id(label)
                .flex_none()
                .gap_2()
                .h(px(36.))
                .px(px(11.))
                .rounded(px(4.))
                .text_color(if on { t.text } else { t.text_3 })
                .child(icon(mark, 18., color))
                .when(wide, |d| d.child(label))
                .when(!wide, |d| d.tooltip(tip(label, t)))
                .when(on, |d| {
                    d.hover(|s| s.bg(t.hover))
                        .active(|s| s.bg(t.press))
                        .on_click(cx.listener(move |this, _, window, cx| act(this, window, cx)))
                })
        };
        let line = || {
            div()
                .flex_none()
                .w(px(1.))
                .h(px(24.))
                .mx(px(6.))
                .bg(t.stroke_strong)
        };
        row()
            .id("commands")
            .flex_none()
            .w_full()
            .overflow_hidden()
            .gap(px(2.))
            .px_3()
            .pt_1()
            .pb_2()
            .child(
                button("add", &t, true)
                    .h(px(36.))
                    .mr(px(6.))
                    .child(icon("add", 18., t.on_accent))
                    .child("Add URL")
                    .on_click(cx.listener(|this, _, window, cx| this.ask_url(window, cx))),
            )
            .child(command("play", "Resume", resume, |w, _, _| {
                w.resume(&w.ids())
            }))
            .child(command("pause", "Pause", pause, |w, _, _| {
                w.pause(&w.ids())
            }))
            .child(command(
                "record_stop",
                "Pause all",
                any_running,
                |w, _, _| w.core.manager.pause_all(),
            ))
            .child(line())
            .child(command(
                "delete",
                "Delete",
                !self.selected.is_empty(),
                |w, _, cx| {
                    w.ask_delete(w.ids());
                    cx.notify();
                },
            ))
            .child(command(
                "delete_dismiss",
                "Delete completed",
                any_done,
                |w, _, cx| w.ask_delete_completed(cx),
            ))
            .child(line())
            .child(if queue {
                command("stop", "Stop queue", true, |w, _, _| {
                    w.core.manager.stop_queue()
                })
            } else {
                command("play_circle", "Start queue", true, |w, _, cx| {
                    w.start_queue(cx)
                })
            })
            .child(command(
                "calendar_clock",
                "Scheduler",
                true,
                |w, window, cx| w.ask_schedule(window, cx),
            ))
            .child(line())
            .child(command("settings", "Options", true, |w, window, cx| {
                w.options(Tab::General, window, cx)
            }))
            .child(
                row()
                    .id("support")
                    .flex_none()
                    .gap_2()
                    .h(px(36.))
                    .ml(px(6.))
                    .px_3()
                    .rounded(px(4.))
                    .border_1()
                    .border_color(t.accent.opacity(0.45))
                    .bg(t.accent.opacity(0.1))
                    .hover(|s| s.bg(t.accent.opacity(0.18)))
                    .text_color(t.accent)
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(icon("heart_f", 18., t.accent))
                    .child("Support")
                    .on_click(cx.listener(|this, _, _, cx| this.thank(cx))),
            )
    }

    // ---------- side bar ----------
    fn side_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let line = |id: &str, name: &str, mark: &str, color: Hsla| {
            let on = self.group == id;
            let count = self.counts.get(id).copied().unwrap_or(0);
            let to = id.to_string();
            row()
                .id(SharedString::from(format!("nav-{id}")))
                .relative()
                .flex_none()
                .gap_3()
                .h(px(34.))
                .my(px(1.))
                .px_3()
                .rounded(px(4.))
                .when(on, |d| {
                    d.bg(t.hover).child(
                        div()
                            .absolute()
                            .left_0()
                            .top(px(9.))
                            .bottom(px(9.))
                            .w(px(3.))
                            .rounded(px(2.))
                            .bg(t.accent),
                    )
                })
                .hover(|s| s.bg(t.hover))
                .child(icon(mark, 20., color))
                .child(div().flex_1().min_w_0().truncate().child(name.to_string()))
                .when(count > 0, |d| {
                    d.child(
                        div()
                            .text_size(px(12.))
                            .text_color(t.text_3)
                            .child(count.to_string()),
                    )
                })
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, _, cx| this.show_group(&to, cx)),
                )
        };
        let title = |text: &'static str| {
            div()
                .flex_none()
                .mt_3()
                .mb_1()
                .mx_3()
                .text_size(px(12.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(t.text_2)
                .child(text)
        };
        let shown = self
            .categories
            .iter()
            .filter(|c| c.enabled != Some(false) && c.id != "other");
        let other = self.categories.iter().filter(|c| c.id == "other");
        let group = |i: usize| {
            let (id, name, mark) = GROUPS[i];
            line(id, name, mark, t.text_2)
        };
        div()
            .relative()
            .flex_none()
            .w(px(252.))
            .h_full()
            .child(
                column()
                    .id("nav")
                    .size_full()
                    .px_2()
                    .pt_1()
                    .pb_3()
                    .track_scroll(&self.nav_scroll)
                    .overflow_y_scroll()
                    .child(line("all", "All downloads", "arrow_download", t.accent))
                    .child(
                        row()
                            .flex_none()
                            .justify_between()
                            .child(title("Categories"))
                            .child(
                                icon_button("edit-categories", "edit", &t)
                                    .size(px(24.))
                                    .mt_2()
                                    .mr_2()
                                    .tooltip(tip("Edit categories", t))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.edit_categories(window, cx)
                                    })),
                            ),
                    )
                    .children(
                        shown
                            .chain(other)
                            .map(|c| line(&c.id, &c.name, &c.icon, parse(&c.color))),
                    )
                    .child(title("Status"))
                    .children((0..3).map(group))
                    .child(title("Queues"))
                    .child(group(3)),
            )
            .vertical_scrollbar(&self.nav_scroll)
    }

    // ---------- the list ----------
    fn list_title(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let name = GROUPS
            .iter()
            .find(|g| g.0 == self.group)
            .map(|g| g.1.to_string());
        let name = name
            .or_else(|| {
                self.categories
                    .iter()
                    .find(|c| c.id == self.group)
                    .map(|c| c.name.clone())
            })
            .unwrap_or_else(|| "All downloads".into());
        let n = self.shown.len();
        let total: f64 = self
            .shown
            .iter()
            .filter_map(|id| self.items.get(id))
            .map(|v| v.size.max(0.0))
            .sum();
        let sort = SORTS
            .iter()
            .find(|s| s.0 == self.sort)
            .map_or("Custom", |s| s.1);
        row()
            .id("list-title")
            .flex_none()
            .items_end()
            .gap_4()
            .px(px(28.))
            .pt_5()
            .pb_3()
            .child(
                column()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .truncate()
                            .text_size(px(28.))
                            .line_height(px(36.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(name),
                    )
                    .child(
                        div()
                            .h(px(18.))
                            .text_size(px(12.))
                            .text_color(t.text_2)
                            .when(n > 0, |d| {
                                d.child(format!(
                                    "{n} item{} · {}",
                                    if n == 1 { "" } else { "s" },
                                    bytes(total)
                                ))
                            }),
                    ),
            )
            .when(self.categories.iter().any(|c| c.id == self.group), |d| {
                d.child(
                    button("open-category", &t, false)
                        .w(px(32.))
                        .px_0()
                        .child(icon("folder_open", 16., t.text_2))
                        .tooltip(tip("Open folder", t))
                        .on_click(cx.listener(|this, _, _, cx| {
                            let dir = this.core.settings.get().category_dir(&this.group);
                            this.open_folder(&dir, cx);
                        })),
                )
            })
            .child(
                select(
                    self,
                    "sort",
                    format!("Sort: {sort}"),
                    |this| {
                        choices(
                            SORTS.map(|(s, l)| (s, l.into())),
                            &this.sort,
                            |w: &mut Self, s, _, cx| {
                                if w.sort != s {
                                    w.sort_by(s, cx);
                                }
                            },
                        )
                    },
                    cx,
                )
                .w(px(180.)),
            )
            .child(
                button("direction", &t, false)
                    .w(px(32.))
                    .px_0()
                    .child(icon("arrow_sort", 16., t.text_2))
                    .tooltip(tip(
                        if self.ascending {
                            "Ascending"
                        } else {
                            "Descending"
                        },
                        t,
                    ))
                    .on_click(cx.listener(|this, _, _, cx| this.sort_by(this.sort, cx))),
            )
            .child(self.layout_switch(cx))
    }

    /// The blue strip above the list when a new version is out.
    fn new_version(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let u = self.core.updater.state();
        let latest = u.latest?;
        let busy = matches!(u.status, "downloading" | "installing");
        if !busy && (u.status != "available" || self.not_now == latest.version) {
            return None;
        }
        let white = hsla(0., 0., 1., 1.);
        let glass = hsla(0., 0., 1., 0.2);
        let head = match u.status {
            "installing" => "Installing update…",
            "downloading" => "Downloading update…",
            _ => "New update available",
        };
        let version = latest.version.clone();
        let strip = row()
            .id("new-version")
            .flex_none()
            .mx_4()
            .mt_3()
            .h(px(40.))
            .pl(px(14.))
            .pr_2()
            .gap(px(10.))
            .rounded(px(8.))
            .bg(parse("0067c0"))
            .text_color(white)
            .text_size(px(13.))
            .child(icon(
                if busy { "arrow_download" } else { "arrow_sync" },
                16.,
                white,
            ))
            .child(div().font_weight(FontWeight::SEMIBOLD).child(head))
            .child(
                div()
                    .px_2()
                    .rounded_full()
                    .bg(glass)
                    .text_size(px(12.))
                    .child(format!("v{}", latest.version)),
            )
            .child(div().flex_1());
        let none = white.opacity(0.);
        let small = |id: &'static str, rest: Hsla, over: Hsla| {
            row()
                .id(id)
                .h(px(28.))
                .px_3()
                .rounded(px(5.))
                .bg(rest)
                .hover(move |s| s.bg(over))
        };
        Some(if busy {
            strip.child(format!("{:.0}%", u.progress * 100.))
        } else {
            strip
                .child(
                    small("whats-new", none, glass)
                        .child("What’s new")
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.options(Tab::Updates, window, cx)
                        })),
                )
                .child(
                    small("update-now", white, white.opacity(0.9))
                        .text_color(parse("0067c0"))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("Update now")
                        .on_click(cx.listener(|this, _, _, cx| this.install_update(cx))),
                )
                .child(
                    small("not-now", none, glass)
                        .px_2()
                        .child(icon("dismiss", 14., white))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.not_now.clone_from(&version);
                            cx.notify();
                        })),
                )
        })
    }

    fn layout_switch(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let side = |cards: bool, mark: &'static str, label: &'static str| {
            let on = self.cards == cards;
            row()
                .id(label)
                .justify_center()
                .w(px(34.))
                .h(px(26.))
                .rounded(px(4.))
                .when(on, |d| {
                    d.bg(if t.dark {
                        hsla(0., 0., 1., 0.08)
                    } else {
                        t.card_solid
                    })
                    .shadow_xs()
                })
                .child(icon(mark, 16., if on { t.accent } else { t.text_2 }))
                .tooltip(tip(label, t))
                .on_click(cx.listener(move |this, _, _, cx| this.show_cards(cards, cx)))
        };
        row()
            .flex_none()
            .h(px(32.))
            .p(px(2.))
            .rounded(px(6.))
            .border_1()
            .border_color(t.control_stroke)
            .bg(t.control)
            .child(side(false, "text_bullet_list_square", "List view"))
            .child(side(true, "board", "Card view"))
    }

    fn list_head(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let head = |sort: Sort, label: &'static str| {
            row()
                .id(label)
                .gap_1()
                .h(px(28.))
                .px(px(2.))
                .rounded(px(4.))
                .hover(|s| s.bg(t.hover))
                .child(label)
                .when(self.sort == sort, |d| {
                    let mark = icon("chevron_down", 12., t.text_2);
                    d.child(if self.ascending {
                        mark.with_transformation(gpui_kit::Transformation::rotate(
                            gpui_kit::percentage(0.5),
                        ))
                    } else {
                        mark
                    })
                })
                .on_click(cx.listener(move |this, _, _, cx| this.sort_by(sort, cx)))
        };
        row()
            .flex_none()
            .gap_3()
            .pl_3()
            .pr_4()
            .pb(px(6.))
            .border_b_1()
            .border_color(t.stroke)
            .text_size(px(12.))
            .text_color(t.text_2)
            .child(head(Sort::Name, "Name").flex_1().min_w_0())
            .children(
                [
                    (Sort::Size, "Size"),
                    (Sort::Progress, "Status"),
                    (Sort::Speed, "Speed"),
                    (Sort::Eta, "Time left"),
                    (Sort::Created, "Date added"),
                ]
                .into_iter()
                .zip(COLUMNS)
                .take(columns(window))
                .map(|((sort, label), w)| head(sort, label).flex_none().w(px(w))),
            )
    }

    fn status(&self, v: &View) -> AnyElement {
        let t = &self.theme;
        let p = percent(v);
        let whole = if v.size > 0.0 && p > 0.0 {
            format!("{p:.0}%")
        } else {
            String::new()
        };
        let line = |left: AnyElement, right: String| {
            row()
                .justify_between()
                .gap_2()
                .text_size(px(12.))
                .line_height(px(14.))
                .child(left)
                .child(div().flex_none().child(right))
        };
        let text = |s: &str| div().truncate().child(s.to_string()).into_any_element();
        let mark = |name: &str, color: Hsla, s: String| {
            row()
                .min_w_0()
                .gap_1()
                .text_color(color)
                .child(icon(name, 16., color))
                .child(div().truncate().child(s))
                .into_any_element()
        };
        let cell = column().gap(px(6.));
        let part = p / 100.0;
        match v.status {
            Status::Completed => cell.child(line(
                mark("checkmark_circle_f", t.success, "Completed".into()),
                String::new(),
            )),
            Status::Error => {
                let why = if v.error.is_empty() {
                    "Failed"
                } else {
                    &v.error
                };
                cell.child(line(
                    mark("error_circle", t.critical, why.into()),
                    String::new(),
                ))
                .child(bar(t, part, t.critical))
            }
            Status::Connecting => cell
                .child(line(text("Connecting…"), whole))
                .child(busy_bar(t, &v.id)),
            Status::Merging => cell
                .child(line(text("Merging & converting…"), whole))
                .child(busy_bar(t, &v.id)),
            Status::Queued => cell
                .child(line(text("Queued"), whole))
                .child(bar(t, part, t.caution)),
            Status::Downloading if v.size > 0.0 => {
                let done = div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(t.text)
                    .child(format!("{p:.1}%"))
                    .into_any_element();
                let sizes = format!("{} / {}", bytes(v.downloaded), bytes(v.size));
                cell.child(line(done, sizes)).child(bar(t, part, t.accent))
            }
            Status::Downloading => cell
                .child(line(text(&bytes(v.downloaded)), "Unknown size".into()))
                .child(busy_bar(t, &v.id)),
            Status::Paused => cell
                .child(line(text("Paused"), whole))
                .child(bar(t, part, t.caution)),
        }
        .into_any_element()
    }

    /// What can be done with the download under the mouse, in the list and on a card.
    fn quick_buttons(
        &self,
        v: &View,
        on_picture: bool,
        cx: &mut Context<Self>,
    ) -> [impl IntoElement + use<>; 3] {
        let t = self.theme;
        type Act = fn(&mut MainWindow, &View, &mut Context<MainWindow>);
        let ib = |mark: &'static str, label: &'static str, act: Act| {
            let v = v.clone();
            let white = hsla(0., 0., 1., 1.);
            let color = match mark {
                _ if on_picture => white,
                "delete" => t.critical,
                _ => t.text_2,
            };
            row()
                .id(label)
                .justify_center()
                .size(px(30.))
                .rounded(px(4.))
                .map(|d| {
                    if on_picture {
                        d.bg(hsla(0., 0., 0.08, 0.6))
                            .hover(|s| s.bg(hsla(0., 0., 0.08, 0.85)))
                    } else {
                        d.hover(|s| s.bg(t.hover))
                    }
                })
                .child(icon(mark, 16., color))
                .tooltip(tip(label, t))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    act(this, &v, cx);
                }))
        };
        [
            match v.status {
                Status::Completed => ib("open", "Open", |w, v, cx| w.open_file(&v.save_path, cx)),
                s if is_active(s) => ib("pause", "Pause", |w, v, _| w.core.manager.pause(&v.id)),
                _ => ib("play", "Resume", |w, v, _| w.core.manager.start(&v.id)),
            },
            ib("folder_open", "Show in folder", |w, v, cx| {
                w.show_in_folder(&v.save_path, cx)
            }),
            ib("delete", "Delete", |w, v, cx| {
                w.ask_delete(vec![v.id.clone()]);
                cx.notify();
            }),
        ]
    }

    /// Selecting with the mouse is the same in the list and on the cards.
    fn pressable(
        &self,
        id: &str,
        d: gpui_kit::Stateful<Div>,
        cx: &mut Context<Self>,
    ) -> gpui_kit::Stateful<Div> {
        let press = |button| {
            let id = id.to_string();
            cx.listener(move |this: &mut Self, e: &MouseDownEvent, window, cx| {
                window.focus(&this.focus, cx);
                cx.stop_propagation();
                if button == MouseButton::Left {
                    this.menu = None;
                    this.select(&id, e.modifiers);
                    if e.click_count == 2 {
                        this.activate(&id, cx);
                    }
                } else {
                    if !this.selected.contains(&id) {
                        this.select(&id, e.modifiers);
                    }
                    this.menu = Some(Menu {
                        place: Place::At(e.position),
                        lines: this.commands(),
                    });
                }
                cx.notify();
            })
        };
        d.on_mouse_down(MouseButton::Left, press(MouseButton::Left))
            .on_mouse_down(MouseButton::Right, press(MouseButton::Right))
    }

    // ---------- cards ----------
    fn card_rows(
        &mut self,
        range: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let (n, wide, high, _) = card_grid(f32::from(window.viewport_size().width) - BESIDE_LIST);
        range
            .map(|line| {
                let ids: Vec<_> = self.shown.iter().skip(line * n).take(n).cloned().collect();
                let views: Vec<_> = ids
                    .iter()
                    .filter_map(|id| self.items.get(id).cloned())
                    .collect();
                let cards: Vec<_> = views.iter().map(|v| self.card(v, wide, cx)).collect();
                row()
                    .items_start()
                    .gap(px(GAP))
                    .h(px(high))
                    .children(cards)
                    .into_any_element()
            })
            .collect()
    }

    fn card(&mut self, v: &View, wide: f32, cx: &mut Context<Self>) -> AnyElement {
        let t = self.theme;
        let on = self.selected.contains(&v.id);
        let picture = self.thumbs.get(v, cx);
        let category = self.category(&v.category);
        let color = parse(category.map_or("", |c| c.color.as_str()));
        let ext = ext_of(&v.file_name).to_uppercase();
        let video = v.category == "video" && picture.is_some();
        let white = hsla(0., 0., 1., 1.);
        let thumb = row()
            .relative()
            .flex_none()
            .justify_center()
            .w_full()
            .h(px(wide * 0.625))
            .rounded_t(px(7.))
            .overflow_hidden()
            .bg(color.opacity(0.12))
            .map(|d| match picture {
                Some(p) => d.child(img(p).size_full().object_fit(ObjectFit::Cover)),
                None => d.child(tile(category, 76.).bg(gpui_kit::transparent_black())),
            })
            .when(video, |d| {
                d.child(
                    row()
                        .absolute()
                        .left(px(wide / 2. - 19.))
                        .top(px(wide * 0.3125 - 19.))
                        .size(px(38.))
                        .justify_center()
                        .rounded_full()
                        .bg(hsla(0., 0., 0., 0.45))
                        .child(icon("play_f", 18., white)),
                )
            })
            .when(!ext.is_empty(), |d| {
                d.child(
                    div()
                        .absolute()
                        .left_2()
                        .top_2()
                        .px(px(6.))
                        .rounded(px(4.))
                        .bg(hsla(0., 0., 0., 0.45))
                        .text_color(white)
                        .text_size(px(10.))
                        .line_height(px(16.))
                        .font_weight(FontWeight::BOLD)
                        .child(ext),
                )
            })
            .child(
                row()
                    .absolute()
                    .right(px(6.))
                    .top(px(6.))
                    .gap_1()
                    .when(!on, |d| d.invisible().group_hover("card", |s| s.visible()))
                    .children(self.quick_buttons(v, true, cx)),
            );
        let below = if v.status == Status::Completed {
            row()
                .justify_between()
                .gap_2()
                .text_size(px(12.))
                .text_color(t.text_3)
                .child(bytes(v.size))
                .child(div().min_w_0().truncate().child(date(v.completed_at)))
                .into_any_element()
        } else {
            self.status(v)
        };
        let card = column()
            .id(SharedString::from(v.id.clone()))
            .group("card")
            .flex_none()
            .w(px(wide))
            .rounded(px(8.))
            .border_1()
            .border_color(if on { t.accent } else { t.stroke })
            .bg(t.card)
            .hover(|s| s.bg(t.card_hover))
            .child(thumb)
            .child(
                column()
                    .gap(px(3.))
                    .h(px(CARD_TEXT - 2.))
                    .px_3()
                    .pt(px(9.))
                    .text_color(t.text_2)
                    .child(
                        div()
                            .truncate()
                            .text_size(px(13.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(t.text)
                            .child(name(&v.file_name)),
                    )
                    .child(below),
            );
        self.pressable(&v.id, card, cx).into_any_element()
    }

    // ---------- lines ----------
    fn rows(
        &mut self,
        range: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let fit = columns(window);
        let t = self.theme;
        let shown = self.shown.get(range).unwrap_or_default();
        let views = shown.iter().filter_map(|id| self.items.get(id));
        views.map(|v| self.line(v, fit, &t, cx)).collect()
    }

    fn line(&self, v: &View, fit: usize, t: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let on = self.selected.contains(&v.id);
        let (badge, color) = match v.status {
            Status::Completed => ("", t.text),
            s if is_active(s) => ("arrow_download_f", t.accent),
            Status::Error => ("error_circle_f", t.critical),
            _ => ("pause_f", t.caution),
        };
        let below = match v.status {
            Status::Completed => v.dir.display().to_string(),
            _ if !v.description.is_empty() => v.description.clone(),
            _ => {
                let from = if v.page_url.is_empty() {
                    &v.url
                } else {
                    &v.page_url
                };
                let host = odm_core::Url::parse(from)
                    .ok()
                    .and_then(|u| u.host_str().map(String::from));
                host.unwrap_or_default()
                    .trim_start_matches("www.")
                    .to_string()
            }
        };
        let picture = self.tile_of(&v.category, 36.).when(!badge.is_empty(), |d| {
            d.child(
                row()
                    .absolute()
                    .right(px(-3.))
                    .bottom(px(-3.))
                    .size(px(16.))
                    .justify_center()
                    .rounded_full()
                    .bg(t.card_solid)
                    .child(icon(badge, 12., color)),
            )
        });
        let text = |s: String| s.into_any_element();
        let busy = is_active(v.status);
        let counting = v.status == Status::Downloading;
        let cells = [
            text(bytes(v.size)),
            self.status(v),
            text(if busy { speed(v.speed) } else { String::new() }),
            text(if counting { eta(v.eta) } else { String::new() }),
            text(date(v.created)),
        ];
        let card = row()
            .id(SharedString::from(v.id.clone()))
            .group("row")
            .relative()
            .w_full()
            .h(px(ROW - 4.))
            .gap_3()
            .pl_3()
            .pr_4()
            .rounded(px(6.))
            .border_1()
            .border_color(if on { t.accent.opacity(0.3) } else { t.stroke })
            .bg(if on {
                mix(t.card, t.accent.opacity(t.card.a.max(0.35)), 0.14)
            } else {
                t.card
            })
            .when(!on, |d| d.hover(|s| s.bg(t.card_hover)))
            .when(on, |d| {
                d.child(
                    div()
                        .absolute()
                        .left_0()
                        .top(px(18.))
                        .bottom(px(18.))
                        .w(px(3.))
                        .rounded(px(2.))
                        .bg(t.accent),
                )
            })
            .text_size(px(13.))
            .text_color(t.text_2)
            .child(
                row().flex_1().min_w_0().gap_3().child(picture).child(
                    column()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .truncate()
                                .text_size(px(14.))
                                .text_color(t.text)
                                .child(name(&v.file_name)),
                        )
                        .child(
                            row()
                                .gap_1()
                                .text_size(px(12.))
                                .line_height(px(16.))
                                .text_color(t.text_3)
                                .when(belongs(v, "queue"), |d| d.child(chip("Queue", t, true)))
                                .child(div().truncate().child(below)),
                        ),
                ),
            )
            .children(
                cells
                    .into_iter()
                    .zip(COLUMNS)
                    .take(fit)
                    .map(|(cell, w)| div().flex_none().w(px(w)).truncate().child(cell)),
            )
            .child(
                row()
                    .absolute()
                    .right_2()
                    .top(px(9.))
                    .gap(px(2.))
                    .p(px(3.))
                    .rounded(px(6.))
                    .bg(t.card_solid)
                    .border_1()
                    .border_color(t.stroke)
                    .invisible()
                    .group_hover("row", |s| s.visible())
                    .children(self.quick_buttons(v, false, cx)),
            );
        div()
            .w_full()
            .h(px(ROW))
            .py(px(2.))
            .child(self.pressable(&v.id, card, cx))
            .into_any_element()
    }

    fn empty(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let nothing = self.items.is_empty();
        column()
            .size_full()
            .items_center()
            .justify_center()
            .gap(px(10.))
            .text_color(t.text_2)
            .child(icon(
                if nothing { "arrow_download" } else { "search" },
                48.,
                t.text_3,
            ))
            .child(
                div()
                    .text_size(px(20.))
                    .line_height(px(28.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(t.text)
                    .child(if nothing {
                        "No downloads yet"
                    } else {
                        "Nothing here"
                    }),
            )
            .when(nothing, |d| {
                d.child(
                    button("add-first", &t, true)
                        .child("Add URL")
                        .on_click(cx.listener(|this, _, window, cx| this.ask_url(window, cx))),
                )
            })
    }

    // ---------- details ----------
    fn details(&mut self, v: &View, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        type Act = fn(&mut MainWindow, &View, &mut Context<MainWindow>);
        let picture = self.thumbs.get(v, cx).map(|p| {
            img(p)
                .flex_none()
                .w(px(64.))
                .h(px(40.))
                .rounded(px(6.))
                .object_fit(ObjectFit::Cover)
                .into_any_element()
        });
        let picture = picture.unwrap_or_else(|| self.tile_of(&v.category, 36.).into_any_element());
        let act = |mark: &'static str, label: &'static str, f: Act| {
            let v = v.clone();
            button(label, &t, false)
                .h(px(28.))
                .px(px(10.))
                .text_size(px(13.))
                .child(icon(mark, 16., t.text))
                .child(label)
                .on_click(cx.listener(move |this, _, _, cx| f(this, &v, cx)))
        };
        let folder = act("folder_open", "Show in folder", |w, v, cx| {
            w.show_in_folder(&v.save_path, cx)
        });
        let first = match v.status {
            Status::Completed => act("open", "Open", |w, v, cx| w.open_file(&v.save_path, cx)),
            s if is_active(s) => act("pause", "Pause", |w, v, _| w.core.manager.pause(&v.id)),
            Status::Error => act("play", "Retry", |w, v, _| w.core.manager.start(&v.id)),
            _ => act("play", "Resume", |w, v, _| w.core.manager.start(&v.id)),
        };
        let ext = ext_of(&v.file_name).to_uppercase();
        let kind = self
            .category(&v.category)
            .map_or("Other", |c| c.name.as_str());
        let kind = if ext.is_empty() {
            format!("File · {kind}")
        } else {
            format!("{ext} file · {kind}")
        };
        let or_dash = |s: String| if s.is_empty() { "—".to_string() } else { s };
        let got = if v.size > 0.0 {
            format!("{} ({:.1}%)", bytes(v.downloaded), percent(v))
        } else {
            bytes(v.downloaded)
        };
        let media = v.kind == odm_core::Kind::Media;
        let facts = [
            ("Type", kind),
            ("Size", bytes(v.size)),
            ("Downloaded", got),
            (
                "Speed",
                or_dash(if is_active(v.status) {
                    speed(v.speed)
                } else {
                    String::new()
                }),
            ),
            (
                "Time left",
                or_dash(if v.status == Status::Downloading {
                    eta(v.eta)
                } else {
                    String::new()
                }),
            ),
            (
                "Connections",
                if media {
                    "Media engine".into()
                } else {
                    v.connections.max(v.segments.len()).max(1).to_string()
                },
            ),
            ("Date added", date(v.created)),
            ("Completed", or_dash(date(v.completed_at))),
            (
                "Resume",
                if v.resumable {
                    "Supported"
                } else {
                    "Not supported"
                }
                .into(),
            ),
            ("Saved to", v.dir.display().to_string()),
        ];
        let half = |rows: &[(&'static str, String)]| {
            column()
                .flex_1()
                .min_w_0()
                .gap_1()
                .children(rows.iter().map(|(name, value)| {
                    row()
                        .gap_3()
                        .child(
                            div()
                                .flex_none()
                                .w(px(84.))
                                .text_color(t.text_3)
                                .child(*name),
                        )
                        .child(div().flex_1().min_w_0().truncate().child(value.clone()))
                }))
        };
        row()
            .id("details")
            .flex_none()
            .items_start()
            .gap_6()
            .px(px(28.))
            .pt(px(14.))
            .pb_4()
            .border_t_1()
            .border_color(t.stroke)
            .bg(t.layer_alt)
            .child(
                column()
                    .flex_1()
                    .min_w_0()
                    .child(
                        row().gap_3().child(picture).child(
                            column()
                                .flex_1()
                                .min_w_0()
                                .child(
                                    div()
                                        .truncate()
                                        .text_size(px(16.))
                                        .line_height(px(22.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(name(&v.file_name)),
                                )
                                .child(
                                    div()
                                        .truncate()
                                        .text_size(px(12.))
                                        .text_color(t.text_3)
                                        .child(v.url.clone()),
                                ),
                        ),
                    )
                    .child(segments(v, &t).mt_3().mb_2())
                    .child(
                        row()
                            .flex_wrap()
                            .gap_2()
                            .mt_1()
                            .child(first)
                            .child(folder)
                            .child(act("link", "Copy link", |w, v, cx| w.copy(&v.url, cx)))
                            .child(act("delete", "Delete", |w, v, cx| {
                                w.ask_delete(vec![v.id.clone()]);
                                cx.notify();
                            })),
                    ),
            )
            .child(
                row()
                    .flex_1()
                    .min_w_0()
                    .items_start()
                    .gap_4()
                    .text_size(px(12.))
                    .child(half(&facts[..5]))
                    .child(half(&facts[5..])),
            )
    }

    // ---------- status bar ----------
    fn status_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let port = self.core.port.load(std::sync::atomic::Ordering::Relaxed);
        let t = self.theme;
        let active = self.items.values().filter(|v| is_active(v.status)).count();
        let part = |mark: &str, text: String| {
            row()
                .gap(px(6.))
                .child(icon(mark, 16., t.text_2))
                .child(text)
        };
        let now = match (active, speed(self.speed)) {
            (0, _) => "Idle".to_string(),
            (_, s) if s.is_empty() => "0 B/s".into(),
            (_, s) => s,
        };
        let queue = if self.core.manager.is_queue_running() {
            "running"
        } else {
            "stopped"
        };
        row()
            .flex_none()
            .h(px(30.))
            .gap(px(18.))
            .px_4()
            .border_t_1()
            .border_color(t.stroke)
            .text_size(px(12.))
            .text_color(t.text_2)
            .child(part("top_speed", now))
            .child(part("arrow_download", format!("{active} active")))
            .child(part("text_bullet_list_square", format!("Queue {queue}")))
            .child(div().flex_1())
            .child(
                row()
                    .gap(px(6.))
                    .child(div().size(px(8.)).rounded_full().bg(if port > 0 {
                        t.success
                    } else {
                        t.text_3
                    }))
                    .child(if port > 0 {
                        format!("Browser link on port {port}")
                    } else {
                        "Browser link is off".into()
                    }),
            )
            .when(!self.core.tools.has_ytdlp(), |d| {
                d.child(
                    div()
                        .id("get-engine")
                        .text_color(t.accent)
                        .cursor_pointer()
                        .hover(|s| s.underline())
                        .child("Install media engine")
                        .on_click(
                            cx.listener(|this, _, window, cx| {
                                this.options(Tab::Engine, window, cx)
                            }),
                        ),
                )
            })
    }

    /// The frame that is drawn with the mouse, inside the list.
    fn draw_band(&self, b: &Band) -> Option<impl IntoElement + use<>> {
        let list = self.list_scroll.0.borrow().base_handle.bounds();
        let from = b.from - list.origin + self.scrolled();
        let to = b.to - list.origin;
        let inside = |v: Pixels, max: Pixels| v.clamp(px(0.), max);
        let (x1, x2) = (from.x.min(to.x), from.x.max(to.x));
        let (y1, y2) = (from.y.min(to.y), from.y.max(to.y));
        if x2 - x1 < px(4.) && y2 - y1 < px(4.) {
            return None;
        }
        let (x1, x2) = (inside(x1, list.size.width), inside(x2, list.size.width));
        let (y1, y2) = (inside(y1, list.size.height), inside(y2, list.size.height));
        let accent = self.theme.accent;
        Some(
            div()
                .absolute()
                .left(x1)
                .top(y1)
                .w(x2 - x1)
                .h(y2 - y1)
                .border_1()
                .border_color(accent)
                .bg(accent.opacity(0.15)),
        )
    }

    // ---------- messages ----------
    fn messages(&self) -> impl IntoElement {
        let t = self.theme;
        column()
            .absolute()
            .right(px(18.))
            .bottom(px(44.))
            .gap_2()
            .children(self.toasts.iter().map(|m| {
                let (mark, color) = match m.tone {
                    Tone::Info => ("info_f", t.accent),
                    Tone::Good => ("checkmark_circle_f", t.success),
                    Tone::Bad => ("error_circle_f", t.critical),
                };
                row()
                    .gap_3()
                    .min_w(px(300.))
                    .max_w(px(420.))
                    .px(px(14.))
                    .py_3()
                    .rounded(px(8.))
                    .bg(t.flyout)
                    .border_1()
                    .border_color(t.stroke_strong)
                    .shadow_lg()
                    .text_size(px(13.))
                    .child(icon(mark, 20., color))
                    .child(div().flex_1().min_w_0().child(m.text.clone()))
            }))
    }
}

impl Render for MainWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        self.thumbs.next_frame();
        let n = card_grid(f32::from(window.viewport_size().width) - BESIDE_LIST).0;
        let list = if self.shown.is_empty() {
            self.empty(cx).into_any_element()
        } else if self.cards {
            uniform_list(
                "cards",
                self.shown.len().div_ceil(n),
                cx.processor(Self::card_rows),
            )
            .track_scroll(&self.list_scroll)
            .size_full()
            .py(px(6.))
            .into_any_element()
        } else {
            uniform_list("downloads", self.shown.len(), cx.processor(Self::rows))
                .track_scroll(&self.list_scroll)
                .size_full()
                .py(px(6.))
                .into_any_element()
        };
        let details = self
            .one_selected()
            .cloned()
            .map(|v| self.details(&v, cx).into_any_element());
        let dialog = self.draw_dialog(window, cx);
        let content = column()
            .flex_1()
            .min_w_0()
            .h_full()
            .rounded_tl(px(8.))
            .border_t_1()
            .border_l_1()
            .border_color(t.stroke)
            .bg(if look::mica() {
                t.layer
            } else {
                mix(t.bg, t.card_solid, 0.55)
            })
            .children(self.new_version(cx))
            .child(self.list_title(cx))
            .child(
                column()
                    .flex_1()
                    .min_h_0()
                    .px_4()
                    .when(!self.cards, |d| d.child(self.list_head(window, cx)))
                    .child(
                        div()
                            .id("list")
                            .relative()
                            .flex_1()
                            .min_h_0()
                            .child(list)
                            .vertical_scrollbar(&self.list_scroll)
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, e: &MouseDownEvent, window, cx| {
                                    window.focus(&this.focus, cx);
                                    this.start_band(e, cx);
                                }),
                            )
                            .children(self.band.as_ref().and_then(|b| self.draw_band(b))),
                    ),
            )
            .children(details);
        column()
            .size_full()
            .relative()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key))
            .when(self.band.is_some(), |d| {
                d.on_mouse_move(
                    cx.listener(|this, e: &MouseMoveEvent, _, cx| this.move_band(e.position, cx)),
                )
                .on_mouse_up(
                    MouseButton::Left,
                    cx.listener(|this, _: &MouseUpEvent, _, cx| {
                        this.band = None;
                        cx.notify();
                    }),
                )
            })
            .font_family(FONT)
            .text_size(px(14.))
            .line_height(px(20.))
            .text_color(t.text)
            .when(!look::mica(), |d| d.bg(t.bg))
            .child(self.title_bar(window, cx))
            .child(self.command_bar(window, cx))
            .child(
                row()
                    .flex_1()
                    .min_h_0()
                    .items_start()
                    .child(self.side_bar(cx))
                    .child(content),
            )
            .child(self.status_bar(cx))
            .children(open_menu(self, cx))
            .children(dialog)
            .child(deferred(self.messages()).with_priority(4))
    }
}
