use super::{is_plain_id, FoundGame, StartWith, StoreScan};
use crate::pc::{self, Hive, Pc};
use std::path::{Path, PathBuf};

fn client(pc: &Pc) -> Option<PathBuf> {
    pc.text(
        Hive::LocalMachine,
        r"SOFTWARE\Rockstar Games\Launcher",
        "InstallFolder",
    )
    .map(|folder| pc::folder(&folder))
    .or_else(|| pc.program_folder("Rockstar Games Launcher"))
    .map(|folder| folder.join("Launcher.exe"))
    .filter(|exe| exe.is_file())
    .or_else(|| pc.in_program_files(&["Rockstar Games/Launcher/Launcher.exe"]))
}

pub fn launcher(pc: &Pc) -> Option<StartWith> {
    client(pc).map(StartWith::program)
}

pub fn start(pc: &Pc, folder: &Path) -> Option<StartWith> {
    Some(StartWith::Program {
        exe: client(pc)?,
        args: vec![
            "-launchTitleInFolder".to_string(),
            folder.to_string_lossy().into_owned(),
        ],
        open_first: false,
    })
}

/// Rockstar registers each game with Windows as `Launcher.exe … -uninstall=gta5`.
pub fn scan(pc: &Pc) -> Result<StoreScan, String> {
    let games = pc
        .installed_programs()
        .iter()
        .filter_map(|program| {
            let command = program.uninstall.to_lowercase();
            if !command.contains("launcher.exe") && !command.contains("uninstall.exe") {
                return None;
            }
            let id = command
                .rsplit_once("-uninstall=")?
                .1
                .trim_matches(['"', ' ']);
            let folder = pc::folder(&program.location);
            let ours = program.publisher.to_lowercase().contains("rockstar");
            (ours && is_plain_id(id) && !program.location.is_empty() && folder.is_dir()).then(
                || FoundGame {
                    app_id: id.to_string(),
                    title: program.name.clone(),
                    folder,
                    ..Default::default()
                },
            )
        })
        .collect();
    Ok(StoreScan {
        games,
        unreadable: 0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pc::fake::FakePc;

    #[test]
    fn games_are_recognised_by_how_they_uninstall() {
        let mut fake = FakePc::new();
        let client = fake.file("Program Files/Rockstar Games/Launcher/Launcher.exe", "x");
        fake.file("D/Rockstar/Red Dead Redemption 2/RDR2.exe", "x");
        let folder = fake.path("D/Rockstar/Red Dead Redemption 2");
        fake.program(
            "{RDR2}",
            &[
                ("DisplayName", "Red Dead Redemption 2"),
                ("Publisher", "Rockstar Games"),
                ("InstallLocation", &folder.display().to_string()),
                ("UninstallString", r#""C:\Program Files\Rockstar Games\Launcher\Launcher.exe" -enableFullMode -uninstall=rdr2"#),
            ],
        );
        fake.program(
            "Rockstar Games Launcher",
            &[
                ("DisplayName", "Rockstar Games Launcher"),
                ("Publisher", "Rockstar Games"),
                (
                    "InstallLocation",
                    &fake
                        .path("Program Files/Rockstar Games/Launcher")
                        .display()
                        .to_string(),
                ),
                (
                    "UninstallString",
                    r"C:\Program Files\Rockstar Games\Launcher\uninstall.exe",
                ),
            ],
        );

        let pc = fake.pc();
        let games = scan(&pc).unwrap().games;
        assert_eq!(games.len(), 1);
        assert_eq!(
            (games[0].app_id.as_str(), games[0].title.as_str()),
            ("rdr2", "Red Dead Redemption 2")
        );
        let Some(StartWith::Program { exe, args, .. }) = start(&pc, &games[0].folder) else {
            panic!("should start through the launcher");
        };
        assert_eq!(exe, client);
        assert_eq!(args[1], folder.display().to_string());
    }
}
