//! Open Audio, the public music server of the Funkwhale project, which keeps a copy of the Free
//! Music Archive.
//!
//! Everybody can upload there, and many songs have no licence or only one that somebody picked. So a
//! song counts only when the file itself names a Creative Commons licence, as those of the Free
//! Music Archive do, and the server's own field says the same.

use crate::{
    entry::{Album, Entry, Kind, Quality},
    licence,
    server::Troubles,
    text::{has_all, has_any, is_fit, key, same, tidy},
    web::{part, Cache, Error, Result, Web},
};
use serde_json::Value;
use std::{
    collections::HashSet,
    sync::{Arc, Mutex, PoisonError},
    time::{Duration, Instant},
};

pub const HOME: &str = "https://open.audio";
const NAME: &str = "the Free Music Archive, kept by Open Audio";
const PAGE: usize = 50;

#[derive(Clone)]
struct Track {
    song: Entry,
    album: Option<Entry>,
    order: (u64, u64),
}

#[derive(Default)]
struct Page {
    tracks: Vec<Track>,
    /// Those with a licence that isn't free enough, or none.
    left_out: usize,
    more: bool,
}

pub struct OpenAudio {
    web: Web,
    commercial: bool,
    pages: Cache<Arc<Page>>,
    /// Where the covers are; these addresses work for an hour.
    covers: Mutex<Vec<(u64, String, Instant)>>,
}

impl OpenAudio {
    pub fn new(base: &str, commercial: bool, troubles: Troubles) -> Self {
        Self {
            web: Web::new("Open Audio", base, 3, troubles),
            commercial,
            pages: Cache::new(400, Duration::from_secs(6 * 3600)),
            covers: Mutex::default(),
        }
    }

    async fn page(&self, what: &str, page: usize) -> Result<Arc<Page>> {
        let fetch = async {
            let answer = self.web.json(&format!("api/v2/tracks?{what}&playable=true&page_size={PAGE}&page={}", page + 1)).await;
            // It says 404 for a page after the last one.
            let answer = match answer {
                Err(Error::Missing) if page > 0 => return Ok(Arc::default()),
                answer => answer?,
            };
            let given = answer["results"].as_array().ok_or(Error::Unreachable)?;
            let tracks: Vec<Track> = given.iter().filter_map(|given| self.track(given)).collect();
            Ok(Arc::new(Page { left_out: given.len() - tracks.len(), tracks, more: answer["next"].is_string() }))
        };
        self.pages.get(&format!("{page} {what}"), fetch).await
    }

    /// Up to `most` pages as one.
    async fn pages(&self, what: &str, most: usize) -> Result<Page> {
        let mut all = Page::default();
        for at in 0..most {
            let page = match self.page(what, at).await {
                Err(error) if at == 0 => return Err(error),
                Err(_) => break,
                Ok(page) => page,
            };
            all.tracks.extend_from_slice(&page.tracks);
            all.left_out += page.left_out;
            all.more = page.more;
            if !page.more {
                break;
            }
        }
        Ok(all)
    }

    fn track(&self, given: &Value) -> Option<Track> {
        let stated = licence::allowed(licence::address_in(given["copyright"].as_str()?)?, self.commercial)?;
        let coded = licence::allowed(&licence::address_of(given["license"].as_str()?)?, self.commercial)?;
        let upload = given["uploads"].as_array()?.first()?;
        if licence::kind(&stated) != licence::kind(&coded) || given["content_category"].as_str().is_some_and(|kind| kind != "music") {
            return None;
        }
        let id = given["id"].as_u64()?;
        if licence::taken_out(&format!("oa:{id}")) || licence::taken_out(&format!("oa album:{}", given["album"]["id"])) {
            return None;
        }
        let name = tidy(given["title"].as_str()?);
        let artist = credits(&given["artist_credit"])?;
        let seconds = upload["duration"].as_u64().filter(|seconds| (20..=7200).contains(seconds))?;
        let data = &given["album"];
        let year = data["release_date"].as_str().and_then(|date| date.get(..4)?.parse().ok());
        let entry = |kind, id: String, name, artist| Entry { kind, id, name, artist, artist_page: true, year, licence: Some(stated.clone()), from: NAME, ..Entry::default() };
        let album = data["id"].as_u64().zip(data["title"].as_str()).map(|(id, title)| {
            let artist = credits(&data["artist_credit"]).unwrap_or_else(|| artist.clone());
            Entry {
                poster: self.keep_cover(id, &data["cover"]).then(|| format!("covers/oa/{id}")),
                link: Some(format!("{HOME}/library/albums/{id}")),
                artist_page: !same(&artist, "Various Artists"),
                ..entry(Kind::Album, format!("oa:{id}"), tidy(title), artist)
            }
        });
        let song = Entry {
            album: album.as_ref().map(|album| album.name.clone()),
            poster: album.as_ref().and_then(|album| album.poster.clone()),
            seconds: Some(seconds as u32),
            quality: upload["size"].as_u64().filter(|size| *size > 0).map(|size| Quality::of(codec(upload), size, seconds as f64)),
            link: Some(format!("{HOME}/library/tracks/{id}")),
            plays: given["downloads_count"].as_u64().unwrap_or_default(),
            ..entry(Kind::Song, format!("oa:{id}"), name, artist)
        };
        let order = |name: &str| given[name].as_u64().unwrap_or(1);
        let music = !has_any(&["jingles", "podcast", "audiobook"], &[&song.name, song.album.as_deref().unwrap_or_default()]);
        (music && !song.name.is_empty() && is_fit(&song.name)).then(|| Track { song, album, order: (order("disc_number"), order("position")) })
    }

    fn keep_cover(&self, id: u64, cover: &Value) -> bool {
        let urls = &cover["urls"];
        let Some(url) = [&urls["large_square_crop"], &urls["original"]].into_iter().find_map(Value::as_str) else { return false };
        let mut covers = self.covers.lock().unwrap_or_else(PoisonError::into_inner);
        covers.retain(|(known, _, at)| *known != id && at.elapsed() < Duration::from_secs(50 * 60));
        covers.push((id, url.to_owned(), Instant::now()));
        true
    }

    fn cover_url(&self, id: u64) -> Option<String> {
        let covers = self.covers.lock().unwrap_or_else(PoisonError::into_inner);
        covers.iter().find(|(known, _, at)| *known == id && at.elapsed() < Duration::from_secs(50 * 60)).map(|(_, url, _)| url.clone())
    }

    /// One round of a search, and whether there may be another one.
    pub async fn find(&self, kind: Kind, words: &[String], round: usize) -> Result<(Vec<Entry>, bool)> {
        let search = |words: &[String]| format!("q={}", part(&words.join(" ")));
        let page = self.page(&search(words), round).await?;
        let mut tracks = page.tracks.clone();
        if tracks.is_empty() && !page.more && round == 0 && words.len() > 1 {
            // It looks for the words as they stand in one name. For "artist song", ask for parts of it.
            let few = words.len().min(3) - 1;
            let parts = [&words[1..], &words[few..], &words[..few]].map(search);
            let (one, two, three) = tokio::join!(self.page(&parts[0], 0), self.page(&parts[1], 0), self.page(&parts[2], 0));
            let mut seen = HashSet::new();
            for page in [one?, two?, three?] {
                tracks.extend(page.tracks.iter().filter(|track| seen.insert(track.song.id.clone())).cloned());
            }
        }
        let mut found = Vec::new();
        for track in tracks.iter().filter(|track| track.has(words)) {
            match kind {
                Kind::Song => found.push(track.song.clone()),
                Kind::Album => found.extend(track.album.iter().filter(|album| has_all(words, &[&album.name, &album.artist])).cloned()),
                Kind::Artist => found.extend(track.album.iter().filter(|album| album.artist_page && has_all(words, &[&album.artist])).cloned()),
            }
        }
        Ok((found, page.more))
    }

    /// An artist's songs, the best known first, and the albums they are on.
    pub async fn artist(&self, name: &str) -> Result<(Vec<Entry>, Vec<Entry>)> {
        let mut tracks = self.pages(&format!("q={}", part(name)), 3).await?.tracks;
        tracks.retain(|track| same(&track.song.artist, name));
        tracks.sort_by_key(|track| std::cmp::Reverse(track.song.plays));
        let albums = tracks.iter().filter_map(|track| track.album.clone()).filter(|album| same(&album.artist, name)).collect();
        Ok((tracks.into_iter().map(|track| track.song).collect(), albums))
    }

    pub async fn album(&self, id: &str) -> Result<Album> {
        let id: u64 = id.parse().map_err(|_| Error::Missing)?;
        let mut page = self.pages(&format!("album={id}"), 4).await?;
        page.tracks.sort_by_key(|track| track.order);
        let mut about = page.tracks.iter().find_map(|track| track.album.clone()).ok_or(Error::Missing)?;
        // Songs of one album can have different licences.
        if page.tracks.iter().any(|track| track.song.licence != about.licence) {
            about.licence = None;
        }
        Ok(Album { about, songs: page.tracks.into_iter().map(|track| track.song).collect(), left_out: page.left_out })
    }

    pub async fn stream(&self, id: &str) -> Result<(String, Option<Quality>)> {
        let id: u64 = id.parse().map_err(|_| Error::Missing)?;
        let given = self.web.json(&format!("api/v2/tracks/{id}")).await?;
        let quality = self.track(&given).ok_or(Error::Missing)?.song.quality;
        let path = given["listen_url"].as_str().filter(|path| path.starts_with("/api/")).ok_or(Error::Missing)?;
        Ok((self.web.end_of(&format!("{}{path}", self.web.base())).await?, quality))
    }

    pub async fn cover(&self, id: &str) -> Result<(String, Vec<u8>)> {
        let id: u64 = id.parse().map_err(|_| Error::Missing)?;
        let url = match self.cover_url(id) {
            Some(url) => url,
            None => {
                let album = self.web.json(&format!("api/v2/albums/{id}")).await?;
                self.keep_cover(id, &album["cover"]);
                self.cover_url(id).ok_or(Error::Missing)?
            }
        };
        self.web.picture(&url).await
    }
}

impl Track {
    fn has(&self, words: &[String]) -> bool {
        has_all(words, &[&self.song.name, &self.song.artist, self.song.album.as_deref().unwrap_or_default()])
    }
}

/// An `audio/ogg` can be one of several.
fn codec(upload: &Value) -> Option<&'static str> {
    Some(match upload["mimetype"].as_str()? {
        "audio/mpeg" | "audio/mp3" => "mp3",
        "audio/flac" | "audio/x-flac" => "flac",
        "audio/opus" => "opus",
        "audio/wav" | "audio/x-wav" | "audio/aiff" | "audio/x-aiff" => "pcm",
        _ => return None,
    })
}

/// "Ada & Bo", as the song says it.
fn credits(given: &Value) -> Option<String> {
    let mut all = String::new();
    for credit in given.as_array()? {
        all += credit["credit"].as_str()?;
        all += credit["joinphrase"].as_str().filter(|text| !text.is_empty()).unwrap_or(", ");
    }
    let name = tidy(all.trim_end_matches([',', ' ']));
    (!key(&name).is_empty()).then_some(name)
}
