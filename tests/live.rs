//! Asks the real sources, a few times. Run it by hand: `cargo test --test live -- --ignored --nocapture`

use free_music::{catalog::Catalog, entry::Kind, server::Troubles, shelves::SHELVES};

#[tokio::test]
#[ignore = "needs the internet"]
async fn the_real_sources_still_answer() {
    let catalog = Catalog::new(false, Troubles::default(), None);
    for shelf in &SHELVES {
        let entries = catalog.shelf(shelf.kind, shelf.id).await.unwrap();
        println!("{}: {}", shelf.name, entries.iter().map(|entry| format!("{} ({})", entry.name, entry.artist)).collect::<Vec<_>>().join(", "));
        assert!(entries.len() >= 10, "{} has only {}", shelf.name, entries.len());
        assert!(shelf.kind == Kind::Artist || entries.iter().all(|entry| entry.licence.is_some() && entry.link.is_some()));
    }
    for (query, artist) in [("brad sucks in your face", "Brad Sucks"), ("peer gynt morning", "Czech National Symphony Orchestra"), ("jahzzar talk to me", "Jahzzar")] {
        let songs = catalog.search(Kind::Song, query, 0).await.unwrap();
        let song = songs.iter().find(|song| song.artist == artist).unwrap_or_else(|| panic!("{query}: {songs:?}"));
        let (url, quality) = catalog.stream(&song.id).await.unwrap();
        assert!(url.starts_with("https://") && quality.is_some());
        let start = reqwest::Client::new().get(&url).header("range", "bytes=0-999").send().await.unwrap();
        println!("{query}: {quality:?} {} {}", start.status(), start.headers()["content-type"].to_str().unwrap());
        assert!(start.status().is_success() && start.headers()["content-type"].to_str().unwrap().contains("audio"));
    }
}
