//! Keeps covers. Their sources are slow at times, and a page has many of them.

use crate::web::{Cache, Error, Result};
use std::{
    fs,
    future::Future,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

/// As many as several pages have.
const IN_MEMORY: usize = 60;
const ON_DISK: u64 = 100 << 20;
const FRESH: Duration = Duration::from_secs(7 * 24 * 3600);
/// Before each further try. Mint hangs up after 15 seconds, but the picture is then there the next time.
const AGAIN: [Duration; 2] = [Duration::from_millis(500), Duration::from_secs(3)];

type Picture = (String, Vec<u8>);

pub struct Covers {
    folder: Option<PathBuf>,
    memory: Cache<Arc<Picture>>,
}

impl Covers {
    pub fn new(cache: Option<PathBuf>) -> Self {
        Self { folder: cache.map(|cache| cache.join("covers")), memory: Cache::new(IN_MEMORY, FRESH) }
    }

    /// `name` is also that of a file.
    pub async fn get<F: Future<Output = Result<Picture>>>(&self, name: &str, ask: impl Fn() -> F) -> Result<Picture> {
        let file = self.folder.as_ref().map(|folder| folder.join(name)).filter(|_| name.len() < 200);
        let fetch = async {
            if let Some(picture) = file.as_ref().and_then(|file| fs::read(file).ok()) {
                if let Some(kind) = kind_of(&picture) {
                    return Ok(Arc::new((kind.to_owned(), picture)));
                }
            }
            let picture = patiently(ask).await?;
            if let Some(file) = file.filter(|_| kind_of(&picture.1).is_some()) {
                // Without it the cover is asked for again some day.
                let _ = keep(&file, &picture.1);
            }
            Ok(Arc::new(picture))
        };
        self.memory.get(name, fetch).await.map(|picture| (*picture).clone())
    }
}

async fn patiently<F: Future<Output = Result<Picture>>>(ask: impl Fn() -> F) -> Result<Picture> {
    for pause in AGAIN {
        match ask().await {
            Err(Error::Unreachable) => tokio::time::sleep(pause).await,
            answer => return answer,
        }
    }
    ask().await
}

/// The oldest make room.
fn keep(file: &Path, picture: &[u8]) -> std::io::Result<()> {
    let Some(folder) = file.parent() else { return Ok(()) };
    fs::create_dir_all(folder)?;
    let mut new = file.as_os_str().to_owned();
    new.push(".new");
    fs::write(&new, picture)?;
    fs::rename(&new, file)?;
    let mut all: Vec<_> = fs::read_dir(folder)?.flatten().filter_map(|entry| entry.metadata().ok().map(|about| (about.modified().ok(), about.len(), entry.path()))).collect();
    let mut sum: u64 = all.iter().map(|(_, size, _)| size).sum();
    all.sort();
    for (_, size, path) in all {
        if sum <= ON_DISK {
            break;
        }
        fs::remove_file(path)?;
        sum -= size;
    }
    Ok(())
}

/// By its first bytes.
fn kind_of(picture: &[u8]) -> Option<&'static str> {
    match picture {
        [0xff, 0xd8, 0xff, ..] => Some("image/jpeg"),
        [0x89, b'P', b'N', b'G', ..] => Some("image/png"),
        [b'G', b'I', b'F', b'8', ..] => Some("image/gif"),
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => Some("image/webp"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[tokio::test(start_paused = true)]
    async fn a_cover_that_fails_once_comes_and_stays() {
        let folder = std::env::temp_dir().join(format!("mint-free-covers-{}", std::process::id()));
        let picture = || ("image/jpeg".to_owned(), vec![0xff, 0xd8, 0xff, 7]);
        let asked = AtomicUsize::new(0);
        let works_from = |good: usize| {
            let at = asked.fetch_add(1, Ordering::Relaxed);
            async move { if at >= good { Ok(picture()) } else { Err(Error::Unreachable) } }
        };
        let covers = Covers::new(Some(folder.clone()));
        assert_eq!(covers.get("ia-one", || works_from(2)).await, Ok(picture()));
        assert_eq!(covers.get("ia-one", || works_from(99)).await, Ok(picture()));
        // Also after the program started again.
        let covers = Covers::new(Some(folder.clone()));
        assert_eq!(covers.get("ia-one", || works_from(99)).await, Ok(picture()));
        assert_eq!(asked.load(Ordering::Relaxed), 3);

        // A failure isn't kept, and one that isn't there is asked for once.
        assert_eq!(covers.get("ia-two", || works_from(99)).await, Err(Error::Unreachable));
        assert_eq!(covers.get("ia-two", || works_from(0)).await, Ok(picture()));
        let before = asked.load(Ordering::Relaxed);
        let gone = || {
            asked.fetch_add(1, Ordering::Relaxed);
            async { Err(Error::Missing) }
        };
        assert_eq!(covers.get("ia-three", gone).await, Err(Error::Missing));
        assert_eq!(asked.load(Ordering::Relaxed), before + 1);
        fs::remove_dir_all(folder).unwrap();
    }
}
