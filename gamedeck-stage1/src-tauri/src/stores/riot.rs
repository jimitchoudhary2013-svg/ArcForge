use super::{folder_name, is_plain_id, json_text, subfolders, FoundGame, StartWith, StoreScan};
use crate::pc::{self, Pc};
use serde_json::Value;
use std::path::{Path, PathBuf};

const TITLES: &[(&str, &str)] = &[
    ("valorant", "VALORANT"),
    ("league_of_legends", "League of Legends"),
    ("bacon", "Legends of Runeterra"),
    ("lion", "2XKO"),
];

fn client(pc: &Pc) -> Option<PathBuf> {
    let text = pc::read_text(&pc::join(
        &pc.program_data,
        "Riot Games/RiotClientInstalls.json",
    ))
    .ok()?;
    let installs: Value = serde_json::from_str(&text).ok()?;
    ["rc_live", "rc_default", "rc_beta"]
        .iter()
        .map(|key| json_text(&installs, key))
        .filter(|path| !path.is_empty())
        .map(pc::folder)
        .find(|exe| exe.is_file())
}

pub fn launcher(pc: &Pc) -> Option<StartWith> {
    client(pc).map(StartWith::program)
}

/// "valorant.live" → ("valorant", "live")
fn split_id(app_id: &str) -> Option<(&str, &str)> {
    app_id
        .rsplit_once('.')
        .filter(|(product, line)| is_plain_id(product) && is_plain_id(line))
}

pub fn start(pc: &Pc, app_id: &str) -> Option<StartWith> {
    let (product, line) = split_id(app_id)?;
    Some(StartWith::Program {
        exe: client(pc)?,
        args: vec![
            format!("--launch-product={product}"),
            format!("--launch-patchline={line}"),
        ],
        open_first: false,
    })
}

pub fn scan(pc: &Pc) -> Result<StoreScan, String> {
    let games = subfolders(&pc::join(&pc.program_data, "Riot Games/Metadata"))
        .iter()
        .filter_map(|entry| read_game(entry))
        .collect();
    Ok(StoreScan {
        games,
        unreadable: 0,
    })
}

fn read_game(entry: &Path) -> Option<FoundGame> {
    let app_id = folder_name(entry);
    let (product, _) = split_id(&app_id)?;
    let settings = pc::read_text(&entry.join(format!("{app_id}.product_settings.yaml"))).ok()?;
    let folder = pc::folder(&yaml_text(&settings, "product_install_full_path")?);
    // The client describes itself in the same place.
    if product.starts_with("riot_client") || !folder.is_dir() {
        return None;
    }
    let known = TITLES.iter().find(|(name, _)| *name == product);
    let title = match known {
        Some((_, title)) => title.to_string(),
        None => yaml_text(&settings, "shortcut_name")
            .map(|name| name.trim_end_matches(".lnk").to_string())
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| folder_name(&folder)),
    };
    Some(FoundGame {
        app_id,
        title,
        folder,
        ..Default::default()
    })
}

/// A top-level `key: "value"` line. All this file needs.
fn yaml_text(yaml: &str, key: &str) -> Option<String> {
    yaml.lines()
        .filter(|line| !line.starts_with(char::is_whitespace))
        .find_map(|line| line.strip_prefix(key)?.trim_start().strip_prefix(':'))
        .map(|value| value.trim().trim_matches(['"', '\'']).to_string())
        .filter(|value| !value.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pc::fake::FakePc;

    #[test]
    fn games_and_client_are_found() {
        let fake = FakePc::new();
        let client = fake.file("C/Riot Games/Riot Client/RiotClientServices.exe", "x");
        fake.file(
            "ProgramData/Riot Games/RiotClientInstalls.json",
            serde_json::json!({"rc_default": client, "rc_live": client}).to_string(),
        );
        for (id, dir, shortcut) in [
            ("valorant.live", "VALORANT/live", "VALORANT.lnk"),
            ("newgame.pbe", "NewGame", "New Game.lnk"),
            ("riot_client.live", "Riot Client", "Riot Client.lnk"),
        ] {
            fake.file(&format!("C/Riot Games/{dir}/x.txt"), "x");
            let folder = fake.path(&format!("C/Riot Games/{dir}"));
            fake.file(
                &format!("ProgramData/Riot Games/Metadata/{id}/{id}.product_settings.yaml"),
                format!(
                    "locale_data:\n    default_locale: \"en_US\"\nproduct_install_full_path: \"{}\"\nshortcut_name: \"{shortcut}\"\n",
                    folder.display().to_string().replace('\\', "/")
                ),
            );
        }

        let pc = fake.pc();
        let games = scan(&pc).unwrap().games;
        let titles: Vec<_> = games.iter().map(|game| game.title.as_str()).collect();
        assert_eq!(titles, ["New Game", "VALORANT"]);
        assert_eq!(
            start(&pc, "valorant.live"),
            Some(StartWith::Program {
                exe: client,
                args: vec![
                    "--launch-product=valorant".into(),
                    "--launch-patchline=live".into()
                ],
                open_first: false,
            })
        );
        assert_eq!(start(&pc, "valorant"), None);
    }
}
