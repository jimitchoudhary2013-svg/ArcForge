mod account;
mod art;
mod clips;
mod commands;
mod db;
mod downloads;
mod error;
mod finder;
mod launcher;
mod library;
mod models;
mod moonlight;
mod pc;
mod queries;
mod secrets;
mod shop;
mod state;
mod stores;
mod streaming;
mod sunshine;
mod tray;
mod util;

use state::AppState;
use std::sync::atomic::Ordering;
use tauri::{Emitter, Manager, RunEvent, WindowEvent};
use tauri_plugin_dialog::{DialogExt, MessageDialogKind};

/// Passed when Windows starts Radium at sign-in, so it stays out of the way.
const HIDDEN: &str = "--hidden";

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // As administrator, Radium does one small thing for Sunshine and closes.
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(code) = sunshine::file::run_as_helper(&args) {
        std::process::exit(code);
    }
    let hidden = args.iter().any(|arg| arg == HIDDEN);

    tauri::Builder::default()
        // Must come first. Two copies would both track games and count the same
        // playtime twice, so a second start just brings the first one back.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            app.state::<AppState>()
                .quit_when_idle
                .store(false, Ordering::SeqCst);
            tray::show_window(app);
        }))
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            Some(vec![HIDDEN]),
        ))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .setup(move |app| {
            let data_dir = app.path().app_data_dir()?;
            art::set_home(&data_dir)?;

            let db_path = data_dir.join("library.db");

            // Opening the library is the one failure the app cannot continue
            // past, so it gets a real message rather than a silent crash.
            let pool = match tauri::async_runtime::block_on(db::connect(&db_path)) {
                Ok(pool) => pool,
                Err(err) => {
                    app.dialog()
                        .message(format!(
                            "Radium could not open its library at\n{}\n\n{err}\n\nIf the file is \
                             damaged, move it aside and restart to begin a fresh library.",
                            db_path.display()
                        ))
                        .title("Radium cannot start")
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

            let close_to_tray = tauri::async_runtime::block_on(queries::is_on(
                &pool,
                commands::CLOSE_TO_TRAY,
                false,
            ))
            .unwrap_or(false);
            let saved = tauri::async_runtime::block_on(queries::get_setting(&pool, clips::SETTING))
                .unwrap_or_default();
            let recorder = std::sync::Arc::new(clips::Clips::new(
                &data_dir,
                app.path().video_dir().ok(),
                saved,
            ));
            app.manage(recorder.clone());
            app.manage(AppState::new(pool, data_dir, close_to_tray));
            clips::run(app.handle().clone(), recorder);

            // Without an icon to click, a hidden window could never be found.
            let has_tray = tray::create(app.handle())
                .inspect_err(|err| eprintln!("no notification area icon: {err}"))
                .is_ok();
            if !(hidden && has_tray) {
                tray::show_window(app.handle());
            }
            library::keep_up_to_date(app.handle().clone());
            commands::keep_line(app.handle().clone());
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::Focused(true) = event {
                library::window_focused(window.app_handle());
            }
            if let WindowEvent::CloseRequested { api, .. } = event {
                let state = window.state::<AppState>();
                if state.close_to_tray.load(Ordering::SeqCst) && tray::exists(window.app_handle()) {
                    api.prevent_close();
                    let _ = window.hide();
                    return;
                }
                if state.is_playing() && !state.close_asked.swap(true, Ordering::SeqCst) {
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
            commands::games_in_scan_folder,
            commands::games_in_all_folders,
            commands::remove_all_folder_games,
            commands::running_games,
            commands::launch_game,
            commands::force_quit,
            commands::close_when_games_end,
            commands::cancel_close,
            commands::quit_now,
            commands::open_install_folder,
            commands::set_cover,
            commands::set_start_directly,
            commands::find_games,
            commands::stop_finding,
            commands::finding_progress,
            commands::list_launchers,
            commands::include_launcher,
            commands::open_launcher,
            commands::suggested_folders,
            commands::removed_game_count,
            commands::restore_removed_games,
            commands::streaming_status,
            commands::sign_in_to_sunshine,
            commands::sign_out_of_sunshine,
            commands::set_sunshine_automatic,
            commands::set_streamed,
            commands::update_sunshine,
            commands::restart_sunshine,
            commands::open_sunshine,
            commands::open_moonlight,
            commands::starts_with_windows,
            commands::start_with_windows,
            commands::store_shelf,
            commands::store_page,
            commands::this_pc,
            commands::open_store_page,
            commands::get_launcher,
            commands::install_from_steam,
            commands::list_downloads,
            commands::forget_download,
            commands::open_steam_downloads,
            commands::steam_action,
            commands::account_status,
            commands::list_friends,
            commands::find_people,
            commands::ask_to_be_friends,
            commands::answer_friend,
            commands::remove_friend,
            commands::block_person,
            commands::pass_call_note,
            commands::someone_is_calling,
            commands::sign_in,
            commands::open_sign_in_page,
            commands::cancel_sign_in,
            commands::sign_out,
            commands::create_profile,
            commands::rename_profile,
            commands::set_profile_picture,
            commands::use_google_picture,
            commands::remove_profile_picture,
            clips::commands::clips_overview,
            clips::commands::clip_save_now,
            clips::commands::clips_report,
            clips::commands::clips_change_settings,
            clips::commands::clip_rename,
            clips::commands::clip_favourite,
            clips::commands::clip_delete,
            clips::commands::clip_show,
            clips::commands::clips_open_folder,
        ])
        .build(tauri::generate_context!())
        .expect("Radium failed to start")
        .run(|app, event| {
            if let RunEvent::Exit = event {
                if let Some(state) = app.try_state::<AppState>() {
                    tauri::async_runtime::block_on(commands::close_open_sessions(&state));
                }
            }
        });
}
