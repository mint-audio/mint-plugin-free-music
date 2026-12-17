//! Asking the sources: politely, and not twice for the same thing.

use crate::server::Troubles;
use percent_encoding::{utf8_percent_encode, AsciiSet, NON_ALPHANUMERIC};
use reqwest::{Client, StatusCode};
use serde_json::Value;
use std::{
    collections::HashMap,
    future::Future,
    sync::{Arc, Mutex, PoisonError},
    time::{Duration, Instant},
};
use tokio::sync::Semaphore;

const AGENT: &str = concat!("Mint-free-music-plugin/", env!("CARGO_PKG_VERSION"));
const MAX_ANSWER: usize = 12 << 20;

const PART: &AsciiSet = &NON_ALPHANUMERIC.remove(b'-').remove(b'.').remove(b'_').remove(b'~');

/// Percent-encodes one part of an address.
pub fn part(text: &str) -> String {
    utf8_percent_encode(text, PART).to_string()
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Error {
    /// There is no such thing, or it isn't free. Asking again is no use.
    Missing,
    /// The source can't be asked right now.
    Unreachable,
}

pub type Result<T> = std::result::Result<T, Error>;

/// One source.
pub struct Web {
    name: &'static str,
    base: String,
    client: Client,
    /// Requests at the same time.
    turns: Semaphore,
    /// A page has many pictures, and a search mustn't wait behind them.
    pictures: Semaphore,
    troubles: Troubles,
}

impl Web {
    pub fn new(name: &'static str, base: &str, at_once: usize, troubles: Troubles) -> Self {
        let client = Client::builder()
            .user_agent(AGENT)
            .https_only(base.starts_with("https:"))
            .connect_timeout(Duration::from_secs(5))
            .timeout(Duration::from_secs(12))
            .build()
            .expect("a web client");
        Self { name, base: base.trim_end_matches('/').to_owned(), client, turns: Semaphore::new(at_once), pictures: Semaphore::new(at_once), troubles }
    }

    pub fn base(&self) -> &str {
        &self.base
    }

    fn trouble(&self, what: impl std::fmt::Display) -> Error {
        self.troubles.record(format!("{} can’t be reached: {what}", self.name));
        Error::Unreachable
    }

    async fn ask(&self, request: reqwest::RequestBuilder) -> Result<reqwest::Response> {
        let response = request.send().await.map_err(|error| {
            let timeout = error.is_timeout();
            self.trouble(if timeout { "it takes too long".to_owned() } else { error.without_url().to_string() })
        })?;
        match response.status() {
            status if status.is_success() => Ok(response),
            StatusCode::NOT_FOUND | StatusCode::GONE => Err(Error::Missing),
            status => Err(self.trouble(status)),
        }
    }

    pub async fn json(&self, path: &str) -> Result<Value> {
        let _turn = self.turns.acquire().await.map_err(|_| Error::Unreachable)?;
        let response = self.ask(self.client.get(format!("{}/{path}", self.base))).await?;
        let body = self.read(response, MAX_ANSWER).await?;
        serde_json::from_slice(&body).map_err(|_| self.trouble("its answer makes no sense"))
    }

    /// A picture and its type.
    pub async fn picture(&self, url: &str) -> Result<(String, Vec<u8>)> {
        let _turn = self.pictures.acquire().await.map_err(|_| Error::Unreachable)?;
        let response = self.ask(self.client.get(url)).await?;
        let kind = response.headers().get("content-type").and_then(|kind| kind.to_str().ok()).unwrap_or_default();
        let kind = kind.split(';').next().unwrap_or_default().trim().to_ascii_lowercase();
        if !["image/jpeg", "image/png", "image/webp", "image/gif"].contains(&kind.as_str()) {
            return Err(Error::Missing);
        }
        Ok((kind, self.read(response, MAX_PICTURE).await?))
    }

    async fn read(&self, mut response: reqwest::Response, limit: usize) -> Result<Vec<u8>> {
        let mut body = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|error| self.trouble(error.without_url()))? {
            if body.len() + chunk.len() > limit {
                return Err(Error::Missing);
            }
            body.extend_from_slice(&chunk);
        }
        Ok(body)
    }

    /// Where an address leads in the end: Mint itself follows no redirects.
    pub async fn end_of(&self, url: &str) -> Result<String> {
        let _turn = self.turns.acquire().await.map_err(|_| Error::Unreachable)?;
        // Not HEAD: Open Audio's storage signs its addresses for GET.
        Ok(self.ask(self.client.get(url).header("range", "bytes=0-0")).await?.url().to_string())
    }
}

/// What Mint takes as a picture.
pub const MAX_PICTURE: usize = 8 << 20;

type Slot<T> = Arc<tokio::sync::Mutex<Option<(Instant, T)>>>;

/// Answers of a source, the latest ones. When several want the same, one asks and the others wait.
pub struct Cache<T> {
    slots: Mutex<HashMap<String, (Instant, Slot<T>)>>,
    most: usize,
    fresh: Duration,
}

impl<T: Clone> Cache<T> {
    pub fn new(most: usize, fresh: Duration) -> Self {
        Self { slots: Mutex::default(), most, fresh }
    }

    fn slot(&self, key: &str) -> Slot<T> {
        let mut slots = self.slots.lock().unwrap_or_else(PoisonError::into_inner);
        if !slots.contains_key(key) && slots.len() >= self.most {
            let oldest = slots.iter().min_by_key(|(_, (used, _))| *used).map(|(key, _)| key.clone());
            slots.remove(&oldest.unwrap_or_default());
        }
        let slot = slots.entry(key.to_owned()).or_insert_with(|| (Instant::now(), Slot::default()));
        slot.0 = Instant::now();
        slot.1.clone()
    }

    /// The known answer, or a new one. While the source is out of reach, an old one is better than none.
    pub async fn get(&self, key: &str, ask: impl Future<Output = Result<T>>) -> Result<T> {
        let slot = self.slot(key);
        let mut known = slot.lock().await;
        if let Some((at, value)) = known.as_ref() {
            if at.elapsed() < self.fresh {
                return Ok(value.clone());
            }
        }
        match (ask.await, known.as_ref()) {
            (Ok(value), _) => {
                *known = Some((Instant::now(), value.clone()));
                Ok(value)
            }
            (Err(Error::Unreachable), Some((_, old))) => Ok(old.clone()),
            (Err(error), _) => Err(error),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn answers_are_kept_and_old_ones_help_out() {
        let cache = Cache::new(2, Duration::from_millis(40));
        assert_eq!(cache.get("a", async { Ok(1) }).await, Ok(1));
        assert_eq!(cache.get("a", async { Ok(2) }).await, Ok(1));
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert_eq!(cache.get("a", async { Err(Error::Unreachable) }).await, Ok(1));
        assert_eq!(cache.get("a", async { Err(Error::Missing) }).await, Err(Error::Missing));
        assert_eq!(cache.get("a", async { Ok(3) }).await, Ok(3));
        for key in ["b", "c"] {
            assert_eq!(cache.get(key, async { Ok(4) }).await, Ok(4));
        }
        assert_eq!(cache.get("a", async { Ok(5) }).await, Ok(5), "the oldest makes room");
        assert_eq!(cache.get("d", async { Err(Error::Unreachable) }).await, Err(Error::Unreachable));
    }

    #[test]
    fn parts_are_encoded() {
        assert_eq!(part("a b/ü&.mp3"), "a%20b%2F%C3%BC%26.mp3");
    }
}
