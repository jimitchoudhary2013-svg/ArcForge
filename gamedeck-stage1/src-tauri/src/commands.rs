//! Every entry point the frontend can call. These are the only way the UI
//! reaches the filesystem, the database or any process.

use crate::error::{AppError, AppResult};
use crate::launcher::{self, GroupStatus, SpawnRequest};
use crate::models::*;
use crate::queries;
use crate::state::{AppState, RunningEntry};
use crate::util::{now_unix, split_args};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager, State};

const POLL_INTERVAL: Duration = Duration::from_secs(2);
const PRE_LAUNCH_TIMEOUT: Duration = Duration::from_secs(20);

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

#[tauri::command]
pub async fn running_games(state: State<'_, AppState>) -> AppResult<Vec<RunningGame>> {
    let running = state.running.lock().await;
    Ok(running
        .iter()
        .map(|(game_id, entry)| RunningGame {
            game_id: *game_id,
            title: entry.title.clone(),
            session_id: entry.session_id,
            started_at: entry.started_at,
            exe_path: entry.exe_path.clone(),
            handed_off: entry.handed_off,
        })
        .collect())
}

#[tauri::command]
pub async fn launch_game(
    app: AppHandle,
    state: State<'_, AppState>,
    game_id: i64,
) -> AppResult<RunningGame> {
    let view = queries::get_game(&state.pool, game_id).await?;

    if state.running.lock().await.contains_key(&game_id) {
        return Err(AppError::AlreadyRunning {
            title: view.game.title.clone(),
        });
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

    let group = launcher::spawn(&request)?;
    let session_id = queries::start_session(&state.pool, game_id, &exe_path).await?;
    let started_at = now_unix();

    state.running.lock().await.insert(
        game_id,
        RunningEntry {
            session_id,
            started_at,
            title: view.game.title.clone(),
            exe_path: exe_path.clone(),
            handed_off: false,
            post_exit_cmd: view.game.post_exit_cmd.clone(),
            working_dir,
            group,
        },
    );

    let payload = RunningGame {
        game_id,
        title: view.game.title.clone(),
        session_id,
        started_at,
        exe_path,
        handed_off: false,
    };

    watch_until_exit(app.clone(), game_id);
    let _ = app.emit("game-launched", payload.clone());

    Ok(payload)
}

#[tauri::command]
pub async fn force_quit(
    app: AppHandle,
    state: State<'_, AppState>,
    game_id: i64,
) -> AppResult<()> {
    let entry = {
        let mut running = state.running.lock().await;
        match running.get_mut(&game_id) {
            Some(entry) => {
                entry.group.kill();
                running.remove(&game_id)
            }
            None => None,
        }
    };

    let Some(entry) = entry else {
        return Err(AppError::user("That game is not running."));
    };

    let duration =
        queries::finish_session(&state.pool, entry.session_id, None, "force_quit").await?;
    run_post_exit(entry.post_exit_cmd, entry.working_dir);

    let _ = app.emit(
        "game-exited",
        GameExited {
            game_id,
            session_id: entry.session_id,
            duration_s: duration,
            exit_code: None,
            ended_reason: "force_quit".to_string(),
        },
    );
    Ok(())
}

/// Polls one game's process group until the whole tree is gone, then closes the
/// session and tells the UI.
fn watch_until_exit(app: AppHandle, game_id: i64) {
    tauri::async_runtime::spawn(async move {
        loop {
            tokio::time::sleep(POLL_INTERVAL).await;

            let state = app.state::<AppState>();

            let status = {
                let mut running = state.running.lock().await;
                match running.get_mut(&game_id) {
                    // Force-quit already cleaned up; nothing left to watch.
                    None => return,
                    Some(entry) => entry.group.poll(),
                }
            };

            match status {
                GroupStatus::Running { handed_off } => {
                    let changed = {
                        let mut running = state.running.lock().await;
                        match running.get_mut(&game_id) {
                            None => return,
                            Some(entry) if entry.handed_off != handed_off => {
                                entry.handed_off = handed_off;
                                Some(RunningGame {
                                    game_id,
                                    title: entry.title.clone(),
                                    session_id: entry.session_id,
                                    started_at: entry.started_at,
                                    exe_path: entry.exe_path.clone(),
                                    handed_off,
                                })
                            }
                            Some(_) => None,
                        }
                    };
                    if let Some(payload) = changed {
                        let _ = app.emit("game-updated", payload);
                    }
                }
                GroupStatus::Exited { exit_code } => {
                    let entry = state.running.lock().await.remove(&game_id);
                    let Some(entry) = entry else { return };

                    let duration = queries::finish_session(
                        &state.pool,
                        entry.session_id,
                        exit_code,
                        "exited",
                    )
                    .await
                    .unwrap_or(0);

                    run_post_exit(entry.post_exit_cmd, entry.working_dir);

                    let _ = app.emit(
                        "game-exited",
                        GameExited {
                            game_id,
                            session_id: entry.session_id,
                            duration_s: duration,
                            exit_code,
                            ended_reason: "exited".to_string(),
                        },
                    );
                    return;
                }
            }
        }
    });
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
