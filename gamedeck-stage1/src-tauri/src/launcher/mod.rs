//! Starting games and following them until every process they own is gone.
//!
//! This module knows nothing about Tauri or the database, so it can be tested
//! on its own against real processes (see `tests/launcher.rs`).

mod scan;

#[cfg(windows)]
mod win;
#[cfg(windows)]
use win as platform;

#[cfg(not(windows))]
mod other;
#[cfg(not(windows))]
use other as platform;

use scan::GameScanner;
use std::path::PathBuf;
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
    #[error("{path} could not be started: {reason}")]
    Other { path: String, reason: String },
}

impl LaunchError {
    fn from_io(err: std::io::Error, request: &SpawnRequest) -> Self {
        let path = request.exe.display().to_string();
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
    /// `handed_off`: the program we started is gone, but something it started
    /// is still running.
    Running {
        handed_off: bool,
    },
    /// Nothing is running, but it is too early to rule out that a launcher is
    /// about to start the real game.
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

impl LaunchedGame {
    /// Call on a timer.
    pub fn poll(&mut self) -> GameStatus {
        let alive = self.is_alive();
        let still_open = self.clock.observe(Instant::now(), alive);
        match (still_open, alive) {
            (true, true) => GameStatus::Running {
                handed_off: self.group.starter_exited(),
            },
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

    pub fn played(&self) -> Duration {
        self.clock.played
    }

    /// How long ago the game was last seen running.
    pub fn idle(&self) -> Duration {
        self.clock.idle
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
/// Checks normally run every two seconds. A much longer gap means the PC was
/// asleep, and sleep is not playtime.
const MAX_STEP: Duration = Duration::from_secs(10);

/// Adds up the time a game was actually seen running. Waiting for a possible
/// handoff and time spent asleep are never counted.
struct PlayClock {
    played: Duration,
    last_check: Instant,
    idle: Duration,
}

impl PlayClock {
    fn start(now: Instant) -> Self {
        Self {
            played: Duration::ZERO,
            last_check: now,
            idle: Duration::ZERO,
        }
    }

    /// Returns false once the game should be considered finished.
    fn observe(&mut self, now: Instant, alive: bool) -> bool {
        let step = now.saturating_duration_since(self.last_check).min(MAX_STEP);
        self.last_check = now;

        if alive {
            self.played += step;
            self.idle = Duration::ZERO;
            return true;
        }
        self.idle += step;
        let patience = if self.played < HANDOFF_WINDOW {
            HANDOFF_GRACE
        } else {
            SETTLE
        };
        self.idle < patience
    }
}

// ----------------------------------------------------- command-line quoting

/// `ShellExecuteEx` takes a single parameter string.
#[cfg_attr(not(windows), allow(dead_code))]
fn join_args(args: &[String]) -> String {
    args.iter()
        .map(|arg| quote_arg(arg))
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg_attr(not(windows), allow(dead_code))]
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
        let mut now = Instant::now();
        let mut clock = PlayClock::start(now);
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
