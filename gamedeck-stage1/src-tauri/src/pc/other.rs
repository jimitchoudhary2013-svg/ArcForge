//! Non-Windows build, so the project can be developed and tested elsewhere.
//!
//! `GAMEDECK_FAKE_PC` may point at a folder laid out like a Windows PC, with a
//! `registry.json` of `{"HKLM\\Path": {"Name": "value"}}`. Without it, no
//! launcher is ever found.

use super::{Hive, Pc, Registry};
use std::collections::BTreeMap;
use std::path::PathBuf;

pub(super) fn this_pc() -> Pc {
    let root = std::env::var_os("GAMEDECK_FAKE_PC")
        .map_or_else(|| PathBuf::from("/nonexistent"), PathBuf::from);
    let registry = std::fs::read(root.join("registry.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default();

    Pc::new(
        root.join("ProgramData"),
        vec![root.join("Program Files"), root.join("Program Files (x86)")],
        root.join("Local"),
        root.join("Roaming"),
        vec![root.join("C"), root.join("D")],
        Box::new(FileRegistry(registry)),
    )
}

struct FileRegistry(BTreeMap<String, BTreeMap<String, String>>);

fn full(hive: Hive, path: &str) -> String {
    let root = match hive {
        Hive::LocalMachine => "HKLM",
        Hive::CurrentUser => "HKCU",
    };
    format!(r"{root}\{path}").to_lowercase()
}

impl Registry for FileRegistry {
    fn subkeys(&self, hive: Hive, path: &str) -> Vec<String> {
        let prefix = format!("{}\\", full(hive, path));
        let mut names: Vec<String> = self
            .0
            .keys()
            .filter(|key| key.to_lowercase().starts_with(&prefix))
            .filter_map(|key| key[prefix.len()..].split('\\').next())
            .map(str::to_string)
            .collect();
        names.dedup();
        names
    }

    fn text(&self, hive: Hive, path: &str, name: &str) -> Option<String> {
        let wanted = full(hive, path);
        self.0
            .iter()
            .find(|(key, _)| key.to_lowercase() == wanted)
            .and_then(|(_, values)| values.get(name).cloned())
    }
}
