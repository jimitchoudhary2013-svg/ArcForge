use super::{library::Clip, lock, platform, Clips, Settings, Status, SETTING};
use crate::error::{AppError, AppResult};
use crate::queries;
use crate::state::AppState;
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_opener::OpenerExt;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Overview {
    supported: bool,
    settings: Settings,
    status: Status,
    hotkey_taken: bool,
    folder: String,
    used: u64,
    clips: Vec<Clip>,
}

/// Lets the window play the videos in the folders clips are in, and no others.
fn allow_playing(app: &AppHandle, clips: &[Clip]) {
    let scope = app.asset_protocol_scope();
    for clip in clips {
        if let Err(err) = scope.allow_file(&clip.path) {
            super::note(format!("a clip cannot be played here: {err}"));
        }
    }
}

fn overview(app: &AppHandle, clips: &Clips) -> Overview {
    let (list, used) = {
        let library = lock(&clips.library);
        (library.present(), library.used())
    };
    allow_playing(app, &list);
    let folder = clips.folder().to_string_lossy().into_owned();
    let live = lock(&clips.live);
    Overview {
        supported: platform::SUPPORTED,
        settings: live.settings.clone(),
        status: live.status.clone(),
        hotkey_taken: live.hotkey_taken,
        folder,
        used,
        clips: list,
    }
}

#[tauri::command]
pub async fn clips_overview(app: AppHandle, clips: State<'_, Arc<Clips>>) -> AppResult<Overview> {
    Ok(overview(&app, &clips))
}

#[tauri::command]
pub async fn clips_change_settings(
    app: AppHandle,
    state: State<'_, AppState>,
    clips: State<'_, Arc<Clips>>,
    settings: Settings,
) -> AppResult<Overview> {
    settings.check().map_err(AppError::user)?;
    if !settings.folder.is_empty() {
        let folder = Path::new(&settings.folder);
        if !folder.is_absolute() || !folder.is_dir() {
            return Err(AppError::user("Choose a folder that exists."));
        }
    }
    queries::set_setting(&state.pool, SETTING, &serde_json::to_string(&settings)?).await?;
    {
        let mut live = lock(&clips.live);
        if !settings.on {
            live.status = Status::Off;
            live.hotkey_taken = false;
        } else if live.status == Status::Off {
            live.status = Status::Waiting;
        }
        live.settings = settings;
    }
    let _ = app.emit("clips-changed", ());
    Ok(overview(&app, &clips))
}

/// The button that does what the key does.
#[tauri::command]
pub async fn clip_save_now(clips: State<'_, Arc<Clips>>) -> AppResult<()> {
    clips.asked.store(true, std::sync::atomic::Ordering::SeqCst);
    Ok(())
}

/// What happened lately, for someone to read or send on when clips fail. It
/// names games and encoders, and nothing leaves the PC by itself.
#[tauri::command]
pub async fn clips_report(app: AppHandle, clips: State<'_, Arc<Clips>>) -> AppResult<String> {
    let (settings, status) = {
        let live = lock(&clips.live);
        (live.settings.clone(), live.status.clone())
    };
    let notes: Vec<String> = lock(&super::NOTES).iter().cloned().collect();
    Ok(format!(
        "Radium {} Clips report\n{}\n{settings:?}\nNow: {status:?}\n\n{}",
        app.package_info().version.to_string().replace('+', "."),
        platform::describe_pc(),
        notes.join("\n")
    ))
}

fn known(clips: &Clips, id: &str) -> AppResult<Clip> {
    lock(&clips.library)
        .get(id)
        .cloned()
        .ok_or_else(|| AppError::user("That clip is not on the list any more."))
}

#[tauri::command]
pub async fn clip_rename(
    app: AppHandle,
    clips: State<'_, Arc<Clips>>,
    id: String,
    name: String,
) -> AppResult<Overview> {
    if name.trim().is_empty() {
        return Err(AppError::user("Give the clip a name."));
    }
    let clip = known(&clips, &id)?;
    let name = super::library::safe_name(&name);
    if name != clip.name {
        let old = PathBuf::from(&clip.path);
        let folder = old.parent().map(Path::to_path_buf).unwrap_or_default();
        let new = super::library::free_path(&folder, &name);
        // If the file is busy, the clip still gets its new name in Radium.
        let path = match std::fs::rename(&old, &new) {
            Ok(()) => new.to_string_lossy().into_owned(),
            Err(_) => clip.path.clone(),
        };
        lock(&clips.library).change(&id, |clip| {
            clip.name = name;
            clip.path = path;
        })?;
    }
    Ok(overview(&app, &clips))
}

#[tauri::command]
pub async fn clip_favourite(
    app: AppHandle,
    clips: State<'_, Arc<Clips>>,
    id: String,
    favourite: bool,
) -> AppResult<Overview> {
    known(&clips, &id)?;
    lock(&clips.library).change(&id, |clip| clip.favourite = favourite)?;
    Ok(overview(&app, &clips))
}

/// To the Recycle Bin, so a slip can be undone.
#[tauri::command]
pub async fn clip_delete(
    app: AppHandle,
    clips: State<'_, Arc<Clips>>,
    id: String,
) -> AppResult<Overview> {
    let clip = known(&clips, &id)?;
    let path = PathBuf::from(&clip.path);
    if path.is_file() {
        platform::recycle(&path)?;
    }
    lock(&clips.library).forget(&id)?;
    Ok(overview(&app, &clips))
}

#[tauri::command]
pub async fn clip_show(app: AppHandle, clips: State<'_, Arc<Clips>>, id: String) -> AppResult<()> {
    let clip = known(&clips, &id)?;
    app.opener()
        .reveal_item_in_dir(&clip.path)
        .map_err(|err| AppError::user(format!("The folder could not be opened: {err}")))
}

#[tauri::command]
pub async fn clips_open_folder(app: AppHandle, clips: State<'_, Arc<Clips>>) -> AppResult<()> {
    let folder = clips.folder();
    std::fs::create_dir_all(&folder)?;
    app.opener()
        .open_path(folder.to_string_lossy(), None::<&str>)
        .map_err(|err| AppError::user(format!("The folder could not be opened: {err}")))
}
