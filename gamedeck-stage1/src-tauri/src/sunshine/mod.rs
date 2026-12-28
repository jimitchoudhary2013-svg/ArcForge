//! Publishing library games to Sunshine on this PC, so Moonlight can start them.
//!
//! Sunshine's own API is used whenever it can be. Without it, its list file is
//! edited, which needs administrator rights, so that only ever happens after
//! the user asked for it. Either way the old list is kept as a backup first.

pub mod api;
pub mod file;
pub mod plan;

use crate::pc::{self, Hive, Pc};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::path::PathBuf;
use std::time::Duration;

const SERVICE: &str = r"SYSTEM\CurrentControlSet\Services\SunshineService";
const DEFAULT_PORT: u16 = 47989;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Install {
    pub folder: PathBuf,
    pub exe: PathBuf,
    /// The list of games Sunshine offers.
    pub apps_file: PathBuf,
    /// The port Moonlight talks to. Sunshine's own page is on the next one.
    pub port: u16,
    pub has_service: bool,
    /// Newer versions notice an edited list by themselves.
    pub notices_changes: bool,
}

impl Install {
    pub fn web_port(&self) -> u16 {
        self.port.saturating_add(1)
    }

    pub fn web_page(&self) -> String {
        format!("https://localhost:{}", self.web_port())
    }

    /// Is something answering where Sunshine's page should be?
    pub fn is_running(&self) -> bool {
        let address = SocketAddr::from((Ipv4Addr::LOCALHOST, self.web_port()));
        TcpStream::connect_timeout(&address, Duration::from_millis(400)).is_ok()
    }
}

pub fn find(pc: &Pc) -> Option<Install> {
    let service = pc.text(Hive::LocalMachine, SERVICE, "ImagePath");
    // `"C:\Program Files\Sunshine\tools\sunshinesvc.exe"`, perhaps with arguments.
    let from_service = service.as_deref().map(|command| {
        let program = command.split('"').next().unwrap_or(command);
        pc::folder(program)
    });
    let folder = from_service
        .iter()
        .flat_map(|program| program.ancestors().skip(1).take(2).map(PathBuf::from))
        .chain(pc.program_folder("Sunshine"))
        .chain(pc.program_files.iter().map(|root| root.join("Sunshine")))
        .chain([pc::join(&pc.local_app_data, "Programs/Sunshine")])
        .find(|folder| folder.join("sunshine.exe").is_file())?;

    let config = folder.join("config");
    let settings = pc::read_text(&config.join("sunshine.conf")).unwrap_or_default();
    let apps_file = match setting(&settings, "file_apps") {
        Some(path) if PathBuf::from(path).is_absolute() => PathBuf::from(path),
        Some(path) => pc::join(&config, path),
        None => config.join("apps.json"),
    };
    let version = pc
        .installed_programs()
        .iter()
        .find(|program| program.name == "Sunshine")
        .map(|program| program.version.clone())
        .unwrap_or_default();

    Some(Install {
        exe: folder.join("sunshine.exe"),
        folder,
        apps_file,
        port: setting(&settings, "port")
            .and_then(|port| port.parse().ok())
            .unwrap_or(DEFAULT_PORT),
        has_service: service.is_some(),
        notices_changes: notices_changes(&version),
    })
}

fn setting<'a>(settings: &'a str, wanted: &str) -> Option<&'a str> {
    settings
        .lines()
        .filter(|line| !line.trim_start().starts_with('#'))
        .filter_map(|line| line.split_once('='))
        .find(|(key, _)| key.trim() == wanted)
        .map(|(_, value)| value.trim())
        .filter(|value| !value.is_empty())
}

/// Versions are dates: 2026.1214.917. That is the first one that reads the
/// list again whenever Moonlight asks for it.
fn notices_changes(version: &str) -> bool {
    let mut parts = version
        .trim_start_matches('v')
        .split('.')
        .map(|part| part.parse::<u32>().unwrap_or(0));
    let date = (parts.next().unwrap_or(0), parts.next().unwrap_or(0));
    date >= (2026, 1214)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pc::fake::FakePc;

    #[test]
    fn sunshine_is_found_through_its_service() {
        let mut fake = FakePc::new();
        fake.file("D/Tools/Sunshine/sunshine.exe", "x");
        fake.file(
            "D/Tools/Sunshine/config/sunshine.conf",
            "# port = 1\nport = 48000\n",
        );
        let service = fake.file("D/Tools/Sunshine/tools/sunshinesvc.exe", "x");
        fake.set(
            Hive::LocalMachine,
            SERVICE,
            "ImagePath",
            format!("\"{}\"", service.display()),
        );

        let install = find(&fake.pc()).unwrap();
        assert_eq!(install.folder, fake.path("D/Tools/Sunshine"));
        assert_eq!(
            install.apps_file,
            fake.path("D/Tools/Sunshine/config/apps.json")
        );
        assert_eq!((install.port, install.web_port()), (48000, 48001));
        assert!(install.has_service && !install.notices_changes);
    }

    #[test]
    fn a_copy_without_a_service_is_found_too() {
        let mut fake = FakePc::new();
        assert_eq!(find(&fake.pc()), None);
        fake.file("Program Files/Sunshine/sunshine.exe", "x");
        fake.program(
            "Sunshine",
            &[
                ("DisplayName", "Sunshine"),
                ("DisplayVersion", "2026.1227.43211"),
            ],
        );
        let install = find(&fake.pc()).unwrap();
        assert_eq!(install.web_page(), "https://localhost:47990");
        assert!(!install.has_service && install.notices_changes);
    }

    #[test]
    fn only_recent_versions_notice_changes() {
        for version in ["2026.1214.917", "v2026.1227.43211", "2027.103.1"] {
            assert!(notices_changes(version), "{version}");
        }
        for version in ["2025.924.154138", "2026.914.233613", "0.23.1", ""] {
            assert!(!notices_changes(version), "{version}");
        }
    }
}
