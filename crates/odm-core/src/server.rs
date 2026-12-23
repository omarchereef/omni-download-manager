//! The API used by the browser extension. It listens on this PC only (127.0.0.1).
use std::sync::Arc;

use axum::{
    Router,
    body::{Body, to_bytes},
    extract::Request,
    http::{
        HeaderMap, HeaderValue, Method, StatusCode,
        header::{
            ACCESS_CONTROL_ALLOW_HEADERS, ACCESS_CONTROL_ALLOW_METHODS,
            ACCESS_CONTROL_ALLOW_ORIGIN, CONTENT_TYPE, HOST, ORIGIN,
        },
    },
    response::Response,
};
use serde_json::{Value, json};
use tokio::net::TcpListener;

use crate::App;

const MAX_BODY: usize = 120_000_000;
const EXTENSIONS: [&str; 5] = [
    "chrome-extension://",
    "moz-extension://",
    "extension://",
    "ms-browser-extension://",
    "safari-web-extension://",
];
/// Everything else needs an extension that the user approved.
const OPEN_ROUTES: [&str; 2] = ["/api/ping", "/api/pair"];
const NOT_PAIRED: &str = "This browser isn’t connected to ODM yet. Reload the ODM extension on your browser’s extensions page, then choose Allow in ODM.";

/// Listens on `port` or one of the next four (the extension tries them all), and returns the one it got.
pub async fn serve(app: Arc<App>, port: u16) -> Option<u16> {
    for p in port..=port.saturating_add(4) {
        if let Ok(listener) = TcpListener::bind(("127.0.0.1", p)).await {
            let router = Router::new().fallback(move |req: Request| {
                let app = app.clone();
                async move { answer(&app, req).await }
            });
            tokio::spawn(async move { axum::serve(listener, router).await });
            return Some(p);
        }
    }
    None
}

fn text(h: &HeaderMap, name: impl axum::http::header::AsHeaderName) -> &str {
    h.get(name).and_then(|v| v.to_str().ok()).unwrap_or("")
}

fn is_local(host: &str) -> bool {
    let name = match host.rsplit_once(':') {
        Some((name, port)) if port.bytes().all(|b| b.is_ascii_digit()) => name,
        _ => host,
    };
    name == "127.0.0.1" || name.eq_ignore_ascii_case("localhost")
}

async fn answer(app: &App, req: Request) -> Response {
    let origin = text(req.headers(), ORIGIN).to_string();
    let empty = |code| {
        let mut r = Response::new(Body::empty());
        *r.status_mut() = code;
        r
    };
    // Web pages must never be able to drive ODM. A web address that was pointed at this PC (DNS
    // rebinding) is not us either.
    let page = !origin.is_empty() && !EXTENSIONS.iter().any(|p| origin.starts_with(p));
    if page || !is_local(text(req.headers(), HOST)) {
        return empty(StatusCode::FORBIDDEN);
    }
    let mut res = if req.method() == Method::OPTIONS {
        empty(StatusCode::NO_CONTENT)
    } else {
        let (code, value) = run(app, req, &origin).await;
        let mut r = Response::new(Body::from(value.to_string()));
        *r.status_mut() = code;
        r.headers_mut()
            .insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
        r
    };
    if let Ok(o) = HeaderValue::from_str(&origin)
        && !origin.is_empty()
    {
        let h = res.headers_mut();
        h.insert(ACCESS_CONTROL_ALLOW_ORIGIN, o);
        h.insert(
            ACCESS_CONTROL_ALLOW_HEADERS,
            HeaderValue::from_static("Content-Type, X-ODM-Token"),
        );
        h.insert(
            ACCESS_CONTROL_ALLOW_METHODS,
            HeaderValue::from_static("GET,POST,OPTIONS"),
        );
    }
    res
}

async fn run(app: &App, req: Request, origin: &str) -> (StatusCode, Value) {
    let route = req.uri().path().to_string();
    if !OPEN_ROUTES.contains(&route.as_str())
        && !app.pairing.allowed(text(req.headers(), "x-odm-token"))
    {
        return (StatusCode::UNAUTHORIZED, json!({ "error": NOT_PAIRED }));
    }
    let body = if req.method() == Method::POST {
        let Ok(bytes) = to_bytes(req.into_body(), MAX_BODY).await else {
            return (
                StatusCode::PAYLOAD_TOO_LARGE,
                json!({ "error": "Body too large" }),
            );
        };
        match serde_json::from_slice(&bytes) {
            Ok(v) => v,
            Err(_) if bytes.is_empty() => json!({}),
            Err(e) => {
                return (
                    StatusCode::BAD_REQUEST,
                    json!({ "error": format!("Bad request: {e}") }),
                );
            }
        }
    } else {
        json!({})
    };
    match app.call(&route, body, origin).await {
        None => (StatusCode::NOT_FOUND, json!({ "error": "not found" })),
        Some(Ok(v)) => (StatusCode::OK, v),
        Some(Err(e)) => (StatusCode::INTERNAL_SERVER_ERROR, json!({ "error": e })),
    }
}
