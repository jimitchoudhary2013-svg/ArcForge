mod commands;
mod db;
mod error;
mod launcher;
mod models;
mod queries;
mod state;
mod util;

use state::AppState;
use std::sync::atomic::Ordering;
use tauri::{Emitter, Manager, RunEvent, WindowEvent};
use tauri_plugin_dialog::{DialogExt, MessageDialogKind};

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        // Must come first. Two copies would both track games and count the same
        // playtime twice, so a second start just brings the first one back.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            app.state::<AppState>()
                .quit_when_idle
                .store(false, Ordering::SeqCst);
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.show();
                let _ = window.unminimize();
                let _ = window.set_focus();
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let data_dir = app.path().app_data_dir()?;
            std::fs::create_dir_all(data_dir.join("covers"))?;
            std::fs::create_dir_all(data_dir.join("heroes"))?;

            let db_path = data_dir.join("library.db");

            // Opening the library is the one failure the app cannot continue
            // past, so it gets a real message rather than a silent crash.
            let pool = match tauri::async_runtime::block_on(db::connect(&db_path)) {
                Ok(pool) => pool,
                Err(err) => {
                    app.dialog()
                        .message(format!(
                            "GameDeck could not open its library at\n{}\n\n{err}\n\nIf the file is \
                             damaged, move it aside and restart to begin a fresh library.",
                            db_path.display()
                        ))
                        .title("GameDeck cannot start")
                        .kind(MessageDialogKind::Error)
                        .blocking_show();
                    return Err(Box::new(err));
                }
            };

            // A session with no end time means we were killed mid-game last run.
            if let Err(err) =
                tauri::async_runtime::block_on(queries::close_orphaned_sessions(&pool))
            {
                eprintln!("could not tidy unfinished play sessions: {err}");
            }

            app.manage(AppState::new(pool, data_dir));
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                let state = window.state::<AppState>();
                let playing = state
                    .running
                    .try_lock()
                    .map_or(true, |running| running.values().any(|entry| !entry.waiting));
                if playing && !state.close_asked.swap(true, Ordering::SeqCst) {
                    api.prevent_close();
                    let _ = window.emit("close-while-playing", ());
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::list_games,
            commands::get_game,
            commands::add_game,
            commands::update_game,
            commands::set_executable,
            commands::delete_game,
            commands::list_tags,
            commands::get_settings,
            commands::set_setting,
            commands::list_scan_folders,
            commands::add_scan_folder,
            commands::remove_scan_folder,
            commands::running_games,
            commands::launch_game,
            commands::force_quit,
            commands::close_when_games_end,
            commands::cancel_close,
            commands::quit_now,
            commands::open_install_folder,
        ])
        .build(tauri::generate_context!())
        .expect("GameDeck failed to start")
        .run(|app, event| {
            if let RunEvent::Exit = event {
                if let Some(state) = app.try_state::<AppState>() {
                    tauri::async_runtime::block_on(commands::close_open_sessions(&state));
                }
            }
        });
}
