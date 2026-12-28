//! Moonlight on this PC, for playing games that run on another one.

use crate::pc::{self, Pc};
use std::path::PathBuf;

pub fn find(pc: &Pc) -> Option<PathBuf> {
    pc.program_folder("Moonlight Game Streaming Client")
        .or_else(|| pc.program_folder("Moonlight"))
        .map(|folder| folder.join("Moonlight.exe"))
        .filter(|exe| exe.is_file())
        .or_else(|| pc.in_program_files(&["Moonlight Game Streaming/Moonlight.exe"]))
        .or_else(|| {
            [
                "Programs/Moonlight/Moonlight.exe",
                "Moonlight Game Streaming/Moonlight.exe",
            ]
            .iter()
            .map(|path| pc::join(&pc.local_app_data, path))
            .find(|exe| exe.is_file())
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pc::fake::FakePc;

    #[test]
    fn moonlight_is_found_where_its_installer_puts_it() {
        let fake = FakePc::new();
        assert_eq!(find(&fake.pc()), None);
        let exe = fake.file("Program Files/Moonlight Game Streaming/Moonlight.exe", "x");
        assert_eq!(find(&fake.pc()), Some(exe));
    }
}
