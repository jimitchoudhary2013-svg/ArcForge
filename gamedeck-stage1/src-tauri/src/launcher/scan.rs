//! Fallback process tracking.
//!
//! Job objects catch almost every child a game spawns, but not the case where a
//! storefront that was *already running* starts the game on our behalf (the
//! child then belongs to the storefront, not to us). When the job empties
//! suspiciously early we fall back to asking the OS whether anything is still
//! running out of the game's install folder.

use std::path::{Path, PathBuf};
use sysinfo::{ProcessesToUpdate, System};

/// Process names that live inside a game tree but are not the game, so finding
/// one running must not keep a session open forever.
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
    "crashreportclient.exe",
    "unitycrashhandler64.exe",
    "unitycrashhandler32.exe",
];

pub struct DirScanner {
    system: Option<System>,
    root: Option<PathBuf>,
}

impl DirScanner {
    pub fn new(root: Option<PathBuf>) -> Self {
        Self {
            // A failure here is not fatal: it only disables the fallback.
            system: System::new().ok(),
            root: root.map(normalize),
        }
    }

    /// Only consulted on Windows, where an elevated launch has no job object.
    #[allow(dead_code)]
    pub fn is_available(&self) -> bool {
        self.system.is_some() && self.root.is_some()
    }

    /// PIDs of live processes whose executable sits under the install folder.
    pub fn live_pids(&mut self) -> Vec<u32> {
        let (Some(system), Some(root)) = (self.system.as_mut(), self.root.as_ref()) else {
            return Vec::new();
        };

        // The default refresh kind already resolves executable paths.
        system.refresh_processes(ProcessesToUpdate::All, true);

        system
            .processes()
            .values()
            .filter_map(|process| {
                let exe = process.exe()?;
                if !is_under(exe, root) || is_ignored(exe) {
                    return None;
                }
                Some(process.pid().as_u32())
            })
            .collect()
    }

    /// Terminates anything the scanner would consider part of this game.
    pub fn kill_tracked(&mut self) -> usize {
        let Some(root) = self.root.clone() else {
            return 0;
        };
        let Some(system) = self.system.as_mut() else {
            return 0;
        };
        system.refresh_processes(ProcessesToUpdate::All, true);

        let mut killed = 0;
        for process in system.processes().values() {
            if let Some(exe) = process.exe() {
                if is_under(exe, &root) && !is_ignored(exe) && process.kill() {
                    killed += 1;
                }
            }
        }
        killed
    }
}

fn normalize(path: PathBuf) -> PathBuf {
    dunce::simplified(&path).to_path_buf()
}

/// Case-insensitive prefix test done component by component, so
/// `C:\Games\Portal` never matches `C:\Games\Portal 2`.
fn is_under(candidate: &Path, root: &Path) -> bool {
    let cand: Vec<String> = candidate
        .components()
        .map(|c| c.as_os_str().to_string_lossy().to_lowercase())
        .collect();
    let root: Vec<String> = root
        .components()
        .map(|c| c.as_os_str().to_string_lossy().to_lowercase())
        .collect();

    if root.is_empty() || root.len() >= cand.len() {
        return false;
    }
    cand.iter().zip(root.iter()).all(|(a, b)| a == b)
}

fn is_ignored(exe: &Path) -> bool {
    exe.file_name()
        .map(|n| {
            let name = n.to_string_lossy().to_lowercase();
            IGNORED_PROCESS_NAMES.contains(&name.as_str())
        })
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn is_under_matches_whole_components_only() {
        let root = Path::new("/games/portal");
        assert!(is_under(Path::new("/games/portal/bin/game"), root));
        assert!(!is_under(Path::new("/games/portal2/bin/game"), root));
        assert!(!is_under(Path::new("/games/portal"), root));
        assert!(!is_under(Path::new("/other/portal/game"), root));
    }

    #[test]
    fn is_under_ignores_case() {
        assert!(is_under(
            Path::new("/Games/Portal/Bin/Game.exe"),
            Path::new("/games/portal")
        ));
    }

    #[test]
    fn launcher_processes_are_ignored() {
        assert!(is_ignored(Path::new("/x/Steam.exe")));
        assert!(is_ignored(Path::new("/x/EasyAntiCheat.exe")));
        assert!(!is_ignored(Path::new("/x/Hades.exe")));
    }
}
