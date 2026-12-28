//! Non-Windows fallback.
//!
//! GameDeck targets Windows 11; this exists so the crate still builds, runs its
//! test suite, and can be developed on another host. It tracks the direct child
//! plus the install-folder scan, with no job object equivalent.

use super::scan::DirScanner;
use super::{decide, DirectExit, GroupStatus, HandoffConfig, ProcessGroup, SpawnRequest};
use crate::error::{AppError, AppResult};
use std::process::{Child, Command};
use std::time::Instant;

pub fn spawn(request: &SpawnRequest) -> AppResult<Box<dyn ProcessGroup>> {
    let child = Command::new(&request.exe)
        .args(&request.args)
        .current_dir(&request.working_dir)
        .spawn()
        .map_err(|err| match err.kind() {
            std::io::ErrorKind::NotFound => AppError::MissingExe {
                title: request
                    .exe
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "This game".to_string()),
                path: request.exe.display().to_string(),
            },
            std::io::ErrorKind::PermissionDenied => AppError::PermissionDenied {
                path: request.exe.display().to_string(),
            },
            _ => AppError::user(format!(
                "{} could not be started: {err}",
                request.exe.display()
            )),
        })?;

    Ok(Box::new(ChildGroup {
        child: Some(child),
        started: Instant::now(),
        direct_exit: None,
        scanner: DirScanner::new(request.install_dir.clone()),
        config: HandoffConfig::default(),
    }))
}

struct ChildGroup {
    child: Option<Child>,
    started: Instant,
    direct_exit: Option<(Instant, Option<i64>)>,
    scanner: DirScanner,
    config: HandoffConfig,
}

impl ProcessGroup for ChildGroup {
    fn poll(&mut self) -> GroupStatus {
        if let Some(child) = self.child.as_mut() {
            if let Ok(Some(status)) = child.try_wait() {
                self.direct_exit = Some((Instant::now(), status.code().map(i64::from)));
                self.child = None;
            }
        }

        let child_alive = self.child.is_some();
        let fallback_active = if !child_alive && self.direct_exit.is_some() {
            !self.scanner.live_pids().is_empty()
        } else {
            false
        };

        let direct = self.direct_exit.map(|(at, code)| DirectExit {
            ran_for: at.saturating_duration_since(self.started),
            since: at.elapsed(),
            exit_code: code,
        });

        decide(child_alive, fallback_active, direct, &self.config)
    }

    fn kill(&mut self) {
        if let Some(child) = self.child.as_mut() {
            let _ = child.kill();
        }
        self.scanner.kill_tracked();
    }
}
