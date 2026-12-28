use super::{is_number, json_text, FoundGame, Picture, StartWith, StoreScan};
use crate::pc::{self, Hive, Pc};
use serde_json::Value;
use std::path::{Path, PathBuf};

const GAMES: &str = r"SOFTWARE\GOG.com\Games";

pub fn launcher(pc: &Pc) -> Option<StartWith> {
    pc.text(
        Hive::LocalMachine,
        r"SOFTWARE\GOG.com\GalaxyClient\paths",
        "client",
    )
    .map(|folder| pc::folder(&folder).join("GalaxyClient.exe"))
    .filter(|exe| exe.is_file())
    .or_else(|| pc.in_program_files(&["GOG Galaxy/GalaxyClient.exe"]))
    .map(StartWith::program)
}

pub fn scan(pc: &Pc) -> Result<StoreScan, String> {
    let games = pc
        .subkeys(Hive::LocalMachine, GAMES)
        .iter()
        .filter(|id| is_number(id))
        .filter_map(|id| read_game(pc, id))
        .collect();
    Ok(StoreScan {
        games,
        unreadable: 0,
    })
}

fn read_game(pc: &Pc, id: &str) -> Option<FoundGame> {
    let value = |name: &str| pc.text(Hive::LocalMachine, &format!(r"{GAMES}\{id}"), name);
    // Extra content belongs to another game.
    if value("dependsOn").is_some() {
        return None;
    }
    let folder = pc::folder(&value("path")?);
    if !folder.is_dir() {
        return None;
    }

    let task = main_task(&folder, id);
    let exe = task
        .as_ref()
        .map(|task| task.exe.clone())
        .or_else(|| {
            value("exe")
                .or_else(|| value("launchCommand"))
                .map(|exe| pc::folder(&exe))
        })
        .filter(|exe| exe.is_file());

    Some(FoundGame {
        app_id: id.to_string(),
        title: value("gameName")?,
        args: task
            .as_ref()
            .map(|task| task.args.clone())
            .or_else(|| value("launchParam"))
            .unwrap_or_default(),
        working_dir: task
            .and_then(|task| task.working_dir)
            .or_else(|| value("workingDir").map(|dir| pc::folder(&dir)))
            .filter(|dir| dir.is_dir()),
        cover: cached_cover(pc, id)
            .map(Picture::File)
            .into_iter()
            .collect(),
        exe,
        folder,
        ..Default::default()
    })
}

struct Task {
    exe: PathBuf,
    args: String,
    working_dir: Option<PathBuf>,
}

/// The file GOG installs next to every game, saying what its Play button runs.
fn main_task(folder: &Path, id: &str) -> Option<Task> {
    let text = pc::read_text(&folder.join(format!("goggame-{id}.info"))).ok()?;
    let info: Value = serde_json::from_str(&text).ok()?;
    let task = info.get("playTasks")?.as_array()?.iter().find(|task| {
        task.get("isPrimary").and_then(Value::as_bool) == Some(true)
            && json_text(task, "type") != "URLTask"
    })?;
    let exe = pc::join(folder, json_text(task, "path"));
    exe.is_file().then(|| Task {
        exe,
        args: json_text(task, "arguments").to_string(),
        working_dir: Some(json_text(task, "workingDir"))
            .filter(|dir| !dir.is_empty())
            .map(|dir| pc::join(folder, dir)),
    })
}

/// Galaxy keeps the artwork it has shown, without saying which file is what.
/// The cover is the upright one.
fn cached_cover(pc: &Pc, id: &str) -> Option<PathBuf> {
    let cache = pc
        .program_data
        .join("GOG.com")
        .join("Galaxy")
        .join("webcache");
    super::subfolders(&cache)
        .iter()
        .flat_map(|user| {
            std::fs::read_dir(user.join("gog").join(id))
                .into_iter()
                .flatten()
        })
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter_map(|path| {
            let (width, height) = image::image_dimensions(&path).ok()?;
            let ratio = f64::from(height) / f64::from(width.max(1));
            (1.25..1.6).contains(&ratio).then_some((width, path))
        })
        .max()
        .map(|(_, path)| path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pc::fake::FakePc;
    use serde_json::json;

    fn install(fake: &mut FakePc, id: &str, name: &str) -> PathBuf {
        let folder = fake.path(&format!("D/GOG Games/{name}"));
        let exe = fake.file(&format!("D/GOG Games/{name}/game.exe"), "x");
        let key = format!(r"{GAMES}\{id}");
        fake.set(Hive::LocalMachine, &key, "gameName", name);
        fake.set(Hive::LocalMachine, &key, "path", folder.display());
        fake.set(Hive::LocalMachine, &key, "exe", exe.display());
        folder
    }

    #[test]
    fn games_come_from_the_registry_and_extras_are_skipped() {
        let mut fake = FakePc::new();
        install(&mut fake, "1207658924", "The Witcher 3");
        install(&mut fake, "1207658925", "Blood and Wine");
        let dlc = format!(r"{GAMES}\1207658925");
        fake.set(Hive::LocalMachine, &dlc, "dependsOn", "1207658924");

        let games = scan(&fake.pc()).unwrap().games;
        assert_eq!(games.len(), 1);
        assert_eq!(games[0].title, "The Witcher 3");
        assert_eq!(
            games[0].exe,
            Some(fake.path("D/GOG Games/The Witcher 3/game.exe"))
        );
    }

    #[test]
    fn the_play_button_of_the_game_wins_over_the_registry() {
        let mut fake = FakePc::new();
        install(&mut fake, "7", "Doom");
        let dosbox = fake.file("D/GOG Games/Doom/DOSBOX/dosbox.exe", "x");
        fake.file(
            "D/GOG Games/Doom/goggame-7.info",
            json!({"playTasks": [
                {"isPrimary": false, "type": "FileTask", "path": "setup.exe"},
                {"isPrimary": true, "type": "FileTask", "path": "DOSBOX\\dosbox.exe",
                 "arguments": "-conf \"..\\doom.conf\"", "workingDir": "DOSBOX"},
            ]})
            .to_string(),
        );
        let game = scan(&fake.pc()).unwrap().games.remove(0);
        assert_eq!(game.exe, Some(dosbox));
        assert_eq!(game.args, "-conf \"..\\doom.conf\"");
        assert_eq!(game.working_dir, Some(fake.path("D/GOG Games/Doom/DOSBOX")));
    }

    #[test]
    fn the_cover_is_the_upright_picture() {
        let mut fake = FakePc::new();
        install(&mut fake, "7", "Doom");
        for (name, width, height) in [("a", 1600, 740), ("b", 342, 482), ("c", 64, 64)] {
            let path = fake.file(
                &format!("ProgramData/GOG.com/Galaxy/webcache/1/gog/7/{name}.png"),
                "",
            );
            image::RgbImage::new(width, height).save(path).unwrap();
        }
        let game = scan(&fake.pc()).unwrap().games.remove(0);
        let cover = fake.path("ProgramData/GOG.com/Galaxy/webcache/1/gog/7/b.png");
        assert_eq!(game.cover, [Picture::File(cover)]);
    }
}
