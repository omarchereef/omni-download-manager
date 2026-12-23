use std::{path::Path, time::Duration};

use reqwest::{
    Client, Response, Url,
    header::{ACCEPT_ENCODING, COOKIE, HeaderMap, HeaderValue, LOCATION, RANGE},
    redirect::Policy,
};

use sha2::{Digest, Sha256};

use crate::{Cookie, Error, ServerInfo, cookie_header};

const MAX_REDIRECTS: usize = 10;
const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

pub fn client() -> Result<Client, Error> {
    Ok(Client::builder()
        .user_agent(USER_AGENT)
        // HTTP/2 would put every part on one connection, which defeats the purpose
        .http1_only()
        // redirects are followed by `get`, which chooses the cookies again for every address
        .redirect(Policy::none())
        .referer(false)
        .connect_timeout(Duration::from_secs(30))
        .read_timeout(Duration::from_secs(30))
        .build()?)
}

/// GET with redirects. `range` is the value after `bytes=`.
pub async fn get(
    client: &Client,
    url: &Url,
    headers: &HeaderMap,
    cookies: &[Cookie],
    range: Option<String>,
) -> Result<(Response, Url), Error> {
    let mut url = url.clone();
    for _ in 0..=MAX_REDIRECTS {
        let mut h = headers.clone();
        h.insert(ACCEPT_ENCODING, HeaderValue::from_static("identity"));
        h.remove(COOKIE);
        if let Some(c) = cookie_header(cookies, &url).and_then(|c| HeaderValue::from_str(&c).ok()) {
            h.insert(COOKIE, c);
        }
        if let Some(r) = &range {
            h.insert(
                RANGE,
                HeaderValue::from_str(&format!("bytes={r}")).expect("ranges are digits"),
            );
        }
        let res = client.get(url.clone()).headers(h).send().await?;
        let next = matches!(res.status().as_u16(), 301 | 302 | 303 | 307 | 308)
            .then(|| res.headers().get(LOCATION))
            .flatten()
            .and_then(|l| std::str::from_utf8(l.as_bytes()).ok())
            .and_then(|l| url.join(l).ok());
        match next {
            Some(to) => url = to,
            None => return Ok((res, url)),
        }
    }
    Err(Error::TooManyRedirects)
}

/// Size, name and type of a file, without downloading it.
pub async fn probe(
    client: &Client,
    url: &Url,
    headers: &HeaderMap,
    cookies: &[Cookie],
) -> Result<ServerInfo, Error> {
    let ask = get(client, url, headers, cookies, Some("0-0".into()));
    let (res, final_url) = tokio::time::timeout(Duration::from_secs(20), ask)
        .await
        .map_err(|_| Error::TimedOut)??;
    if !res.status().is_success() {
        return Err(Error::Status(res.status()));
    }
    Ok(ServerInfo::new(&res, &final_url))
}

pub async fn text(client: &Client, url: &str) -> Result<String, Error> {
    let url = url.parse().map_err(|_| Error::BadLink)?;
    let (res, _) = get(client, &url, &HeaderMap::new(), &[], None).await?;
    if !res.status().is_success() {
        return Err(Error::Status(res.status()));
    }
    Ok(res.text().await?)
}

/// Downloads a program ODM will run. It is only kept when its SHA-256 is the published one.
pub async fn fetch_verified(
    client: &Client,
    url: &str,
    to: &Path,
    sha256: &str,
    progress: impl Fn(f64),
) -> Result<(), Error> {
    use tokio::io::AsyncWriteExt;
    let url = url.parse().map_err(|_| Error::BadLink)?;
    let (mut res, _) = get(client, &url, &HeaderMap::new(), &[], None).await?;
    if !res.status().is_success() {
        return Err(Error::Status(res.status()));
    }
    let total = res.content_length().unwrap_or(0);
    let mut hash = Sha256::new();
    let mut got = 0;
    let mut file = tokio::fs::File::create(to).await?;
    while let Some(chunk) = res.chunk().await? {
        file.write_all(&chunk).await?;
        hash.update(&chunk);
        got += chunk.len() as u64;
        if total > 0 {
            progress(got as f64 / total as f64);
        }
    }
    file.sync_all().await?;
    drop(file);
    if !hex(&hash.finalize()).eq_ignore_ascii_case(sha256) {
        let _ = tokio::fs::remove_file(to).await;
        return Err(Error::WrongFile);
    }
    Ok(())
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// A small picture of a web page's video, for the card view.
pub async fn picture(url: &str) -> Option<Vec<u8>> {
    const MAX: usize = 5 << 20;
    let url = Url::parse(url)
        .ok()
        .filter(|u| matches!(u.scheme(), "http" | "https"))?;
    let (mut res, _) = get(&client().ok()?, &url, &HeaderMap::new(), &[], None)
        .await
        .ok()?;
    if !res.status().is_success() {
        return None;
    }
    let mut data = vec![];
    while let Some(part) = res.chunk().await.ok()? {
        data.extend_from_slice(&part);
        if data.len() > MAX {
            return None;
        }
    }
    Some(data)
}
