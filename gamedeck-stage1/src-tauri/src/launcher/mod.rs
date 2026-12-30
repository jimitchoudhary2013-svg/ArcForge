//! Starting games and following them until every process they own is gone.
//!
//! This module knows nothing about Tauri or the database, so it can be tested
//! on its own against real processes (see `tests/launcher.rs`).

mod scan;

#[cfg(windows)]
mod win;
#[cfg(windows)]
use win as platform;
#[cfg(windows)]
#[allow(unused_imports)]
pub use win::run_elevated_and_wait;

#[cfg(not(windows))]
mod other;
#[cfg(not(windows))]
use other as platform;

#[allow(unused_imports)]
pub use scan::count_running;
use scan::GameScanner;
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Debug, Clone)]
pub struct SpawnRequest {
    pub exe: PathBuf,
    pub args: Vec<String>,
    pub working_dir: PathBuf,
    #[cfg_attr(not(windows), allow(dead_code))]
    pub elevated: bool,
    /// The game's own folder, for the storefront fallback.
    pub install_dir: Option<PathBuf>,
}

/// How to ask another launcher for one of its games.
#[derive(Debug, Clone)]
pub enum Ask {
    /// `steam://…`, or a packaged app.
    Link(String),
    Program {
        exe: PathBuf,
        args: Vec<String>,
        /// Open the launcher first if it is closed; it ignores `args` until
        /// it is ready.
        open_first: bool,
    },
}

#[derive(Debug, Clone)]
pub struct AskRequest {
    pub ask: Ask,
    /// The game's own file, if known, and the folder it lives in. The launcher
    /// starts the game, so this is how the game is recognised.
    pub exe: Option<PathBuf>,
    pub install_dir: Option<PathBuf>,
}

#[derive(Debug, thiserror::Error)]
pub enum LaunchError {
    #[error("The file {0} no longer exists.")]
    Missing(String),
    #[error("Windows denied access to {0}. Your antivirus may be blocking it, or you may not have permission to run it.")]
    AccessDenied(String),
    #[error("{0} was not started because the administrator prompt was declined.")]
    #[cfg_attr(not(windows), allow(dead_code))]
    ElevationDeclined(String),
    #[error("Windows needs your permission to stop a game that runs as administrator. The game is still running.")]
    #[cfg_attr(not(windows), allow(dead_code))]
    StopNotPermitted,
    #[error("Windows doesn't know what to do with {0}. The launcher this game came from may have been removed.")]
    NoLauncher(String),
    #[error("{path} could not be started: {reason}")]
    Other { path: String, reason: String },
}

impl LaunchError {
    fn from_io(err: std::io::Error, request: &SpawnRequest) -> Self {
        Self::about(err, request.exe.display().to_string())
    }

    fn about(err: std::io::Error, path: String) -> Self {
        match err.kind() {
            std::io::ErrorKind::NotFound => LaunchError::Missing(path),
            std::io::ErrorKind::PermissionDenied => LaunchError::AccessDenied(path),
            _ => LaunchError::Other {
                path,
                reason: err.to_string(),
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GameStatus {
    /// Another launcher was just asked for the game, which has not appeared.
    Starting,
    /// `handed_off`: the program we started is gone, but something it started
    /// is still running.
    Running {
        handed_off: bool,
    },
    /// Nothing is running, but it is too early to rule out that a launcher is
    /// about to start the real game: it may be updating it, or waiting for
    /// someone to press Play there.
    Waiting,
    Exited {
        exit_code: Option<i64>,
    },
}

/// The platform's view of a launched game.
trait ProcessGroup: Send {
    /// Is the program we started, or anything we know it started, alive?
    fn is_alive(&mut self) -> bool;
    /// Has the program we started itself exited?
    fn starter_exited(&self) -> bool;
    fn exit_code(&self) -> Option<i64>;
    fn kill(&mut self) -> Result<(), LaunchError>;
    /// The processes it knows it started.
    fn pids(&self) -> HashSet<u32> {
        HashSet::new()
    }
}

/// A running game: the processes plus how long it has really been played.
pub struct LaunchedGame {
    group: Box<dyn ProcessGroup>,
    scanner: GameScanner,
    clock: PlayClock,
}

pub fn launch(request: &SpawnRequest) -> Result<LaunchedGame, LaunchError> {
    let scanner = GameScanner::before_launch(&request.exe, request.install_dir.as_deref());
    let group = platform::spawn(request)?;
    Ok(LaunchedGame {
        group,
        scanner,
        clock: PlayClock::start(Instant::now()),
    })
}

/// Asks another launcher to start one of its games.
pub fn ask(request: &AskRequest) -> Result<LaunchedGame, LaunchError> {
    let scanner =
        GameScanner::before_asking(request.exe.as_deref(), request.install_dir.as_deref());
    let cancelled = Arc::new(AtomicBool::new(false));
    match &request.ask {
        Ask::Link(link) => open(link, "")?,
        Ask::Program {
            exe,
            args,
            open_first,
        } => {
            let program = exe.to_string_lossy().into_owned();
            if !exe.is_file() {
                return Err(LaunchError::Missing(program));
            }
            let parameters = join_args(args);
            if *open_first && scan::count_running(exe) == 0 {
                open(&program, "")?;
                ask_when_ready(exe.clone(), parameters, cancelled.clone());
            } else {
                open(&program, &parameters)?;
            }
        }
    }
    Ok(LaunchedGame {
        group: Box::new(AskedGroup { cancelled }),
        scanner,
        clock: PlayClock::waiting(Instant::now()),
    })
}

/// What Windows calls a file or link that no program is registered for.
const ERROR_NO_ASSOCIATION: i32 = 1155;

/// Opens a program, link or packaged app the way double-clicking it would.
pub fn open(target: &str, parameters: &str) -> Result<(), LaunchError> {
    platform::open(target, parameters).map_err(|err| match err.raw_os_error() {
        Some(ERROR_NO_ASSOCIATION) => LaunchError::NoLauncher(target.to_string()),
        _ => LaunchError::about(err, target.to_string()),
    })
}

/// Battle.net only accepts a request once its window is up, which it shows by
/// running several copies of itself.
fn ask_when_ready(exe: PathBuf, parameters: String, cancelled: Arc<AtomicBool>) {
    const COPIES_WHEN_READY: usize = 5;
    std::thread::spawn(move || {
        for _ in 0..60 {
            std::thread::sleep(Duration::from_secs(1));
            if cancelled.load(Ordering::SeqCst) {
                return;
            }
            if scan::count_running(&exe) >= COPIES_WHEN_READY {
                break;
            }
        }
        std::thread::sleep(Duration::from_secs(5));
        if !cancelled.load(Ordering::SeqCst) {
            if let Err(err) = open(&exe.to_string_lossy(), &parameters) {
                eprintln!("could not ask the launcher for the game: {err}");
            }
        }
    });
}

/// A game some other program starts for us: we hold nothing but the promise.
/// The launcher itself is never followed and never closed.
struct AskedGroup {
    cancelled: Arc<AtomicBool>,
}

impl ProcessGroup for AskedGroup {
    fn is_alive(&mut self) -> bool {
        false
    }

    fn starter_exited(&self) -> bool {
        true
    }

    fn exit_code(&self) -> Option<i64> {
        None
    }

    fn kill(&mut self) -> Result<(), LaunchError> {
        self.cancelled.store(true, Ordering::SeqCst);
        Ok(())
    }
}

impl LaunchedGame {
    /// Call on a timer.
    pub fn poll(&mut self) -> GameStatus {
        let alive = self.is_alive();
        let still_open = self.clock.observe(Instant::now(), alive);
        match (still_open, alive) {
            (true, true) => GameStatus::Running {
                handed_off: self.group.starter_exited(),
            },
            (true, false) if self.clock.is_starting() => GameStatus::Starting,
            (true, false) => GameStatus::Waiting,
            (false, _) => GameStatus::Exited {
                exit_code: self.group.exit_code(),
            },
        }
    }

    pub fn is_alive(&mut self) -> bool {
        // Listing every process is the expensive check, so it comes last.
        self.group.is_alive() || self.scanner.any_alive()
    }

    /// Every process that is this game, to find its window by.
    pub fn pids(&mut self) -> HashSet<u32> {
        let mut pids = self.group.pids();
        pids.extend(self.scanner.pids());
        pids
    }

    pub fn played(&self) -> Duration {
        self.clock.played
    }

    /// How long ago the game was last seen running.
    pub fn idle(&self) -> Duration {
        self.clock.idle
    }

    /// Has the game itself appeared yet?
    pub fn was_seen(&self) -> bool {
        self.clock.seen
    }

    pub fn kill(&mut self) -> Result<(), LaunchError> {
        self.group.kill()?;
        self.scanner.kill_all();
        Ok(())
    }
}

// ------------------------------------------------------------ play clock

/// A game that has been alive for less than this may be a launcher handing over
/// to the real game, so its disappearance is not believed straight away.
const HANDOFF_WINDOW: Duration = Duration::from_secs(90);
const HANDOFF_GRACE: Duration = Duration::from_secs(25);
/// Even a long session gets a moment, in case the game is restarting itself.
const SETTLE: Duration = Duration::from_secs(5);
/// Another launcher may update the game, sign in or ask a question first.
const LAUNCHER_PATIENCE: Duration = Duration::from_secs(10 * 60);
/// How long that is still shown as "starting".
const STARTING_WINDOW: Duration = Duration::from_secs(45);
/// Checks normally run every two seconds. A much longer gap means the PC was
/// asleep, and sleep is not playtime.
const MAX_STEP: Duration = Duration::from_secs(10);

/// Adds up the time a game was actually seen running. Waiting for a possible
/// handoff and time spent asleep are never counted.
struct PlayClock {
    played: Duration,
    last_check: Instant,
    idle: Duration,
    /// The game has been running at some point.
    seen: bool,
}

impl PlayClock {
    fn start(now: Instant) -> Self {
        Self {
            played: Duration::ZERO,
            last_check: now,
            idle: Duration::ZERO,
            seen: true,
        }
    }

    /// For a game someone else still has to start.
    fn waiting(now: Instant) -> Self {
        Self {
            seen: false,
            ..Self::start(now)
        }
    }

    fn is_starting(&self) -> bool {
        !self.seen && self.idle < STARTING_WINDOW
    }

    /// Returns false once the game should be considered finished.
    fn observe(&mut self, now: Instant, alive: bool) -> bool {
        let step = now.saturating_duration_since(self.last_check).min(MAX_STEP);
        self.last_check = now;

        if alive {
            // The time before it appeared was spent in the launcher.
            if self.seen {
                self.played += step;
            }
            self.seen = true;
            self.idle = Duration::ZERO;
            return true;
        }
        self.idle += step;
        let patience = if !self.seen {
            LAUNCHER_PATIENCE
        } else if self.played < HANDOFF_WINDOW {
            HANDOFF_GRACE
        } else {
            SETTLE
        };
        self.idle < patience
    }
}

// ----------------------------------------------------- command-line quoting

/// `ShellExecuteEx` takes a single parameter string.
pub fn join_args(args: &[String]) -> String {
    args.iter()
        .map(|arg| quote_arg(arg))
        .collect::<Vec<_>>()
        .join(" ")
}

fn quote_arg(arg: &str) -> String {
    if !arg.is_empty() && !arg.contains([' ', '\t', '"']) {
        return arg.to_string();
    }
    let mut out = String::from("\"");
    let mut backslashes = 0;
    for ch in arg.chars() {
        match ch {
            '\\' => backslashes += 1,
            '"' => {
                // Backslashes before a quote are doubled, then the quote escaped.
                out.push_str(&"\\".repeat(backslashes * 2 + 1));
                backslashes = 0;
                out.push('"');
            }
            _ => {
                out.push_str(&"\\".repeat(backslashes));
                backslashes = 0;
                out.push(ch);
            }
        }
    }
    out.push_str(&"\\".repeat(backslashes * 2));
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const TICK: Duration = Duration::from_secs(2);

    /// Runs the clock over (seconds, alive) stretches of two-second checks.
    /// Returns the time counted and whether the session ended.
    fn run(stretches: &[(u64, bool)]) -> (u64, bool) {
        run_on(PlayClock::start, stretches)
    }

    fn run_on(clock: fn(Instant) -> PlayClock, stretches: &[(u64, bool)]) -> (u64, bool) {
        let mut now = Instant::now();
        let mut clock = clock(now);
        for &(seconds, alive) in stretches {
            for _ in 0..seconds / TICK.as_secs() {
                now += TICK;
                if !clock.observe(now, alive) {
                    return (clock.played.as_secs(), true);
                }
            }
        }
        (clock.played.as_secs(), false)
    }

    /// The bug this exists to prevent: a launcher that exits after four seconds
    /// must not end the session before the real game appears.
    #[test]
    fn a_launcher_handing_over_stays_one_session() {
        assert_eq!(run(&[(4, true), (10, false), (600, true)]), (604, false));
    }

    #[test]
    fn a_game_that_never_started_is_not_credited_with_the_wait() {
        assert_eq!(run(&[(4, true), (60, false)]), (4, true));
    }

    #[test]
    fn a_long_session_ends_promptly_with_exact_playtime() {
        assert_eq!(run(&[(7200, true), (6, false)]), (7200, true));
    }

    /// Steam updates the game for five minutes, then it runs for ten.
    #[test]
    fn time_spent_in_the_launcher_is_not_playtime() {
        let (played, ended) = run_on(PlayClock::waiting, &[(300, false), (600, true)]);
        assert_eq!((played, ended), (598, false));
    }

    #[test]
    fn a_game_that_never_appears_is_given_up_on() {
        assert_eq!(run_on(PlayClock::waiting, &[(590, false)]), (0, false));
        assert_eq!(run_on(PlayClock::waiting, &[(620, false)]), (0, true));
    }

    #[test]
    fn starting_is_only_shown_for_a_while() {
        let mut now = Instant::now();
        let mut clock = PlayClock::waiting(now);
        assert!(clock.is_starting());
        for _ in 0..30 {
            now += TICK;
            clock.observe(now, false);
        }
        assert!(!clock.is_starting());
        clock.observe(now + TICK, true);
        assert!(clock.seen && !clock.is_starting());
    }

    #[test]
    fn time_asleep_is_not_playtime() {
        let mut now = Instant::now();
        let mut clock = PlayClock::start(now);
        now += TICK;
        clock.observe(now, true);
        now += Duration::from_secs(8 * 3600);
        assert!(clock.observe(now, true));
        assert_eq!(clock.played, TICK + MAX_STEP);
    }

    #[test]
    fn arguments_are_quoted_the_way_windows_parses_them() {
        assert_eq!(quote_arg("-windowed"), "-windowed");
        assert_eq!(quote_arg(""), "\"\"");
        assert_eq!(quote_arg("My Mod"), "\"My Mod\"");
        assert_eq!(quote_arg(r#"say "hi""#), r#""say \"hi\"""#);
        assert_eq!(quote_arg(r"C:\my mods\"), r#""C:\my mods\\""#);
        assert_eq!(quote_arg(r#"a b\"c"#), r#""a b\\\"c""#);
    }
}
