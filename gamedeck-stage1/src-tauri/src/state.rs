use crate::launcher::LaunchedGame;
use crate::library::{Progress, Report};
use sqlx::SqlitePool;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::time::Instant;
use tokio::sync::Mutex;

/// One currently-running game.
pub struct RunningEntry {
    pub session_id: i64,
    pub started_at: i64,
    pub title: String,
    pub exe_path: String,
    /// Nothing is running right now, but the session is still open in case a
    /// launcher is about to start the real game. The UI offers Play again.
    pub waiting: bool,
    /// Its launcher was asked for it a moment ago and has not started it yet.
    pub starting: bool,
    pub post_exit_cmd: Option<String>,
    pub working_dir: PathBuf,
    pub game: LaunchedGame,
}

pub struct AppState {
    pub pool: SqlitePool,
    /// Keyed by game id, so a game cannot be launched twice.
    pub running: Mutex<HashMap<i64, RunningEntry>>,
    /// Games between "Play" and appearing in `running`, so a double click
    /// cannot start two copies.
    pub launching: std::sync::Mutex<HashSet<i64>>,
    /// The user has been asked what to do about closing mid-game. A second
    /// close always goes through, so the window can never get stuck open.
    pub close_asked: AtomicBool,
    /// Quit on our own once nothing is running.
    pub quit_when_idle: AtomicBool,
    /// Closing the window leaves Galideck in the notification area.
    pub close_to_tray: AtomicBool,
    pub app_data_dir: PathBuf,
    pub scan: ScanState,
    /// Held while Sunshine's list is being changed.
    pub sunshine: Mutex<()>,
    pub sunshine_note: std::sync::Mutex<crate::streaming::Note>,
    /// Discover's connection to the stores.
    pub shop: crate::shop::Shop,
    /// Held while the list of asked-for installs is being changed.
    pub installs: Mutex<()>,
    pub account: crate::account::Account,
}

/// The search for games that runs in the background.
#[derive(Default)]
pub struct ScanState {
    /// Held for the whole search, so there is never more than one.
    pub busy: Mutex<()>,
    pub stop: AtomicBool,
    pub progress: std::sync::Mutex<Progress>,
    pub last: std::sync::Mutex<Option<(Instant, Report)>>,
    /// Looked for once and not found. Not worth trying again until restart.
    pub no_programs: std::sync::Mutex<HashSet<i64>>,
    pub no_picture: std::sync::Mutex<HashSet<String>>,
    pub no_icon: std::sync::Mutex<HashSet<i64>>,
}

impl AppState {
    pub fn new(pool: SqlitePool, app_data_dir: PathBuf, close_to_tray: bool) -> Self {
        Self {
            shop: crate::shop::Shop::new(&app_data_dir),
            installs: Mutex::new(()),
            account: crate::account::Account::new(&app_data_dir),
            pool,
            running: Mutex::new(HashMap::new()),
            launching: std::sync::Mutex::new(HashSet::new()),
            close_asked: AtomicBool::new(false),
            quit_when_idle: AtomicBool::new(false),
            close_to_tray: AtomicBool::new(close_to_tray),
            app_data_dir,
            scan: ScanState::default(),
            sunshine: Mutex::new(()),
            sunshine_note: std::sync::Mutex::default(),
        }
    }

    /// Would quitting now stop counting a game? The list is only ever busy
    /// while a game is being checked, so a busy list means yes.
    pub fn is_playing(&self) -> bool {
        self.running
            .try_lock()
            .map_or(true, |running| running.values().any(|game| !game.waiting))
    }
}
