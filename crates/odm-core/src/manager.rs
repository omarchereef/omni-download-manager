//! The list of downloads: saved to disk, started, paused and queued here.
use std::{
    collections::{HashMap, VecDeque},
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, Weak, atomic::Ordering::Relaxed},
    time::{Duration, Instant},
};

use indexmap::IndexMap;
use reqwest::header::{HeaderName, HeaderValue, REFERER};
use serde_json::Value;
use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;

use crate::{
    Cookie, Error, HeaderMap, Item, Job, Kind, Limiter, NewDownload, OnServer, Outcome, Progress,
    ServerInfo, SettingsStore, Status, Tools, Url, View, categorize, download,
    engine::{OldState, adopt, on_disk, suffixed},
    ext_of, file_name_from_url, free_path, from_js,
    media::{self, MediaEvent},
    now_ms, sanitize_file_name,
    settings::{read_json, write_json},
};

/// Encrypts cookies on disk. Without it they are not saved at all.
pub trait Vault: Send + Sync {
    fn seal(&self, text: &str) -> Option<String>;
    fn open(&self, sealed: &str) -> Option<String>;
}

pub enum Event {
    /// something in the list changed
    Changed,
    /// live numbers of the running downloads, and the total speed
    Progress(Vec<View>, f64),
    Queue(bool),
    QueueDone,
    Completed(View),
    Failed(View),
}

type Trash = Arc<dyn Fn(&Path) -> Result<(), String> + Send + Sync>;

pub struct Manager {
    me: Weak<Self>,
    file: PathBuf,
    settings: Arc<SettingsStore>,
    tools: Arc<Tools>,
    vault: Box<dyn Vault>,
    /// moves a file to the Recycle Bin
    trash: Trash,
    events: Box<dyn Fn(Event) + Send + Sync>,
    limiter: Arc<Limiter>,
    dirty: Notify,
    writing: Mutex<()>,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    items: IndexMap<String, Item>,
    tasks: HashMap<String, Task>,
    queue_running: bool,
    last_id: u64,
}

struct Task {
    stop: CancellationToken,
    /// cancelled when the task has let go of its files
    ended: CancellationToken,
    progress: Arc<Progress>,
    samples: VecDeque<(Instant, u64)>,
    speed: f64,
    /// 0 = worked out from the speed
    eta: f64,
    since: Instant,
    /// started again while it was still stopping
    again: bool,
}

impl Task {
    fn sample(&mut self) {
        let got = self.progress.downloaded.load(Relaxed);
        // a download that starts again from zero
        if self.samples.back().is_some_and(|(_, b)| *b > got) {
            self.samples.clear();
        }
        self.samples.push_back((Instant::now(), got));
        if self.samples.len() > 6 {
            self.samples.pop_front();
        }
        let (t, b) = self.samples[0];
        let secs = t.elapsed().as_secs_f64();
        self.speed = if secs > 0.1 {
            (got - b) as f64 / secs
        } else {
            0.0
        };
    }
}

fn to_base36(mut n: u64) -> String {
    let mut out = vec![];
    while n > 0 {
        out.push(b"0123456789abcdefghijklmnopqrstuvwxyz"[(n % 36) as usize]);
        n /= 36;
    }
    out.reverse();
    String::from_utf8(out).expect("ascii")
}

fn view(it: &Item, task: Option<&Task>) -> View {
    let (mut downloaded, mut parts) = (it.downloaded, None);
    if let Some(t) = task
        && (t.progress.started.load(Relaxed) || it.kind == Kind::Media)
    {
        downloaded = t.progress.downloaded.load(Relaxed) as f64;
        parts = Some(
            t.progress
                .parts
                .lock()
                .expect("no panics while locked")
                .clone(),
        );
    }
    let parts = parts.unwrap_or_else(|| it.segments.clone());
    let speed = task.map_or(0.0, |t| t.speed);
    let left = if it.size > 0.0 {
        it.size - downloaded
    } else {
        0.0
    };
    let eta = match task {
        Some(t) if t.eta > 0.0 => t.eta,
        _ if speed > 0.0 && left > 0.0 => left / speed,
        _ => 0.0,
    };
    let share = |n: u64| n as f64 / it.size;
    View {
        id: it.id.clone(),
        kind: it.kind,
        url: it.url.clone(),
        file_name: it.file_name.clone(),
        save_path: it.save_path.clone(),
        dir: it.folder().to_path_buf(),
        category: it.category.clone(),
        size: it.size,
        downloaded,
        status: it.status,
        error: it.error.clone(),
        created: it.created,
        completed_at: it.completed_at,
        started_at: it.started_at,
        active_ms: it.active_ms,
        resumable: it.resumable || it.kind == Kind::Media,
        speed,
        eta,
        in_queue: it.in_queue,
        thumbnail: it.thumbnail.clone(),
        mime: it.mime.clone(),
        final_url: it.final_url.clone(),
        referrer: it.referrer.clone(),
        page_url: it.page_url.clone(),
        description: it.description.clone(),
        connections: parts.iter().filter(|p| p.busy).count(),
        segments: if it.size > 0.0 {
            parts
                .iter()
                .map(|p| {
                    let busy = f64::from(u8::from(p.busy));
                    [
                        share(p.start),
                        share(p.pos.min(p.end + 1)),
                        share(p.end + 1),
                        busy,
                    ]
                })
                .collect()
        } else {
            vec![]
        },
    }
}

/// ODM 1.5.0 and older kept cookies as plain text, mixed into one header.
fn import_plain_cookies(it: &mut Item) {
    let Some(old) = it.headers.remove("Cookie") else {
        return;
    };
    // image batches could hold cookies of several sites that can't be told apart any more
    if it.status == Status::Completed || (it.category == "image" && it.in_queue) {
        return;
    }
    let Some(domain) = Url::parse(&it.url)
        .ok()
        .and_then(|u| u.host_str().map(str::to_owned))
    else {
        return;
    };
    it.cookies = old
        .split("; ")
        .filter_map(|p| p.split_once('='))
        .map(|(name, value)| Cookie {
            name: name.into(),
            value: value.into(),
            domain: domain.clone(),
            path: "/".into(),
            secure: false,
            host_only: true,
            expiration_date: 0.0,
        })
        .collect();
}

impl Manager {
    pub fn new(
        data_dir: &Path,
        settings: Arc<SettingsStore>,
        tools: Arc<Tools>,
        vault: Box<dyn Vault>,
        trash: Trash,
        events: Box<dyn Fn(Event) + Send + Sync>,
    ) -> Arc<Self> {
        let file = data_dir.join("downloads.json");
        let saved: Vec<Value> = read_json(&file).unwrap_or_default();
        let mut items = IndexMap::new();
        for value in saved {
            let old = from_js::<OldState>(value.clone());
            let Ok(mut it) = from_js::<Item>(value) else {
                continue;
            };
            if !matches!(it.status, Status::Completed | Status::Error) {
                it.status = Status::Paused;
            }
            if it.kind == Kind::Http && it.status != Status::Completed {
                if let Ok(old) = old {
                    let _ = adopt(&it.save_path, &it.url, old);
                }
                if let Some((done, parts)) = on_disk(&it.save_path) {
                    it.downloaded = done as f64;
                    it.segments = parts;
                }
            }
            import_plain_cookies(&mut it);
            if !it.cookies.is_empty() {
                it.cookies_sealed = seal(&*vault, &it.cookies);
            }
            items.insert(it.id.clone(), it);
        }
        let limit = settings.get().limit_bytes();
        Arc::new_cyclic(|me| Self {
            me: me.clone(),
            file,
            settings,
            tools,
            vault,
            trash,
            events,
            limiter: Arc::new(Limiter::new(limit)),
            dirty: Notify::new(),
            writing: Mutex::default(),
            state: Mutex::new(State {
                items,
                ..State::default()
            }),
        })
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().expect("no panics while locked")
    }

    fn arc(&self) -> Arc<Self> {
        self.me.upgrade().expect("alive while it is used")
    }

    fn emit(&self, e: Event) {
        (self.events)(e);
    }

    /// Saved soon, and the windows are told now.
    fn changed(&self) {
        self.dirty.notify_one();
        self.emit(Event::Changed);
    }

    /// Live numbers twice per second. Runs as long as the app.
    pub async fn run(self: Arc<Self>) {
        let saver = self.clone();
        tokio::spawn(async move {
            loop {
                saver.dirty.notified().await;
                tokio::time::sleep(Duration::from_millis(400)).await;
                let me = saver.clone();
                let _ = tokio::task::spawn_blocking(move || me.save()).await;
            }
        });
        let mut every = tokio::time::interval(Duration::from_millis(500));
        let mut n = 0u32;
        loop {
            every.tick().await;
            let (views, speed, began) = self.sample();
            if views.is_empty() {
                continue;
            }
            n += 1;
            if n.is_multiple_of(10) {
                self.dirty.notify_one();
            }
            if began {
                self.changed();
            }
            self.emit(Event::Progress(views, speed));
        }
    }

    fn sample(&self) -> (Vec<View>, f64, bool) {
        let mut guard = self.state();
        let s = &mut *guard;
        let (mut views, mut total, mut began) = (vec![], 0.0, false);
        for (id, task) in &mut s.tasks {
            let Some(it) = s.items.get_mut(id) else {
                continue;
            };
            if it.kind == Kind::Http {
                task.sample();
                if it.status == Status::Connecting && task.progress.started.load(Relaxed) {
                    it.status = Status::Downloading;
                    began = true;
                }
            }
            total += task.speed;
            views.push(view(it, Some(task)));
        }
        (views, total, began)
    }

    pub fn save(&self) {
        // held first, so an older copy can't overwrite a newer one
        let _one = self.writing.lock().expect("no panics while locked");
        let copy: Vec<Item> = {
            let s = self.state();
            let record = |it: &Item| {
                let mut it = it.clone();
                if let Some(t) = s
                    .tasks
                    .get(&it.id)
                    .filter(|t| t.progress.started.load(Relaxed))
                {
                    it.downloaded = t.progress.downloaded.load(Relaxed) as f64;
                    it.segments = t
                        .progress
                        .parts
                        .lock()
                        .expect("no panics while locked")
                        .clone();
                }
                it
            };
            s.items.values().map(record).collect()
        };
        if let Err(e) = write_json(&self.file, &copy) {
            eprintln!("The list could not be saved: {e}");
        }
    }

    pub async fn apply_settings(&self) {
        let limit = self.settings.get().limit_bytes();
        self.limiter.set(limit).await;
        if self.is_queue_running() {
            self.fill_queue();
        }
    }

    // ---------- reading ----------
    pub fn list(&self) -> Vec<View> {
        let s = self.state();
        s.items
            .values()
            .map(|it| view(it, s.tasks.get(&it.id)))
            .collect()
    }

    pub fn get(&self, id: &str) -> Option<View> {
        let s = self.state();
        s.items.get(id).map(|it| view(it, s.tasks.get(id)))
    }

    /// May the windows show this file? Only files of the list.
    pub fn owns(&self, path: &Path) -> bool {
        self.state()
            .items
            .values()
            .any(|it| it.status == Status::Completed && it.save_path == path)
    }

    pub fn active_count(&self) -> usize {
        self.state().tasks.len()
    }

    pub fn total_speed(&self) -> f64 {
        self.state().tasks.values().map(|t| t.speed).sum()
    }

    pub fn is_queue_running(&self) -> bool {
        self.state().queue_running
    }

    // ---------- adding ----------
    fn next_id(s: &mut State) -> String {
        s.last_id = (s.last_id + 1).max(now_ms() as u64);
        to_base36(s.last_id)
    }

    /// A path that nothing on disk or in the list uses.
    fn free_for(s: &State, path: &Path, except: &str) -> PathBuf {
        free_path(path, |p| {
            p.exists()
                || suffixed(p, ".odmpart").exists()
                || s.items
                    .values()
                    .any(|x| x.id != except && x.status != Status::Completed && x.save_path == p)
        })
    }

    pub fn add(&self, o: NewDownload) -> Result<String, String> {
        let url = Url::parse(&o.url).map_err(|_| "Invalid link")?;
        if !matches!(url.scheme(), "http" | "https") {
            return Err("Only http(s) links can be downloaded".into());
        }
        let ext = if o.ext.is_empty() { "mp4" } else { &o.ext };
        let name = match (o.file_name.is_empty(), o.kind) {
            (false, _) => sanitize_file_name(&o.file_name),
            (true, Kind::Http) => file_name_from_url(&url),
            (true, Kind::Media) => format!("media.{ext}"),
        };
        let (category, dir) = {
            let s = self.settings.get();
            let category = if o.category.is_empty() {
                categorize(&name, &o.mime, &s.categories, o.size as i64)
            } else {
                o.category.clone()
            };
            let dir = if o.dir.is_empty() {
                s.category_dir(&category)
            } else {
                PathBuf::from(&o.dir)
            };
            (category, dir)
        };
        let mut it = Item {
            kind: o.kind,
            category,
            dir: dir.clone(),
            size: if o.size > 0.0 { o.size.round() } else { -1.0 },
            created: now_ms(),
            referrer: o.referrer,
            page_url: o.page_url,
            description: o.description,
            in_queue: o.queue,
            user_named: !o.file_name.is_empty(),
            user_dir: !o.dir.is_empty(),
            thumbnail: o.thumbnail,
            mime: o.mime,
            cookies_sealed: seal(&*self.vault, &o.cookies),
            cookies: o.cookies,
            url: o.url,
            ..Item::default()
        };
        if !o.user_agent.is_empty() {
            it.headers.insert("User-Agent".into(), o.user_agent);
        }
        if o.kind == Kind::Media {
            it.audio_only = o.kind_hint == "audio" && o.convert.is_empty();
            it.format_id = o.format_id;
            it.convert = o.convert;
            it.ext = ext.into();
            it.height = o.height;
            it.section = o.section.filter(|s| s.end > s.start);
            it.precise_cut = o.precise_cut != Some(false);
        }
        let (id, queued) = {
            let mut s = self.state();
            it.id = Self::next_id(&mut s);
            it.set_path(Self::free_for(&s, &dir.join(name), ""));
            if it.kind == Kind::Media {
                it.stem = it
                    .save_path
                    .file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into();
            }
            let queued = it.in_queue && s.queue_running;
            if queued {
                it.status = Status::Queued;
            }
            let id = it.id.clone();
            s.items.insert(id.clone(), it);
            (id, queued)
        };
        self.changed();
        if o.start != Some(false) && !o.queue {
            self.start(&id);
        } else if queued {
            self.fill_queue();
        }
        Ok(id)
    }

    /// Something ODM made itself (a saved page, a screenshot): shown as completed.
    pub fn add_completed(
        &self,
        url: &str,
        page_url: &str,
        path: &Path,
        category: &str,
        note: &str,
    ) {
        let size = fs::metadata(path).map_or(0, |m| m.len()) as f64;
        let now = now_ms();
        let mut it = Item {
            url: url.into(),
            page_url: page_url.into(),
            referrer: page_url.into(),
            category: category.into(),
            description: note.into(),
            dir: path.parent().unwrap_or(Path::new("")).into(),
            size,
            downloaded: size,
            status: Status::Completed,
            created: now,
            started_at: now,
            completed_at: now,
            ..Item::default()
        };
        it.set_path(path.into());
        let v = {
            let mut s = self.state();
            it.id = Self::next_id(&mut s);
            let v = view(&it, None);
            s.items.insert(it.id.clone(), it);
            v
        };
        self.changed();
        self.emit(Event::Completed(v));
    }

    /// Finished downloads of another list (the first start of a test build). Returns how many.
    pub fn import_completed(&self, file: &Path) -> usize {
        let Some(list) = fs::read(file)
            .ok()
            .and_then(|b| serde_json::from_slice::<Vec<Value>>(&b).ok())
        else {
            return 0;
        };
        let mut n = 0;
        let mut s = self.state();
        for mut it in list.into_iter().filter_map(|v| from_js::<Item>(v).ok()) {
            if it.status == Status::Completed && !s.items.contains_key(&it.id) {
                it.headers.clear();
                it.cookies_sealed.clear();
                s.items.insert(it.id.clone(), it);
                n += 1;
            }
        }
        drop(s);
        self.changed();
        n
    }

    // ---------- running ----------
    pub fn start(&self, id: &str) {
        {
            let mut guard = self.state();
            let s = &mut *guard;
            let Some(it) = s.items.get_mut(id) else {
                return;
            };
            if it.status == Status::Completed {
                return;
            }
            if let Some(t) = s.tasks.get_mut(id) {
                t.again = t.stop.is_cancelled();
                return;
            }
            if it.cookies.is_empty() && !it.cookies_sealed.is_empty() {
                it.cookies = self
                    .vault
                    .open(&it.cookies_sealed)
                    .and_then(|t| serde_json::from_str(&t).ok())
                    .unwrap_or_default();
            }
            it.status = Status::Connecting;
            it.error.clear();
            if it.started_at == 0 {
                it.started_at = now_ms();
            }
            let task = Task {
                stop: CancellationToken::new(),
                ended: CancellationToken::new(),
                progress: Arc::default(),
                samples: VecDeque::new(),
                speed: 0.0,
                eta: 0.0,
                since: Instant::now(),
                again: false,
            };
            let (me, it) = (self.arc(), it.clone());
            let (progress, stop) = (task.progress.clone(), task.stop.clone());
            s.tasks.insert(id.into(), task);
            tokio::spawn(async move {
                let id = it.id.clone();
                let result = match it.kind {
                    Kind::Http => me.run_http(it, progress, stop).await,
                    Kind::Media => me.run_media(it, stop).await,
                };
                me.ended(&id, result);
            });
        }
        self.changed();
    }

    async fn run_http(
        self: &Arc<Self>,
        it: Item,
        progress: Arc<Progress>,
        stop: CancellationToken,
    ) -> Result<Option<PathBuf>, String> {
        let url = Url::parse(&it.url).map_err(|_| "Invalid link")?;
        let mut job = Job::new(url, it.save_path.clone());
        for (k, v) in &it.headers {
            if let (Ok(k), Ok(v)) = (k.parse::<HeaderName>(), HeaderValue::from_str(v)) {
                job.headers.insert(k, v);
            }
        }
        add_referrer(&mut job.headers, &it.referrer);
        job.cookies = it.cookies;
        {
            let s = self.settings.get();
            job.connections = s.connections();
            job.retries = s.retries.max(0.0) as u32;
        }
        job.limiter = self.limiter.clone();
        let (me, id) = (Arc::downgrade(self), it.id);
        let on_server: OnServer = Arc::new(move |info| me.upgrade()?.on_server(&id, info));
        job.on_server = Some(on_server);
        match download(job, progress, stop).await {
            Ok(Outcome::Completed { path, .. }) => Ok(Some(path)),
            Ok(Outcome::Paused) => Ok(None),
            Err(e) => Err(describe(&e)),
        }
    }

    /// Better name, folder and category, unless the user chose them.
    fn on_server(&self, id: &str, info: &ServerInfo) -> Option<PathBuf> {
        let mut guard = self.state();
        let s = &mut *guard;
        let it = s.items.get_mut(id)?;
        it.final_url = info.final_url.to_string();
        it.size = info.size.map_or(-1.0, |n| n as f64);
        it.resumable = info.resumable;
        if it.mime.is_empty() {
            it.mime.clone_from(&info.mime);
        }
        let better = !it.user_named
            && !ext_of(&info.file_name).is_empty()
            && info.file_name != it.file_name
            && (ext_of(&it.file_name).is_empty() || info.named_by_server);
        if !better {
            return None;
        }
        if !it.user_dir {
            let s = self.settings.get();
            it.category = categorize(&info.file_name, &info.mime, &s.categories, it.size as i64);
            it.dir = s.category_dir(&it.category);
        }
        let wanted = it.folder().join(&info.file_name);
        let path = Self::free_for(s, &wanted, id);
        s.items.get_mut(id)?.set_path(path.clone());
        Some(path)
    }

    async fn run_media(
        self: &Arc<Self>,
        it: Item,
        stop: CancellationToken,
    ) -> Result<Option<PathBuf>, String> {
        let (connections, limit) = {
            let s = self.settings.get();
            (s.connections(), s.limit_bytes())
        };
        let id = it.id.clone();
        let me = self.clone();
        let on_event = move |e: MediaEvent| me.on_media(&id, e);
        media::run(&self.tools, it, connections, limit, stop, on_event).await
    }

    fn on_media(&self, id: &str, e: MediaEvent) {
        let became = {
            let mut guard = self.state();
            let s = &mut *guard;
            let (Some(it), Some(task)) = (s.items.get_mut(id), s.tasks.get_mut(id)) else {
                return;
            };
            let status = match e {
                MediaEvent::Progress {
                    downloaded,
                    total,
                    speed,
                    eta,
                } => {
                    task.progress.downloaded.store(downloaded as u64, Relaxed);
                    task.progress.started.store(true, Relaxed);
                    (task.speed, task.eta) = (speed, eta);
                    if total > it.size {
                        it.size = total;
                    }
                    Status::Downloading
                }
                MediaEvent::Merging => {
                    (task.speed, task.eta) = (0.0, 0.0);
                    Status::Merging
                }
            };
            let paused = task.stop.is_cancelled();
            let changed = it.status != status && !paused;
            if changed {
                it.status = status;
            }
            changed
        };
        if became {
            self.changed();
        }
    }

    fn ended(&self, id: &str, result: Result<Option<PathBuf>, String>) {
        let (event, queue, again) = {
            let mut guard = self.state();
            let s = &mut *guard;
            let Some(task) = s.tasks.remove(id) else {
                return;
            };
            task.ended.cancel();
            // removed from the list while it was running
            let Some(it) = s.items.get_mut(id) else {
                return;
            };
            it.active_ms += task.since.elapsed().as_millis() as i64;
            if task.progress.started.load(Relaxed) {
                it.downloaded = task.progress.downloaded.load(Relaxed) as f64;
                it.segments = task
                    .progress
                    .parts
                    .lock()
                    .expect("no panics while locked")
                    .clone();
                it.segments.iter_mut().for_each(|p| p.busy = false);
            }
            let event = match result {
                Ok(Some(path)) => {
                    it.size = fs::metadata(&path).map_or(it.downloaded, |m| m.len() as f64);
                    it.downloaded = it.size;
                    it.segments.clear();
                    it.dir = path.parent().unwrap_or(Path::new("")).into();
                    it.set_path(path);
                    it.status = Status::Completed;
                    it.completed_at = now_ms();
                    Some(Event::Completed(view(it, None)))
                }
                Ok(None) => {
                    // "queued" when the queue took it back in the meantime
                    if it.status != Status::Queued {
                        it.status = Status::Paused;
                    }
                    if it.kind == Kind::Http && !it.resumable {
                        it.downloaded = 0.0;
                    }
                    None
                }
                Err(e) => {
                    it.status = Status::Error;
                    it.error = e;
                    Some(Event::Failed(view(it, None)))
                }
            };
            (event, s.queue_running, task.again)
        };
        // written at once: after a power cut the finished file must not be listed as unfinished
        if matches!(event, Some(Event::Completed(_)))
            && let Some(me) = self.me.upgrade()
        {
            tokio::task::spawn_blocking(move || me.save());
        }
        self.changed();
        if again {
            self.start(id);
        }
        if let Some(e) = event {
            self.emit(e);
        }
        if queue {
            self.fill_queue();
        }
    }

    pub fn pause(&self, id: &str) {
        {
            let mut guard = self.state();
            let s = &mut *guard;
            let Some(it) = s.items.get_mut(id) else {
                return;
            };
            if let Some(t) = s.tasks.get_mut(id) {
                t.stop.cancel();
                t.again = false;
                it.status = Status::Paused;
            } else if it.status == Status::Queued {
                it.status = Status::Paused;
            }
        }
        self.changed();
    }

    pub fn pause_all(&self) {
        let ids: Vec<String> = {
            let mut s = self.state();
            s.queue_running = false;
            s.items
                .values()
                .filter(|i| i.status == Status::Queued || s.tasks.contains_key(&i.id))
                .map(|i| i.id.clone())
                .collect()
        };
        ids.iter().for_each(|id| self.pause(id));
        self.emit(Event::Queue(false));
    }

    // ---------- queue ----------
    pub fn start_queue(&self) {
        {
            let mut guard = self.state();
            let s = &mut *guard;
            s.queue_running = true;
            for it in s.items.values_mut() {
                let running = s.tasks.get(&it.id).is_some_and(|t| !t.stop.is_cancelled());
                if it.in_queue && it.status != Status::Completed && !running {
                    it.status = Status::Queued;
                }
            }
        }
        self.emit(Event::Queue(true));
        self.fill_queue();
    }

    pub fn stop_queue(&self) {
        let ids: Vec<String> = {
            let mut s = self.state();
            s.queue_running = false;
            s.items
                .values()
                .filter(|i| i.in_queue)
                .map(|i| i.id.clone())
                .collect()
        };
        ids.iter().for_each(|id| self.pause(id));
        self.emit(Event::Queue(false));
    }

    fn fill_queue(&self) {
        let max = self.settings.get().max_active.max(1.0) as usize;
        let (next, done) = {
            let mut s = self.state();
            if !s.queue_running {
                return;
            }
            let running = s
                .tasks
                .keys()
                .filter(|id| s.items.get(*id).is_some_and(|i| i.in_queue))
                .count();
            // the list keeps the order in which downloads were added
            let next: Vec<String> = s
                .items
                .values()
                .filter(|i| {
                    i.in_queue && i.status == Status::Queued && !s.tasks.contains_key(&i.id)
                })
                .take(max.saturating_sub(running))
                .map(|i| i.id.clone())
                .collect();
            let waiting = s
                .items
                .values()
                .any(|i| i.in_queue && i.status == Status::Queued);
            let done = running == 0 && next.is_empty() && !waiting;
            if done {
                s.queue_running = false;
            }
            (next, done)
        };
        next.iter().for_each(|id| self.start(id));
        if done {
            self.emit(Event::Queue(false));
            self.emit(Event::QueueDone);
        }
        self.changed();
    }

    pub fn set_queued(&self, ids: &[String], queued: bool) {
        {
            let mut guard = self.state();
            let s = &mut *guard;
            for id in ids {
                let Some(it) = s.items.get_mut(id) else {
                    continue;
                };
                it.in_queue = queued;
                if s.tasks.contains_key(id) || it.status == Status::Completed {
                    continue;
                }
                if queued && s.queue_running {
                    it.status = Status::Queued;
                } else if !queued && it.status == Status::Queued {
                    it.status = Status::Paused;
                }
            }
        }
        self.changed();
        self.fill_queue();
    }

    // ---------- changing ----------
    /// Unfinished parts are always deleted; finished files go to the Recycle Bin when `with_files`.
    /// Returns what could not be deleted.
    pub async fn remove(&self, ids: &[String], with_files: bool) -> Vec<String> {
        let mut gone = vec![];
        {
            let mut s = self.state();
            for id in ids {
                let Some(it) = s.items.shift_remove(id) else {
                    continue;
                };
                let ended = s.tasks.get(id).map(|t| {
                    t.stop.cancel();
                    t.ended.clone()
                });
                gone.push((it, ended));
            }
        }
        self.changed();
        let mut errors = vec![];
        for (it, ended) in gone {
            if let Some(ended) = ended {
                let _ = tokio::time::timeout(Duration::from_secs(5), ended.cancelled()).await;
            }
            errors.extend(self.delete_files(&it, with_files).await);
        }
        if self.is_queue_running() {
            self.fill_queue();
        }
        errors
    }

    async fn delete_files(&self, it: &Item, with_files: bool) -> Vec<String> {
        let done = it.status == Status::Completed;
        let mut files = vec![];
        if it.kind == Kind::Http && !done {
            files.push(suffixed(&it.save_path, ".odmpart"));
            files.push(suffixed(&it.save_path, ".odmstate"));
        }
        if it.kind == Kind::Media && !done {
            files.extend(media::leftovers(it.folder(), &it.stem));
        }
        if done && with_files {
            files.push(it.save_path.clone());
        }
        let mut errors = vec![];
        for f in files.into_iter().filter(|f| f.exists()) {
            let mut result = Ok(());
            // a preview or an antivirus can hold the file for a moment
            for wait in [0, 250, 1000] {
                tokio::time::sleep(Duration::from_millis(wait)).await;
                result = if done {
                    // Windows can take long for this, and must not hold up the downloads meanwhile
                    let (trash, f) = (self.trash.clone(), f.clone());
                    tokio::task::spawn_blocking(move || trash(&f))
                        .await
                        .unwrap_or_else(|e| Err(e.to_string()))
                } else {
                    fs::remove_file(&f).map_err(|e| e.to_string())
                };
                if result.is_ok() {
                    break;
                }
            }
            if let Err(e) = result {
                let name = f.file_name().unwrap_or_default().to_string_lossy();
                errors.push(format!("{name}: {e}"));
            }
        }
        errors
    }

    pub async fn remove_completed(&self) {
        let ids: Vec<String> = {
            let s = self.state();
            s.items
                .values()
                .filter(|i| i.status == Status::Completed)
                .map(|i| i.id.clone())
                .collect()
        };
        self.remove(&ids, false).await;
    }

    pub fn redownload(&self, id: &str) {
        {
            let mut guard = self.state();
            let s = &mut *guard;
            let Some(it) = s.items.get_mut(id).filter(|_| !s.tasks.contains_key(id)) else {
                return;
            };
            for suffix in [".odmpart", ".odmstate"] {
                let _ = fs::remove_file(suffixed(&it.save_path, suffix));
            }
            it.status = Status::Paused;
            it.downloaded = 0.0;
            it.completed_at = 0;
            it.segments.clear();
        }
        self.start(id);
    }

    pub fn rename(&self, id: &str, name: &str) -> Result<(), String> {
        if name.trim().is_empty() {
            return Ok(());
        }
        {
            let mut guard = self.state();
            let s = &mut *guard;
            let Some(it) = s.items.get_mut(id) else {
                return Ok(());
            };
            if s.tasks.contains_key(id) {
                return Err("Pause the download before renaming it".into());
            }
            let to = it.save_path.with_file_name(sanitize_file_name(name));
            if to == it.save_path {
                return Ok(());
            }
            if to.exists() || suffixed(&to, ".odmpart").exists() {
                return Err("A file with this name already exists".into());
            }
            let suffixes: &[&str] = if it.status == Status::Completed {
                &[""]
            } else {
                &[".odmpart", ".odmstate"]
            };
            for x in suffixes {
                let from = suffixed(&it.save_path, x);
                if from.exists() {
                    fs::rename(from, suffixed(&to, x)).map_err(|e| e.to_string())?;
                }
            }
            if it.kind == Kind::Media && it.status != Status::Completed {
                it.stem = to.file_stem().unwrap_or_default().to_string_lossy().into();
            }
            it.set_path(to);
            it.user_named = true;
        }
        self.changed();
        Ok(())
    }

    /// Pauses everything and saves. The app can exit afterwards.
    pub async fn shutdown(&self) {
        let ended: Vec<_> = {
            let mut s = self.state();
            s.queue_running = false;
            s.tasks
                .values()
                .map(|t| {
                    t.stop.cancel();
                    t.ended.clone()
                })
                .collect()
        };
        let all = async {
            for e in &ended {
                e.cancelled().await;
            }
        };
        let _ = tokio::time::timeout(Duration::from_secs(4), all).await;
        self.save();
    }
}

fn seal(vault: &dyn Vault, cookies: &[Cookie]) -> String {
    if cookies.is_empty() {
        return String::new();
    }
    serde_json::to_string(cookies)
        .ok()
        .and_then(|t| vault.seal(&t))
        .unwrap_or_default()
}

pub(crate) fn add_referrer(h: &mut HeaderMap, referrer: &str) {
    if let Ok(v) = HeaderValue::from_str(referrer)
        && !referrer.is_empty()
        && !h.contains_key(REFERER)
    {
        h.insert(REFERER, v);
    }
}

/// With the cause: "error sending request" alone helps nobody.
pub(crate) fn describe(e: &Error) -> String {
    let mut text = e.to_string();
    if let Error::Http(e) = e {
        let mut cause = std::error::Error::source(e);
        while let Some(c) = cause {
            text = format!("Connection problem: {c}");
            cause = c.source();
        }
    }
    text
}
