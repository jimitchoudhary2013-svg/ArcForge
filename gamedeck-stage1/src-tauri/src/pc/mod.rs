//! What this PC looks like: its folders, drives and registry.
//!
//! Everything that looks for launchers goes through [`Pc`], so the lookups can
//! be tested against a made-up PC on any system.

#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows as platform;

#[cfg(not(windows))]
mod other;
#[cfg(not(windows))]
use other as platform;

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

const UNINSTALL: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Hive {
    LocalMachine,
    CurrentUser,
}

/// Read-only access to the registry. For `LocalMachine` both the 64-bit and the
/// 32-bit side are searched, because launchers use either.
pub trait Registry: Send + Sync {
    fn subkeys(&self, hive: Hive, path: &str) -> Vec<String>;
    fn text(&self, hive: Hive, path: &str, name: &str) -> Option<String>;
}

/// An entry of "Installed apps" in Windows Settings.
#[derive(Debug, Clone, Default)]
pub struct InstalledProgram {
    pub key: String,
    pub name: String,
    pub publisher: String,
    pub version: String,
    pub location: String,
    pub uninstall: String,
}

pub struct Pc {
    pub program_data: PathBuf,
    /// The 64-bit folder first, then the 32-bit one.
    pub program_files: Vec<PathBuf>,
    pub local_app_data: PathBuf,
    pub app_data: PathBuf,
    /// Built-in drives only: a network drive or an empty card reader can hang.
    pub drives: Vec<PathBuf>,
    registry: Box<dyn Registry>,
    programs: OnceLock<Vec<InstalledProgram>>,
}

impl Pc {
    pub fn this_one() -> Self {
        platform::this_pc()
    }

    fn new(
        program_data: PathBuf,
        program_files: Vec<PathBuf>,
        local_app_data: PathBuf,
        app_data: PathBuf,
        drives: Vec<PathBuf>,
        registry: Box<dyn Registry>,
    ) -> Self {
        Self {
            program_data,
            program_files,
            local_app_data,
            app_data,
            drives,
            registry,
            programs: OnceLock::new(),
        }
    }

    pub fn subkeys(&self, hive: Hive, path: &str) -> Vec<String> {
        self.registry.subkeys(hive, path)
    }

    /// A registry value, or `None` when it is missing or blank.
    pub fn text(&self, hive: Hive, path: &str, name: &str) -> Option<String> {
        self.registry
            .text(hive, path, name)
            .map(|value| value.trim().trim_matches('"').trim().to_string())
            .filter(|value| !value.is_empty())
    }

    pub fn installed_programs(&self) -> &[InstalledProgram] {
        self.programs.get_or_init(|| {
            let mut programs = Vec::new();
            for hive in [Hive::LocalMachine, Hive::CurrentUser] {
                for key in self.subkeys(hive, UNINSTALL) {
                    let path = format!(r"{UNINSTALL}\{key}");
                    let value = |name: &str| self.registry.text(hive, &path, name);
                    programs.push(InstalledProgram {
                        name: value("DisplayName").unwrap_or_default(),
                        publisher: value("Publisher").unwrap_or_default(),
                        version: value("DisplayVersion").unwrap_or_default(),
                        location: value("InstallLocation")
                            .map(|text| text.trim().trim_matches('"').to_string())
                            .unwrap_or_default(),
                        uninstall: value("UninstallString").unwrap_or_default(),
                        key,
                    });
                }
            }
            programs
        })
    }

    /// Where a program was installed, going by its exact name in Windows'
    /// list of installed apps.
    pub fn program_folder(&self, name: &str) -> Option<PathBuf> {
        self.installed_programs()
            .iter()
            .filter(|program| program.name == name && !program.location.is_empty())
            .map(|program| PathBuf::from(&program.location))
            .find(|folder| folder.is_dir())
    }

    /// The first of these files, relative to any "Program Files", that exists.
    pub fn in_program_files(&self, relative: &[&str]) -> Option<PathBuf> {
        relative
            .iter()
            .flat_map(|path| self.program_files.iter().map(move |root| join(root, path)))
            .find(|path| path.is_file())
    }
}

/// Joins a relative path written with either kind of slash, which is how it
/// comes out of launcher files.
pub fn join(root: &Path, relative: &str) -> PathBuf {
    let mut path = root.to_path_buf();
    path.extend(relative.split(['\\', '/']).filter(|part| !part.is_empty()));
    path
}

/// A folder as a launcher wrote it: mixed slashes, a trailing one, quotes.
pub fn folder(raw: &str) -> PathBuf {
    let raw = raw.trim().trim_matches('"').trim();
    if cfg!(windows) {
        let clean = raw.replace('/', "\\");
        let trimmed = clean.trim_end_matches('\\');
        // "C:" alone means "the current folder on C:", not the drive.
        if trimmed.ends_with(':') {
            return PathBuf::from(format!("{trimmed}\\"));
        }
        PathBuf::from(trimmed)
    } else {
        PathBuf::from(raw)
    }
}

/// Reads a text file whatever its encoding: launchers write UTF-8 with or
/// without a byte order mark, and a few still write UTF-16.
pub fn read_text(path: &Path) -> std::io::Result<String> {
    Ok(decode_text(&std::fs::read(path)?))
}

fn decode_text(bytes: &[u8]) -> String {
    let utf16 = |bytes: &[u8], from: fn([u8; 2]) -> u16| {
        let units: Vec<u16> = bytes.as_chunks().0.iter().map(|pair| from(*pair)).collect();
        String::from_utf16_lossy(&units)
    };
    match bytes {
        [0xEF, 0xBB, 0xBF, rest @ ..] => String::from_utf8_lossy(rest).into_owned(),
        [0xFF, 0xFE, rest @ ..] => utf16(rest, u16::from_le_bytes),
        [0xFE, 0xFF, rest @ ..] => utf16(rest, u16::from_be_bytes),
        _ => String::from_utf8_lossy(bytes).into_owned(),
    }
}

/// A PC made up for a test: folders under a temporary directory, and a registry
/// that is just a list.
#[cfg(test)]
pub mod fake {
    use super::*;
    use std::collections::BTreeMap;
    use std::sync::atomic::{AtomicU32, Ordering};

    #[derive(Default, Clone)]
    pub struct FakeRegistry(pub BTreeMap<(Hive, String), BTreeMap<String, String>>);

    impl Registry for FakeRegistry {
        fn subkeys(&self, hive: Hive, path: &str) -> Vec<String> {
            let prefix = format!("{}\\", path.to_lowercase());
            let mut names: Vec<String> = Vec::new();
            for (key_hive, key) in self.0.keys() {
                let lower = key.to_lowercase();
                if *key_hive == hive && lower.starts_with(&prefix) {
                    let name = key[prefix.len()..].split('\\').next().unwrap_or_default();
                    if !names.iter().any(|known| known.eq_ignore_ascii_case(name)) {
                        names.push(name.to_string());
                    }
                }
            }
            names
        }

        fn text(&self, hive: Hive, path: &str, name: &str) -> Option<String> {
            self.0
                .iter()
                .find(|((key_hive, key), _)| *key_hive == hive && key.eq_ignore_ascii_case(path))
                .and_then(|(_, values)| {
                    values
                        .iter()
                        .find(|(key, _)| key.eq_ignore_ascii_case(name))
                        .map(|(_, value)| value.clone())
                })
        }
    }

    /// Deletes itself afterwards.
    pub struct FakePc {
        pub root: PathBuf,
        pub registry: FakeRegistry,
    }

    static NEXT: AtomicU32 = AtomicU32::new(0);

    impl FakePc {
        pub fn new() -> Self {
            let root = std::env::temp_dir().join(format!(
                "gamedeck-pc-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            let _ = std::fs::remove_dir_all(&root);
            std::fs::create_dir_all(&root).unwrap();
            Self {
                root,
                registry: FakeRegistry::default(),
            }
        }

        pub fn path(&self, relative: &str) -> PathBuf {
            join(&self.root, relative)
        }

        /// Creates a file and every folder it needs. Returns its full path.
        pub fn file(&self, relative: &str, contents: impl AsRef<[u8]>) -> PathBuf {
            let path = self.path(relative);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, contents).unwrap();
            path
        }

        pub fn set(&mut self, hive: Hive, key: &str, name: &str, value: impl ToString) {
            self.registry
                .0
                .entry((hive, key.to_string()))
                .or_default()
                .insert(name.to_string(), value.to_string());
        }

        pub fn program(&mut self, key: &str, values: &[(&str, &str)]) {
            for (name, value) in values {
                self.set(
                    Hive::LocalMachine,
                    &format!(r"{UNINSTALL}\{key}"),
                    name,
                    value,
                );
            }
        }

        pub fn pc(&self) -> Pc {
            Pc::new(
                self.path("ProgramData"),
                vec![self.path("Program Files"), self.path("Program Files (x86)")],
                self.path("Local"),
                self.path("Roaming"),
                vec![self.path("C"), self.path("D")],
                Box::new(self.registry.clone()),
            )
        }
    }

    impl Drop for FakePc {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_files_are_read_in_any_encoding() {
        assert_eq!(decode_text(b"plain"), "plain");
        assert_eq!(decode_text(b"\xEF\xBB\xBFwith a mark"), "with a mark");
        let wide: Vec<u8> = [0xFF, 0xFE]
            .into_iter()
            .chain("Pok\u{e9}".encode_utf16().flat_map(u16::to_le_bytes))
            .collect();
        assert_eq!(decode_text(&wide), "Pok\u{e9}");
    }

    #[test]
    fn a_program_is_found_by_its_name_in_installed_apps() {
        let mut fake = fake::FakePc::new();
        let folder = fake.path("C/Tools/Launcher");
        std::fs::create_dir_all(&folder).unwrap();
        fake.program(
            "{1234}",
            &[
                ("DisplayName", "Some Launcher"),
                ("InstallLocation", &format!("\"{}\"", folder.display())),
            ],
        );
        fake.program("{5678}", &[("DisplayName", "Gone Launcher")]);

        let pc = fake.pc();
        assert_eq!(pc.program_folder("Some Launcher"), Some(folder));
        assert_eq!(pc.program_folder("Gone Launcher"), None);
    }
}
