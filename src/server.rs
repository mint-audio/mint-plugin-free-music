//! Mint's side: HTTP on loopback, for nobody but the Mint that knows the token.

use crate::{
    catalog::{self, Catalog},
    web::Error,
};
use axum::{
    extract::{Request, State},
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    Router,
};
use serde_json::{json, Value};
use std::{
    collections::VecDeque,
    io,
    sync::{Arc, Mutex, PoisonError},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio::{net::TcpListener, sync::Semaphore};

const LOGO: &[u8] = include_bytes!("../covers/logo.png");

/// What went wrong lately, for the administrator. The same thing isn't told again for an hour.
#[derive(Clone, Default)]
pub struct Troubles(Arc<Mutex<VecDeque<(u64, String)>>>);

impl Troubles {
    pub fn record(&self, message: String) {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |now| now.as_millis() as u64);
        let mut known = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let hour = Duration::from_secs(3600).as_millis() as u64;
        if known.iter().any(|(at, old)| *old == message && now.saturating_sub(*at) < hour) {
            return;
        }
        let at = known.back().map_or(now, |(last, _)| now.max(last + 1));
        known.push_back((at, message));
        if known.len() > 20 {
            known.pop_front();
        }
    }

    fn json(&self) -> Value {
        let known = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        known.iter().map(|(at, message)| json!({"at": at, "message": message})).collect()
    }
}

struct Mint {
    catalog: Catalog,
    token: String,
    troubles: Troubles,
    /// Requests nobody waits for come one after another.
    background: Semaphore,
}

pub fn router(catalog: Catalog, token: String, troubles: Troubles) -> Router {
    Router::new().fallback(respond).with_state(Arc::new(Mint { catalog, token, troubles, background: Semaphore::new(1) }))
}

pub async fn serve(listener: TcpListener, router: Router) -> io::Result<()> {
    if !listener.local_addr()?.ip().is_loopback() {
        return Err(io::Error::other("this program listens on loopback only"));
    }
    axum::serve(listener, router).await
}

/// In a time that doesn't tell how much of it was right.
fn equal(one: &[u8], other: &[u8]) -> bool {
    one.len() == other.len() && one.iter().zip(other).fold(0, |wrong, (a, b)| wrong | (a ^ b)) == 0
}

fn refused(token: &str, headers: &HeaderMap) -> Option<StatusCode> {
    let shown = headers.get(header::AUTHORIZATION).and_then(|value| value.as_bytes().strip_prefix(b"Bearer "));
    if token.is_empty() || !shown.is_some_and(|shown| equal(shown, token.as_bytes())) {
        return Some(StatusCode::UNAUTHORIZED);
    }
    (headers.get("x-mint-plugin-protocol").map(|value| value.as_bytes()) != Some(b"2")).then_some(StatusCode::BAD_REQUEST)
}

async fn respond(State(mint): State<Arc<Mint>>, request: Request) -> Response {
    if let Some(status) = refused(&mint.token, request.headers()) {
        return status.into_response();
    }
    if request.method() != "GET" {
        return StatusCode::METHOD_NOT_ALLOWED.into_response();
    }
    let _turn = if request.headers().get("x-mint-priority").is_some_and(|value| value == "background") { mint.background.acquire().await.ok() } else { None };
    let Some(path) = request.uri().path().strip_prefix("/v2/") else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let failed = |error| match error {
        Error::Missing => StatusCode::NOT_FOUND.into_response(),
        Error::Unreachable => StatusCode::BAD_GATEWAY.into_response(),
    };
    if path == "about" {
        return tell(&json!({
            "id": "free-music", "name": "Free music", "version": env!("CARGO_PKG_VERSION"),
            "protocol": 2, "does": ["catalog"], "troubles": mint.troubles.json(),
        }));
    }
    if path == "logo.png" {
        return ([(header::CONTENT_TYPE, "image/png")], LOGO).into_response();
    }
    if let Some((source, id)) = path.strip_prefix("covers/").and_then(|rest| rest.split_once('/')) {
        let Some(id) = catalog::decoded(id) else { return StatusCode::NOT_FOUND.into_response() };
        return match mint.catalog.cover(source, &id).await {
            Ok((kind, picture)) => ([(header::CONTENT_TYPE, kind)], picture).into_response(),
            Err(error) => failed(error),
        };
    }
    match catalog::answer(&mint.catalog, path).await {
        Some(Ok(value)) => tell(&value),
        Some(Err(error)) => failed(error),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

fn tell(value: &Value) -> Response {
    ([(header::CONTENT_TYPE, "application/json")], value.to_string()).into_response()
}
