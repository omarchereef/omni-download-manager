use std::{
    collections::HashSet,
    fs::File,
    io,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::Relaxed},
    },
    time::Duration,
};

use futures_util::StreamExt;
use reqwest::{
    Client, Response, StatusCode, Url,
    header::{CONTENT_RANGE, CONTENT_TYPE, ETAG, HeaderMap, LAST_MODIFIED},
};
use serde::{Deserialize, Serialize};
use tokio::{task::JoinSet, time::sleep};
use tokio_util::sync::CancellationToken;

use crate::{Cookie, Limiter, http, names, unique_path};

/// Parts smaller than twice this are not split. Must stay well above WRITE_SIZE.
const MIN_SPLIT: u64 = 1024 * 1024;
const WRITE_SIZE: usize = 256 * 1024;
const SAVE_EVERY: Duration = Duration::from_secs(2);
const SHOW_EVERY: Duration = Duration::from_millis(400);

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("Server replied {}{}", .0.as_u16(), expired(.0))]
    Status(StatusCode),
    #[error("Invalid link")]
    BadLink,
    #[error("The server took too long to answer")]
    TimedOut,
    #[error("The downloaded file is not the published one, so it was deleted")]
    WrongFile,
    #[error("Too many redirects")]
    TooManyRedirects,
    #[error("The file changed on the server")]
    Changed,
    #[error("The server refused another connection")]
    Refused,
    #[error("The server sent nothing")]
    Empty,
    #[error("Connection problem: {0}")]
    Http(#[from] reqwest::Error),
    #[error("Disk problem: {0}")]
    Disk(#[from] io::Error),
}

fn expired(s: &StatusCode) -> &'static str {
    match s.as_u16() {
        401 | 403 | 404 | 410 => {
            " — the link may have expired; start the download again from the website"
        }
        _ => "",
    }
}

/// What the server says about the file, known when its first answer arrives.
pub struct ServerInfo {
    pub final_url: Url,
    pub size: Option<u64>,
    pub resumable: bool,
    pub mime: String,
    pub file_name: String,
    /// the name comes from the server's headers, not from the address
    pub named_by_server: bool,
}

impl ServerInfo {
    pub(crate) fn new(res: &Response, final_url: &Url) -> Self {
        let h = res.headers();
        let ranged = (res.status() == StatusCode::PARTIAL_CONTENT)
            .then(|| total_size(h))
            .flatten()
            .filter(|s| *s > 0);
        let mime = header(h, CONTENT_TYPE).unwrap_or_default();
        let mime = mime.split(';').next().unwrap_or("").trim().to_string();
        let (file_name, named_by_server) = names::file_name_from(final_url, h, &mime);
        Self {
            final_url: final_url.clone(),
            size: ranged.or_else(|| {
                res.content_length()
                    .filter(|_| res.status() == StatusCode::OK)
            }),
            resumable: ranged.is_some(),
            mime,
            file_name,
            named_by_server,
        }
    }
}

/// Called once with the server's answer. May return a better place for the file.
pub type OnServer = Arc<dyn Fn(&ServerInfo) -> Option<PathBuf> + Send + Sync>;

/// One file to download.
#[derive(Clone)]
pub struct Job {
    pub url: Url,
    pub dest: PathBuf,
    pub headers: HeaderMap,
    pub cookies: Vec<Cookie>,
    pub connections: usize,
    pub retries: u32,
    pub limiter: Arc<Limiter>,
    pub on_server: Option<OnServer>,
}

impl Job {
    pub fn new(url: Url, dest: PathBuf) -> Self {
        let limiter = Arc::new(Limiter::new(0));
        Self {
            url,
            dest,
            headers: HeaderMap::new(),
            cookies: vec![],
            connections: 8,
            retries: 8,
            limiter,
            on_server: None,
        }
    }
}

#[derive(Debug, PartialEq)]
pub enum Outcome {
    /// `restarted`: the file had changed on the server, so the old part was thrown away.
    Completed { path: PathBuf, restarted: bool },
    /// Cancelled. Calling `download` again continues it when the server allows that.
    Paused,
}

/// Live numbers, readable from anywhere while a download runs.
#[derive(Default)]
pub struct Progress {
    pub downloaded: AtomicU64,
    /// 0 = unknown
    pub total: AtomicU64,
    pub connections: AtomicUsize,
    /// data is arriving (or about to)
    pub started: AtomicBool,
    /// how the file is split, refreshed a few times per second
    pub parts: Mutex<Vec<Part>>,
}

/// A piece of the file, as shown in the progress window.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Part {
    pub start: u64,
    /// next byte to write
    pub pos: u64,
    /// last byte, included
    pub end: u64,
    #[serde(skip)]
    pub busy: bool,
}

impl Part {
    fn done(&self) -> bool {
        self.pos > self.end
    }
}

/// Saved next to the partial file (`name.odmstate`). Holds no cookies or headers.
#[derive(Clone, Serialize, Deserialize)]
struct State {
    url: Url,
    final_url: Url,
    size: u64,
    etag: Option<String>,
    last_modified: Option<String>,
    segments: Vec<Part>,
}

pub(crate) fn suffixed(path: &Path, suffix: &str) -> PathBuf {
    let mut p = path.as_os_str().to_owned();
    p.push(suffix);
    p.into()
}

fn header(h: &HeaderMap, name: reqwest::header::HeaderName) -> Option<String> {
    h.get(name)?.to_str().ok().map(str::to_owned)
}

fn total_size(h: &HeaderMap) -> Option<u64> {
    header(h, CONTENT_RANGE)?
        .rsplit('/')
        .next()?
        .trim()
        .parse()
        .ok()
}

impl State {
    fn load(job: &Job) -> Option<Self> {
        let s: Self =
            serde_json::from_slice(&std::fs::read(suffixed(&job.dest, ".odmstate")).ok()?).ok()?;
        let part = std::fs::metadata(suffixed(&job.dest, ".odmpart")).ok()?;
        (s.url == job.url && part.len() == s.size && !s.segments.is_empty()).then_some(s)
    }

    fn save(&self, job: &Job) -> io::Result<()> {
        let (file, tmp) = (
            suffixed(&job.dest, ".odmstate"),
            suffixed(&job.dest, ".odmstate.tmp"),
        );
        std::fs::write(&tmp, serde_json::to_vec(self)?)?;
        std::fs::rename(tmp, file)
    }

    /// Is the answer about another version of the file? Mirrors of one site can give different ETags for the
    /// same file, so the date must differ too when both are known. `size_only` is used after one restart.
    fn changed(&self, h: &HeaderMap, size_only: bool) -> bool {
        if total_size(h).is_some_and(|t| t != self.size) {
            return true;
        }
        if size_only {
            return false;
        }
        let differs = |a: &Option<String>, b: Option<String>| Some(a.as_ref()? != b.as_ref()?);
        let etag = differs(&self.etag, header(h, ETAG));
        match differs(&self.last_modified, header(h, LAST_MODIFIED)) {
            Some(date) => date && etag != Some(false),
            None => etag == Some(true),
        }
    }
}

/// Bytes and parts that are already on disk. Fresher than the list after a crash.
pub(crate) fn on_disk(dest: &Path) -> Option<(u64, Vec<Part>)> {
    let state = std::fs::read(suffixed(dest, ".odmstate")).ok()?;
    let state: State = serde_json::from_slice(&state).ok()?;
    let done = state.segments.iter().map(|s| s.pos - s.start).sum();
    Some((done, state.segments))
}

/// ODM 1.x kept the state of a partial file in its list. Writes it where this engine looks for it. Whatever looks
/// wrong is left alone: that download starts again from zero.
pub(crate) fn adopt(dest: &Path, url: &str, old: OldState) -> Option<()> {
    let part = suffixed(dest, ".odmpart");
    let state_file = suffixed(dest, ".odmstate");
    if state_file.exists() || old.size == 0 || std::fs::metadata(&part).ok()?.len() != old.size {
        return None;
    }
    let mut next = 0;
    for s in &old.segments {
        if s.start != next || s.pos < s.start || s.end < s.start || s.pos > s.end + 1 {
            return None;
        }
        next = s.end + 1;
    }
    let url = Url::parse(url).ok()?;
    let state = State {
        final_url: Url::parse(&old.final_url).unwrap_or_else(|_| url.clone()),
        url,
        size: old.size,
        etag: Some(old.etag).filter(|s| !s.is_empty()),
        last_modified: Some(old.last_modified).filter(|s| !s.is_empty()),
        segments: old.segments,
    };
    (next == state.size).then_some(())?;
    std::fs::write(state_file, serde_json::to_vec(&state).ok()?).ok()
}

/// The fields of a line in ODM 1.x's list that describe its partial file.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct OldState {
    size: u64,
    #[serde(default)]
    final_url: String,
    #[serde(default)]
    etag: String,
    #[serde(default)]
    last_modified: String,
    segments: Vec<Part>,
}

struct Run {
    job: Job,
    client: Client,
    file: Arc<File>,
    state: Mutex<State>,
    progress: Arc<Progress>,
    resumed: bool,
    size_only: bool,
    /// Parts just split off, whose connection the server has not accepted or refused yet.
    unanswered: Mutex<HashSet<u64>>,
}

/// Downloads `job`, continuing an earlier part when there is one. Cancel `stop` to pause.
pub async fn download(
    mut job: Job,
    progress: Arc<Progress>,
    stop: CancellationToken,
) -> Result<Outcome, Error> {
    let client = http::client()?;
    if let Some(dir) = job.dest.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut restarted = false;
    loop {
        match attempt(&mut job, &client, &progress, &stop, restarted).await {
            // never join two versions of a file: start again from zero, once
            Err(Error::Changed) if !restarted => {
                restarted = true;
                let _ = std::fs::remove_file(suffixed(&job.dest, ".odmstate"));
            }
            other => return other,
        }
    }
}

async fn attempt(
    job: &mut Job,
    client: &Client,
    progress: &Arc<Progress>,
    stop: &CancellationToken,
    restarted: bool,
) -> Result<Outcome, Error> {
    let mut part = suffixed(&job.dest, ".odmpart");
    let saved = State::load(job);
    let resumed = saved.is_some();
    let (state, file, first) = match saved {
        Some(state) => (state, File::options().write(true).open(&part)?, None),
        None => {
            let opened = tokio::select! {
                r = open_first(job, client) => r?,
                () = stop.cancelled() => return Ok(Outcome::Paused),
            };
            let (res, final_url) = opened;
            let info = ServerInfo::new(&res, &final_url);
            // asked once: a file that starts again from zero keeps its place
            if let Some(dest) = job.on_server.take().and_then(|f| f(&info)) {
                job.dest = dest;
                part = suffixed(&job.dest, ".odmpart");
            }
            if let Some(dir) = job.dest.parent() {
                std::fs::create_dir_all(dir)?;
            }
            let file = File::create(&part)?;
            let Some(size) = info.size.filter(|_| info.resumable) else {
                return single(job, res, file, progress, stop, restarted).await;
            };
            file.set_len(size)?;
            let state = State {
                url: job.url.clone(),
                final_url,
                size,
                etag: header(res.headers(), ETAG),
                last_modified: header(res.headers(), LAST_MODIFIED),
                segments: vec![Part {
                    start: 0,
                    pos: 0,
                    end: size - 1,
                    busy: false,
                }],
            };
            state.save(job)?;
            (state, file, Some(res))
        }
    };
    progress.total.store(state.size, Relaxed);
    progress.downloaded.store(
        state.segments.iter().map(|s| s.pos - s.start).sum(),
        Relaxed,
    );
    let run = Arc::new(Run {
        job: job.clone(),
        client: client.clone(),
        file: Arc::new(file),
        state: Mutex::new(state),
        progress: progress.clone(),
        resumed,
        size_only: restarted,
        unanswered: Mutex::default(),
    });
    run.show();
    progress.started.store(true, Relaxed);
    let result = run.clone().parts(first, stop).await;
    run.show();
    progress.connections.store(0, Relaxed);
    // stopped workers can leave a write running: it must not land in a file that starts again from zero
    while Arc::strong_count(&run.file) > 1 {
        sleep(Duration::from_millis(1)).await;
    }
    // on success the state is removed; otherwise it is what lets the next call continue
    match result {
        Ok(true) => finish(job, run.file.clone(), restarted).await,
        Ok(false) => run.save().map(|()| Outcome::Paused),
        Err(e) => {
            run.save()?;
            Err(e)
        }
    }
}

/// The first request IS the download, so links that work only once are not wasted on a test.
async fn open_first(job: &Job, client: &Client) -> Result<(Response, Url), Error> {
    let (mut res, mut url) = http::get(
        client,
        &job.url,
        &job.headers,
        &job.cookies,
        Some("0-".into()),
    )
    .await?;
    if res.status().is_client_error() {
        // some servers refuse a range, and empty files can't have one
        (res, url) = http::get(client, &job.url, &job.headers, &job.cookies, None).await?;
    }
    if !res.status().is_success() {
        return Err(Error::Status(res.status()));
    }
    Ok((res, url))
}

/// The server can't resume: one connection, always from zero.
async fn single(
    job: &Job,
    res: Response,
    file: File,
    progress: &Progress,
    stop: &CancellationToken,
    restarted: bool,
) -> Result<Outcome, Error> {
    progress
        .total
        .store(res.content_length().unwrap_or(0), Relaxed);
    progress.downloaded.store(0, Relaxed);
    progress.connections.store(1, Relaxed);
    progress
        .parts
        .lock()
        .expect("no panics while locked")
        .clear();
    progress.started.store(true, Relaxed);
    let file = Arc::new(file);
    let mut body = Body {
        res: Box::pin(res.bytes_stream()),
        buf: Vec::new(),
        failed: None,
    };
    let mut pos = 0;
    loop {
        let chunk = tokio::select! {
            c = body.next() => c?,
            () = stop.cancelled() => {
                progress.connections.store(0, Relaxed);
                return Ok(Outcome::Paused);
            }
        };
        if chunk.is_empty() {
            break;
        }
        let n = chunk.len();
        job.limiter.take(n).await;
        write_at(&file, chunk, pos).await?;
        pos += n as u64;
        progress.downloaded.store(pos, Relaxed);
    }
    progress.connections.store(0, Relaxed);
    finish(job, file, restarted).await
}

async fn finish(job: &Job, file: Arc<File>, restarted: bool) -> Result<Outcome, Error> {
    let synced = file.clone();
    tokio::task::spawn_blocking(move || synced.sync_all())
        .await
        .expect("sync does not panic")?;
    drop(file);
    let path = unique_path(&job.dest);
    std::fs::rename(suffixed(&job.dest, ".odmpart"), &path)?;
    let _ = std::fs::remove_file(suffixed(&job.dest, ".odmstate"));
    Ok(Outcome::Completed { path, restarted })
}

impl Run {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().expect("no panics while locked")
    }

    fn show(&self) {
        let parts = self.state().segments.clone();
        *self.progress.parts.lock().expect("no panics while locked") = parts;
    }

    fn save(&self) -> Result<(), Error> {
        let copy = self.state().clone();
        Ok(copy.save(&self.job)?)
    }

    /// Ok(true) = every part is done, Ok(false) = paused.
    async fn parts(
        self: Arc<Self>,
        first: Option<Response>,
        stop: &CancellationToken,
    ) -> Result<bool, Error> {
        let mut active = JoinSet::new();
        let mut max = self.job.connections.max(1);
        if first.is_some() {
            self.state().segments[0].busy = true;
            active.spawn(self.clone().worker(0, first));
        }
        let mut save = tokio::time::interval(SAVE_EVERY);
        let mut show = tokio::time::interval(SHOW_EVERY);
        loop {
            while active.len() < max {
                // after a refusal, only a lone connection may take what is left
                let Some(start) = self.next_part() else { break };
                active.spawn(self.clone().worker(start, None));
            }
            self.progress.connections.store(active.len(), Relaxed);
            tokio::select! {
                () = stop.cancelled() => {
                    // a write in progress may still land, but its bytes are not counted, so they are fetched again
                    active.shutdown().await;
                    return Ok(false);
                }
                _ = save.tick() => self.save()?,
                _ = show.tick() => self.show(),
                done = active.join_next() => match done {
                    None => return Ok(true),
                    Some(joined) => match joined.expect("workers do not panic") {
                        Ok(()) => {}
                        Err((start, Error::Refused)) if self.give_back(start) || max > 1 => max = 1,
                        Err((_, e)) => {
                            active.shutdown().await;
                            return Err(e);
                        }
                    },
                },
            }
        }
    }

    /// A waiting part, or the second half of the biggest part being downloaded (like IDM).
    fn next_part(&self) -> Option<u64> {
        let mut s = self.state();
        if let Some(seg) = s.segments.iter_mut().find(|s| !s.busy && !s.done()) {
            seg.busy = true;
            return Some(seg.start);
        }
        let big = s
            .segments
            .iter_mut()
            .filter(|s| !s.done())
            .max_by_key(|s| s.end - s.pos)?;
        let left = big.end - big.pos;
        if left < 2 * MIN_SPLIT {
            return None;
        }
        let start = big.pos + left / 2;
        let end = std::mem::replace(&mut big.end, start - 1);
        s.segments.push(Part {
            start,
            pos: start,
            end,
            busy: true,
        });
        s.segments.sort_by_key(|s| s.start);
        self.unanswered().insert(start);
        Some(start)
    }

    fn unanswered(&self) -> MutexGuard<'_, HashSet<u64>> {
        self.unanswered.lock().expect("no panics while locked")
    }

    /// Some links work only once. So a connection that reached the end of its part stays open until the part after
    /// it is accepted by the server: if it is refused, this connection goes on with it. True = the part has grown.
    async fn grows(&self, start: u64) -> bool {
        for _ in 0..500 {
            {
                let s = self.state();
                let Some(seg) = s.segments.iter().find(|x| x.start == start) else {
                    return false;
                };
                if !seg.done() {
                    return true;
                }
                if !self.unanswered().contains(&(seg.end + 1)) {
                    return false;
                }
            }
            sleep(Duration::from_millis(10)).await;
        }
        false
    }

    /// Returns a refused, untouched part to the one before it, whose connection may still cover it.
    fn give_back(&self, start: u64) -> bool {
        let mut s = self.state();
        let Some(i) = s
            .segments
            .iter()
            .position(|x| x.start == start && x.pos == start)
        else {
            return false;
        };
        self.unanswered().remove(&start);
        s.segments[i].busy = false;
        if i == 0 || !s.segments[i - 1].busy {
            return false;
        }
        s.segments[i - 1].end = s.segments[i].end;
        s.segments.remove(i);
        true
    }

    async fn worker(
        self: Arc<Self>,
        start: u64,
        mut first: Option<Response>,
    ) -> Result<(), (u64, Error)> {
        let mut failures = 0;
        loop {
            let before = {
                let mut s = self.state();
                let seg = s
                    .segments
                    .iter_mut()
                    .find(|x| x.start == start)
                    .expect("parts in use are not removed");
                if seg.done() {
                    // in the same lock as the check, so the part can't grow after we leave it
                    seg.busy = false;
                    return Ok(());
                }
                seg.pos
            };
            let result = self.fetch(start, first.take()).await;
            let pos = self
                .state()
                .segments
                .iter()
                .find(|x| x.start == start)
                .map_or(before, |s| s.pos);
            if pos > before {
                failures = 0;
            }
            let e = match result {
                Ok(()) if pos > before => continue,
                Ok(()) => Error::Empty,
                Err(e) => e,
            };
            failures += 1;
            let retry = match &e {
                Error::Http(_) | Error::Empty => true,
                Error::Status(s) => {
                    pos > start && (s.is_server_error() || matches!(s.as_u16(), 408 | 429))
                }
                _ => false,
            };
            if !retry || failures > self.job.retries {
                // a part that never started was refused as an extra connection
                let refused = pos == start && matches!(e, Error::Status(_));
                return Err((
                    start,
                    if refused && self.has_others(start) {
                        Error::Refused
                    } else {
                        e
                    },
                ));
            }
            sleep(Duration::from_secs(u64::from(failures * failures).min(15))).await;
        }
    }

    fn has_others(&self, start: u64) -> bool {
        self.state()
            .segments
            .iter()
            .any(|s| s.start != start && s.busy)
    }

    /// One request for what is left of a part. Ok = the answer ended or the part is complete.
    async fn fetch(&self, start: u64, first: Option<Response>) -> Result<(), Error> {
        let res = match first {
            Some(r) => r,
            None => self.request(start).await?,
        };
        let mut body = Body {
            res: Box::pin(res.bytes_stream()),
            buf: Vec::new(),
            failed: None,
        };
        loop {
            let mut chunk = body.next().await?;
            if chunk.is_empty() {
                return Ok(());
            }
            let (pos, beyond) = {
                let s = self.state();
                let seg = s
                    .segments
                    .iter()
                    .find(|x| x.start == start)
                    .expect("parts in use are not removed");
                // the end moves when another connection takes over half of this part
                let len = (seg.end + 1 - seg.pos).min(chunk.len() as u64);
                (seg.pos, chunk.split_off(len as usize))
            };
            let n = chunk.len();
            self.job.limiter.take(n).await;
            write_at(&self.file, chunk, pos).await?;
            self.progress.downloaded.fetch_add(n as u64, Relaxed);
            let done = {
                let mut s = self.state();
                let seg = s
                    .segments
                    .iter_mut()
                    .find(|x| x.start == start)
                    .expect("parts in use are not removed");
                seg.pos += n as u64;
                seg.done()
            };
            if done && !self.grows(start).await {
                return Ok(());
            }
            body.buf = beyond;
        }
    }

    async fn request(&self, start: u64) -> Result<Response, Error> {
        let mut renewed = false;
        loop {
            let (url, range) = {
                let s = self.state();
                let seg = s
                    .segments
                    .iter()
                    .find(|x| x.start == start)
                    .expect("parts in use are not removed");
                (s.final_url.clone(), format!("{}-{}", seg.pos, seg.end))
            };
            let from = if renewed { &self.job.url } else { &url };
            let (res, final_url) = http::get(
                &self.client,
                from,
                &self.job.headers,
                &self.job.cookies,
                Some(range),
            )
            .await?;
            match res.status().as_u16() {
                206 if self.state().changed(res.headers(), self.size_only) => {
                    return Err(Error::Changed);
                }
                206 => {
                    if renewed {
                        self.state().final_url = final_url;
                    }
                    self.unanswered().remove(&start);
                    return Ok(res);
                }
                // the whole file, or "no such range": what we resumed is not there any more
                200 | 416 if self.resumed && !self.size_only => return Err(Error::Changed),
                // a signed address that expired: ask the original link for a new one
                401 | 403 | 404 | 410 if !renewed && url != self.job.url => renewed = true,
                _ => return Err(Error::Status(res.status())),
            }
        }
    }
}

/// Joins small network chunks, so the disk gets fewer, bigger writes.
struct Body<S> {
    res: S,
    buf: Vec<u8>,
    failed: Option<reqwest::Error>,
}

impl<S, B> Body<S>
where
    S: futures_util::Stream<Item = reqwest::Result<B>> + Unpin,
    B: AsRef<[u8]>,
{
    /// Empty = the answer is complete. Bytes received before an error are returned first.
    async fn next(&mut self) -> Result<Vec<u8>, Error> {
        while self.buf.len() < WRITE_SIZE && self.failed.is_none() {
            match self.res.next().await {
                Some(Ok(b)) => self.buf.extend_from_slice(b.as_ref()),
                Some(Err(e)) => self.failed = Some(e),
                None => break,
            }
        }
        if self.buf.is_empty()
            && let Some(e) = self.failed.take()
        {
            return Err(e.into());
        }
        Ok(std::mem::take(&mut self.buf))
    }
}

async fn write_at(file: &Arc<File>, data: Vec<u8>, pos: u64) -> io::Result<()> {
    let file = file.clone();
    tokio::task::spawn_blocking(move || write_all_at(&file, &data, pos))
        .await
        .expect("writing does not panic")
}

#[cfg(unix)]
fn write_all_at(file: &File, data: &[u8], pos: u64) -> io::Result<()> {
    std::os::unix::fs::FileExt::write_all_at(file, data, pos)
}

#[cfg(windows)]
fn write_all_at(file: &File, mut data: &[u8], mut pos: u64) -> io::Result<()> {
    while !data.is_empty() {
        let n = std::os::windows::fs::FileExt::seek_write(file, data, pos)?;
        if n == 0 {
            return Err(io::ErrorKind::WriteZero.into());
        }
        data = &data[n..];
        pos += n as u64;
    }
    Ok(())
}
