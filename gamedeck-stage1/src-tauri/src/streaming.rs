//! Keeping Sunshine's list in step with the library.

use crate::art;
use crate::error::{AppError, AppResult};
use crate::launcher::join_args;
use crate::library::blocking;
use crate::models::GameView;
use crate::pc::Pc;
use crate::queries::{self, imports::path_key, streaming as choices};
use crate::secrets::{Drawer, SignIn};
use crate::state::AppState;
use crate::stores::{StartWith, Store};
use crate::sunshine::api::{self, Api, ApiError};
use crate::sunshine::plan::{self, Change, Run, Wanted};
use crate::sunshine::{self, file, Install};
use crate::util::{in_parallel, now_unix};
use crate::{launcher, moonlight};
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::Path;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub sunshine: Option<SunshineStatus>,
    pub moonlight_installed: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SunshineStatus {
    pub running: bool,
    pub web_page: String,
    pub signed_in_as: Option<String>,
    /// Why the last update did not work.
    pub problem: Option<String>,
    /// New games are added by themselves.
    pub automatic: bool,
    /// Library games Sunshine offers.
    pub listed: usize,
    /// Changes that need the user, because saving them takes administrator
    /// rights.
    pub waiting: usize,
    pub needs_restart: bool,
    /// Someone is playing over Moonlight right now.
    pub streaming_now: bool,
}

/// What the window should know about, kept until the next update.
#[derive(Debug, Clone, Default)]
pub struct Note {
    pub problem: Option<String>,
    pub waiting: usize,
    pub needs_restart: bool,
}

fn note(state: &AppState) -> std::sync::MutexGuard<'_, Note> {
    state
        .sunshine_note
        .lock()
        .unwrap_or_else(|e| e.into_inner())
}

async fn installed() -> AppResult<Option<Install>> {
    blocking(|| sunshine::find(&Pc::this_one())).await
}

async fn required() -> AppResult<Install> {
    installed()
        .await?
        .ok_or_else(|| AppError::user("Sunshine isn't installed on this PC."))
}

pub async fn status(state: &AppState) -> AppResult<Status> {
    let (install, running, moonlight_installed) = blocking(|| {
        let pc = Pc::this_one();
        let install = sunshine::find(&pc);
        let running = install.as_ref().is_some_and(Install::is_running);
        (install, running, moonlight::find(&pc).is_some())
    })
    .await?;
    let Some(install) = install else {
        return Ok(Status {
            sunshine: None,
            moonlight_installed,
        });
    };
    let note = note(state).clone();
    Ok(Status {
        moonlight_installed,
        sunshine: Some(SunshineStatus {
            running,
            web_page: install.web_page(),
            signed_in_as: Drawer::SUNSHINE.load().map(|saved| saved.username),
            problem: note.problem,
            automatic: choices::choice(&state.pool).await?.automatic,
            listed: choices::linked_games(&state.pool).await?.len(),
            waiting: note.waiting,
            needs_restart: note.needs_restart,
            streaming_now: running && api::is_streaming(install.port).await,
        }),
    })
}

// ----------------------------------------------------------- what to offer

async fn wanted(state: &AppState) -> AppResult<Vec<(i64, Wanted)>> {
    let choice = choices::choice(&state.pool).await?;
    let games: Vec<GameView> = queries::list_games(&state.pool, false)
        .await?
        .into_iter()
        .filter(|view| view.ready && choice.includes(view.game.id))
        .collect();
    blocking(move || {
        let pc = Pc::this_one();
        let mut times: HashMap<String, usize> = HashMap::new();
        for view in &games {
            *times.entry(view.game.title.to_lowercase()).or_default() += 1;
        }
        // Slow the first time, when every picture still has to be made.
        let pictures = in_parallel(&games, |view| {
            let cover = view.game.cover_path.as_deref().map(Path::new);
            art::sunshine_picture(view.game.id, &view.game.title, cover)
                .map(|path| path.display().to_string())
        });
        games
            .iter()
            .zip(pictures)
            .filter_map(|(view, picture)| {
                // The same game from two launchers has to be told apart.
                let twice = times
                    .get(&view.game.title.to_lowercase())
                    .is_some_and(|n| *n > 1);
                let name = match Store::from_id(&view.game.source) {
                    Some(store) if twice => format!("{} ({})", view.game.title, store.name()),
                    _ => view.game.title.clone(),
                };
                Some((
                    view.game.id,
                    Wanted {
                        key: key_of(view)?,
                        run: how_to_run(&pc, view)?,
                        picture,
                        name,
                    },
                ))
            })
            .collect()
    })
    .await
}

fn key_of(view: &GameView) -> Option<String> {
    match (&view.game.source_app_id, view.game.source.as_str()) {
        (Some(app_id), source) if source != "scan" => Some(format!("{source}/{app_id}")),
        _ => Some(format!(
            "file/{}",
            path_key(view.primary_exe_path.as_deref()?)
        )),
    }
}

fn how_to_run(pc: &Pc, view: &GameView) -> Option<Run> {
    let store = Store::from_id(&view.game.source).filter(|_| !view.start_directly);
    let start = match store {
        Some(store) => store.start(
            pc,
            view.game.source_app_id.as_deref()?,
            Path::new(view.game.install_path.as_deref()?),
        )?,
        None => StartWith::OwnFile,
    };
    Some(match start {
        StartWith::Link(link) if link.starts_with("shell:") => {
            Run::Launcher(format!("explorer.exe {link}"))
        }
        StartWith::Link(link) => Run::Launcher(link),
        StartWith::Program { exe, args, .. } => {
            let mut line = vec![exe.to_string_lossy().into_owned()];
            line.extend(args);
            Run::Launcher(join_args(&line))
        }
        StartWith::OwnFile => {
            let exe = view.primary_exe_path.as_deref()?;
            let line = format!("\"{exe}\" {}", view.game.launch_args);
            let line = line.trim_end().to_string();
            // EA's games hand over to the EA app and close, which would end
            // the stream before the game appears.
            if store == Some(Store::Ea) {
                Run::Launcher(line)
            } else {
                let folder = view
                    .game
                    .working_dir
                    .clone()
                    .or_else(|| Path::new(exe).parent().map(|dir| dir.display().to_string()));
                Run::Program { line, folder }
            }
        }
    })
}

// --------------------------------------------------------------- updating

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Permission {
    /// In the background: never show a Windows prompt.
    Quiet,
    /// The user pressed the button that says administrator rights are needed.
    MayAsk,
}

/// Brings Sunshine up to date if that is possible without bothering anyone.
/// Does nothing at all until the user has shared a first game.
pub async fn update_quietly(state: &AppState) -> AppResult<()> {
    update(state, Permission::Quiet).await
}

/// The same, asking for administrator rights if they are needed.
pub async fn update_now(state: &AppState) -> AppResult<()> {
    update(state, Permission::MayAsk).await
}

async fn update(state: &AppState, permission: Permission) -> AppResult<()> {
    let _only_one = state.sunshine.lock().await;
    let games = wanted(state).await?;
    let nothing_shared = games.is_empty() && choices::linked_games(&state.pool).await?.is_empty();
    if nothing_shared {
        *note(state) = Note::default();
        return Ok(());
    }
    let Some(install) = installed().await? else {
        return match permission {
            Permission::Quiet => Ok(()),
            Permission::MayAsk => Err(AppError::user("Sunshine isn't installed on this PC.")),
        };
    };

    let result = change_list(state, &install, &games, permission).await;
    note(state).problem = result.as_ref().err().map(ToString::to_string);
    result
}

async fn change_list(
    state: &AppState,
    install: &Install,
    games: &[(i64, Wanted)],
    permission: Permission,
) -> AppResult<()> {
    let wanted: Vec<Wanted> = games.iter().map(|(_, wanted)| wanted.clone()).collect();

    if let Some(saved) = Drawer::SUNSHINE.load() {
        let trusted = queries::get_setting(&state.pool, choices::CERTIFICATE).await?;
        let connected = Api::sign_in(
            install.web_port(),
            &saved.username,
            &saved.password,
            trusted.as_deref(),
        )
        .await;
        match connected {
            Ok(api) => {
                through_api(state, install, &api, &wanted).await?;
                let apps = api.apps().await?;
                {
                    let mut note = note(state);
                    note.waiting = 0;
                    note.needs_restart = false;
                }
                return remember(state, games, &apps, "api").await;
            }
            // Its list can still be changed while it is not running.
            Err(ApiError::NotRunning) => {}
            Err(err) => return Err(err.into()),
        }
    }

    let (install_, scratch) = (install.clone(), state.app_data_dir.join("sunshine"));
    let backups = state.app_data_dir.join("sunshine-backups");
    let (apps, waiting, changed) = blocking(move || {
        let (whole, mut apps) = file::read(&install_.apps_file)?;
        let changes = plan::plan(&apps, &wanted);
        if changes.is_empty() {
            return Ok((apps, 0, false));
        }
        if permission == Permission::Quiet && !file::is_writable(&install_) {
            return Ok((apps, changes.len(), false));
        }
        let before = std::fs::read(&install_.apps_file)
            .map_err(|err| file::FileError::NotSaved(err.to_string()))?;
        file::back_up(&before, &backups, now_unix())
            .map_err(|err| file::FileError::NotSaved(format!("no backup could be made: {err}")))?;
        plan::apply(&mut apps, &changes);
        file::save(&install_, &file::compose(whole, apps.clone()), &scratch)?;
        Ok::<_, file::FileError>((apps, 0, true))
    })
    .await??;

    let running = {
        let install = install.clone();
        blocking(move || install.is_running()).await?
    };
    {
        let mut note = note(state);
        note.waiting = waiting;
        note.needs_restart = running && !install.notices_changes && (changed || note.needs_restart);
    }
    remember(state, games, &apps, "file").await
}

async fn through_api(
    state: &AppState,
    install: &Install,
    api: &Api,
    wanted: &[Wanted],
) -> AppResult<()> {
    let mut apps = api.apps().await?;
    let mut changes = plan::plan(&apps, wanted);
    if changes.is_empty() {
        // The list was changed in its file before, and Sunshine has not looked.
        let unread = note(state).needs_restart;
        if let Some(change) = plan::save_again(&apps).filter(|_| unread) {
            api.change(&change).await?;
        }
        return Ok(());
    }
    // Sunshine writes the file, but the copy of how it was is on us.
    let backups = state.app_data_dir.join("sunshine-backups");
    let (list, shown) = (install.apps_file.clone(), json!({"env": {}, "apps": apps}));
    blocking(move || {
        let before = std::fs::read(list).unwrap_or_else(|_| shown.to_string().into_bytes());
        file::back_up(&before, &backups, now_unix())
    })
    .await?
    .map_err(|err| {
        AppError::user(format!(
            "Sunshine's list was not changed, because no backup of it could be made: {err}"
        ))
    })?;

    // Additions do not care about positions. After any other change, positions
    // have shifted and the list has to be looked at again.
    let mut rounds = changes.len() + 5;
    while !changes.is_empty() {
        if rounds == 0 {
            return Err(AppError::user(
                "Sunshine did not keep the changes. Open its page and check its Applications.",
            ));
        }
        rounds -= 1;
        let additions = changes
            .iter()
            .take_while(|change| matches!(change, Change::Add(_)))
            .count();
        for change in &changes[..additions.max(1)] {
            api.change(change).await?;
        }
        apps = api.apps().await?;
        changes = plan::plan(&apps, wanted);
    }
    Ok(())
}

async fn remember(
    state: &AppState,
    games: &[(i64, Wanted)],
    apps: &[Value],
    written_by: &str,
) -> AppResult<()> {
    let listed: Vec<(i64, String)> = games
        .iter()
        .filter(|(_, wanted)| plan::is_listed(apps, wanted))
        .map(|(id, wanted)| (*id, wanted.name.clone()))
        .collect();
    choices::set_linked(&state.pool, &listed, written_by).await
}

// --------------------------------------------------------------- the user

pub async fn sign_in(state: &AppState, username: &str, password: &str) -> AppResult<()> {
    if username.trim().is_empty() || password.is_empty() {
        return Err(AppError::user(
            "Enter the user name and password you use on Sunshine's page.",
        ));
    }
    let install = required().await?;
    let api = Api::sign_in(install.web_port(), username.trim(), password, None).await?;
    Drawer::SUNSHINE
        .save(&SignIn {
            username: username.trim().to_string(),
            password: password.to_string(),
        })
        .map_err(|err| {
            AppError::user(format!("Windows could not store the sign-in safely: {err}"))
        })?;
    queries::set_setting(&state.pool, choices::CERTIFICATE, api.certificate()).await?;
    note(state).problem = None;
    update_quietly(state).await
}

pub async fn sign_out(state: &AppState) -> AppResult<()> {
    Drawer::SUNSHINE.forget();
    note(state).problem = None;
    queries::set_setting(&state.pool, choices::CERTIFICATE, "").await
}

/// Closing takes Sunshine a moment. Starting takes longer, because it tries out
/// the graphics card first.
const TIME_TO_CLOSE: Duration = Duration::from_secs(15);
const TIME_TO_START: Duration = Duration::from_secs(60);

async fn wait_for(install: &Install, running: bool, patience: Duration) -> AppResult<bool> {
    let end = Instant::now() + patience;
    loop {
        let install = install.clone();
        if blocking(move || install.is_running()).await? == running {
            return Ok(true);
        }
        if Instant::now() >= end {
            return Ok(false);
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
}

/// Only ever called after the user agreed to it in the window. Finishes when
/// Sunshine is back.
pub async fn restart(state: &AppState) -> AppResult<()> {
    let install = required().await?;
    let mut done = false;
    if let Some(saved) = Drawer::SUNSHINE.load() {
        let trusted = queries::get_setting(&state.pool, choices::CERTIFICATE).await?;
        let port = install.web_port();
        if let Ok(api) =
            Api::sign_in(port, &saved.username, &saved.password, trusted.as_deref()).await
        {
            api.restart().await?;
            done = wait_for(&install, false, TIME_TO_CLOSE).await?;
            if !done {
                return Err(AppError::user(
                    "Sunshine was asked to restart, but it is still busy. Close its page in your browser if it is open, and try again.",
                ));
            }
        }
    }
    if !done {
        if !install.has_service {
            return Err(AppError::user(
                "This copy of Sunshine runs as a normal program. Close it from the notification area and open it again.",
            ));
        }
        blocking(file::restart).await??;
    }
    if !wait_for(&install, true, TIME_TO_START).await? {
        return Err(AppError::user(
            "Sunshine closed and has not come back yet. Give it another minute, or open it from the Start menu.",
        ));
    }
    note(state).needs_restart = false;
    Ok(())
}

pub async fn open_sunshine() -> AppResult<()> {
    let install = required().await?;
    blocking(move || {
        if install.is_running() {
            launcher::open(&install.web_page(), "")
        } else {
            launcher::open(&install.exe.to_string_lossy(), "")
        }
    })
    .await?
    .map_err(AppError::from)
}

pub async fn open_moonlight() -> AppResult<()> {
    blocking(|| {
        moonlight::find(&Pc::this_one())
            .ok_or_else(|| AppError::user("Moonlight isn't installed on this PC."))
            .and_then(|exe| Ok(launcher::open(&exe.to_string_lossy(), "")?))
    })
    .await?
}
