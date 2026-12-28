//! Editing Sunshine's list without its API.
//!
//! The list lives in Program Files, so saving it needs administrator rights.
//! GameDeck itself never runs as administrator: it starts a second copy of
//! itself that does this one thing and closes.

use super::Install;
use crate::pc::Pc;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

const LARGEST: u64 = 8 * 1024 * 1024;
const KEEP_BACKUPS: usize = 20;

pub const SAVE: &str = "--save-sunshine-list";
pub const RESTART: &str = "--restart-sunshine";

#[derive(Debug, thiserror::Error)]
pub enum FileError {
    #[error("Sunshine's list of games at {0} could not be read: {1}")]
    Unreadable(String, String),
    #[error("Sunshine's list of games is damaged, so GameDeck left it alone. Open Sunshine's page and check its Applications.")]
    Damaged,
    #[error("Windows needs your permission to change Sunshine's list. Nothing was changed.")]
    Declined,
    #[error("Sunshine's list of games could not be saved: {0}")]
    NotSaved(String),
}

/// The whole file, and the games in it.
pub fn read(apps_file: &Path) -> Result<(Value, Vec<Value>), FileError> {
    let unreadable =
        |reason: String| FileError::Unreadable(apps_file.display().to_string(), reason);
    let size = std::fs::metadata(apps_file)
        .map_err(|err| unreadable(err.to_string()))?
        .len();
    if size > LARGEST {
        return Err(unreadable("it is far too large".to_string()));
    }
    let text = crate::pc::read_text(apps_file).map_err(|err| unreadable(err.to_string()))?;
    let whole: Value = serde_json::from_str(&text).map_err(|_| FileError::Damaged)?;
    let apps = whole
        .get("apps")
        .and_then(Value::as_array)
        .cloned()
        .ok_or(FileError::Damaged)?;
    Ok((whole, apps))
}

/// Puts the games back into the file they came from.
pub fn compose(mut whole: Value, apps: Vec<Value>) -> String {
    whole["apps"] = Value::Array(apps);
    // Sunshine refuses to load a list without this.
    if !whole.get("env").is_some_and(Value::is_object) {
        whole["env"] = json!({});
    }
    serde_json::to_string_pretty(&whole).unwrap_or_default()
}

/// Copies the list somewhere safe. Always called before it is changed.
pub fn back_up(contents: &[u8], folder: &Path, now: i64) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(folder)?;
    let path = folder.join(format!("apps-{now}.json"));
    crate::art::write_whole(&path, contents)?;

    let mut old: Vec<PathBuf> = std::fs::read_dir(folder)?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name().is_some_and(|name| {
                let name = name.to_string_lossy();
                name.starts_with("apps-") && name.ends_with(".json")
            })
        })
        .collect();
    old.sort();
    let extra = old.len().saturating_sub(KEEP_BACKUPS);
    for path in &old[..extra] {
        let _ = std::fs::remove_file(path);
    }
    Ok(path)
}

/// Can the list be saved without asking for administrator rights?
pub fn is_writable(install: &Install) -> bool {
    let Some(folder) = install.apps_file.parent() else {
        return false;
    };
    let probe = folder.join(format!("gamedeck-{}.tmp", std::process::id()));
    let ok = std::fs::write(&probe, b"").is_ok();
    let _ = std::fs::remove_file(probe);
    ok
}

/// Saves the list, asking for administrator rights if they are needed. Blocks
/// until the user has answered.
pub fn save(install: &Install, contents: &str, scratch: &Path) -> Result<(), FileError> {
    if is_writable(install) {
        return crate::art::write_whole(&install.apps_file, contents.as_bytes())
            .map_err(|err| FileError::NotSaved(err.to_string()));
    }
    let request = scratch.join("sunshine-list.json");
    crate::art::write_whole(&request, contents.as_bytes())
        .map_err(|err| FileError::NotSaved(err.to_string()))?;
    let result = elevated(&[
        SAVE.to_string(),
        request.to_string_lossy().into_owned(),
        // The file sits where any program could change it before the user
        // answers. The command line cannot be changed, so it carries proof.
        checksum(contents.as_bytes()),
    ]);
    let _ = std::fs::remove_file(request);
    result
}

/// Restarts the service. Only call this after the user agreed to it.
pub fn restart() -> Result<(), FileError> {
    elevated(&[RESTART.to_string()])
}

fn checksum(contents: &[u8]) -> String {
    Sha256::digest(contents)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

#[cfg(windows)]
fn elevated(args: &[String]) -> Result<(), FileError> {
    use crate::launcher::{join_args, run_elevated_and_wait};
    let exe = std::env::current_exe().map_err(|err| FileError::NotSaved(err.to_string()))?;
    match run_elevated_and_wait(&exe, &join_args(args)) {
        Ok(0) => Ok(()),
        Ok(code) => Err(FileError::NotSaved(reason(code).to_string())),
        Err(err) if err.raw_os_error() == Some(1223) => Err(FileError::Declined),
        Err(err) => Err(FileError::NotSaved(err.to_string())),
    }
}

#[cfg(not(windows))]
fn elevated(_args: &[String]) -> Result<(), FileError> {
    Err(FileError::Declined)
}

// ------------------------------------------------- the administrator's side

const DONE: i32 = 0;
const NO_SUNSHINE: i32 = 3;
const TAMPERED: i32 = 4;
const INVALID: i32 = 5;
const WRITE_FAILED: i32 = 6;
const SERVICE_FAILED: i32 = 7;

#[cfg_attr(not(windows), allow(dead_code))]
fn reason(code: i32) -> &'static str {
    match code {
        NO_SUNSHINE => "Sunshine was not found",
        TAMPERED => "another program changed the new list before it could be saved",
        INVALID => "the new list was not valid",
        SERVICE_FAILED => "Windows could not restart Sunshine",
        _ => "Windows would not write the file",
    }
}

/// Runs instead of the app when started with one of the two switches above.
/// `None` means this is a normal start.
///
/// It trusts nothing it is told: it finds Sunshine itself, accepts only a file
/// that matches the checksum, and only if that is a proper list of games.
pub fn run_as_helper(args: &[String]) -> Option<i32> {
    match args.first().map(String::as_str) {
        Some(SAVE) => Some(match (args.get(1), args.get(2)) {
            (Some(file), Some(expected)) => helper_save(&Pc::this_one(), Path::new(file), expected),
            _ => INVALID,
        }),
        Some(RESTART) => Some(helper_restart()),
        _ => None,
    }
}

fn helper_save(pc: &Pc, file: &Path, expected: &str) -> i32 {
    let Some(install) = super::find(pc) else {
        return NO_SUNSHINE;
    };
    let Ok(contents) = std::fs::read(file) else {
        return TAMPERED;
    };
    if checksum(&contents) != expected {
        return TAMPERED;
    }
    let valid = contents.len() as u64 <= LARGEST
        && serde_json::from_slice::<Value>(&contents).is_ok_and(|list| {
            list.get("env").is_some_and(Value::is_object)
                && list
                    .get("apps")
                    .and_then(Value::as_array)
                    .is_some_and(|apps| {
                        apps.iter()
                            .all(|app| app.get("name").is_some_and(Value::is_string))
                    })
        });
    if !valid {
        return INVALID;
    }
    // A second backup right next to the original, for people who look there.
    let _ = std::fs::copy(
        &install.apps_file,
        install.apps_file.with_extension("json.before-gamedeck"),
    );
    match crate::art::write_whole(&install.apps_file, &contents) {
        Ok(()) => DONE,
        Err(_) => WRITE_FAILED,
    }
}

fn helper_restart() -> i32 {
    let system = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".to_string());
    let net = PathBuf::from(system).join("System32").join("net.exe");
    // Stopping fails if it was not running, which is fine.
    let _ = quiet(&net).args(["stop", "SunshineService"]).status();
    match quiet(&net).args(["start", "SunshineService"]).status() {
        Ok(status) if status.success() => DONE,
        _ => SERVICE_FAILED,
    }
}

fn quiet(program: &Path) -> std::process::Command {
    #[allow(unused_mut)]
    let mut command = std::process::Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pc::fake::FakePc;

    const LIST: &str =
        r#"{"env": {"PATH": "$(PATH);C:\\x"}, "apps": [{"name": "Desktop"}], "extra": 1}"#;

    fn with_sunshine() -> FakePc {
        let fake = FakePc::new();
        fake.file("Program Files/Sunshine/sunshine.exe", "x");
        fake.file("Program Files/Sunshine/config/apps.json", LIST);
        fake
    }

    fn list(fake: &FakePc) -> String {
        std::fs::read_to_string(fake.path("Program Files/Sunshine/config/apps.json")).unwrap()
    }

    #[test]
    fn everything_else_in_the_file_is_kept() {
        let fake = with_sunshine();
        let install = super::super::find(&fake.pc()).unwrap();
        let (whole, mut apps) = read(&install.apps_file).unwrap();
        apps.push(json!({"name": "Hades"}));
        save(&install, &compose(whole, apps), &fake.root).unwrap();
        let saved: Value = serde_json::from_str(&list(&fake)).unwrap();
        assert_eq!(saved["env"]["PATH"], r"$(PATH);C:\x");
        assert_eq!(saved["extra"], 1);
        assert_eq!(
            saved["apps"],
            json!([{"name": "Desktop"}, {"name": "Hades"}])
        );
    }

    #[test]
    fn a_damaged_list_is_never_written_over() {
        let fake = with_sunshine();
        let file = fake.file("Program Files/Sunshine/config/apps.json", "{ \"apps\": [");
        assert!(matches!(read(&file), Err(FileError::Damaged)));
        let file = fake.file("Program Files/Sunshine/config/apps.json", "[]");
        assert!(matches!(read(&file), Err(FileError::Damaged)));
        assert!(matches!(
            read(&fake.path("none.json")),
            Err(FileError::Unreadable(..))
        ));
    }

    #[test]
    fn the_helper_only_accepts_what_was_agreed() {
        let fake = with_sunshine();
        let good = compose(json!({}), vec![json!({"name": "Hades"})]);
        let file = fake.file("request.json", &good);
        let pc = fake.pc();

        // Swapped by something else while the prompt was open.
        assert_eq!(
            helper_save(&pc, &file, &checksum(b"something else")),
            TAMPERED
        );
        assert_eq!(list(&fake), LIST);

        for bad in [
            "",
            "[]",
            r#"{"env": {}, "apps": [{"cmd": "calc"}]}"#,
            r#"{"apps": []}"#,
        ] {
            let file = fake.file("bad.json", bad);
            assert_eq!(
                helper_save(&pc, &file, &checksum(bad.as_bytes())),
                INVALID,
                "{bad}"
            );
        }
        assert_eq!(list(&fake), LIST);

        assert_eq!(helper_save(&pc, &file, &checksum(good.as_bytes())), DONE);
        assert_eq!(list(&fake), good);
        let backup = fake.path("Program Files/Sunshine/config/apps.json.before-gamedeck");
        assert_eq!(std::fs::read_to_string(backup).unwrap(), LIST);
    }

    #[test]
    fn the_helper_needs_sunshine_to_be_there() {
        let fake = FakePc::new();
        let file = fake.file("request.json", "{}");
        assert_eq!(
            helper_save(&fake.pc(), &file, &checksum(b"{}")),
            NO_SUNSHINE
        );
    }

    #[test]
    fn a_normal_start_is_not_mistaken_for_the_helper() {
        assert_eq!(run_as_helper(&[]), None);
        assert_eq!(run_as_helper(&["--hidden".into()]), None);
        assert_eq!(run_as_helper(&[SAVE.into()]), Some(INVALID));
    }

    #[test]
    fn old_backups_are_cleared_but_recent_ones_stay() {
        let fake = FakePc::new();
        let folder = fake.path("backups");
        for now in 1000..1030 {
            back_up(b"{}", &folder, now).unwrap();
        }
        let left = std::fs::read_dir(&folder).unwrap().count();
        assert_eq!(left, KEEP_BACKUPS);
        assert!(folder.join("apps-1029.json").is_file());
        assert!(!folder.join("apps-1000.json").is_file());
    }
}
