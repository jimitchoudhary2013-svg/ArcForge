//! The Windows half of Clips: which window is the game, the recorder's two
//! threads, the save key and a few small things Windows does for us.

mod audio;
mod encoder;
mod video;

use super::{lock, note, Encoding, Ended, Settings, SharedRing};
use std::collections::HashSet;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use windows::core::{BOOL, PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, RECT};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::Media::MediaFoundation::{MFShutdown, MFStartup, MFSTARTUP_FULL, MF_VERSION};
use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
use windows::Win32::System::Diagnostics::Debug::MessageBeep;
use windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, RegisterHotKey, UnregisterHotKey, HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL,
    MOD_NOREPEAT, MOD_SHIFT, VIRTUAL_KEY, VK_CONTROL, VK_F1, VK_MENU, VK_SHIFT,
};
use windows::Win32::UI::Shell::{
    SHFileOperationW, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, FO_DELETE,
    SHFILEOPSTRUCTW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetClientRect, GetForegroundWindow, GetWindowRect, GetWindowThreadProcessId,
    IsIconic, IsWindow, IsWindowVisible, PeekMessageW, MB_ICONASTERISK, MB_ICONHAND, MSG,
    PM_REMOVE, WM_HOTKEY,
};

pub const SUPPORTED: bool = true;

/// A window handle is only a number, and may travel between threads.
#[derive(Clone, Copy)]
pub struct Window(isize);

impl Window {
    fn handle(self) -> HWND {
        HWND(self.0 as *mut _)
    }
}

struct Search<'a> {
    pids: &'a HashSet<u32>,
    best: Option<(i64, isize)>,
}

unsafe extern "system" fn consider(window: HWND, data: LPARAM) -> BOOL {
    // SAFETY: `data` is the Search that find_window is holding.
    let search = unsafe { &mut *(data.0 as *mut Search) };
    let mut pid = 0;
    let mut client = RECT::default();
    let mut cloaked = 0u32;
    // SAFETY: the handle comes from EnumWindows and the outputs are ours.
    unsafe {
        GetWindowThreadProcessId(window, Some(&mut pid));
        if !search.pids.contains(&pid)
            || !IsWindowVisible(window).as_bool()
            || IsIconic(window).as_bool()
            || GetClientRect(window, &mut client).is_err()
        {
            return true.into();
        }
        let _ = DwmGetWindowAttribute(window, DWMWA_CLOAKED, (&mut cloaked as *mut u32).cast(), 4);
    }
    let (width, height) = (client.right - client.left, client.bottom - client.top);
    // Splash screens and tool windows are not the game.
    if cloaked == 0 && width >= 320 && height >= 240 {
        let area = i64::from(width) * i64::from(height);
        if search.best.is_none_or(|(best, _)| area > best) {
            search.best = Some((area, window.0 as isize));
        }
    }
    true.into()
}

/// The largest window on screen that belongs to the game.
pub fn find_window(pids: &HashSet<u32>) -> Option<Window> {
    let mut search = Search { pids, best: None };
    // SAFETY: the callback only runs during this call.
    let _ = unsafe { EnumWindows(Some(consider), LPARAM(&mut search as *mut Search as isize)) };
    search.best.map(|(_, window)| Window(window))
}

fn area(window: Window) -> i64 {
    let mut client = RECT::default();
    // SAFETY: a closed window only makes this fail.
    match unsafe { GetClientRect(window.handle(), &mut client) } {
        Ok(()) => i64::from(client.right) * i64::from(client.bottom),
        Err(_) => 0,
    }
}

/// Does the game have a clearly larger window than the one being recorded?
/// A minimised one has no size, and is waited for rather than left.
pub fn better_window(current: Window, pids: &HashSet<u32>) -> bool {
    // SAFETY: only asks about the handle.
    if unsafe { IsIconic(current.handle()) }.as_bool() {
        return false;
    }
    find_window(pids).is_some_and(|best| best.0 != current.0 && area(best) > area(current) * 5 / 4)
}

pub fn exists(window: Window) -> bool {
    // SAFETY: only asks about the handle.
    unsafe { IsWindow(Some(window.handle())) }.as_bool()
}

fn is_in_front(window: Window) -> bool {
    // SAFETY: only asks.
    let front = unsafe { GetForegroundWindow() };
    front == window.handle()
}

/// Covers its whole screen, taskbar included, as full-screen games do.
pub fn fills_screen(window: Window) -> bool {
    let mut place = RECT::default();
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: the outputs are ours and the size is filled in.
    unsafe {
        let screen = MonitorFromWindow(window.handle(), MONITOR_DEFAULTTONEAREST);
        if GetWindowRect(window.handle(), &mut place).is_err()
            || !GetMonitorInfoW(screen, &mut info).as_bool()
        {
            return false;
        }
    }
    let whole = info.rcMonitor;
    place.left <= whole.left
        && place.top <= whole.top
        && place.right >= whole.right
        && place.bottom >= whole.bottom
}

pub struct Front {
    pub window: Window,
    pub pid: u32,
    pub program: PathBuf,
}

/// The window in front and the program it belongs to.
pub fn front_window() -> Option<Front> {
    // SAFETY: the handles are checked, and the process's is closed again.
    unsafe {
        let window = GetForegroundWindow();
        if window.is_invalid() {
            return None;
        }
        let mut pid = 0;
        GetWindowThreadProcessId(window, Some(&mut pid));
        if pid == 0 || pid == std::process::id() {
            return None;
        }
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut path = [0u16; 1024];
        let mut length = path.len() as u32;
        let named = QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            PWSTR(path.as_mut_ptr()),
            &mut length,
        );
        let _ = CloseHandle(process);
        named.ok()?;
        Some(Front {
            window: Window(window.0 as isize),
            pid,
            program: PathBuf::from(String::from_utf16_lossy(&path[..length as usize])),
        })
    }
}

/// Windows' version, the graphics cards and the encoders there are.
pub fn describe_pc() -> String {
    std::thread::spawn(|| {
        let version = windows_version::OsVersion::current();
        let mut text = format!(
            "Windows {}.{}.{}",
            version.major, version.minor, version.build
        );
        for card in video::graphics_cards() {
            text += &format!("\nGraphics: {card}");
        }
        if let Ok(_platform) = Platform::start() {
            text += &format!("\nEncoders: {}", encoder::names().join(", "));
        }
        text
    })
    .join()
    .unwrap_or_default()
}

/// Now, in 100 ns units, on the clock both picture and sound use.
pub fn now() -> i64 {
    let (mut count, mut frequency) = (0i64, 0i64);
    // SAFETY: both outputs are ours; these cannot fail on supported Windows.
    unsafe {
        let _ = QueryPerformanceFrequency(&mut frequency);
        let _ = QueryPerformanceCounter(&mut count);
    }
    (i128::from(count) * 10_000_000 / i128::from(frequency.max(1))) as i64
}

/// COM and Media Foundation, for as long as a thread needs them.
pub struct Platform;

impl Platform {
    pub fn start() -> windows::core::Result<Self> {
        // SAFETY: balanced by the calls in drop, on the same thread.
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
            if let Err(err) = MFStartup(MF_VERSION, MFSTARTUP_FULL) {
                CoUninitialize();
                return Err(err);
            }
        }
        Ok(Self)
    }
}

impl Drop for Platform {
    fn drop(&mut self) {
        // SAFETY: see start.
        unsafe {
            let _ = MFShutdown();
            CoUninitialize();
        }
    }
}

/// What the two recording threads report back.
#[derive(Default)]
pub struct Report {
    pub video: Option<Encoding>,
    pub audio: Option<(u32, u16)>,
    pub sound_problem: Option<String>,
    pub ended: Option<Ended>,
}

pub type SharedReport = Arc<Mutex<Report>>;

pub struct Recorder {
    stop: Arc<AtomicBool>,
    report: SharedReport,
    threads: Vec<JoinHandle<()>>,
}

impl Recorder {
    pub fn start(window: Window, settings: &Settings, ring: SharedRing) -> Result<Self, String> {
        let stop = Arc::new(AtomicBool::new(false));
        let report: SharedReport = Arc::default();
        let mut threads = Vec::new();

        let (s, r, q, wanted) = (stop.clone(), report.clone(), ring.clone(), settings.clone());
        threads.push(
            std::thread::Builder::new()
                .name("clips-video".into())
                .spawn(move || {
                    let result = match video::record(window, false, &wanted, &q, &r, &s) {
                        Ok(video::Outcome::NoPicture) => {
                            note("no picture from the window; trying the whole screen");
                            video::record(window, true, &wanted, &q, &r, &s)
                        }
                        other => other,
                    };
                    match result {
                        Ok(video::Outcome::Done) => {}
                        Ok(video::Outcome::NoPicture) => {
                            lock(&r).ended = Some(Ended::Failed(
                                "Windows gives no picture of this game. In the game's settings, choose borderless or windowed instead of full screen.".into(),
                            ));
                        }
                        Err(message) => lock(&r).ended = Some(Ended::Failed(message)),
                    }
                })
                .map_err(|err| err.to_string())?,
        );
        if settings.sound {
            let (s, r) = (stop.clone(), report.clone());
            threads.push(
                std::thread::Builder::new()
                    .name("clips-sound".into())
                    .spawn(move || {
                        if let Err(message) = audio::record(&ring, &r, &s) {
                            let mut report = lock(&r);
                            note(message.clone());
                            report.audio = None;
                            report.sound_problem = Some(message);
                        }
                    })
                    .map_err(|err| err.to_string())?,
            );
        }
        Ok(Self {
            stop,
            report,
            threads,
        })
    }

    pub fn encoding(&self) -> Option<Encoding> {
        let report = lock(&self.report);
        report.video.clone().map(|mut encoding| {
            encoding.audio = report.audio;
            encoding.sound_problem = report.sound_problem.clone();
            encoding
        })
    }

    pub fn ended(&self) -> Option<Ended> {
        lock(&self.report).ended.clone()
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        for thread in self.threads.drain(..) {
            let _ = thread.join();
        }
    }
}

/// The save key. Windows gives a key combination to one program only, so the
/// keyboard is also looked at directly: if NVIDIA or Discord already has this
/// one, or a game keeps it from Windows, it still works.
pub struct Hotkey {
    registered: bool,
    modifiers: HOT_KEY_MODIFIERS,
    key: u32,
    down: bool,
    last: Option<Instant>,
    /// Registered keys belong to the thread that asked for them.
    _here: std::marker::PhantomData<*const ()>,
}

const HOTKEY_ID: i32 = 0x0C11;
const ONE_PRESS: Duration = Duration::from_millis(600);

impl Hotkey {
    pub fn register(choice: &str) -> Option<Self> {
        let mut modifiers = HOT_KEY_MODIFIERS(MOD_NOREPEAT.0);
        let mut key = 0;
        for part in choice.split('+') {
            match part {
                "Alt" => modifiers |= MOD_ALT,
                "Ctrl" => modifiers |= MOD_CONTROL,
                "Shift" => modifiers |= MOD_SHIFT,
                name => {
                    key = match name.strip_prefix('F').and_then(|n| n.parse::<u32>().ok()) {
                        Some(n) => u32::from(VK_F1.0) + n - 1,
                        None => u32::from(name.bytes().next()?),
                    }
                }
            }
        }
        // SAFETY: a hot key for this thread, with no window.
        let registered = unsafe { RegisterHotKey(None, HOTKEY_ID, modifiers, key) }.is_ok();
        let mut made = Self {
            registered,
            modifiers,
            key,
            down: false,
            last: None,
            _here: std::marker::PhantomData,
        };
        // Held down right now is not a press.
        made.down = made.held();
        Some(made)
    }

    /// Another program has this key too.
    pub fn shared(&self) -> bool {
        !self.registered
    }

    fn held(&self) -> bool {
        // SAFETY: only reads the keyboard.
        let is_down = |key: u32| unsafe { GetAsyncKeyState(key as i32) } < 0;
        let as_asked = |modifier: HOT_KEY_MODIFIERS, key: VIRTUAL_KEY| {
            (self.modifiers & modifier).0 == 0 || is_down(u32::from(key.0))
        };
        is_down(self.key)
            && as_asked(MOD_ALT, VK_MENU)
            && as_asked(MOD_CONTROL, VK_CONTROL)
            && as_asked(MOD_SHIFT, VK_SHIFT)
    }

    pub fn pressed(&mut self) -> bool {
        let mut message = MSG::default();
        let mut pressed = false;
        // SAFETY: reads only this thread's hot key messages.
        while unsafe { PeekMessageW(&mut message, None, WM_HOTKEY, WM_HOTKEY, PM_REMOVE) }.as_bool()
        {
            pressed = true;
        }
        let held = self.held();
        pressed |= held && !self.down;
        self.down = held;
        // Both ways of noticing see the same press, a moment apart.
        if pressed && self.last.is_none_or(|last| last.elapsed() > ONE_PRESS) {
            self.last = Some(Instant::now());
            return true;
        }
        false
    }
}

impl Drop for Hotkey {
    fn drop(&mut self) {
        if self.registered {
            // SAFETY: registered by this thread.
            let _ = unsafe { UnregisterHotKey(None, HOTKEY_ID) };
        }
    }
}

/// A Windows sound, heard over the game without taking the screen.
pub fn confirm(saved: bool) {
    // SAFETY: plays a system sound.
    let _ = unsafe { MessageBeep(if saved { MB_ICONASTERISK } else { MB_ICONHAND }) };
}

pub fn local_stamp() -> String {
    // SAFETY: returns a plain value.
    let t = unsafe { GetLocalTime() };
    format!(
        "{:04}-{:02}-{:02} {:02}.{:02}.{:02}",
        t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond
    )
}

fn wide(path: &Path) -> Vec<u16> {
    path.as_os_str().encode_wide().chain([0, 0]).collect()
}

pub fn free_space(folder: &Path) -> Option<u64> {
    let folder = wide(folder);
    let mut free = 0;
    // SAFETY: the string is terminated and the output is ours.
    unsafe { GetDiskFreeSpaceExW(PCWSTR(folder.as_ptr()), Some(&mut free), None, None) }.ok()?;
    Some(free)
}

pub fn recycle(path: &Path) -> std::io::Result<()> {
    let from = wide(path);
    let mut operation = SHFILEOPSTRUCTW {
        wFunc: FO_DELETE,
        pFrom: PCWSTR(from.as_ptr()),
        fFlags: (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_SILENT | FOF_NOERRORUI).0 as u16,
        ..Default::default()
    };
    // SAFETY: `from` ends in two zeros and outlives the call.
    let result = unsafe { SHFileOperationW(&mut operation) };
    if result == 0 && !operation.fAnyOperationsAborted.as_bool() {
        Ok(())
    } else {
        Err(std::io::Error::other(
            "The clip could not be deleted. Close anything that is playing it and try again.",
        ))
    }
}
