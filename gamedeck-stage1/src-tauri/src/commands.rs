//! Every entry point the frontend can call. These are the only way the UI
//! reaches the filesystem, the database or any process.

use crate::account;
use crate::art;
use crate::downloads::{self, Request};
use crate::error::{AppError, AppResult};
use crate::launcher::{self, Ask, AskRequest, GameStatus, LaunchError, LaunchedGame, SpawnRequest};
use crate::library::{self, blocking};
use crate::models::*;
use crate::pc::Pc;
use crate::queries::{self, imports, streaming as choices};
use crate::shop;
use crate::state::{AppState, RunningEntry};
use crate::stores::{steam, StartWith, Store};
use crate::streaming;
use crate::tray;
use crate::util::{now_unix, split_args};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::Ordering;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager, State};

pub const CLOSE_TO_TRAY: &str = "close_to_tray";
/// May Discover ask the stores what they have? On unless switched off.
const DISCOVER: &str = "discover_online";

const POLL_INTERVAL: Duration = Duration::from_secs(2);
const PRE_LAUNCH_TIMEOUT: Duration = Duration::from_secs(20);
/// How much playtime can be lost if the PC dies.
const SAVE_EVERY_S: i64 = 30;
const KILL_CHECKS: u32 = 20;
const KILL_CHECK_INTERVAL: Duration = Duration::from_millis(250);
/// Tells the window a session only ended to make room for the next one.
const STARTED_AGAIN: &str = "started_again";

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
    imports::remove_game(&state.pool, game_id).await?;
    // It should not linger on the TV either.
    let _ = streaming::update_quietly(&state).await;
    Ok(())
}

#[tauri::command]
pub async fn list_tags(state: State<'_, AppState>) -> AppResult<Vec<String>> {
    queries::all_tags(&state.pool).await
}

/// Uses a picture from this PC as the cover. Blank goes back to none, and the
/// next search fills in the launcher's own.
#[tauri::command]
pub async fn set_cover(
    state: State<'_, AppState>,
    game_id: i64,
    picture: String,
) -> AppResult<GameView> {
    let cover_path = if picture.is_empty() {
        String::new()
    } else {
        blocking(move || {
            art::read_file(Path::new(&picture))
                .and_then(|bytes| art::save(art::Kind::Cover, &bytes))
        })
        .await?
        .map_err(AppError::user)?
        .display()
        .to_string()
    };
    let patch = GameUpdate {
        cover_path: Some(cover_path),
        ..Default::default()
    };
    queries::update_game(&state.pool, game_id, patch).await?;
    queries::get_game(&state.pool, game_id).await
}

/// Start a launcher's game from its own file instead of through the launcher.
#[tauri::command]
pub async fn set_start_directly(
    state: State<'_, AppState>,
    game_id: i64,
    direct: bool,
) -> AppResult<GameView> {
    imports::set_direct_start(&state.pool, game_id, direct).await?;
    queries::get_game(&state.pool, game_id).await
}

// ------------------------------------------------------------- finding games

#[tauri::command]
pub async fn find_games(app: AppHandle) -> AppResult<library::Report> {
    library::look(&app, true).await
}

#[tauri::command]
pub async fn stop_finding(state: State<'_, AppState>) -> AppResult<()> {
    state.scan.stop.store(true, Ordering::SeqCst);
    Ok(())
}

#[tauri::command]
pub async fn finding_progress(state: State<'_, AppState>) -> AppResult<library::Progress> {
    let progress = state
        .scan
        .progress
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    Ok(progress.clone())
}

#[tauri::command]
pub async fn list_launchers(state: State<'_, AppState>) -> AppResult<Vec<library::Launcher>> {
    library::launchers(&state.pool).await
}

#[tauri::command]
pub async fn include_launcher(
    state: State<'_, AppState>,
    launcher_id: String,
    included: bool,
) -> AppResult<Vec<library::Launcher>> {
    library::include(&state.pool, known_store(&launcher_id)?, included).await?;
    library::launchers(&state.pool).await
}

#[tauri::command]
pub async fn open_launcher(launcher_id: String) -> AppResult<()> {
    let store = known_store(&launcher_id)?;
    let start = blocking(move || store.launcher(&Pc::this_one())).await?;
    let gone = || AppError::user(format!("{} isn't installed on this PC.", store.name()));
    let target = match start.ok_or_else(gone)? {
        StartWith::Link(link) => link,
        StartWith::Program { exe, .. } => exe.to_string_lossy().into_owned(),
        StartWith::OwnFile => return Err(gone()),
    };
    blocking(move || launcher::open(&target, "")).await??;
    Ok(())
}

fn known_store(id: &str) -> AppResult<Store> {
    Store::from_id(id).ok_or_else(|| AppError::user("Radium doesn't know that launcher."))
}

#[tauri::command]
pub async fn suggested_folders(state: State<'_, AppState>) -> AppResult<Vec<String>> {
    let known = queries::list_scan_folders(&state.pool).await?;
    let found = blocking(|| library::suggested_folders(&Pc::this_one())).await?;
    Ok(found
        .into_iter()
        .filter(|path| {
            !known
                .iter()
                .any(|folder| imports::path_key(&folder.path) == imports::path_key(path))
        })
        .collect())
}

#[tauri::command]
pub async fn removed_game_count(state: State<'_, AppState>) -> AppResult<usize> {
    Ok(imports::removed_games(&state.pool).await?.len())
}

/// Lets games come back that were removed from the library earlier.
#[tauri::command]
pub async fn restore_removed_games(state: State<'_, AppState>) -> AppResult<()> {
    imports::forget_removed(&state.pool).await
}

// ------------------------------------------------------------- discover

async fn may_ask_stores(state: &AppState) -> AppResult<()> {
    if queries::is_on(&state.pool, DISCOVER, true).await? {
        Ok(())
    } else {
        Err(AppError::DiscoverOff)
    }
}

#[tauri::command]
pub async fn store_shelf(
    state: State<'_, AppState>,
    ask: shop::Ask,
    page: u32,
) -> AppResult<shop::Shelf> {
    may_ask_stores(&state).await?;
    shop::shelf(&state.shop, &ask, page.min(200))
        .await
        .map_err(AppError::user)
}

/// Everything Steam says about one game.
#[tauri::command]
pub async fn store_page(state: State<'_, AppState>, app_id: String) -> AppResult<shop::Page> {
    may_ask_stores(&state).await?;
    shop::steam::page(&state.shop, &app_id)
        .await
        .map_err(AppError::user)
}

/// What a game's requirements can be compared with.
#[tauri::command]
pub async fn this_pc() -> AppResult<shop::ThisPc> {
    blocking(|| shop::this_pc(steam::folder(&Pc::this_one()).as_deref())).await
}

#[tauri::command]
pub async fn open_store_page(url: String) -> AppResult<()> {
    if !shop::is_store_page(&url) {
        return Err(AppError::user("Radium only opens the stores' own pages."));
    }
    blocking(move || launcher::open(&url, "")).await??;
    Ok(())
}

/// Opens the page where a launcher's own makers offer it.
#[tauri::command]
pub async fn get_launcher(launcher_id: String) -> AppResult<()> {
    let page = match known_store(&launcher_id)? {
        Store::Steam => "https://store.steampowered.com/about/",
        Store::Epic => "https://store.epicgames.com/en-US/download",
        Store::Gog => "https://www.gog.com/galaxy",
        store => {
            return Err(AppError::user(format!(
                "Get {} from its own website.",
                store.name()
            )))
        }
    };
    blocking(move || launcher::open(page, "")).await??;
    Ok(())
}

// ------------------------------------------------------------- downloads

async fn asked_for(state: &AppState) -> AppResult<Vec<Request>> {
    Ok(queries::get_setting(&state.pool, downloads::REQUESTS)
        .await?
        .and_then(|json| serde_json::from_str(&json).ok())
        .unwrap_or_default())
}

async fn remember_asked(state: &AppState, list: &[Request]) -> AppResult<()> {
    queries::set_setting(
        &state.pool,
        downloads::REQUESTS,
        &serde_json::to_string(list)?,
    )
    .await
}

/// Hands a game to Steam, which shows its own window, checks that the account
/// may have it, and does the downloading.
#[tauri::command]
pub async fn install_from_steam(
    state: State<'_, AppState>,
    app_id: String,
    title: String,
) -> AppResult<downloads::Overview> {
    if !shop::steam::is_id(&app_id) {
        return Err(AppError::user("That isn't a Steam game."));
    }
    if blocking(|| steam::folder(&Pc::this_one())).await?.is_none() {
        return Err(AppError::NoSteam);
    }
    let link = format!("steam://install/{app_id}");
    blocking(move || launcher::open(&link, ""))
        .await?
        .map_err(|err| match err {
            LaunchError::NoLauncher(_) => AppError::NoSteam,
            err => err.into(),
        })?;
    {
        let _changing = state.installs.lock().await;
        let mut list = asked_for(&state).await?;
        list.retain(|known| known.app_id != app_id);
        list.push(Request {
            app_id,
            title: title.trim().chars().take(200).collect(),
            asked_at: now_unix(),
        });
        // Old ones that never came to anything.
        let extra = list.len().saturating_sub(50);
        list.drain(..extra);
        remember_asked(&state, &list).await?;
    }
    list_downloads(state).await
}

#[tauri::command]
pub async fn list_downloads(state: State<'_, AppState>) -> AppResult<downloads::Overview> {
    let requests = asked_for(&state).await?;
    blocking(move || downloads::overview(&Pc::this_one(), &requests)).await
}

/// Takes an install off the list. What Steam is doing stays Steam's business.
#[tauri::command]
pub async fn forget_download(
    state: State<'_, AppState>,
    app_id: String,
) -> AppResult<downloads::Overview> {
    {
        let _changing = state.installs.lock().await;
        let mut list = asked_for(&state).await?;
        list.retain(|known| known.app_id != app_id);
        remember_asked(&state, &list).await?;
    }
    list_downloads(state).await
}

async fn ask_steam(link: String) -> AppResult<()> {
    if blocking(|| steam::folder(&Pc::this_one())).await?.is_none() {
        return Err(AppError::NoSteam);
    }
    blocking(move || launcher::open(&link, "")).await??;
    Ok(())
}

#[tauri::command]
pub async fn open_steam_downloads() -> AppResult<()> {
    ask_steam("steam://open/downloads".to_string()).await
}

/// What Steam can do with a game it installed. Steam asks before it removes
/// anything.
#[tauri::command]
pub async fn steam_action(
    state: State<'_, AppState>,
    game_id: i64,
    action: String,
) -> AppResult<()> {
    let game = queries::get_game(&state.pool, game_id).await?.game;
    let app_id = game
        .source_app_id
        .filter(|id| game.source == Store::Steam.id() && shop::steam::is_id(id))
        .ok_or_else(|| AppError::user("Only games from Steam can do that."))?;
    let verb = match action.as_str() {
        "store" => "store",
        "check" => "validate",
        "uninstall" => "uninstall",
        _ => return Err(AppError::user("Radium doesn't know that action.")),
    };
    ask_steam(format!("steam://{verb}/{app_id}")).await
}

// ------------------------------------------------------------- account

#[tauri::command]
pub async fn account_status(state: State<'_, AppState>) -> AppResult<account::Status> {
    Ok(state.account.status().await?)
}

// ------------------------------------------------------------- friends

#[tauri::command]
pub async fn list_friends(state: State<'_, AppState>) -> AppResult<account::Friends> {
    Ok(state.account.friends().await?)
}

#[tauri::command]
pub async fn find_people(
    state: State<'_, AppState>,
    words: String,
) -> AppResult<Vec<account::Person>> {
    Ok(state.account.find_people(&words).await?)
}

/// True when they are friends right away, because the other one asked first.
#[tauri::command]
pub async fn ask_to_be_friends(state: State<'_, AppState>, who: String) -> AppResult<bool> {
    Ok(state.account.ask_to_be_friends(&who).await?)
}

#[tauri::command]
pub async fn answer_friend(state: State<'_, AppState>, who: String, yes: bool) -> AppResult<()> {
    Ok(state.account.answer_friend(&who, yes).await?)
}

#[tauri::command]
pub async fn remove_friend(state: State<'_, AppState>, who: String) -> AppResult<()> {
    Ok(state.account.remove_friend(&who).await?)
}

#[tauri::command]
pub async fn block_person(state: State<'_, AppState>, who: String) -> AppResult<()> {
    Ok(state.account.block(&who).await?)
}

/// Passes a note that sets up, changes or ends a call with a friend.
#[tauri::command]
pub async fn pass_call_note(
    state: State<'_, AppState>,
    friend: String,
    note: serde_json::Value,
) -> AppResult<()> {
    Ok(state.account.pass_note(&friend, note)?)
}

/// Keeps the line to friends open and tells the window what comes in.
pub fn keep_line(app: AppHandle) {
    #[derive(Clone, serde::Serialize)]
    struct Note {
        friend: String,
        mine: bool,
        note: serde_json::Value,
    }
    tauri::async_runtime::spawn(async move {
        let state = app.state::<AppState>();
        let tell = |news| match news {
            account::News::Friends => {
                let _ = app.emit("friends-changed", ());
            }
            account::News::Call { friend, mine, note } => {
                let _ = app.emit("call-note", Note { friend, mine, note });
            }
        };
        state.account.keep_line(tell).await;
    });
}

/// A friend is calling. Never in front of a game: there the sound has to do.
#[tauri::command]
pub async fn someone_is_calling(app: AppHandle, state: State<'_, AppState>) -> AppResult<()> {
    let Some(window) = app.get_webview_window("main") else {
        return Ok(());
    };
    if !window.is_visible().unwrap_or(true) && !state.is_playing() {
        tray::show_window(&app);
    }
    let _ = window.request_user_attention(Some(tauri::UserAttentionType::Critical));
    Ok(())
}

// -------------------------------------------------------------- signing in

/// Opens Google in the browser, and answers once the person is back from there.
#[tauri::command]
pub async fn sign_in(app: AppHandle, state: State<'_, AppState>) -> AppResult<account::Status> {
    let result = state.account.sign_in(open_web_page).await;
    // Nobody is looking at the browser any more, whichever way it went.
    if !matches!(result, Err(account::AccountError::Cancelled)) {
        tray::show_window(&app);
    }
    state.account.changed_hands();
    Ok(result?)
}

async fn open_web_page(page: String) -> Result<(), String> {
    match blocking(move || launcher::open(&page, "")).await {
        Ok(Ok(())) => Ok(()),
        _ => Err(
            "Your browser didn't open. Choose a default browser in Windows, then try again.".into(),
        ),
    }
}

/// For when the browser tab was closed by accident.
#[tauri::command]
pub async fn open_sign_in_page(state: State<'_, AppState>) -> AppResult<()> {
    match state.account.page() {
        Some(page) => open_web_page(page).await.map_err(AppError::User),
        None => Ok(()),
    }
}

#[tauri::command]
pub fn cancel_sign_in(state: State<'_, AppState>) {
    state.account.cancel();
}

#[tauri::command]
pub async fn sign_out(state: State<'_, AppState>, everywhere: bool) -> AppResult<account::Status> {
    let status = state.account.sign_out(everywhere).await?;
    state.account.changed_hands();
    Ok(status)
}

#[tauri::command]
pub async fn create_profile(
    state: State<'_, AppState>,
    username: String,
    display_name: String,
    old_enough: bool,
) -> AppResult<account::Status> {
    let status = state
        .account
        .create_profile(&username, &display_name, old_enough)
        .await?;
    state.account.changed_hands();
    Ok(status)
}

#[tauri::command]
pub async fn rename_profile(
    state: State<'_, AppState>,
    display_name: String,
) -> AppResult<account::Status> {
    Ok(state.account.rename(&display_name).await?)
}

#[tauri::command]
pub async fn set_profile_picture(
    state: State<'_, AppState>,
    picture: PathBuf,
) -> AppResult<account::Status> {
    Ok(state.account.set_picture(picture).await?)
}

#[tauri::command]
pub async fn use_google_picture(state: State<'_, AppState>) -> AppResult<account::Status> {
    Ok(state.account.use_google_picture().await?)
}

#[tauri::command]
pub async fn remove_profile_picture(state: State<'_, AppState>) -> AppResult<account::Status> {
    Ok(state.account.remove_picture().await?)
}

// ------------------------------------------------------------- streaming

#[tauri::command]
pub async fn streaming_status(state: State<'_, AppState>) -> AppResult<streaming::Status> {
    streaming::status(&state).await
}

/// The sign-in goes to Sunshine on this PC and to Windows Credential Manager,
/// and nowhere else.
#[tauri::command]
pub async fn sign_in_to_sunshine(
    app: AppHandle,
    state: State<'_, AppState>,
    username: String,
    password: String,
) -> AppResult<streaming::Status> {
    streaming::sign_in(&state, &username, &password).await?;
    after_streaming_change(&app, &state).await
}

#[tauri::command]
pub async fn sign_out_of_sunshine(state: State<'_, AppState>) -> AppResult<streaming::Status> {
    streaming::sign_out(&state).await?;
    streaming::status(&state).await
}

#[tauri::command]
pub async fn set_sunshine_automatic(
    app: AppHandle,
    state: State<'_, AppState>,
    on: bool,
) -> AppResult<streaming::Status> {
    choices::set_automatic(&state.pool, on).await?;
    // The choice is saved either way; what went wrong shows in the status.
    let _ = streaming::update_quietly(&state).await;
    after_streaming_change(&app, &state).await
}

#[tauri::command]
pub async fn set_streamed(
    app: AppHandle,
    state: State<'_, AppState>,
    game_id: i64,
    streamed: bool,
) -> AppResult<streaming::Status> {
    choices::choose(&state.pool, game_id, streamed).await?;
    let _ = streaming::update_quietly(&state).await;
    after_streaming_change(&app, &state).await
}

/// Saves waiting changes, showing Windows' administrator prompt if needed.
#[tauri::command]
pub async fn update_sunshine(
    app: AppHandle,
    state: State<'_, AppState>,
) -> AppResult<streaming::Status> {
    streaming::update_now(&state).await?;
    after_streaming_change(&app, &state).await
}

/// Ends any stream in progress. The window asks before calling this.
#[tauri::command]
pub async fn restart_sunshine(state: State<'_, AppState>) -> AppResult<streaming::Status> {
    streaming::restart(&state).await?;
    streaming::status(&state).await
}

#[tauri::command]
pub async fn open_sunshine() -> AppResult<()> {
    streaming::open_sunshine().await
}

#[tauri::command]
pub async fn open_moonlight() -> AppResult<()> {
    streaming::open_moonlight().await
}

async fn after_streaming_change(app: &AppHandle, state: &AppState) -> AppResult<streaming::Status> {
    let _ = app.emit("library-changed", ());
    streaming::status(state).await
}

// ------------------------------------------------------------- settings

#[tauri::command]
pub async fn starts_with_windows(app: AppHandle) -> AppResult<bool> {
    use tauri_plugin_autostart::ManagerExt;
    Ok(app.autolaunch().is_enabled().unwrap_or(false))
}

#[tauri::command]
pub async fn start_with_windows(app: AppHandle, on: bool) -> AppResult<bool> {
    use tauri_plugin_autostart::ManagerExt;
    let startup = app.autolaunch();
    let result = if on {
        startup.enable()
    } else {
        startup.disable()
    };
    let now = startup.is_enabled().unwrap_or(false);
    match result {
        // Turning off what is already off is not worth an error.
        Err(err) if now != on => Err(AppError::user(format!(
            "Windows would not change that setting: {err}"
        ))),
        _ => Ok(now),
    }
}

#[tauri::command]
pub async fn get_settings(state: State<'_, AppState>) -> AppResult<HashMap<String, String>> {
    queries::all_settings(&state.pool).await
}

#[tauri::command]
pub async fn set_setting(state: State<'_, AppState>, key: String, value: String) -> AppResult<()> {
    // The rest of the settings have commands that check what they are given.
    const PLAIN: &[&str] = &[
        CLOSE_TO_TRAY,
        DISCOVER,
        library::AUTOMATIC,
        library::DOWNLOAD_ART,
    ];
    if !PLAIN.contains(&key.as_str()) || !matches!(value.as_str(), "0" | "1") {
        return Err(AppError::user("Radium doesn't know that setting."));
    }
    if key == CLOSE_TO_TRAY {
        state.close_to_tray.store(value == "1", Ordering::SeqCst);
    }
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

/// How many games would go if this folder's games were removed with it.
#[tauri::command]
pub async fn games_in_scan_folder(state: State<'_, AppState>, folder_id: i64) -> AppResult<usize> {
    Ok(imports::games_from_folder(&state.pool, folder_id)
        .await?
        .len())
}

/// Stops searching a folder and, if asked, takes its games out of the library.
/// Nothing on the disk is touched. They are not remembered as removed, so
/// choosing the folder again brings them back.
#[tauri::command]
pub async fn remove_scan_folder(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    folder_id: i64,
    remove_games: bool,
) -> AppResult<Vec<ScanFolder>> {
    if remove_games {
        let games = imports::games_from_folder(&state.pool, folder_id).await?;
        {
            let running = state.running.lock().await;
            if games.iter().any(|id| running.contains_key(id)) {
                return Err(AppError::user(
                    "Stop the game that is running from this folder first.",
                ));
            }
        }
        for id in games {
            queries::delete_game(&state.pool, id).await?;
        }
        let _ = streaming::update_quietly(&state).await;
        let _ = app.emit("library-changed", ());
    }
    queries::remove_scan_folder(&state.pool, folder_id).await?;
    queries::list_scan_folders(&state.pool).await
}

#[tauri::command]
pub async fn games_in_all_folders(state: State<'_, AppState>) -> AppResult<usize> {
    Ok(imports::games_from_folders(&state.pool).await?.len())
}

/// Takes every game found in a folder out of the library, and stops searching
/// the folders, or the next search would put them all back. No file is touched.
#[tauri::command]
pub async fn remove_all_folder_games(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> AppResult<Vec<ScanFolder>> {
    let games = imports::games_from_folders(&state.pool).await?;
    {
        let running = state.running.lock().await;
        if games.iter().any(|id| running.contains_key(id)) {
            return Err(AppError::user(
                "Stop the game that is running from a folder first.",
            ));
        }
    }
    for folder in queries::list_scan_folders(&state.pool).await? {
        queries::remove_scan_folder(&state.pool, folder.id).await?;
    }
    for id in games {
        queries::delete_game(&state.pool, id).await?;
    }
    let _ = streaming::update_quietly(&state).await;
    let _ = app.emit("library-changed", ());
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
            starting: self.starting,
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
        end_session(&app, &state, game_id, entry, None, STARTED_AGAIN).await;
    }

    let plan = how_to_start(&state, &view).await?;
    let (exe_path, working_dir) = (plan.exe_path.clone(), plan.working_dir.clone());

    if let Some(cmd) = view.game.pre_launch_cmd.as_deref() {
        run_pre_launch(cmd, &working_dir).await?;
    }

    // The administrator prompt blocks until it is answered.
    let mut game = tokio::task::block_in_place(|| plan.start()).map_err(|err| {
        match (err, Store::from_id(&view.game.source)) {
            // Its files are still here, for example in a second Steam library.
            (LaunchError::NoLauncher(_), Some(store)) => launcher_gone(&view, store),
            (err, _) => err.into(),
        }
    })?;

    let session_id = match queries::start_session(&state.pool, game_id, &exe_path).await {
        Ok(id) => id,
        Err(err) => {
            // Never leave a game running that Radium is not following.
            let _ = tokio::task::block_in_place(|| game.kill());
            return Err(err);
        }
    };

    let entry = RunningEntry {
        session_id,
        started_at: now_unix(),
        title: view.game.title.clone(),
        exe_path,
        waiting: false,
        starting: !game.was_seen(),
        post_exit_cmd: view.game.post_exit_cmd.clone(),
        working_dir,
        game,
    };
    let payload = entry.describe(game_id);
    state.running.lock().await.insert(game_id, entry);

    watch_until_exit(app.clone(), game_id, session_id);
    let _ = app.emit("game-launched", payload.clone());

    Ok(payload)
}

/// Everything needed to start one game, checked before anything happens.
struct LaunchPlan {
    /// The game's own file, or "" while only its launcher knows it.
    exe_path: String,
    working_dir: PathBuf,
    how: How,
}

enum How {
    File(SpawnRequest),
    Launcher(AskRequest),
}

impl LaunchPlan {
    fn start(&self) -> Result<LaunchedGame, LaunchError> {
        match &self.how {
            How::File(request) => launcher::launch(request),
            How::Launcher(request) => launcher::ask(request),
        }
    }
}

fn launcher_gone(view: &GameView, store: Store) -> AppError {
    AppError::user(format!(
        "{} starts through {}, which isn't installed any more. Install {1} again, or turn on \"Start without {1}\" under Edit on the game's page.",
        view.game.title,
        store.name()
    ))
}

async fn how_to_start(state: &AppState, view: &GameView) -> AppResult<LaunchPlan> {
    // A folder other games live in says nothing about which one is running.
    let install_dir = match &view.game.install_path {
        Some(folder) if !imports::is_shared_folder(&state.pool, view.game.id, folder).await? => {
            Some(PathBuf::from(folder))
        }
        _ => None,
    };

    let store = Store::from_id(&view.game.source).filter(|_| !view.start_directly);
    if let Some(store) = store {
        let not_installed = || AppError::NotInstalled {
            title: view.game.title.clone(),
            launcher: store.name().to_string(),
        };
        let folder = PathBuf::from(view.game.install_path.clone().ok_or_else(not_installed)?);
        let app_id = view.game.source_app_id.clone().unwrap_or_default();
        let start = {
            let folder = folder.clone();
            blocking(move || {
                folder
                    .is_dir()
                    .then(|| store.start(&Pc::this_one(), &app_id, &folder))
            })
            .await?
        };
        let start = start
            .ok_or_else(not_installed)?
            .ok_or_else(|| launcher_gone(view, store))?;
        let ask = match start {
            StartWith::OwnFile => None,
            StartWith::Link(link) => Some(Ask::Link(link)),
            StartWith::Program {
                exe,
                args,
                open_first,
            } => Some(Ask::Program {
                exe,
                args,
                open_first,
            }),
        };
        if let Some(ask) = ask {
            return Ok(LaunchPlan {
                exe_path: view.primary_exe_path.clone().unwrap_or_default(),
                working_dir: folder,
                how: How::Launcher(AskRequest {
                    ask,
                    exe: view.primary_exe_path.as_deref().map(PathBuf::from),
                    install_dir,
                }),
            });
        }
    }

    let exe_path = view.primary_exe_path.clone().ok_or_else(|| {
        AppError::user(format!(
            "{} has no file to start. Press Edit on its page and choose one.",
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
    let working_dir = resolve_working_dir(view, &exe_path);
    Ok(LaunchPlan {
        how: How::File(SpawnRequest {
            exe: PathBuf::from(&exe_path),
            args: split_args(&view.game.launch_args),
            working_dir: working_dir.clone(),
            elevated: view.game.run_as_admin,
            install_dir,
        }),
        exe_path,
        working_dir,
    })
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
                status @ (GameStatus::Starting
                | GameStatus::Running { .. }
                | GameStatus::Waiting) => {
                    let waiting = status == GameStatus::Waiting;
                    let starting = status == GameStatus::Starting;
                    let appeared = matches!(status, GameStatus::Running { .. })
                        && (entry.starting || (entry.waiting && entry.game.played().is_zero()));
                    if appeared {
                        // The clock on screen counts the game, not the launcher.
                        entry.started_at = now_unix();
                    }
                    let changed = entry.waiting != waiting || entry.starting != starting;
                    entry.waiting = waiting;
                    entry.starting = starting;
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
    let (reason, saved) = if entry.game.was_seen() {
        let saved = queries::finish_session(
            &state.pool,
            entry.session_id,
            ended_at,
            duration_s,
            exit_code,
            if reason == STARTED_AGAIN {
                "exited"
            } else {
                reason
            },
        )
        .await;
        (reason, saved)
    } else {
        let saved = queries::discard_session(&state.pool, entry.session_id).await;
        ("never_started", saved)
    };
    if let Err(err) = saved {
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
        if !entry.game.was_seen() {
            let _ = queries::discard_session(&state.pool, entry.session_id).await;
            continue;
        }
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
        .filter(|folder| Path::new(folder).is_dir())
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
