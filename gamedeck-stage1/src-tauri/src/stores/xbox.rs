//! Xbox app and PC Game Pass. Each drive that holds Xbox games says so in a
//! small `.GamingRoot` file, and each game describes itself in two XML files.

use super::{folder_name, subfolders, FoundGame, StartWith, StoreScan};
use crate::pc::{self, Hive, Pc};
use roxmltree::{Document, Node};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

const PACKAGES: &str = r"Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\Repository\Packages";
const XBOX_APP: &str = r"shell:AppsFolder\Microsoft.GamingApp_8wekyb3d8bbwe!Microsoft.Xbox.App";

pub fn launcher(pc: &Pc) -> Option<StartWith> {
    pc.subkeys(Hive::CurrentUser, PACKAGES)
        .iter()
        .any(|package| package.starts_with("Microsoft.GamingApp_"))
        .then(|| StartWith::Link(XBOX_APP.to_string()))
}

/// `app_id` is Windows' own name for the app: `Package_publisher!App`.
pub fn start(app_id: &str) -> Option<StartWith> {
    let safe = app_id
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '-' | '_' | '!'));
    (safe && app_id.contains('!')).then(|| StartWith::Link(format!(r"shell:AppsFolder\{app_id}")))
}

pub fn scan(pc: &Pc) -> Result<StoreScan, String> {
    let mut scan = StoreScan::default();
    for library in pc.drives.iter().flat_map(|drive| libraries(drive)) {
        for folder in subfolders(&library) {
            let content = folder.join("Content");
            let content = if content.is_dir() {
                content
            } else {
                folder.clone()
            };
            if !content.join("appxmanifest.xml").is_file() {
                continue;
            }
            match read_game(&content, &folder) {
                Some(Some(game)) => scan.games.push(game),
                Some(None) => {}
                None => scan.unreadable += 1,
            }
        }
    }
    Ok(scan)
}

fn libraries(drive: &Path) -> Vec<PathBuf> {
    let mut folders = std::fs::read(drive.join(".GamingRoot"))
        .ok()
        .and_then(|raw| gaming_root(&raw))
        .unwrap_or_default()
        .iter()
        .map(|name| pc::join(drive, name))
        .collect::<Vec<_>>();
    let default = drive.join("XboxGames");
    if !folders.contains(&default) {
        folders.push(default);
    }
    folders.retain(|folder| folder.is_dir());
    folders
}

/// "RGBX", a count, then that many null-terminated UTF-16 folder names.
fn gaming_root(raw: &[u8]) -> Option<Vec<String>> {
    let body = raw.strip_prefix(b"RGBX")?;
    let count = u32::from_le_bytes(body.get(..4)?.try_into().ok()?) as usize;
    let units: Vec<u16> = body[4..]
        .as_chunks()
        .0
        .iter()
        .map(|pair| u16::from_le_bytes(*pair))
        .collect();
    Some(
        units
            .split(|unit| *unit == 0)
            .take(count.min(64))
            .map(String::from_utf16_lossy)
            .filter(|name| !name.is_empty())
            .collect(),
    )
}

/// `None` when the files make no sense, `Some(None)` for extra content.
fn read_game(content: &Path, folder: &Path) -> Option<Option<FoundGame>> {
    let manifest = pc::read_text(&content.join("appxmanifest.xml")).ok()?;
    let manifest = Document::parse(&manifest).ok()?;
    let config = pc::read_text(&content.join("MicrosoftGame.config")).unwrap_or_default();
    let config = Document::parse(&config).ok();

    let identity = first(&manifest, "Identity")?;
    let family = package_family(
        identity.attribute("Name")?,
        identity.attribute("Publisher")?,
    );
    let Some(app) = first(&manifest, "Application").and_then(|app| app.attribute("Id")) else {
        return Some(None);
    };

    let shown = config
        .as_ref()
        .and_then(|config| first(config, "ShellVisuals")?.attribute("DefaultDisplayName"));
    let declared = first(&manifest, "Properties").and_then(|properties| {
        properties
            .children()
            .find(|node| node.tag_name().name() == "DisplayName")?
            .text()
    });
    // "ms-resource:…" is a reference to a translation, not a name.
    let title = [shown, declared]
        .into_iter()
        .flatten()
        .map(str::trim)
        .find(|name| !name.is_empty() && !name.starts_with("ms-resource:"))
        .map_or_else(|| folder_name(folder), str::to_string);

    let exe = config
        .as_ref()
        .and_then(|config| first(config, "Executable")?.attribute("Name"))
        .map(|name| pc::join(content, name))
        .filter(|exe| exe.is_file());

    Some(Some(FoundGame {
        app_id: format!("{family}!{app}"),
        title,
        folder: folder.to_path_buf(),
        exe,
        ..Default::default()
    }))
}

fn first<'a, 'input>(document: &'a Document<'input>, tag: &str) -> Option<Node<'a, 'input>> {
    document
        .descendants()
        .find(|node| node.tag_name().name() == tag)
}

/// Windows names a package after itself and a 13-character code for its
/// publisher: the first 64 bits of a SHA-256, five bits per character.
fn package_family(name: &str, publisher: &str) -> String {
    const ALPHABET: &[u8; 32] = b"0123456789abcdefghjkmnpqrstvwxyz";
    let bytes: Vec<u8> = publisher
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect();
    let digest = Sha256::digest(bytes);
    let head = digest
        .iter()
        .take(8)
        .fold(0u128, |value, byte| value << 8 | u128::from(*byte))
        << 1;
    let code: String = (0..13)
        .rev()
        .map(|index| char::from(ALPHABET[(head >> (index * 5) & 31) as usize]))
        .collect();
    format!("{name}_{code}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pc::fake::FakePc;

    const MICROSOFT: &str =
        "CN=Microsoft Corporation, O=Microsoft Corporation, L=Redmond, S=Washington, C=US";

    /// A code everyone can check: every Microsoft Store app ends in it.
    #[test]
    fn the_publisher_code_matches_windows() {
        assert_eq!(
            package_family("Microsoft.WindowsStore", MICROSOFT),
            "Microsoft.WindowsStore_8wekyb3d8bbwe"
        );
    }

    fn marker(names: &[&str]) -> Vec<u8> {
        let mut raw = b"RGBX".to_vec();
        raw.extend((names.len() as u32).to_le_bytes());
        for name in names {
            raw.extend(name.encode_utf16().chain([0]).flat_map(u16::to_le_bytes));
        }
        raw
    }

    fn game(fake: &FakePc, folder: &str, application: &str, config: &str) {
        fake.file(
            &format!("{folder}/Content/appxmanifest.xml"),
            format!(
                r#"<?xml version="1.0" encoding="utf-8"?>
                <Package xmlns="http://schemas.microsoft.com/appx/manifest/foundation/windows10">
                  <Identity Name="Studio.Game" Publisher="{MICROSOFT}" Version="1.0.0.0"/>
                  <Properties><DisplayName>ms-resource:Title</DisplayName></Properties>
                  {application}
                </Package>"#
            ),
        );
        if !config.is_empty() {
            fake.file(&format!("{folder}/Content/MicrosoftGame.config"), config);
        }
    }

    #[test]
    fn games_are_found_on_every_drive() {
        let fake = FakePc::new();
        let application = r#"<Applications><Application Id="Game" Executable="GameLaunchHelper.exe"/></Applications>"#;
        game(
            &fake,
            "C/XboxGames/Halo",
            application,
            r#"<Game><ExecutableList><Executable Name="halo.exe" Id="Game"/></ExecutableList><ShellVisuals DefaultDisplayName="Halo Infinite"/></Game>"#,
        );
        let exe = fake.file("C/XboxGames/Halo/Content/halo.exe", "x");
        fake.file("D/.GamingRoot", marker(&["My Xbox"]));
        game(&fake, "D/My Xbox/Forza Horizon 5", application, "");
        // Extra content has nothing to start.
        game(&fake, "D/My Xbox/Some Pack", "", "");

        let games = scan(&fake.pc()).unwrap().games;
        assert_eq!(games.len(), 2);
        assert_eq!(games[0].title, "Halo Infinite");
        assert_eq!(games[0].exe, Some(exe));
        assert_eq!(games[0].app_id, "Studio.Game_8wekyb3d8bbwe!Game");
        assert_eq!(games[1].title, "Forza Horizon 5");
        assert_eq!(
            start(&games[0].app_id),
            Some(StartWith::Link(
                r"shell:AppsFolder\Studio.Game_8wekyb3d8bbwe!Game".into()
            ))
        );
        assert_eq!(start("no-app"), None);
        assert_eq!(start("a b!c"), None);
    }

    #[test]
    fn a_strange_marker_file_is_ignored() {
        assert_eq!(
            gaming_root(&marker(&["XboxGames", "Two"])),
            Some(vec!["XboxGames".into(), "Two".into()])
        );
        assert_eq!(gaming_root(b"RGB"), None);
        assert_eq!(gaming_root(b"XXXX\x01\0\0\0"), None);
        assert_eq!(gaming_root(b"RGBX\xFF\xFF\xFF\xFF"), Some(vec![]));
    }
}
