//! The main window: categories, the list of downloads and its commands.
mod dialogs;
mod draw;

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
    WindowBackgroundAppearance,
    component::input::{InputEvent, InputState},
    prelude::*,
};
use odm_core::{App, Category, Status, View, ext_of};

use crate::{
    format::percent,
    native, platform,
    shell::{Command, Sender},
    theme::Theme,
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

/// A menu that is open at some place of the window.
enum Menu {
    Downloads(Point<Pixels>),
    Sort(Point<Pixels>),
}

pub struct MainWindow {
    core: Arc<App>,
    theme: Theme,
    /// Windows draws its tinted Mica behind the window
    mica: bool,
    mica_checked: bool,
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
    menu: Option<Menu>,
    toasts: Vec<Toast>,
    next_id: usize,
    _watching: Vec<Subscription>,
}

impl MainWindow {
    pub fn new(core: Arc<App>, tell: Sender, window: &mut Window, cx: &mut Context<Self>) -> Self {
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
                this.check_mica(window, cx);
            }),
            cx.observe_window_appearance(window, |this, window, cx| this.look(window, cx)),
        ];
        let settings = core.settings.clone();
        window.on_window_should_close(cx, move |_, _| {
            // ODM stays in the tray, or ends after pausing everything
            if !settings.get().minimize_to_tray {
                let _ = tell.try_send(Command::Quit);
            }
            true
        });
        let mut this = Self {
            core,
            theme: Theme::new(false, ""),
            mica: platform::is_win11(),
            mica_checked: false,
            items: HashMap::new(),
            shown: vec![],
            counts: HashMap::new(),
            categories: vec![],
            group: "all".into(),
            sort: Sort::Created,
            ascending: false,
            selected: HashSet::new(),
            anchor: None,
            speed: 0.0,
            search,
            focus,
            list_scroll: UniformListScrollHandle::new(),
            nav_scroll: ScrollHandle::new(),
            dialog: None,
            menu: None,
            toasts: vec![],
            next_id: 0,
            _watching: watching,
        };
        if this.mica {
            native::prepare_mica(window);
        }
        this.look(window, cx);
        this.reload(cx);
        this
    }

    /// Once Windows has drawn the window in front of the others, it shows whether there is Mica.
    fn check_mica(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.mica || self.mica_checked || native::test_look().is_some() {
            return;
        }
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(400))
                .await;
            let _ = this.update_in(cx, |this, window, cx| {
                if this.mica_checked || !window.is_window_active() {
                    return;
                }
                this.mica_checked = true;
                if !native::has_mica(window, this.theme.dark) {
                    this.mica = false;
                    window.set_background_appearance(WindowBackgroundAppearance::Opaque);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Takes over the theme and accent colour of ODM's options and Windows.
    fn look(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let dark = match self.core.settings.get().theme.as_str() {
            "dark" => true,
            "light" => false,
            _ => platform::system_is_dark(),
        };
        self.theme = Theme::new(dark, &platform::accent());
        native::set_dark(window, dark);
        draw::theme_of_inputs(&self.theme, cx);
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
        self.arrange(cx);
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

    fn move_selection(&mut self, down: bool, cx: &mut Context<Self>) {
        let now = self
            .anchor
            .as_ref()
            .and_then(|a| self.shown.iter().position(|x| x == a));
        let next = match now {
            Some(i) if down => (i + 1).min(self.shown.len().saturating_sub(1)),
            Some(i) => i.saturating_sub(1),
            None => 0,
        };
        if let Some(id) = self.shown.get(next).cloned() {
            self.select(&id, Modifiers::default());
            self.list_scroll
                .scroll_to_item(next, ScrollStrategy::Nearest);
            cx.notify();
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
        } else if !is_active(v.status) {
            self.core.manager.start(id);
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

    fn not_yet(&mut self, what: &str, cx: &mut Context<Self>) {
        self.toast(
            Tone::Info,
            format!("{what} is not in this early build yet"),
            cx,
        );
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
        match key {
            "a" if keys.control => self.selected = self.shown.iter().cloned().collect(),
            "n" if keys.control => self.ask_url(window, cx),
            "delete" => self.ask_delete(self.ids()),
            "enter" => {
                if let Some(id) = self.one_selected().map(|v| v.id.clone()) {
                    self.activate(&id, cx);
                }
            }
            "down" => self.move_selection(true, cx),
            "up" => self.move_selection(false, cx),
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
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
