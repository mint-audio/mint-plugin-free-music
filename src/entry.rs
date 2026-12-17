//! A song, album or artist, and how Mint wants to read it.

use crate::licence::Licence;
use serde_json::{json, Map, Value};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Kind {
    #[default]
    Song,
    Album,
    Artist,
}

impl Kind {
    pub fn read(text: &str) -> Option<Self> {
        match text {
            "song" => Some(Self::Song),
            "album" => Some(Self::Album),
            "artist" => Some(Self::Artist),
            _ => None,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Song => "song",
            Self::Album => "album",
            Self::Artist => "artist",
        }
    }
}

/// What a song's file is like, as far as its source tells.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Quality {
    pub codec: Option<&'static str>,
    pub bit_depth: Option<u8>,
    pub bytes: u64,
    /// On average, in kbit/s.
    pub bitrate: Option<u32>,
}

impl Quality {
    pub fn of(codec: Option<&'static str>, bytes: u64, seconds: f64) -> Self {
        let bitrate = (seconds > 0.0).then(|| (bytes as f64 / 125.0 / seconds).round() as u32);
        Self { codec, bytes, bitrate, bit_depth: None }
    }

    pub fn json(&self) -> Value {
        let mut all = json!({"bytes": self.bytes});
        if let Some(codec) = self.codec {
            all["codec"] = json!(codec);
            all["lossless"] = json!(["flac", "alac", "pcm"].contains(&codec));
        }
        if let Some(depth) = self.bit_depth {
            all["bitDepth"] = json!(depth);
        }
        if let Some(bitrate) = self.bitrate {
            all["bitrate"] = json!(bitrate);
        }
        all
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Entry {
    pub kind: Kind,
    pub id: String,
    pub name: String,
    pub artist: String,
    /// The artist has a page here, which goes by the name.
    pub artist_page: bool,
    pub album: Option<String>,
    pub poster: Option<String>,
    pub year: Option<u16>,
    pub seconds: Option<u32>,
    pub quality: Option<Quality>,
    pub licence: Option<Licence>,
    /// Its page at the source.
    pub link: Option<String>,
    /// The source, in words.
    pub from: &'static str,
    /// How often it was played there, to put the best first.
    pub plays: u64,
}

/// An album with its songs.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Album {
    pub about: Entry,
    pub songs: Vec<Entry>,
    /// Songs that stay out because of their licence.
    pub left_out: usize,
}

impl Entry {
    /// The line the licences ask for: title, who made it, the licence and where it is from.
    fn credit(&self) -> Option<String> {
        let licence = self.licence.as_ref()?;
        Some(format!("“{}” by {}, {}, from {}", self.name, self.artist, licence.name, self.from))
    }

    pub fn json(&self) -> Value {
        let mut all = Map::new();
        let mut put = |name: &str, value: Value| {
            if !value.is_null() && value != "" {
                all.insert(name.to_owned(), value);
            }
        };
        put("id", json!(self.id));
        put("type", json!(self.kind.name()));
        put("name", json!(self.name));
        put("poster", json!(self.poster));
        if self.kind != Kind::Artist {
            put("artist", json!(self.artist));
            put("artistId", json!(self.artist_page.then_some(&self.artist)));
            put("album", json!(self.album));
            put("year", json!(self.year));
            put("duration", json!(self.seconds));
            put("quality", json!(self.quality.as_ref().map(Quality::json)));
            put("license", json!(self.licence.as_ref().map(|licence| json!({"name": licence.name, "url": licence.url}))));
            put("link", json!(self.link));
            put("credit", json!(self.credit()));
        }
        Value::Object(all)
    }
}

impl Album {
    pub fn json(&self) -> Value {
        let mut all = self.about.json();
        all["songs"] = self.songs.iter().take(500).map(Entry::json).collect();
        if self.left_out > 0 {
            let total = self.left_out + self.songs.len();
            all["description"] = json!(format!("{} of its {total} songs are here. The others have a licence that Mint can’t use.", self.songs.len()));
        }
        all
    }
}
