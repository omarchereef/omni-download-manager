//! "Add URL": checks a link, and lets the user choose the name, the folder or the quality of a video.
use std::time::Duration;

use gpui_kit::{
    AnyElement, App, Context, Entity, FontWeight, Window,
    component::input::{InputEvent, InputState},
    div,
    prelude::*,
    px,
};
use odm_core::{Described, Kind, Media, NewDownload};

use super::{
    MainWindow, Tone,
    dialogs::{Dialog, text, title},
};
use crate::{
    format::{bytes, eta, name},
    platform,
    ui::{button, chip, choices, column, field, icon, info_bar, labelled, panel, row, select},
};

enum Link {
    Empty,
    Wrong,
    /// what is going on
    Busy(&'static str),
    Known(Box<Described>),
    /// what a web page offers, and the chosen quality
    Media(Box<Media>, Option<usize>),
    NoMedia(String),
}

pub struct AddUrl {
    address: Entity<InputState>,
    link: Link,
    name: Entity<InputState>,
    dir: Entity<InputState>,
    category: String,
    /// an answer to an older question is not shown
    turn: usize,
}

fn is_web(s: &str) -> bool {
    (s.starts_with("http://") || s.starts_with("https://")) && !s.contains(char::is_whitespace)
}

impl AddUrl {
    fn ready(&self) -> bool {
        matches!(self.link, Link::Known(_) | Link::Media(_, Some(_)))
    }

    fn url(&self, cx: &App) -> String {
        self.address.read(cx).value().trim().to_string()
    }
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
        let heard = |this: &mut Self,
                     _: &Entity<InputState>,
                     e: &InputEvent,
                     window: &mut Window,
                     cx: &mut Context<Self>| match e {
            InputEvent::Change => this.check_link(window, cx),
            InputEvent::PressEnter { .. } => this.add(false, window, cx),
            _ => {}
        };
        cx.subscribe_in(&address, window, heard).detach();
        self.dialog = Some(Dialog::Url(AddUrl {
            address,
            link: Link::Empty,
            name: cx.new(|cx| InputState::new(window, cx)),
            dir: cx.new(|cx| InputState::new(window, cx)),
            category: String::new(),
            turn: 0,
        }));
        self.check_link(window, cx);
    }

    /// The open dialog, unless it asked something else since `turn`.
    fn adding(&mut self, turn: usize) -> Option<&mut AddUrl> {
        match &mut self.dialog {
            Some(Dialog::Url(d)) if d.turn == turn => Some(d),
            _ => None,
        }
    }

    fn check_link(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Dialog::Url(d)) = &mut self.dialog else {
            return;
        };
        let url = d.url(cx);
        d.turn += 1;
        let turn = d.turn;
        cx.notify();
        if !is_web(&url) {
            d.link = if url.is_empty() {
                Link::Empty
            } else {
                Link::Wrong
            };
            return;
        }
        d.link = Link::Busy("Checking the link…");
        let core = self.core.clone();
        cx.spawn_in(window, async move |this, cx| {
            // people type a link letter by letter
            cx.background_executor()
                .timer(Duration::from_millis(300))
                .await;
            if !this
                .update(cx, |this, _| this.adding(turn).is_some())
                .unwrap_or(false)
            {
                return;
            }
            let d = NewDownload {
                url,
                ..NewDownload::default()
            };
            let Ok(found) = tokio::spawn(async move { core.describe(d, true).await }).await else {
                return;
            };
            let _ = this.update_in(cx, |this, window, cx| {
                let Some(d) = this.adding(turn) else { return };
                let r = &found.request;
                d.category.clone_from(&r.category);
                let (name, dir) = (r.file_name.clone(), r.dir.clone());
                d.name.update(cx, |n, cx| n.set_value(name, window, cx));
                d.dir.update(cx, |n, cx| n.set_value(dir, window, cx));
                d.link = Link::Known(Box::new(found));
                cx.notify();
            });
        })
        .detach();
    }

    fn find_media(&mut self, cx: &mut Context<Self>) {
        let Some(Dialog::Url(d)) = &mut self.dialog else {
            return;
        };
        let url = d.url(cx);
        d.turn += 1;
        let turn = d.turn;
        d.link = Link::Busy("Analyzing the page for media… this can take a few seconds.");
        let core = self.core.clone();
        let work = tokio::spawn(async move { core.probe_media(&url).await });
        cx.spawn(async move |this, cx| {
            let Ok(found) = work.await else { return };
            let _ = this.update(cx, |this, cx| {
                let Some(d) = this.adding(turn) else { return };
                d.link = match found {
                    Ok(m) if m.formats.is_empty() => {
                        Link::NoMedia("No downloadable media found on this page".into())
                    }
                    Ok(m) => Link::Media(Box::new(m), None),
                    Err(e) => Link::NoMedia(e),
                };
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn add(&mut self, later: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Dialog::Url(d)) = &self.dialog else {
            return;
        };
        let request = match &d.link {
            Link::Known(known) => {
                let typed = d.name.read(cx).value().trim().to_string();
                NewDownload {
                    file_name: if typed.is_empty() {
                        known.request.file_name.clone()
                    } else {
                        typed
                    },
                    dir: d.dir.read(cx).value().trim().to_string(),
                    category: d.category.clone(),
                    ..known.request.clone()
                }
            }
            Link::Media(m, Some(i)) => {
                let f = &m.formats[*i];
                let page = if m.source.is_empty() {
                    d.url(cx)
                } else {
                    m.source.clone()
                };
                NewDownload {
                    kind: if f.direct { Kind::Http } else { Kind::Media },
                    url: if f.direct { f.url.clone() } else { page },
                    format_id: f.id.clone(),
                    convert: f.convert.clone(),
                    ext: f.ext.clone(),
                    file_name: format!("{}.{}", m.title, f.ext),
                    size: f.size,
                    description: f.label.clone(),
                    height: f.height,
                    kind_hint: f.kind.into(),
                    category: if f.kind == "audio" { "audio" } else { "video" }.into(),
                    thumbnail: m.thumbnail.clone(),
                    ..NewDownload::default()
                }
            }
            _ => return,
        };
        let request = NewDownload {
            queue: later,
            start: Some(!later),
            ..request
        };
        self.close_dialog(window, cx);
        match self.core.add(request) {
            Ok(()) if later => self.toast(Tone::Good, "Added to the main queue", cx),
            Ok(()) => {}
            Err(e) => self.toast(Tone::Bad, e, cx),
        }
    }

    fn set_category(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        let dir = self.core.settings.get().category_dir(&id);
        if let Some(Dialog::Url(d)) = &mut self.dialog {
            d.category = id;
            let dir = dir.display().to_string();
            d.dir.update(cx, |n, cx| n.set_value(dir, window, cx));
        }
    }

    pub(super) fn draw_add(
        &self,
        d: &AddUrl,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> (AnyElement, AnyElement) {
        let t = self.theme;
        let about = match &d.link {
            Link::Empty => div().into_any_element(),
            Link::Busy(what) => text(*what, &t).py_3().into_any_element(),
            Link::Wrong => info_bar("warning", true, &t)
                .child("Enter a link that starts with http:// or https://")
                .into_any_element(),
            Link::NoMedia(e) => info_bar("warning", true, &t)
                .child(div().flex_1().min_w_0().child(e.clone()))
                .into_any_element(),
            Link::Known(known) => self.draw_file(d, known, window, cx),
            Link::Media(m, chosen) => self.draw_media(m, *chosen, cx),
        };
        let body = column()
            .id("add-body")
            .gap_3()
            .p_6()
            .min_h_0()
            .overflow_y_scroll()
            .child(title("Add URL"))
            .child(field(&d.address, &t, window, cx))
            .child(about)
            .into_any_element();
        let later = button("later", &t, false)
            .when(!d.ready(), |b| b.opacity(0.5))
            .child(icon("text_bullet_list_square", 16., t.text))
            .child("Download later")
            .on_click(cx.listener(|this, _, window, cx| this.add(true, window, cx)))
            .into_any_element();
        let foot = self.foot(Some(later), "Download", d.ready(), Some("Cancel"), cx);
        (body, foot)
    }

    fn draw_file(
        &self,
        d: &AddUrl,
        known: &Described,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = self.theme;
        let r = &known.request;
        let size = if r.size > 0.0 {
            bytes(r.size)
        } else {
            "Unknown size".into()
        };
        let resume = if known.resumable == Some(true) {
            "Resume supported"
        } else {
            "No resume support"
        };
        let kind = if r.mime.is_empty() {
            String::new()
        } else {
            format!(" · {}", r.mime)
        };
        let page = r.mime.contains("text/html") || known.probe_error.is_some();
        let category = self
            .category(&d.category)
            .map_or("Other".to_string(), |c| c.name.clone());
        let typed = d.name.read(cx).value();
        column()
            .gap_3()
            .when_some(known.probe_error.clone(), |b, e| {
                let text = format!(
                    "Couldn’t check this link ({e}). You can still try to download it."
                );
                b.child(info_bar("warning", true, &t).child(div().flex_1().min_w_0().child(text)))
            })
            .child(
                panel(&t)
                    .mb_0()
                    .child(self.tile_of(&d.category, 48.))
                    .child(
                        column()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .truncate()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(name(&typed)),
                            )
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(12.))
                                    .text_color(t.text_2)
                                    .child(format!("{size} · {resume}{kind}")),
                            ),
                    ),
            )
            .when(page, |b| {
                b.child(
                    info_bar("video", false, &t)
                        .items_center()
                        .child(div().flex_1().min_w_0().child(
                            "This link looks like a web page. ODM can look for videos or audio on it.",
                        ))
                        .child(
                            button("find-media", &t, false)
                                .h(px(28.))
                                .child("Find media")
                                .on_click(cx.listener(|this, _, _, cx| this.find_media(cx))),
                        ),
                )
            })
            .child(labelled("File name", field(&d.name, &t, window, cx)))
            .child(
                row()
                    .items_end()
                    .gap_2()
                    .child(labelled(
                        "Category",
                        select(
                            self,
                            "add-category",
                            category,
                            |this| {
                                let Some(Dialog::Url(d)) = &this.dialog else {
                                    return vec![];
                                };
                                choices(this.category_names(&d.category), &d.category, Self::set_category)
                            },
                            cx,
                        )
                        .w(px(170.)),
                    ))
                    .child(
                        labelled("Save to", field(&d.dir, &t, window, cx))
                            .flex_1()
                            .min_w_0(),
                    )
                    .child(
                        button("browse", &t, false)
                            .w(px(36.))
                            .px_0()
                            .child(icon("folder_open", 16., t.text))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.choose_folder(window, cx, |this, path, window, cx| {
                                    if let Some(Dialog::Url(d)) = &this.dialog {
                                        let path = path.display().to_string();
                                        d.dir.update(cx, |n, cx| n.set_value(path, window, cx));
                                    }
                                })
                            })),
                    ),
            )
            .into_any_element()
    }

    /// The categories in use, and the one with this id even if it is hidden.
    pub(super) fn category_names(&self, also: &str) -> Vec<(String, gpui_kit::SharedString)> {
        self.categories
            .iter()
            .filter(|c| c.enabled != Some(false) || c.id == also)
            .map(|c| (c.id.clone(), c.name.clone().into()))
            .collect()
    }

    fn draw_media(&self, m: &Media, chosen: Option<usize>, cx: &mut Context<Self>) -> AnyElement {
        let t = self.theme;
        let long = if m.duration > 0.0 {
            format!(" · {}", eta(m.duration))
        } else {
            String::new()
        };
        let lines = m.formats.iter().enumerate().map(|(i, f)| {
            let on = chosen == Some(i);
            let mark = if f.kind == "audio" {
                "music_note_2"
            } else {
                "video"
            };
            let kind = format!(
                "{}{}",
                f.ext.to_uppercase(),
                if f.convert.is_empty() {
                    ""
                } else {
                    " · converted"
                }
            );
            row()
                .id(("format", i))
                .flex_none()
                .gap_3()
                .px_3()
                .py_2()
                .rounded(px(6.))
                .border_1()
                .border_color(if on { t.accent } else { t.stroke })
                .bg(if on { t.accent.opacity(0.1) } else { t.card })
                .when(!on, |d| d.hover(|s| s.bg(t.card_hover)))
                .child(icon(mark, 20., t.text_2))
                .child(
                    column()
                        .flex_1()
                        .min_w_0()
                        .child(
                            row()
                                .gap_2()
                                .child(
                                    div()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(f.label.clone()),
                                )
                                .when(!f.tag.is_empty(), |d| {
                                    d.child(chip(f.tag.clone(), &t, false))
                                }),
                        )
                        .child(text(kind, &t).text_size(px(12.))),
                )
                .when(f.size > 0.0, |d| {
                    let about = if f.approx { "≈ " } else { "" };
                    d.child(text(format!("{about}{}", bytes(f.size)), &t).text_size(px(12.)))
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(Dialog::Url(AddUrl {
                        link: Link::Media(_, chosen),
                        ..
                    })) = &mut this.dialog
                    {
                        *chosen = Some(i);
                    }
                    cx.notify();
                }))
        });
        column()
            .gap_3()
            .child(
                panel(&t).mb_0().child(self.tile_of("video", 48.)).child(
                    column()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .truncate()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(m.title.clone()),
                        )
                        .child(text(format!("{}{long}", m.extractor), &t).text_size(px(12.))),
                ),
            )
            .child(
                column()
                    .id("formats")
                    .gap_1()
                    .max_h(px(280.))
                    .overflow_y_scroll()
                    .children(lines),
            )
            .into_any_element()
    }
}
