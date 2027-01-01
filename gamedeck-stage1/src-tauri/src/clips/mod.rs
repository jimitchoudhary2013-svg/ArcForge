//! Radium Clips: while a game runs, the last few seconds are kept ready, and
//! a key press saves them. Everything stays on this PC.

// Elsewhere there is nothing to record with, only the parts that can be tested.
#![cfg_attr(not(windows), allow(dead_code))]

mod buffer;
pub mod commands;
mod library;
mod mp4;
mod settings;

#[cfg(windows)]
mod win;
#[cfg(windows)]
use win as platform;

#[cfg(not(windows))]
mod other;
#[cfg(not(windows))]
use other as platform;

use crate::queries::imports;
use crate::state::AppState;
use crate::util::now_unix;
use library::{Clip, Library};
use serde::Serialize;
pub use settings::Settings;
use std::collections::{HashSet, VecDeque};
use std::fs;
use std::io::BufWriter;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};

/// Where the settings are kept in the library's own settings table.
pub const SETTING: &str = "clips";

pub type SharedRing = Arc<Mutex<buffer::Ring>>;

pub fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

static NOTES: Mutex<VecDeque<String>> = Mutex::new(VecDeque::new());

/// Remembers what the recorder did, for the report a person can copy when
/// clips don't work. Kept in memory only; nothing is sent anywhere.
pub fn note(text: impl Into<String>) {
    let text = text.into();
    eprintln!("clips: {text}");
    let mut notes = lock(&NOTES);
    let line = format!("{}  {text}", platform::local_stamp());
    // The same thing over and over would push out what led up to it.
    if notes.back().is_some_and(|last| last.ends_with(&text)) {
        return;
    }
    if notes.len() >= 80 {
        notes.pop_front();
    }
    notes.push_back(line);
}

/// What the recorder ended up using.
#[derive(Clone)]
pub struct Encoding {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub header: Vec<u8>,
    pub encoder: String,
    /// The graphics card is doing the compressing, not the processor.
    pub hardware: bool,
    /// Rate and channels, when there is sound.
    pub audio: Option<(u32, u16)>,
    pub sound_problem: Option<String>,
}

/// Why a recorder stopped by itself.
#[derive(Debug, Clone)]
pub enum Ended {
    /// The window closed or changed size: look again.
    LookAgain,
    Failed(String),
}

#[derive(Debug, Clone, Serialize, PartialEq, Default)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum Status {
    #[default]
    Off,
    /// On, with no game to record.
    Waiting,
    #[serde(rename_all = "camelCase")]
    Starting {
        game: String,
    },
    #[serde(rename_all = "camelCase")]
    Recording {
        game: String,
        width: u32,
        height: u32,
        fps: u32,
        encoder: String,
        hardware: bool,
        sound: bool,
        sound_problem: Option<String>,
    },
    Problem {
        message: String,
    },
}

#[derive(Default)]
struct Live {
    settings: Settings,
    status: Status,
    hotkey_taken: bool,
}

pub struct Clips {
    live: Mutex<Live>,
    library: Mutex<Library>,
    default_folder: PathBuf,
    /// The button in the window was pressed.
    asked: AtomicBool,
}

impl Clips {
    pub fn new(data_dir: &Path, videos: Option<PathBuf>, saved: Option<String>) -> Self {
        let settings = saved
            .and_then(|text| serde_json::from_str::<Settings>(&text).ok())
            .filter(|settings| settings.check().is_ok())
            .map(Settings::brought_up_to_date)
            .unwrap_or_default();
        Self {
            live: Mutex::new(Live {
                settings,
                ..Live::default()
            }),
            library: Mutex::new(Library::open(data_dir.join("clips.json"))),
            default_folder: videos
                .unwrap_or_else(|| data_dir.to_path_buf())
                .join("Radium"),
            asked: AtomicBool::new(false),
        }
    }

    pub fn folder(&self) -> PathBuf {
        let chosen = lock(&self.live).settings.folder.clone();
        if chosen.is_empty() {
            self.default_folder.clone()
        } else {
            PathBuf::from(chosen)
        }
    }

    fn set_status(&self, app: &AppHandle, status: Status) {
        let changed = {
            let mut live = lock(&self.live);
            let changed = live.status != status;
            live.status = status;
            changed
        };
        if changed {
            note(format!("{:?}", lock(&self.live).status));
            let _ = app.emit("clips-changed", ());
        }
    }
}

struct Session {
    game_id: i64,
    game: String,
    window: platform::Window,
    recorder: platform::Recorder,
    ring: SharedRing,
    settings: Settings,
}

#[derive(Clone)]
struct Game {
    id: i64,
    title: String,
    pids: HashSet<u32>,
    /// Set for a game that was not started from here.
    window: Option<platform::Window>,
}

/// The game being played now. Finding its processes means listing every one
/// on the PC, so that is only done while its window is still being looked for.
fn current_game(app: &AppHandle, with_processes: bool) -> Option<Game> {
    let state = app.state::<AppState>();
    let mut running = state.running.blocking_lock();
    let (&id, entry) = running
        .iter_mut()
        .filter(|(_, entry)| !entry.waiting && !entry.starting)
        .max_by_key(|(_, entry)| entry.started_at)?;
    Some(Game {
        id,
        title: entry.title.clone(),
        pids: if with_processes {
            entry.game.pids()
        } else {
            HashSet::new()
        },
        window: None,
    })
}

/// A game from the library that is in front but was started some other way,
/// like straight from Steam.
fn game_in_front(app: &AppHandle, no_game: &mut Option<(u32, Instant)>) -> Option<Game> {
    const ASK_AGAIN_AFTER: Duration = Duration::from_secs(5);
    let front = platform::front_window()?;
    // Most of the day this is a browser; no need to keep looking it up.
    if no_game.is_some_and(|(pid, when)| pid == front.pid && when.elapsed() < ASK_AGAIN_AFTER) {
        return None;
    }
    *no_game = Some((front.pid, Instant::now()));
    let state = app.state::<AppState>();
    let owner = tauri::async_runtime::block_on(imports::game_of_program(
        &state.pool,
        &front.program.to_string_lossy(),
    ))
    .ok()??;
    // A searched folder can hold programs that are no game at all, so those
    // have to look like one.
    if owner.source == "scan" && !platform::fills_screen(front.window) {
        return None;
    }
    Some(Game {
        id: owner.id,
        title: owner.title,
        pids: HashSet::from([front.pid]),
        window: Some(front.window),
    })
}

/// Lives on its own thread for as long as Radium does.
pub fn run(app: AppHandle, clips: Arc<Clips>) {
    if !platform::SUPPORTED {
        return;
    }
    std::thread::spawn(move || {
        const TICK: Duration = Duration::from_millis(40);
        const LOOK_EVERY: Duration = Duration::from_millis(750);
        const RETRY_AFTER: Duration = Duration::from_secs(10);
        /// How often to check that the window being recorded is still the one.
        const WINDOW_EVERY: Duration = Duration::from_secs(4);

        let mut session: Option<Session> = None;
        let mut hotkey: Option<(String, platform::Hotkey)> = None;
        let mut looked = Instant::now() - LOOK_EVERY;
        let mut failed: Option<(i64, Instant, Settings)> = None;
        let mut outside: Option<Game> = None;
        let mut no_game = None;
        let mut window_checked = Instant::now();

        loop {
            std::thread::sleep(TICK);

            let pressed = hotkey.as_mut().is_some_and(|(_, key)| key.pressed());
            let asked = clips.asked.swap(false, Ordering::SeqCst);
            if pressed || asked {
                note(if pressed {
                    "key pressed"
                } else {
                    "button pressed"
                });
                match session.as_ref() {
                    Some(session) => save(&app, &clips, session),
                    None => nothing_to_save(&app),
                }
            }
            if looked.elapsed() < LOOK_EVERY {
                continue;
            }
            looked = Instant::now();

            let settings = lock(&clips.live).settings.clone();
            let game = if settings.on {
                let check_window = session.is_none() || window_checked.elapsed() > WINDOW_EVERY;
                match current_game(&app, check_window) {
                    Some(game) => {
                        outside = None;
                        Some(game)
                    }
                    None => {
                        // Going to another window for a moment is not the end.
                        if !outside
                            .as_ref()
                            .and_then(|game| game.window)
                            .is_some_and(platform::exists)
                        {
                            outside = game_in_front(&app, &mut no_game);
                        }
                        outside.clone()
                    }
                }
            } else {
                outside = None;
                None
            };

            // The key is only taken while there is something it could save.
            match (&game, &hotkey) {
                (None, Some(_)) => hotkey = None,
                (Some(_), current) if current.as_ref().map(|k| &k.0) != Some(&settings.hotkey) => {
                    // The old key has to be let go before a new one is taken.
                    drop(hotkey.take());
                    hotkey = platform::Hotkey::register(&settings.hotkey)
                        .map(|key| (settings.hotkey.clone(), key));
                    let taken = hotkey.as_ref().is_some_and(|(_, key)| key.shared());
                    if taken {
                        note(format!(
                            "{} also belongs to another program",
                            settings.hotkey
                        ));
                    }
                    if lock(&clips.live).hotkey_taken != taken {
                        lock(&clips.live).hotkey_taken = taken;
                        let _ = app.emit("clips-changed", ());
                    }
                }
                _ => {}
            }

            let Some(game) = game else {
                session = None;
                failed = None;
                clips.set_status(
                    &app,
                    if settings.on {
                        Status::Waiting
                    } else {
                        Status::Off
                    },
                );
                continue;
            };

            // A different game or different settings mean starting over.
            if session
                .as_ref()
                .is_some_and(|s| s.game_id != game.id || s.settings != settings)
            {
                session = None;
                continue;
            }

            if let Some(running) = session.as_ref() {
                match running.recorder.ended() {
                    None if !game.pids.is_empty()
                        && window_checked.elapsed() > WINDOW_EVERY
                        && {
                            window_checked = Instant::now();
                            platform::better_window(running.window, &game.pids)
                        } =>
                    {
                        // A launcher's window came first; the game is here now.
                        note("the game opened a larger window");
                        session = None;
                    }
                    None => {
                        if let Some(encoding) = running.recorder.encoding() {
                            clips.set_status(
                                &app,
                                Status::Recording {
                                    game: running.game.clone(),
                                    width: encoding.width,
                                    height: encoding.height,
                                    fps: encoding.fps,
                                    encoder: encoding.encoder,
                                    hardware: encoding.hardware,
                                    sound: encoding.audio.is_some(),
                                    sound_problem: encoding.sound_problem,
                                },
                            );
                        }
                    }
                    Some(Ended::LookAgain) => session = None,
                    Some(Ended::Failed(message)) => {
                        note(format!("recording stopped: {message}"));
                        failed = Some((game.id, Instant::now(), settings.clone()));
                        session = None;
                        clips.set_status(&app, Status::Problem { message });
                    }
                }
                continue;
            }

            if failed.as_ref().is_some_and(|(id, when, with)| {
                *id == game.id && when.elapsed() < RETRY_AFTER && *with == settings
            }) {
                continue;
            }
            let found = platform::find_window(&game.pids).or(game.window);
            let Some(window) = found else {
                clips.set_status(&app, Status::Starting { game: game.title });
                continue;
            };
            let ring = Arc::new(Mutex::new(buffer::Ring::new(settings.seconds)));
            match platform::Recorder::start(window, &settings, ring.clone()) {
                Ok(recorder) => {
                    failed = None;
                    window_checked = Instant::now();
                    clips.set_status(
                        &app,
                        Status::Starting {
                            game: game.title.clone(),
                        },
                    );
                    session = Some(Session {
                        game_id: game.id,
                        game: game.title,
                        window,
                        recorder,
                        ring,
                        settings,
                    });
                }
                Err(message) => {
                    note(format!("could not record: {message}"));
                    failed = Some((game.id, Instant::now(), settings));
                    clips.set_status(&app, Status::Problem { message });
                }
            }
        }
    });
}

fn nothing_to_save(app: &AppHandle) {
    platform::confirm(false);
    let _ = app.emit(
        "clip-failed",
        "Nothing is being recorded yet, so there is no clip to save. The Clips page says what it is waiting for.",
    );
}

/// Takes a copy of the buffer and writes it out on another thread, so neither
/// the game nor the recording waits for the disk.
fn save(app: &AppHandle, clips: &Arc<Clips>, session: &Session) {
    let Some(encoding) = session.recorder.encoding() else {
        nothing_to_save(app);
        return;
    };
    let (mut frames, mut sounds) = lock(&session.ring).snapshot();
    // The buffer holds a little more than asked so it can start cleanly.
    let wanted = i64::from(session.settings.seconds) * buffer::SECOND;
    if let Some(end) = frames.last().map(|f| f.time) {
        let from = frames
            .iter()
            .rposition(|f| f.key && f.time <= end - wanted)
            .unwrap_or(0);
        frames.drain(..from);
        let start = frames[0].time;
        sounds.retain(|sound| sound.time >= start && sound.time <= end);
    }

    let app = app.clone();
    let clips = clips.clone();
    let game = session.game.clone();
    let limit = session.settings.limit();
    std::thread::spawn(move || {
        match write_clip(&clips, &game, limit, &encoding, &frames, &sounds) {
            Ok(clip) => {
                note(format!(
                    "saved {:.1} seconds, {} bytes",
                    clip.seconds, clip.size
                ));
                platform::confirm(true);
                let _ = app.emit("clip-saved", clip);
                let _ = app.emit("clips-changed", ());
            }
            Err(message) => {
                note(format!("not saved: {message}"));
                platform::confirm(false);
                let _ = app.emit("clip-failed", message);
            }
        }
    });
}

fn write_clip(
    clips: &Clips,
    game: &str,
    limit: u64,
    encoding: &Encoding,
    frames: &[buffer::Frame],
    sounds: &[buffer::Sound],
) -> Result<Clip, String> {
    if frames.len() < 2 {
        return Err("There is nothing to save yet. Try again in a moment.".into());
    }
    let size: u64 = frames.iter().map(|f| f.data.len() as u64).sum::<u64>()
        + sounds.iter().map(|s| s.data.len() as u64).sum::<u64>();
    if lock(&clips.library).used() + size > limit {
        return Err("Your clips have reached the space limit. Delete some or raise the limit on the Clips page.".into());
    }
    let folder = clips.folder();
    let failed =
        |err: std::io::Error| format!("The clip could not be saved to {}: {err}", folder.display());
    fs::create_dir_all(&folder).map_err(failed)?;
    // Leave the drive some room to breathe.
    if platform::free_space(&folder).is_some_and(|free| free < size + 500 * 1024 * 1024) {
        return Err("The drive is almost full, so the clip was not saved.".into());
    }

    let stamp = platform::local_stamp();
    let path = library::free_path(&folder, &format!("{game} {stamp}"));
    let part = path.with_extension("part");
    let video = mp4::Video {
        width: encoding.width,
        height: encoding.height,
        fps: encoding.fps,
        header: encoding.header.clone(),
    };
    let audio = encoding
        .audio
        .map(|(rate, channels)| mp4::Audio { rate, channels });
    let written = fs::File::create(&part)
        .and_then(|file| {
            let mut out = BufWriter::new(file);
            mp4::write(&mut out, &video, frames, audio.as_ref(), sounds)
        })
        .and_then(|()| fs::rename(&part, &path));
    if let Err(err) = written {
        let _ = fs::remove_file(&part);
        return Err(failed(err));
    }

    let name = path
        .file_stem()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let clip = Clip {
        id: format!("{}-{name}", now_unix()),
        size: fs::metadata(&path).map_or(size, |m| m.len()),
        path: path.to_string_lossy().into_owned(),
        name,
        game: game.to_string(),
        created: now_unix(),
        seconds: mp4::length_of(frames, encoding.fps),
        width: encoding.width,
        height: encoding.height,
        favourite: false,
    };
    lock(&clips.library)
        .add(clip.clone())
        .map_err(|err| format!("The clip was saved, but the list could not be updated: {err}"))?;
    Ok(clip)
}
