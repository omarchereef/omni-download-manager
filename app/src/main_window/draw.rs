//! What the main window looks like.
use std::{
    ops::Range,
    sync::{Arc, LazyLock},
    time::Duration,
};

use gpui_kit::{
    Animation, AnimationExt, AnyElement, AnyView, App, Context, Div, FontWeight, Hsla, Image,
    ImageFormat, MouseButton, MouseDownEvent, Render, SharedString, Stateful, Svg, Window,
    WindowControlArea, anchored,
    component::{ActiveTheme, input::Input, scroll::ScrollableElement},
    deferred, div, hsla, img,
    prelude::*,
    px, relative, svg, uniform_list,
};
use odm_core::{Status, View, ext_of};

use super::{GROUPS, MainWindow, Menu, SORTS, Sort, Tone, belongs, is_active};
use crate::{
    channel::{NAME, SUPPORT_URL},
    format::{bytes, date, eta, name, percent, speed},
    theme::{Theme, mix, parse},
};

const ROW: f32 = 60.;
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

static LOGO: LazyLock<Arc<Image>> = LazyLock::new(|| {
    let png = include_bytes!("../../../assets/icon-small.png");
    Arc::new(Image::from_bytes(ImageFormat::Png, png.to_vec()))
});

pub fn icon(name: &str, size: f32, color: Hsla) -> Svg {
    svg()
        .path(format!("odm/{name}"))
        .size(px(size))
        .flex_none()
        .text_color(color)
}

pub fn row() -> Div {
    div().flex().items_center()
}

fn column() -> Div {
    div().flex().flex_col()
}

/// The text fields come from a library with colours of its own.
pub fn theme_of_inputs(t: &Theme, cx: &mut App) {
    use gpui_kit::component::{Theme as Library, ThemeMode};
    if cx.theme().is_dark() != t.dark {
        Library::change(
            if t.dark {
                ThemeMode::Dark
            } else {
                ThemeMode::Light
            },
            None,
            cx,
        );
    }
    let t = *t;
    Library::update(cx, move |theme| {
        // the library also fills the whole window with this one, which would hide Mica
        theme.colors.background = gpui_kit::transparent_black();
        theme.colors.foreground = t.text;
        theme.colors.muted_foreground = t.text_2;
        theme.colors.caret = t.text;
        theme.colors.selection = t.accent.opacity(0.35);
        theme.colors.scrollbar_thumb = t.text_3.opacity(0.5 * t.text_3.a);
        theme.colors.scrollbar_thumb_hover = t.text_3;
        theme.font_size = px(14.);
    });
}

struct Tip(SharedString, Theme);

impl Render for Tip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let t = &self.1;
        div()
            .max_w(px(480.))
            .px_2()
            .py(px(5.))
            .rounded(px(4.))
            .bg(t.flyout)
            .border_1()
            .border_color(t.stroke_strong)
            .shadow_md()
            .text_size(px(12.))
            .line_height(px(16.))
            .text_color(t.text)
            .child(self.0.clone())
    }
}

pub fn tip(text: impl Into<SharedString>, t: Theme) -> impl Fn(&mut Window, &mut App) -> AnyView {
    let text = text.into();
    move |_, cx| cx.new(|_| Tip(text.clone(), t)).into()
}

/// The coloured square of a category, with its icon or the file type's letters.
pub fn tile(category: Option<&odm_core::Category>, side: f32) -> Div {
    let color = parse(category.map_or("", |c| c.color.as_str()));
    let name = category.map_or("document", |c| c.icon.as_str());
    let badge = category
        .and_then(|c| c.badge.clone())
        .filter(|b| !b.is_empty());
    row()
        .relative()
        .flex_none()
        .justify_center()
        .size(px(side))
        .rounded(px(side * 0.22))
        .bg(color.opacity(0.14))
        .map(|d| match badge {
            Some(b) => d
                .text_color(color)
                .font_weight(FontWeight::BOLD)
                .text_size(px(if b.len() > 3 { 9. } else { 11. }))
                .child(b),
            None => d.child(icon(name, side * 0.56, color)),
        })
}

fn bar(t: &Theme, fraction: f64, color: Hsla) -> Div {
    div()
        .relative()
        .h(px(3.))
        .w_full()
        .rounded(px(3.))
        .bg(t.track)
        .overflow_hidden()
        .child(
            div()
                .h_full()
                .rounded(px(3.))
                .bg(color)
                .w(relative(fraction as f32)),
        )
}

/// Busy, but nobody knows how long it takes.
fn busy_bar(t: &Theme, id: &str) -> impl IntoElement {
    let light = div()
        .absolute()
        .top_0()
        .h_full()
        .w(relative(0.3))
        .rounded(px(3.))
        .bg(t.accent);
    bar(t, 0.0, t.accent).child(light.with_animation(
        SharedString::from(format!("busy-{id}")),
        Animation::new(Duration::from_millis(1400)).repeat(),
        |d, at| d.left(relative(at * 1.3 - 0.3)),
    ))
}

pub fn button(id: impl Into<SharedString>, t: &Theme, accent: bool) -> Stateful<Div> {
    let id: SharedString = id.into();
    let (bg, hover) = if accent {
        (t.accent, mix(t.accent, t.bg, 0.1))
    } else {
        (t.control, t.control_hover)
    };
    row()
        .id(id)
        .flex_none()
        .justify_center()
        .gap_2()
        .h(px(32.))
        .px_3()
        .rounded(px(4.))
        .border_1()
        .border_color(if accent {
            hsla(0., 0., 0., 0.12)
        } else {
            t.control_stroke
        })
        .bg(bg)
        .text_color(if accent { t.on_accent } else { t.text })
        .hover(move |s| s.bg(hover))
        .active(|s| s.opacity(0.8))
}

impl MainWindow {
    fn category(&self, id: &str) -> Option<&odm_core::Category> {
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
        let caption = |name: &'static str, area, mark: &'static str| {
            let close = name == "close";
            row()
                .id(name)
                .group(name)
                .justify_center()
                .w(px(46.))
                .h_full()
                .window_control_area(area)
                .occlude()
                .hover(move |s| s.bg(if close { parse("c42b1c") } else { t.hover }))
                .active(move |s| {
                    s.bg(if close {
                        parse("c42b1c").opacity(0.9)
                    } else {
                        t.press
                    })
                })
                .child(
                    svg()
                        .path(format!("caption/{mark}"))
                        .size(px(10.))
                        .text_color(if window.is_window_active() {
                            t.text
                        } else {
                            t.text_3
                        })
                        .when(close, |s| {
                            s.group_hover(name, |s| s.text_color(hsla(0., 0., 1., 1.)))
                        }),
                )
        };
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
                    .child(caption("min", WindowControlArea::Min, "min"))
                    .child(caption("max", WindowControlArea::Max, max))
                    .child(caption("close", WindowControlArea::Close, "close")),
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
            .child(command("calendar_clock", "Scheduler", true, |w, _, cx| {
                w.not_yet("The scheduler", cx)
            }))
            .child(line())
            .child(command("settings", "Options", true, |w, _, cx| {
                w.not_yet("The options window", cx)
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
                    .on_click(|_, _, cx| cx.open_url(SUPPORT_URL)),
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
                    .child(title("Categories"))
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
            .child(
                button("sort", &t, false)
                    .w(px(180.))
                    .justify_between()
                    .child(format!("Sort: {sort}"))
                    .child(icon("chevron_down", 12., t.text_2))
                    .on_click(cx.listener(|this, e: &gpui_kit::ClickEvent, _, cx| {
                        this.menu = Some(Menu::Sort(e.position()));
                        cx.notify();
                    })),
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

    /// The buttons that appear on the line under the mouse.
    fn row_buttons(&self, v: &View, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        type Act = fn(&mut MainWindow, &View, &mut Context<MainWindow>);
        let ib = |mark: &'static str, label: &'static str, act: Act| {
            let v = v.clone();
            row()
                .id(label)
                .justify_center()
                .size(px(30.))
                .rounded(px(4.))
                .hover(|s| s.bg(t.hover))
                .child(icon(
                    mark,
                    16.,
                    if mark == "delete" {
                        t.critical
                    } else {
                        t.text_2
                    },
                ))
                .tooltip(tip(label, t))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    act(this, &v, cx);
                }))
        };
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
            .child(match v.status {
                Status::Completed => ib("open", "Open", |w, v, cx| w.open_file(&v.save_path, cx)),
                s if is_active(s) => ib("pause", "Pause", |w, v, _| w.core.manager.pause(&v.id)),
                _ => ib("play", "Resume", |w, v, _| w.core.manager.start(&v.id)),
            })
            .child(ib("folder_open", "Show in folder", |w, v, cx| {
                w.show_in_folder(&v.save_path, cx)
            }))
            .child(ib("delete", "Delete", |w, v, cx| {
                w.ask_delete(vec![v.id.clone()]);
                cx.notify();
            }))
    }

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
                                .when(belongs(v, "queue"), |d| {
                                    d.child(
                                        div()
                                            .flex_none()
                                            .px(px(6.))
                                            .rounded(px(8.))
                                            .bg(t.accent.opacity(0.14))
                                            .text_color(t.accent)
                                            .text_size(px(11.))
                                            .child("Queue"),
                                    )
                                })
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
            .child(self.row_buttons(v, cx));
        let press = |button| {
            let id = v.id.clone();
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
                    this.menu = Some(Menu::Downloads(e.position));
                }
                cx.notify();
            })
        };
        div()
            .w_full()
            .h(px(ROW))
            .py(px(2.))
            .child(
                card.on_mouse_down(MouseButton::Left, press(MouseButton::Left))
                    .on_mouse_down(MouseButton::Right, press(MouseButton::Right)),
            )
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
    fn details(&self, v: &View, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        type Act = fn(&mut MainWindow, &View, &mut Context<MainWindow>);
        let act = |mark: &'static str, label: &'static str, f: Act| {
            let v = v.clone();
            button(format!("details-{label}"), &t, false)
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
        let done = v.status == Status::Completed;
        let map = div()
            .relative()
            .h(px(18.))
            .mt_3()
            .mb_2()
            .rounded(px(4.))
            .bg(t.track)
            .overflow_hidden();
        let part = |from: f64, to: f64, live: bool| {
            div()
                .absolute()
                .top_0()
                .h_full()
                .left(relative(from as f32))
                .w(relative((to - from).max(0.0) as f32))
                .bg(if live {
                    t.accent
                } else {
                    t.accent.opacity(0.8)
                })
        };
        let map = if v.segments.is_empty() || done {
            map.child(part(
                0.0,
                if done { 1.0 } else { percent(v) / 100.0 },
                false,
            ))
        } else {
            map.children(
                v.segments
                    .iter()
                    .map(|[start, at, _, live]| part(*start, *at, *live > 0.0)),
            )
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
                        row().gap_2().child(self.tile_of(&v.category, 36.)).child(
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
                    .child(map)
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
    fn status_bar(&self) -> impl IntoElement {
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
                    .child(div().size(px(8.)).rounded_full().bg(t.text_3))
                    .child("Browser link: not in this early build"),
            )
    }

    // ---------- menus and messages ----------
    fn menu(&self, menu: &Menu, cx: &mut Context<Self>) -> AnyElement {
        let t = self.theme;
        type Act = Box<dyn Fn(&mut MainWindow, &mut Window, &mut Context<MainWindow>)>;
        let line = |mark: &'static str, label: &'static str, act: Act| {
            let color = if label.starts_with("Delete") {
                t.critical
            } else {
                t.text
            };
            row()
                .id(label)
                .gap_3()
                .h(px(32.))
                .px_3()
                .rounded(px(4.))
                .text_size(px(13.))
                .text_color(color)
                .hover(|s| s.bg(t.hover))
                .child(if mark.is_empty() {
                    div().size(px(16.)).into_any_element()
                } else {
                    icon(mark, 16., color).into_any_element()
                })
                .child(label)
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.menu = None;
                    act(this, window, cx);
                    cx.notify();
                }))
                .into_any_element()
        };
        let rule = || {
            div()
                .h(px(1.))
                .my_1()
                .bg(t.stroke_strong)
                .into_any_element()
        };
        let mut lines: Vec<AnyElement> = vec![];
        let at = match menu {
            Menu::Sort(at) => {
                for (sort, label) in SORTS {
                    let mark = if self.sort == sort { "checkmark" } else { "" };
                    lines.push(line(
                        mark,
                        label,
                        Box::new(move |w, _, cx| {
                            if w.sort != sort {
                                w.sort_by(sort, cx);
                            }
                        }),
                    ));
                }
                *at
            }
            Menu::Downloads(at) => {
                let one = self.one_selected().cloned();
                let is = |f: fn(&View) -> bool| self.selection().any(f);
                if let Some(v) = &one {
                    let path = v.save_path.clone();
                    if v.status == Status::Completed {
                        let file = path.clone();
                        lines.push(line(
                            "open",
                            "Open",
                            Box::new(move |w, _, cx| w.open_file(&file, cx)),
                        ));
                    }
                    lines.push(line(
                        "folder_open",
                        "Show in folder",
                        Box::new(move |w, _, cx| w.show_in_folder(&path, cx)),
                    ));
                }
                if is(|v| !is_active(v.status) && v.status != Status::Completed) {
                    lines.push(line(
                        "play",
                        "Resume",
                        Box::new(|w, _, _| w.resume(&w.ids())),
                    ));
                }
                if is(|v| is_active(v.status) || v.status == Status::Queued) {
                    lines.push(line(
                        "pause",
                        "Pause",
                        Box::new(|w, _, _| w.pause(&w.ids())),
                    ));
                }
                if !lines.is_empty() {
                    lines.push(rule());
                }
                if let Some(v) = &one {
                    let (url, id) = (v.url.clone(), v.id.clone());
                    lines.push(line(
                        "link",
                        "Copy download link",
                        Box::new(move |w, _, cx| w.copy(&url, cx)),
                    ));
                    let again = id.clone();
                    lines.push(line(
                        "rename",
                        "Rename…",
                        Box::new(move |w, window, cx| w.ask_name(&id, window, cx)),
                    ));
                    if matches!(v.status, Status::Completed | Status::Error) {
                        lines.push(line(
                            "arrow_clockwise",
                            "Download again",
                            Box::new(move |w, _, _| w.core.manager.redownload(&again)),
                        ));
                    }
                }
                lines.push(if is(|v| !v.in_queue) {
                    line(
                        "text_bullet_list_square",
                        "Add to queue",
                        Box::new(|w, _, _| w.core.manager.set_queued(&w.ids(), true)),
                    )
                } else {
                    line(
                        "dismiss",
                        "Remove from queue",
                        Box::new(|w, _, _| w.core.manager.set_queued(&w.ids(), false)),
                    )
                });
                lines.push(rule());
                lines.push(line(
                    "delete",
                    "Delete…",
                    Box::new(|w, _, _| w.ask_delete(w.ids())),
                ));
                *at
            }
        };
        let close = cx.listener(|this, _: &MouseDownEvent, _, cx| {
            this.menu = None;
            cx.notify();
        });
        deferred(
            anchored()
                .position(at)
                .snap_to_window_with_margin(px(8.))
                .child(
                    column()
                        .occlude()
                        .min_w(px(220.))
                        .p_1()
                        .rounded(px(8.))
                        .bg(t.flyout)
                        .border_1()
                        .border_color(t.stroke_strong)
                        .shadow_lg()
                        .children(lines)
                        .on_mouse_down_out(close),
                ),
        )
        .with_priority(2)
        .into_any_element()
    }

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
        let list = if self.shown.is_empty() {
            self.empty(cx).into_any_element()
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
        let content = column()
            .flex_1()
            .min_w_0()
            .h_full()
            .rounded_tl(px(8.))
            .border_t_1()
            .border_l_1()
            .border_color(t.stroke)
            .bg(if self.mica {
                t.layer
            } else {
                mix(t.bg, t.card_solid, 0.55)
            })
            .child(self.list_title(cx))
            .child(
                column()
                    .flex_1()
                    .min_h_0()
                    .px_4()
                    .child(self.list_head(window, cx))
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
                                cx.listener(|this, _, window, cx| {
                                    window.focus(&this.focus, cx);
                                    this.selected.clear();
                                    cx.notify();
                                }),
                            ),
                    ),
            )
            .children(details);
        column()
            .size_full()
            .relative()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key))
            .font_family(if cfg!(windows) {
                "Segoe UI"
            } else {
                ".SystemUIFont"
            })
            .text_size(px(14.))
            .line_height(px(20.))
            .text_color(t.text)
            .when(!self.mica, |d| d.bg(t.bg))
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
            .child(self.status_bar())
            .children(self.menu.as_ref().map(|m| self.menu(m, cx)))
            .children(self.dialog.as_ref().map(|d| self.dialog(d, cx)))
            .child(self.messages())
    }
}
