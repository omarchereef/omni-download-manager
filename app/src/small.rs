//! The small windows: "Download file info", the progress of one download, and "Connect this browser?".
use std::sync::Arc;

use gpui_kit::{
    AnyElement, AnyWindowHandle, App, Context, Div, Entity, FocusHandle, FontWeight, KeyDownEvent,
    ObjectFit, PathPromptOptions, RenderImage, SharedString, Task, Window, WindowControlArea,
    component::input::{InputEvent, InputState},
    div, img,
    prelude::*,
    px, size,
};
use odm_core::{Described, Kind, NewDownload, Paired, Status, View, ext_of};

use crate::{
    format::{bytes, date, eta, name, percent, speed},
    look,
    main_window::is_active,
    shell::Shell,
    theme::Theme,
    thumbs,
    ui::{
        HasMenu, LOGO, Menu, busy_bar, button, caption, check, choices, column, field, icon, row,
        segments, select, tile,
    },
};

pub type Open<V> = (AnyWindowHandle, Entity<V>);

const WIDE: f32 = 560.;
const LOW: f32 = 292.;
const HIGH: f32 = 526.;

fn open<V: Render>(
    title: &str,
    (w, h): (f32, f32),
    on_top: bool,
    cx: &mut App,
    build: impl FnOnce(&mut Window, &mut Context<V>) -> V + 'static,
) -> Task<gpui_kit::Result<Open<V>>> {
    let options = look::options(title, size(px(w), px(h)), None, cx);
    gpui_kit::open_window(options, cx, move |window, cx| {
        crate::native::raise(window, on_top);
        cx.new(|cx| {
            cx.observe_window_activation(window, |_: &mut V, window, cx| {
                let dark = gpui_kit::component::ActiveTheme::theme(&**cx).is_dark();
                look::check_mica(dark, window, cx);
                cx.notify();
            })
            .detach();
            build(window, cx)
        })
    })
}

/// The title bar, what is in the window, and its buttons.
fn frame(
    title: impl Into<SharedString>,
    body: impl IntoElement,
    foot: Div,
    t: &Theme,
    window: &Window,
) -> Div {
    let bar = row()
        .flex_none()
        .w_full()
        .h(px(36.))
        .window_control_area(WindowControlArea::Drag)
        .child(
            row()
                .flex_1()
                .min_w_0()
                .pl(px(14.))
                .gap(px(10.))
                .text_size(px(12.))
                .text_color(t.text_2)
                .child(img(LOGO.clone()).size(px(16.)).flex_none())
                .child(div().min_w_0().truncate().child(title.into())),
        )
        .child(caption("min", WindowControlArea::Min, "min", t, window))
        .child(caption(
            "close",
            WindowControlArea::Close,
            "close",
            t,
            window,
        ));
    column()
        .size_full()
        .relative()
        .font_family(crate::ui::FONT)
        .text_size(px(14.))
        .line_height(px(20.))
        .text_color(t.text)
        .when(!look::mica(), |d| d.bg(t.bg))
        .child(bar)
        .child(column().flex_1().min_h_0().px_5().pt(px(6.)).child(body))
        .child(
            foot.flex_none()
                .gap_2()
                .px_5()
                .py(px(14.))
                .border_t_1()
                .border_color(t.stroke)
                .bg(t.layer_alt),
        )
}

// ---------- Download file info ----------
pub struct InfoWindow {
    core: Arc<Shell>,
    theme: Theme,
    info: Described,
    name: Entity<InputState>,
    dir: Entity<InputState>,
    note: Entity<InputState>,
    category: String,
    remember: bool,
    picture: Option<Arc<RenderImage>>,
    menu: Option<Menu<Self>>,
    focus: FocusHandle,
}

pub fn open_info(
    core: Arc<Shell>,
    info: Described,
    cx: &mut App,
) -> Task<gpui_kit::Result<Open<InfoWindow>>> {
    let title = format!("Download file info — {}", info.request.file_name);
    open(&title, (600., 378.), true, cx, move |window, cx| {
        let mut input = |v: &str, hint: &'static str| {
            let e = cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder(hint)
                    .default_value(v.to_string())
            });
            cx.subscribe_in(
                &e,
                window,
                |this: &mut InfoWindow, _, e: &InputEvent, window, cx| match e {
                    InputEvent::PressEnter { .. } => this.submit(false, window, cx),
                    InputEvent::Change => cx.notify(),
                    _ => {}
                },
            )
            .detach();
            e
        };
        let r = &info.request;
        let (name, dir, note) = (
            input(&r.file_name, ""),
            input(&r.dir, ""),
            input("", "Optional note"),
        );
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let web = r.thumbnail.clone();
        if web.starts_with("http") {
            let work = tokio::spawn(async move { thumbs::from_web(&web).await });
            cx.spawn(async move |this, cx| {
                let made = work.await.ok().flatten();
                let _ = this.update(cx, |this: &mut InfoWindow, cx| {
                    this.picture = made.map(Arc::new);
                    cx.notify();
                });
            })
            .detach();
        }
        InfoWindow {
            theme: look::apply(&core.settings, window, cx),
            category: r.category.clone(),
            remember: false,
            picture: None,
            menu: None,
            core,
            name,
            dir,
            note,
            focus,
            info,
        }
    })
}

impl HasMenu for InfoWindow {
    fn theme(&self) -> Theme {
        self.theme
    }
    fn menu(&self) -> Option<&Menu<Self>> {
        self.menu.as_ref()
    }
    fn set_menu(&mut self, menu: Option<Menu<Self>>) {
        self.menu = menu;
    }
}

impl InfoWindow {
    pub fn look(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.theme = look::apply(&self.core.settings, window, cx);
        cx.notify();
    }

    fn submit(&mut self, later: bool, window: &mut Window, cx: &mut Context<Self>) {
        let read = |e: &Entity<InputState>| e.read(cx).value().trim().to_string();
        let (name, dir, note) = (read(&self.name), read(&self.dir), read(&self.note));
        let asked = self.info.request.clone();
        let category = self.category.clone();
        let mut result = Ok(());
        if self.remember {
            result = self.core.settings.change(|s| {
                if let Some(c) = s.categories.iter_mut().find(|c| c.id == category) {
                    c.folder.clone_from(&dir);
                }
            });
        }
        let d = NewDownload {
            file_name: if name.is_empty() {
                asked.file_name.clone()
            } else {
                name
            },
            dir,
            category,
            description: if note.is_empty() {
                asked.description.clone()
            } else {
                note
            },
            queue: later,
            start: Some(!later),
            ..asked
        };
        if let Err(e) = result.and_then(|()| self.core.add(d)) {
            crate::platform::notify("The download could not be added", &e, || {});
            return;
        }
        window.remove_window();
    }

    fn browse(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let asked = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Select folder".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = asked.await
                && let Some(path) = paths.into_iter().next()
            {
                let _ = this.update_in(cx, |this, window, cx| {
                    let path = path.display().to_string();
                    this.dir.update(cx, |n, cx| n.set_value(path, window, cx));
                });
            }
        })
        .detach();
    }

    fn preview(&self, file: &str) -> AnyElement {
        let t = self.theme;
        let r = &self.info.request;
        let s = self.core.settings.get();
        let category = s.categories.iter().find(|c| c.id == self.category);
        let media = r.kind == Kind::Media;
        let picture = match &self.picture {
            Some(p) => img(p.clone())
                .w(px(112.))
                .h(px(72.))
                .rounded(px(10.))
                .object_fit(ObjectFit::Cover)
                .into_any_element(),
            None => tile(category, 72.).into_any_element(),
        };
        let size = match (r.size > 0.0, media) {
            (true, true) => format!("≈ {}", bytes(r.size)),
            (true, false) => bytes(r.size),
            _ => "Size unknown".into(),
        };
        let ext = match ext_of(file).to_uppercase() {
            e if e.is_empty() => "File".to_string(),
            e => e,
        };
        let more = match self.info.resumable {
            _ if media => r.description.clone(),
            Some(true) => "Resume supported".into(),
            Some(false) => "No resume".into(),
            None => String::new(),
        };
        let small = |s: String| {
            div()
                .text_size(px(12.))
                .line_height(px(16.))
                .text_color(t.text_3)
                .child(s)
        };
        column()
            .flex_none()
            .w(px(120.))
            .items_center()
            .text_center()
            .gap_2()
            .pt_1()
            .child(picture)
            .child(
                div()
                    .text_size(px(if r.size > 0.0 { 18. } else { 14. }))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(size),
            )
            .child(small(ext))
            .child(small(more))
            .into_any_element()
    }
}

impl Render for InfoWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let label = {
            let s = self.core.settings.get();
            let c = s.categories.iter().find(|c| c.id == self.category);
            c.map_or("Other".to_string(), |c| c.name.clone())
        };
        let line = |label: &'static str, answer: AnyElement| {
            row()
                .gap(px(10.))
                .mb(px(10.))
                .child(
                    div()
                        .flex_none()
                        .w(px(84.))
                        .text_size(px(13.))
                        .text_color(t.text_2)
                        .child(label),
                )
                .child(div().flex_1().min_w_0().child(answer))
        };
        let url = div()
            .h(px(32.))
            .px(px(11.))
            .line_height(px(30.))
            .rounded(px(4.))
            .border_1()
            .border_color(t.control_stroke)
            .bg(t.control)
            .text_size(px(13.))
            .text_color(t.text_2)
            .truncate()
            .child(self.info.request.url.clone());
        let category = select(
            self,
            "category",
            label.clone(),
            |this| {
                let s = this.core.settings.get();
                let all = s
                    .categories
                    .iter()
                    .filter(|c| c.enabled != Some(false) || c.id == this.category)
                    .map(|c| (c.id.clone(), c.name.clone().into()));
                choices(all, &this.category, |w: &mut Self, id, window, cx| {
                    let dir = w.core.settings.get().category_dir(&id);
                    let dir = dir.display().to_string();
                    w.dir.update(cx, |n, cx| n.set_value(dir, window, cx));
                    w.category = id;
                })
            },
            cx,
        )
        .w_full();
        let dir = row()
            .gap_2()
            .child(field(&self.dir, &t, window, cx).flex_1().min_w_0())
            .child(
                button("browse", &t, false)
                    .w(px(36.))
                    .px_0()
                    .child(icon("folder_open", 16., t.text))
                    .on_click(cx.listener(|this, _, window, cx| this.browse(window, cx))),
            );
        let remember = row()
            .id("remember")
            .gap(px(10.))
            .text_size(px(13.))
            .child(check(&t, self.remember))
            .child(div().truncate().child(format!("Always save {label} here")))
            .on_click(cx.listener(|this, _, _, cx| {
                this.remember = !this.remember;
                cx.notify();
            }));
        let file = self.name.read(cx).value();
        let body = row()
            .items_start()
            .gap(px(18.))
            .child(
                column()
                    .flex_1()
                    .min_w_0()
                    .child(line("URL", url.into_any_element()))
                    .child(line(
                        "File name",
                        field(&self.name, &t, window, cx).into_any_element(),
                    ))
                    .child(line("Category", category.into_any_element()))
                    .child(line("Save to", dir.into_any_element()))
                    .child(line("", remember.into_any_element()))
                    .child(line(
                        "Description",
                        field(&self.note, &t, window, cx).into_any_element(),
                    )),
            )
            .child(self.preview(&file));
        let foot = row()
            .child(
                button("later", &t, false)
                    .child(icon("text_bullet_list_square", 16., t.text))
                    .child("Download later")
                    .on_click(cx.listener(|this, _, window, cx| this.submit(true, window, cx))),
            )
            .child(div().flex_1())
            .child(
                button("start", &t, true)
                    .child(icon("arrow_download", 16., t.on_accent))
                    .child("Start download")
                    .on_click(cx.listener(|this, _, window, cx| this.submit(false, window, cx))),
            )
            .child(
                button("cancel", &t, false)
                    .min_w(px(96.))
                    .child("Cancel")
                    .on_click(|_, window, _| window.remove_window()),
            );
        frame("Download file info", body, foot, &t, window)
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| {
                match e.keystroke.key.as_str() {
                    "escape" if this.menu.take().is_some() => cx.notify(),
                    "escape" => window.remove_window(),
                    "enter" if this.focus.is_focused(window) => this.submit(false, window, cx),
                    _ => {}
                }
            }))
    }
}

// ---------- the progress of one download ----------
pub struct ProgressWindow {
    core: Arc<Shell>,
    theme: Theme,
    item: View,
    details: bool,
    focus: FocusHandle,
}

pub fn open_progress(
    core: Arc<Shell>,
    item: View,
    cx: &mut App,
) -> Task<gpui_kit::Result<Open<ProgressWindow>>> {
    open(
        &item.file_name.clone(),
        (WIDE, LOW),
        false,
        cx,
        move |window, cx| {
            let focus = cx.focus_handle();
            window.focus(&focus, cx);
            ProgressWindow {
                theme: look::apply(&core.settings, window, cx),
                core,
                item,
                details: false,
                focus,
            }
        },
    )
}

impl ProgressWindow {
    pub fn look(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.theme = look::apply(&self.core.settings, window, cx);
        cx.notify();
    }

    /// None: the download is not in the list any more.
    pub fn show(&mut self, item: Option<View>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(item) = item else {
            window.remove_window();
            return;
        };
        if item.status == Status::Completed && self.details {
            self.details = false;
            window.resize(size(px(WIDE), px(LOW)));
        }
        window.set_window_title(&title_of(&item));
        self.item = item;
        cx.notify();
    }

    fn status(&self) -> String {
        match self.item.status {
            Status::Downloading => "Receiving data…".into(),
            Status::Connecting => "Connecting…".into(),
            Status::Merging => "Merging video and audio…".into(),
            Status::Queued => "Waiting in queue".into(),
            Status::Paused => "Paused".into(),
            Status::Completed => "Completed".into(),
            Status::Error if self.item.error.is_empty() => "Error: failed".into(),
            Status::Error => format!("Error: {}", self.item.error),
        }
    }

    fn done(&self) -> AnyElement {
        let t = self.theme;
        let v = &self.item;
        let small = |s: String| {
            div()
                .max_w_full()
                .truncate()
                .text_size(px(12.))
                .text_color(t.text_3)
                .child(s)
        };
        column()
            .flex_1()
            .items_center()
            .justify_center()
            .gap(px(6.))
            .child(
                row()
                    .justify_center()
                    .size(px(52.))
                    .rounded_full()
                    .bg(t.success.opacity(0.18))
                    .child(icon("checkmark_circle_f", 28., t.success)),
            )
            .child(
                div()
                    .max_w_full()
                    .truncate()
                    .text_size(px(18.))
                    .line_height(px(24.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(name(&v.file_name)),
            )
            .child(small(v.save_path.display().to_string()))
            .child(small(format!(
                "{} · finished {}",
                bytes(v.size),
                date(v.completed_at)
            )))
            .into_any_element()
    }

    fn live(&self) -> AnyElement {
        let t = self.theme;
        let v = &self.item;
        let (known, p, busy) = (v.size > 0.0, percent(v), is_active(v.status));
        let dash = |s: String, or: &str| if s.is_empty() { or.to_string() } else { s };
        let big = div()
            .relative()
            .h(px(8.))
            .flex_none()
            .rounded(px(4.))
            .overflow_hidden()
            .bg(t.track);
        let waits = busy && (!known || v.status != Status::Downloading);
        let color = match v.status {
            Status::Paused | Status::Queued => t.caution,
            Status::Error => t.critical,
            _ => t.accent,
        };
        let big = if waits {
            big.child(busy_bar(&t, &v.id))
        } else {
            big.child(
                div()
                    .h_full()
                    .rounded(px(4.))
                    .bg(color)
                    .w(gpui_kit::relative(p as f32 / 100.)),
            )
        };
        let fact = |label: &'static str, value: String| {
            column()
                .flex_1()
                .min_w_0()
                .px(px(10.))
                .py_2()
                .rounded(px(6.))
                .border_1()
                .border_color(t.stroke)
                .bg(t.card)
                .child(
                    div()
                        .text_size(px(11.))
                        .line_height(px(15.))
                        .text_color(t.text_3)
                        .child(label),
                )
                .child(
                    div()
                        .truncate()
                        .text_size(px(13.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(value),
                )
        };
        let s = self.core.settings.get();
        let category = s
            .categories
            .iter()
            .find(|c| c.id == v.category)
            .or_else(|| s.categories.last());
        column()
            .child(
                row().gap_3().mb_3().child(tile(category, 40.)).child(
                    column()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .truncate()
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
            .child(big)
            .child(
                row()
                    .justify_between()
                    .gap_4()
                    .my(px(10.))
                    .child(
                        div()
                            .flex_none()
                            .text_size(px(26.))
                            .line_height(px(30.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(if known {
                                format!("{p:.1}%")
                            } else {
                                bytes(v.downloaded)
                            }),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_size(px(13.))
                            .text_color(if v.status == Status::Error {
                                t.critical
                            } else {
                                t.text_2
                            })
                            .child(self.status()),
                    ),
            )
            .child(
                row()
                    .gap(px(10.))
                    .child(fact("Downloaded", bytes(v.downloaded)))
                    .child(fact(
                        "File size",
                        if known {
                            bytes(v.size)
                        } else {
                            "Unknown".into()
                        },
                    ))
                    .child(fact(
                        "Transfer rate",
                        if busy {
                            dash(speed(v.speed), "0 B/s")
                        } else {
                            "—".into()
                        },
                    ))
                    .child(fact(
                        "Time left",
                        if v.status == Status::Downloading {
                            dash(eta(v.eta), "Calculating…")
                        } else {
                            "—".into()
                        },
                    )),
            )
            .when(self.details, |d| d.child(self.parts()))
            .into_any_element()
    }

    /// What every connection does.
    fn parts(&self) -> impl IntoElement {
        let t = self.theme;
        let v = &self.item;
        let resume = match (v.kind, v.resumable) {
            (Kind::Media, _) => "Media engine (yt-dlp)",
            (_, true) => "Resume supported",
            _ => "Resume not supported",
        };
        let line = |a: String, b: String, c: String, color| {
            row()
                .flex_none()
                .gap_2()
                .px_2()
                .py_1()
                .border_b_1()
                .border_color(t.stroke)
                .text_size(px(12.))
                .line_height(px(16.))
                .text_color(color)
                .child(div().flex_none().w(px(36.)).child(a))
                .child(div().flex_1().child(b))
                .child(div().flex_1().child(c))
        };
        let single = vec![line(
            "1".into(),
            bytes(v.downloaded),
            if v.kind == Kind::Media {
                "Handled by the media engine".into()
            } else {
                "Single connection".into()
            },
            t.text,
        )];
        let each = v
            .segments
            .iter()
            .enumerate()
            .map(|(i, [from, at, to, live])| {
                let does = if *at >= to - 1e-9 {
                    "Completed"
                } else if *live > 0.0 {
                    "Receiving data…"
                } else if is_active(v.status) {
                    "Waiting"
                } else {
                    "Paused"
                };
                let (got, all) = ((at - from) * v.size, (to - from) * v.size);
                line(
                    (i + 1).to_string(),
                    format!("{} / {}", bytes(got.round()), bytes(all.round())),
                    does.into(),
                    t.text,
                )
            });
        column()
            .mt(px(14.))
            .child(
                row()
                    .justify_between()
                    .text_size(px(12.))
                    .text_color(t.text_2)
                    .child("Start positions and progress by connection")
                    .child(resume),
            )
            .child(segments(v, &t).my_2())
            .child(line(
                "N.".into(),
                "Downloaded".into(),
                "Info".into(),
                t.text_3,
            ))
            .child(
                column()
                    .id("connections")
                    .h(px(158.))
                    .overflow_y_scroll()
                    .children(if v.segments.is_empty() {
                        single
                    } else {
                        each.collect()
                    }),
            )
    }

    fn act(&mut self, what: &str, window: &mut Window, cx: &mut Context<Self>) {
        let v = &self.item;
        let runs = is_active(v.status) || v.status == Status::Queued;
        let m = &self.core.manager;
        match what {
            "details" => {
                self.details = !self.details;
                let h = if self.details { HIGH } else { LOW };
                window.resize(size(px(WIDE), px(h)));
                cx.notify();
                return;
            }
            "toggle" if runs => return m.pause(&v.id),
            "toggle" => return m.start(&v.id),
            "cancel" if is_active(v.status) => m.pause(&v.id),
            "open" if v.save_path.exists() => cx.open_with_system(&v.save_path),
            "folder" if v.save_path.exists() => cx.reveal_path(&v.save_path),
            "open" | "folder" => cx.open_with_system(&v.dir),
            _ => {}
        }
        window.remove_window();
    }
}

fn title_of(v: &View) -> String {
    match v.status {
        Status::Completed => format!("Download complete — {}", v.file_name),
        _ if v.size > 0.0 => format!("{:.0}% {}", percent(v), v.file_name),
        _ => v.file_name.clone(),
    }
}

impl Render for ProgressWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let v = &self.item;
        let done = v.status == Status::Completed;
        let act = |id: &'static str, mark: &'static str, label: &'static str, accent: bool| {
            let color = if accent { t.on_accent } else { t.text };
            button(id, &t, accent)
                .min_w(px(112.))
                .when(!mark.is_empty(), |d| d.child(icon(mark, 16., color)))
                .child(label)
                .on_click(cx.listener(move |this, _, window, cx| this.act(id, window, cx)))
        };
        let foot = if done {
            row()
                .child(act("folder", "folder_open", "Open folder", false))
                .child(div().flex_1())
                .child(act("open", "open", "Open", true))
                .child(act("close", "", "Close", false))
        } else {
            let details = if self.details {
                "Hide details"
            } else {
                "Show details"
            };
            let (mark, label) = match v.status {
                s if is_active(s) || s == Status::Queued => ("pause", "Pause"),
                Status::Error => ("play", "Retry"),
                _ => ("play", "Resume"),
            };
            row()
                .child(act("details", "chevron_down", details, false))
                .child(div().flex_1())
                .child(act("toggle", mark, label, false))
                .child(act("cancel", "", "Cancel", false))
        };
        let body = if done { self.done() } else { self.live() };
        frame(title_of(v), body, foot, &t, window)
            .track_focus(&self.focus)
            .on_key_down(|e: &KeyDownEvent, window, _| {
                if e.keystroke.key == "escape" {
                    window.remove_window();
                }
            })
    }
}

// ---------- Connect this browser? ----------
pub struct PairWindow {
    core: Arc<Shell>,
    theme: Theme,
    who: Paired,
    focus: FocusHandle,
}

pub fn open_pair(
    core: Arc<Shell>,
    who: Paired,
    cx: &mut App,
) -> Task<gpui_kit::Result<Open<PairWindow>>> {
    open(
        "Connect a browser",
        (480., 272.),
        true,
        cx,
        move |window, cx| {
            let focus = cx.focus_handle();
            window.focus(&focus, cx);
            // closed without an answer = no
            let (shell, id) = (core.clone(), who.id.clone());
            window.on_window_should_close(cx, move |_, _| {
                shell.pairing.answer(&id, false);
                true
            });
            PairWindow {
                theme: look::apply(&core.settings, window, cx),
                core,
                who,
                focus,
            }
        },
    )
}

impl PairWindow {
    pub fn look(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.theme = look::apply(&self.core.settings, window, cx);
        cx.notify();
    }

    fn answer(&mut self, yes: bool, window: &mut Window) {
        self.core.pairing.answer(&self.who.id, yes);
        self.core.tell(crate::shell::Command::StateChanged);
        window.remove_window();
    }
}

impl Render for PairWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let origin = if self.who.origin.is_empty() {
            "unknown"
        } else {
            &self.who.origin
        };
        let body = column()
            .gap_2()
            .pt(px(6.))
            .child(
                div()
                    .text_size(px(18.))
                    .line_height(px(26.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(format!("Connect {} to ODM?", self.who.browser)),
            )
            .child(
                div()
                    .text_size(px(13.))
                    .text_color(t.text_2)
                    .child("The ODM extension wants to send downloads to this app. Choose Allow only if you have just installed or updated the ODM extension. You are asked once per browser."),
            )
            .child(
                div()
                    .truncate()
                    .text_size(px(12.))
                    .text_color(t.text_3)
                    .child(format!("Extension: {origin}")),
            );
        let answer = |id: &'static str, yes: bool| {
            button(id, &t, false)
                .min_w(px(112.))
                .child(id)
                .on_click(cx.listener(move |this, _, window, _| this.answer(yes, window)))
        };
        // Enter alone does nothing here: it must not allow anything
        let foot = row()
            .justify_end()
            .child(answer("Allow", true))
            .child(answer("Block", false));
        frame("Connect a browser", body, foot, &t, window)
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, e: &KeyDownEvent, window, _| {
                if e.keystroke.key == "escape" {
                    this.answer(false, window);
                }
            }))
    }
}
