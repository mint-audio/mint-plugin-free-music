//! The Internet Archive: its mirror of Jamendo, some netlabels, and the recordings of Musopen.
//!
//! Anybody can upload to the Archive and write any licence next to it. So only these collections
//! count, whose labels gave their own music away, and within them each item's `licenseurl`. A file that
//! names another licence than its item stays out.

use crate::{
    entry::{Album, Entry, Kind, Quality},
    licence::{self, Licence},
    server::Troubles,
    text::{has_all, is_fit, key, same, tidy, without_front, without_number, without_tag},
    web::{part, Cache, Error, Result, Web, MAX_PICTURE},
};
use futures_util::future::join_all;
use serde_json::Value;
use std::{sync::Arc, time::Duration};

pub const HOME: &str = "https://archive.org";
const NAME: &str = "the Internet Archive";
const JAMENDO: &str = "Jamendo, kept by the Internet Archive";

const JAMENDO_ALBUMS: &str = "jamendo-albums";
const LABELS: [&str; 27] = [
    "12rec", "1bit_wonder", "aaahh", "afmusic", "bad-panda", "birdsong", "blocsonic", "bumpfoot", "camomille",
    "diymusicians", "happypuppy", "headphonica", "hujanrekords", "kazoomzoom", "labelnetlabel", "mixgalaxy-records",
    "monofonicos-netlabel", "mt", "no-response", "no-source", "petitejolie", "southern-citys-lab",
    "soisloscerdos-netlabel", "toucan", "urbansprawl", "wm", "yesnowave",
];
/// Classical recordings that Musopen paid for and gave away. In the first one every folder is a work.
pub const WORKS: &str = "MusopenCollectionAsFlac";
pub const CHOPIN: &str = "musopen-chopin";

/// Not music.
const NO_SUBJECTS: [&str; 10] =
    ["noise", "harsh noise", "spoken word", "spokenword", "audiobook", "audiobooks", "podcast", "field recordings", "radio show", "sound effects"];

const PAGE: usize = 100;
/// Albums whose songs are looked through in one round of a search.
const LOOK: usize = 8;
const MAX_FILE: u64 = 120 << 20;
const SONG: std::ops::RangeInclusive<f64> = 20.0..=7200.0;

#[derive(Clone)]
struct Listed {
    album: Entry,
    subjects: String,
}

/// One item of the Archive. It is one album, or several if its folders are works.
struct Item {
    albums: Vec<Album>,
    cover: Option<String>,
}

pub struct Archive {
    web: Web,
    commercial: bool,
    lists: Cache<Arc<Vec<Listed>>>,
    items: Cache<Arc<Item>>,
}

impl Archive {
    pub fn new(base: &str, commercial: bool, troubles: Troubles) -> Self {
        Self {
            web: Web::new("The Internet Archive", base, 4, troubles),
            commercial,
            lists: Cache::new(300, Duration::from_secs(3 * 3600)),
            items: Cache::new(400, Duration::from_secs(24 * 3600)),
        }
    }

    async fn list(&self, what: &str, page: usize) -> Result<Arc<Vec<Listed>>> {
        let fetch = async {
            let nc = if self.commercial { "" } else { r" OR *licenses\/by-nc\/* OR *licenses\/by-nc-sa\/*" };
            let query = format!(
                r#"mediatype:audio AND (collection:({JAMENDO_ALBUMS} OR {}) OR identifier:({WORKS} OR {CHOPIN})) AND licenseurl:(*licenses\/by\/* OR *licenses\/by-sa\/* OR *publicdomain*{nc}) AND {what}"#,
                LABELS.join(" OR "),
            );
            let fields: String =
                ["identifier", "title", "creator", "licenseurl", "year", "date", "subject", "downloads"].map(|field| format!("&fl[]={field}")).concat();
            let answer = self.web.json(&format!("advancedsearch.php?q={}{fields}&sort[]={}&rows={PAGE}&page={}&output=json", part(&query), part("downloads desc"), page + 1)).await?;
            let docs = answer["response"]["docs"].as_array().ok_or(Error::Unreachable)?;
            Ok(Arc::new(docs.iter().filter_map(|doc| listed(doc, self.commercial)).collect()))
        };
        self.lists.get(&format!("{page} {what}"), fetch).await
    }

    async fn item(&self, id: &str) -> Result<Arc<Item>> {
        let fetch = async { item(&self.web.json(&format!("metadata/{}", part(id))).await?, self.commercial).map(Arc::new).ok_or(Error::Missing) };
        self.items.get(id, fetch).await
    }

    /// One round of a search, and whether there may be another one.
    pub async fn find(&self, kind: Kind, words: &[String], round: usize) -> Result<(Vec<Entry>, bool)> {
        let what = words.iter().map(|word| format!("\"{word}\"")).collect::<Vec<_>>().join(" AND ");
        if kind == Kind::Song {
            // The descriptions list the songs. Where the words stand together, it is likely one of them.
            let together = format!("\"{}\"", words.join(" "));
            let (together, all) = tokio::join!(self.list(&together, 0), self.list(&what, 0));
            let mut list: Vec<Listed> = together.iter().chain(&all).flat_map(|list| list.iter().cloned()).collect();
            all?;
            list.sort_by_key(|listed| {
                let named = key(&format!("{} {}", listed.album.name, listed.album.artist));
                std::cmp::Reverse(words.iter().filter(|word| named.contains(word.as_str())).count())
            });
            let mut seen = std::collections::HashSet::new();
            list.retain(|listed| seen.insert(listed.album.id.clone()));
            let some: Vec<_> = list.iter().skip(round * LOOK).take(LOOK).collect();
            let items = join_all(some.iter().map(|listed| self.item(item_of(&listed.album.id)))).await;
            if !some.is_empty() && items.iter().all(|item| matches!(item, Err(Error::Unreachable))) {
                return Err(Error::Unreachable);
            }
            let mut found = if round == 0 { self.works(words, |work| work.songs).await } else { Vec::new() };
            for (listed, item) in some.iter().zip(items) {
                let Ok(item) = item else { continue };
                let songs = || item.albums.iter().flat_map(|album| &album.songs);
                let named = |song: &&Entry| has_all(words, &[&song.name, &song.artist, song.album.as_deref().unwrap_or_default()]);
                let before = found.len();
                found.extend(songs().filter(named).cloned());
                // Somebody looks for a kind of music, not for a name.
                if found.len() == before && has_all(words, &[&listed.subjects]) {
                    found.extend(songs().take(2).cloned());
                }
            }
            return Ok((found, list.len() > (round + 1) * LOOK));
        }
        let list = self.list(&what, round).await?;
        let albums = list.iter().filter(|listed| has_all(words, &[&listed.album.name, &listed.album.artist, &listed.subjects]));
        let mut found: Vec<Entry> = albums.map(|listed| listed.album.clone()).filter(|album| item_of(&album.id) != WORKS).collect();
        // Those that are called so before those that are only of that kind.
        found.sort_by_key(|album| !has_all(words, &[&album.name, &album.artist]));
        if kind == Kind::Artist {
            found.retain(|album| album.artist_page && has_all(words, &[&album.artist]));
        } else if round == 0 {
            found.splice(0..0, self.works(words, |work| vec![work.about]).await);
        }
        // The end is only sure when the Archive gives nothing more.
        Ok((found, !list.is_empty()))
    }

    /// What of Musopen's works has all these words. The Archive's search doesn't know its folders.
    async fn works(&self, words: &[String], of: impl Fn(Album) -> Vec<Entry>) -> Vec<Entry> {
        let Ok(item) = self.item(WORKS).await else { return Vec::new() };
        let found = item.albums.iter().cloned().flat_map(of);
        found.filter(|entry| has_all(words, &[&entry.name, &entry.artist, entry.album.as_deref().unwrap_or_default()])).collect()
    }

    /// Albums by their ids, in this order. Folders of an item are albums too.
    pub async fn albums(&self, ids: &[&str]) -> Result<Vec<Entry>> {
        let plain: Vec<_> = ids.iter().filter(|id| !id.contains('/')).map(|id| format!("\"{id}\"")).collect();
        let mut found = Vec::new();
        if !plain.is_empty() {
            let list = self.list(&format!("identifier:({})", plain.join(" OR ")), 0).await?;
            found.extend(list.iter().map(|listed| listed.album.clone()));
        }
        if ids.iter().any(|id| id.contains('/')) {
            let item = self.item(WORKS).await;
            found.extend(item.iter().flat_map(|item| &item.albums).map(|album| album.about.clone()));
        }
        Ok(ids.iter().filter_map(|id| found.iter().find(|album| album.id.strip_prefix("ia:") == Some(id)).cloned()).collect())
    }

    /// An artist's albums and their best known songs.
    pub async fn artist(&self, name: &str) -> Result<(Vec<Entry>, Vec<Entry>)> {
        let quoted = name.replace(['"', '\\'], " ");
        let list = self.list(&format!("(creator:\"{quoted}\" OR title:\"{quoted}\")"), 0).await?;
        let mut albums: Vec<Entry> = list.iter().map(|listed| &listed.album).filter(|album| album.artist_page && same(&album.artist, name)).cloned().collect();
        albums.sort_by_key(|album| std::cmp::Reverse(album.plays));
        let best = join_all(albums.iter().take(4).map(|album| self.item(item_of(&album.id)))).await;
        let songs = best.iter().flatten().flat_map(|item| &item.albums).flat_map(|album| album.songs.iter().take(8)).filter(|song| same(&song.artist, name));
        Ok((songs.cloned().collect(), albums))
    }

    pub async fn album(&self, id: &str) -> Result<Album> {
        let item = self.item(item_of(id)).await?;
        item.albums.iter().find(|album| album.about.id.strip_prefix("ia:") == Some(id)).cloned().ok_or(Error::Missing)
    }

    /// Where a song can be loaded.
    pub async fn stream(&self, id: &str) -> Result<(String, Option<Quality>)> {
        let item = self.item(item_of(id)).await?;
        let song = item.albums.iter().flat_map(|album| &album.songs).find(|song| song.id.strip_prefix("ia:") == Some(id)).ok_or(Error::Missing)?;
        let (item, file) = id.split_once('/').ok_or(Error::Missing)?;
        let end = self.web.end_of(&self.file(item, file)).await?;
        // The Archive hands its files out from machines of its own, and from nowhere else.
        let host = end.split('/').nth(2).unwrap_or_default();
        let own = host.ends_with(".archive.org") || end.starts_with(self.web.base());
        own.then(|| (end, song.quality.clone())).ok_or(Error::Unreachable)
    }

    pub async fn cover(&self, id: &str) -> Result<(String, Vec<u8>)> {
        let item = self.item(id).await?;
        self.web.picture(&self.file(id, item.cover.as_ref().ok_or(Error::Missing)?)).await
    }

    fn file(&self, item: &str, file: &str) -> String {
        let file: Vec<_> = file.split('/').map(part).collect();
        format!("{}/download/{}/{}", self.web.base(), part(item), file.join("/"))
    }
}

/// Musopen's recordings come without pictures, so there is one for each composer, by the name of the folders.
pub fn own_cover(composer: &str) -> Option<&'static [u8]> {
    Some(match composer {
        "Bach" => include_bytes!("../covers/Bach.png"),
        "Beethoven" => include_bytes!("../covers/Beethoven.png"),
        "Borodin" => include_bytes!("../covers/Borodin.png"),
        "Brahms" => include_bytes!("../covers/Brahms.png"),
        "Chopin" => include_bytes!("../covers/Chopin.png"),
        "Dvorak" => include_bytes!("../covers/Dvorak.png"),
        "Greig" => include_bytes!("../covers/Greig.png"),
        "Haydn" => include_bytes!("../covers/Haydn.png"),
        "Mendelssohn" => include_bytes!("../covers/Mendelssohn.png"),
        "Mozart" => include_bytes!("../covers/Mozart.png"),
        "Rimsky-Korsakov" => include_bytes!("../covers/Rimsky-Korsakov.png"),
        "Schubert" => include_bytes!("../covers/Schubert.png"),
        "Smetana" => include_bytes!("../covers/Smetana.png"),
        "Suk" => include_bytes!("../covers/Suk.png"),
        "Tchaikovsky" => include_bytes!("../covers/Tchaikovsky.png"),
        _ => return None,
    })
}

fn item_of(id: &str) -> &str {
    let id = id.strip_prefix("ia:").unwrap_or(id);
    id.split('/').next().unwrap_or(id)
}

/// A field that is one text or several.
fn texts(value: &Value) -> Vec<String> {
    let several = value.as_array().map_or_else(|| vec![value], |values| values.iter().collect());
    several.into_iter().filter_map(|value| value.as_str().map(tidy).or_else(|| value.as_u64().map(|n| n.to_string()))).filter(|text| !text.is_empty()).collect()
}

fn text(value: &Value) -> String {
    texts(value).into_iter().next().unwrap_or_default()
}

fn number(value: &Value) -> Option<u64> {
    value.as_u64().or_else(|| value.as_str()?.parse().ok())
}

fn year(data: &Value) -> Option<u16> {
    let read = |value: &Value| text(value).get(..4)?.parse().ok().filter(|year| (1900..2200).contains(year));
    read(&data["year"]).or_else(|| read(&data["date"]))
}

fn welcome(title: &str, subjects: &[String]) -> bool {
    !subjects.iter().flat_map(|subject| subject.split([';', ','])).any(|subject| NO_SUBJECTS.contains(&key(subject).as_str()))
        && is_fit(title)
        && is_fit(&subjects.join(" "))
}

fn several(artist: &str) -> bool {
    let key = key(artist);
    ["various", "va", "v a", "varios", "ccmixter"].iter().any(|name| key == *name || key.starts_with(&format!("{name} ")))
}

/// Whose album it is and what it is called; titles here are mostly "Artist - Album [label's number]".
fn names(id: &str, title: &str, creator: &str) -> Option<(String, String)> {
    let mut name = without_tag(&tidy(title), id);
    let mut artist = tidy(creator);
    let front = name.split_once(" - ").or_else(|| name.split_once(" – ")).or_else(|| name.split_once(" — ")).map(|(front, _)| tidy(front));
    if let Some(front) = front.filter(|front| !same(front, &artist)) {
        // A label wrote its own name as the creator, or the musician's behind a band's.
        if artist.is_empty() || !id.starts_with("jamendo-") {
            artist = front;
        }
    }
    while let Some(rest) = without_front(&name, &artist) {
        name = rest.to_owned();
    }
    let name = without_kind(name.trim_matches(['"', '“', '”', ' '])).to_owned();
    if several(&artist) {
        artist = "Various artists".into();
    }
    (!name.is_empty() && !artist.is_empty() && key(&name).replace(' ', "") != key(id).replace(' ', "")).then_some((artist, name))
}

/// "Calls and Echoes (LP, 2014)" is "Calls and Echoes".
fn without_kind(name: &str) -> &str {
    // Jamendo's mirror cuts long titles off.
    let name = name.rsplit_once(" (").filter(|(_, last)| !last.contains(')')).map_or(name, |(front, _)| front);
    let kind = |text: &str| key(text).split(' ').all(|word| ["lp", "ep", "album", "single", "cd"].contains(&word) || word.len() == 4 && word.parse::<u16>().is_ok());
    name.strip_suffix(')').and_then(|front| front.rsplit_once(" (")).filter(|(_, last)| kind(last)).map_or(name, |(front, _)| front)
}

fn about(id: &str, data: &Value, licence: Licence) -> Option<Entry> {
    let (artist, name) = match id {
        CHOPIN => ("Frédéric Chopin".into(), "The Complete Chopin Collection".into()),
        WORKS => ("Musopen".into(), "Musopen Collection".into()),
        _ => names(id, &text(&data["title"]), &texts(&data["creator"]).join(", "))?,
    };
    let musopen = [WORKS, CHOPIN].contains(&id);
    let poster = match id {
        CHOPIN => Some("covers/own/Chopin".into()),
        WORKS => None,
        _ => Some(format!("covers/ia/{}", part(id))),
    };
    Some(Entry {
        kind: Kind::Album,
        id: format!("ia:{id}"),
        artist_page: !several(&artist) && !musopen,
        name,
        artist,
        poster,
        year: year(data),
        licence: Some(licence),
        link: Some(format!("https://archive.org/details/{}", part(id))),
        from: if id.starts_with("jamendo-") { JAMENDO } else { NAME },
        plays: number(&data["downloads"]).unwrap_or_default(),
        ..Entry::default()
    })
}

fn listed(doc: &Value, commercial: bool) -> Option<Listed> {
    let subjects = texts(&doc["subject"]);
    if !welcome(&text(&doc["title"]), &subjects) || licence::taken_out(&format!("ia:{}", doc["identifier"].as_str()?)) {
        return None;
    }
    let licence = licence::allowed(&text(&doc["licenseurl"]), commercial)?;
    Some(Listed { album: about(doc["identifier"].as_str()?, doc, licence)?, subjects: subjects.join(" ") })
}

/// "4:05" or "245.3".
fn seconds(value: &Value) -> Option<f64> {
    let text = text(value);
    text.split(':').try_fold(0.0, |sum, part| Some(sum * 60.0 + part.trim().parse::<f64>().ok()?))
}

/// The name of a file without its ending, and without the kinds of copies that old items have.
fn stem(file: &str) -> &str {
    let stem = file.rsplit_once('.').map_or(file, |(stem, _)| stem);
    ["_vbr", "_64kb", "_128kb", "_192kb", "_320kb"].iter().find_map(|copy| stem.strip_suffix(copy)).unwrap_or(stem)
}

struct Sound<'a> {
    data: &'a Value,
    name: &'a str,
    /// The file it was made from, or itself.
    original: &'a str,
    quality: u8,
    seconds: f64,
}

fn codec(name: &str, format: &str) -> Option<&'static str> {
    let ending = name.rsplit('.').next()?.to_ascii_lowercase();
    Some(match ending.as_str() {
        "flac" => "flac",
        "mp3" => "mp3",
        "ogg" if format == "Ogg Vorbis" => "vorbis",
        "opus" => "opus",
        "m4a" if format.contains("Lossless") => "alac",
        "aac" => "aac",
        _ => return None,
    })
}

fn quality_of(sound: &Sound) -> Quality {
    let format = text(&sound.data["format"]);
    let codec = codec(sound.name, &format);
    let known = Quality::of(codec, number(&sound.data["size"]).unwrap_or_default(), sound.seconds);
    // Only the better ones are named.
    Quality { bit_depth: (codec == Some("flac") && format.starts_with("24bit")).then_some(24), ..known }
}

/// A file that Mint can play.
fn sound(file: &Value) -> Option<Sound<'_>> {
    let name = file["name"].as_str()?;
    let ending = name.rsplit('.').next().unwrap_or_default().to_ascii_lowercase();
    let derived = file["source"] == "derivative";
    let quality = match (ending.as_str(), derived) {
        ("flac", _) => 5,
        ("m4a" | "aac", false) => 4,
        ("mp3", false) => 3,
        ("mp3", true) if text(&file["format"]).starts_with("64K") => return None,
        ("mp3", true) => 2,
        ("ogg" | "opus", false) => 2,
        ("ogg", true) => 1,
        _ => return None,
    };
    let seconds = seconds(&file["length"]).filter(|seconds| SONG.contains(seconds))?;
    let fits = number(&file["size"]).is_some_and(|size| size <= MAX_FILE);
    let open = text(&file["private"]) != "true" && name.len() < 400;
    (fits && open).then(|| Sound { data: file, name, original: file["original"].as_str().filter(|_| derived).unwrap_or(name), quality, seconds })
}

/// "Composer - [1 -] Work - [1 -] Movement".
fn work(title: &str) -> Option<(String, String, Option<String>)> {
    let mut parts = title.split(" - ").map(str::trim).filter(|part| !part.bytes().all(|b| b.is_ascii_digit()));
    let (composer, work) = (parts.next()?.to_owned(), parts.next()?.to_owned());
    let movement = parts.collect::<Vec<_>>().join(" - ");
    Some((composer, work, (!movement.is_empty()).then_some(movement)))
}

/// Whether a file says nothing about its licence, or the same as its item.
fn agrees(file: &Value, item: &Licence, commercial: bool) -> bool {
    let said = texts(&file["license"]);
    said.iter().all(|said| licence::address_in(said).and_then(|url| licence::allowed(url, commercial)).is_some_and(|own| licence::kind(&own) == licence::kind(item)))
}

fn item(answer: &Value, commercial: bool) -> Option<Item> {
    let data = &answer["metadata"];
    let id = data["identifier"].as_str()?;
    let collections = texts(&data["collection"]);
    let ours = [WORKS, CHOPIN].contains(&id) || collections.iter().any(|name| name == JAMENDO_ALBUMS || LABELS.contains(&name.as_str()));
    if !ours || licence::taken_out(&format!("ia:{id}")) || data["access-restricted-item"] == "true" || !welcome(&text(&data["title"]), &texts(&data["subject"])) {
        return None;
    }
    let licence = licence::allowed(&text(&data["licenseurl"]), commercial)?;
    let album = about(id, data, licence.clone())?;
    let files = answer["files"].as_array()?;

    // The best file of each song, in the order of the tracks, and whether all its files have the item's licence.
    let mut best: Vec<(Entry, Sound, (u32, usize), bool)> = Vec::new();
    for (at, sound) in files.iter().filter_map(sound).enumerate() {
        // What was made from a file often says less than the file itself.
        let original = files.iter().find(|file| file["name"] == sound.original).unwrap_or(sound.data);
        let field = |name: &str| Some(text(&original[name])).filter(|text| !text.is_empty()).unwrap_or_else(|| text(&sound.data[name]));
        let song = song(&album, &sound, &field);
        let track = field("track").split('/').next().and_then(|track| track.trim().parse::<u32>().ok());
        let free = agrees(original, &licence, commercial) && agrees(sound.data, &licence, commercial);
        let twin = |(other, known, ..): &&mut (Entry, Sound, _, _)| {
            known.original == sound.original || stem(known.name) == stem(sound.name) || same(&other.name, &song.name) && same(&other.artist, &song.artist) && (known.seconds - sound.seconds).abs() < 4.0
        };
        match best.iter_mut().find(twin) {
            Some(known) => {
                known.3 &= free;
                if known.1.quality < sound.quality {
                    (known.0, known.1) = (song, sound);
                }
            }
            None => best.push((song, sound, (track.unwrap_or(u32::MAX), at), free)),
        }
    }
    if id != WORKS {
        best.sort_by_key(|(_, _, order, _)| *order);
    }
    let mut albums: Vec<Album> = Vec::new();
    for (mut song, sound, _, free) in best {
        if !is_fit(&song.name) || licence::taken_out(&song.id) {
            continue;
        }
        let folder = if id == WORKS { sound.name.split_once('/').map(|(folder, _)| folder) } else { None };
        let mut own = album.clone();
        if let Some(folder) = folder {
            let Some((composer, work, movement)) = work(&song.name) else { continue };
            own.id = format!("{}/{folder}", album.id);
            own.name = format!("{composer}: {work}");
            own.artist = song.artist.clone();
            own.poster = folder.split('_').next().filter(|name| own_cover(name).is_some()).map(|name| format!("covers/own/{name}"));
            song.poster = own.poster.clone();
            song.name = movement.map_or(work.clone(), |movement| format!("{work}: {movement}"));
            song.album = Some(own.name.clone());
        } else if id == WORKS {
            continue;
        }
        let at = albums.iter().position(|album| album.about.id == own.id).unwrap_or_else(|| {
            albums.push(Album { about: own, ..Album::default() });
            albums.len() - 1
        });
        if free {
            albums[at].songs.push(song);
        } else {
            albums[at].left_out += 1;
        }
    }
    albums.retain(|album| !album.songs.is_empty());
    (!albums.is_empty()).then(|| Item { albums, cover: cover(files) })
}

/// "ada_lovelace_complete_works_03_waltz_in_f" as a title is "Waltz in f".
fn end_of_file_name(given: &str, name: &str) -> Option<String> {
    if given != name || name != name.to_lowercase() {
        return None;
    }
    let words: Vec<&str> = name.split(' ').collect();
    let number = words.iter().position(|word| word.len() == 2 && word.bytes().all(|b| b.is_ascii_digit())).filter(|at| *at >= 2)?;
    let end = words[number + 1..].join(" ");
    let first = end.chars().next()?;
    Some(format!("{}{}", first.to_uppercase(), &end[first.len_utf8()..]))
}

fn song(album: &Entry, sound: &Sound, field: &dyn Fn(&str) -> String) -> Entry {
    let file = sound.name.rsplit('/').next().unwrap_or(sound.name);
    let given = field("title");
    let mut name = if given.is_empty() { tidy(stem(file)) } else { given };
    let mut artist = [field("artist"), field("creator")].into_iter().find(|artist| !artist.is_empty() && !several(artist)).unwrap_or_default();
    let track = field("track").split('/').next().and_then(|track| track.trim().parse().ok());
    name = without_number(&name, track).to_owned();
    if let Some(end) = end_of_file_name(&text(&sound.data["title"]), &name) {
        name = end;
    }
    if artist.is_empty() {
        artist = album.artist.clone();
        // On a compilation the title often says who it is.
        if !album.artist_page && album.id != format!("ia:{CHOPIN}") {
            if let Some((front, rest)) = name.split_once(" - ").filter(|_| album.id != format!("ia:{WORKS}")) {
                (artist, name) = (front.trim().to_owned(), rest.trim().to_owned());
            }
        }
    }
    for front in [artist.as_str(), album.artist.as_str()] {
        if let Some(rest) = without_front(&name, front) {
            name = rest.to_owned();
        }
    }
    Entry {
        kind: Kind::Song,
        id: format!("{}/{}", album.id, sound.name),
        artist_page: album.artist_page && same(&artist, &album.artist),
        name,
        artist,
        album: Some(album.name.clone()),
        seconds: Some(sound.seconds.round() as u32),
        quality: Some(quality_of(sound)),
        ..album.clone()
    }
}

/// The front cover among the pictures somebody put there. Waveforms and small previews aren't covers.
fn cover(files: &[Value]) -> Option<String> {
    let pictures = files.iter().filter_map(|file| {
        let name = file["name"].as_str()?;
        let lower = name.to_ascii_lowercase();
        let picture = [".jpg", ".jpeg", ".png"].iter().any(|ending| lower.ends_with(ending));
        let size = number(&file["size"])?;
        let real = file["source"] == "original" && !lower.starts_with("__ia") && !lower.contains("spectrogram") && (10_000..MAX_PICTURE as u64).contains(&size);
        let rank = match () {
            _ if ["cover", "front", "folder"].iter().any(|word| lower.contains(word)) => 0,
            _ if ["back", "inside", "inlay", "cd", "logo", "poster", "booklet", "tray"].iter().any(|word| lower.contains(word)) => 2,
            _ => 1,
        };
        (picture && real).then(|| ((rank, size > 3 << 20), name.to_owned()))
    });
    pictures.min_by_key(|(rank, _)| *rank).map(|(_, name)| name)
}
