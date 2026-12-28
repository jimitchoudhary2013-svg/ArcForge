//! Asks the stores, politely: few questions at a time, and never the same one
//! twice in an hour.

use serde_json::Value;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};
use tokio::sync::Semaphore;

const LARGEST_ANSWER: usize = 8 * 1024 * 1024;
/// Answers nobody asked for in this long are deleted.
const FORGET_AFTER: Duration = Duration::from_secs(14 * 24 * 3600);

pub const LISTS: Duration = Duration::from_secs(45 * 60);
pub const PAGES: Duration = Duration::from_secs(24 * 3600);

pub struct Shop {
    client: Option<reqwest::Client>,
    folder: PathBuf,
    /// Steam stops answering whoever asks too much at once.
    turns: Semaphore,
}

pub struct Answer {
    pub json: Value,
    pub old: bool,
}

impl Shop {
    pub fn new(app_data: &Path) -> Self {
        let folder = app_data.join("store");
        let _ = std::fs::create_dir_all(&folder);
        forget_old(&folder);
        Self {
            client: crate::art::web_client(),
            folder,
            turns: Semaphore::new(3),
        }
    }

    /// The store's answer, from the last time if that was recent, or if the
    /// store cannot be reached now.
    pub async fn ask(&self, store: &str, url: &str, fresh_for: Duration) -> Result<Answer, String> {
        #[cfg(debug_assertions)]
        if let Some(sample) = sample(url) {
            return sample.map(|json| Answer { json, old: false });
        }
        let kept = self.folder.join(file_name(url));
        let known = std::fs::read(&kept)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok());
        let age = std::fs::metadata(&kept)
            .and_then(|meta| meta.modified())
            .ok()
            .and_then(|when| SystemTime::now().duration_since(when).ok());
        if let (Some(json), Some(age)) = (&known, age) {
            if age < fresh_for {
                return Ok(Answer {
                    json: json.clone(),
                    old: false,
                });
            }
        }
        match self.download(store, url).await {
            Ok((bytes, json)) => {
                let _ = crate::art::write_whole(&kept, &bytes);
                Ok(Answer { json, old: false })
            }
            Err(problem) => known.map(|json| Answer { json, old: true }).ok_or(problem),
        }
    }

    async fn download(&self, store: &str, url: &str) -> Result<(Vec<u8>, Value), String> {
        let offline =
            || format!("{store} can't be reached. Check your internet connection and try again.");
        let _turn = self.turns.acquire().await.map_err(|_| offline())?;
        let client = self.client.as_ref().ok_or_else(offline)?;
        let mut response = client.get(url).send().await.map_err(|_| offline())?;
        let status = response.status();
        if status.as_u16() == 429 || status.as_u16() == 403 {
            return Err(format!(
                "{store} wants a short break from questions. Try again in a few minutes."
            ));
        }
        if !status.is_success() {
            return Err(format!(
                "{store} answered with an error ({}). Try again later.",
                status.as_u16()
            ));
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|_| offline())? {
            bytes.extend_from_slice(&chunk);
            if bytes.len() > LARGEST_ANSWER {
                return Err(format!("{store} sent more than expected."));
            }
        }
        let json = serde_json::from_slice(&bytes)
            .map_err(|_| format!("{store} answered in a way ARCFORGE doesn't understand."))?;
        Ok((bytes, json))
    }
}

fn file_name(url: &str) -> String {
    let hash: String = Sha256::digest(url.as_bytes())
        .iter()
        .take(16)
        .map(|byte| format!("{byte:02x}"))
        .collect();
    format!("{hash}.json")
}

fn forget_old(folder: &Path) {
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let old = entry
            .metadata()
            .and_then(|meta| meta.modified())
            .ok()
            .and_then(|when| when.elapsed().ok())
            .is_some_and(|age| age > FORGET_AFTER);
        if old {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// While developing without the internet, `ARCFORGE_STORE` can name a folder of
/// saved answers, listed in its `index.json`. Not part of the released app.
#[cfg(debug_assertions)]
fn sample(url: &str) -> Option<Result<Value, String>> {
    let folder = PathBuf::from(std::env::var_os("ARCFORGE_STORE")?);
    let read = |name: &str| -> Option<Value> {
        serde_json::from_slice(&std::fs::read(folder.join(name)).ok()?).ok()
    };
    let index = read("index.json")?;
    let name = index
        .as_object()?
        .iter()
        .find(|(part, _)| url.contains(part.as_str()))
        .and_then(|(_, name)| name.as_str().map(str::to_string));
    Some(name.and_then(|name| read(&name)).ok_or_else(|| {
        "The store can't be reached. Check your internet connection and try again.".to_string()
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pc::fake::FakePc;

    #[tokio::test]
    async fn an_unreachable_store_shows_what_it_said_last_time() {
        let fake = FakePc::new();
        let shop = Shop::new(&fake.root);
        // Nothing listens here, and plain names like this never resolve.
        let url = "https://store.invalid/list";
        let refused = shop.ask("Steam", url, LISTS).await;
        assert!(refused.is_err_and(|why| why.contains("Steam can't be reached")));

        std::fs::write(fake.root.join("store").join(file_name(url)), r#"{"a":1}"#).unwrap();
        let recent = shop.ask("Steam", url, LISTS).await.unwrap();
        assert!(!recent.old);
        let old = shop.ask("Steam", url, Duration::ZERO).await.unwrap();
        assert!(old.old);
        assert_eq!(old.json["a"], 1);
    }
}
