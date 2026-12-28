//! Every entry point the frontend can call. These are the only way the UI
//! reaches the filesystem, the database or any process.

use crate::error::{AppError, AppResult};
use crate::launcher::{self, GameStatus, SpawnRequest};
use crate::models::*;
use crate::queries;
use crate::state::{AppState, RunningEntry};
use crate::util::{now_unix, split_args};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::Ordering;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager, State};

const POLL_INTERVAL: Duration = Duration::from_secs(2);
const PRE_LAUNCH_TIMEOUT: Duration = Duration::from_secs(20);
/// How much playtime can be lost if the PC dies.
const SAVE_EVERY_S: i64 = 30;
const KILL_CHECKS: u32 = 20;
const KILL_CHECK_INTERVAL: Duration = Duration::from_millis(250);

// ------------------------------------------------------------- library

#[tauri::command]
pub async fn list_games(
    state: State<'_, AppState>,
    include_hidden: bool,
) -> AppResult<Vec<GameView>> {
    queries::list_games(&state.pool, include_hidden).await
}

#[tauri::command]
pub async fn get_game(state: State<'_, AppState>, game_id: i64) -> AppResult<GameView> {
    queries::get_game(&state.pool, game_id).await
}

#[tauri::command]
pub async fn add_game(state: State<'_, AppState>, game: NewGame) -> AppResult<GameView> {
    let id = queries::insert_manual_game(&state.pool, game).await?;
    queries::get_game(&state.pool, id).await
}

#[tauri::command]
pub async fn update_game(
    state: State<'_, AppState>,
    game_id: i64,
    patch: GameUpdate,
) -> AppResult<GameView> {
    queries::update_game(&state.pool, game_id, patch).await?;
    queries::get_game(&state.pool, game_id).await
}

/// Points a game at a different file, for when it was moved or reinstalled.
#[tauri::command]
pub async fn set_executable(
    state: State<'_, AppState>,
    game_id: i64,
    exe_path: String,
) -> AppResult<GameView> {
    queries::set_executable(&state.pool, game_id, &exe_path).await?;
    queries::get_game(&state.pool, game_id).await
}

#[tauri::command]
pub async fn delete_game(state: State<'_, AppState>, game_id: i64) -> AppResult<()> {
    // Refuse rather than orphan a watcher that is still tracking this game.
    if state.running.lock().await.contains_key(&game_id) {
        return Err(AppError::user(
            "Stop the game before removing it from the library.",
        ));
    }
    queries::delete_game(&state.pool, game_id).await
}

#[tauri::command]
pub async fn list_tags(state: State<'_, AppState>) -> AppResult<Vec<String>> {
    queries::all_tags(&state.pool).await
}

// ------------------------------------------------------------- settings

#[tauri::command]
pub async fn get_settings(state: State<'_, AppState>) -> AppResult<HashMap<String, String>> {
    queries::all_settings(&state.pool).await
}

#[tauri::command]
pub async fn set_setting(state: State<'_, AppState>, key: String, value: String) -> AppResult<()> {
    queries::set_setting(&state.pool, &key, &value).await
}

#[tauri::command]
pub async fn list_scan_folders(state: State<'_, AppState>) -> AppResult<Vec<ScanFolder>> {
    queries::list_scan_folders(&state.pool).await
}

#[tauri::command]
pub async fn add_scan_folder(
    state: State<'_, AppState>,
    path: String,
    max_depth: Option<i64>,
) -> AppResult<Vec<ScanFolder>> {
    queries::add_scan_folder(&state.pool, &path, max_depth.unwrap_or(4)).await?;
    queries::list_scan_folders(&state.pool).await
}

#[tauri::command]
pub async fn remove_scan_folder(
    state: State<'_, AppState>,
    folder_id: i64,
) -> AppResult<Vec<ScanFolder>> {
    queries::remove_scan_folder(&state.pool, folder_id).await?;
    queries::list_scan_folders(&state.pool).await
}

// ------------------------------------------------------------- launching

impl RunningEntry {
    fn describe(&self, game_id: i64) -> RunningGame {
        RunningGame {
            game_id,
            title: self.title.clone(),
            session_id: self.session_id,
            started_at: self.started_at,
            exe_path: self.exe_path.clone(),
            waiting: self.waiting,
        }
    }
}

#[tauri::command]
pub async fn running_games(state: State<'_, AppState>) -> AppResult<Vec<RunningGame>> {
    let running = state.running.lock().await;
    Ok(running
        .iter()
        .map(|(game_id, entry)| entry.describe(*game_id))
        .collect())
}

#[tauri::command]
pub async fn launch_game(
    app: AppHandle,
    state: State<'_, AppState>,
    game_id: i64,
) -> AppResult<RunningGame> {
    let view = queries::get_game(&state.pool, game_id).await?;

    let Some(_slot) = LaunchSlot::claim(&state.launching, game_id) else {
        return Err(AppError::user(format!(
            "{} is already starting.",
            view.game.title
        )));
    };
    // Pressing Play again after a crash at startup should just work, even while
    // the previous session is still waiting to see whether the game comes back.
    let previous = {
        let mut running = state.running.lock().await;
        let alive = running.get_mut(&game_id).map(|entry| entry.game.is_alive());
        match alive {
            Some(true) => {
                return Err(AppError::AlreadyRunning {
                    title: view.game.title.clone(),
                });
            }
            Some(false) => running.remove(&game_id),
            None => None,
        }
    };
    if let Some(entry) = previous {
        end_session(&app, &state, game_id, entry, None, "exited").await;
    }

    let exe_path = view.primary_exe_path.clone().ok_or_else(|| {
        AppError::user(format!(
            "{} has no executable set. Open its details and choose one.",
            view.game.title
        ))
    })?;

    // Only ever launch what the library points at, never a raw scanned path.
    if !Path::new(&exe_path).is_file() {
        return Err(AppError::MissingExe {
            title: view.game.title.clone(),
            path: exe_path,
        });
    }

    let working_dir = resolve_working_dir(&view, &exe_path);
    let install_dir = view
        .game
        .install_path
        .clone()
        .map(PathBuf::from)
        .or_else(|| Path::new(&exe_path).parent().map(|p| p.to_path_buf()));

    if let Some(cmd) = view.game.pre_launch_cmd.as_deref() {
        run_pre_launch(cmd, &working_dir).await?;
    }

    let request = SpawnRequest {
        exe: PathBuf::from(&exe_path),
        args: split_args(&view.game.launch_args),
        working_dir: working_dir.clone(),
        elevated: view.game.run_as_admin,
        install_dir,
    };

    // The administrator prompt blocks until it is answered.
    let mut game = tokio::task::block_in_place(|| launcher::launch(&request))?;

    let session_id = match queries::start_session(&state.pool, game_id, &exe_path).await {
        Ok(id) => id,
        Err(err) => {
            // Never leave a game running that GameDeck is not following.
            let _ = tokio::task::block_in_place(|| game.kill());
            return Err(err);
        }
    };
    let started_at = now_unix();

    state.running.lock().await.insert(
        game_id,
        RunningEntry {
            session_id,
            started_at,
            title: view.game.title.clone(),
            exe_path: exe_path.clone(),
            waiting: false,
            post_exit_cmd: view.game.post_exit_cmd.clone(),
            working_dir,
            game,
        },
    );

    let payload = RunningGame {
        game_id,
        title: view.game.title.clone(),
        session_id,
        started_at,
        exe_path,
        waiting: false,
    };

    watch_until_exit(app.clone(), game_id, session_id);
    let _ = app.emit("game-launched", payload.clone());

    Ok(payload)
}

/// Marks a game as "being launched" until dropped.
struct LaunchSlot<'a> {
    launching: &'a std::sync::Mutex<HashSet<i64>>,
    game_id: i64,
}

impl<'a> LaunchSlot<'a> {
    fn claim(launching: &'a std::sync::Mutex<HashSet<i64>>, game_id: i64) -> Option<Self> {
        let mut active = launching.lock().unwrap_or_else(|e| e.into_inner());
        active
            .insert(game_id)
            .then_some(Self { launching, game_id })
    }
}

impl Drop for LaunchSlot<'_> {
    fn drop(&mut self) {
        self.launching
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&self.game_id);
    }
}

#[tauri::command]
pub async fn force_quit(app: AppHandle, state: State<'_, AppState>, game_id: i64) -> AppResult<()> {
    let title = {
        let mut running = state.running.lock().await;
        let Some(entry) = running.get_mut(&game_id) else {
            return Err(AppError::user("That game is not running."));
        };
        tokio::task::block_in_place(|| entry.game.kill())?;
        entry.title.clone()
    };

    // Only report it stopped once it really has.
    for _ in 0..KILL_CHECKS {
        {
            let mut running = state.running.lock().await;
            let Some(entry) = running.get_mut(&game_id) else {
                return Ok(());
            };
            if !entry.game.is_alive() {
                if let Some(entry) = running.remove(&game_id) {
                    drop(running);
                    end_session(&app, &state, game_id, entry, None, "force_quit").await;
                }
                return Ok(());
            }
        }
        tokio::time::sleep(KILL_CHECK_INTERVAL).await;
    }
    Err(AppError::user(format!(
        "{title} has not closed yet. Try again, or end it from Task Manager."
    )))
}

/// Follows one game until every process it owns is gone, then closes the
/// session and tells the UI.
fn watch_until_exit(app: AppHandle, game_id: i64, session_id: i64) {
    tauri::async_runtime::spawn(async move {
        let mut last_saved = 0;
        loop {
            tokio::time::sleep(POLL_INTERVAL).await;
            let state = app.state::<AppState>();

            let mut running = state.running.lock().await;
            // Force quit or a new launch has already closed this session.
            let Some(entry) = running
                .get_mut(&game_id)
                .filter(|entry| entry.session_id == session_id)
            else {
                return;
            };

            match entry.game.poll() {
                status @ (GameStatus::Running { .. } | GameStatus::Waiting) => {
                    let waiting = status == GameStatus::Waiting;
                    let changed = entry.waiting != waiting;
                    entry.waiting = waiting;
                    let payload = changed.then(|| entry.describe(game_id));
                    let played = entry.game.played().as_secs() as i64;
                    drop(running);

                    if let Some(payload) = payload {
                        let _ = app.emit("game-updated", payload);
                    }
                    if played - last_saved >= SAVE_EVERY_S {
                        last_saved = played;
                        if let Err(err) =
                            queries::save_progress(&state.pool, session_id, played).await
                        {
                            eprintln!("could not save playtime so far: {err}");
                        }
                    }
                }
                GameStatus::Exited { exit_code } => {
                    let entry = running.remove(&game_id);
                    drop(running);
                    if let Some(entry) = entry {
                        end_session(&app, &state, game_id, entry, exit_code, "exited").await;
                    }
                    return;
                }
            }
        }
    });
}

async fn end_session(
    app: &AppHandle,
    state: &AppState,
    game_id: i64,
    entry: RunningEntry,
    exit_code: Option<i64>,
    reason: &str,
) {
    let duration_s = entry.game.played().as_secs() as i64;
    let ended_at = now_unix() - entry.game.idle().as_secs() as i64;
    if let Err(err) = queries::finish_session(
        &state.pool,
        entry.session_id,
        ended_at,
        duration_s,
        exit_code,
        reason,
    )
    .await
    {
        // The progress saved while playing is recovered on the next start.
        eprintln!("could not close the play session: {err}");
    }

    run_post_exit(entry.post_exit_cmd, entry.working_dir);

    let _ = app.emit(
        "game-exited",
        GameExited {
            game_id,
            session_id: entry.session_id,
            duration_s,
            exit_code,
            ended_reason: reason.to_string(),
        },
    );

    if state.quit_when_idle.load(Ordering::SeqCst) && state.running.lock().await.is_empty() {
        app.exit(0);
    }
}

// ------------------------------------------------------------- closing

/// "Keep counting": disappear, and quit once the last game ends.
#[tauri::command]
pub async fn close_when_games_end(
    window: tauri::WebviewWindow,
    state: State<'_, AppState>,
) -> AppResult<()> {
    if state.running.lock().await.is_empty() {
        window.app_handle().exit(0);
        return Ok(());
    }
    state.close_asked.store(false, Ordering::SeqCst);
    state.quit_when_idle.store(true, Ordering::SeqCst);
    window.hide()?;
    Ok(())
}

#[tauri::command]
pub async fn cancel_close(state: State<'_, AppState>) -> AppResult<()> {
    state.close_asked.store(false, Ordering::SeqCst);
    Ok(())
}

#[tauri::command]
pub async fn quit_now(app: AppHandle) -> AppResult<()> {
    app.exit(0);
    Ok(())
}

/// Last thing before the process ends: bank the time played so far.
pub async fn close_open_sessions(state: &AppState) {
    for (_, entry) in state.running.lock().await.drain() {
        let played = entry.game.played().as_secs() as i64;
        let _ = queries::finish_session(
            &state.pool,
            entry.session_id,
            now_unix(),
            played,
            None,
            "app_closed",
        )
        .await;
    }
}

fn resolve_working_dir(view: &GameView, exe_path: &str) -> PathBuf {
    view.game
        .working_dir
        .as_deref()
        .map(PathBuf::from)
        .filter(|p| p.is_dir())
        .or_else(|| Path::new(exe_path).parent().map(|p| p.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("."))
}

/// User-authored hook, run through the shell because that is what the setting
/// promises ("plain shell commands"). Only ever a value the user typed.
fn hook_command(cmd: &str, cwd: &Path) -> Command {
    #[cfg(windows)]
    let mut command = {
        let mut c = Command::new("cmd");
        c.args(["/C", cmd]);
        c
    };
    #[cfg(not(windows))]
    let mut command = {
        let mut c = Command::new("sh");
        c.args(["-c", cmd]);
        c
    };
    command.current_dir(cwd);
    command
}

async fn run_pre_launch(cmd: &str, cwd: &Path) -> AppResult<()> {
    let cmd = cmd.trim().to_string();
    if cmd.is_empty() {
        return Ok(());
    }
    let cwd = cwd.to_path_buf();

    let join = tokio::task::spawn_blocking(move || hook_command(&cmd, &cwd).status());

    match tokio::time::timeout(PRE_LAUNCH_TIMEOUT, join).await {
        Ok(Ok(Ok(_))) => Ok(()),
        Ok(Ok(Err(err))) => Err(AppError::user(format!(
            "The pre-launch command could not run: {err}"
        ))),
        Ok(Err(_)) => Err(AppError::user("The pre-launch command crashed.")),
        Err(_) => Err(AppError::user(
            "The pre-launch command took longer than 20 seconds, so the game was not started.",
        )),
    }
}

/// Fire and forget: nothing is waiting on the result once the game has stopped.
fn run_post_exit(cmd: Option<String>, cwd: PathBuf) {
    let Some(cmd) = cmd.map(|c| c.trim().to_string()).filter(|c| !c.is_empty()) else {
        return;
    };
    std::thread::spawn(move || {
        let _ = hook_command(&cmd, &cwd).status();
    });
}

// ------------------------------------------------------------- shell

#[tauri::command]
pub async fn open_install_folder(
    app: AppHandle,
    state: State<'_, AppState>,
    game_id: i64,
) -> AppResult<()> {
    use tauri_plugin_opener::OpenerExt;

    let view = queries::get_game(&state.pool, game_id).await?;
    let target = view
        .game
        .install_path
        .clone()
        .or_else(|| {
            view.primary_exe_path
                .as_deref()
                .and_then(|p| Path::new(p).parent().map(|d| d.display().to_string()))
        })
        .ok_or_else(|| AppError::user("This game has no folder on disk yet."))?;

    if !Path::new(&target).is_dir() {
        return Err(AppError::user(format!("{target} no longer exists.")));
    }

    app.opener()
        .open_path(target, None::<&str>)
        .map_err(|err| AppError::user(format!("The folder could not be opened: {err}")))
}
