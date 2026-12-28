//! What the stores offer, for Discover. Everything here is public information
//! the stores show to anyone: no account, no key, nothing about the user. None
//! of these addresses is a documented, promised interface, so every field is
//! optional and a store that changes its mind costs one shelf, not the page.

mod epic;
mod fetch;
mod gog;
mod html;
pub mod steam;

use serde::Serialize;
use std::path::Path;

pub use fetch::Shop;

/// One game on a shelf.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    /// "steam", "epic" or "gog".
    pub store: &'static str,
    pub id: String,
    pub title: String,
    /// Wide artwork, best first. The window tries them in turn.
    pub wide: Vec<String>,
    pub tall: Vec<String>,
    /// `None` when the store did not say, which is not the same as free.
    pub price: Option<Price>,
    pub free: bool,
    pub about: Option<String>,
    /// When an offer starts and ends, as the store wrote it (ISO 8601).
    pub starts_at: Option<String>,
    pub ends_at: Option<String>,
    /// The game's page in its own store.
    pub url: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Price {
    /// In hundredths of the currency, the way Steam counts.
    pub cents: i64,
    pub was_cents: i64,
    pub percent_off: i64,
    pub currency: String,
}

#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Shelf {
    pub items: Vec<Item>,
    /// There is another page after this one.
    pub more: bool,
    /// The store could not be reached: this is what it said last time.
    pub old: bool,
}

/// A game's own page.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Page {
    pub id: String,
    pub title: String,
    pub about: String,
    pub header: Option<String>,
    pub background: Option<String>,
    pub screenshots: Vec<Screenshot>,
    pub genres: Vec<String>,
    pub features: Vec<String>,
    pub developers: Vec<String>,
    pub publishers: Vec<String>,
    pub released: Option<String>,
    pub coming_soon: bool,
    pub free: bool,
    pub price: Option<Price>,
    pub runs_on_windows: bool,
    pub minimum: Vec<Need>,
    pub recommended: Vec<Need>,
    /// What a demo or DLC belongs to, or "game".
    pub kind: String,
    pub url: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Screenshot {
    pub small: String,
    pub large: String,
}

/// One line of the system requirements: ("Memory", "8 GB RAM").
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Need {
    pub what: String,
    pub value: String,
}

/// The parts of this PC that can be compared with a store's requirements.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ThisPc {
    pub memory_gb: Option<f64>,
    /// Free space where Steam would put it, when Steam is here.
    pub free_gb: Option<f64>,
    pub drive: Option<String>,
    pub processor: Option<String>,
}

/// Which shelf the window asks for.
#[derive(Debug, Clone, serde::Deserialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum Ask {
    Trending,
    New,
    Sale,
    Free,
    Demos,
    EpicFree,
    GogFree,
    Tag { id: u32, free: bool },
    Search { words: String },
}

pub async fn shelf(shop: &Shop, ask: &Ask, page: u32) -> Result<Shelf, String> {
    match ask {
        Ask::EpicFree => epic::giveaways(shop).await,
        Ask::GogFree => gog::free(shop, page).await,
        Ask::Sale => steam::sale(shop).await,
        ask => steam::search(shop, ask, page).await,
    }
}

/// Only the stores' own pages are ever opened from here.
pub fn is_store_page(url: &str) -> bool {
    const HOSTS: &[&str] = &[
        "store.steampowered.com",
        "store.epicgames.com",
        "www.gog.com",
    ];
    url.strip_prefix("https://").is_some_and(|rest| {
        let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
        HOSTS.contains(&host)
            && !url.contains(|ch: char| ch.is_whitespace() || ch.is_control() || ch == '"')
    })
}

pub fn this_pc(steam: Option<&Path>) -> ThisPc {
    use sysinfo::{CpuRefreshKind, MemoryRefreshKind, RefreshKind, System};
    let system = System::new_with_specifics(
        RefreshKind::nothing()
            .with_memory(MemoryRefreshKind::nothing().with_ram())
            .with_cpu(CpuRefreshKind::nothing()),
    )
    .ok();
    const GB: f64 = 1024.0 * 1024.0 * 1024.0;
    ThisPc {
        memory_gb: system
            .as_ref()
            .map(|system| system.total_memory() as f64 / GB)
            .filter(|gb| *gb > 0.0),
        free_gb: steam.and_then(free_bytes).map(|bytes| bytes as f64 / GB),
        drive: steam.and_then(|path| {
            let text = path.display().to_string();
            let drive = text.get(..2)?;
            drive.ends_with(':').then(|| drive.to_string())
        }),
        processor: system
            .as_ref()
            .and_then(|system| Some(system.cpus().first()?.brand().trim().to_string()))
            .filter(|name| !name.is_empty()),
    }
}

#[cfg(windows)]
fn free_bytes(folder: &Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    let wide: Vec<u16> = folder.as_os_str().encode_wide().chain([0]).collect();
    let mut free = 0u64;
    // SAFETY: `wide` ends in a zero and `free` outlives the call.
    let worked = unsafe {
        windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(
            wide.as_ptr(),
            &mut free,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    (worked != 0).then_some(free)
}

#[cfg(not(windows))]
fn free_bytes(_folder: &Path) -> Option<u64> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_stores_own_pages_can_be_opened() {
        assert!(is_store_page("https://store.steampowered.com/app/620/"));
        assert!(is_store_page("https://store.epicgames.com/p/fathom"));
        assert!(is_store_page("https://www.gog.com/en/game/orchard"));
        for bad in [
            "http://store.steampowered.com/app/620/",
            "https://store.steampowered.com.evil.example/app/620/",
            "https://evil.example/https://www.gog.com/",
            "https://user@www.gog.com/",
            "https://www.gog.com/a b",
            "file:///C:/Windows/System32/calc.exe",
            "steam://install/620",
        ] {
            assert!(!is_store_page(bad), "{bad}");
        }
    }
}
