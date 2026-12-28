use serde::{Deserialize, Serialize};
use sqlx::FromRow;

/// A row of `games`, exactly as stored.
#[derive(Debug, Clone, Serialize, FromRow)]
#[serde(rename_all = "camelCase")]
pub struct Game {
    pub id: i64,
    pub title: String,
    pub sort_title: String,
    pub source: String,
    pub source_app_id: Option<String>,
    pub install_path: Option<String>,
    pub install_size: Option<i64>,
    pub primary_exe_id: Option<i64>,
    pub launch_args: String,
    pub working_dir: Option<String>,
    pub run_as_admin: bool,
    pub pre_launch_cmd: Option<String>,
    pub post_exit_cmd: Option<String>,
    pub cover_path: Option<String>,
    pub hero_path: Option<String>,
    pub hidden: bool,
    pub last_played_at: Option<i64>,
    pub launch_count: i64,
    pub added_at: i64,
    pub updated_at: i64,
}

/// One candidate executable for a game. The scanner keeps every candidate so the
/// detail panel can offer alternatives.
#[derive(Debug, Clone, Serialize, FromRow)]
#[serde(rename_all = "camelCase")]
pub struct GameExecutable {
    pub id: i64,
    pub game_id: i64,
    pub path: String,
    pub file_size: Option<i64>,
    pub rank_score: f64,
    pub rank_reason: String,
    pub detected_by: String,
}

/// Returned by the session-history view in stage 3.
#[allow(dead_code)]
#[derive(Debug, Clone, Serialize, FromRow)]
#[serde(rename_all = "camelCase")]
pub struct PlaySession {
    pub id: i64,
    pub game_id: i64,
    pub exe_path: String,
    pub started_at: i64,
    pub ended_at: Option<i64>,
    pub duration_s: Option<i64>,
    pub exit_code: Option<i64>,
    pub ended_reason: Option<String>,
}

/// What the frontend actually renders: a game plus everything hanging off it.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GameView {
    #[serde(flatten)]
    pub game: Game,
    pub executables: Vec<GameExecutable>,
    pub tags: Vec<String>,
    /// SUM of completed session durations, in seconds.
    pub playtime_s: i64,
    pub session_count: i64,
    pub primary_exe_path: Option<String>,
    /// False when the game was uninstalled or its drive is not mounted.
    pub exe_exists: bool,
    /// Can Play work? A game from a launcher needs its folder, any other game
    /// its file.
    pub ready: bool,
    /// The launcher that starts it, by name. `None`: GameDeck runs the file.
    pub starts_with: Option<String>,
    /// The user chose to skip that launcher and run the file.
    pub start_directly: bool,
    /// The icon Windows shows for it, for games without a cover.
    pub icon_path: Option<String>,
    /// Offered to Moonlight through Sunshine on this PC.
    pub in_sunshine: bool,
}

#[derive(Debug, Clone, Serialize, FromRow)]
#[serde(rename_all = "camelCase")]
pub struct ScanFolder {
    pub id: i64,
    pub path: String,
    pub max_depth: i64,
    pub enabled: bool,
    pub added_at: i64,
}

/// Payload for manually adding a game.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewGame {
    /// Blank or missing means "guess it from the path".
    pub title: Option<String>,
    pub exe_path: String,
    pub launch_args: Option<String>,
    pub working_dir: Option<String>,
    pub run_as_admin: Option<bool>,
    /// Defaults to "manual".
    pub source: Option<String>,
}

/// Partial update. A field left out is untouched; an empty string clears a
/// nullable text field.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameUpdate {
    pub title: Option<String>,
    pub launch_args: Option<String>,
    pub working_dir: Option<String>,
    pub run_as_admin: Option<bool>,
    pub pre_launch_cmd: Option<String>,
    pub post_exit_cmd: Option<String>,
    pub cover_path: Option<String>,
    pub hero_path: Option<String>,
    pub hidden: Option<bool>,
    pub primary_exe_id: Option<i64>,
    /// Replaces the whole tag set when present.
    pub tags: Option<Vec<String>>,
}

/// Emitted to the frontend while a game is running.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RunningGame {
    pub game_id: i64,
    pub title: String,
    pub session_id: i64,
    pub started_at: i64,
    pub exe_path: String,
    /// Nothing is running right now, but a launcher may be about to start the
    /// real game, so the session has not been closed yet.
    pub waiting: bool,
    /// Its launcher was asked for it a moment ago. The game is not there yet.
    pub starting: bool,
}

/// Emitted once a game stops.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GameExited {
    pub game_id: i64,
    pub session_id: i64,
    pub duration_s: i64,
    pub exit_code: Option<i64>,
    /// 'exited', 'force_quit' or 'never_started'.
    pub ended_reason: String,
}
