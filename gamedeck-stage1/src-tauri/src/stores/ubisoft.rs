use super::{folder_name, is_number, FoundGame, StartWith, StoreScan};
use crate::pc::{self, Hive, Pc};

const LAUNCHER: &str = r"SOFTWARE\Ubisoft\Launcher";

pub fn launcher(pc: &Pc) -> Option<StartWith> {
    pc.text(Hive::LocalMachine, LAUNCHER, "InstallDir")
        .map(|folder| pc::folder(&folder))
        .into_iter()
        .flat_map(|folder| [folder.join("UbisoftConnect.exe"), folder.join("upc.exe")])
        .find(|exe| exe.is_file())
        .or_else(|| pc.in_program_files(&["Ubisoft/Ubisoft Game Launcher/UbisoftConnect.exe"]))
        .map(StartWith::program)
}

pub fn start(app_id: &str) -> Option<StartWith> {
    is_number(app_id).then(|| StartWith::Link(format!("uplay://launch/{app_id}/0")))
}

pub fn scan(pc: &Pc) -> Result<StoreScan, String> {
    let installs = format!(r"{LAUNCHER}\Installs");
    let games = pc
        .subkeys(Hive::LocalMachine, &installs)
        .into_iter()
        .filter(|id| is_number(id))
        .filter_map(|id| {
            let key = format!(r"{installs}\{id}");
            let folder = pc::folder(&pc.text(Hive::LocalMachine, &key, "InstallDir")?);
            if !folder.is_dir() {
                return None;
            }
            // Windows' list of installed apps has the proper name.
            let entry = format!("Uplay Install {id}");
            let title = pc
                .installed_programs()
                .iter()
                .find(|program| program.key.eq_ignore_ascii_case(&entry))
                .map(|program| program.name.clone())
                .filter(|name| !name.trim().is_empty())
                .unwrap_or_else(|| folder_name(&folder));
            Some(FoundGame {
                app_id: id,
                title,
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pc::fake::FakePc;

    #[test]
    fn games_get_their_proper_name() {
        let mut fake = FakePc::new();
        for (id, dir) in [("635", "Rainbow Six Siege"), ("720", "Anno")] {
            fake.file(&format!("D/Ubi/{dir}/game.exe"), "x");
            let path = fake.path(&format!("D/Ubi/{dir}")).display().to_string();
            let key = format!(r"{LAUNCHER}\Installs\{id}");
            fake.set(
                Hive::LocalMachine,
                &key,
                "InstallDir",
                format!("{}/", path.replace('\\', "/")),
            );
        }
        fake.program(
            "Uplay Install 635",
            &[("DisplayName", "Tom Clancy's Rainbow Six Siege")],
        );

        let mut games = scan(&fake.pc()).unwrap().games;
        games.sort_by(|a, b| a.title.cmp(&b.title));
        assert_eq!(games[0].title, "Anno");
        assert_eq!(games[1].title, "Tom Clancy's Rainbow Six Siege");
        assert_eq!(
            start("635"),
            Some(StartWith::Link("uplay://launch/635/0".into()))
        );
    }
}
