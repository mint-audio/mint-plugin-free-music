//! The whole program over real HTTP, with stand-ins for the sources that give recorded answers.

use axum::{
    extract::{Request, State},
    http::{header, StatusCode},
    response::{IntoResponse, Redirect, Response},
    Router,
};
use free_music::{
    catalog::Catalog,
    server::{router, serve, Troubles},
};
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};
use tokio::net::TcpListener;

const SEARCH: &str = include_str!("fixtures/search.json");
const LABEL: &str = include_str!("fixtures/item-label.json");
const WORKS: &str = include_str!("fixtures/item-works.json");
const TRACKS: &str = include_str!("fixtures/tracks.json");

/// What the stand-in was asked, and whether it is out of order.
#[derive(Clone, Default)]
struct Source {
    asked: Arc<Mutex<Vec<String>>>,
    broken: bool,
}

async fn source(State(source): State<Source>, request: Request) -> Response {
    let (path, query) = (request.uri().path().to_owned(), request.uri().query().unwrap_or_default().to_owned());
    let host = request.headers()["host"].to_str().unwrap().to_owned();
    assert!(request.headers()["user-agent"].to_str().unwrap().starts_with("Mint-free-music-plugin/"));
    source.asked.lock().unwrap().push(format!("{path}?{query}"));
    if source.broken {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    let picture = || ([(header::CONTENT_TYPE, "image/jpeg")], vec![7; 99]).into_response();
    match path.as_str() {
        "/advancedsearch.php" if query.contains("nothingness") => json!({"response": {"docs": []}}).to_string().into_response(),
        "/advancedsearch.php" => SEARCH.into_response(),
        "/metadata/badpanda018" => LABEL.into_response(),
        "/metadata/MusopenCollectionAsFlac" => WORKS.into_response(),
        "/metadata/jamendo-117853" => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
        "/metadata/elsewhere" => LABEL.replace("bad-panda", "opensource_audio").replace("\"badpanda018\"", "\"elsewhere\"").into_response(),
        "/metadata/mixed" => labelled("mixed", |name| if name.starts_with("01") { "by-nc-nd" } else { "by-nc-sa" }).into_response(),
        "/metadata/other" => labelled("other", |_| "by-nc-nd").into_response(),
        path if path.starts_with("/metadata/") => "{}".into_response(),
        path if path.starts_with("/download/") && path.ends_with(".jpg") => picture(),
        path if path.starts_with("/download/") => Redirect::to(&path.replace("/download/", "/7/items/")).into_response(),
        path if path.starts_with("/7/items/") => "sound".into_response(),
        "/api/v2/tracks" if query.contains("nothingness") => json!({"results": [], "next": null}).to_string().into_response(),
        "/api/v2/tracks" => TRACKS.replace("COVER", &host).into_response(),
        "/api/v2/tracks/1" => {
            let mut track = tracks()["results"][1].clone();
            track["license"] = json!("cc-by-nd-4.0");
            track.to_string().into_response()
        }
        path if path.starts_with("/api/v2/tracks/") => tracks()["results"][1].to_string().into_response(),
        path if path.starts_with("/api/v2/listen/") => "sound".into_response(),
        "/cover.jpg" => picture(),
        _ => StatusCode::NOT_FOUND.into_response(),
    }
}

/// The label's album, which is by-nc-sa, with a licence in the originals of its songs as well.
fn labelled(id: &str, kind: fn(&str) -> &'static str) -> String {
    let mut item: Value = serde_json::from_str(LABEL).unwrap();
    item["metadata"]["identifier"] = json!(id);
    for file in item["files"].as_array_mut().unwrap().iter_mut().filter(|file| file["source"] == "original" && file["length"].is_string()) {
        let kind = kind(file["name"].as_str().unwrap());
        file["license"] = json!(format!("Licensed to the public under http://creativecommons.org/licenses/{kind}/2.0/ verify at http://www.archive.org/"));
    }
    item.to_string()
}

fn tracks() -> Value {
    serde_json::from_str(TRACKS).unwrap()
}

async fn start(router: Router) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(serve(listener, router));
    address
}

struct Plugin {
    address: String,
    archive: Source,
    sources: [String; 2],
}

impl Plugin {
    async fn new(commercial: bool, archive_broken: bool, open_broken: bool) -> Self {
        let archive = Source { broken: archive_broken, ..Source::default() };
        let open = Source { broken: open_broken, ..Source::default() };
        let sources = [start(Router::new().fallback(source).with_state(archive.clone())).await, start(Router::new().fallback(source).with_state(open)).await];
        let troubles = Troubles::default();
        let catalog = Catalog::at(&sources[0], &sources[1], commercial, troubles.clone(), None);
        Self { address: start(router(catalog, "secret".into(), troubles)).await, archive, sources }
    }

    async fn ask(&self, path: &str) -> reqwest::Response {
        let request = reqwest::Client::new().get(format!("{}/v2/{path}", self.address));
        request.bearer_auth("secret").header("x-mint-plugin-protocol", "2").send().await.unwrap()
    }

    async fn json(&self, path: &str) -> Value {
        let response = self.ask(path).await;
        assert_eq!(response.status(), 200, "{path}");
        serde_json::from_slice(&response.bytes().await.unwrap()).unwrap()
    }

    async fn names(&self, path: &str) -> Vec<String> {
        self.json(path).await["metas"].as_array().unwrap().iter().map(|entry| entry["name"].as_str().unwrap().to_owned()).collect()
    }
}

#[tokio::test]
async fn only_mint_gets_an_answer() {
    let plugin = Plugin::new(false, false, false).await;
    let ask = |token: &'static str, protocol: &'static str| {
        let request = reqwest::Client::new().get(format!("{}/v2/about", plugin.address));
        async move { request.bearer_auth(token).header("x-mint-plugin-protocol", protocol).send().await.unwrap().status().as_u16() }
    };
    assert_eq!((ask("secret", "2").await, ask("wrong", "2").await, ask("secret", "1").await), (200, 401, 400));
    let about = plugin.json("about").await;
    assert_eq!((&about["id"], &about["protocol"], &about["does"]), (&json!("free-music"), &json!(2), &json!(["catalog"])));
    let manifest = plugin.json("manifest.json").await;
    assert_eq!(manifest["id"], "free-music");
    for path in ["logo.png", "covers/own/Chopin", "covers/ia/badpanda018"] {
        let response = plugin.ask(path).await;
        assert!(response.headers()["content-type"].to_str().unwrap().starts_with("image/"), "{path}");
    }
    for path in ["nothing", "covers/own/Nobody", "covers/ia/nobody", "catalog/song/nothing.json", "meta/song/x.json", "meta/album/oa%3Ax.json"] {
        assert_eq!(plugin.ask(path).await.status(), 404, "{path}");
    }
}

#[tokio::test]
async fn an_album_of_a_label() {
    let plugin = Plugin::new(false, false, false).await;
    let album = plugin.json("meta/album/ia%3Abadpanda018.json").await["meta"].clone();
    assert_eq!((&album["name"], &album["poster"]), (&json!("Brick City Love Song"), &json!("covers/ia/badpanda018")));
    let songs = album["songs"].as_array().unwrap();
    assert_eq!(songs.len(), 3, "the copies in other formats are the same songs: {songs:#?}");
    let song = &songs[0];
    assert_eq!(song["name"], "lullaby");
    assert_eq!(song["license"], json!({"name": "CC BY-NC-SA 3.0", "url": "https://creativecommons.org/licenses/by-nc-sa/3.0/"}));
    assert_eq!(song["link"], "https://archive.org/details/badpanda018");
    assert_eq!(song["credit"], "“lullaby” by Riding Alone for Thousands of Miles, CC BY-NC-SA 3.0, from the Internet Archive");
    assert!(song["duration"].as_u64().unwrap() > 60);
    assert!(songs.iter().any(|song| song["id"].as_str().unwrap().ends_with(".flac")), "the best format");

    let id = song["id"].as_str().unwrap().replace(':', "%3A").replace('/', "%2F");
    let stream = plugin.json(&format!("stream/song/{id}.json")).await;
    let url = stream["streams"][0]["url"].as_str().unwrap();
    let quality = json!({"codec": "mp3", "lossless": false, "bitrate": 320, "bytes": 20368851});
    assert_eq!((&stream["streams"][0]["quality"], &song["quality"]), (&quality, &quality));
    let flac = songs.iter().find(|song| song["id"].as_str().unwrap().ends_with(".flac")).unwrap();
    assert_eq!(flac["quality"], json!({"codec": "flac", "lossless": true, "bitrate": 663, "bytes": 36505915}));
    assert_eq!(url, format!("{}/7/items/badpanda018/01RidingAloneForThousandsOfMiles-Lullaby.mp3", plugin.sources[0]), "where the redirect leads");
    assert_eq!(plugin.ask("stream/song/ia%3Abadpanda018%2Fbadpanda018_meta.xml.json").await.status(), 404);
}

#[tokio::test]
async fn folders_of_musopen_are_works() {
    let plugin = Plugin::new(true, false, false).await;
    let album = plugin.json("meta/album/ia%3AMusopenCollectionAsFlac%2FGreig_PeerGynt.json").await["meta"].clone();
    assert_eq!(album["name"], "Edvard Grieg: Peer Gynt Suite No. 1, Op. 46");
    assert_eq!(album["license"]["name"], "Public domain");
    let names: Vec<_> = album["songs"].as_array().unwrap().iter().map(|song| song["name"].as_str().unwrap()).collect();
    assert_eq!(names.len(), 4);
    assert_eq!(names[0], "Peer Gynt Suite No. 1, Op. 46: Morning");
}

#[tokio::test]
async fn nothing_comes_in_without_a_licence() {
    let plugin = Plugin::new(false, false, false).await;
    assert_eq!(plugin.ask("meta/album/ia%3Aelsewhere.json").await.status(), 404, "anybody can upload outside the known collections");
    assert_eq!(plugin.ask("stream/song/oa%3A1.json").await.status(), 404, "its licence forbids changes");
    let album = plugin.json("meta/album/oa%3A1238.json").await["meta"].clone();
    assert_eq!(album["songs"].as_array().unwrap().len(), 2, "one of the three has no licence");
    assert!(album["description"].as_str().unwrap().starts_with("2 of its 3 songs are here."));
    let stream = plugin.json("stream/song/oa%3A2.json").await;
    assert!(stream["streams"][0]["url"].as_str().unwrap().starts_with(&format!("{}/api/v2/listen/", plugin.sources[1])));
    assert_eq!(stream["streams"][0]["quality"], json!({"codec": "mp3", "lossless": false, "bitrate": 128, "bytes": 4815206}));
    let query = plugin.archive.asked.lock().unwrap().join(" ");
    assert!(!query.contains("advancedsearch"));
    let found = plugin.names("catalog/album/find/search=love.json").await;
    assert!(found.contains(&"Brick City Love Song".into()) && !found.iter().any(|name| name.contains("Wakka")), "{found:?}");
}

#[tokio::test]
async fn a_file_with_another_licence_than_its_album_stays_out() {
    let plugin = Plugin::new(false, false, false).await;
    let album = plugin.json("meta/album/ia%3Amixed.json").await["meta"].clone();
    let names: Vec<_> = album["songs"].as_array().unwrap().iter().map(|song| song["name"].as_str().unwrap()).collect();
    assert_eq!(names.len(), 2, "{names:?}");
    assert!(!names.contains(&"lullaby"));
    assert!(album["description"].as_str().unwrap().starts_with("2 of its 3 songs are here."));
    assert_eq!(plugin.ask("stream/song/ia%3Amixed%2F01RidingAloneForThousandsOfMiles-Lullaby.mp3.json").await.status(), 404);
    assert_eq!(plugin.ask("meta/album/ia%3Aother.json").await.status(), 404, "every file contradicts the item");
}

#[tokio::test]
async fn a_server_that_earns_money_gets_no_nc() {
    let plugin = Plugin::new(true, false, false).await;
    assert_eq!(plugin.ask("meta/album/ia%3Abadpanda018.json").await.status(), 404);
    assert!(plugin.names("catalog/album/find/search=love.json").await.is_empty());
    let asked = plugin.archive.asked.lock().unwrap().join(" ");
    assert!(asked.contains("advancedsearch") && !asked.contains("by-nc"), "{asked}");
}

#[tokio::test]
async fn one_source_is_enough() {
    let plugin = Plugin::new(false, true, false).await;
    let found = plugin.json("catalog/song/find/search=david%20mumford.json").await;
    let songs = found["metas"].as_array().unwrap();
    assert!(!songs.is_empty() && songs.iter().all(|song| song["id"].as_str().unwrap().starts_with("oa:")), "{songs:#?}");
    assert_eq!(songs[0]["license"]["name"], "CC BY 4.0");
    assert_eq!(songs[0]["link"], format!("https://open.audio/library/tracks/{}", songs[0]["id"].as_str().unwrap().trim_start_matches("oa:")));
    assert_eq!(plugin.ask(songs[0]["poster"].as_str().unwrap()).await.bytes().await.unwrap().len(), 99);
    let artist = plugin.json("meta/artist/David%20Mumford.json").await["meta"].clone();
    assert_eq!((&artist["name"], artist["albums"].as_array().unwrap().len()), (&json!("David Mumford"), 1));
    assert_eq!(plugin.ask("meta/album/ia%3Abadpanda018.json").await.status(), 502, "it may be there again tomorrow");
    let about = plugin.json("about").await;
    assert!(about["troubles"][0]["message"].as_str().unwrap().starts_with("The Internet Archive can’t be reached"), "{about}");

    let plugin = Plugin::new(false, false, true).await;
    assert_eq!(plugin.names("catalog/song/find/search=peer%20gynt%20morning.json").await, ["Peer Gynt Suite No. 1, Op. 46: Morning"]);

    let plugin = Plugin::new(false, true, true).await;
    for path in ["catalog/song/find/search=love.json", "catalog/album/classical.json", "meta/artist/David%20Mumford.json", "stream/song/oa%3A2.json"] {
        assert_eq!(plugin.ask(path).await.status(), 502, "{path}");
    }
}

#[tokio::test]
async fn nothing_found_is_no_error() {
    let plugin = Plugin::new(false, false, false).await;
    for path in ["catalog/song/find/search=nothingness.json", "catalog/song/find/search=%20.json", "catalog/album/bands/skip=30.json"] {
        assert!(plugin.names(path).await.is_empty(), "{path}");
    }
    assert_eq!(plugin.ask("meta/artist/Nothingness.json").await.status(), 404);
}

#[tokio::test]
async fn answers_are_asked_for_once() {
    let plugin = Plugin::new(false, false, false).await;
    let search = "catalog/song/find/search=lullaby.json";
    let first = plugin.json(search).await;
    assert_eq!(first["metas"][0]["name"], "lullaby");
    let asked = || plugin.archive.asked.lock().unwrap().iter().filter(|path| !path.contains("117853")).count();
    let before = asked();
    assert_eq!(plugin.json(search).await, first);
    assert_eq!(asked(), before);
}
