//! The whole app without windows: list, queue, browser API, pages and updates, against a local web server.
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicU32, AtomicUsize, Ordering::Relaxed},
    },
    time::Duration,
};

use axum::{
    Router,
    body::Body,
    extract::Request,
    http::{HeaderValue, StatusCode},
    response::Response,
};
use odm_core::*;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::time::sleep;

// ---------- a web server ----------
#[derive(Clone, Default)]
struct Page {
    data: Vec<u8>,
    headers: Vec<(&'static str, String)>,
    status: u16,
    /// pause after every 64 KB
    slow: bool,
}

#[derive(Default)]
struct Web {
    pages: Mutex<HashMap<String, Page>>,
    /// host + path → cookie
    cookies: Mutex<HashMap<String, String>>,
    running: AtomicUsize,
    most: AtomicUsize,
    port: Mutex<u16>,
}

struct Running(Arc<Web>);
impl Drop for Running {
    fn drop(&mut self) {
        self.0.running.fetch_sub(1, Relaxed);
    }
}

impl Web {
    async fn start() -> Arc<Self> {
        let web = Arc::new(Self::default());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        *web.port.lock().unwrap() = listener.local_addr().unwrap().port();
        let w = web.clone();
        let router = Router::new().fallback(move |r: Request| {
            let w = w.clone();
            async move { w.answer(r) }
        });
        tokio::spawn(async move { axum::serve(listener, router).await });
        web
    }

    fn answer(self: &Arc<Self>, r: Request) -> Response {
        let head = |n: &str| {
            r.headers()
                .get(n)
                .and_then(|v| v.to_str().ok())
                .unwrap_or("")
                .to_string()
        };
        let path = r.uri().path().to_string();
        let host = head("host").split(':').next().unwrap().to_string();
        self.cookies
            .lock()
            .unwrap()
            .insert(host + &path, head("cookie"));
        let Some(p) = self.pages.lock().unwrap().get(&path).cloned() else {
            let mut r = Response::new(Body::empty());
            *r.status_mut() = StatusCode::NOT_FOUND;
            return r;
        };
        let (len, mut from, mut to, mut code) = (p.data.len(), 0, p.data.len(), 200);
        let range = head("range");
        if let Some((a, b)) = range.strip_prefix("bytes=").and_then(|r| r.split_once('-'))
            && p.status == 0
            && len > 0
        {
            from = a.parse().unwrap();
            to = b.parse().map_or(len, |b: usize| (b + 1).min(len));
            code = 206;
        }
        let chunks: Vec<Vec<u8>> = p.data[from..to].chunks(65536).map(<[u8]>::to_vec).collect();
        self.running.fetch_add(1, Relaxed);
        self.most.fetch_max(self.running.load(Relaxed), Relaxed);
        let state = (chunks.into_iter(), Running(self.clone()), p.slow);
        let body = futures_util::stream::unfold(state, |(mut c, r, slow)| async move {
            let next = c.next()?;
            if slow {
                sleep(Duration::from_millis(60)).await;
            }
            Some((Ok::<_, std::io::Error>(next), (c, r, slow)))
        });
        let mut res = Response::new(Body::from_stream(body));
        *res.status_mut() =
            StatusCode::from_u16(if p.status > 0 { p.status } else { code }).unwrap();
        let h = res.headers_mut();
        h.insert("content-length", HeaderValue::from(to - from));
        if code == 206 {
            let v = format!("bytes {from}-{}/{len}", to - 1);
            h.insert("content-range", v.parse().unwrap());
        }
        for (k, v) in p.headers {
            h.insert(k, HeaderValue::from_bytes(v.as_bytes()).unwrap());
        }
        res
    }

    fn put(&self, path: &str, data: impl Into<Vec<u8>>, headers: &[(&'static str, &str)]) {
        let headers = headers.iter().map(|(k, v)| (*k, v.to_string())).collect();
        let page = Page {
            data: data.into(),
            headers,
            ..Page::default()
        };
        self.pages.lock().unwrap().insert(path.into(), page);
    }

    fn slow(&self, path: &str, len: usize) {
        let page = Page {
            data: (0..len).map(|i| (i * 7 / 3) as u8).collect(),
            slow: true,
            ..Page::default()
        };
        self.pages.lock().unwrap().insert(path.into(), page);
    }

    fn url(&self, path: &str) -> String {
        format!("http://127.0.0.1:{}{path}", self.port.lock().unwrap())
    }
}

// ---------- ODM ----------
struct Upside;
impl Vault for Upside {
    fn seal(&self, t: &str) -> Option<String> {
        Some(t.chars().rev().collect())
    }
    fn open(&self, t: &str) -> Option<String> {
        self.seal(t)
    }
}

#[derive(Default)]
struct Calls(Mutex<Vec<String>>);
impl Calls {
    fn add(&self, s: String) {
        self.0.lock().unwrap().push(s);
    }
    fn count(&self, s: &str) -> usize {
        self.0
            .lock()
            .unwrap()
            .iter()
            .filter(|x| x.starts_with(s))
            .count()
    }
}
impl Host for Calls {
    fn notify(&self, title: &str, _: &str) {
        self.add(format!("notify {title}"));
    }
    fn show_main(&self) {
        self.add("main".into());
    }
    fn show_info(&self, d: Described) {
        self.add(format!("info {}", serde_json::to_string(&d).unwrap()));
    }
    fn show_progress(&self, _: &str) {
        self.add("progress".into());
    }
    fn ask_pair(&self, who: Paired) {
        self.add(format!("ask {}", who.browser));
    }
    fn quit(&self) {
        self.add("quit".into());
    }
}

struct Odm {
    app: Arc<App>,
    calls: Arc<Calls>,
    dir: PathBuf,
}

fn temp() -> PathBuf {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let n = NEXT.fetch_add(1, Relaxed);
    let dir = std::env::temp_dir().join(format!("odm-app-{}-{n}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn odm_in(dir: PathBuf) -> Odm {
    let calls = Arc::new(Calls::default());
    let settings = Arc::new(SettingsStore::load(&dir, dir.join("dl")));
    let tools = Arc::new(Tools::new(dir.join("tools")));
    let c = calls.clone();
    let manager = Manager::new(
        &dir,
        settings.clone(),
        tools.clone(),
        Box::new(Upside),
        Box::new(|p| fs::remove_file(p).map_err(|e| e.to_string())),
        Box::new(move |e| match e {
            Event::Completed(v) => c.add(format!("completed {}", v.file_name)),
            Event::Failed(v) => c.add(format!("failed {}", v.error)),
            Event::QueueDone => c.add("queue done".into()),
            _ => {}
        }),
    );
    tokio::spawn(manager.clone().run());
    let config = AppConfig {
        version: "2.0.0".into(),
    };
    let app = App::new(config, settings, manager, tools, calls.clone());
    Odm {
        app: Arc::new(app),
        calls,
        dir,
    }
}

fn odm() -> Odm {
    odm_in(temp())
}

impl Odm {
    fn get(&self, id: &str) -> View {
        self.app.manager.get(id).unwrap()
    }
    async fn ends(&self, id: &str) -> View {
        until(|| matches!(self.get(id).status, Status::Completed | Status::Error)).await;
        self.get(id)
    }
    fn saved(&self) -> String {
        self.app.manager.save();
        fs::read_to_string(self.dir.join("downloads.json")).unwrap()
    }
}

async fn until(ok: impl Fn() -> bool) {
    for _ in 0..1500 {
        if ok() {
            return;
        }
        sleep(Duration::from_millis(10)).await;
    }
    panic!("timed out");
}

fn new(url: String) -> NewDownload {
    NewDownload {
        url,
        ..NewDownload::default()
    }
}

fn cookie(domain: &str, value: &str) -> Cookie {
    serde_json::from_value(
        json!({ "name": "sid", "value": value, "domain": domain, "hostOnly": true }),
    )
    .unwrap()
}

// ---------- tests ----------
#[tokio::test(flavor = "multi_thread")]
async fn the_servers_name_decides_the_folder() {
    let (web, o) = (Web::start().await, odm());
    web.put(
        "/get",
        vec![1; 3000],
        &[("content-disposition", "attachment; filename=\"فيلم.mp4\"")],
    );
    let m = &o.app.manager;
    let id = m.add(new(web.url("/get"))).unwrap();
    let v = o.ends(&id).await;
    assert_eq!(v.error, "");
    assert_eq!(
        v.save_path,
        o.dir.join("dl").join("Videos").join("فيلم.mp4")
    );
    assert_eq!((v.category.as_str(), v.size), ("video", 3000.0));
    // the same link again never overwrites the first file
    let again = o.ends(&m.add(new(web.url("/get"))).unwrap()).await;
    assert_eq!(again.file_name, "فيلم (1).mp4");
    // a name and folder chosen by the user stay
    let chosen = NewDownload {
        file_name: "mine.bin".into(),
        dir: o.dir.join("here").display().to_string(),
        ..new(web.url("/get"))
    };
    let v = o.ends(&m.add(chosen).unwrap()).await;
    assert_eq!(v.save_path, o.dir.join("here").join("mine.bin"));
    assert_eq!(o.calls.count("completed"), 3);
    assert!(m.add(new("file:///etc/passwd".into())).is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn cookies_stay_with_their_site_and_are_never_saved_as_text() {
    let (web, o) = (Web::start().await, odm());
    web.put("/file.png", "x", &[]);
    web.pages.lock().unwrap().insert(
        "/go.png".into(),
        Page {
            status: 302,
            headers: vec![("location", web.url("/file.png"))],
            ..Page::default()
        },
    );
    let start = NewDownload {
        cookies: vec![cookie("localhost", "topsecret")],
        ..new(web.url("/go.png").replace("127.0.0.1", "localhost"))
    };
    let id = o.app.manager.add(start).unwrap();
    assert_eq!(o.ends(&id).await.error, "");
    let seen = web.cookies.lock().unwrap().clone();
    assert_eq!(seen["localhost/go.png"], "sid=topsecret");
    assert_eq!(seen["127.0.0.1/file.png"], "");
    let saved = o.saved();
    assert!(!saved.contains("topsecret") && saved.contains("terces"));
    // after a restart the saved cookies still work
    let o = odm_in(o.dir.clone());
    web.cookies.lock().unwrap().clear();
    o.app.manager.redownload(&id);
    assert_eq!(o.ends(&id).await.error, "");
    assert_eq!(
        web.cookies.lock().unwrap()["localhost/go.png"],
        "sid=topsecret"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn reads_the_list_of_odm_1() {
    let dir = temp();
    let old = |id: &str, more: Value| {
        let mut v = json!({ "id": id, "kind": "http", "url": "https://a.test/f.zip", "finalUrl": null, "status": "downloading",
            "category": "compressed", "headers": { "Cookie": "x=old1; y=a=b" }, "savePath": dir.join(id), "size": -1,
            "segments": [{ "start": 0, "end": 9, "pos": 4 }], "somethingNew": 1 });
        v.as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        v
    };
    let list = json!([
        old("1", json!({})),
        old("2", json!({ "category": "image", "inQueue": true })),
        old("3", json!({ "status": "completed" })),
        "nonsense"
    ]);
    fs::write(dir.join("downloads.json"), list.to_string()).unwrap();
    let o = odm_in(dir);
    let states: Vec<_> = o.app.manager.list().iter().map(|v| v.status).collect();
    assert_eq!(states, [Status::Paused, Status::Paused, Status::Completed]);
    let saved = o.saved();
    assert!(!saved.contains("old1") && saved.contains("1dlo"));
    assert_eq!(saved.matches("cookiesSealed").count(), 1);
    // a test build only takes what is finished
    let other = odm();
    assert_eq!(
        other
            .app
            .manager
            .import_completed(&o.dir.join("downloads.json")),
        1
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn continues_what_odm_1_left_unfinished() {
    let web = Web::start().await;
    let data: Vec<u8> = (0..3_000_000u32).map(|i| (i % 251) as u8).collect();
    web.pages.lock().unwrap().insert(
        "/f.zip".into(),
        Page {
            data: data.clone(),
            headers: vec![("etag", "\"1\"".into())],
            ..Page::default()
        },
    );
    let url = format!("http://127.0.0.1:{}/f.zip", web.port.lock().unwrap());
    let dir = temp();
    // the parts already there are marked, to see that they are kept and the rest is fetched
    let (a, b) = (1_000_000, 2_000_000);
    let item = |id: &str, etag: &str| {
        let path = dir.join(format!("{id}.zip"));
        let mut part = vec![0u8; data.len()];
        part[..a].fill(255);
        part[b..b + 500_000].fill(254);
        fs::write(dir.join(format!("{id}.zip.odmpart")), part).unwrap();
        json!({ "id": id, "kind": "http", "url": url, "finalUrl": url, "status": "paused", "fileName": format!("{id}.zip"),
            "savePath": path, "dir": dir, "category": "compressed", "size": data.len(), "etag": etag, "lastModified": "",
            "probed": true, "resumable": true, "userNamed": true, "headers": {},
            "segments": [{ "start": 0, "pos": a, "end": b - 1 }, { "start": b, "pos": b + 500_000, "end": data.len() - 1 }] })
    };
    let list = json!([item("same", "\"1\""), item("changed", "\"0\"")]);
    fs::write(dir.join("downloads.json"), list.to_string()).unwrap();
    let o = odm_in(dir.clone());
    for id in ["same", "changed"] {
        o.app.manager.start(id);
        assert_eq!(o.ends(id).await.status, Status::Completed);
    }
    let mut kept = data.clone();
    kept[..a].fill(255);
    kept[b..b + 500_000].fill(254);
    assert!(fs::read(dir.join("same.zip")).unwrap() == kept);
    assert!(fs::read(dir.join("changed.zip")).unwrap() == data);
}

#[tokio::test(flavor = "multi_thread")]
async fn pause_resume_rename_and_remove() {
    let (web, o) = (Web::start().await, odm());
    web.slow("/big.bin", 20_000_000);
    let m = &o.app.manager;
    let id = m.add(new(web.url("/big.bin"))).unwrap();
    until(|| o.get(&id).downloaded > 3e6).await;
    until(|| o.get(&id).speed > 0.0 && o.get(&id).connections > 1).await;
    m.pause(&id);
    m.start(&id); // before it has really stopped
    until(|| o.get(&id).status == Status::Downloading).await;
    m.pause(&id);
    until(|| m.active_count() == 0).await;
    let v = o.get(&id);
    assert_eq!(v.status, Status::Paused);
    assert!(v.downloaded > 3e6 && v.segments.len() > 1);
    m.rename(&id, "other.bin").unwrap();
    m.save();

    // the app is closed and opened again
    let o = odm_in(o.dir.clone());
    let m = &o.app.manager;
    assert_eq!(o.get(&id).downloaded, v.downloaded);
    m.start(&id);
    let v = o.ends(&id).await;
    assert_eq!(v.error, "");
    assert!(v.save_path.ends_with("other.bin"));
    assert!(fs::read(&v.save_path).unwrap() == web.pages.lock().unwrap()["/big.bin"].data);

    // removing a finished download keeps the file, unless asked
    m.redownload(&id);
    until(|| o.get(&id).downloaded > 1e6).await;
    let folder = v.save_path.parent().unwrap();
    assert!(m.remove(std::slice::from_ref(&id), false).await.is_empty());
    assert!(m.get(&id).is_none());
    let left: Vec<_> = fs::read_dir(folder)
        .unwrap()
        .flatten()
        .map(|e| e.file_name())
        .collect();
    assert_eq!(
        left,
        ["other.bin"],
        "the unfinished copy is deleted, the old file is not"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn the_queue_respects_its_limit_and_ends() {
    let (web, o) = (Web::start().await, odm());
    o.app.settings.change(|s| s.max_active = 2.0).unwrap();
    for i in 0..5 {
        web.slow(&format!("/{i}.bin"), 400_000);
    }
    web.pages.lock().unwrap().remove("/3.bin"); // one of them fails
    let m = &o.app.manager;
    let add = |i| {
        m.add(NewDownload {
            queue: true,
            ..new(web.url(&format!("/{i}.bin")))
        })
    };
    let ids: Vec<_> = (0..5).map(|i| add(i).unwrap()).collect();
    assert_eq!(m.active_count(), 0);
    m.start_queue();
    until(|| o.calls.count("queue done") == 1).await;
    assert_eq!(web.most.load(Relaxed), 2);
    let done = |id: &String| o.get(id).status == Status::Completed;
    assert_eq!(
        ids.iter().map(done).collect::<Vec<_>>(),
        [true, true, true, false, true]
    );
    assert!(
        o.get(&ids[3])
            .error
            .starts_with("Server replied 404 — the link may have expired")
    );
    assert!(!m.is_queue_running());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_stopped_queue_starts_nothing_more() {
    let (web, o) = (Web::start().await, odm());
    let m = &o.app.manager;
    for i in 0..5 {
        web.slow(&format!("/{i}.bin"), 3_000_000);
        m.add(NewDownload {
            queue: true,
            ..new(web.url(&format!("/{i}.bin")))
        })
        .unwrap();
    }
    m.start_queue();
    until(|| m.active_count() == 3).await;
    m.stop_queue();
    until(|| m.active_count() == 0).await;
    sleep(Duration::from_millis(100)).await;
    assert!(m.list().iter().all(|v| v.status == Status::Paused));
    // stopped and started at once: everything is taken back
    m.start_queue();
    m.stop_queue();
    m.start_queue();
    until(|| o.calls.count("queue done") == 1).await;
    assert!(m.list().iter().all(|v| v.status == Status::Completed));
}

/// (status code, body) of a call to ODM's API, with headers a browser can't fake for a page.
async fn call(
    port: u16,
    path: &str,
    headers: &[(&str, &str)],
    body: Option<Value>,
) -> (u16, Value) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut s = tokio::net::TcpStream::connect(("127.0.0.1", port))
        .await
        .unwrap();
    let mut text = format!(
        "{} {path} HTTP/1.1\r\nConnection: close\r\n",
        if body.is_some() { "POST" } else { "GET" }
    );
    if !headers.iter().any(|(k, _)| *k == "Host") {
        text += &format!("Host: 127.0.0.1:{port}\r\n");
    }
    for (k, v) in headers {
        text += &format!("{k}: {v}\r\n");
    }
    let body = body.map(|b| b.to_string()).unwrap_or_default();
    text += &format!("Content-Length: {}\r\n\r\n{body}", body.len());
    s.write_all(text.as_bytes()).await.unwrap();
    let mut out = String::new();
    s.read_to_string(&mut out).await.unwrap();
    let (head, body) = out.split_once("\r\n\r\n").unwrap();
    let code = head.split(' ').nth(1).unwrap().parse().unwrap();
    (code, serde_json::from_str(body).unwrap_or(Value::Null))
}

#[tokio::test(flavor = "multi_thread")]
async fn the_api_obeys_only_approved_extensions() {
    let o = odm();
    let port = serve(o.app.clone(), 17812).await.unwrap();
    let (good, bad) = ("ab".repeat(32), "cd".repeat(32));
    let ext = ("Origin", "chrome-extension://aaaa");
    let evil = ("Origin", "chrome-extension://bbbb");
    let code = async |path, h: &[(&str, &str)]| call(port, path, h, None).await.0;
    assert_eq!(code("/api/ping", &[]).await, 200);
    assert_eq!(code("/api/open", &[]).await, 401);
    assert_eq!(code("/api/open", &[ext, ("X-ODM-Token", &good)]).await, 401);
    assert_eq!(
        code("/api/ping", &[("Origin", "https://evil.test")]).await,
        403
    );
    assert_eq!(code("/api/ping", &[("Origin", "null")]).await, 403);
    assert_eq!(code("/api/ping", &[("Host", "evil.test")]).await, 403);
    let pair = async |token: &str, origin| {
        let b = json!({ "token": token, "browser": "Chrome <b>" });
        let (_, v) = call(port, "/api/pair", &[origin], Some(b)).await;
        v["status"].as_str().unwrap_or("error").to_string()
    };
    let p = &o.app.pairing;
    assert_eq!(pair("short", ext).await, "error");
    assert_eq!(pair(&good, ext).await, "pending");
    assert_eq!(pair(&good, ext).await, "pending");
    assert_eq!(pair(&bad, evil).await, "busy");
    assert_eq!(o.calls.count("ask Chrome b"), 1);
    p.answer("another question", true);
    assert_eq!(pair(&good, ext).await, "pending");
    p.answer(&p.pending().unwrap().id, true);
    assert_eq!(pair(&good, ext).await, "allowed");
    assert_eq!(code("/api/open", &[ext, ("X-ODM-Token", &good)]).await, 200);
    assert_eq!(o.calls.count("main"), 1);
    assert_eq!(pair(&bad, evil).await, "pending");
    p.answer(&p.pending().unwrap().id, false);
    assert_eq!(pair(&bad, evil).await, "blocked");
    assert_eq!(pair(&"ef".repeat(32), evil).await, "blocked");
    assert_eq!(code("/api/open", &[evil, ("X-ODM-Token", &bad)]).await, 401);
    let saved = fs::read_to_string(o.dir.join("settings.json")).unwrap();
    assert!(!saved.contains(&good) && saved.contains("chrome-extension://aaaa"));
    p.clear();
    assert_eq!(code("/api/open", &[ext, ("X-ODM-Token", &good)]).await, 401);
    // a second ODM takes the next port
    assert_eq!(serve(o.app.clone(), port).await, Some(port + 1));
}

#[tokio::test(flavor = "multi_thread")]
async fn downloads_from_the_browser() {
    let (web, o) = (Web::start().await, odm());
    web.put("/a.zip", vec![5; 5000], &[]);
    let ask = async |route, body| o.app.call(route, body, "").await.unwrap();
    // "Ask before downloading" is on: nothing starts, and the link is not touched
    let body = json!({ "url": web.url("/a.zip"), "fileName": null, "size": 5000, "fromBrowser": true,
        "cookies": [{ "name": "a", "value": "hidden", "domain": "x", "path": "/", "expirationDate": 1.5 }] });
    let r = ask("/api/download", body.clone()).await.unwrap();
    assert_eq!(r["dialog"], true);
    assert_eq!(
        (
            o.app.manager.list().len(),
            web.cookies.lock().unwrap().len()
        ),
        (0, 0)
    );
    let info = o.calls.0.lock().unwrap()[0].clone();
    assert!(
        info.contains("\"fileName\":\"a.zip\"") && info.contains("\"category\":\"compressed\"")
    );
    assert!(!info.contains("hidden"), "windows never see cookies");
    // off: it starts, with a progress window
    o.app.settings.change(|s| s.confirm_new = false).unwrap();
    let r = ask("/api/download", body).await.unwrap();
    assert_eq!(o.ends(r["id"].as_str().unwrap()).await.size, 5000.0);
    assert_eq!(o.calls.count("progress"), 1);
    assert!(
        ask("/api/download", json!({ "url": "file:///x" }))
            .await
            .is_err()
    );

    // Extract images
    for n in ["1.png", "2.png"] {
        web.put(&format!("/{n}"), "img", &[]);
    }
    let items =
        json!([{ "url": web.url("/1.png") }, { "url": web.url("/2.png") }, { "url": "data:x" }]);
    let r = ask(
        "/api/download-batch",
        json!({ "items": items, "subfolder": "My: page" }),
    )
    .await;
    assert_eq!(r.unwrap()["count"], 2);
    until(|| o.calls.count("queue done") == 1).await;
    assert!(o.dir.join("dl/Images/My_ page/2.png").exists());

    // a picture of a video
    let shot = json!({ "dataUrl": "data:image/png;base64,aGk=", "fileName": "V/1", "pageUrl": "https://v.test" });
    let r = ask("/api/save-image", shot).await.unwrap();
    assert!(r["path"].as_str().unwrap().ends_with("V_1.png"));
    let bad = json!({ "dataUrl": "data:image/svg+xml;base64,aGk=" });
    assert!(ask("/api/save-image", bad).await.is_err());
    // without the media engine, files seen by the browser are still offered
    let seen = json!({ "pageUrl": "https://v.test", "mediaKind": "video",
        "candidates": [{ "kind": "file", "type": "video", "url": "https://v.test/a.mp4", "ext": "mp4", "size": 9 }] });
    let r = ask("/api/probe", seen).await.unwrap();
    assert_eq!(
        (
            r["formats"][0]["direct"].clone(),
            r["formats"][0]["size"].clone()
        ),
        (json!(true), json!(9.0))
    );
    let r = ask("/api/probe", json!({ "pageUrl": "https://v.test" }))
        .await
        .unwrap();
    assert_eq!(r["engineMissing"], true);
    assert!(o.app.call("/api/nothing", json!({}), "").await.is_none());
}

fn unzip(path: &Path) -> HashMap<String, String> {
    let mut zip = zip::ZipArchive::new(fs::File::open(path).unwrap()).unwrap();
    let names: Vec<_> = zip.file_names().map(|n| n.unwrap().into_owned()).collect();
    let read = |n: String| {
        let mut f = zip.by_name(&n).unwrap();
        let mut data = vec![];
        std::io::Read::read_to_end(&mut f, &mut data).unwrap();
        (n, String::from_utf8_lossy(&data).into_owned())
    };
    names.into_iter().map(read).collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_saved_page_works_offline() {
    let (web, o) = (Web::start().await, odm());
    web.put(
        "/css/s.css",
        "@import 'more.css'; a{background:url(../img/bg.png)} b{src:url(\"data:x\")}",
        &[("content-type", "text/css; charset=utf-8")],
    );
    web.put("/css/more.css", "i{}", &[("content-type", "text/css")]);
    web.put("/img/bg.png", "bg", &[("content-type", "image/png")]);
    web.put("/img/a", "a", &[("content-type", "image/webp")]);
    web.put("/b/a.webp", "b", &[]);
    let html = format!(
        r##"<!DOCTYPE html><html><head><link rel="stylesheet" integrity="x" href="{0}"><style>p{{background:url('{1}')}}</style></head>
<body><a href="{1}">link</a><img src='{2}' srcset="{2} 1x, {3} 2x"><img src="{4}"><div style="background: url(&quot;{1}&quot;)"></div></body></html>"##,
        web.url("/css/s.css"),
        web.url("/img/bg.png"),
        web.url("/img/a"),
        web.url("/b/a.webp"),
        web.url("/missing.png"),
    );
    let body = json!({ "html": html, "url": web.url("/page"), "title": "صفحة / 1" });
    let r = o
        .app
        .call("/api/save-page", body, "")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        (r["files"].clone(), r["failed"].clone()),
        (json!(6), json!(1))
    );
    let path = PathBuf::from(r["path"].as_str().unwrap());
    assert!(path.ends_with("Web Pages/صفحة _ 1.zip"));
    let z = unzip(&path);
    assert_eq!(z["assets/bg.png"], "bg");
    assert_eq!(
        (z["assets/a.webp"].as_str(), z["assets/a-1.webp"].as_str()),
        ("a", "b")
    );
    assert_eq!(
        z["assets/s.css"],
        "@import \"more.css\"; a{background:url(\"bg.png\")} b{src:url(\"data:x\")}"
    );
    let html = &z["index.html"];
    for part in [
        r#"<link rel="stylesheet" href="assets/s.css">"#,
        r#"p{background:url("assets/bg.png")}"#,
        r#"<img src='assets/a.webp' srcset="assets/a.webp 1x, assets/a-1.webp 2x">"#,
        r#"<div style="background: url(assets/bg.png)">"#,
        &format!(r#"<a href="{}">"#, web.url("/img/bg.png")),
        &web.url("/missing.png"),
        "<head><meta charset=\"utf-8\">",
    ] {
        assert!(html.contains(part), "{part} is missing in\n{html}");
    }
    assert!(html.starts_with("<!DOCTYPE html>"));
}

#[tokio::test(flavor = "multi_thread")]
async fn updates_are_checked_before_they_run() {
    let web = Web::start().await;
    let installer = vec![7u8; 100_000];
    let sum: String = Sha256::digest(&installer)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    web.put("/setup.exe", installer.clone(), &[]);
    let release = |tag: &str, digest: Option<String>| {
        let asset = json!({ "name": "ODM-Setup-9-x64.exe", "size": 100_000, "digest": digest,
            "browser_download_url": web.url("/setup.exe") });
        let r = json!({ "tag_name": tag, "name": "", "body": "notes", "html_url": "", "assets": [asset] });
        web.put("/repos/o/r/releases/latest", r.to_string(), &[]);
    };
    let updater = |current: &str| {
        let work = temp();
        Updater::new(&web.url(""), "o/r", current, work, Box::new(|_| {}))
    };
    let u = updater("2.0.0-beta.1");
    assert_eq!(u.check().await.status, "none");
    release("v1.5.3", None);
    assert_eq!(u.check().await.status, "uptodate");
    release("v2.0.0", Some(format!("sha256:{sum}")));
    let state = u.check().await;
    assert_eq!(
        (state.status, state.latest.unwrap().name.as_str()),
        ("available", "ODM 2.0.0")
    );
    assert_eq!(updater("2.0.0").check().await.status, "uptodate");
    assert!(fs::read(u.download().await.unwrap()).unwrap() == installer);
    // a file that is not the published one is never kept
    release("v2.0.1", Some(format!("sha256:{}", "0".repeat(64))));
    let u = updater("2.0.0");
    u.check().await;
    assert!(
        u.download()
            .await
            .unwrap_err()
            .contains("not the published one")
    );
    assert_eq!(u.state().status, "error");
    // and one that can't be checked is not even downloaded
    release("v2.0.1", None);
    u.check().await;
    assert!(u.download().await.is_err());
}
