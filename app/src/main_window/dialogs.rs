//! Questions that are asked inside the main window.
use std::path::PathBuf;

use gpui_kit::{
    AnyElement, Context, Div, Entity, FontWeight, Image, ImageFormat, MouseButton,
    PathPromptOptions, SharedString, Stateful, Window,
    component::input::{InputEvent, InputState},
    deferred, div, img,
    prelude::*,
    px,
};
use odm_core::Status;

use super::{
    MainWindow, Tone, add::AddUrl, categories::Editor, options::Options, options::Tab,
    schedule::Plan,
};
use crate::{
    channel::{REPO, SUPPORT_URL},
    format::name,
    theme::Theme,
    ui::{button, check, column, field, icon, icon_button, row, tip},
};

pub enum Dialog {
    Url(AddUrl),
    Delete {
        ids: Vec<String>,
        files: bool,
    },
    DeleteCompleted,
    Rename {
        id: String,
        name: Entity<InputState>,
    },
    Support,
    /// video downloads need more programs
    Engine,
    Options(Box<Options>),
    Categories(Editor),
    Schedule(Plan),
}

pub fn title(s: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(20.))
        .line_height(px(28.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(s.into())
}

pub fn text(s: impl Into<SharedString>, t: &Theme) -> Div {
    div().text_color(t.text_2).child(s.into())
}

/// A name that can be clicked at the left side of the options.
pub fn tab(
    id: &'static str,
    mark: &str,
    label: &'static str,
    on: bool,
    t: &Theme,
) -> Stateful<Div> {
    let hover = t.hover;
    row()
        .id(id)
        .relative()
        .flex_none()
        .gap_3()
        .h(px(34.))
        .my(px(1.))
        .px_3()
        .rounded(px(4.))
        .hover(move |s| s.bg(hover))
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
        .child(icon(mark, 20., t.text_2))
        .child(label)
}

impl MainWindow {
    // ---------- opening ----------
    pub(super) fn ask_delete(&mut self, ids: Vec<String>) {
        if !ids.is_empty() {
            self.dialog = Some(Dialog::Delete { ids, files: false });
        }
    }

    pub(super) fn ask_delete_completed(&mut self, cx: &mut Context<Self>) {
        self.dialog = Some(Dialog::DeleteCompleted);
        cx.notify();
    }

    pub(super) fn thank(&mut self, cx: &mut Context<Self>) {
        self.dialog = Some(Dialog::Support);
        cx.notify();
    }

    /// Once, on the first start.
    pub(super) fn offer_engine(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.asked_engine || self.core.tools.has_ytdlp() {
            return;
        }
        self.asked_engine = true;
        self.remember();
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(700))
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.dialog.is_none() {
                    this.dialog = Some(Dialog::Engine);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(super) fn ask_name(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(v) = self.items.get(id) else { return };
        let old = v.file_name.clone();
        let name = cx.new(|cx| InputState::new(window, cx).default_value(old));
        name.update(cx, |n, cx| n.focus(window, cx));
        cx.subscribe_in(&name, window, |this, _, e: &InputEvent, window, cx| {
            if matches!(e, InputEvent::PressEnter { .. }) {
                this.agree(window, cx);
            }
        })
        .detach();
        self.dialog = Some(Dialog::Rename {
            id: id.into(),
            name,
        });
    }

    /// Lets the user pick a folder in the window Windows has for it.
    pub(super) fn choose_folder(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, PathBuf, &mut Window, &mut Context<Self>) + 'static,
    ) {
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
                let _ = this.update_in(cx, |this, window, cx| then(this, path, window, cx));
            }
        })
        .detach();
    }

    // ---------- answers ----------
    pub(super) fn close_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.dialog = None;
        self.menu = None;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// The main button of the open question.
    pub(super) fn agree(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.dialog.take() {
            Some(d @ Dialog::Url(_)) => {
                self.dialog = Some(d);
                self.add(false, window, cx);
                return;
            }
            Some(Dialog::Schedule(plan)) => {
                if let Some(back) = self.save_schedule(plan, cx) {
                    self.dialog = Some(Dialog::Schedule(back));
                    return;
                }
            }
            Some(Dialog::Delete { ids, files }) => self.delete(ids, files, cx),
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
            Some(Dialog::Support) => {
                cx.open_url(SUPPORT_URL);
                self.toast(Tone::Good, "Thank you so much! 💜", cx);
            }
            Some(Dialog::Engine) => {
                self.options(Tab::Engine, window, cx);
                self.install_tools("all", cx);
                return;
            }
            Some(Dialog::Options(_) | Dialog::Categories(_)) | None => {}
        }
        self.close_dialog(window, cx);
    }

    fn delete(&mut self, ids: Vec<String>, files: bool, cx: &mut Context<Self>) {
        self.selected.clear();
        for id in &ids {
            self.core
                .tell(crate::shell::Command::CloseProgress(id.clone()));
        }
        let m = self.core.manager.clone();
        let n = ids.len();
        let work = tokio::spawn(async move { m.remove(&ids, files).await });
        cx.spawn(async move |this, cx| {
            let errors = work.await.unwrap_or_default();
            let _ = this.update(cx, |this, cx| {
                if !errors.is_empty() {
                    let text = format!("Some files could not be deleted: {}", errors.join(", "));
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

    // ---------- drawing ----------
    /// The row of buttons under a question: the answer, and a way out.
    pub(super) fn foot(
        &self,
        left: Option<AnyElement>,
        yes: &'static str,
        ready: bool,
        no: Option<&'static str>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = self.theme;
        row()
            .flex_none()
            .gap_2()
            .px_6()
            .py_5()
            .bg(t.bg)
            .border_t_1()
            .border_color(t.stroke)
            .children(left)
            .child(div().flex_1())
            .child(
                button(yes, &t, true)
                    .min_w(px(120.))
                    .when(!ready, |b| b.opacity(0.5))
                    .child(yes)
                    .on_click(cx.listener(|this, _, window, cx| this.agree(window, cx))),
            )
            .children(no.map(|no| {
                button("cancel", &t, false)
                    .min_w(px(120.))
                    .child(no)
                    .on_click(cx.listener(|this, _, window, cx| this.close_dialog(window, cx)))
            }))
            .into_any_element()
    }

    /// A dialog with a list of tabs at its left side.
    pub(super) fn two_parts(
        &self,
        head: &'static str,
        tabs: Vec<AnyElement>,
        pane: AnyElement,
    ) -> AnyElement {
        let t = self.theme;
        row()
            .flex_1()
            .min_h_0()
            .items_start()
            .child(
                column()
                    .flex_none()
                    .w(px(220.))
                    .h_full()
                    .px_2()
                    .py_4()
                    .bg(t.bg)
                    .border_r_1()
                    .border_color(t.stroke)
                    .child(
                        div()
                            .mx_3()
                            .mb(px(14.))
                            .text_size(px(18.))
                            .line_height(px(26.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(head),
                    )
                    .children(tabs),
            )
            .child(pane)
            .into_any_element()
    }

    pub(super) fn draw_dialog(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let t = self.theme;
        let body = || div().flex().flex_col().gap_3().p_6();
        let (body, foot, wide) = match self.dialog.as_ref()? {
            Dialog::Url(d) => {
                let (body, foot) = self.draw_add(d, window, cx);
                (body, foot, false)
            }
            Dialog::Options(o) => (
                self.draw_options(o, window, cx),
                self.foot(None, "Done", true, None, cx),
                true,
            ),
            Dialog::Categories(e) => (
                self.draw_categories(e, window, cx),
                self.foot(None, "Done", true, None, cx),
                true,
            ),
            Dialog::Schedule(p) => {
                let (body, foot) = self.draw_schedule(p, window, cx);
                (body, foot, false)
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
                let body = body()
                    .child(title(head))
                    .child(text(
                        format!("{what} will be removed from the list. Unfinished parts are always cleaned up."),
                        &t,
                    ))
                    .when(done, |b| {
                        b.child(
                            row()
                                .id("files")
                                .gap(px(10.))
                                .child(check(&t, *files))
                                .child("Also delete the downloaded files from disk")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    if let Some(Dialog::Delete { files, .. }) = &mut this.dialog {
                                        *files = !*files;
                                    }
                                    cx.notify();
                                })),
                        )
                    });
                let foot = self.foot(None, "Delete", true, Some("Cancel"), cx);
                (body.into_any_element(), foot, false)
            }
            Dialog::DeleteCompleted => (
                body()
                    .child(title("Delete completed downloads?"))
                    .child(text(
                        "They will be removed from the list. Files stay on your disk.",
                        &t,
                    ))
                    .into_any_element(),
                self.foot(None, "Delete", true, Some("Cancel"), cx),
                false,
            ),
            Dialog::Rename { name, .. } => (
                body()
                    .child(title("Rename"))
                    .child(field(name, &t, window, cx))
                    .into_any_element(),
                self.foot(None, "Rename", true, Some("Cancel"), cx),
                false,
            ),
            Dialog::Engine => (
                body()
                    .child(title("Set up video downloads?"))
                    .child(text(
                        "To download videos and audio from YouTube and other sites in every quality, ODM needs its free media engine (yt-dlp, FFmpeg, Deno — about 200 MB). Normal file downloads work without it.",
                        &t,
                    ))
                    .into_any_element(),
                self.foot(None, "Install now", true, Some("Later"), cx),
                false,
            ),
            Dialog::Support => {
                let star = button("star", &t, false)
                    .child(icon("star", 16., t.text))
                    .child("Star on GitHub")
                    .on_click(|_, _, cx| cx.open_url(&format!("https://github.com/{REPO}")))
                    .into_any_element();
                let body = body()
                    .items_center()
                    .text_center()
                    .child(big_logo(84.))
                    .child(title("Thank you for using ODM 💜"))
                    .child(text(
                        "Omni Download Manager is free and open source. I build it in my spare time — design, code and late nights.",
                        &t,
                    ))
                    .child(text(
                        "If it saves you time, you can support its development with a small tip on Ba9chich. Every bit helps me keep improving it and making new free tools.",
                        &t,
                    ))
                    .child(
                        text("Can't donate? A star on GitHub or sharing ODM with a friend helps a lot too.", &t)
                            .text_size(px(13.)),
                    )
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("— Omar Chereef, creator of ODM"),
                    );
                let foot = self.foot(Some(star), "Support me on Ba9chich", true, Some("Maybe later"), cx);
                (body.into_any_element(), foot, false)
            }
        };
        let room = window.viewport_size();
        let (w, h) = if wide { (860., 620.) } else { (560., 700.) };
        let frame = column()
            .relative()
            .w(px(w).min(room.width - px(48.)))
            .max_h(px(h).min(room.height - px(80.)))
            .when(wide, |d| d.h(px(h).min(room.height - px(80.))))
            .rounded(px(8.))
            .overflow_hidden()
            .bg(t.card_solid)
            .border_1()
            .border_color(t.stroke_strong)
            .shadow_xl()
            .child(body)
            .child(foot)
            .when(wide, |d| {
                d.child(
                    icon_button("close-dialog", "dismiss", &t)
                        .absolute()
                        .top(px(10.))
                        .right(px(10.))
                        .tooltip(tip("Close (Esc)", t))
                        .on_click(cx.listener(|this, _, window, cx| this.close_dialog(window, cx))),
                )
            });
        // Its own id keeps its buttons apart from the ones behind it: two "Delete" buttons with one
        // id share their state, and the one behind swallowed every click.
        let all = row()
            .id("dialog")
            .absolute()
            .inset_0()
            .occlude()
            .justify_center()
            .bg(t.smoke)
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(frame);
        Some(deferred(all).with_priority(1).into_any_element())
    }
}

pub fn big_logo(side: f32) -> impl IntoElement {
    use std::sync::{Arc, LazyLock};
    static LOGO: LazyLock<Arc<Image>> = LazyLock::new(|| {
        let png = include_bytes!("../../../assets/icon.png");
        Arc::new(Image::from_bytes(ImageFormat::Png, png.to_vec()))
    });
    img(LOGO.clone()).size(px(side)).flex_none()
}
