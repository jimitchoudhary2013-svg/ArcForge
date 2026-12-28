//! Spawning games and following them until the whole process tree is gone.

pub mod scan;

#[cfg(windows)]
mod win;

#[cfg(not(windows))]
mod other;

use crate::error::AppResult;
use std::path::PathBuf;
use std::time::Duration;

#[derive(Debug, Clone)]
pub struct SpawnRequest {
    pub exe: PathBuf,
    pub args: Vec<String>,
    pub working_dir: PathBuf,
    #[cfg_attr(not(windows), allow(dead_code))]
    pub elevated: bool,
    /// Root used by the fallback scanner when a storefront takes over.
    pub install_dir: Option<PathBuf>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GroupStatus {
    /// `handed_off` means our direct child is gone but something it started is
    /// still alive — worth showing in the UI so a short session is explicable.
    Running { handed_off: bool },
    Exited { exit_code: Option<i64> },
}

/// A launched game and everything it spawned.
pub trait ProcessGroup: Send {
    /// Cheap, called on a timer. Must never block.
    fn poll(&mut self) -> GroupStatus;
    /// Best-effort terminate of the whole tree.
    fn kill(&mut self);
}

pub fn spawn(request: &SpawnRequest) -> AppResult<Box<dyn ProcessGroup>> {
    #[cfg(windows)]
    {
        win::spawn(request)
    }
    #[cfg(not(windows))]
    {
        other::spawn(request)
    }
}

// --------------------------------------------------------- handoff policy

#[derive(Debug, Clone, Copy)]
pub struct HandoffConfig {
    /// A direct child that exits sooner than this is assumed to have handed off
    /// to something else rather than to have really been played.
    pub handoff_window: Duration,
    /// How long to keep looking for a successor process after that.
    pub grace: Duration,
}

impl Default for HandoffConfig {
    fn default() -> Self {
        Self {
            handoff_window: Duration::from_secs(90),
            grace: Duration::from_secs(25),
        }
    }
}

/// Timing of our direct child's exit, once it has been reaped.
#[derive(Debug, Clone, Copy)]
pub struct DirectExit {
    pub ran_for: Duration,
    pub since: Duration,
    pub exit_code: Option<i64>,
}

/// The whole "is this game actually finished?" decision, kept pure so it can be
/// tested without spawning anything.
pub fn decide(
    job_active: bool,
    fallback_active: bool,
    direct: Option<DirectExit>,
    config: &HandoffConfig,
) -> GroupStatus {
    if job_active {
        return GroupStatus::Running {
            handed_off: direct.is_some(),
        };
    }
    if fallback_active {
        return GroupStatus::Running { handed_off: true };
    }
    match direct {
        // Our child has not been reaped yet; nothing has proven it is over.
        None => GroupStatus::Running { handed_off: false },
        Some(exit) => {
            // A long session that ended with an empty tree is simply over.
            if exit.ran_for >= config.handoff_window {
                return GroupStatus::Exited {
                    exit_code: exit.exit_code,
                };
            }
            // A short one might be a launcher handing off; wait a little.
            if exit.since < config.grace {
                GroupStatus::Running { handed_off: false }
            } else {
                GroupStatus::Exited {
                    exit_code: exit.exit_code,
                }
            }
        }
    }
}

/// Windows command-line quoting for the single parameter string that
/// `ShellExecuteEx` takes.
/// Used by the elevated-launch path on Windows.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn join_args(args: &[String]) -> String {
    args.iter()
        .map(|arg| quote_arg(arg))
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn quote_arg(arg: &str) -> String {
    if !arg.is_empty() && !arg.contains([' ', '\t', '"']) {
        return arg.to_string();
    }
    let mut out = String::with_capacity(arg.len() + 2);
    out.push('"');
    let mut backslashes = 0;
    for ch in arg.chars() {
        match ch {
            '\\' => {
                backslashes += 1;
                out.push('\\');
            }
            '"' => {
                // Escape the run of backslashes preceding the quote, then the quote.
                for _ in 0..backslashes {
                    out.push('\\');
                }
                backslashes = 0;
                out.push('\\');
                out.push('"');
            }
            _ => {
                backslashes = 0;
                out.push(ch);
            }
        }
    }
    for _ in 0..backslashes {
        out.push('\\');
    }
    out.push('"');
    out
}

#[cfg(test)]
mod quoting_tests {
    use super::*;

    #[test]
    fn plain_args_are_not_quoted() {
        assert_eq!(quote_arg("-windowed"), "-windowed");
    }

    #[test]
    fn args_with_spaces_are_quoted() {
        assert_eq!(quote_arg("--mod dir"), "\"--mod dir\"");
    }

    #[test]
    fn embedded_quotes_are_escaped() {
        assert_eq!(quote_arg("say \"hi\""), "\"say \\\"hi\\\"\"");
    }

    #[test]
    fn trailing_backslashes_are_doubled() {
        assert_eq!(quote_arg(r"C:\path with space\"), r#""C:\path with space\\""#);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg() -> HandoffConfig {
        HandoffConfig {
            handoff_window: Duration::from_secs(90),
            grace: Duration::from_secs(25),
        }
    }

    #[test]
    fn running_while_the_job_has_processes() {
        assert_eq!(
            decide(true, false, None, &cfg()),
            GroupStatus::Running { handed_off: false }
        );
    }

    #[test]
    fn child_gone_but_job_alive_is_a_handoff() {
        let direct = DirectExit {
            ran_for: Duration::from_secs(3),
            since: Duration::from_secs(1),
            exit_code: Some(0),
        };
        assert_eq!(
            decide(true, false, Some(direct), &cfg()),
            GroupStatus::Running { handed_off: true }
        );
    }

    #[test]
    fn install_dir_process_keeps_the_session_open() {
        let direct = DirectExit {
            ran_for: Duration::from_secs(4),
            since: Duration::from_secs(60),
            exit_code: Some(0),
        };
        assert_eq!(
            decide(false, true, Some(direct), &cfg()),
            GroupStatus::Running { handed_off: true }
        );
    }

    /// The bug this whole module exists to prevent: a 4-second launcher exit
    /// must not be recorded as a 4-second play session.
    #[test]
    fn short_exit_waits_out_the_grace_period() {
        let direct = DirectExit {
            ran_for: Duration::from_secs(4),
            since: Duration::from_secs(5),
            exit_code: Some(0),
        };
        assert_eq!(
            decide(false, false, Some(direct), &cfg()),
            GroupStatus::Running { handed_off: false }
        );
    }

    #[test]
    fn short_exit_gives_up_after_the_grace_period() {
        let direct = DirectExit {
            ran_for: Duration::from_secs(4),
            since: Duration::from_secs(26),
            exit_code: Some(0),
        };
        assert_eq!(
            decide(false, false, Some(direct), &cfg()),
            GroupStatus::Exited { exit_code: Some(0) }
        );
    }

    #[test]
    fn a_real_session_ends_immediately() {
        let direct = DirectExit {
            ran_for: Duration::from_secs(7200),
            since: Duration::from_millis(10),
            exit_code: Some(0),
        };
        assert_eq!(
            decide(false, false, Some(direct), &cfg()),
            GroupStatus::Exited { exit_code: Some(0) }
        );
    }

    #[test]
    fn unreaped_child_is_never_reported_as_exited() {
        assert_eq!(
            decide(false, false, None, &cfg()),
            GroupStatus::Running { handed_off: false }
        );
    }
}
