use super::{folder_name, FoundGame, StartWith, StoreScan};
use crate::pc::{self, Pc};
use std::path::PathBuf;

/// Battle.net's name for a product, the code its launcher understands, and what
/// people call it. A product's name can carry a language ("diablo3_enus").
const PRODUCTS: &[(&str, &str, &str)] = &[
    ("wow", "WoW", "World of Warcraft"),
    ("diablo3", "D3", "Diablo III"),
    ("s1", "S1", "StarCraft"),
    ("s2", "S2", "StarCraft II"),
    ("hs_beta", "WTCG", "Hearthstone"),
    ("heroes", "Hero", "Heroes of the Storm"),
    ("prometheus", "Pro", "Overwatch 2"),
    ("fenris", "Fen", "Diablo IV"),
    ("osi", "OSI", "Diablo II: Resurrected"),
    ("anbs", "ANBS", "Diablo Immortal"),
    ("w3", "W3", "Warcraft III: Reforged"),
    ("rtro", "RTRO", "Blizzard Arcade Collection"),
    ("gryphon", "GRY", "Warcraft Rumble"),
    ("viper", "VIPR", "Call of Duty: Black Ops 4"),
    ("odin", "ODIN", "Call of Duty: Modern Warfare"),
    (
        "lazarus",
        "LAZR",
        "Call of Duty: Modern Warfare 2 Campaign Remastered",
    ),
    ("zeus", "ZEUS", "Call of Duty: Black Ops Cold War"),
    ("fore", "FORE", "Call of Duty: Vanguard"),
    ("auks", "AUKS", "Call of Duty"),
    ("wlby", "WLBY", "Crash Bandicoot 4: It's About Time"),
];

/// Parts of Battle.net itself.
const NOT_GAMES: &[&str] = &["agent", "agent_beta", "battle.net", "bna"];

fn product(uid: &str) -> Option<(&'static str, &'static str)> {
    let uid = uid.to_lowercase();
    // Classic is a separate game that merely starts with the same letters, and
    // it runs from its own file.
    if uid.starts_with("wow_classic") {
        return None;
    }
    PRODUCTS
        .iter()
        .find(|(name, _, _)| {
            uid.strip_prefix(name)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('_'))
        })
        .map(|(_, code, title)| (*code, *title))
}

fn client(pc: &Pc) -> Option<PathBuf> {
    pc.program_folder("Battle.net")
        .map(|folder| folder.join("Battle.net.exe"))
        .filter(|exe| exe.is_file())
        .or_else(|| pc.in_program_files(&["Battle.net/Battle.net.exe"]))
}

pub fn launcher(pc: &Pc) -> Option<StartWith> {
    client(pc).map(StartWith::program)
}

pub fn start(pc: &Pc, uid: &str) -> Option<StartWith> {
    let Some((code, _)) = product(uid) else {
        return Some(StartWith::OwnFile);
    };
    Some(StartWith::Program {
        exe: client(pc)?,
        args: vec![format!("--exec=launch {code}")],
        open_first: true,
    })
}

pub fn scan(pc: &Pc) -> Result<StoreScan, String> {
    let mut installs = std::fs::read(pc::join(&pc.program_data, "Battle.net/Agent/product.db"))
        .map(|raw| read_products(&raw))
        .unwrap_or_default();
    // Windows' list fills in anything missing from Battle.net's own.
    for program in pc.installed_programs() {
        let uid = program
            .uninstall
            .contains("Battle.net")
            .then(|| program.uninstall.split("--uid=").nth(1))
            .flatten()
            .and_then(|rest| rest.split_whitespace().next())
            .map(|uid| uid.trim_matches('"'));
        if let Some(uid) = uid {
            installs.push((uid.to_string(), program.location.clone()));
        }
    }

    let mut games: Vec<FoundGame> = Vec::new();
    for (uid, path) in installs {
        let folder = pc::folder(&path);
        let skip = NOT_GAMES.contains(&uid.to_lowercase().as_str())
            || path.is_empty()
            || !folder.is_dir()
            || games.iter().any(|known| known.app_id == uid);
        if skip {
            continue;
        }
        let title = product(&uid)
            .map(|(_, title)| title.to_string())
            .or_else(|| {
                pc.installed_programs()
                    .iter()
                    .find(|program| program.uninstall.contains(&format!("--uid={uid}")))
                    .map(|program| program.name.clone())
            })
            .filter(|title| !title.is_empty())
            .unwrap_or_else(|| folder_name(&folder));
        games.push(FoundGame {
            app_id: uid,
            title,
            folder,
            ..Default::default()
        });
    }
    Ok(StoreScan {
        games,
        unreadable: 0,
    })
}

/// `product.db` is a Protocol Buffers message: a list of products (field 1),
/// each with its name (1) and settings (3), whose first field is the folder.
fn read_products(raw: &[u8]) -> Vec<(String, String)> {
    let text = |bytes: &[u8]| String::from_utf8(bytes.to_vec()).unwrap_or_default();
    fields(raw)
        .filter(|(number, _)| *number == 1)
        .filter_map(|(_, install)| {
            let field = |wanted| fields(install).find(|(number, _)| *number == wanted);
            let uid = text(field(1)?.1);
            let settings = field(3)?.1;
            let folder = fields(settings).find(|(number, _)| *number == 1)?.1;
            Some((uid, text(folder)))
        })
        .filter(|(uid, folder)| !uid.is_empty() && !folder.is_empty())
        .collect()
}

/// The length-prefixed fields of a message; everything else is skipped.
/// Stops at the first thing that makes no sense.
fn fields(mut data: &[u8]) -> impl Iterator<Item = (u64, &[u8])> {
    std::iter::from_fn(move || loop {
        let tag = varint(&mut data)?;
        let (number, kind) = (tag >> 3, tag & 7);
        let skip = match kind {
            0 => {
                varint(&mut data)?;
                continue;
            }
            1 => 8,
            5 => 4,
            2 => {
                let length = usize::try_from(varint(&mut data)?).ok()?;
                let value = data.get(..length)?;
                data = &data[length..];
                return Some((number, value));
            }
            _ => return None,
        };
        data = data.get(skip..)?;
    })
}

fn varint(data: &mut &[u8]) -> Option<u64> {
    let mut value = 0u64;
    for shift in (0..64).step_by(7) {
        let (byte, rest) = data.split_first()?;
        *data = rest;
        value |= u64::from(byte & 0x7F) << shift;
        if byte & 0x80 == 0 {
            return Some(value);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pc::fake::FakePc;

    fn field(number: u8, value: &[u8]) -> Vec<u8> {
        let mut out = vec![number << 3 | 2];
        let mut length = value.len();
        while length >= 0x80 {
            out.push(length as u8 | 0x80);
            length >>= 7;
        }
        out.push(length as u8);
        out.extend_from_slice(value);
        out
    }

    fn install(uid: &str, folder: &str) -> Vec<u8> {
        let settings = [field(1, folder.as_bytes()), vec![4 << 3, 1]].concat();
        let product = [
            field(1, uid.as_bytes()),
            field(2, b"code"),
            field(3, &settings),
        ]
        .concat();
        field(1, &product)
    }

    #[test]
    fn the_products_file_is_read() {
        let long = "x".repeat(200);
        let db = [
            install("wow", "C:/WoW"),
            vec![5 << 3 | 5, 1, 2, 3, 4],
            install("s2", &long),
        ]
        .concat();
        assert_eq!(
            read_products(&db),
            [
                ("wow".to_string(), "C:/WoW".to_string()),
                ("s2".to_string(), long)
            ]
        );
    }

    #[test]
    fn a_damaged_products_file_is_survived() {
        let db = install("wow", "C:/WoW");
        for cut in 0..db.len() {
            read_products(&db[..cut]);
        }
        read_products(&[0xFF; 64]);
        assert!(read_products(b"").is_empty());
    }

    #[test]
    fn games_come_from_both_lists_once() {
        let mut fake = FakePc::new();
        fake.file("Program Files (x86)/Battle.net/Battle.net.exe", "x");
        fake.file("D/Hearthstone/Hearthstone.exe", "x");
        fake.file("D/Classic/WowClassic.exe", "x");
        let hearthstone = fake.path("D/Hearthstone").display().to_string();
        let classic = fake.path("D/Classic").display().to_string();
        fake.file(
            "ProgramData/Battle.net/Agent/product.db",
            [
                install("hs_beta", &hearthstone),
                install("agent", &fake.path("ProgramData").display().to_string()),
            ]
            .concat(),
        );
        for (uid, name, folder) in [
            ("hs_beta", "Hearthstone", &hearthstone),
            ("wow_classic", "World of Warcraft Classic", &classic),
        ] {
            let uninstall = format!(
                r#""C:\ProgramData\Battle.net\Agent\Blizzard Uninstaller.exe" --lang=enUS --uid={uid} --displayname="{name}""#
            );
            fake.program(
                name,
                &[
                    ("DisplayName", name),
                    ("InstallLocation", folder),
                    ("UninstallString", &uninstall),
                ],
            );
        }

        let pc = fake.pc();
        let games = scan(&pc).unwrap().games;
        let titles: Vec<_> = games.iter().map(|game| game.title.as_str()).collect();
        assert_eq!(titles, ["Hearthstone", "World of Warcraft Classic"]);

        let exe = fake.path("Program Files (x86)/Battle.net/Battle.net.exe");
        let args = vec!["--exec=launch WTCG".to_string()];
        assert_eq!(
            start(&pc, "hs_beta"),
            Some(StartWith::Program {
                exe,
                args,
                open_first: true
            })
        );
        assert_eq!(start(&pc, "wow_classic"), Some(StartWith::OwnFile));
    }

    #[test]
    fn products_are_told_apart() {
        assert_eq!(product("s2_enus").unwrap().1, "StarCraft II");
        assert_eq!(product("s2").unwrap().0, "S2");
        assert_eq!(product("diablo3_enus").unwrap().1, "Diablo III");
        assert_eq!(product("wowsomething"), None);
        assert_eq!(product("wow_classic_era"), None);
    }
}
