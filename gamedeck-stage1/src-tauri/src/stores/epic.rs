use super::{folder_name, is_plain_id, json_text, FoundGame, Picture, StartWith, StoreScan};
use crate::pc::{self, Pc};
use base64::Engine;
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Categories of things that are installed through Epic but are not games.
const NOT_GAMES: &[&str] = &[
    "plugins",
    "plugins/engine",
    "engines",
    "projects",
    "assets",
    "digitalextras",
];

fn data(pc: &Pc) -> PathBuf {
    pc.program_data
        .join("Epic")
        .join("EpicGamesLauncher")
        .join("Data")
}

pub fn launcher(pc: &Pc) -> Option<StartWith> {
    const PROGRAMS: [&str; 2] = [
        "Launcher/Portal/Binaries/Win64/EpicGamesLauncher.exe",
        "Launcher/Portal/Binaries/Win32/EpicGamesLauncher.exe",
    ];
    let installed = pc.program_folder("Epic Games Launcher").and_then(|folder| {
        PROGRAMS
            .iter()
            .map(|program| pc::join(&folder, program))
            .find(|path| path.is_file())
    });
    installed
        .or_else(|| {
            pc.in_program_files(&[
                "Epic Games/Launcher/Portal/Binaries/Win64/EpicGamesLauncher.exe",
                "Epic Games/Launcher/Portal/Binaries/Win32/EpicGamesLauncher.exe",
            ])
        })
        .map(StartWith::program)
}

/// Every readable manifest, and how many could not be read.
fn manifests(pc: &Pc) -> (Vec<Value>, usize) {
    let mut found = Vec::new();
    let mut unreadable = 0;
    let files = std::fs::read_dir(data(pc).join("Manifests"))
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "item"));
    for file in files {
        match pc::read_text(&file).map(|text| serde_json::from_str::<Value>(&text)) {
            Ok(Ok(manifest)) if manifest.is_object() => found.push(manifest),
            _ => unreadable += 1,
        }
    }
    (found, unreadable)
}

pub fn scan(pc: &Pc) -> Result<StoreScan, String> {
    let (manifests, unreadable) = manifests(pc);
    let pictures = if manifests.is_empty() {
        HashMap::new()
    } else {
        pictures(&data(pc).join("Catalog").join("catcache.bin"))
    };

    let mut scan = StoreScan {
        unreadable,
        ..Default::default()
    };
    for manifest in &manifests {
        let Some(mut game) = read_game(manifest) else {
            continue;
        };
        if let Some(found) = pictures.get(json_text(manifest, "CatalogItemId")) {
            game.cover = found.cover.iter().cloned().map(Picture::Web).collect();
            game.hero = found.hero.iter().cloned().map(Picture::Web).collect();
        }
        // The same game can have a leftover manifest from an older install.
        if !scan.games.iter().any(|known| known.app_id == game.app_id) {
            scan.games.push(game);
        }
    }
    Ok(scan)
}

fn read_game(manifest: &Value) -> Option<FoundGame> {
    let categories: Vec<&str> = manifest
        .get("AppCategories")
        .and_then(Value::as_array)
        .map(|list| list.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    let is_addon = categories.contains(&"addons") && !categories.contains(&"addons/launchable");
    let app_id = json_text(manifest, "AppName");
    let incomplete = manifest
        .get("bIsIncompleteInstall")
        .and_then(Value::as_bool);
    if is_addon
        || categories
            .iter()
            .any(|category| NOT_GAMES.contains(category))
        || app_id.starts_with("UE_")
        || !is_plain_id(app_id)
        || incomplete == Some(true)
    {
        return None;
    }

    let folder = pc::folder(json_text(manifest, "InstallLocation"));
    if !folder.is_dir() {
        return None;
    }
    let exe = pc::join(&folder, json_text(manifest, "LaunchExecutable"));
    Some(FoundGame {
        app_id: app_id.to_string(),
        title: Some(json_text(manifest, "DisplayName"))
            .filter(|title| !title.trim().is_empty())
            .map_or_else(|| folder_name(&folder), str::to_string),
        size: manifest
            .get("InstallSize")
            .and_then(Value::as_i64)
            .filter(|size| *size > 0),
        exe: exe.is_file().then_some(exe),
        folder,
        ..Default::default()
    })
}

pub fn start(pc: &Pc, app_id: &str) -> Option<StartWith> {
    let (manifests, _) = manifests(pc);
    let manifest = manifests
        .iter()
        .find(|manifest| json_text(manifest, "AppName") == app_id);
    link(
        app_id,
        manifest.map_or("", |found| json_text(found, "CatalogNamespace")),
        manifest.map_or("", |found| json_text(found, "CatalogItemId")),
    )
}

fn link(app_id: &str, namespace: &str, item: &str) -> Option<StartWith> {
    if !is_plain_id(app_id) {
        return None;
    }
    let app = if is_plain_id(namespace) && is_plain_id(item) {
        format!("{namespace}%3A{item}%3A{app_id}")
    } else {
        app_id.to_string()
    };
    Some(StartWith::Link(format!(
        "com.epicgames.launcher://apps/{app}?action=launch&silent=true"
    )))
}

#[derive(Default)]
struct Pictures {
    cover: Option<String>,
    hero: Option<String>,
}

/// The launcher keeps the store page of everything you own, in base64. It says
/// where the artwork is; the files themselves are on Epic's servers.
fn pictures(catalog: &Path) -> HashMap<String, Pictures> {
    let Some(items) = std::fs::read(catalog)
        .ok()
        .and_then(|raw| {
            base64::engine::general_purpose::STANDARD
                .decode(raw.trim_ascii())
                .ok()
        })
        .and_then(|json| serde_json::from_slice::<Vec<Value>>(&json).ok())
    else {
        return HashMap::new();
    };

    items
        .iter()
        .map(|item| {
            let find = |kinds: &[&str]| {
                let images = item.get("keyImages")?.as_array()?;
                kinds.iter().find_map(|kind| {
                    images
                        .iter()
                        .find(|image| json_text(image, "type") == *kind)
                        .map(|image| json_text(image, "url").to_string())
                        .filter(|url| url.starts_with("https://"))
                })
            };
            let pictures = Pictures {
                cover: find(&["DieselGameBoxTall", "OfferImageTall"]),
                hero: find(&["DieselGameBox", "OfferImageWide"]),
            };
            (json_text(item, "id").to_string(), pictures)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pc::fake::FakePc;
    use serde_json::json;

    const MANIFESTS: &str = "ProgramData/Epic/EpicGamesLauncher/Data/Manifests";

    fn item(fake: &FakePc, name: &str, extra: Value) {
        let folder = fake.path(&format!("D/Epic Games/{name}"));
        fake.file(&format!("D/Epic Games/{name}/Binaries/Win64/Game.exe"), "x");
        let mut manifest = json!({
            "AppName": name,
            "DisplayName": format!("{name}\u{2122}"),
            "InstallLocation": folder,
            "LaunchExecutable": "Binaries/Win64/Game.exe",
            "CatalogNamespace": "ns1",
            "CatalogItemId": format!("{name}-item"),
            "AppCategories": ["public", "games", "applications"],
            "InstallSize": 1000,
        });
        for (key, value) in extra.as_object().unwrap() {
            manifest[key] = value.clone();
        }
        fake.file(&format!("{MANIFESTS}/{name}.item"), manifest.to_string());
    }

    #[test]
    fn installed_games_are_found_and_extras_are_not() {
        let fake = FakePc::new();
        item(&fake, "Control", json!({}));
        item(
            &fake,
            "ControlDlc",
            json!({"AppCategories": ["public", "addons"]}),
        );
        item(
            &fake,
            "UE_5.4",
            json!({"AppCategories": ["public", "engines"]}),
        );
        item(&fake, "Downloading", json!({"bIsIncompleteInstall": true}));
        item(&fake, "Moved", json!({"InstallLocation": "Z:/gone"}));
        // Epic sometimes leaves an empty manifest behind.
        fake.file(&format!("{MANIFESTS}/broken.item"), "");

        let scan = super::super::scan(super::super::Store::Epic, &fake.pc()).unwrap();
        assert_eq!(scan.unreadable, 1);
        assert_eq!(scan.games.len(), 1);
        let game = &scan.games[0];
        assert_eq!(
            (game.app_id.as_str(), game.title.as_str()),
            ("Control", "Control")
        );
        assert_eq!(game.size, Some(1000));
        assert_eq!(
            game.exe,
            Some(fake.path("D/Epic Games/Control/Binaries/Win64/Game.exe"))
        );
    }

    #[test]
    fn games_start_through_the_launcher() {
        let fake = FakePc::new();
        item(&fake, "Control", json!({}));
        assert_eq!(
            start(&fake.pc(), "Control"),
            Some(StartWith::Link(
                "com.epicgames.launcher://apps/ns1%3AControl-item%3AControl?action=launch&silent=true".into()
            ))
        );
        // The manifest disappeared: Epic still understands the short form.
        assert_eq!(
            start(&fake.pc(), "Other"),
            Some(StartWith::Link(
                "com.epicgames.launcher://apps/Other?action=launch&silent=true".into()
            ))
        );
        assert_eq!(start(&fake.pc(), "a b"), None);
    }

    #[test]
    fn artwork_comes_from_the_launchers_own_catalogue() {
        let fake = FakePc::new();
        item(&fake, "Control", json!({}));
        let catalog = json!([{
            "id": "Control-item",
            "keyImages": [
                {"type": "DieselGameBox", "url": "https://cdn1.epicgames.com/wide.jpg"},
                {"type": "DieselGameBoxTall", "url": "https://cdn1.epicgames.com/tall.jpg"},
            ]
        }]);
        fake.file(
            "ProgramData/Epic/EpicGamesLauncher/Data/Catalog/catcache.bin",
            base64::engine::general_purpose::STANDARD.encode(catalog.to_string()),
        );
        let game = scan(&fake.pc()).unwrap().games.remove(0);
        assert_eq!(
            game.cover,
            [Picture::Web("https://cdn1.epicgames.com/tall.jpg".into())]
        );
        assert_eq!(
            game.hero,
            [Picture::Web("https://cdn1.epicgames.com/wide.jpg".into())]
        );
    }
}
