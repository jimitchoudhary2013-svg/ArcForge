use crate::launcher::ProcessGroup;
use sqlx::SqlitePool;
use std::collections::HashMap;
use std::path::PathBuf;
use tokio::sync::Mutex;

/// One currently-running game.
pub struct RunningEntry {
    pub session_id: i64,
    pub started_at: i64,
    pub title: String,
    pub exe_path: String,
    pub handed_off: bool,
    pub post_exit_cmd: Option<String>,
    pub working_dir: PathBuf,
    pub group: Box<dyn ProcessGroup>,
}

pub struct AppState {
    pub pool: SqlitePool,
    /// Keyed by game id, so a game cannot be launched twice.
    pub running: Mutex<HashMap<i64, RunningEntry>>,
    /// Where cover art and hero images get written in stage 3.
    #[allow(dead_code)]
    pub app_data_dir: PathBuf,
}

impl AppState {
    pub fn new(pool: SqlitePool, app_data_dir: PathBuf) -> Self {
        Self {
            pool,
            running: Mutex::new(HashMap::new()),
            app_data_dir,
        }
    }
}
