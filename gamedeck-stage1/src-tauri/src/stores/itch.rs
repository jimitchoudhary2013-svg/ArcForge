use super::{database, folder_name, json_text, FoundGame, StartWith, StoreScan};
use crate::pc::{self, Pc};
use serde_json::Value;
use sqlx::Row;
use std::path::{Path, PathBuf};

pub fn launcher(pc: &Pc) -> Option<StartWith> {
    let folder = pc.local_app_data.join("itch");
    let state = pc::read_text(&folder.join("state.json")).ok()?;
    let state: Value = serde_json::from_str(&state).ok()?;
    let exe = folder
        .join(format!("app-{}", json_text(&state, "current")))
        .join("itch.exe");
    exe.is_file().then(|| StartWith::program(exe))
}

struct Install {
    id: String,
    title: String,
    kind: String,
    library: String,
    name: String,
    custom: String,
    verdict: String,
    size: i64,
}

pub fn scan(pc: &Pc) -> Result<StoreScan, String> {
    let list = pc::join(&pc.app_data, "itch/db/butler.db");
    if !list.is_file() {
        return Ok(StoreScan::default());
    }
    let installs = database::read(
        &list,
        "SELECT caves.id, games.title, games.classification, install_locations.path, \
                caves.install_folder_name, caves.custom_install_folder, caves.verdict, \
                caves.installed_size \
         FROM caves \
         LEFT JOIN games ON games.id = caves.game_id \
         LEFT JOIN install_locations ON install_locations.id = caves.install_location_id",
        |row| {
            let text = |index: usize| {
                row.try_get::<Option<String>, _>(index)
                    .ok()
                    .flatten()
                    .unwrap_or_default()
            };
            Some(Install {
                id: text(0),
                title: text(1),
                kind: text(2),
                library: text(3),
                name: text(4),
                custom: text(5),
                verdict: text(6),
                size: row.try_get::<Option<i64>, _>(7).ok().flatten().unwrap_or(0),
            })
        },
    )?;

    // Also sells tools, books and art packs.
    let games = installs
        .iter()
        .filter(|install| matches!(install.kind.as_str(), "" | "game"))
        .filter_map(read_game)
        .collect();
    Ok(StoreScan {
        games,
        unreadable: 0,
    })
}

fn read_game(install: &Install) -> Option<FoundGame> {
    let folder = if install.custom.is_empty() {
        if install.library.is_empty() || install.name.is_empty() {
            return None;
        }
        pc::folder(&install.library).join(&install.name)
    } else {
        pc::folder(&install.custom)
    };
    if !folder.is_dir() {
        return None;
    }
    // Browser games have nothing to start on their own.
    let exe = main_file(&folder, &install.verdict)?;
    Some(FoundGame {
        app_id: install.id.clone(),
        title: if install.title.is_empty() {
            folder_name(&folder)
        } else {
            install.title.clone()
        },
        size: (install.size > 0).then_some(install.size),
        exe: Some(exe),
        folder,
        ..Default::default()
    })
}

/// itch already worked out which file starts the game.
fn main_file(folder: &Path, verdict: &str) -> Option<PathBuf> {
    let verdict: Value = serde_json::from_str(verdict).ok()?;
    verdict
        .get("candidates")?
        .as_array()?
        .iter()
        .filter(|candidate| matches!(json_text(candidate, "flavor"), "windows" | "script-windows"))
        .map(|candidate| pc::join(folder, json_text(candidate, "path")))
        .find(|exe| exe.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pc::fake::FakePc;

    #[test]
    fn games_are_read_from_itchs_list() {
        let fake = FakePc::new();
        let exe = fake.file("D/itch/celeste-classic/Celeste.exe", "x");
        fake.file("D/itch/web-game/index.html", "x");
        fake.file("D/itch/tileset/a.png", "x");
        let library = format!(
            "INSERT INTO install_locations VALUES ('loc', '{}')",
            fake.path("D/itch").display()
        );
        database::create(
            &fake.path("Roaming/itch/db/butler.db"),
            &[
                "CREATE TABLE caves (id TEXT, game_id INTEGER, install_location_id TEXT, install_folder_name TEXT, custom_install_folder TEXT, verdict JSON, installed_size INTEGER)",
                "CREATE TABLE games (id INTEGER, title TEXT, classification TEXT)",
                "CREATE TABLE install_locations (id TEXT, path TEXT)",
                &library,
                "INSERT INTO games VALUES (1, 'Celeste Classic', 'game'), (2, 'Web Game', 'game'), (3, 'Tileset', 'assets')",
                r#"INSERT INTO caves VALUES
                    ('c1', 1, 'loc', 'celeste-classic', NULL, '{"candidates":[{"path":"Celeste.exe","flavor":"windows"}]}', 5000),
                    ('c2', 2, 'loc', 'web-game', NULL, '{"candidates":[{"path":"index.html","flavor":"html"}]}', 10),
                    ('c3', 3, 'loc', 'tileset', NULL, NULL, 10)"#,
            ],
        );
        let games = scan(&fake.pc()).unwrap().games;
        assert_eq!(games.len(), 1);
        assert_eq!(games[0].title, "Celeste Classic");
        assert_eq!(games[0].exe, Some(exe));
        assert_eq!(games[0].size, Some(5000));
    }
}
