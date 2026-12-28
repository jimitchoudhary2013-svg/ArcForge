//! Finding the games other launchers have installed, and starting them the way
//! those launchers expect.
//!
//! Every lookup only reads files and registry values the launcher itself wrote.
//! Nothing here signs in anywhere, and nothing is changed.

mod amazon;
mod battlenet;
mod database;
mod ea;
mod epic;
mod gog;
mod itch;
mod riot;
mod rockstar;
pub mod steam;
mod ubisoft;
mod vdf;
mod xbox;

pub use vdf::Block;

use crate::pc::Pc;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Store {
    Steam,
    Epic,
    Gog,
    Ea,
    Ubisoft,
    BattleNet,
    Riot,
    Rockstar,
    Xbox,
    Amazon,
    Itch,
}

impl Store {
    /// Steam comes first on purpose: games bought there but published by EA,
    /// Ubisoft or Rockstar are also listed by those launchers, and the first
    /// one to report a folder keeps it.
    pub const ALL: [Store; 11] = [
        Store::Steam,
        Store::Epic,
        Store::Gog,
        Store::Xbox,
        Store::Ea,
        Store::Ubisoft,
        Store::BattleNet,
        Store::Riot,
        Store::Rockstar,
        Store::Amazon,
        Store::Itch,
    ];

    /// The value of `games.source`. Never change these: they are in people's
    /// libraries.
    pub fn id(self) -> &'static str {
        match self {
            Store::Steam => "steam",
            Store::Epic => "epic",
            Store::Gog => "gog",
            Store::Ea => "ea",
            Store::Ubisoft => "ubisoft",
            Store::BattleNet => "battlenet",
            Store::Riot => "riot",
            Store::Rockstar => "rockstar",
            Store::Xbox => "xbox",
            Store::Amazon => "amazon",
            Store::Itch => "itch",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|store| store.id() == id)
    }

    pub fn name(self) -> &'static str {
        match self {
            Store::Steam => "Steam",
            Store::Epic => "Epic Games",
            Store::Gog => "GOG Galaxy",
            Store::Ea => "EA app",
            Store::Ubisoft => "Ubisoft Connect",
            Store::BattleNet => "Battle.net",
            Store::Riot => "Riot Client",
            Store::Rockstar => "Rockstar Games",
            Store::Xbox => "Xbox",
            Store::Amazon => "Amazon Games",
            Store::Itch => "itch",
        }
    }

    fn scan(self, pc: &Pc) -> Result<StoreScan, String> {
        match self {
            Store::Steam => steam::scan(pc),
            Store::Epic => epic::scan(pc),
            Store::Gog => gog::scan(pc),
            Store::Ea => ea::scan(pc),
            Store::Ubisoft => ubisoft::scan(pc),
            Store::BattleNet => battlenet::scan(pc),
            Store::Riot => riot::scan(pc),
            Store::Rockstar => rockstar::scan(pc),
            Store::Xbox => xbox::scan(pc),
            Store::Amazon => amazon::scan(pc),
            Store::Itch => itch::scan(pc),
        }
    }

    /// The launcher's own program, or `None` when it is not installed.
    pub fn launcher(self, pc: &Pc) -> Option<StartWith> {
        match self {
            Store::Steam => steam::launcher(pc),
            Store::Epic => epic::launcher(pc),
            Store::Gog => gog::launcher(pc),
            Store::Ea => ea::launcher(pc),
            Store::Ubisoft => ubisoft::launcher(pc),
            Store::BattleNet => battlenet::launcher(pc),
            Store::Riot => riot::launcher(pc),
            Store::Rockstar => rockstar::launcher(pc),
            Store::Xbox => xbox::launcher(pc),
            Store::Amazon => amazon::launcher(pc),
            Store::Itch => itch::launcher(pc),
        }
    }

    /// How a game of this store is started. Looked up fresh every time, so a
    /// launcher that moved or updated keeps working.
    pub fn start(self, pc: &Pc, app_id: &str, folder: &Path) -> Option<StartWith> {
        match self {
            Store::Steam => steam::start(app_id),
            Store::Epic => epic::start(pc, app_id),
            Store::Ubisoft => ubisoft::start(app_id),
            Store::BattleNet => battlenet::start(pc, app_id),
            Store::Riot => riot::start(pc, app_id),
            Store::Rockstar => rockstar::start(pc, folder),
            Store::Xbox => xbox::start(app_id),
            Store::Amazon => amazon::start(app_id),
            // No copy protection of their own (GOG, itch), or the game's file
            // opens the launcher by itself (EA).
            Store::Gog | Store::Ea | Store::Itch => Some(StartWith::OwnFile),
        }
    }
}

/// What to run to start something.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StartWith {
    /// The game's own file.
    OwnFile,
    /// A link Windows passes on to the launcher (`steam://…`), or a packaged
    /// app (`shell:AppsFolder\…`).
    Link(String),
    Program {
        exe: PathBuf,
        args: Vec<String>,
        /// The launcher only listens to `args` once it is open, so open it
        /// first if it is not running.
        open_first: bool,
    },
}

impl StartWith {
    fn program(exe: PathBuf) -> Self {
        StartWith::Program {
            exe,
            args: Vec::new(),
            open_first: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Picture {
    File(PathBuf),
    Web(String),
}

/// An installed game, as its launcher describes it.
#[derive(Debug, Clone, Default)]
pub struct FoundGame {
    pub app_id: String,
    pub title: String,
    pub folder: PathBuf,
    pub size: Option<i64>,
    /// The game's own file, if the launcher says which one it is.
    pub exe: Option<PathBuf>,
    pub args: String,
    pub working_dir: Option<PathBuf>,
    pub cover: Vec<Picture>,
    pub hero: Vec<Picture>,
    /// Unix time, when the launcher keeps track of it.
    pub last_played: Option<i64>,
}

#[derive(Debug, Default)]
pub struct StoreScan {
    pub games: Vec<FoundGame>,
    /// Games the launcher lists that could not be read, for example because
    /// the file describing them is damaged.
    pub unreadable: usize,
}

/// Everything a store has installed. An error is a sentence for the user.
pub fn scan(store: Store, pc: &Pc) -> Result<StoreScan, String> {
    let mut found = store.scan(pc)?;
    for game in &mut found.games {
        game.title = clean_title(&game.title);
    }
    found
        .games
        .retain(|game| !game.title.is_empty() && !game.app_id.is_empty());
    Ok(found)
}

/// Launchers decorate names with ™ and ®.
fn clean_title(raw: &str) -> String {
    raw.replace(['\u{2122}', '\u{ae}', '\u{a9}', '\u{2120}'], "")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Ids end up in links and command lines, so anything unexpected is refused.
fn is_plain_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.'))
}

fn is_number(id: &str) -> bool {
    !id.is_empty() && id.len() <= 20 && id.chars().all(|ch| ch.is_ascii_digit())
}

/// The last part of a folder's path, which is usually the game's name.
fn folder_name(folder: &Path) -> String {
    folder
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Immediate subfolders. An unreadable folder simply has none.
fn subfolders(folder: &Path) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect();
    found.sort();
    found
}

/// A text field of a JSON object, or "" when it is missing or something else.
fn json_text<'a>(value: &'a serde_json::Value, key: &str) -> &'a str {
    value.get(key).and_then(|v| v.as_str()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_store_can_be_found_by_its_id() {
        for store in Store::ALL {
            assert_eq!(Store::from_id(store.id()), Some(store));
        }
        assert_eq!(Store::from_id("manual"), None);
    }

    #[test]
    fn titles_lose_their_decorations() {
        assert_eq!(
            clean_title("  Tom Clancy\u{2019}s Rainbow Six\u{ae}   Siege "),
            "Tom Clancy\u{2019}s Rainbow Six Siege"
        );
        assert_eq!(clean_title("STAR WARS\u{2122} Jedi"), "STAR WARS Jedi");
    }

    #[test]
    fn ids_that_could_smuggle_something_into_a_command_are_refused() {
        assert!(is_plain_id("9773aa1aa54f4f7b80e44bef04986cea"));
        assert!(is_plain_id("amzn1.adg.product.0b2c-4f"));
        for bad in ["", "a b", "a\"b", "x&calc", "a/../b", "%3A", "é"] {
            assert!(!is_plain_id(bad), "{bad:?} should be refused");
        }
        assert!(is_number("730"));
        assert!(!is_number("730/../"));
    }

    /// A PC with nothing installed must simply come back empty.
    #[test]
    fn a_pc_without_launchers_reports_nothing() {
        let fake = crate::pc::fake::FakePc::new();
        let pc = fake.pc();
        for store in Store::ALL {
            assert_eq!(store.launcher(&pc), None, "{}", store.name());
            assert!(
                scan(store, &pc).unwrap().games.is_empty(),
                "{}",
                store.name()
            );
        }
    }
}
