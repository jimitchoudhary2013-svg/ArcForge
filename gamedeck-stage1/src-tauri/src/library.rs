//! Keeping the library up to date by itself.
//!
//! Runs in the background: shortly after Galideck opens, when its window is
//! used again after a while, and every so often while it sits in the
//! notification area. Never while a game is being played.

use crate::art::{self, Kind};
use crate::error::{AppError, AppResult};
use crate::finder::{self, Candidate};
use crate::pc::Pc;
use crate::queries::{self, imports, imports::Import};
use crate::state::AppState;
use crate::stores::{self, FoundGame, Picture, StartWith, Store};
use crate::util::{dir_size, pretty_path};
use serde::Serialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};

pub const AUTOMATIC: &str = "find_games_automatically";
pub const DOWNLOAD_ART: &str = "download_covers";
const SKIPPED_STORES: &str = "skipped_launchers";

/// Coming back to the window sooner than this does not start another search.
const REST: Duration = Duration::from_secs(3 * 60);
const BACKGROUND_EVERY: Duration = Duration::from_secs(20 * 60);
/// How often the window is told to redraw while details trickle in.
const REDRAW_EVERY: Duration = Duration::from_millis(1500);
/// Enough for the largest games, and a stop for a folder that never ends.
const MAX_FILES: usize = 600_000;

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    pub running: bool,
    /// What is happening, as a sentence.
    pub label: String,
    pub done: usize,
    /// 0 when it cannot be known.
    pub total: usize,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub added: usize,
    pub returned: usize,
    pub gone: usize,
    /// Things that went wrong and what to do about them.
    pub problems: Vec<String>,
    pub stopped: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Launcher {
    pub id: String,
    pub name: String,
    pub installed: bool,
    /// Its games are added automatically.
    pub included: bool,
    pub icon_path: Option<String>,
}

// ------------------------------------------------------------- when to look

/// Starts the search that runs on its own. Call once.
pub fn keep_up_to_date(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        // Let the window appear first.
        tokio::time::sleep(Duration::from_millis(1200)).await;
        loop {
            look_if_due(&app, Duration::ZERO).await;
            tokio::time::sleep(BACKGROUND_EVERY).await;
        }
    });
}

/// The window was brought to the front: perhaps something was just installed.
pub fn window_focused(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move { look_if_due(&app, REST).await });
}

async fn look_if_due(app: &AppHandle, rest: Duration) {
    let state = app.state::<AppState>();
    let due = {
        let last = state.scan.last.lock().unwrap_or_else(|e| e.into_inner());
        // The very first search belongs to `keep_up_to_date`.
        last.as_ref()
            .map_or(rest.is_zero(), |(when, _)| when.elapsed() >= rest)
    };
    let automatic = queries::is_on(&state.pool, AUTOMATIC, true)
        .await
        .unwrap_or(true);
    let playing = !state.running.lock().await.is_empty();
    if !due || !automatic || playing {
        return;
    }
    if let Err(err) = look(app, false).await {
        eprintln!("the background search failed: {err}");
    }
}

// ---------------------------------------------------------------- the search

/// Looks for games everywhere. `asked`: the user pressed the button, so a
/// search that is already running is waited for instead of skipped.
pub async fn look(app: &AppHandle, asked: bool) -> AppResult<Report> {
    let state = app.state::<AppState>();
    let _busy = match state.scan.busy.try_lock() {
        Ok(busy) => busy,
        Err(_) if asked => {
            let _finished = state.scan.busy.lock().await;
            let last = state.scan.last.lock().unwrap_or_else(|e| e.into_inner());
            return Ok(last
                .as_ref()
                .map(|(_, report)| report.clone())
                .unwrap_or_default());
        }
        Err(_) => return Ok(Report::default()),
    };
    state.scan.stop.store(false, Ordering::SeqCst);

    let search = Search {
        app,
        state: &state,
        redrawn: std::sync::Mutex::new(Instant::now()),
    };
    let result = search.run().await;
    search.show(false, "", 0, 0);
    let _ = app.emit("library-changed", ());

    let mut report = result?;
    report.stopped = search.stopped();
    *state.scan.last.lock().unwrap_or_else(|e| e.into_inner()) =
        Some((Instant::now(), report.clone()));
    let _ = app.emit("search-finished", report.clone());
    Ok(report)
}

struct Search<'a> {
    app: &'a AppHandle,
    state: &'a AppState,
    redrawn: std::sync::Mutex<Instant>,
}

impl Search<'_> {
    fn stopped(&self) -> bool {
        self.state.scan.stop.load(Ordering::SeqCst)
    }

    fn show(&self, running: bool, label: &str, done: usize, total: usize) {
        let progress = Progress {
            running,
            label: label.to_string(),
            done,
            total,
        };
        *self
            .state
            .scan
            .progress
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = progress.clone();
        let _ = self.app.emit("search-progress", progress);
    }

    /// Tells the window there is something new, but not a hundred times.
    fn redraw(&self) {
        let mut last = self.redrawn.lock().unwrap_or_else(|e| e.into_inner());
        if last.elapsed() >= REDRAW_EVERY {
            *last = Instant::now();
            let _ = self.app.emit("library-changed", ());
        }
    }

    async fn run(&self) -> AppResult<Report> {
        let pool = &self.state.pool;
        let mut report = Report::default();
        let mut pictures: Vec<(i64, FoundGame)> = Vec::new();

        let skipped = skipped(pool).await?;
        let total = Store::ALL.len();
        for (index, store) in Store::ALL.into_iter().enumerate() {
            if self.stopped() || skipped.contains(&store.id().to_string()) {
                continue;
            }
            self.show(true, &format!("Checking {}", store.name()), index, total);
            let (installed, found) = blocking(move || {
                let pc = Pc::this_one();
                (store.launcher(&pc).is_some(), stores::scan(store, &pc))
            })
            .await?;
            let found = match found {
                Ok(found) => found,
                Err(reason) => {
                    report.problems.push(format!(
                        "{}'s list of games could not be read. Open {0} once and try again. ({reason})",
                        store.name()
                    ));
                    continue;
                }
            };
            if found.unreadable > 0 {
                report.problems.push(format!(
                    "{} {} from {} could not be read and may be missing. Restarting {2} usually fixes that.",
                    found.unreadable,
                    if found.unreadable == 1 { "game" } else { "games" },
                    store.name()
                ));
            }
            let games: Vec<Import> = found.games.iter().map(to_import).collect();
            // Without its launcher, or with parts unreadable, a missing game
            // may simply not have been seen.
            let complete = installed && found.unreadable == 0;
            let imported = imports::import(pool, store.id(), &games, complete).await?;
            report.added += imported.added.len();
            report.returned += imported.returned;
            report.gone += imported.gone;
            pictures.extend(
                found
                    .games
                    .into_iter()
                    .filter_map(|game| Some((*imported.ids.get(&game.app_id)?, game))),
            );
        }
        let _ = self.app.emit("library-changed", ());

        self.folders(&mut report).await?;
        self.programs().await?;
        self.pictures(pictures).await?;
        self.icons().await?;
        self.sizes().await?;
        if !self.stopped() {
            self.show(true, "Updating Sunshine", 0, 0);
            if let Err(err) = crate::streaming::update_quietly(self.state).await {
                report.problems.push(err.to_string());
            }
            let (covers, heroes) = imports::art_in_use(pool).await?;
            blocking(move || {
                art::tidy(Kind::Cover, &covers);
                art::tidy(Kind::Hero, &heroes);
            })
            .await?;
        }
        Ok(report)
    }

    async fn folders(&self, report: &mut Report) -> AppResult<()> {
        let folders = queries::list_scan_folders(&self.state.pool).await?;
        for folder in folders.into_iter().filter(|folder| folder.enabled) {
            if self.stopped() {
                return Ok(());
            }
            let root = PathBuf::from(&folder.path);
            if !root.is_dir() {
                report.problems.push(format!(
                    "{} was not found. If it is on another drive, connect it. If it is gone, remove it in Settings.",
                    folder.path
                ));
                continue;
            }
            if let Err(err) = std::fs::read_dir(&root) {
                report.problems.push(format!(
                    "Windows won't let Galideck look inside {}. Open the folder's properties and check its permissions. ({err})",
                    folder.path
                ));
                continue;
            }
            let label = format!("Looking in {}", folder.path);
            self.show(true, &label, 0, 0);
            let app = self.app.clone();
            let found = blocking(move || {
                let state = app.state::<AppState>();
                let stop = || state.scan.stop.load(Ordering::SeqCst);
                let mut last = Instant::now();
                finder::scan_folder(
                    &root,
                    folder.max_depth as usize,
                    &stop,
                    &mut |done, total| {
                        if last.elapsed() > Duration::from_millis(100) || done == total {
                            last = Instant::now();
                            let progress = Progress {
                                running: true,
                                label: label.clone(),
                                done,
                                total,
                            };
                            *state
                                .scan
                                .progress
                                .lock()
                                .unwrap_or_else(|e| e.into_inner()) = progress.clone();
                            let _ = app.emit("search-progress", progress);
                        }
                    },
                )
            })
            .await?;
            if self.stopped() {
                return Ok(());
            }
            let games: Vec<Import> = found
                .into_iter()
                .map(|game| {
                    let place = if game.loose {
                        game.candidates[0].path.clone()
                    } else {
                        game.folder.clone()
                    };
                    Import {
                        app_id: imports::path_key(&pretty_path(&place)),
                        title: game.title,
                        folder: (!game.loose).then(|| pretty_path(&game.folder)),
                        size: game.loose.then(|| game.candidates[0].size),
                        programs: game.candidates,
                        ..Default::default()
                    }
                })
                .collect();
            // Never "complete": a drive may just be unplugged.
            let imported = imports::import(&self.state.pool, "scan", &games, false).await?;
            report.added += imported.added.len();
            let _ = self.app.emit("library-changed", ());
        }
        Ok(())
    }

    /// Steam and a few others do not say which file starts a game. It is needed
    /// for the icon, for starting without the launcher, and to recognise it.
    async fn programs(&self) -> AppResult<()> {
        let unfinished = imports::without_programs(&self.state.pool).await?;
        let tried = |id: i64| {
            let mut tried = self
                .state
                .scan
                .no_programs
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            !tried.insert(id)
        };
        let unfinished: Vec<_> = unfinished
            .into_iter()
            .filter(|game| !tried(game.id))
            .collect();
        for (index, game) in unfinished.iter().enumerate() {
            if self.stopped() {
                return Ok(());
            }
            self.show(
                true,
                &format!("Getting to know {}", game.title),
                index,
                unfinished.len(),
            );
            let (title, folder) = (game.title.clone(), PathBuf::from(&game.install_path));
            let programs: Vec<Candidate> =
                blocking(move || finder::candidates(&title, &folder)).await?;
            if !programs.is_empty() {
                imports::add_programs(&self.state.pool, game.id, &programs).await?;
                self.redraw();
            }
        }
        Ok(())
    }

    async fn pictures(&self, games: Vec<(i64, FoundGame)>) -> AppResult<()> {
        let pool = &self.state.pool;
        let online = queries::is_on(pool, DOWNLOAD_ART, true).await?;
        let client = online.then(art::web_client).flatten();
        let have = imports::art_state(pool).await?;

        let mut missing: Vec<(i64, String, Kind, Vec<Picture>)> = Vec::new();
        for (id, game) in games {
            let (cover, hero) = have.get(&id).copied().unwrap_or((true, true));
            if !cover && !game.cover.is_empty() {
                missing.push((id, game.title.clone(), Kind::Cover, game.cover));
            }
            if !hero && !game.hero.is_empty() {
                missing.push((id, game.title, Kind::Hero, game.hero));
            }
        }
        // Covers first: they are what the library shows.
        missing.sort_by_key(|(_, _, kind, _)| *kind == Kind::Hero);

        let total = missing.len();
        for (index, (id, title, kind, choices)) in missing.into_iter().enumerate() {
            if self.stopped() {
                return Ok(());
            }
            self.show(true, &format!("Getting artwork for {title}"), index, total);
            for choice in choices {
                if let Some(path) = self.picture(kind, choice, client.as_ref()).await? {
                    imports::fill_art(pool, id, kind, &path.display().to_string()).await?;
                    self.redraw();
                    break;
                }
            }
        }
        Ok(())
    }

    async fn picture(
        &self,
        kind: Kind,
        from: Picture,
        client: Option<&reqwest::Client>,
    ) -> AppResult<Option<PathBuf>> {
        let bytes = match from {
            Picture::File(path) => {
                return blocking(move || {
                    art::read_file(&path)
                        .and_then(|bytes| art::save(kind, &bytes))
                        .ok()
                })
                .await;
            }
            Picture::Web(url) => {
                let known_bad = |url: &str| {
                    let bad = self
                        .state
                        .scan
                        .no_picture
                        .lock()
                        .unwrap_or_else(|e| e.into_inner());
                    bad.contains(url)
                };
                let Some(client) = client.filter(|_| !known_bad(&url)) else {
                    return Ok(None);
                };
                match art::download(client, &url).await {
                    Ok(bytes) => bytes,
                    Err(_) => {
                        self.state
                            .scan
                            .no_picture
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .insert(url);
                        return Ok(None);
                    }
                }
            }
        };
        blocking(move || art::save(kind, &bytes).ok()).await
    }

    async fn icons(&self) -> AppResult<()> {
        if cfg!(not(windows)) {
            return Ok(());
        }
        let games = queries::list_games(&self.state.pool, true).await?;
        let wanted: Vec<(i64, String)> = games
            .into_iter()
            .filter(|view| view.icon_path.is_none() && view.exe_exists)
            .filter_map(|view| Some((view.game.id, view.primary_exe_path?)))
            .filter(|(id, _)| {
                let mut tried = self
                    .state
                    .scan
                    .no_icon
                    .lock()
                    .unwrap_or_else(|e| e.into_inner());
                tried.insert(*id)
            })
            .collect();
        if wanted.is_empty() {
            return Ok(());
        }
        self.show(true, "Reading icons", 0, 0);
        blocking(move || {
            for (id, exe) in wanted {
                art::save_game_icon(id, Path::new(&exe));
            }
        })
        .await
    }

    async fn sizes(&self) -> AppResult<()> {
        let unfinished = imports::without_size(&self.state.pool).await?;
        for (index, game) in unfinished.iter().enumerate() {
            // Reading a whole game off a slow disk should not compete with
            // someone who has started playing in the meantime.
            if self.stopped() || !self.state.running.lock().await.is_empty() {
                return Ok(());
            }
            self.show(
                true,
                &format!("Measuring {}", game.title),
                index,
                unfinished.len(),
            );
            let folder = PathBuf::from(&game.install_path);
            if let Some(size) = blocking(move || dir_size(&folder, MAX_FILES)).await? {
                imports::set_size(&self.state.pool, game.id, size).await?;
                self.redraw();
            }
        }
        Ok(())
    }
}

/// File work, off the threads that keep the window responsive.
pub async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
) -> AppResult<T> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|_| AppError::user("Something went wrong while reading files. Try again."))
}

fn to_import(game: &FoundGame) -> Import {
    let programs = game
        .exe
        .iter()
        .map(|exe| Candidate {
            path: exe.clone(),
            size: std::fs::metadata(exe).map_or(0, |meta| meta.len() as i64),
            score: 100.0,
            reason: "Named by the launcher".to_string(),
        })
        .collect();
    Import {
        app_id: game.app_id.clone(),
        title: game.title.clone(),
        folder: Some(pretty_path(&game.folder)),
        size: game.size,
        programs,
        args: game.args.clone(),
        working_dir: game.working_dir.as_deref().map(pretty_path),
        last_played: game.last_played,
    }
}

// ------------------------------------------------------------- launchers

async fn skipped(pool: &sqlx::SqlitePool) -> AppResult<Vec<String>> {
    Ok(queries::get_setting(pool, SKIPPED_STORES)
        .await?
        .and_then(|json| serde_json::from_str(&json).ok())
        .unwrap_or_default())
}

pub async fn include(pool: &sqlx::SqlitePool, store: Store, included: bool) -> AppResult<()> {
    let mut list = skipped(pool).await?;
    list.retain(|id| id != store.id());
    if !included {
        list.push(store.id().to_string());
    }
    queries::set_setting(pool, SKIPPED_STORES, &serde_json::to_string(&list)?).await
}

pub async fn launchers(pool: &sqlx::SqlitePool) -> AppResult<Vec<Launcher>> {
    let skipped = skipped(pool).await?;
    let found: HashMap<&'static str, bool> = blocking(|| {
        let pc = Pc::this_one();
        Store::ALL
            .into_iter()
            .map(|store| {
                let launcher = store.launcher(&pc);
                if let Some(StartWith::Program { exe, .. }) = &launcher {
                    if art::launcher_icon(store.id()).is_none() {
                        art::save_launcher_icon(store.id(), exe);
                    }
                }
                (store.id(), launcher.is_some())
            })
            .collect()
    })
    .await?;
    Ok(Store::ALL
        .into_iter()
        .map(|store| Launcher {
            id: store.id().to_string(),
            name: store.name().to_string(),
            installed: found.get(store.id()).copied().unwrap_or(false),
            included: !skipped.contains(&store.id().to_string()),
            icon_path: art::launcher_icon(store.id()).map(|path| path.display().to_string()),
        })
        .collect())
}

/// Folders that look like someone keeps games in them.
pub fn suggested_folders(pc: &Pc) -> Vec<String> {
    const NAMES: &[&str] = &["Games", "My Games", "PC Games"];
    pc.drives
        .iter()
        .flat_map(|drive| NAMES.iter().map(move |name| drive.join(name)))
        .filter(|folder| folder.is_dir())
        .map(|folder| folder.display().to_string())
        .collect()
}
