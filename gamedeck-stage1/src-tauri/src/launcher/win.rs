//! Windows process tracking.
//!
//! A game is placed in a Job Object as it starts, and everything it launches
//! joins the same job, so "is the game still running?" becomes "is the job
//! empty?". That survives launchers that exit and leave the real game behind.
//!
//! The job deliberately does not use `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`:
//! quitting Galideck must never close a game someone is playing.

use super::{join_args, LaunchError, ProcessGroup, SpawnRequest, ERROR_NO_ASSOCIATION};
use std::collections::HashSet;
use std::os::windows::io::AsRawHandle;
use std::path::Path;
use std::process::{Child, Command};
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, WAIT_TIMEOUT};
use windows_sys::Win32::System::Com::{
    CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE,
};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JobObjectBasicAccountingInformation,
    JobObjectBasicProcessIdList, QueryInformationJobObject, TerminateJobObject,
    JOBOBJECT_BASIC_ACCOUNTING_INFORMATION,
};
use windows_sys::Win32::System::Threading::{
    GetExitCodeProcess, GetProcessId, TerminateProcess, WaitForSingleObject,
};
use windows_sys::Win32::UI::Shell::{
    ShellExecuteExW, SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS,
    SHELLEXECUTEINFOW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{SW_HIDE, SW_SHOWNORMAL};
use winreg::enums::HKEY_CLASSES_ROOT;
use winreg::RegKey;

const ERROR_ELEVATION_REQUIRED: i32 = 740;
const ERROR_CANCELLED: i32 = 1223;

struct OwnedHandle(HANDLE);

// SAFETY: kernel handles are valid from any thread of the process.
unsafe impl Send for OwnedHandle {}

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        // SAFETY: we own the handle and close it exactly once.
        unsafe { CloseHandle(self.0) };
    }
}

pub(super) fn spawn(request: &SpawnRequest) -> Result<Box<dyn ProcessGroup>, LaunchError> {
    if request.elevated {
        return spawn_elevated(request);
    }

    // SAFETY: null arguments create an unnamed job with default security.
    let job = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
    let job = (!job.is_null()).then(|| OwnedHandle(job));

    let child = match Command::new(&request.exe)
        .args(&request.args)
        .current_dir(&request.working_dir)
        .spawn()
    {
        Ok(child) => child,
        // The game insists on administrator rights. Double-clicking it would
        // show the Windows prompt, so do the same.
        Err(err) if err.raw_os_error() == Some(ERROR_ELEVATION_REQUIRED) => {
            return spawn_elevated(request);
        }
        Err(err) => return Err(LaunchError::from_io(err, request)),
    };

    // If this fails we still have the child itself and the folder scan.
    let job = job.filter(|job| {
        // SAFETY: both handles are open for the duration of the call.
        unsafe { AssignProcessToJobObject(job.0, child.as_raw_handle() as HANDLE) != 0 }
    });

    Ok(Box::new(JobGroup {
        job,
        child,
        exit: None,
    }))
}

struct JobGroup {
    job: Option<OwnedHandle>,
    child: Child,
    exit: Option<std::process::ExitStatus>,
}

impl JobGroup {
    fn job_has_processes(&self) -> bool {
        let Some(job) = self.job.as_ref() else {
            return false;
        };
        let mut info = JOBOBJECT_BASIC_ACCOUNTING_INFORMATION::default();
        // SAFETY: the buffer matches the requested information class and size.
        let ok = unsafe {
            QueryInformationJobObject(
                job.0,
                JobObjectBasicAccountingInformation,
                (&mut info as *mut JOBOBJECT_BASIC_ACCOUNTING_INFORMATION).cast(),
                std::mem::size_of::<JOBOBJECT_BASIC_ACCOUNTING_INFORMATION>() as u32,
                std::ptr::null_mut(),
            )
        };
        ok != 0 && info.ActiveProcesses > 0
    }
}

impl ProcessGroup for JobGroup {
    fn is_alive(&mut self) -> bool {
        if self.exit.is_none() {
            self.exit = self.child.try_wait().ok().flatten();
        }
        self.exit.is_none() || self.job_has_processes()
    }

    fn starter_exited(&self) -> bool {
        self.exit.is_some()
    }

    fn pids(&self) -> HashSet<u32> {
        let mut pids = HashSet::new();
        if self.exit.is_none() {
            pids.insert(self.child.id());
        }
        if let Some(job) = self.job.as_ref() {
            // Room for far more processes than a game has, laid out as
            // JOBOBJECT_BASIC_PROCESS_ID_LIST: two counts, then the ids.
            let mut list = [0usize; 258];
            // SAFETY: the buffer is writable, aligned and its size is given.
            unsafe {
                QueryInformationJobObject(
                    job.0,
                    JobObjectBasicProcessIdList,
                    list.as_mut_ptr().cast(),
                    std::mem::size_of_val(&list) as u32,
                    std::ptr::null_mut(),
                )
            };
            // SAFETY: the second count is the upper half of the header.
            let listed = unsafe { *list.as_ptr().cast::<u32>().add(1) } as usize;
            let ids = 8 / std::mem::size_of::<usize>();
            pids.extend(list.iter().skip(ids).take(listed).map(|&id| id as u32));
        }
        pids
    }

    fn exit_code(&self) -> Option<i64> {
        self.exit.and_then(|status| status.code()).map(i64::from)
    }

    fn kill(&mut self) -> Result<(), LaunchError> {
        if let Some(job) = self.job.as_ref() {
            // SAFETY: this job only ever contains the game and its children.
            unsafe { TerminateJobObject(job.0, 1) };
        }
        let _ = self.child.kill();
        Ok(())
    }
}

// ------------------------------------------------------------- elevated

/// An elevated program cannot join our job, so we follow its process handle.
fn spawn_elevated(request: &SpawnRequest) -> Result<Box<dyn ProcessGroup>, LaunchError> {
    let path = request.exe.display().to_string();
    let process = run_as_admin(
        &request.exe.to_string_lossy(),
        &join_args(&request.args),
        Some(&request.working_dir),
        SW_SHOWNORMAL,
    )
    .map_err(|err| match err.raw_os_error() {
        Some(ERROR_CANCELLED) => LaunchError::ElevationDeclined(path),
        _ => LaunchError::from_io(err, request),
    })?;

    Ok(Box::new(ElevatedGroup {
        process,
        exited: false,
    }))
}

struct ElevatedGroup {
    process: OwnedHandle,
    exited: bool,
}

impl ProcessGroup for ElevatedGroup {
    fn is_alive(&mut self) -> bool {
        // SAFETY: the handle is open; a zero timeout never blocks.
        self.exited =
            self.exited || unsafe { WaitForSingleObject(self.process.0, 0) } != WAIT_TIMEOUT;
        !self.exited
    }

    fn starter_exited(&self) -> bool {
        self.exited
    }

    fn pids(&self) -> HashSet<u32> {
        // SAFETY: the handle is open.
        let pid = unsafe { GetProcessId(self.process.0) };
        (!self.exited && pid != 0)
            .then_some(pid)
            .into_iter()
            .collect()
    }

    fn exit_code(&self) -> Option<i64> {
        let mut code = 0u32;
        // SAFETY: the handle is open and `code` is writable.
        let ok = unsafe { GetExitCodeProcess(self.process.0, &mut code) };
        (self.exited && ok != 0).then_some(i64::from(code as i32))
    }

    fn kill(&mut self) -> Result<(), LaunchError> {
        if !self.is_alive() {
            return Ok(());
        }
        // SAFETY: the handle is open.
        if unsafe { TerminateProcess(self.process.0, 1) } != 0 {
            return Ok(());
        }
        // Expected unless Galideck is elevated too: ask Windows for permission.
        // SAFETY: the handle is open.
        let pid = unsafe { GetProcessId(self.process.0) };
        let taskkill = std::env::var("SystemRoot")
            .map(|root| format!(r"{root}\System32\taskkill.exe"))
            .unwrap_or_else(|_| r"C:\Windows\System32\taskkill.exe".to_string());
        run_as_admin(&taskkill, &format!("/PID {pid} /T /F"), None, SW_HIDE)
            .map(|_| ())
            .map_err(|_| LaunchError::StopNotPermitted)
    }
}

fn run_as_admin(
    file: &str,
    parameters: &str,
    directory: Option<&Path>,
    show: i32,
) -> std::io::Result<OwnedHandle> {
    shell_execute("runas", file, parameters, directory, show, 0)?
        .ok_or_else(|| std::io::Error::other("Windows did not report a process"))
}

/// Runs a program as administrator and returns its exit code. Blocks while the
/// Windows prompt is open.
pub fn run_elevated_and_wait(exe: &Path, parameters: &str) -> std::io::Result<i32> {
    const TWO_MINUTES: u32 = 120_000;
    let process = run_as_admin(&exe.to_string_lossy(), parameters, None, SW_HIDE)?;
    let mut code = 0u32;
    // SAFETY: the handle is open and `code` is writable.
    let finished = unsafe {
        WaitForSingleObject(process.0, TWO_MINUTES) != WAIT_TIMEOUT
            && GetExitCodeProcess(process.0, &mut code) != 0
    };
    finished
        .then_some(code as i32)
        .ok_or_else(|| std::io::Error::from(std::io::ErrorKind::TimedOut))
}

/// The same as double-clicking: works for programs, links and packaged apps.
/// Errors come back to us instead of appearing in a Windows message box.
pub(super) fn open(target: &str, parameters: &str) -> std::io::Result<()> {
    // For a link nobody handles, Windows would offer to look for an app in the
    // Store and report that everything went well.
    if let Some((scheme, _)) = target.split_once("://") {
        if RegKey::predef(HKEY_CLASSES_ROOT)
            .open_subkey(scheme)
            .is_err()
        {
            return Err(std::io::Error::from_raw_os_error(ERROR_NO_ASSOCIATION));
        }
    }
    let folder = Path::new(target).parent().filter(|dir| dir.is_dir());
    shell_execute(
        "open",
        target,
        parameters,
        folder,
        SW_SHOWNORMAL,
        SEE_MASK_FLAG_NO_UI,
    )
    .map(|_| ())
}

/// Returns the process that was started, when there is one to speak of.
fn shell_execute(
    verb: &str,
    file: &str,
    parameters: &str,
    directory: Option<&Path>,
    show: i32,
    flags: u32,
) -> std::io::Result<Option<OwnedHandle>> {
    let verb = wide(verb);
    let file = wide(file);
    let parameters = wide(parameters);
    let directory = directory.map(|dir| wide(&dir.to_string_lossy()));

    // The shell may use COM to carry this out, which has to be set up per
    // thread, so it gets a thread of its own.
    let shell = std::thread::spawn(move || {
        // SAFETY: paired with CoUninitialize below when it succeeds.
        let com = unsafe {
            CoInitializeEx(
                std::ptr::null(),
                (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32,
            )
        };

        // SAFETY: an all-zero SHELLEXECUTEINFOW is a valid empty value.
        let mut info: SHELLEXECUTEINFOW = unsafe { std::mem::zeroed() };
        info.cbSize = std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
        info.fMask = SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC | flags;
        info.lpVerb = verb.as_ptr();
        info.lpFile = file.as_ptr();
        info.lpParameters = parameters.as_ptr();
        info.lpDirectory = directory
            .as_ref()
            .map_or(std::ptr::null(), |dir| dir.as_ptr());
        info.nShow = show;

        // SAFETY: every string outlives the call.
        let result = if unsafe { ShellExecuteExW(&mut info) } == 0 {
            Err(std::io::Error::last_os_error())
        } else {
            Ok((!info.hProcess.is_null()).then(|| OwnedHandle(info.hProcess)))
        };
        if com >= 0 {
            // SAFETY: CoInitializeEx succeeded on this thread.
            unsafe { CoUninitialize() };
        }
        result
    });
    shell
        .join()
        .unwrap_or_else(|_| Err(std::io::Error::other("Windows' shell crashed")))
}

fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}
