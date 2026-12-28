use super::{database, folder_name, is_plain_id, json_text, FoundGame, StartWith, StoreScan};
use crate::pc::{self, Pc};
use serde_json::Value;
use sqlx::Row;
use std::path::{Path, PathBuf};

pub fn launcher(pc: &Pc) -> Option<StartWith> {
    pc.program_folder("Amazon Games")
        .into_iter()
        .chain([pc::join(&pc.local_app_data, "Amazon Games/App")])
        .map(|folder| folder.join("Amazon Games.exe"))
        .find(|exe| exe.is_file())
        .map(StartWith::program)
}

pub fn start(app_id: &str) -> Option<StartWith> {
    is_plain_id(app_id).then(|| StartWith::Link(format!("amazon-games://play/{app_id}")))
}

pub fn scan(pc: &Pc) -> Result<StoreScan, String> {
    let list = pc::join(
        &pc.local_app_data,
        "Amazon Games/Data/Games/Sql/GameInstallInfo.sqlite",
    );
    if !list.is_file() {
        return Ok(StoreScan::default());
    }
    let installed = database::read(
        &list,
        "SELECT Id, ProductTitle, InstallDirectory FROM DbSet WHERE Installed = 1",
        |row| {
            Some((
                row.try_get::<String, _>(0).ok()?,
                row.try_get::<Option<String>, _>(1)
                    .ok()?
                    .unwrap_or_default(),
                row.try_get::<String, _>(2).ok()?,
            ))
        },
    )?;

    let games = installed
        .into_iter()
        .filter(|(id, _, _)| is_plain_id(id))
        .filter_map(|(app_id, title, folder)| {
            let folder = pc::folder(&folder);
            folder.is_dir().then(|| FoundGame {
                app_id,
                title: if title.trim().is_empty() {
                    folder_name(&folder)
                } else {
                    title
                },
                exe: main_file(&folder),
                folder,
                ..Default::default()
            })
        })
        .collect();
    Ok(StoreScan {
        games,
        unreadable: 0,
    })
}

fn main_file(folder: &Path) -> Option<PathBuf> {
    let text = pc::read_text(&folder.join("fuel.json")).ok()?;
    let fuel: Value = serde_json::from_str(&text).ok()?;
    let exe = pc::join(folder, json_text(fuel.get("Main")?, "Command"));
    exe.is_file().then_some(exe)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pc::fake::FakePc;

    #[test]
    fn installed_games_are_read_from_amazons_list() {
        let fake = FakePc::new();
        let list = fake.path("Local/Amazon Games/Data/Games/Sql/GameInstallInfo.sqlite");
        fake.file("D/Amazon/Fallout/Fallout.exe", "x");
        fake.file(
            "D/Amazon/Fallout/fuel.json",
            r#"{"Main": {"Command": "Fallout.exe"}}"#,
        );
        let folder = fake.path("D/Amazon/Fallout").display().to_string();
        let rows = format!(
            "INSERT INTO DbSet VALUES ('amzn1.adg.product.1', 'Fallout', '{folder}', 1), \
             ('amzn1.adg.product.2', 'Old', '{folder}', 0)"
        );
        database::create(
            &list,
            &["CREATE TABLE DbSet (Id TEXT, ProductTitle TEXT, InstallDirectory TEXT, Installed INTEGER)", &rows],
        );

        let games = scan(&fake.pc()).unwrap().games;
        assert_eq!(games.len(), 1);
        assert_eq!(games[0].title, "Fallout");
        assert_eq!(
            games[0].exe,
            Some(fake.path("D/Amazon/Fallout/Fallout.exe"))
        );
        assert_eq!(
            start("amzn1.adg.product.1"),
            Some(StartWith::Link(
                "amazon-games://play/amzn1.adg.product.1".into()
            ))
        );
    }

    #[test]
    fn a_damaged_list_is_an_error_not_an_empty_library() {
        let fake = FakePc::new();
        fake.file(
            "Local/Amazon Games/Data/Games/Sql/GameInstallInfo.sqlite",
            "this is not a database, but it is long enough to look at",
        );
        assert!(scan(&fake.pc()).is_err());
    }
}
