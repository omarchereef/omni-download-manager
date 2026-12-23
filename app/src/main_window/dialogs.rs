//! Questions that are asked inside the main window.
use gpui_kit::{
    AnyElement, Context, Entity, FontWeight, MouseButton, SharedString, Window,
    component::input::{Input, InputEvent, InputState},
    deferred, div,
    prelude::*,
    px,
};
use odm_core::{Described, NewDownload, Status};

use super::{
    MainWindow, Tone,
    draw::{button, icon, row},
};
use crate::{
    format::{bytes, name},
    platform,
};

pub enum Link {
    Empty,
    Checking,
    Known(Box<Described>),
    Wrong,
}

pub enum Dialog {
    Url {
        address: Entity<InputState>,
        link: Link,
    },
    Delete {
        ids: Vec<String>,
        files: bool,
    },
    DeleteCompleted,
    Rename {
        id: String,
        name: Entity<InputState>,
    },
}

fn is_web(s: &str) -> bool {
    (s.starts_with("http://") || s.starts_with("https://")) && !s.contains(char::is_whitespace)
}

impl MainWindow {
    pub(super) fn ask_url(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let copied = platform::read_clipboard().trim().to_string();
        let start = if is_web(&copied) {
            copied
        } else {
            String::new()
        };
        let address = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("https://example.com/file.zip")
                .default_value(start)
        });
        address.update(cx, |a, cx| a.focus(window, cx));
        cx.subscribe(&address, |this, _, e: &InputEvent, cx| match e {
            InputEvent::Change => this.check_link(cx),
            InputEvent::PressEnter { .. } => this.add(false, cx),
            _ => {}
        })
        .detach();
        self.dialog = Some(Dialog::Url {
            address,
            link: Link::Empty,
        });
        self.check_link(cx);
    }

    fn check_link(&mut self, cx: &mut Context<Self>) {
        let Some(Dialog::Url { address, link }) = &mut self.dialog else {
            return;
        };
        let (asked, url) = (
            address.downgrade(),
            address.read(cx).value().trim().to_string(),
        );
        cx.notify();
        if !is_web(&url) {
            *link = if url.is_empty() {
                Link::Empty
            } else {
                Link::Wrong
            };
            return;
        }
        *link = Link::Checking;
        let core = self.core.clone();
        cx.spawn(async move |this, cx| {
            // people type a link letter by letter
            cx.background_executor()
                .timer(std::time::Duration::from_millis(250))
                .await;
            let still = |cx: &gpui_kit::App| {
                asked
                    .upgrade()
                    .is_some_and(|a| a.read(cx).value().trim() == url)
            };
            if !cx.update(|cx| still(cx)) {
                return;
            }
            let d = NewDownload {
                url: url.clone(),
                ..NewDownload::default()
            };
            let Ok(found) = tokio::spawn(async move { core.describe(d, true).await }).await else {
                return;
            };
            let _ = this.update(cx, |this, cx| {
                if still(cx)
                    && let Some(Dialog::Url { link, .. }) = &mut this.dialog
                {
                    *link = Link::Known(Box::new(found));
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn add(&mut self, later: bool, cx: &mut Context<Self>) {
        let Some(Dialog::Url {
            link: Link::Known(d),
            ..
        }) = &self.dialog
        else {
            return;
        };
        let request = NewDownload {
            queue: later,
            start: Some(!later),
            ..d.request.clone()
        };
        self.dialog = None;
        if let Err(e) = self.core.manager.add(request) {
            self.toast(Tone::Bad, e, cx);
        }
        cx.notify();
    }

    pub(super) fn ask_delete(&mut self, ids: Vec<String>) {
        if !ids.is_empty() {
            self.dialog = Some(Dialog::Delete { ids, files: false });
        }
    }

    pub(super) fn ask_delete_completed(&mut self, cx: &mut Context<Self>) {
        self.dialog = Some(Dialog::DeleteCompleted);
        cx.notify();
    }

    pub(super) fn ask_name(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(v) = self.items.get(id) else { return };
        let old = v.file_name.clone();
        let name = cx.new(|cx| InputState::new(window, cx).default_value(old));
        name.update(cx, |n, cx| n.focus(window, cx));
        cx.subscribe(&name, |this, _, e: &InputEvent, cx| {
            if matches!(e, InputEvent::PressEnter { .. }) {
                this.agree(cx);
            }
        })
        .detach();
        self.dialog = Some(Dialog::Rename {
            id: id.into(),
            name,
        });
    }

    /// The main button of the open question.
    fn agree(&mut self, cx: &mut Context<Self>) {
        match self.dialog.take() {
            Some(d @ Dialog::Url { .. }) => {
                self.dialog = Some(d);
                self.add(false, cx);
            }
            Some(Dialog::Delete { ids, files }) => {
                self.selected.clear();
                let m = self.core.manager.clone();
                let n = ids.len();
                let work = tokio::spawn(async move { m.remove(&ids, files).await });
                cx.spawn(async move |this, cx| {
                    let errors = work.await.unwrap_or_default();
                    let _ = this.update(cx, |this, cx| {
                        if !errors.is_empty() {
                            let text =
                                format!("Some files could not be deleted: {}", errors.join(", "));
                            this.toast(Tone::Bad, text, cx);
                        } else if files {
                            let what = if n > 1 {
                                format!("{n} files")
                            } else {
                                "the file".into()
                            };
                            this.toast(Tone::Good, format!("Moved {what} to the Recycle Bin"), cx);
                        }
                    });
                })
                .detach();
            }
            Some(Dialog::DeleteCompleted) => {
                let m = self.core.manager.clone();
                tokio::spawn(async move { m.remove_completed().await });
            }
            Some(Dialog::Rename { id, name }) => {
                let name = name.read(cx).value();
                if let Err(e) = self.core.manager.rename(&id, name.trim()) {
                    self.toast(Tone::Bad, e, cx);
                }
            }
            None => {}
        }
        cx.notify();
    }

    fn field(&self, state: &Entity<InputState>) -> impl IntoElement {
        let t = &self.theme;
        div()
            .relative()
            .h(px(32.))
            .flex()
            .items_center()
            .rounded(px(4.))
            .border_1()
            .border_color(t.control_stroke)
            .bg(t.control)
            .child(Input::new(state).appearance(false))
            .child(
                div()
                    .absolute()
                    .bottom_0()
                    .left(px(2.))
                    .right(px(2.))
                    .h(px(2.))
                    .bg(t.accent),
            )
    }

    pub(super) fn dialog(&self, dialog: &Dialog, cx: &mut Context<Self>) -> AnyElement {
        let t = self.theme;
        let body = div().flex().flex_col().gap_3().p_6();
        let title = |s: String| {
            div()
                .text_size(px(20.))
                .line_height(px(28.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(s)
        };
        let text = |s: String| div().text_color(t.text_2).child(s);
        let (body, yes, ready) = match dialog {
            Dialog::Url { address, link } => {
                let about = match link {
                    Link::Empty => div().into_any_element(),
                    Link::Checking => text("Checking the link…".into()).into_any_element(),
                    Link::Wrong => text("Enter a link that starts with http:// or https://".into())
                        .into_any_element(),
                    Link::Known(d) => {
                        let size = if d.request.size > 0.0 {
                            bytes(d.request.size)
                        } else {
                            "Unknown size".into()
                        };
                        let resume = if d.resumable == Some(true) {
                            "Resume supported"
                        } else {
                            "No resume support"
                        };
                        div()
                            .flex()
                            .flex_col()
                            .gap_3()
                            .when_some(d.probe_error.clone(), |b, e| {
                                b.child(
                                    row().gap_3().child(icon("warning", 16., t.caution)).child(text(format!(
                                        "Couldn’t check this link ({e}). You can still try to download it."
                                    ))),
                                )
                            })
                            .child(
                                row()
                                    .gap(px(14.))
                                    .p(px(14.))
                                    .rounded(px(6.))
                                    .border_1()
                                    .border_color(t.stroke)
                                    .bg(t.layer_alt)
                                    .child(self.tile_of(&d.request.category, 48.))
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .child(
                                                div()
                                                    .truncate()
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .child(name(&d.request.file_name)),
                                            )
                                            .child(
                                                div()
                                                    .truncate()
                                                    .text_size(px(12.))
                                                    .text_color(t.text_2)
                                                    .child(format!("{size} · {resume}")),
                                            )
                                            .child(
                                                div()
                                                    .truncate()
                                                    .text_size(px(12.))
                                                    .text_color(t.text_3)
                                                    .child(d.request.dir.clone()),
                                            ),
                                    ),
                            )
                            .into_any_element()
                    }
                };
                let body = body
                    .child(title("Add URL".into()))
                    .child(self.field(address))
                    .child(about);
                (body, "Download", matches!(link, Link::Known(_)))
            }
            Dialog::Delete { ids, files } => {
                let list: Vec<_> = ids.iter().filter_map(|id| self.items.get(id)).collect();
                let (head, what) = match list.as_slice() {
                    [one] => ("Delete download?".to_string(), name(&one.file_name)),
                    _ => (
                        format!("Delete {} downloads?", list.len()),
                        "The selected items".into(),
                    ),
                };
                let done = list.iter().any(|v| v.status == Status::Completed);
                let body = body
                    .child(title(head))
                    .child(text(format!(
                        "{what} will be removed from the list. Unfinished parts are always cleaned up."
                    )))
                    .when(done, |b| {
                        b.child(
                            row()
                                .id("files")
                                .gap(px(10.))
                                .child(
                                    row()
                                        .justify_center()
                                        .size(px(20.))
                                        .rounded(px(4.))
                                        .border_1()
                                        .border_color(if *files { t.accent } else { t.text_2 })
                                        .bg(if *files { t.accent } else { t.control })
                                        .when(*files, |d| d.child(icon("checkmark", 14., t.on_accent))),
                                )
                                .child("Also delete the downloaded files from disk")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    if let Some(Dialog::Delete { files, .. }) = &mut this.dialog {
                                        *files = !*files;
                                    }
                                    cx.notify();
                                })),
                        )
                    });
                (body, "Delete", true)
            }
            Dialog::DeleteCompleted => {
                let what = "They will be removed from the list. Files stay on your disk.";
                (
                    body.child(title("Delete completed downloads?".into()))
                        .child(text(what.into())),
                    "Delete",
                    true,
                )
            }
            Dialog::Rename { name, .. } => (
                body.child(title("Rename".into())).child(self.field(name)),
                "Rename",
                true,
            ),
        };
        let later = matches!(dialog, Dialog::Url { .. });
        let foot = row()
            .gap_2()
            .px_6()
            .py_5()
            .bg(t.bg)
            .border_t_1()
            .border_color(t.stroke)
            .when(later, |d| {
                d.child(
                    button("later", &t, false)
                        .when(!ready, |b| b.opacity(0.5))
                        .child(icon("text_bullet_list_square", 16., t.text))
                        .child("Download later")
                        .on_click(cx.listener(|this, _, _, cx| this.add(true, cx))),
                )
            })
            .child(div().flex_1())
            .child(
                button(SharedString::from(yes), &t, true)
                    .min_w(px(120.))
                    .when(!ready, |b| b.opacity(0.5))
                    .child(yes)
                    .on_click(cx.listener(|this, _, _, cx| this.agree(cx))),
            )
            .child(
                button("cancel", &t, false)
                    .min_w(px(120.))
                    .child("Cancel")
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.dialog = None;
                        window.focus(&this.focus, cx);
                        cx.notify();
                    })),
            );
        deferred(
            row()
                .absolute()
                .inset_0()
                .occlude()
                .justify_center()
                .bg(t.smoke)
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(
                    div()
                        .w(px(560.))
                        .rounded(px(8.))
                        .overflow_hidden()
                        .bg(t.card_solid)
                        .border_1()
                        .border_color(t.stroke_strong)
                        .shadow_xl()
                        .child(body)
                        .child(foot),
                ),
        )
        .with_priority(1)
        .into_any_element()
    }
}
