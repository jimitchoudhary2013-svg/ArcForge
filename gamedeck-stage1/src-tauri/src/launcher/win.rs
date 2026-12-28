//! Windows process-group tracking built on Job Objects.
//!
//! The game is spawned and immediately assigned to a job; every process it
//! starts inherits the job, so "is the game still running?" becomes "does the
//! job still contain processes?". That survives the usual launcher-handoff case
//! where a game's bootstrapper exits and leaves a child behind.
//!
//! Two gaps remain, both covered by `scan::DirScanner`:
//!   * a storefront that was *already running* starts the game for us, so the
//!     real process never belongs to our job;
//!   * an elevated launch, which cannot be assigned to our job at all.
//!
//! The job is deliberately created without `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`
//! so that quitting GameDeck never kills a game that is still being played.

use super::scan::DirScanner;
use super::{decide, join_args, DirectExit, GroupStatus, HandoffConfig, ProcessGroup, SpawnRequest};
use crate::error::{AppError, AppResult};
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::AsRawHandle;
use std::process::{Child, Command};
use std::time::Instant;
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JobObjectBasicAccountingInformation,
    QueryInformationJobObject, TerminateJobObject, JOBOBJECT_BASIC_ACCOUNTING_INFORMATION,
};
use windows_sys::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject};
use windows_sys::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};
use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

/// A handle we own and must close. Raw handles are process-wide and safe to use
/// from any thread, which `HANDLE` being a raw pointer does not express.
struct OwnedHandle(HANDLE);

unsafe impl Send for OwnedHandle {}

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { CloseHandle(self.0) };
        }
    }
}

fn wide(value: &str) -> Vec<u16> {
    OsStr::new(value)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

pub fn spawn(request: &SpawnRequest) -> AppResult<Box<dyn ProcessGroup>> {
    if request.elevated {
        spawn_elevated(request)
    } else {
        spawn_in_job(request)
    }
}

fn spawn_in_job(request: &SpawnRequest) -> AppResult<Box<dyn ProcessGroup>> {
    // SAFETY: a null name creates an unnamed job owned solely by us.
    let job = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
    if job.is_null() {
        return Err(AppError::user(
            "Windows refused to create a process group for this launch, so playtime could not be \
             tracked. The game was not started.",
        ));
    }
    let job = OwnedHandle(job);

    let child = Command::new(&request.exe)
        .args(&request.args)
        .current_dir(&request.working_dir)
        .spawn()
        .map_err(|err| map_spawn_error(err, request))?;

    // There is a sub-millisecond window between spawn and assignment in which a
    // child could escape the job. Games do not start helpers that fast, and the
    // install-folder scanner covers the case if one ever does.
    let assigned =
        unsafe { AssignProcessToJobObject(job.0, child.as_raw_handle() as HANDLE) };

    Ok(Box::new(JobGroup {
        job,
        job_usable: assigned != 0,
        child: Some(child),
        started: Instant::now(),
        direct_exit: None,
        scanner: DirScanner::new(request.install_dir.clone()),
        config: HandoffConfig::default(),
    }))
}

fn map_spawn_error(err: std::io::Error, request: &SpawnRequest) -> AppError {
    let path = request.exe.display().to_string();
    match err.kind() {
        std::io::ErrorKind::NotFound => AppError::MissingExe {
            title: request
                .exe
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "This game".to_string()),
            path,
        },
        std::io::ErrorKind::PermissionDenied => AppError::PermissionDenied { path },
        _ => AppError::user(format!("{path} could not be started: {err}")),
    }
}

struct JobGroup {
    job: OwnedHandle,
    /// False when assignment failed; we then rely on the child handle and the
    /// folder scan alone rather than trusting an empty job.
    job_usable: bool,
    child: Option<Child>,
    started: Instant,
    direct_exit: Option<(Instant, Option<i64>)>,
    scanner: DirScanner,
    config: HandoffConfig,
}

impl JobGroup {
    fn active_processes(&self) -> u32 {
        if !self.job_usable {
            return 0;
        }
        let mut info = JOBOBJECT_BASIC_ACCOUNTING_INFORMATION::default();
        let mut returned: u32 = 0;
        // SAFETY: `info` matches the size and class passed in.
        let ok = unsafe {
            QueryInformationJobObject(
                self.job.0,
                JobObjectBasicAccountingInformation,
                (&mut info as *mut JOBOBJECT_BASIC_ACCOUNTING_INFORMATION).cast(),
                std::mem::size_of::<JOBOBJECT_BASIC_ACCOUNTING_INFORMATION>() as u32,
                &mut returned,
            )
        };
        if ok == 0 {
            0
        } else {
            info.ActiveProcesses
        }
    }
}

impl ProcessGroup for JobGroup {
    fn poll(&mut self) -> GroupStatus {
        if let Some(child) = self.child.as_mut() {
            if let Ok(Some(status)) = child.try_wait() {
                self.direct_exit = Some((Instant::now(), status.code().map(i64::from)));
                self.child = None;
            }
        }

        let job_active = self.active_processes() > 0;

        // Only pay for a full process enumeration once the cheap signal is out.
        let fallback_active = if !job_active && self.direct_exit.is_some() {
            !self.scanner.live_pids().is_empty()
        } else {
            false
        };

        let direct = self.direct_exit.map(|(at, code)| DirectExit {
            ran_for: at.saturating_duration_since(self.started),
            since: at.elapsed(),
            exit_code: code,
        });

        decide(job_active, fallback_active, direct, &self.config)
    }

    fn kill(&mut self) {
        if self.job_usable {
            // SAFETY: terminating our own job; exit code 1 marks it as killed.
            unsafe { TerminateJobObject(self.job.0, 1) };
        }
        if let Some(child) = self.child.as_mut() {
            let _ = child.kill();
        }
        // Anything that escaped the job (storefront handoff) dies here.
        self.scanner.kill_tracked();
    }
}

// ------------------------------------------------------------- elevated

/// Elevated children cannot be assigned to our job (we are the lower-integrity
/// process), so tracking falls back to the process handle plus the folder scan.
fn spawn_elevated(request: &SpawnRequest) -> AppResult<Box<dyn ProcessGroup>> {
    let verb = wide("runas");
    let file = wide(&request.exe.to_string_lossy());
    let params = wide(&join_args(&request.args));
    let dir = wide(&request.working_dir.to_string_lossy());

    let mut info: SHELLEXECUTEINFOW = unsafe { std::mem::zeroed() };
    info.cbSize = std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
    info.fMask = SEE_MASK_NOCLOSEPROCESS;
    info.lpVerb = verb.as_ptr();
    info.lpFile = file.as_ptr();
    info.lpParameters = if request.args.is_empty() {
        std::ptr::null()
    } else {
        params.as_ptr()
    };
    info.lpDirectory = dir.as_ptr();
    info.nShow = SW_SHOWNORMAL;

    // SAFETY: every pointer above outlives this call.
    let ok = unsafe { ShellExecuteExW(&mut info) };
    if ok == 0 || info.hProcess.is_null() {
        return Err(AppError::user(format!(
            "{} could not be started as administrator. The User Account Control prompt may have \
             been dismissed.",
            request.exe.display()
        )));
    }

    Ok(Box::new(ElevatedGroup {
        process: OwnedHandle(info.hProcess),
        started: Instant::now(),
        direct_exit: None,
        scanner: DirScanner::new(request.install_dir.clone()),
        config: HandoffConfig::default(),
    }))
}

struct ElevatedGroup {
    process: OwnedHandle,
    started: Instant,
    direct_exit: Option<(Instant, Option<i64>)>,
    scanner: DirScanner,
    config: HandoffConfig,
}

impl ProcessGroup for ElevatedGroup {
    fn poll(&mut self) -> GroupStatus {
        if self.direct_exit.is_none() {
            // SAFETY: we own this handle for the lifetime of the struct.
            let signalled = unsafe { WaitForSingleObject(self.process.0, 0) } == WAIT_OBJECT_0;
            if signalled {
                let mut code: u32 = 0;
                let got = unsafe { GetExitCodeProcess(self.process.0, &mut code) };
                self.direct_exit = Some((
                    Instant::now(),
                    if got != 0 { Some(code as i64) } else { None },
                ));
            }
        }

        let fallback_active = if self.direct_exit.is_some() {
            !self.scanner.live_pids().is_empty()
        } else {
            false
        };

        let direct = self.direct_exit.map(|(at, code)| DirectExit {
            ran_for: at.saturating_duration_since(self.started),
            since: at.elapsed(),
            exit_code: code,
        });

        decide(false, fallback_active, direct, &self.config)
    }

    fn kill(&mut self) {
        self.scanner.kill_tracked();
    }
}
