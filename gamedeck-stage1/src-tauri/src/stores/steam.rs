use super::vdf::Block;
use super::{folder_name, is_number, subfolders, FoundGame, Picture, StartWith, StoreScan};
use crate::pc::{self, Hive, Pc};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

const FULLY_INSTALLED: i64 = 4;
const PICTURES: &str = "https://shared.cloudflare.steamstatic.com/store_item_assets/steam/apps";

/// Installed through Steam, but not something to play.
pub fn is_tool(app_id: &str, title: &str) -> bool {
    app_id == "228980" // Steamworks Common Redistributables
        || app_id == "1007" // Steamworks SDK Redist
        || title.starts_with("Steam Linux Runtime")
        || title == "Proton"
        || title.starts_with("Proton ")
}

pub fn folder(pc: &Pc) -> Option<PathBuf> {
    [
        pc.text(Hive::CurrentUser, r"Software\Valve\Steam", "SteamPath"),
        pc.text(Hive::LocalMachine, r"SOFTWARE\Valve\Steam", "InstallPath"),
    ]
    .into_iter()
    .flatten()
    .map(|path| pc::folder(&path))
    .chain(pc.program_files.iter().map(|root| root.join("Steam")))
    .find(|folder| folder.join("steam.exe").is_file())
}

pub fn launcher(pc: &Pc) -> Option<StartWith> {
    folder(pc).map(|folder| StartWith::program(folder.join("steam.exe")))
}

pub fn start(app_id: &str) -> Option<StartWith> {
    is_number(app_id).then(|| StartWith::Link(format!("steam://rungameid/{app_id}")))
}

pub fn scan(pc: &Pc) -> Result<StoreScan, String> {
    let Some(steam) = folder(pc) else {
        return Ok(StoreScan::default());
    };
    let pictures = steam.join("appcache").join("librarycache");
    let played = last_played(&steam);

    let mut scan = StoreScan::default();
    for library in libraries(&steam) {
        let apps = library.join("steamapps");
        let manifests = std::fs::read_dir(&apps)
            .into_iter()
            .flatten()
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| {
                let name = folder_name(path);
                name.starts_with("appmanifest_") && name.ends_with(".acf")
            });
        for manifest in manifests {
            match read_manifest(&manifest, &apps) {
                Ok(Some(mut game)) => {
                    if scan.games.iter().any(|known| known.app_id == game.app_id) {
                        continue;
                    }
                    let id = &game.app_id;
                    game.cover = picture(&pictures, id, &["library_600x900", "library_capsule"])
                        .map(Picture::File)
                        .into_iter()
                        .chain([Picture::Web(format!("{PICTURES}/{id}/library_600x900.jpg"))])
                        .collect();
                    game.hero = picture(&pictures, id, &["library_hero"])
                        .map(Picture::File)
                        .into_iter()
                        .chain([Picture::Web(format!("{PICTURES}/{id}/library_hero.jpg"))])
                        .collect();
                    game.last_played = played.get(id).copied().filter(|when| *when > 0);
                    scan.games.push(game);
                }
                Ok(None) => {}
                Err(()) => scan.unreadable += 1,
            }
        }
    }
    Ok(scan)
}

/// Steam's own folder plus every other library, on any drive.
pub fn libraries(steam: &Path) -> Vec<PathBuf> {
    let mut libraries = vec![steam.to_path_buf()];
    let listed = [
        steam.join("steamapps").join("libraryfolders.vdf"),
        steam.join("config").join("libraryfolders.vdf"),
    ]
    .into_iter()
    .find_map(|path| pc::read_text(&path).ok())
    .unwrap_or_default();
    let listed = Block::parse(&listed);
    let Some(folders) = listed.block("libraryfolders") else {
        return libraries;
    };

    let is_index = |key: &str| key.chars().all(|ch| ch.is_ascii_digit());
    let current = folders
        .blocks()
        .filter(|(key, _)| is_index(key))
        .filter_map(|(_, folder)| folder.text("path"));
    // Until 2021 the path was written directly behind the number.
    let old = folders
        .texts()
        .filter(|(key, _)| is_index(key))
        .map(|(_, path)| path);
    for path in current.chain(old).map(pc::folder) {
        if path.is_dir() && !same_folder(&path, steam) && !libraries.contains(&path) {
            libraries.push(path);
        }
    }
    libraries
}

fn same_folder(a: &Path, b: &Path) -> bool {
    a.to_string_lossy()
        .eq_ignore_ascii_case(&b.to_string_lossy())
}

/// `Ok(None)` means the entry is fine but is not an installed game.
fn read_manifest(manifest: &Path, apps: &Path) -> Result<Option<FoundGame>, ()> {
    let text = pc::read_text(manifest).map_err(|_| ())?;
    let file = Block::parse(&text);
    let app = file.block("AppState").ok_or(())?;
    let app_id = app
        .text("appid")
        .filter(|id| is_number(id))
        .ok_or(())?
        .to_string();
    let title = app
        .text("name")
        .or_else(|| app.block("UserConfig")?.text("name"))
        .unwrap_or_default()
        .to_string();

    let installed = app.number("StateFlags").unwrap_or(0) & FULLY_INSTALLED != 0;
    let dir = app.text("installdir").unwrap_or_default();
    // Soundtracks live in "music" instead of "common" and are left out here.
    let folder = pc::join(&apps.join("common"), dir);
    if !installed || dir.is_empty() || is_tool(&app_id, &title) || !folder.is_dir() {
        return Ok(None);
    }

    Ok(Some(FoundGame {
        title: if title.trim().is_empty() {
            folder_name(&folder)
        } else {
            title
        },
        app_id,
        folder,
        size: app.number("SizeOnDisk").filter(|size| *size > 0),
        ..Default::default()
    }))
}

/// Steam has kept its pictures as `<id>_name.jpg`, `<id>/name.jpg` and
/// `<id>/<hash>/name.jpg`. Names may end in the client's language.
fn picture(cache: &Path, app_id: &str, names: &[&str]) -> Option<PathBuf> {
    let folder = cache.join(app_id);
    let mut files = pictures_in(&folder);
    for nested in subfolders(&folder) {
        files.extend(pictures_in(&nested));
    }
    names.iter().find_map(|name| {
        // The plain name before a localised or double-size one.
        let mut matches: Vec<&PathBuf> = files
            .iter()
            .filter(|path| {
                let file = folder_name(path);
                file.starts_with(name) && !file.contains("blur")
            })
            .collect();
        matches.sort_by_key(|path| folder_name(path).len());
        matches.first().map(|path| path.to_path_buf()).or_else(|| {
            let old = cache.join(format!("{app_id}_{name}.jpg"));
            old.is_file().then_some(old)
        })
    })
}

fn pictures_in(folder: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension().is_some_and(|ext| {
                ext.eq_ignore_ascii_case("jpg") || ext.eq_ignore_ascii_case("png")
            })
        })
        .collect()
}

/// When each game was last played on this PC, by app id.
fn last_played(steam: &Path) -> HashMap<String, i64> {
    let mut latest: HashMap<String, i64> = HashMap::new();
    for user in subfolders(&steam.join("userdata")) {
        let Ok(text) = pc::read_text(&user.join("config").join("localconfig.vdf")) else {
            continue;
        };
        let file = Block::parse(&text);
        let Some(apps) = file.at(&["UserLocalConfigStore", "Software", "Valve", "Steam", "apps"])
        else {
            continue;
        };
        for (id, app) in apps.blocks() {
            if let Some(when) = app.number("LastPlayed") {
                let known = latest.entry(id.to_string()).or_default();
                *known = when.max(*known);
            }
        }
    }
    latest
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pc::fake::FakePc;

    fn manifest(id: &str, name: &str, dir: &str, flags: u32) -> String {
        format!(
            "\"AppState\"\n{{\n\t\"appid\"\t\t\"{id}\"\n\t\"name\"\t\t\"{name}\"\n\t\"StateFlags\"\t\t\"{flags}\"\n\t\"installdir\"\t\t\"{dir}\"\n\t\"SizeOnDisk\"\t\t\"2048\"\n}}"
        )
    }

    fn steam_pc() -> FakePc {
        let mut fake = FakePc::new();
        fake.file("C/Steam/steam.exe", "x");
        // Steam writes its own path with forward slashes.
        let path = fake
            .path("C/Steam")
            .display()
            .to_string()
            .replace('\\', "/");
        fake.set(
            Hive::CurrentUser,
            r"Software\Valve\Steam",
            "SteamPath",
            path,
        );
        let second = fake.path("D/Library");
        fake.file(
            "C/Steam/steamapps/libraryfolders.vdf",
            format!(
                "\"libraryfolders\" {{ \"0\" {{ \"path\" \"{}\" }} \"1\" {{ \"path\" \"{}\" }} \"2\" {{ \"path\" \"Z:\\\\unplugged\" }} }}",
                fake.path("C/Steam").display().to_string().replace('\\', "\\\\"),
                second.display().to_string().replace('\\', "\\\\"),
            ),
        );
        fake.file("C/Steam/steamapps/common/Portal 2/portal2.exe", "x");
        fake.file(
            "C/Steam/steamapps/appmanifest_620.acf",
            manifest("620", "Portal 2", "Portal 2", 4),
        );
        fake.file("D/Library/steamapps/common/Hades/Hades.exe", "x");
        fake.file(
            "D/Library/steamapps/appmanifest_1145360.acf",
            manifest("1145360", "Hades", "Hades", 6),
        );
        fake
    }

    #[test]
    fn games_are_found_in_every_library() {
        let fake = steam_pc();
        let mut games = scan(&fake.pc()).unwrap().games;
        games.sort_by(|a, b| a.title.cmp(&b.title));
        let titles: Vec<_> = games.iter().map(|game| game.title.as_str()).collect();
        assert_eq!(titles, ["Hades", "Portal 2"]);
        assert_eq!(
            games[0].folder,
            fake.path("D/Library/steamapps/common/Hades")
        );
        assert_eq!(games[0].size, Some(2048));
    }

    #[test]
    fn things_that_are_not_playable_are_left_out() {
        let fake = steam_pc();
        fake.file("C/Steam/steamapps/common/Steamworks Shared/x.exe", "x");
        fake.file(
            "C/Steam/steamapps/appmanifest_228980.acf",
            manifest(
                "228980",
                "Steamworks Common Redistributables",
                "Steamworks Shared",
                4,
            ),
        );
        // Still downloading.
        fake.file("C/Steam/steamapps/common/Big Game/x.exe", "x");
        fake.file(
            "C/Steam/steamapps/appmanifest_99.acf",
            manifest("99", "Big Game", "Big Game", 1026),
        );
        // Uninstalled by deleting the folder.
        fake.file(
            "C/Steam/steamapps/appmanifest_98.acf",
            manifest("98", "Gone", "Gone", 4),
        );
        // Zeroed by a power cut.
        fake.file("C/Steam/steamapps/appmanifest_97.acf", [0u8; 64]);

        let scan = scan(&fake.pc()).unwrap();
        assert_eq!(scan.games.len(), 2);
        assert_eq!(scan.unreadable, 1);
    }

    #[test]
    fn covers_are_found_in_every_layout_steam_has_used() {
        let fake = steam_pc();
        let cache = fake.path("C/Steam/appcache/librarycache");
        let old = fake.file("C/Steam/appcache/librarycache/10_library_600x900.jpg", "x");
        let flat = fake.file("C/Steam/appcache/librarycache/20/library_600x900.jpg", "x");
        fake.file(
            "C/Steam/appcache/librarycache/20/library_600x900_2x.jpg",
            "x",
        );
        fake.file(
            "C/Steam/appcache/librarycache/30/aa/library_hero_blur.jpg",
            "x",
        );
        let hashed = fake.file(
            "C/Steam/appcache/librarycache/30/bb/library_capsule_french.jpg",
            "x",
        );
        let names = ["library_600x900", "library_capsule"];
        assert_eq!(picture(&cache, "10", &names), Some(old));
        assert_eq!(picture(&cache, "20", &names), Some(flat));
        assert_eq!(picture(&cache, "30", &names), Some(hashed));
        assert_eq!(picture(&cache, "30", &["library_hero"]), None);
        assert_eq!(picture(&cache, "40", &names), None);
    }

    #[test]
    fn steam_remembers_when_a_game_was_played() {
        let fake = steam_pc();
        fake.file(
            "C/Steam/userdata/1/config/localconfig.vdf",
            r#""UserLocalConfigStore" { "Software" { "valve" { "Steam" { "apps" { "620" { "LastPlayed" "1700000000" } } } } } }"#,
        );
        let games = scan(&fake.pc()).unwrap().games;
        let when = |id: &str| games.iter().find(|g| g.app_id == id).unwrap().last_played;
        assert_eq!(when("620"), Some(1_700_000_000));
        assert_eq!(when("1145360"), None);
    }

    #[test]
    fn only_numbers_become_links() {
        assert_eq!(
            start("620"),
            Some(StartWith::Link("steam://rungameid/620".into()))
        );
        assert_eq!(start("620\" & calc"), None);
    }
}
