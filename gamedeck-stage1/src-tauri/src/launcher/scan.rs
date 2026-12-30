//! Fallback process tracking.
//!
//! Job objects catch almost every child a game spawns, but not the case where a
//! storefront that was *already running* starts the game on our behalf (the
//! child then belongs to the storefront, not to us). For that we ask the OS
//! what is running out of the game's folder.
//!
//! The same answer decides what "Force quit" terminates, so it is deliberately
//! conservative. A process only counts as part of the game when all of these
//! hold:
//!   * it was not running before the launch,
//!   * it lives in the game's folder, and
//!   * that folder belongs to one game. In a shared folder (Downloads, the
//!     Windows directory, a drive root) only another copy of the very same
//!     executable counts.

use std::collections::HashSet;
use std::path::Path;
use sysinfo::{Process, ProcessesToUpdate, System};

/// Programs that can live inside a game's folder without being the game.
const IGNORED_PROCESS_NAMES: &[&str] = &[
    "steam.exe",
    "steamwebhelper.exe",
    "steamservice.exe",
    "epicgameslauncher.exe",
    "epicwebhelper.exe",
    "galaxyclient.exe",
    "galaxyclienthelper.exe",
    "gog galaxy notifications renderer.exe",
    "eadesktop.exe",
    "easteamproxy.exe",
    "origin.exe",
    "ubisoftconnect.exe",
    "upc.exe",
    "battle.net.exe",
    "easyanticheat.exe",
    "easyanticheat_eos.exe",
    "beservice.exe",
    "bedaisy.exe",
    "crashhandler.exe",
    "crashpad_handler.exe",
    "crashreportclient.exe",
    "ealaunchhelper.exe",
    "eabackgroundservice.exe",
    "gamelaunchhelper.exe",
    "ubisoftgamelauncher.exe",
    "ubisoftextension.exe",
    "riotclientservices.exe",
    "unitycrashhandler64.exe",
    "unitycrashhandler32.exe",
];

/// Folders whose direct contents are unrelated programs.
const SHARED_FOLDER_NAMES: &[&str] = &[
    "apps",
    "appdata",
    "common",
    "desktop",
    "documents",
    "downloads",
    "epic games",
    "games",
    "gog games",
    "local",
    "onedrive",
    "program files",
    "program files (x86)",
    "programdata",
    "programs",
    "public",
    "roaming",
    "steam",
    "steamapps",
    "steamlibrary",
    "temp",
    "tmp",
    "windowsapps",
    "xboxgames",
];

/// PID plus start time, because Windows reuses PIDs.
type ProcessKey = (u32, u64);

pub struct GameScanner {
    system: Option<System>,
    /// Empty when the game's own file is not known.
    exe: Vec<String>,
    folder: Option<Vec<String>>,
    already_running: HashSet<ProcessKey>,
}

impl GameScanner {
    /// Call this *before* starting the game: whatever is running now is
    /// remembered as "not ours".
    pub fn before_launch(exe: &Path, install_dir: Option<&Path>) -> Self {
        let mut scanner = Self::new(Some(exe), install_dir);
        scanner.already_running = scanner.matching().into_iter().map(|(key, _)| key).collect();
        scanner
    }

    /// The same, for a game another launcher will start. If the game itself is
    /// already open, that is the one meant.
    pub fn before_asking(exe: Option<&Path>, install_dir: Option<&Path>) -> Self {
        let mut scanner = Self::new(exe, install_dir);
        scanner.already_running = scanner
            .matching()
            .into_iter()
            .filter(|(_, is_the_game)| !is_the_game)
            .map(|(key, _)| key)
            .collect();
        scanner
    }

    fn new(exe: Option<&Path>, install_dir: Option<&Path>) -> Self {
        let folder = install_dir
            .map(|dir| parts(&dir.to_string_lossy()))
            .filter(|dir| !is_shared_folder(dir));

        Self {
            // Not fatal: without it we only lose the storefront fallback.
            system: System::new().ok(),
            exe: exe
                .map(|exe| parts(&exe.to_string_lossy()))
                .unwrap_or_default(),
            folder,
            already_running: HashSet::new(),
        }
    }

    pub fn any_alive(&mut self) -> bool {
        let known = std::mem::take(&mut self.already_running);
        let alive = self.matching().iter().any(|(key, _)| !known.contains(key));
        self.already_running = known;
        alive
    }

    /// The processes `any_alive` would report.
    pub fn pids(&mut self) -> HashSet<u32> {
        let known = std::mem::take(&mut self.already_running);
        let pids = self
            .matching()
            .into_iter()
            .map(|(key, _)| key)
            .filter(|key| !known.contains(key))
            .map(|(pid, _)| pid)
            .collect();
        self.already_running = known;
        pids
    }

    /// Terminates only what `any_alive` would report.
    pub fn kill_all(&mut self) {
        let known = std::mem::take(&mut self.already_running);
        let targets: HashSet<ProcessKey> = self
            .matching()
            .into_iter()
            .map(|(key, _)| key)
            .filter(|key| !known.contains(key))
            .collect();
        self.already_running = known;

        if let Some(system) = self.system.as_ref() {
            for process in system.processes().values() {
                if targets.contains(&key_of(process)) {
                    process.kill();
                }
            }
        }
    }

    /// Everything that belongs to the game, and whether it is the game's own
    /// file rather than something next to it.
    fn matching(&mut self) -> Vec<(ProcessKey, bool)> {
        let Some(system) = self.system.as_mut() else {
            return Vec::new();
        };
        system.refresh_processes(ProcessesToUpdate::All, true);

        let own_pid = std::process::id();
        system
            .processes()
            .values()
            .filter(|process| process.pid().as_u32() != own_pid)
            .filter_map(|process| {
                let path = parts(&process.exe()?.to_string_lossy());
                belongs_to_game(&path, &self.exe, self.folder.as_deref())
                    .then(|| (key_of(process), path == self.exe))
            })
            .collect()
    }
}

/// How many copies of a program are running.
pub fn count_running(exe: &Path) -> usize {
    let wanted = parts(&exe.to_string_lossy());
    let Ok(mut system) = System::new() else {
        return 0;
    };
    system.refresh_processes(ProcessesToUpdate::All, true);
    system
        .processes()
        .values()
        .filter_map(|process| process.exe())
        .filter(|path| parts(&path.to_string_lossy()) == wanted)
        .count()
}

fn key_of(process: &Process) -> ProcessKey {
    (process.pid().as_u32(), process.start_time())
}

/// Lowercased path components. Splits on both separators by hand so Windows
/// paths behave the same in tests on every host.
fn parts(path: &str) -> Vec<String> {
    path.trim_start_matches(r"\\?\")
        .split(['\\', '/'])
        .filter(|part| !part.is_empty())
        .map(str::to_lowercase)
        .collect()
}

fn belongs_to_game(candidate: &[String], exe: &[String], folder: Option<&[String]>) -> bool {
    if candidate.is_empty() {
        return false;
    }
    if candidate == exe {
        return true;
    }
    let Some(folder) = folder else {
        return false;
    };
    let ignored = candidate
        .last()
        .is_some_and(|name| IGNORED_PROCESS_NAMES.contains(&name.as_str()));

    !ignored && candidate.len() > folder.len() && candidate.starts_with(folder)
}

fn is_shared_folder(folder: &[String]) -> bool {
    let inside: &[String] = match folder.first() {
        Some(first) if first.ends_with(':') => &folder[1..],
        _ => folder,
    };
    match inside {
        [] => true,
        [first, ..] if first == "windows" => true,
        // C:\Users and C:\Users\<name>
        [first] if first == "users" => true,
        [first, _] if first == "users" => true,
        [.., last] => SHARED_FOLDER_NAMES.contains(&last.as_str()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shared(path: &str) -> bool {
        is_shared_folder(&parts(path))
    }

    fn belongs(candidate: &str, exe: &str, folder: &str) -> bool {
        let folder = parts(folder);
        let folder = (!is_shared_folder(&folder)).then_some(folder);
        belongs_to_game(&parts(candidate), &parts(exe), folder.as_deref())
    }

    #[test]
    fn shared_folders_are_recognised() {
        for path in [
            r"C:\",
            r"D:\Games",
            r"C:\Windows",
            r"C:\Windows\System32",
            r"C:\Program Files",
            r"C:\Program Files (x86)\Steam",
            r"C:\Program Files (x86)\Steam\steamapps\common",
            r"C:\Users\sam",
            r"C:\Users\sam\Downloads",
            r"C:\Users\sam\OneDrive\Desktop",
            r"C:\Users\sam\AppData\Local\Temp",
        ] {
            assert!(shared(path), "{path} should be treated as shared");
        }
    }

    #[test]
    fn a_games_own_folder_is_not_shared() {
        for path in [
            r"D:\Games\Hades",
            r"C:\Program Files (x86)\Steam\steamapps\common\Portal 2",
            r"C:\Users\sam\Downloads\Celeste",
        ] {
            assert!(!shared(path), "{path} belongs to one game");
        }
    }

    /// Force quit must never reach a neighbour of something in System32.
    #[test]
    fn neighbours_in_a_shared_folder_are_left_alone() {
        let exe = r"C:\Windows\System32\notepad.exe";
        let folder = r"C:\Windows\System32";
        assert!(belongs(exe, exe, folder));
        assert!(!belongs(r"C:\Windows\System32\svchost.exe", exe, folder));
        assert!(!belongs(r"C:\Windows\System32\cmd.exe", exe, folder));
    }

    #[test]
    fn a_games_helpers_count_but_other_games_do_not() {
        let exe = r"D:\Games\Portal\launcher.exe";
        let folder = r"D:\Games\Portal";
        assert!(belongs(r"D:\Games\Portal\bin\portal.exe", exe, folder));
        assert!(belongs(r"d:\games\PORTAL\bin\portal.exe", exe, folder));
        assert!(!belongs(r"D:\Games\Portal 2\portal2.exe", exe, folder));
        assert!(!belongs(r"D:\Games\Portal\steam.exe", exe, folder));
    }
}
