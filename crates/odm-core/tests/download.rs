//! The engine against a small local server that can misbehave on purpose.
use std::{
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU32, Ordering::Relaxed},
    },
    time::Duration,
};

use odm_core::{Cookie, Error, Job, Limiter, Outcome, Progress, download};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    net::TcpListener,
    time::{Instant, sleep},
};
use tokio_util::sync::CancellationToken;

#[derive(Clone)]
struct Config {
    data: Arc<Vec<u8>>,
    etag: &'static str,
    modified: &'static str,
    ranges: bool,
    /// answer 403 after this many requests
    max_requests: usize,
    refuse_after: Duration,
    /// cut every connection after this many bytes
    cut_after: usize,
    delay: Duration,
}

struct Server {
    config: Mutex<Config>,
    /// (host, path, range, cookie)
    seen: Mutex<Vec<[String; 4]>>,
    port: u16,
}

fn random(len: usize, seed: u32) -> Arc<Vec<u8>> {
    let mut x = seed | 1;
    let step = |_| {
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        x as u8
    };
    Arc::new((0..len).map(step).collect())
}

impl Server {
    async fn start(len: usize) -> Arc<Self> {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let config = Config {
            data: random(len, 7),
            etag: "\"v1\"",
            modified: "Mon, 01 Dec 2025 10:00:00 GMT",
            ranges: true,
            max_requests: usize::MAX,
            refuse_after: Duration::ZERO,
            cut_after: usize::MAX,
            delay: Duration::from_millis(4),
        };
        let port = listener.local_addr().unwrap().port();
        let server = Arc::new(Self {
            config: Mutex::new(config),
            seen: Mutex::default(),
            port,
        });
        let s = server.clone();
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                let s = s.clone();
                tokio::spawn(async move { s.serve(stream).await });
            }
        });
        server
    }

    async fn serve(&self, mut stream: tokio::net::TcpStream) -> std::io::Result<()> {
        let (read, mut write) = stream.split();
        let mut lines = BufReader::new(read).lines();
        let path = lines
            .next_line()
            .await?
            .unwrap_or_default()
            .split(' ')
            .nth(1)
            .unwrap_or("")
            .to_string();
        let mut seen = [String::new(), path.clone(), String::new(), String::new()];
        while let Some(line) = lines.next_line().await?.filter(|l| !l.is_empty()) {
            let (name, value) = line.split_once(": ").unwrap();
            match name.to_ascii_lowercase().as_str() {
                "host" => seen[0] = value.split(':').next().unwrap().into(),
                "range" => seen[2] = value.trim_start_matches("bytes=").into(),
                "cookie" => seen[3] = value.into(),
                _ => {}
            }
        }
        let range = seen[2].clone();
        let count = {
            let mut all = self.seen.lock().unwrap();
            all.push(seen);
            all.len()
        };
        let c = self.config.lock().unwrap().clone();
        if path == "/redirect" {
            let to = format!(
                "HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:{}/file\r\nContent-Length: 0\r\n\r\n",
                self.port
            );
            return write.write_all(to.as_bytes()).await;
        }
        if count > c.max_requests {
            sleep(c.refuse_after).await;
            return write
                .write_all(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\n\r\n")
                .await;
        }
        let len = c.data.len();
        let (from, to, head) = match range.split_once('-').filter(|_| c.ranges) {
            None => (0, len, format!("200 OK\r\nContent-Length: {len}")),
            Some((a, b)) => {
                let (a, b) = (
                    a.parse::<usize>().unwrap(),
                    b.parse::<usize>().map_or(len, |b| b + 1),
                );
                if a >= len {
                    return write
                        .write_all(b"HTTP/1.1 416 Nope\r\nContent-Length: 0\r\n\r\n")
                        .await;
                }
                let b = b.min(len);
                (
                    a,
                    b,
                    format!(
                        "206 Partial\r\nContent-Length: {}\r\nContent-Range: bytes {a}-{}/{len}",
                        b - a,
                        b - 1
                    ),
                )
            }
        };
        let head = format!(
            "HTTP/1.1 {head}\r\nETag: {}\r\nLast-Modified: {}\r\nConnection: close\r\n\r\n",
            c.etag, c.modified
        );
        write.write_all(head.as_bytes()).await?;
        for (i, chunk) in c.data[from..to].chunks(32 * 1024).enumerate() {
            if i * 32 * 1024 >= c.cut_after {
                break;
            }
            write.write_all(chunk).await?;
            sleep(c.delay).await;
        }
        Ok(())
    }

    fn set(&self, change: impl FnOnce(&mut Config)) {
        change(&mut self.config.lock().unwrap());
    }

    fn starts(&self) -> usize {
        self.seen
            .lock()
            .unwrap()
            .iter()
            .filter(|s| s[2] == "0-")
            .count()
    }

    fn job(&self, path: &str) -> Job {
        Job::new(
            format!("http://127.0.0.1:{}{path}", self.port)
                .parse()
                .unwrap(),
            temp().join("file.bin"),
        )
    }

    fn data(&self) -> Arc<Vec<u8>> {
        self.config.lock().unwrap().data.clone()
    }
}

fn temp() -> PathBuf {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let dir = std::env::temp_dir().join(format!(
        "odm-core-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Relaxed)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

async fn run(job: &Job) -> Result<Outcome, Error> {
    download(job.clone(), Arc::default(), CancellationToken::new()).await
}

async fn assert_completes(server: &Server, job: &Job, expect_restart: bool) {
    match run(job).await.unwrap() {
        Outcome::Completed { path, restarted } => {
            assert_eq!(restarted, expect_restart);
            assert!(
                std::fs::read(&path).unwrap() == *server.data(),
                "the file is different"
            );
            let left: Vec<_> = std::fs::read_dir(path.parent().unwrap())
                .unwrap()
                .flatten()
                .map(|e| e.file_name())
                .collect();
            assert_eq!(left.len(), 1, "leftovers: {left:?}");
        }
        Outcome::Paused => panic!("paused"),
    }
}

async fn pause_after(job: &Job, bytes: u64) {
    let (progress, stop) = (Arc::new(Progress::default()), CancellationToken::new());
    let task = tokio::spawn(download(job.clone(), progress.clone(), stop.clone()));
    while progress.downloaded.load(Relaxed) < bytes {
        sleep(Duration::from_millis(5)).await;
    }
    stop.cancel();
    assert_eq!(task.await.unwrap().unwrap(), Outcome::Paused);
}

#[tokio::test(flavor = "multi_thread")]
async fn uses_many_connections() {
    let server = Server::start(12_000_000).await;
    assert_completes(&server, &server.job("/file"), false).await;
    let seen = server.seen.lock().unwrap().len();
    assert!(seen >= 6, "only {seen} requests");
    assert_eq!(server.starts(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn resumes_where_it_stopped() {
    let server = Server::start(12_000_000).await;
    let job = server.job("/file");
    pause_after(&job, 3_000_000).await;
    pause_after(&job, 6_000_000).await;
    // another mirror: different ETag, same date
    server.set(|c| c.etag = "\"mirror\"");
    assert_completes(&server, &job, false).await;
    assert_eq!(server.starts(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_replaced_file_starts_again_from_zero() {
    for len in [8_000_000, 500_000, 9_000_000] {
        let server = Server::start(8_000_000).await;
        let job = server.job("/file");
        pause_after(&job, 2_000_000).await;
        server.set(|c| {
            c.data = random(len, 99);
            c.etag = "\"v2\"";
            c.modified = "Tue, 02 Dec 2025 10:00:00 GMT";
        });
        assert_completes(&server, &job, true).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn links_that_work_once_still_complete() {
    let server = Server::start(6_000_000).await;
    server.set(|c| c.max_requests = 1);
    assert_completes(&server, &server.job("/file"), false).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_extra_connection_refused_late_costs_nothing() {
    let server = Server::start(6_000_000).await;
    server.set(|c| {
        c.max_requests = 1;
        c.refuse_after = Duration::from_millis(1500);
    });
    assert_completes(&server, &server.job("/file"), false).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn cut_connections_are_continued() {
    let server = Server::start(6_000_000).await;
    server.set(|c| c.cut_after = 1_000_000);
    assert_completes(&server, &server.job("/file"), false).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn servers_without_ranges() {
    let server = Server::start(3_000_000).await;
    server.set(|c| c.ranges = false);
    assert_completes(&server, &server.job("/file"), false).await;
    // a cut download must be an error, never a short file that looks complete
    server.set(|c| c.cut_after = 1_000_000);
    let job = server.job("/file");
    assert!(matches!(run(&job).await, Err(Error::Http(_))));
    assert!(!job.dest.exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn errors_are_reported() {
    let server = Server::start(1000).await;
    server.set(|c| c.max_requests = 0);
    assert!(matches!(run(&server.job("/file")).await, Err(Error::Status(s)) if s == 403));
}

#[tokio::test(flavor = "multi_thread")]
async fn cookies_do_not_follow_a_redirect_to_another_site() {
    let server = Server::start(1000).await;
    let mut job = server.job("/redirect");
    job.url.set_host(Some("localhost")).unwrap();
    job.cookies = vec![Cookie {
        name: "sid".into(),
        value: "secret".into(),
        domain: "localhost".into(),
        path: "/".into(),
        secure: false,
        host_only: true,
        expiration_date: 0.0,
    }];
    assert_completes(&server, &job, false).await;
    let seen = server.seen.lock().unwrap();
    assert_eq!(
        (seen[0][0].as_str(), seen[0][3].as_str()),
        ("localhost", "sid=secret")
    );
    assert_eq!(
        (seen[1][0].as_str(), seen[1][3].as_str()),
        ("127.0.0.1", "")
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn the_speed_limit_is_respected() {
    let server = Server::start(4_000_000).await;
    server.set(|c| c.delay = Duration::ZERO);
    let mut job = server.job("/file");
    job.limiter = Arc::new(Limiter::new(2_000_000));
    let t = Instant::now();
    assert_completes(&server, &job, false).await;
    let secs = t.elapsed().as_secs_f64();
    assert!(
        (1.5..3.0).contains(&secs),
        "took {secs:.2} s instead of about 2"
    );
}
