//! The main window: categories, the list of downloads and its commands.
mod add;
mod categories;
mod dialogs;
mod draw;
pub mod options;
mod schedule;

use std::{
    collections::{HashMap, HashSet},
    path::Path,
    sync::Arc,
    time::Duration,
};

use dialogs::Dialog;
use gpui_kit::{
    Context, Entity, FocusHandle, KeyDownEvent, Modifiers, Pixels, Point, ScrollHandle,
    ScrollStrategy, SharedString, Subscription, UniformListScrollHandle, Window,
    component::input::{InputEvent, InputState},
    point,
    prelude::*,
    px,
};
use odm_core::{Category, Status, View, ext_of};

use crate::{
    format::percent,
    look, platform,
    shell::{Command, Shell},
    theme::Theme,
    thumbs::{HasThumbs, Thumbs},
    ui::{HasMenu, Line, Menu},
    view::ListView,
};

pub fn is_active(s: Status) -> bool {
    matches!(
        s,
        Status::Downloading | Status::Connecting | Status::Merging
    )
}

/// The groups of the side bar that are not categories: id, name, icon.
const GROUPS: [(&str, &str, &str); 4] = [
    ("active", "Downloading", "arrow_download"),
    ("unfinished", "Unfinished", "clock"),
    ("completed", "Completed", "checkmark_circle"),
    ("queue", "Main queue", "text_bullet_list_square"),
];

fn belongs(v: &View, group: &str) -> bool {
    match group {
        "all" => true,
        "active" => is_active(v.status) || v.status == Status::Queued,
        "unfinished" => v.status != Status::Completed,
        "completed" => v.status == Status::Completed,
        "queue" => v.in_queue,
        category => v.category == category,
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Sort {
    Created,
    Completed,
    Name,
    Size,
    Type,
    Progress,
    Speed,
    Eta,
}

const SORTS: [(Sort, &str); 6] = [
    (Sort::Created, "Date added"),
    (Sort::Completed, "Date completed"),
    (Sort::Name, "Name"),
    (Sort::Size, "Size"),
    (Sort::Type, "Type"),
    (Sort::Progress, "Progress"),
];

/// The ids to show, in order.
fn arrange(
    items: &HashMap<String, View>,
    group: &str,
    search: &str,
    sort: Sort,
    ascending: bool,
) -> Vec<String> {
    let search = search.to_lowercase();
    let found = |v: &&View| {
        belongs(v, group)
            && (search.is_empty()
                || v.file_name.to_lowercase().contains(&search)
                || v.url.to_lowercase().contains(&search))
    };
    let mut list: Vec<&View> = items.values().filter(found).collect();
    let done = |v: &View| {
        percent(v)
            + if v.status == Status::Completed {
                1000.0
            } else {
                0.0
            }
    };
    list.sort_by(|a, b| {
        let order = match sort {
            Sort::Created => a.created.cmp(&b.created),
            Sort::Completed => a.completed_at.cmp(&b.completed_at),
            Sort::Name => a.file_name.to_lowercase().cmp(&b.file_name.to_lowercase()),
            Sort::Size => a.size.total_cmp(&b.size),
            Sort::Type => {
                (&a.category, ext_of(&a.file_name)).cmp(&(&b.category, ext_of(&b.file_name)))
            }
            Sort::Progress => done(a).total_cmp(&done(b)),
            Sort::Speed => a.speed.total_cmp(&b.speed),
            Sort::Eta => a.eta.total_cmp(&b.eta),
        };
        let order = if ascending { order } else { order.reverse() };
        // equal lines must not change places by themselves
        order
            .then_with(|| b.created.cmp(&a.created))
            .then_with(|| a.id.cmp(&b.id))
    });
    list.into_iter().map(|v| v.id.clone()).collect()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tone {
    Info,
    Good,
    Bad,
}

struct Toast {
    id: usize,
    tone: Tone,
    text: SharedString,
}

/// Selecting by drawing a frame with the mouse, as in File Explorer.
struct Band {
    /// where it began, on the whole list and not only the part that is shown
    from: Point<Pixels>,
    to: Point<Pixels>,
    /// selected before, and kept because Ctrl is held
    before: HashSet<String>,
}

pub struct MainWindow {
    core: Arc<Shell>,
    theme: Theme,
    items: HashMap<String, View>,
    shown: Vec<String>,
    counts: HashMap<String, usize>,
    categories: Vec<Category>,
    group: String,
    sort: Sort,
    ascending: bool,
    selected: HashSet<String>,
    anchor: Option<String>,
    speed: f64,
    search: Entity<InputState>,
    focus: FocusHandle,
    list_scroll: UniformListScrollHandle,
    nav_scroll: ScrollHandle,
    dialog: Option<Dialog>,
    menu: Option<Menu<Self>>,
    band: Option<Band>,
    cards: bool,
    thumbs: Thumbs,
    asked_engine: bool,
    /// the new version whose blue strip was closed
    not_now: String,
    toasts: Vec<Toast>,
    next_id: usize,
    _watching: Vec<Subscription>,
}

impl MainWindow {
    pub fn new(core: Arc<Shell>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search downloads"));
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let watching = vec![
            cx.subscribe(&search, |this, _, e: &InputEvent, cx| {
                if matches!(e, InputEvent::Change) {
                    this.list_scroll.scroll_to_item(0, ScrollStrategy::Top);
                    this.arrange(cx);
                }
            }),
            cx.observe_window_activation(window, |this, window, cx| {
                this.look(window, cx);
                look::check_mica(this.theme.dark, window, cx);
            }),
            cx.observe_window_appearance(window, |this, window, cx| this.look(window, cx)),
        ];
        let shell = core.clone();
        let view = ListView::load();
        window.on_window_should_close(cx, move |_, _| {
            // ODM stays in the tray, or ends after pausing everything
            if !shell.settings.get().minimize_to_tray {
                shell.tell(Command::Quit);
            }
            true
        });
        let mut this = Self {
            core,
            theme: Theme::new(false, ""),
            items: HashMap::new(),
            shown: vec![],
            counts: HashMap::new(),
            categories: vec![],
            group: "all".into(),
            sort: view.sort,
            ascending: view.ascending,
            selected: HashSet::new(),
            anchor: None,
            speed: 0.0,
            search,
            focus,
            list_scroll: UniformListScrollHandle::new(),
            nav_scroll: ScrollHandle::new(),
            dialog: None,
            menu: None,
            band: None,
            cards: view.cards,
            thumbs: Thumbs::new(),
            asked_engine: view.asked_engine,
            not_now: String::new(),
            toasts: vec![],
            next_id: 0,
            _watching: watching,
        };
        this.look(window, cx);
        this.reload(cx);
        this.offer_engine(window, cx);
        this
    }

    pub fn look(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.theme = look::apply(&self.core.settings, window, cx);
        cx.notify();
    }

    // ---------- the list ----------
    /// Reads everything from the engine again.
    pub fn reload(&mut self, cx: &mut Context<Self>) {
        self.items = self
            .core
            .manager
            .list()
            .into_iter()
            .map(|v| (v.id.clone(), v))
            .collect();
        self.selected.retain(|id| self.items.contains_key(id));
        self.categories = self.core.settings.get().categories.clone();
        self.speed = self.core.manager.total_speed();
        self.arrange(cx);
    }

    /// Only the numbers of running downloads changed.
    pub fn progress(&mut self, list: Vec<View>, speed: f64, cx: &mut Context<Self>) {
        self.speed = speed;
        for v in list {
            if let Some(old) = self.items.get_mut(&v.id) {
                *old = v;
            }
        }
        if matches!(
            self.sort,
            Sort::Progress | Sort::Speed | Sort::Eta | Sort::Size
        ) {
            self.arrange(cx);
        }
        cx.notify();
    }

    fn arrange(&mut self, cx: &mut Context<Self>) {
        let search = self.search.read(cx).value();
        self.shown = arrange(
            &self.items,
            &self.group,
            search.trim(),
            self.sort,
            self.ascending,
        );
        self.counts.clear();
        for v in self.items.values() {
            *self.counts.entry("all".into()).or_default() += 1;
            *self.counts.entry(v.category.clone()).or_default() += 1;
            for (id, ..) in GROUPS {
                if belongs(v, id) {
                    *self.counts.entry(id.into()).or_default() += 1;
                }
            }
        }
        cx.notify();
    }

    fn show_group(&mut self, id: &str, cx: &mut Context<Self>) {
        self.group = id.into();
        self.selected.clear();
        self.list_scroll.scroll_to_item(0, ScrollStrategy::Top);
        self.arrange(cx);
    }

    fn sort_by(&mut self, sort: Sort, cx: &mut Context<Self>) {
        self.ascending = if self.sort == sort {
            !self.ascending
        } else {
            sort == Sort::Name
        };
        self.sort = sort;
        self.remember();
        self.arrange(cx);
    }

    fn show_cards(&mut self, cards: bool, cx: &mut Context<Self>) {
        self.cards = cards;
        self.list_scroll.scroll_to_item(0, ScrollStrategy::Top);
        self.remember();
        cx.notify();
    }

    fn remember(&self) {
        let view = ListView {
            cards: self.cards,
            sort: self.sort,
            ascending: self.ascending,
            asked_engine: self.asked_engine,
        };
        view.save();
    }

    fn selection(&self) -> impl Iterator<Item = &View> {
        self.selected.iter().filter_map(|id| self.items.get(id))
    }

    fn one_selected(&self) -> Option<&View> {
        match self.selected.len() {
            1 => self.selection().next(),
            _ => None,
        }
    }

    /// The same keys as in File Explorer: Ctrl adds one, Shift takes everything between.
    fn select(&mut self, id: &str, keys: Modifiers) {
        let place = |id: &str| self.shown.iter().position(|x| x == id);
        let from = self.anchor.as_deref().and_then(place);
        if let (true, Some(a), Some(b)) = (keys.shift, from, place(id)) {
            if !keys.control {
                self.selected.clear();
            }
            self.selected
                .extend(self.shown[a.min(b)..=a.max(b)].iter().cloned());
            return;
        }
        self.anchor = Some(id.into());
        if keys.control {
            if !self.selected.remove(id) {
                self.selected.insert(id.into());
            }
        } else {
            self.selected = HashSet::from([id.to_string()]);
        }
    }

    /// `by`: how many downloads further. `n` stand next to each other.
    fn move_selection(&mut self, by: isize, n: usize, cx: &mut Context<Self>) {
        let now = self
            .anchor
            .as_ref()
            .and_then(|a| self.shown.iter().position(|x| x == a));
        let next = match now {
            Some(i) => i
                .saturating_add_signed(by)
                .min(self.shown.len().saturating_sub(1)),
            None => 0,
        };
        if let Some(id) = self.shown.get(next).cloned() {
            self.select(&id, Modifiers::default());
            self.list_scroll
                .scroll_to_item(next / n, ScrollStrategy::Nearest);
            cx.notify();
        }
    }

    // ---------- the frame drawn with the mouse ----------
    /// How far the list is moved. Not positive.
    fn scrolled(&self) -> Point<Pixels> {
        self.list_scroll.0.borrow().base_handle.offset()
    }

    fn start_band(&mut self, e: &gpui_kit::MouseDownEvent, cx: &mut Context<Self>) {
        if !e.modifiers.control {
            self.selected.clear();
        }
        self.band = Some(Band {
            from: e.position - self.scrolled(),
            to: e.position,
            before: self.selected.clone(),
        });
        // the list moves on while the mouse waits above or below it
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(30))
                    .await;
                let go_on = this.update(cx, |this, cx| {
                    let Some(band) = &this.band else { return false };
                    let handle = this.list_scroll.0.borrow().base_handle.clone();
                    let (list, at) = (handle.bounds(), handle.offset());
                    let by = if band.to.y > list.bottom() - px(16.) {
                        px(-14.)
                    } else if band.to.y < list.top() + px(16.) {
                        px(14.)
                    } else {
                        return true;
                    };
                    let y = (at.y + by).clamp(-handle.max_offset().y.max(px(0.)), px(0.));
                    if y != at.y {
                        handle.set_offset(point(at.x, y));
                        this.select_in_band(cx);
                    }
                    true
                });
                if !go_on.unwrap_or(false) {
                    break;
                }
            }
        })
        .detach();
        cx.notify();
    }

    fn move_band(&mut self, to: Point<Pixels>, cx: &mut Context<Self>) {
        if let Some(b) = &mut self.band {
            b.to = to;
            self.select_in_band(cx);
        }
    }

    fn select_in_band(&mut self, cx: &mut Context<Self>) {
        let Some(b) = &self.band else { return };
        let list = self.list_scroll.0.borrow().base_handle.bounds();
        let to = b.to - self.scrolled();
        let flat = |p: Point<Pixels>| {
            let p = p - list.origin;
            (f32::from(p.x), f32::from(p.y) - 6.)
        };
        let ((x1, y1), (x2, y2)) = (flat(b.from), flat(to));
        // a click that moved a little is still a click
        if (x1 - x2).abs() < 4. && (y1 - y2).abs() < 4. {
            return;
        }
        let ((x1, x2), (y1, y2)) = ((x1.min(x2), x1.max(x2)), (y1.min(y2), y1.max(y2)));
        let (n, wide, high, gap) = self.grid(f32::from(list.size.width));
        let mut selected = b.before.clone();
        for (i, id) in self.shown.iter().enumerate() {
            let (left, top) = ((i % n) as f32 * (wide + gap), (i / n) as f32 * high);
            if left < x2 && left + wide > x1 && top < y2 && top + high - gap > y1 {
                selected.insert(id.clone());
            }
        }
        self.selected = selected;
        cx.notify();
    }

    /// How many stand next to each other, the width of one, the height of a line, and the room between.
    fn grid(&self, room: f32) -> (usize, f32, f32, f32) {
        if self.cards {
            draw::card_grid(room)
        } else {
            (1, room, draw::ROW, 4.)
        }
    }

    // ---------- commands ----------
    fn ids(&self) -> Vec<String> {
        self.selected.iter().cloned().collect()
    }

    fn resume(&mut self, ids: &[String]) {
        ids.iter().for_each(|id| self.core.manager.start(id));
    }

    fn pause(&mut self, ids: &[String]) {
        ids.iter().for_each(|id| self.core.manager.pause(id));
    }

    fn open_file(&mut self, path: &Path, cx: &mut Context<Self>) {
        if path.exists() {
            cx.open_with_system(path);
        } else {
            self.toast(Tone::Bad, "The file is not there any more", cx);
        }
    }

    fn open_folder(&mut self, dir: &Path, cx: &mut Context<Self>) {
        match std::fs::create_dir_all(dir) {
            Ok(()) => cx.open_with_system(dir),
            Err(e) => self.toast(Tone::Bad, e.to_string(), cx),
        }
    }

    fn show_in_folder(&mut self, path: &Path, cx: &mut Context<Self>) {
        if path.exists() {
            cx.reveal_path(path);
        } else if let Some(folder) = path.parent().filter(|p| p.exists()) {
            cx.open_with_system(folder);
        } else {
            self.toast(Tone::Bad, "The folder is not there any more", cx);
        }
    }

    /// A double click, or Enter.
    fn activate(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(v) = self.items.get(id).cloned() else {
            return;
        };
        if v.status == Status::Completed {
            self.open_file(&v.save_path, cx);
        } else {
            if !is_active(v.status) {
                self.core.manager.start(id);
            }
            self.core.tell(Command::ShowProgress(id.into()));
        }
    }

    fn copy(&mut self, text: &str, cx: &mut Context<Self>) {
        match platform::write_clipboard(text.into()) {
            Ok(()) => self.toast(Tone::Good, "Link copied", cx),
            Err(e) => self.toast(Tone::Bad, e, cx),
        }
    }

    fn start_queue(&mut self, cx: &mut Context<Self>) {
        if !self
            .items
            .values()
            .any(|v| v.in_queue && v.status != Status::Completed)
        {
            let text = "The main queue is empty. Right-click downloads and choose “Add to queue”.";
            self.toast(Tone::Info, text, cx);
        }
        self.core.manager.start_queue();
        cx.notify();
    }

    /// Everything that can be done with the selected downloads.
    fn commands(&self) -> Vec<Line<Self>> {
        let one = self.one_selected();
        let is = |f: fn(&View) -> bool| self.selection().any(f);
        let mut lines = vec![];
        if let Some(v) = one {
            let path = v.save_path.clone();
            if v.status == Status::Completed {
                let file = path.clone();
                lines.push(Line::new("open", "Open", move |w: &mut Self, _, cx| {
                    w.open_file(&file, cx)
                }));
            }
            lines.push(Line::new(
                "folder_open",
                "Show in folder",
                move |w: &mut Self, _, cx| w.show_in_folder(&path, cx),
            ));
        }
        if is(|v| !is_active(v.status) && v.status != Status::Completed) {
            lines.push(Line::new("play", "Resume", |w: &mut Self, _, _| {
                w.resume(&w.ids())
            }));
        }
        if is(|v| is_active(v.status) || v.status == Status::Queued) {
            lines.push(Line::new("pause", "Pause", |w: &mut Self, _, _| {
                w.pause(&w.ids())
            }));
        }
        if let Some(v) = one.filter(|v| v.status != Status::Completed) {
            let id = v.id.clone();
            lines.push(Line::new(
                "window_new",
                "Progress window",
                move |w: &mut Self, _, _| w.core.tell(Command::ShowProgress(id.clone())),
            ));
        }
        if !lines.is_empty() {
            lines.push(Line::Rule);
        }
        if let Some(v) = one {
            let (url, page, id) = (v.url.clone(), v.page_url.clone(), v.id.clone());
            let web = page.starts_with("http") && page != url;
            lines.push(Line::new(
                "link",
                "Copy download link",
                move |w: &mut Self, _, cx| w.copy(&url, cx),
            ));
            if web {
                lines.push(Line::new("globe", "Open web page", move |_, _, cx| {
                    cx.open_url(&page)
                }));
            }
            let again = id.clone();
            lines.push(Line::new(
                "rename",
                "Rename…",
                move |w: &mut Self, window, cx| w.ask_name(&id, window, cx),
            ));
            if matches!(v.status, Status::Completed | Status::Error) {
                lines.push(Line::new(
                    "arrow_clockwise",
                    "Download again",
                    move |w: &mut Self, _, _| w.core.manager.redownload(&again),
                ));
            }
        }
        lines.push(if is(|v| !v.in_queue) {
            Line::new(
                "text_bullet_list_square",
                "Add to queue",
                |w: &mut Self, _, _| w.core.manager.set_queued(&w.ids(), true),
            )
        } else {
            Line::new("dismiss", "Remove from queue", |w: &mut Self, _, _| {
                w.core.manager.set_queued(&w.ids(), false)
            })
        });
        lines.push(Line::Rule);
        lines.push(Line::new("delete", "Delete…", |w: &mut Self, _, _| {
            w.ask_delete(w.ids())
        }));
        lines
    }

    /// The options, the media engine, the updates or the browser link changed.
    pub fn state_changed(&mut self, cx: &mut Context<Self>) {
        self.categories = self.core.settings.get().categories.clone();
        self.arrange(cx);
    }

    fn save(&mut self, patch: serde_json::Value, cx: &mut Context<Self>) {
        if let Err(e) = self.core.save(patch) {
            self.toast(Tone::Bad, e, cx);
        }
        cx.notify();
    }

    fn install_update(&mut self, cx: &mut Context<Self>) {
        let core = self.core.clone();
        let work = tokio::spawn(async move { core.install_update().await });
        cx.spawn(async move |this, cx| {
            if let Ok(Err(e)) = work.await {
                let _ = this.update(cx, |this, cx| {
                    this.toast(Tone::Bad, format!("Update failed: {e}"), cx)
                });
            }
        })
        .detach();
    }

    fn toast(&mut self, tone: Tone, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.next_id += 1;
        let id = self.next_id;
        self.toasts.push(Toast {
            id,
            tone,
            text: text.into(),
        });
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(3800))
                .await;
            let _ = this.update(cx, |this, cx| {
                this.toasts.retain(|t| t.id != id);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn on_key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let (key, keys) = (e.keystroke.key.as_str(), e.keystroke.modifiers);
        if key == "escape" {
            if self.menu.take().is_none() && self.dialog.take().is_none() {
                self.selected.clear();
            }
            window.focus(&self.focus, cx);
            cx.notify();
            return;
        }
        if self.dialog.is_some() {
            // fields handle Enter themselves
            if key == "enter" && self.focus.is_focused(window) {
                self.agree(window, cx);
                cx.stop_propagation();
            }
            return;
        }
        if keys.control && key == "f" {
            self.search.update(cx, |s, cx| s.focus(window, cx));
            return;
        }
        // the rest belongs to the list, not to the text in the search box
        if !self.focus.is_focused(window) {
            return;
        }
        let n = if self.cards {
            let room = window.viewport_size().width - px(draw::BESIDE_LIST);
            self.grid(f32::from(room)).0
        } else {
            1
        };
        match key {
            "v" if keys.control => self.ask_url(window, cx),
            "space" => {
                let ids = self.ids();
                if self.selection().any(|v| is_active(v.status)) {
                    self.pause(&ids);
                } else {
                    let open: Vec<_> = self
                        .selection()
                        .filter(|v| v.status != Status::Completed)
                        .map(|v| v.id.clone())
                        .collect();
                    self.resume(&open);
                }
            }
            "a" if keys.control => self.selected = self.shown.iter().cloned().collect(),
            "n" if keys.control => self.ask_url(window, cx),
            "delete" => self.ask_delete(self.ids()),
            "enter" => {
                if let Some(id) = self.one_selected().map(|v| v.id.clone()) {
                    self.activate(&id, cx);
                }
            }
            "down" => self.move_selection(n as isize, n, cx),
            "up" => self.move_selection(-(n as isize), n, cx),
            "right" if self.cards => self.move_selection(1, n, cx),
            "left" if self.cards => self.move_selection(-1, n, cx),
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }
}

impl HasThumbs for MainWindow {
    fn thumbs(&mut self) -> &mut Thumbs {
        &mut self.thumbs
    }
}

impl HasMenu for MainWindow {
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

#[cfg(test)]
mod tests {
    use super::*;

    fn items(names: &[(&str, f64, Status)]) -> HashMap<String, View> {
        let dir = std::env::temp_dir().join(format!("odm-arrange-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let list: Vec<_> = names
            .iter()
            .enumerate()
            .map(|(i, (name, size, status))| {
                serde_json::json!({ "id": format!("i{i}"), "url": format!("https://example.com/{i}"), "fileName": name,
                    "savePath": format!("/x/{name}"), "size": size, "downloaded": size, "category": "other",
                    "status": status, "created": i + 1, "completedAt": 1 })
            })
            .collect();
        std::fs::write(
            dir.join("downloads.json"),
            serde_json::to_vec(&list).unwrap(),
        )
        .unwrap();
        let settings = Arc::new(odm_core::SettingsStore::load(&dir, dir.clone()));
        let m = odm_core::Manager::new(
            &dir,
            settings,
            Arc::new(odm_core::Tools::new(dir.join("tools"))),
            Box::new(odm_core::AccountVault::new(&dir)),
            Box::new(|_| Ok(())),
            Box::new(|_| {}),
        );
        let _ = std::fs::remove_dir_all(&dir);
        m.list().into_iter().map(|v| (v.id.clone(), v)).collect()
    }

    #[test]
    fn the_list_is_searched_and_sorted() {
        let all = items(&[
            ("b.zip", 10.0, Status::Completed),
            ("A.zip", 30.0, Status::Paused),
            ("ملف عربي.pdf", 20.0, Status::Completed),
        ]);
        assert_eq!(
            arrange(&all, "all", "", Sort::Created, false),
            ["i2", "i1", "i0"]
        );
        assert_eq!(
            arrange(&all, "all", "", Sort::Name, true),
            ["i1", "i0", "i2"]
        );
        assert_eq!(
            arrange(&all, "all", "", Sort::Size, false),
            ["i1", "i2", "i0"]
        );
        assert_eq!(arrange(&all, "all", "عربي", Sort::Size, false), ["i2"]);
        assert_eq!(arrange(&all, "unfinished", "", Sort::Size, false), ["i1"]);
        assert_eq!(
            arrange(&all, "all", "ZIP", Sort::Created, true),
            ["i0", "i1"]
        );
    }
}
