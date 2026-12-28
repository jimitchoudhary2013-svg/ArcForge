use crate::launcher::LaunchedGame;
use sqlx::SqlitePool;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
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
    /// Where cover art and hero images get written in stage 3.
    #[allow(dead_code)]
    pub app_data_dir: PathBuf,
}

impl AppState {
    pub fn new(pool: SqlitePool, app_data_dir: PathBuf) -> Self {
        Self {
            pool,
            running: Mutex::new(HashMap::new()),
            launching: std::sync::Mutex::new(HashSet::new()),
            close_asked: AtomicBool::new(false),
            quit_when_idle: AtomicBool::new(false),
            app_data_dir,
        }
    }
}
