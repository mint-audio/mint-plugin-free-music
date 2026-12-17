//! Puts the sources together: one search, one page per artist, and the shelves.

use crate::{
    archive::{self, Archive},
    covers::Covers,
    entry::{Album, Entry, Kind, Quality},
    openaudio::{self, OpenAudio},
    server::Troubles,
    shelves::{Shelf, SHELVES},
    text::{key, same},
    web::{part, Error, Result},
};
use futures_util::future::join_all;
use serde_json::{json, Value};
use std::{
    cmp::Reverse,
    future::Future,
    path::PathBuf,
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio::time::{timeout_at, Instant};

/// Entries in one answer.
pub const ENTRIES: usize = 30;
/// How far a search goes on.
const ROUNDS: usize = 6;
/// On a shelf.
const PICKS: usize = 20;
const WEEK: u64 = 7 * 24 * 3600;

/// Mint waits for a search about 8 seconds and for everything else 15.
const SEARCH: Duration = Duration::from_millis(7000);
/// When something is found, no more rounds begin after this.
const ENOUGH: Duration = Duration::from_millis(3000);
const PATIENCE: Duration = Duration::from_millis(12_500);

pub struct Catalog {
    archive: Arc<Archive>,
    open: Arc<OpenAudio>,
    covers: Arc<Covers>,
}

/// Goes on in the background when it takes too long, so that the answer is there the next time.
async fn within<T: Send + 'static>(until: Instant, work: impl Future<Output = Result<T>> + Send + 'static) -> Result<T> {
    timeout_at(until, tokio::spawn(work)).await.ok().and_then(std::result::Result::ok).unwrap_or(Err(Error::Unreachable))
}

impl Catalog {
    /// `cache`: a folder for covers.
    pub fn new(commercial: bool, troubles: Troubles, cache: Option<PathBuf>) -> Self {
        Self::at(archive::HOME, openaudio::HOME, commercial, troubles, cache)
    }

    /// With other addresses, for tests.
    pub fn at(archive: &str, open: &str, commercial: bool, troubles: Troubles, cache: Option<PathBuf>) -> Self {
        Self {
            archive: Arc::new(Archive::new(archive, commercial, troubles.clone())),
            open: Arc::new(OpenAudio::new(open, commercial, troubles)),
            covers: Arc::new(Covers::new(cache)),
        }
    }

    pub fn manifest() -> Value {
        let find = |kind: &str, name: &str| json!({"type": kind, "id": "find", "name": name, "extra": [{"name": "search", "isRequired": true}, {"name": "skip"}]});
        let mut catalogs: Vec<Value> = SHELVES
            .iter()
            .map(|shelf| {
                let kind = Entry { kind: shelf.kind, ..Entry::default() }.json()["type"].clone();
                json!({"type": kind, "id": shelf.id, "name": shelf.name})
            })
            .collect();
        catalogs.extend([find("song", "Songs"), find("album", "Albums"), find("artist", "Artists")]);
        json!({
            "id": "free-music",
            "version": env!("CARGO_PKG_VERSION"),
            "name": "Free music",
            "description": "Music that its makers let everybody copy: public domain and Creative Commons, from the Internet Archive and the Free Music Archive.",
            "logo": "logo.png",
            "resources": ["catalog", "meta", "stream"],
            "catalogs": catalogs,
        })
    }

    pub async fn search(&self, kind: Kind, query: &str, skip: usize) -> Result<Vec<Entry>> {
        let key_of = key(query);
        let words: Vec<String> = key_of.split(' ').filter(|word| !word.is_empty()).take(12).map(str::to_owned).collect();
        if words.is_empty() {
            return Ok(Vec::new());
        }
        let begin = Instant::now();
        let until = begin + SEARCH;
        let mut found: Vec<Entry> = Vec::new();
        let (mut archive_on, mut open_on) = (true, true);
        for round in 0..ROUNDS {
            let (archive, open) = (self.archive.clone(), self.open.clone());
            let (for_archive, for_open) = (words.clone(), words.clone());
            let nothing = || Ok((Vec::new(), false));
            let (one, other) = tokio::join!(
                async { if archive_on { within(until, async move { archive.find(kind, &for_archive, round).await }).await } else { nothing() } },
                async { if open_on { within(until, async move { open.find(kind, &for_open, round).await }).await } else { nothing() } },
            );
            if one.is_err() && other.is_err() {
                // Nothing would mean that this was all.
                if found.len() > skip {
                    break;
                }
                return Err(Error::Unreachable);
            }
            (archive_on, open_on) = (one.as_ref().is_ok_and(|(_, more)| *more), other.as_ref().is_ok_and(|(_, more)| *more));
            let mut new = in_turns(one.unwrap_or_default().0, other.unwrap_or_default().0);
            if kind == Kind::Artist {
                new = new.iter().map(as_artist).collect();
            }
            // The best of each round first. What an earlier answer showed stays where it was.
            new.sort_by_key(|entry| Reverse(fit(entry, &key_of)));
            add(&mut found, new);
            let exact = words.len() > 1 && found.iter().any(|entry| fit(entry, &key_of) == 3 && !entry.artist.is_empty() && key(&entry.name) != key_of);
            let enough = found.len() > skip && (exact || begin.elapsed() > ENOUGH);
            if found.len() >= skip + ENTRIES || enough || !(archive_on || open_on) {
                break;
            }
        }
        Ok(found.into_iter().skip(skip).take(ENTRIES).collect())
    }

    pub async fn shelf(&self, kind: Kind, id: &str) -> Result<Vec<Entry>> {
        let shelf = SHELVES.iter().find(|shelf| shelf.kind == kind && shelf.id == id).ok_or(Error::Missing)?;
        let until = Instant::now() + PATIENCE;
        let picks = this_week(shelf);
        let archived: Vec<&'static str> = picks.iter().filter_map(|id| id.strip_prefix("ia:")).collect();
        let archive = self.archive.clone();
        let albums = async {
            if archived.is_empty() { Ok(Vec::new()) } else { within(until, async move { archive.albums(&archived).await }).await }
        };
        let open = join_all(picks.iter().filter_map(|id| id.strip_prefix("oa:")).map(|id| {
            let open = self.open.clone();
            within(until, async move { open.album(id).await.map(|album| album.about) })
        }));
        let (albums, open) = tokio::join!(albums, open);
        let failed = albums.is_err() && !open.iter().any(Result::is_ok);
        let known: Vec<Entry> = albums.into_iter().flatten().chain(open.into_iter().flatten()).collect();
        let albums: Vec<Entry> = picks.iter().filter_map(|id| known.iter().find(|album| album.id == *id)).take(PICKS).cloned().collect();
        let entries: Vec<Entry> = match kind {
            Kind::Album => albums,
            Kind::Artist => albums.iter().filter(|album| album.artist_page).map(as_artist).collect(),
            Kind::Song => {
                let full = join_all(albums.into_iter().map(|album| {
                    let (archive, open) = (self.archive.clone(), self.open.clone());
                    within(until, async move { album_of(&archive, &open, &album.id).await })
                }));
                // Very short ones are mostly intros.
                full.await.into_iter().flatten().filter_map(|album| album.songs.into_iter().find(|song| song.seconds > Some(90))).collect()
            }
        };
        if entries.is_empty() && failed { Err(Error::Unreachable) } else { Ok(entries) }
    }

    pub async fn album(&self, id: &str) -> Result<Album> {
        let (archive, open, id) = (self.archive.clone(), self.open.clone(), id.to_owned());
        within(Instant::now() + PATIENCE, async move { album_of(&archive, &open, &id).await }).await
    }

    /// An artist goes by the name, so one who is at several sources has one page.
    pub async fn artist(&self, name: &str) -> Result<Value> {
        let until = Instant::now() + PATIENCE;
        let (archive, open) = (self.archive.clone(), self.open.clone());
        let (for_archive, for_open) = (name.to_owned(), name.to_owned());
        let (one, other) = tokio::join!(
            within(until, async move { archive.artist(&for_archive).await }),
            within(until, async move { open.artist(&for_open).await }),
        );
        let failed = one.is_err() || other.is_err();
        let (one, other) = (one.unwrap_or_default(), other.unwrap_or_default());
        let (mut songs, mut albums) = (Vec::new(), Vec::new());
        add(&mut songs, in_turns(one.0, other.0));
        add(&mut albums, in_turns(one.1, other.1));
        songs.truncate(50);
        albums.sort_by_key(|album| Reverse(album.year));
        let Some(first) = songs.first().or(albums.first()) else {
            return Err(if failed { Error::Unreachable } else { Error::Missing });
        };
        let poster = albums.iter().chain(&songs).find_map(|entry| entry.poster.clone());
        let about = Entry { kind: Kind::Artist, id: name.to_owned(), name: first.artist.clone(), poster, ..Entry::default() };
        let mut page = about.json();
        page["songs"] = songs.iter().map(Entry::json).collect();
        page["albums"] = albums.iter().map(Entry::json).collect();
        Ok(page)
    }

    /// An address for Mint to load a song from.
    pub async fn stream(&self, id: &str) -> Result<(String, Option<Quality>)> {
        match id.split_once(':') {
            Some(("ia", id)) => self.archive.stream(id).await,
            Some(("oa", id)) => self.open.stream(id).await,
            _ => Err(Error::Missing),
        }
    }

    pub async fn cover(&self, source: &str, id: &str) -> Result<(String, Vec<u8>)> {
        if source == "own" {
            return archive::own_cover(id).map(|picture| ("image/png".to_owned(), picture.to_vec())).ok_or(Error::Missing);
        }
        if !["ia", "oa"].contains(&source) {
            return Err(Error::Missing);
        }
        let (archive, open, covers) = (self.archive.clone(), self.open.clone(), self.covers.clone());
        let (source, id) = (source.to_owned(), id.to_owned());
        within(Instant::now() + PATIENCE, async move {
            covers.get(&format!("{source}-{}", part(&id)), || async { if source == "ia" { archive.cover(&id).await } else { open.cover(&id).await } }).await
        })
        .await
    }
}

async fn album_of(archive: &Archive, open: &OpenAudio, id: &str) -> Result<Album> {
    match id.split_once(':') {
        Some(("ia", id)) => archive.album(id).await,
        Some(("oa", id)) => open.album(id).await,
        _ => Err(Error::Missing),
    }
}

fn as_artist(album: &Entry) -> Entry {
    Entry { kind: Kind::Artist, id: album.artist.clone(), name: album.artist.clone(), poster: album.poster.clone(), ..Entry::default() }
}

fn in_turns(one: Vec<Entry>, other: Vec<Entry>) -> Vec<Entry> {
    let (mut one, mut other) = (one.into_iter().peekable(), other.into_iter().peekable());
    let mut all = Vec::new();
    while one.peek().is_some() || other.peek().is_some() {
        all.extend(one.next());
        all.extend(other.next());
    }
    all
}

/// Adds what isn't there yet. The same recording can be at several sources.
fn add(all: &mut Vec<Entry>, new: Vec<Entry>) {
    for entry in new {
        let known = all.iter().any(|known| {
            let as_long = known.seconds.zip(entry.seconds).is_none_or(|(one, other)| one.abs_diff(other) <= 4);
            known.id == entry.id || as_long && same(&known.name, &entry.name) && same(&known.artist, &entry.artist)
        });
        if !known {
            all.push(entry);
        }
    }
}

/// How well an entry fits what was typed.
fn fit(entry: &Entry, query: &str) -> u8 {
    let (name, artist) = (key(&entry.name), key(&entry.artist));
    if name == query || format!("{artist} {name}") == query || format!("{name} {artist}") == query {
        3
    } else if artist == query {
        2
    } else {
        u8::from(format!(" {name} {artist}").contains(&format!(" {query}")))
    }
}

/// All picks of a shelf, beginning somewhere else every week.
fn this_week(shelf: &Shelf) -> Vec<&'static str> {
    let week = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |now| now.as_secs() / WEEK) as usize;
    let start = week * 5 % shelf.picks.len();
    let mut picks = shelf.picks.to_vec();
    picks.rotate_left(start);
    picks
}

/// Reads what follows `/v2/` and answers it as JSON; `None` for an address that isn't known.
pub async fn answer(catalog: &Catalog, path: &str) -> Option<Result<Value>> {
    if path == "manifest.json" {
        return Some(Ok(Catalog::manifest()));
    }
    let parts: Vec<&str> = path.strip_suffix(".json")?.split('/').collect();
    let metas = |entries: Result<Vec<Entry>>| entries.map(|entries| json!({"metas": entries.iter().map(Entry::json).collect::<Vec<_>>()}));
    Some(match parts[..] {
        ["catalog", kind, "find", extra] => {
            let (mut query, mut skip) = (String::new(), 0);
            for (name, value) in extra.split('&').filter_map(|pair| pair.split_once('=')) {
                match name {
                    "search" => query = decoded(value)?,
                    "skip" => skip = value.parse().ok()?,
                    _ => {}
                }
            }
            metas(catalog.search(Kind::read(kind)?, &query, skip).await)
        }
        ["catalog", kind, id] => metas(catalog.shelf(Kind::read(kind)?, id).await),
        // Every shelf fits one answer.
        ["catalog", _, _, _] => metas(Ok(Vec::new())),
        ["meta", "album", id] => catalog.album(&decoded(id)?).await.map(|album| json!({"meta": album.json()})),
        ["meta", "artist", id] => catalog.artist(&decoded(id)?).await.map(|artist| json!({"meta": artist})),
        ["stream", "song", id] => catalog.stream(&decoded(id)?).await.map(|(url, quality)| json!({"streams": [match quality {
            Some(quality) => json!({"url": url, "quality": quality.json()}),
            None => json!({"url": url}),
        }]})),
        _ => return None,
    })
}

pub fn decoded(part: &str) -> Option<String> {
    percent_encoding::percent_decode_str(part).decode_utf8().ok().map(Into::into)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(artist: &str, name: &str, seconds: u32) -> Entry {
        Entry { id: format!("{artist}{name}{seconds}"), name: name.into(), artist: artist.into(), seconds: Some(seconds), ..Entry::default() }
    }

    #[test]
    fn the_same_song_comes_once() {
        let mut all = vec![song("Kai Engel", "Idea", 200)];
        add(&mut all, vec![song("kai engel", "IDEA", 202), song("Kai Engel", "Idea", 300), song("Ada", "Idea", 200)]);
        assert_eq!(all.len(), 3);
        let names: Vec<_> = in_turns(vec![song("a", "1", 1), song("a", "2", 1), song("a", "3", 1)], vec![song("b", "1", 1)]).into_iter().map(|song| song.id).collect();
        assert_eq!(names, ["a11", "b11", "a21", "a31"]);
    }

    #[test]
    fn what_was_meant_comes_first() {
        let mut all = [song("Ada", "Skyblue", 1), song("Ada", "The blue sea", 1), song("Blue", "Sea", 1), song("Blue", "Other", 1), song("Ada", "Blue", 1), song("Ada", "Blue moon", 1)];
        all.sort_by_key(|song| Reverse(fit(song, "blue")));
        let names: Vec<_> = all.iter().map(|song| song.name.as_str()).collect();
        assert_eq!(names, ["Blue", "Sea", "Other", "The blue sea", "Blue moon", "Skyblue"]);
        assert_eq!(fit(&song("Blue", "Sea", 1), "blue sea"), 3);
    }

    #[test]
    fn shelves_are_in_order() {
        let manifest = Catalog::manifest();
        assert!(manifest["catalogs"].as_array().unwrap().len() <= 12);
        for shelf in &SHELVES {
            let picks = this_week(shelf);
            let mut once = picks.clone();
            once.sort_unstable();
            once.dedup();
            assert_eq!(once.len(), shelf.picks.len(), "{}", shelf.name);
            assert!(picks.iter().all(|id| id.starts_with("ia:") || id.starts_with("oa:")));
        }
    }
}
