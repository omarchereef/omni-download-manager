//! The options: general, connections, folders, media engine, browsers, updates and about.
use std::sync::atomic::Ordering::Relaxed;

use gpui_kit::{
    AnyElement, Context, Entity, FontWeight, ScrollHandle, SharedString, Window,
    component::{
        input::{InputEvent, InputState},
        scroll::ScrollableElement,
        slider::{Slider, SliderEvent, SliderState},
    },
    div,
    prelude::*,
    px,
};
use odm_core::{
    FoundBrowser, InstalledExtension, Settings, UpdateState, detect_browsers, install_extension,
};
use serde_json::json;

use super::{
    MainWindow, Tone,
    dialogs::{Dialog, big_logo, tab, text, title},
    schedule::AT_ONCE,
};
use crate::{
    channel::REPO,
    format::{bytes, date},
    platform,
    ui::{
        bar, button, choices, column, field, icon, info_bar, labelled, panel, row, select, switch,
        two_lines,
    },
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    General,
    Connections,
    Folders,
    Engine,
    Browser,
    Updates,
    About,
}

const TABS: [(Tab, &str, &str); 7] = [
    (Tab::General, "settings", "General"),
    (Tab::Connections, "top_speed", "Connections"),
    (Tab::Folders, "folder", "Save locations"),
    (Tab::Engine, "video", "Media engine"),
    (Tab::Browser, "puzzle_piece", "Browser extension"),
    (Tab::Updates, "arrow_sync", "Updates"),
    (Tab::About, "info", "About"),
];

const THEMES: [(&str, &str); 3] = [
    ("system", "Use system setting"),
    ("light", "Light"),
    ("dark", "Dark"),
];

pub struct Options {
    tab: Tab,
    scroll: ScrollHandle,
    root: Entity<InputState>,
    limit: Entity<InputState>,
    retries: Entity<InputState>,
    connections: Entity<SliderState>,
    browsers: Vec<FoundBrowser>,
    /// the last clicks in the browser are the user's
    guide: Option<InstalledExtension>,
}

/// A setting that is on or off.
struct Toggle {
    key: &'static str,
    now: fn(&Settings) -> bool,
    mark: &'static str,
    name: &'static str,
    about: &'static str,
}

const GENERAL: [Toggle; 8] = [
    Toggle {
        key: "confirmNew",
        now: |s| s.confirm_new,
        mark: "window_new",
        name: "Ask before downloading from the browser",
        about: "Shows the “Download file info” window so you can rename or change the folder.",
    },
    Toggle {
        key: "showProgressWindow",
        now: |s| s.show_progress_window,
        mark: "window_new",
        name: "Show a progress window for each download",
        about: "Live progress, speed, time left and connections — like IDM.",
    },
    Toggle {
        key: "closeProgressOnComplete",
        now: |s| s.close_progress_on_complete,
        mark: "dismiss",
        name: "Close the progress window when finished",
        about: "Otherwise it shows “Download complete” with Open / Open folder.",
    },
    Toggle {
        key: "notifyOnComplete",
        now: |s| s.notify_on_complete,
        mark: "checkmark_circle",
        name: "Notify me when a download finishes",
        about: "Windows notification — click it to open the folder.",
    },
    Toggle {
        key: "minimizeToTray",
        now: |s| s.minimize_to_tray,
        mark: "arrow_download",
        name: "Keep running in the system tray",
        about: "Closing the window keeps ODM catching browser downloads.",
    },
    Toggle {
        key: "startWithWindows",
        now: |s| s.start_with_windows,
        mark: "play_circle",
        name: "Start with Windows",
        about: "Starts quietly in the tray.",
    },
    Toggle {
        key: "preventSleep",
        now: |s| s.prevent_sleep,
        mark: "shield_checkmark",
        name: "Keep the PC awake while downloading",
        about: "The PC won’t go to sleep in the middle of a download.",
    },
    Toggle {
        key: "clipboardWatch",
        now: |s| s.clipboard_watch,
        mark: "clipboard_paste",
        name: "Watch the clipboard",
        about: "When you copy a link to a file (zip, mp4, exe…), ODM offers to download it.",
    },
];

const BY_TYPE: Toggle = Toggle {
    key: "useCategoryFolders",
    now: |s| s.use_category_folders,
    mark: "folder",
    name: "Sort into folders by type",
    about: "Videos, Audio, Images, 3D Models, PDF, Documents, Compressed, Programs…",
};

const AUTO_CHECK: Toggle = Toggle {
    key: "autoCheckUpdates",
    now: |s| s.auto_check_updates,
    mark: "arrow_sync",
    name: "Check for updates automatically",
    about: "At start-up and every hour. You’ll get a notification when a new version is out.",
};

const TOOLS: [(&str, &str, &str, &str); 3] = [
    (
        "ytdlp",
        "video",
        "yt-dlp",
        "Finds every quality on a page and downloads streams (HLS, DASH). Update it now and then when a site stops working.",
    ),
    (
        "ffmpeg",
        "branch_fork",
        "FFmpeg",
        "Joins separate video and audio, and converts to MP3.",
    ),
    (
        "deno",
        "globe",
        "Deno",
        "JavaScript runtime that yt-dlp now needs for YouTube.",
    ),
];

const KEYS: [(&str, &str); 7] = [
    ("Ctrl + N", "Add URL"),
    ("Ctrl + V", "Add the copied link"),
    ("Ctrl + F", "Search"),
    ("Ctrl + A", "Select all"),
    ("Space", "Pause / resume"),
    ("Enter", "Open file"),
    ("Delete", "Delete"),
];

impl MainWindow {
    pub fn options(&mut self, tab: Tab, window: &mut Window, cx: &mut Context<Self>) {
        let s = self.core.settings.get().clone();
        let mut input = |v: String| cx.new(|cx| InputState::new(window, cx).default_value(v));
        let (root, limit, retries) = (
            input(s.download_root.clone()),
            input(s.speed_limit_kb.to_string()),
            input(s.retries.to_string()),
        );
        for e in [&root, &limit, &retries] {
            cx.subscribe_in(e, window, |this, _, e: &InputEvent, window, cx| {
                if matches!(e, InputEvent::Blur | InputEvent::PressEnter { .. }) {
                    this.save_typed(window, cx);
                }
            })
            .detach();
        }
        let connections = cx.new(|_| {
            SliderState::new()
                .min(1.)
                .max(32.)
                .step(1.)
                .default_value(s.connections() as f32)
        });
        cx.subscribe(&connections, |this, _, e: &SliderEvent, cx| match e {
            SliderEvent::Change(_) => cx.notify(),
            SliderEvent::Release(v) => this.save(json!({ "connections": v.start() }), cx),
        })
        .detach();
        window.focus(&self.focus, cx);
        self.dialog = Some(Dialog::Options(Box::new(Options {
            tab,
            scroll: ScrollHandle::new(),
            root,
            limit,
            retries,
            connections,
            browsers: detect_browsers(),
            guide: None,
        })));
        cx.notify();
    }

    /// Text is saved when the user is done with a field, and a wrong one shows the old value again.
    fn save_typed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Dialog::Options(o)) = &self.dialog else {
            return;
        };
        let read = |e: &Entity<InputState>| e.read(cx).value().trim().to_string();
        let s = self.core.settings.get().clone();
        let number = |text: String, old: f64, max: f64| {
            text.parse::<f64>()
                .ok()
                .filter(|n| n.is_finite())
                .map_or(old, |n| n.clamp(0.0, max).round())
        };
        let limit = number(read(&o.limit), s.speed_limit_kb, 1e9);
        let retries = number(read(&o.retries), s.retries, 50.0);
        let root = match read(&o.root) {
            r if std::path::Path::new(&r).is_absolute() => r,
            _ => s.download_root.clone(),
        };
        let fields = [
            (o.limit.clone(), limit.to_string()),
            (o.retries.clone(), retries.to_string()),
            (o.root.clone(), root.clone()),
        ];
        for (e, v) in fields {
            if e.read(cx).value() != v.as_str() {
                e.update(cx, |e, cx| e.set_value(v, window, cx));
            }
        }
        if (limit, retries, &root) != (s.speed_limit_kb, s.retries, &s.download_root) {
            let patch = json!({ "speedLimitKB": limit, "retries": retries, "downloadRoot": root });
            self.save(patch, cx);
        }
    }

    pub(super) fn install_tools(&mut self, which: &'static str, cx: &mut Context<Self>) {
        let core = self.core.clone();
        let work = tokio::spawn(async move {
            let push = || core.tell(crate::shell::Command::StateChanged);
            core.tools.install(which, push).await
        });
        cx.spawn(async move |this, cx| {
            let done = work.await.unwrap_or_else(|e| Err(e.to_string()));
            let _ = this.update(cx, |this, cx| match done {
                Ok(()) => this.toast(Tone::Good, "Media engine updated", cx),
                Err(e) => this.toast(Tone::Bad, format!("Install failed: {e}"), cx),
            });
        })
        .detach();
        cx.notify();
    }

    fn install_in(&mut self, id: &str, cx: &mut Context<Self>) {
        let done = install_extension(id, &self.core.resources, &self.core.data);
        match done {
            Ok(r) => {
                let _ = platform::write_clipboard(r.target.display().to_string());
                cx.open_with_system(&r.folder);
                if let Some(Dialog::Options(o)) = &mut self.dialog {
                    o.guide = Some(r);
                    o.scroll.set_offset(Default::default());
                }
            }
            Err(e) => self.toast(Tone::Bad, e, cx),
        }
        cx.notify();
    }

    // ---------- drawing ----------
    fn toggle(&self, o: &Toggle, cx: &mut Context<Self>) -> AnyElement {
        let t = self.theme;
        let on = (o.now)(&self.core.settings.get());
        let key = o.key;
        panel(&t)
            .id(key)
            .child(icon(o.mark, 20., t.text))
            .child(two_lines(o.name, o.about, &t))
            .child(switch(&t, on))
            .on_click(cx.listener(move |this, _, _, cx| {
                let mut patch = serde_json::Map::new();
                patch.insert(key.into(), (!on).into());
                this.save(patch.into(), cx);
            }))
            .into_any_element()
    }

    pub(super) fn draw_options(
        &self,
        o: &Options,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = self.theme;
        let tabs = TABS.map(|(k, mark, label)| {
            tab(label, mark, label, o.tab == k, &t)
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.save_typed(window, cx);
                    window.focus(&this.focus, cx);
                    if let Some(Dialog::Options(o)) = &mut this.dialog {
                        o.tab = k;
                        o.scroll.set_offset(Default::default());
                    }
                    cx.notify();
                }))
                .into_any_element()
        });
        let head = TABS.iter().find(|x| x.0 == o.tab).map_or("", |x| x.2);
        let pane = match o.tab {
            Tab::General => self.pane_general(cx),
            Tab::Connections => self.pane_connections(o, window, cx),
            Tab::Folders => self.pane_folders(o, window, cx),
            Tab::Engine => self.pane_engine(cx),
            Tab::Browser => self.pane_browser(o, cx),
            Tab::Updates => self.pane_updates(cx),
            Tab::About => self.pane_about(cx),
        };
        let pane = pane_frame("pane", &o.scroll)
            .when(o.tab != Tab::About, |d| d.child(title(head).mb(px(14.))))
            .children(pane);
        self.two_parts("Options", tabs.into(), framed(pane, &o.scroll))
    }

    fn pane_general(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let t = self.theme;
        let now = self.core.settings.get().theme.clone();
        let label = THEMES.iter().find(|x| x.0 == now).unwrap_or(&THEMES[0]).1;
        let theme = select(
            self,
            "theme",
            label,
            |this| {
                let now = this.core.settings.get().theme.clone();
                choices(
                    THEMES.map(|(v, l)| (v.to_string(), l.into())),
                    &now,
                    |w: &mut Self, v, _, cx| w.save(json!({ "theme": v }), cx),
                )
            },
            cx,
        );
        let first = panel(&t)
            .child(icon("paint_brush", 20., t.text))
            .child(two_lines(
                "App theme",
                "Follows your Windows setting by default.",
                &t,
            ))
            .child(theme.w(px(170.)))
            .into_any_element();
        std::iter::once(first)
            .chain(GENERAL.iter().map(|o| self.toggle(o, cx)))
            .collect()
    }

    fn pane_connections(
        &self,
        o: &Options,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let t = self.theme;
        let n = o.connections.read(cx).value().start();
        let slider = column()
            .gap_2()
            .child(
                row()
                    .gap_1()
                    .text_size(px(13.))
                    .child("Connections per download:")
                    .child(div().font_weight(FontWeight::BOLD).child(n.to_string())),
            )
            .child(div().py_2().child(Slider::new(&o.connections)))
            .child(
                text(
                    "ODM splits each file into parts and downloads them at the same time, then a free connection takes over half of the slowest part. 8–16 is a good choice.",
                    &t,
                )
                .text_size(px(12.))
                .line_height(px(17.)),
            )
            .mb(px(18.))
            .into_any_element();
        let active = self.core.settings.get().max_active as u32;
        let at_once = select(
            self,
            "max-active",
            active.to_string(),
            |this| {
                let now = this.core.settings.get().max_active as u32;
                choices(
                    AT_ONCE.map(|n| (n, n.to_string().into())),
                    &now,
                    |w: &mut Self, v, _, cx| w.save(json!({ "maxActive": v }), cx),
                )
            },
            cx,
        );
        let rest = row()
            .items_end()
            .gap_2()
            .child(labelled("Downloads at the same time", at_once.w_full()).flex_1())
            .child(
                labelled(
                    "Speed limit (KB/s, 0 = none)",
                    field(&o.limit, &t, window, cx),
                )
                .flex_1(),
            )
            .child(labelled("Retries per connection", field(&o.retries, &t, window, cx)).flex_1())
            .into_any_element();
        vec![slider, rest]
    }

    fn pane_folders(
        &self,
        o: &Options,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let t = self.theme;
        let root = labelled(
            "Main download folder",
            row()
                .gap_2()
                .child(field(&o.root, &t, window, cx).flex_1().min_w_0())
                .child(
                    button("browse-root", &t, false)
                        .child(icon("folder_open", 16., t.text))
                        .child("Browse")
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.choose_folder(window, cx, |this, path, window, cx| {
                                if let Some(Dialog::Options(o)) = &this.dialog {
                                    let path = path.display().to_string();
                                    o.root
                                        .clone()
                                        .update(cx, |n, cx| n.set_value(path, window, cx));
                                    this.save_typed(window, cx);
                                }
                            })
                        })),
                )
                .child(
                    button("open-root", &t, false)
                        .w(px(36.))
                        .px_0()
                        .child(icon("open", 16., t.text))
                        .on_click(cx.listener(|this, _, _, cx| {
                            let root = this.core.settings.get().download_root.clone();
                            this.open_folder(root.as_ref(), cx);
                        })),
                ),
        )
        .mb(px(14.));
        let edit = panel(&t)
            .child(icon("library", 24., t.text))
            .child(two_lines(
                "Folders, file types and custom categories",
                "Add categories from the library (Photoshop, Blender, Unity, Movies, Music…) or make your own.",
                &t,
            ))
            .child(
                button("manage", &t, true)
                    .h(px(28.))
                    .child(icon("edit", 16., t.on_accent))
                    .child("Manage categories")
                    .on_click(cx.listener(|this, _, window, cx| this.edit_categories(window, cx))),
            );
        vec![
            root.into_any_element(),
            self.toggle(&BY_TYPE, cx),
            heading("Categories").into_any_element(),
            edit.into_any_element(),
        ]
    }

    fn pane_engine(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let t = self.theme;
        let s = self.core.tools.status();
        let mut all = vec![
            text(
                "To catch videos and audio from YouTube and thousands of other sites in every quality, ODM uses these free open-source tools. They are downloaded once into ODM’s own folder (about 200 MB in total).",
                &t,
            )
            .mb(px(14.))
            .into_any_element(),
        ];
        for (key, mark, name, about) in TOOLS {
            let have = s[key] == true;
            let line = panel(&t)
                .child(icon(mark, 24., t.text))
                .child(two_lines(name, about, &t));
            let install = |label: &'static str| {
                button(format!("install-{key}"), &t, !have)
                    .h(px(28.))
                    .child(label)
                    .on_click(cx.listener(move |this, _, _, cx| this.install_tools(key, cx)))
            };
            all.push(if s["busy"][key] == true {
                let p = s["progress"][key].as_f64().unwrap_or(0.0);
                let part = column()
                    .flex_none()
                    .w(px(150.))
                    .gap_1()
                    .child(bar(&t, p, t.accent))
                    .child(
                        text(format!("{:.0}%", p * 100.0), &t)
                            .text_size(px(11.))
                            .line_height(px(14.)),
                    );
                line.child(part).into_any_element()
            } else if have {
                line.child(
                    row()
                        .flex_none()
                        .gap_1()
                        .text_color(t.success)
                        .child(icon("checkmark_circle_f", 16., t.success))
                        .child("Installed"),
                )
                .child(install("Update"))
                .into_any_element()
            } else {
                line.child(install("Install")).into_any_element()
            });
        }
        let missing = TOOLS.iter().any(|x| s[x.0] != true);
        all.push(
            row()
                .gap_2()
                .mt(px(14.))
                .when(missing, |d| {
                    d.child(
                        button("install-all", &t, true)
                            .child(icon("arrow_download", 16., t.on_accent))
                            .child("Install everything")
                            .on_click(cx.listener(|this, _, _, cx| this.install_tools("all", cx))),
                    )
                })
                .child(
                    button("tools-folder", &t, false)
                        .child(icon("folder_open", 16., t.text))
                        .child("Open tools folder")
                        .on_click(cx.listener(|this, _, _, cx| {
                            let dir = this.core.tools.dir().to_path_buf();
                            this.open_folder(&dir, cx);
                        })),
                )
                .into_any_element(),
        );
        all
    }

    fn pane_browser(&self, o: &Options, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let t = self.theme;
        let port = match self.core.port.load(Relaxed) {
            0 => 6812,
            p => p,
        };
        let mut all = vec![
            text(
                format!("The extension catches downloads, shows a download button on videos and audio, a small icon on images and a 3D-model finder. It talks to ODM on 127.0.0.1:{port}."),
                &t,
            )
            .mb(px(14.))
            .into_any_element(),
        ];
        if let Some(r) = &o.guide {
            let firefox = r.engine == "firefox";
            let first = match (r.launched, firefox) {
                (true, true) => format!("1. Firefox opened {}", r.page),
                (true, false) => format!("1. The extensions page just opened: {}", r.page),
                _ => format!("1. Open {} and go to {}", r.name, r.page),
            };
            let steps: [SharedString; 3] = if firefox {
                [
                    first.into(),
                    "2. Click “Load Temporary Add-on…”".into(),
                    "3. Paste the path (already copied) and pick manifest.json. Firefox removes temporary add-ons when it restarts.".into(),
                ]
            } else {
                [
                    first.into(),
                    "2. Turn on “Developer mode”".into(),
                    "3. Click “Load unpacked” and paste the folder path (already copied):".into(),
                ]
            };
            let path = r.target.display().to_string();
            all.push(
                info_bar("info", false, &t)
                    .mb(px(14.))
                    .child(
                        column()
                            .flex_1()
                            .min_w_0()
                            .gap_1()
                            .child(
                                div()
                                    .font_weight(FontWeight::BOLD)
                                    .child(format!("Almost done — finish in {}", r.name)),
                            )
                            .children(steps.map(|s| text(s, &t)))
                            .child(
                                row()
                                    .gap_2()
                                    .mt_1()
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .truncate()
                                            .px_2()
                                            .py_1()
                                            .rounded(px(4.))
                                            .bg(t.hover)
                                            .text_size(px(12.))
                                            .child(path.clone()),
                                    )
                                    .child(
                                        button("copy-path", &t, false)
                                            .h(px(28.))
                                            .child(icon("copy", 16., t.text))
                                            .child("Copy")
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                let _ = platform::write_clipboard(path.clone());
                                                this.toast(Tone::Good, "Path copied", cx);
                                            })),
                                    ),
                            ),
                    )
                    .into_any_element(),
            );
        }
        for b in &o.browsers {
            let id = b.id;
            let about = if b.installed {
                "Installed on this PC"
            } else {
                "Not found on this PC"
            };
            let color = if b.installed { t.on_accent } else { t.text };
            all.push(
                panel(&t)
                    .child(icon("globe", 24., t.text))
                    .child(two_lines(b.name, about, &t))
                    .child(
                        button(format!("into-{id}"), &t, b.installed)
                            .h(px(28.))
                            .child(icon("puzzle_piece", 16., color))
                            .child("Install extension")
                            .on_click(cx.listener(move |this, _, _, cx| this.install_in(id, cx))),
                    )
                    .into_any_element(),
            );
        }
        let mut names: Vec<_> = self
            .core
            .settings
            .get()
            .paired_browsers
            .iter()
            .map(|p| p.browser.clone())
            .collect();
        names.sort();
        names.dedup();
        if !names.is_empty() {
            all.push(
                panel(&t)
                    .child(icon("shield_checkmark", 24., t.text))
                    .child(two_lines("Connected browsers", names.join(", "), &t))
                    .child(
                        button("unpair", &t, false)
                            .h(px(28.))
                            .child("Disconnect all")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.core.pairing.clear();
                                let what = "Browsers disconnected. ODM asks again the next time one connects.";
                                this.toast(Tone::Good, what, cx);
                            })),
                    )
                    .into_any_element(),
            );
        }
        all
    }

    fn pane_updates(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let t = self.theme;
        let u: UpdateState = self.core.updater.state();
        let new = u.latest.as_ref().map_or("", |l| l.version.as_str());
        let part = u.progress * 100.0;
        let line = match u.status {
            "checking" => "Checking GitHub for a new version…".into(),
            "uptodate" => format!(
                "You're up to date — ODM {} is the latest version.",
                u.current
            ),
            "none" => "No release has been published on GitHub yet.".into(),
            "available" => format!("ODM {new} is available. You have {}.", u.current),
            "downloading" => format!("Downloading ODM {new}… {part:.0}%"),
            "installing" => "Installing — ODM will restart in a moment.".into(),
            "error" => format!("Couldn’t check for updates: {}", u.error),
            _ => "ODM can check GitHub for new versions.".into(),
        };
        let mark = match u.status {
            "available" => "arrow_download",
            "uptodate" => "checkmark_circle_f",
            _ => "arrow_sync",
        };
        let checked = if u.checked_at > 0 {
            format!(" · last checked {}", date(u.checked_at))
        } else {
            String::new()
        };
        let busy = matches!(u.status, "checking" | "downloading" | "installing");
        let asset = u.latest.as_ref().and_then(|l| l.asset.as_ref());
        let act = match asset.filter(|_| u.status == "available") {
            Some(a) => button("update", &t, true)
                .child(icon("arrow_download", 16., t.on_accent))
                .child(format!("Update ({})", bytes(a.size as f64)))
                .on_click(cx.listener(|this, _, _, cx| this.install_update(cx))),
            None => button("check", &t, false)
                .when(busy, |d| d.opacity(0.5))
                .child(icon("arrow_sync", 16., t.text))
                .child("Check now")
                .on_click(cx.listener(|this, _, _, _| {
                    let u = this.core.updater.clone();
                    tokio::spawn(async move { u.check().await });
                })),
        };
        let mut all = vec![
            panel(&t)
                .child(icon(mark, 24., t.accent))
                .child(
                    two_lines(line, format!("Current version {}{checked}", u.current), &t)
                        .when(u.status == "downloading", |d| {
                            d.child(div().mt_2().child(bar(&t, u.progress, t.accent)))
                        }),
                )
                .child(act)
                .into_any_element(),
        ];
        if let Some(l) = u.latest.filter(|_| u.status == "available") {
            let notes = if l.notes.is_empty() {
                "No release notes.".to_string()
            } else {
                l.notes
            };
            all.push(heading(format!("What's new in {}", l.name)).into_any_element());
            all.push(
                panel(&t)
                    .child(column().flex_1().min_w_0().text_size(px(13.)).children(
                        notes.lines().map(|l| {
                            text(l.trim_start_matches(['#', ' ']).replace("**", ""), &t)
                                .min_h(px(8.))
                        }),
                    ))
                    .into_any_element(),
            );
        }
        all.push(self.toggle(&AUTO_CHECK, cx));
        all
    }

    fn pane_about(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let t = self.theme;
        let github = format!("https://github.com/{REPO}");
        let keys = KEYS.iter().map(|(key, what)| {
            row()
                .text_size(px(13.))
                .child(div().w(px(110.)).text_color(t.text_3).child(*key))
                .child(*what)
        });
        vec![
            row()
                .gap(px(18.))
                .mb(px(18.))
                .child(big_logo(72.))
                .child(
                    column()
                        .child(title("Omni Download Manager"))
                        .child(text(
                            format!(
                                "Version {} · created by Omar Chereef",
                                env!("CARGO_PKG_VERSION")
                            ),
                            &t,
                        )),
                )
                .into_any_element(),
            text(
                "Fast multi-connection downloads, smart folders, a scheduler and browser integration, in a Windows 11 style app. Free and open source.",
                &t,
            )
            .into_any_element(),
            row()
                .gap_2()
                .mt(px(14.))
                .child(
                    button("about-support", &t, true)
                        .child(icon("heart_f", 16., t.on_accent))
                        .child("Support ODM")
                        .on_click(cx.listener(|this, _, _, cx| this.thank(cx))),
                )
                .child(
                    button("about-github", &t, false)
                        .child(icon("star", 16., t.text))
                        .child("GitHub")
                        .on_click(move |_, _, cx| cx.open_url(&github)),
                )
                .into_any_element(),
            heading("Built with").into_any_element(),
            text(
                "Rust · GPUI · yt-dlp · FFmpeg · Deno · Fluent UI System Icons (MIT)",
                &t,
            )
            .text_size(px(13.))
            .into_any_element(),
            heading("Keyboard shortcuts").into_any_element(),
            column().gap_1().children(keys).into_any_element(),
        ]
    }
}

pub fn heading(s: impl Into<SharedString>) -> gpui_kit::Div {
    div()
        .mt(px(18.))
        .mb_2()
        .font_weight(FontWeight::SEMIBOLD)
        .child(s.into())
}

/// The right side of a dialog with tabs, which scrolls by itself.
pub fn pane_frame(id: &'static str, scroll: &ScrollHandle) -> gpui_kit::Stateful<gpui_kit::Div> {
    column()
        .id(id)
        .size_full()
        .px(px(26.))
        .py(px(22.))
        .track_scroll(scroll)
        .overflow_y_scroll()
}

pub fn framed(pane: impl IntoElement, scroll: &ScrollHandle) -> AnyElement {
    div()
        .relative()
        .flex_1()
        .min_w_0()
        .h_full()
        .child(pane)
        .vertical_scrollbar(scroll)
        .into_any_element()
}
