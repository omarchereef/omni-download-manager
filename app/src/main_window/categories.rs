//! The user's categories: their order, their folders and which files belong to them.
use gpui_kit::{
    AnyElement, Context, Div, Entity, FontWeight, ScrollHandle, SharedString, Window,
    component::input::{InputEvent, InputState},
    div,
    prelude::*,
    px,
};
use odm_core::{Category, category_library, now_ms};
use serde_json::json;

use super::{
    MainWindow, Tone,
    dialogs::{Dialog, tab, text, title},
    options::{framed, heading, pane_frame},
};
use crate::{
    theme::parse,
    ui::{button, chip, column, field, icon, icon_button, labelled, panel, row, tile, tip},
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Mine,
    Library,
    New,
}

pub struct Editor {
    page: Page,
    scroll: ScrollHandle,
    library: Vec<Category>,
    icons: Vec<String>,
    colors: Vec<String>,
    form: Option<Box<Form>>,
}

struct Form {
    c: Category,
    new: bool,
    name: Entity<InputState>,
    badge: Entity<InputState>,
    folder: Entity<InputState>,
    ext: Entity<InputState>,
    min: Entity<InputState>,
    max: Entity<InputState>,
}

fn extensions(c: &Category) -> String {
    let first: Vec<_> = c.ext.iter().take(8).map(|e| format!(".{e}")).collect();
    let more = c.ext.len().saturating_sub(8);
    let mut s = first.join(" ");
    if more > 0 {
        s += &format!(" +{more}");
    }
    if let Some(n) = c.min_mb {
        s += &format!(" · ≥ {n} MB");
    }
    if let Some(n) = c.max_mb {
        s += &format!(" · ≤ {n} MB");
    }
    s
}

/// The user's own come before the built-in ones: they are more specific.
fn insert(list: &mut Vec<Category>, c: Category) {
    let at = list.iter().position(|x| x.core).unwrap_or(list.len());
    list.insert(at, c);
}

/// "*.PSD, .ai psb" → psd, ai, psb
fn read_extensions(s: &str) -> Vec<String> {
    s.split(|c: char| c.is_whitespace() || c == ',' || c == ';')
        .map(|x| {
            x.trim_start_matches('*')
                .trim_start_matches('.')
                .to_lowercase()
        })
        .filter(|x| !x.is_empty())
        .collect()
}

impl MainWindow {
    pub(super) fn edit_categories(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        let mut all = category_library();
        let words = |v: serde_json::Value| serde_json::from_value(v).unwrap_or_default();
        self.dialog = Some(Dialog::Categories(Editor {
            page: Page::Mine,
            scroll: ScrollHandle::new(),
            library: serde_json::from_value(all["library"].take()).unwrap_or_default(),
            icons: words(all["icons"].take()),
            colors: words(all["colors"].take()),
            form: None,
        }));
        cx.notify();
    }

    fn change_categories(&mut self, f: impl FnOnce(&mut Vec<Category>), cx: &mut Context<Self>) {
        f(&mut self.categories);
        self.save(json!({ "categories": self.categories }), cx);
        self.arrange(cx);
    }

    fn category_page(
        &mut self,
        page: Page,
        edit: Option<Category>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let form = (page == Page::New).then(|| {
            let new = edit.is_none();
            let c = edit.unwrap_or_else(|| Category {
                id: format!("c{:x}", now_ms()),
                icon: "star".into(),
                color: "#5b6ef5".into(),
                enabled: Some(true),
                ..Category::default()
            });
            let mut input = |v: String, hint: &'static str| {
                let e = cx.new(|cx| {
                    InputState::new(window, cx)
                        .placeholder(hint)
                        .default_value(v)
                });
                cx.subscribe(&e, |_, _, e: &InputEvent, cx| {
                    if matches!(e, InputEvent::Change) {
                        cx.notify();
                    }
                })
                .detach();
                e
            };
            let number = |n: Option<f64>| n.map(|n| n.to_string()).unwrap_or_default();
            Box::new(Form {
                name: input(c.name.clone(), "e.g. Client projects"),
                badge: input(c.badge.clone().unwrap_or_default(), "PSD"),
                folder: input(
                    c.folder.clone(),
                    "Folder name inside Downloads, or a full path",
                ),
                ext: input(c.ext.join(", "), "psd, psb, ai"),
                min: input(number(c.min_mb), "any"),
                max: input(number(c.max_mb), "any"),
                c,
                new,
            })
        });
        // the field that was in use is gone: the keyboard belongs to the window again
        window.focus(&self.focus, cx);
        if let Some(Dialog::Categories(e)) = &mut self.dialog {
            e.page = page;
            e.form = form;
            e.scroll.set_offset(Default::default());
        }
        cx.notify();
    }

    fn save_category(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Dialog::Categories(Editor { form: Some(f), .. })) = &self.dialog else {
            return;
        };
        let read = |e: &Entity<InputState>| e.read(cx).value().trim().to_string();
        let mut c = f.c.clone();
        let new = f.new;
        c.name = read(&f.name);
        let badge: String = read(&f.badge).to_uppercase().chars().take(5).collect();
        c.badge = (!badge.is_empty()).then_some(badge);
        c.folder = match read(&f.folder) {
            s if s.is_empty() => c.name.clone(),
            s => s,
        };
        if c.id != "other" {
            c.ext = read_extensions(&read(&f.ext));
            let number = |e| read(e).parse::<f64>().ok().filter(|n| *n >= 0.0);
            c.min_mb = number(&f.min);
            c.max_mb = number(&f.max);
        }
        if c.name.is_empty() {
            self.toast(Tone::Bad, "Give the category a name", cx);
            return;
        }
        if c.id != "other" && c.ext.is_empty() {
            self.toast(Tone::Bad, "Add at least one file extension", cx);
            return;
        }
        let done = if new {
            format!("“{}” created", c.name)
        } else {
            "Category saved".into()
        };
        self.change_categories(
            |list| match list.iter_mut().find(|x| x.id == c.id) {
                Some(old) => *old = c,
                None => insert(list, c),
            },
            cx,
        );
        self.toast(Tone::Good, done, cx);
        self.category_page(Page::Mine, None, window, cx);
    }

    // ---------- drawing ----------
    pub(super) fn draw_categories(
        &self,
        e: &Editor,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = self.theme;
        let mut tabs: Vec<_> = [
            (Page::Mine, "text_bullet_list_square", "My categories"),
            (Page::Library, "library", "Library"),
            (Page::New, "add_circle", "New category"),
        ]
        .map(|(p, mark, label)| {
            tab(label, mark, label, e.page == p, &t)
                .on_click(
                    cx.listener(move |this, _, window, cx| this.category_page(p, None, window, cx)),
                )
                .into_any_element()
        })
        .into();
        tabs.push(
            div()
                .mx_3()
                .mt(px(18.))
                .text_size(px(12.))
                .line_height(px(17.))
                .text_color(t.text_3)
                .child("The most specific category wins: a .psd goes to “Photoshop” when you have it, otherwise to “Images”.")
                .into_any_element(),
        );
        let pane = pane_frame("categories", &e.scroll);
        let pane = match (e.page, &e.form) {
            (Page::New, Some(f)) => self.page_form(pane, e, f, window, cx),
            (Page::Library, _) => self.page_library(pane, e, cx),
            _ => self.page_mine(pane, cx),
        };
        self.two_parts("Categories", tabs, framed(pane, &e.scroll))
    }

    fn page_mine(
        &self,
        pane: gpui_kit::Stateful<Div>,
        cx: &mut Context<Self>,
    ) -> gpui_kit::Stateful<Div> {
        let t = self.theme;
        let last = self.categories.len().saturating_sub(2);
        type Act = fn(&mut Vec<Category>, usize);
        let lines = self.categories.iter().enumerate().map(|(i, c)| {
            let other = c.id == "other";
            let hidden = c.enabled == Some(false);
            let act = |name: &'static str, mark: &'static str, on: bool, act: Act| {
                icon_button(format!("{name}-{i}"), mark, &t)
                    .tooltip(tip(name, t))
                    .when(!on, |d| d.opacity(0.35))
                    .when(on, |d| {
                        d.on_click(cx.listener(move |this, _, _, cx| {
                            this.change_categories(|list| act(list, i), cx)
                        }))
                    })
            };
            let about = if other {
                format!("{} · everything else", c.folder)
            } else {
                format!("{} · {}", c.folder, extensions(c))
            };
            let edit = c.clone();
            panel(&t)
                .py(px(9.))
                .when(hidden, |d| d.opacity(0.55))
                .child(tile(Some(c), 40.))
                .child(
                    column()
                        .flex_1()
                        .min_w_0()
                        .child(
                            row()
                                .gap_2()
                                .child(
                                    div()
                                        .truncate()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(c.name.clone()),
                                )
                                .when(!c.core, |d| d.child(chip("Custom", &t, false))),
                        )
                        .child(text(about, &t).text_size(px(12.)).truncate()),
                )
                .child(
                    row()
                        .flex_none()
                        .when(!other, |d| {
                            d.child(act("Move up", "arrow_up", i > 0, |l, i| l.swap(i, i - 1)))
                                .child(act("Move down", "arrow_down", i < last, |l, i| {
                                    l.swap(i, i + 1)
                                }))
                                .child(act(
                                    if hidden { "Show" } else { "Hide" },
                                    if hidden { "eye_off" } else { "eye" },
                                    true,
                                    |l, i| l[i].enabled = Some(l[i].enabled == Some(false)),
                                ))
                        })
                        .child(
                            icon_button(format!("edit-{i}"), "edit", &t)
                                .tooltip(tip("Edit", t))
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.category_page(Page::New, Some(edit.clone()), window, cx)
                                })),
                        )
                        .when(!c.core, |d| {
                            d.child(act("Remove", "delete", true, |l, i| {
                                l.remove(i);
                            }))
                        }),
                )
        });
        pane.child(title("My categories"))
            .child(
                text(
                    "Shown in the sidebar in this order. Hide the ones you don't need, or add more from the library.",
                    &t,
                )
                .mb(px(14.))
                .text_size(px(13.)),
            )
            .children(lines)
    }

    fn page_library(
        &self,
        pane: gpui_kit::Stateful<Div>,
        e: &Editor,
        cx: &mut Context<Self>,
    ) -> gpui_kit::Stateful<Div> {
        let t = self.theme;
        let mut groups: Vec<&str> = vec![];
        for c in &e.library {
            let g = c.group.as_deref().unwrap_or("");
            if !groups.contains(&g) {
                groups.push(g);
            }
        }
        let card = |c: &Category| {
            let has = self.categories.iter().any(|x| x.id == c.id);
            let add = c.clone();
            panel(&t)
                .mb_0()
                .w(px(286.))
                .px_3()
                .py(px(10.))
                .gap_3()
                .child(tile(Some(c), 40.))
                .child(
                    column()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .truncate()
                                .text_size(px(13.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(c.name.clone()),
                        )
                        .child(
                            text(extensions(c), &t)
                                .truncate()
                                .text_size(px(11.))
                                .text_color(t.text_3),
                        ),
                )
                .child(
                    button(format!("add-{}", c.id), &t, !has)
                        .h(px(28.))
                        .when(has, |d| d.opacity(0.5))
                        .child(if has { "Added" } else { "Add" })
                        .when(!has, |d| {
                            d.on_click(cx.listener(move |this, _, _, cx| {
                                let c = Category {
                                    group: None,
                                    enabled: Some(true),
                                    core: false,
                                    ..add.clone()
                                };
                                let name = c.name.clone();
                                this.change_categories(|list| insert(list, c), cx);
                                let text = format!(
                                    "“{name}” added — new {name} files go to its own folder"
                                );
                                this.toast(Tone::Good, text, cx);
                            }))
                        }),
                )
        };
        let parts: Vec<_> = groups
            .iter()
            .map(|g| {
                let members = e
                    .library
                    .iter()
                    .filter(|c| c.group.as_deref().unwrap_or("") == *g);
                column()
                    .flex_none()
                    .child(heading(g.to_string()))
                    .child(row().flex_wrap().gap(px(6.)).children(members.map(card)))
            })
            .collect();
        pane.child(title("Library"))
            .child(
                text(
                    "Ready-made categories for designers, 3D artists, game developers, musicians and more. Add one and its files get their own folder.",
                    &t,
                )
                .text_size(px(13.)),
            )
            .children(parts)
    }

    fn page_form(
        &self,
        pane: gpui_kit::Stateful<Div>,
        e: &Editor,
        f: &Form,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> gpui_kit::Stateful<Div> {
        let t = self.theme;
        let other = f.c.id == "other";
        let badge = f.badge.read(cx).value().trim().to_uppercase();
        let preview = Category {
            badge: Some(badge.chars().take(5).collect()),
            ..f.c.clone()
        };
        type Act = fn(&mut Category, String);
        let change = |act: Act, v: String| {
            cx.listener(move |this, _: &gpui_kit::ClickEvent, _, cx| {
                if let Some(Dialog::Categories(Editor { form: Some(f), .. })) = &mut this.dialog {
                    act(&mut f.c, v.clone());
                }
                cx.notify();
            })
        };
        let icons: Vec<_> = e
            .icons
            .iter()
            .map(|n| {
                let on = *n == f.c.icon;
                row()
                    .id(SharedString::from(n.clone()))
                    .justify_center()
                    .size(px(36.))
                    .rounded(px(6.))
                    .border_1()
                    .border_color(if on { t.accent } else { t.stroke })
                    .bg(if on { t.accent.opacity(0.1) } else { t.card })
                    .hover(|s| s.bg(t.card_hover))
                    .child(icon(n, 20., if on { t.accent } else { t.text_2 }))
                    .on_click(change(|c, v| c.icon = v, n.clone()))
            })
            .collect();
        let colors: Vec<_> = e
            .colors
            .iter()
            .map(|n| {
                let on = *n == f.c.color;
                row()
                    .id(SharedString::from(n.clone()))
                    .justify_center()
                    .size(px(28.))
                    .rounded_full()
                    .border_2()
                    .border_color(if on {
                        t.text
                    } else {
                        gpui_kit::transparent_black()
                    })
                    .child(div().size(px(20.)).rounded_full().bg(parse(n)))
                    .on_click(change(|c, v| c.color = v, n.clone()))
            })
            .collect();
        let folder = row()
            .gap_2()
            .child(field(&f.folder, &t, window, cx).flex_1().min_w_0())
            .child(
                button("category-folder", &t, false)
                    .w(px(36.))
                    .px_0()
                    .child(icon("folder_open", 16., t.text))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.choose_folder(window, cx, |this, path, window, cx| {
                            if let Some(Dialog::Categories(Editor { form: Some(f), .. })) =
                                &this.dialog
                            {
                                let path = path.display().to_string();
                                f.folder.update(cx, |n, cx| n.set_value(path, window, cx));
                            }
                        })
                    })),
            );
        pane.gap(px(14.))
            .child(title(if f.new { "New category" } else { "Edit category" }))
            .child(
                row()
                    .flex_none()
                    .items_start()
                    .gap(px(18.))
                    .child(div().pt(px(24.)).child(tile(Some(&preview), 48.)))
                    .child(
                        column()
                            .flex_1()
                            .min_w_0()
                            .gap(px(14.))
                            .child(
                                row()
                                    .gap_2()
                                    .child(
                                        labelled("Name", field(&f.name, &t, window, cx))
                                            .flex_1()
                                            .min_w_0(),
                                    )
                                    .child(
                                        labelled(
                                            "Badge (optional)",
                                            field(&f.badge, &t, window, cx),
                                        )
                                        .w(px(120.)),
                                    ),
                            )
                            .child(labelled("Folder", folder)),
                    ),
            )
            .when(!other, |d| {
                d.child(
                    labelled("File extensions", field(&f.ext, &t, window, cx))
                        .flex_none()
                        .child(
                            text(
                                "Separate with commas. A file goes to the most specific matching category.",
                                &t,
                            )
                            .text_size(px(12.))
                            .text_color(t.text_3),
                        ),
                )
                .child(
                    row()
                        .flex_none()
                        .gap_2()
                        .child(
                            labelled("Only files bigger than (MB)", field(&f.min, &t, window, cx))
                                .w(px(200.)),
                        )
                        .child(
                            labelled("Only files smaller than (MB)", field(&f.max, &t, window, cx))
                                .w(px(200.)),
                        ),
                )
            })
            .child(labelled("Icon", row().flex_wrap().gap_1().children(icons)).flex_none())
            .child(labelled("Color", row().flex_wrap().gap(px(6.)).children(colors)).flex_none())
            .child(
                row()
                    .flex_none()
                    .gap_2()
                    .child(
                        button("save-category", &t, true)
                            .child(icon("checkmark", 16., t.on_accent))
                            .child(if f.new { "Create category" } else { "Save" })
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.save_category(window, cx)
                            })),
                    )
                    .child(button("back", &t, false).child("Cancel").on_click(cx.listener(
                        |this, _, window, cx| this.category_page(Page::Mine, None, window, cx),
                    ))),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extensions_are_read_as_people_type_them() {
        assert_eq!(read_extensions("*.PSD, .ai  psb;"), ["psd", "ai", "psb"]);
        let c = Category {
            ext: vec!["mkv".into()],
            min_mb: Some(700.0),
            ..Category::default()
        };
        assert_eq!(extensions(&c), ".mkv · ≥ 700 MB");
    }
}
