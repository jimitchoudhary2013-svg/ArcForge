use super::{folder_name, subfolders, FoundGame, StartWith, StoreScan};
use crate::pc::{self, Hive, Pc};
use roxmltree::Document;
use std::path::{Path, PathBuf};

/// Every EA game installs this next to itself, whoever sold it.
const DESCRIPTION: &str = "__Installer/installerdata.xml";
const APP: &str = r"SOFTWARE\Electronic Arts\EA Desktop";

/// Studios register the folder under their own name:
/// `SOFTWARE\Respawn\Apex` → `Install Dir`.
const STUDIOS: &[&str] = &[
    "EA Games",
    "EA Sports",
    "Electronic Arts",
    "BioWare",
    "Criterion Games",
    "DICE",
    "Maxis",
    "PopCap",
    "Respawn",
    "Origin Games",
];

pub fn launcher(pc: &Pc) -> Option<StartWith> {
    ["DesktopAppPath", "LauncherAppPath", "ClientPath"]
        .iter()
        .filter_map(|name| pc.text(Hive::LocalMachine, APP, name))
        .map(|path| pc::folder(&path))
        .find(|exe| exe.is_file())
        .or_else(|| {
            pc.in_program_files(&[
                "Electronic Arts/EA Desktop/EA Desktop/EADesktop.exe",
                "Electronic Arts/EA Desktop/EA Desktop/EALauncher.exe",
                "Origin/Origin.exe",
            ])
        })
        .map(StartWith::program)
}

pub fn scan(pc: &Pc) -> Result<StoreScan, String> {
    let mut scan = StoreScan::default();
    for folder in candidates(pc) {
        let description = pc::join(&folder, DESCRIPTION);
        // EA games bought on Steam are Steam's to list, even if Steam's own
        // records were unreadable.
        if !description.is_file() || in_steam_library(&folder) {
            continue;
        }
        let game = pc::read_text(&description)
            .ok()
            .and_then(|xml| read_game(&xml, &folder));
        match game {
            Some(game) if scan.games.iter().any(|known| known.folder == game.folder) => {}
            Some(game) => scan.games.push(game),
            None => scan.unreadable += 1,
        }
    }
    Ok(scan)
}

fn in_steam_library(folder: &Path) -> bool {
    folder
        .components()
        .any(|part| part.as_os_str().eq_ignore_ascii_case("steamapps"))
}

/// The EA app keeps its own list encrypted, so games are found by where
/// Windows and the app's settings say they were installed.
fn candidates(pc: &Pc) -> Vec<PathBuf> {
    let mut folders: Vec<PathBuf> = Vec::new();
    for studio in STUDIOS {
        let root = format!(r"SOFTWARE\{studio}");
        for game in pc.subkeys(Hive::LocalMachine, &root) {
            let key = format!(r"{root}\{game}");
            folders.extend(
                pc.text(Hive::LocalMachine, &key, "Install Dir")
                    .map(|path| pc::folder(&path)),
            );
        }
    }
    folders.extend(
        pc.installed_programs()
            .iter()
            .filter(|program| program.publisher.contains("Electronic Arts"))
            .filter(|program| !program.location.is_empty())
            .map(|program| pc::folder(&program.location)),
    );
    for library in libraries(pc) {
        folders.extend(subfolders(&library));
    }

    let mut unique: Vec<PathBuf> = Vec::new();
    for folder in folders {
        let known = unique.iter().any(|seen| {
            seen.to_string_lossy()
                .eq_ignore_ascii_case(&folder.to_string_lossy())
        });
        if !known {
            unique.push(folder);
        }
    }
    unique
}

fn libraries(pc: &Pc) -> Vec<PathBuf> {
    let mut libraries: Vec<PathBuf> = pc
        .program_files
        .iter()
        .flat_map(|root| [root.join("EA Games"), root.join("Origin Games")])
        .collect();
    // The folder picked in the EA app's settings.
    let settings = std::fs::read_dir(pc::join(&pc.local_app_data, "Electronic Arts/EA Desktop"))
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            let name = folder_name(path);
            name.starts_with("user_") && name.ends_with(".ini")
        });
    for file in settings {
        let text = pc::read_text(&file).unwrap_or_default();
        libraries.extend(
            text.lines()
                .filter_map(|line| line.split_once('='))
                .filter(|(key, _)| key.trim() == "user.downloadinplacedir")
                .map(|(_, path)| pc::folder(path)),
        );
    }
    libraries
}

fn read_game(xml: &str, folder: &Path) -> Option<FoundGame> {
    let document = Document::parse(xml).ok()?;
    let texts = |tag: &'static str| {
        document
            .descendants()
            .filter(move |node| node.has_tag_name(tag))
            .filter_map(|node| Some((node, node.text()?.trim())))
            .filter(|(_, text)| !text.is_empty())
    };

    let id = texts("contentID").next()?.1.to_string();
    let english = |node: &roxmltree::Node| {
        [Some(*node), node.parent()]
            .into_iter()
            .flatten()
            .any(|node| node.attribute("locale") == Some("en_US"))
    };
    // Newer games use <gameTitle locale="…">, older ones <localeInfo><title>.
    let title = texts("gameTitle")
        .chain(texts("title"))
        .find(|(node, _)| english(node))
        .or_else(|| texts("gameTitle").next())
        .map_or_else(|| folder_name(folder), |(_, title)| title.to_string());

    // `[HKEY_LOCAL_MACHINE\…\Install Dir]game.exe`: the part in brackets is the
    // folder we already have. Trial versions have their own entry.
    let exe = texts("filePath")
        .filter(|(node, _)| {
            !node.parent().is_some_and(|launcher| {
                launcher
                    .children()
                    .any(|child| child.has_tag_name("trial") && child.text() == Some("1"))
            })
        })
        .map(|(_, path)| path.rsplit(']').next().unwrap_or(path))
        .map(|relative| pc::join(folder, relative))
        .find(|exe| exe.is_file());

    Some(FoundGame {
        app_id: id,
        title,
        folder: folder.to_path_buf(),
        exe,
        ..Default::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pc::fake::FakePc;

    fn description(id: &str, title: &str, exe: &str) -> String {
        format!(
            r#"<?xml version="1.0" encoding="utf-8"?>
            <DiPManifest version="4.0">
              <contentIDs><contentID>{id}</contentID><contentID>999</contentID></contentIDs>
              <gameTitles>
                <gameTitle locale="de_DE">Das {title}</gameTitle>
                <gameTitle locale="en_US">{title}</gameTitle>
              </gameTitles>
              <runtime>
                <launcher uid="1"><trial>1</trial><filePath>[HKEY_LOCAL_MACHINE\SOFTWARE\EA Games\X\Install Dir]trial.exe</filePath></launcher>
                <launcher uid="2"><trial>0</trial><filePath>[HKEY_LOCAL_MACHINE\SOFTWARE\EA Games\X\Install Dir]{exe}</filePath></launcher>
              </runtime>
            </DiPManifest>"#
        )
    }

    #[test]
    fn games_are_found_wherever_they_were_registered() {
        let mut fake = FakePc::new();
        // In the default folder.
        fake.file("Program Files/EA Games/Dead Space/trial.exe", "x");
        let exe = fake.file("Program Files/EA Games/Dead Space/Dead Space.exe", "x");
        fake.file(
            "Program Files/EA Games/Dead Space/__Installer/installerdata.xml",
            description("16425677", "Dead Space", "Dead Space.exe"),
        );
        // Registered by its studio, on another drive.
        fake.file(
            "D/Stuff/Apex/__Installer/installerdata.xml",
            description("194908", "Apex Legends", "r5apex.exe"),
        );
        let folder = fake.path("D/Stuff/Apex");
        fake.set(
            Hive::LocalMachine,
            r"SOFTWARE\Respawn\Apex",
            "Install Dir",
            folder.display(),
        );
        // In the folder chosen in the app's settings.
        let library = fake.path("D/EA");
        fake.file(
            "Local/Electronic Arts/EA Desktop/user_1.ini",
            format!("a=b\nuser.downloadinplacedir={}", library.display()),
        );
        fake.file(
            "D/EA/Sims/__Installer/installerdata.xml",
            description("1", "The Sims 4", "TS4.exe"),
        );

        let mut games = scan(&fake.pc()).unwrap().games;
        games.sort_by(|a, b| a.title.cmp(&b.title));
        let titles: Vec<_> = games.iter().map(|game| game.title.as_str()).collect();
        assert_eq!(titles, ["Apex Legends", "Dead Space", "The Sims 4"]);
        assert_eq!(games[1].exe, Some(exe));
        assert_eq!(games[1].app_id, "16425677");
    }

    #[test]
    fn games_bought_on_steam_are_left_to_steam() {
        let mut fake = FakePc::new();
        fake.file(
            "C/Steam/steamapps/common/Titanfall2/__Installer/installerdata.xml",
            description("1", "Titanfall 2", "Titanfall2.exe"),
        );
        let folder = fake.path("C/Steam/steamapps/common/Titanfall2");
        fake.set(
            Hive::LocalMachine,
            r"SOFTWARE\Respawn\Titanfall2",
            "Install Dir",
            folder.display(),
        );
        assert!(scan(&fake.pc()).unwrap().games.is_empty());
    }

    #[test]
    fn a_damaged_description_is_reported_not_guessed() {
        let fake = FakePc::new();
        fake.file(
            "Program Files/EA Games/Broken/__Installer/installerdata.xml",
            "<DiPManifest><oops",
        );
        let scan = scan(&fake.pc()).unwrap();
        assert_eq!((scan.games.len(), scan.unreadable), (0, 1));
    }
}
