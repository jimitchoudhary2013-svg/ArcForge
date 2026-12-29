//! Working out what has to change in Sunshine's list. No files, no network.

use serde_json::{json, Value};
use sha2::{Digest, Sha256};

/// Written into the entries Galideck makes, so it can recognise them later.
/// Sunshine keeps fields it does not know.
const OWNER: &str = "gamedeck-id";
/// What the entry looked like when Galideck wrote it. If it looks different
/// now, somebody changed it on purpose and it is left alone.
const WRITTEN: &str = "gamedeck-written";

/// How Sunshine should start a game.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Run {
    /// Sunshine starts the file and ends the stream when it closes.
    Program {
        line: String,
        folder: Option<String>,
    },
    /// Something else starts the game, so the stream stays until it is quit.
    Launcher(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wanted {
    /// Stays the same for a game even if the library is started afresh.
    pub key: String,
    pub name: String,
    pub run: Run,
    pub picture: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Change {
    Add(Value),
    Replace(usize, Value),
    Remove(usize),
}

/// `$` starts a variable in Sunshine's list; `$$` is the character itself.
fn literal(text: &str) -> String {
    text.replace('$', "$$")
}

impl Wanted {
    /// The complete entry, in the form Sunshine's own page saves it. Older
    /// versions insist on every field being there.
    pub fn entry(&self) -> Value {
        let (line, folder, detached) = match &self.run {
            Run::Program { line, folder } => (
                literal(line),
                folder.as_deref().map(literal).unwrap_or_default(),
                Vec::new(),
            ),
            Run::Launcher(line) => (String::new(), String::new(), vec![literal(line)]),
        };
        let mut entry = json!({
            "name": literal(&self.name),
            "output": "",
            "cmd": line,
            "working-dir": folder,
            "detached": detached,
            "prep-cmd": [],
            "exclude-global-prep-cmd": false,
            "elevated": false,
            "auto-detach": true,
            "wait-all": true,
            "exit-timeout": 5,
            "image-path": self.picture.as_deref().map(literal).unwrap_or_default(),
        });
        let written = fingerprint(&entry);
        entry[OWNER] = json!(self.key);
        entry[WRITTEN] = json!(written);
        entry
    }
}

fn text<'a>(entry: &'a Value, field: &str) -> &'a str {
    entry.get(field).and_then(Value::as_str).unwrap_or_default()
}

/// Covers what a person can see and change on Sunshine's page. Empty and
/// missing mean the same, because Sunshine drops empty lists when saving.
fn fingerprint(entry: &Value) -> String {
    let mut seen = String::new();
    for field in ["name", "cmd", "working-dir", "output", "image-path"] {
        seen.push_str(text(entry, field));
        seen.push('\n');
    }
    for field in ["detached", "prep-cmd"] {
        if let Some(list) = entry.get(field).and_then(Value::as_array) {
            for item in list {
                seen.push_str(&item.to_string());
                seen.push('\n');
            }
        }
        seen.push(';');
    }
    let elevated = entry.get("elevated");
    if elevated == Some(&json!(true)) || elevated == Some(&json!("true")) {
        seen.push_str("elevated");
    }
    Sha256::digest(seen)
        .iter()
        .take(8)
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn owner(entry: &Value) -> Option<&str> {
    entry.get(OWNER).and_then(Value::as_str)
}

fn is_untouched(entry: &Value) -> bool {
    text(entry, WRITTEN) == fingerprint(entry)
}

/// An entry someone made themselves for the same game.
fn covers(entry: &Value, wanted: &Wanted) -> bool {
    let same = |a: &str, b: &str| a.trim().to_lowercase() == b.trim().to_lowercase();
    let line = match &wanted.run {
        Run::Program { line, .. } | Run::Launcher(line) => literal(line),
    };
    let runs_it = |command: &str| {
        same(command, &line) || same(command.trim_matches('"'), line.trim_matches('"'))
    };
    same(text(entry, "name"), &literal(&wanted.name))
        || runs_it(text(entry, "cmd"))
        || entry
            .get("detached")
            .and_then(Value::as_array)
            .is_some_and(|list| list.iter().filter_map(Value::as_str).any(runs_it))
}

/// Is this game offered by Sunshine, whoever put it there?
pub fn is_listed(apps: &[Value], wanted: &Wanted) -> bool {
    apps.iter()
        .any(|entry| owner(entry) == Some(&wanted.key) || covers(entry, wanted))
}

pub fn plan(apps: &[Value], wanted: &[Wanted]) -> Vec<Change> {
    let mut changes = Vec::new();
    for (index, entry) in apps.iter().enumerate() {
        let Some(key) = owner(entry) else {
            continue;
        };
        let first = apps.iter().position(|other| owner(other) == Some(key)) == Some(index);
        match wanted.iter().find(|wanted| wanted.key == key) {
            Some(wanted) if first => {
                let new = wanted.entry();
                if is_untouched(entry) && text(entry, WRITTEN) != text(&new, WRITTEN) {
                    changes.push(Change::Replace(index, new));
                }
            }
            _ => changes.push(Change::Remove(index)),
        }
    }
    changes.extend(
        wanted
            .iter()
            .filter(|wanted| !is_listed(apps, wanted))
            .map(|wanted| Change::Add(wanted.entry())),
    );
    changes
}

/// Saves one of Galideck's own entries as it already is. Sunshine reads its whole
/// list again after any save, which spares older versions a restart.
pub fn save_again(apps: &[Value]) -> Option<Change> {
    let index = apps.iter().position(|entry| owner(entry).is_some())?;
    Some(Change::Replace(index, apps[index].clone()))
}

/// Carries out a plan on the list itself.
pub fn apply(apps: &mut Vec<Value>, changes: &[Change]) {
    for change in changes {
        if let Change::Replace(index, entry) = change {
            apps[*index] = entry.clone();
        }
    }
    let gone: Vec<usize> = changes
        .iter()
        .filter_map(|change| match change {
            Change::Remove(index) => Some(*index),
            _ => None,
        })
        .collect();
    let mut index = 0;
    apps.retain(|_| {
        index += 1;
        !gone.contains(&(index - 1))
    });
    apps.extend(changes.iter().filter_map(|change| match change {
        Change::Add(entry) => Some(entry.clone()),
        _ => None,
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn steam(id: &str, name: &str) -> Wanted {
        Wanted {
            key: format!("steam/{id}"),
            name: name.into(),
            run: Run::Launcher(format!("steam://rungameid/{id}")),
            picture: Some(format!(r"C:\covers\{id}.png")),
        }
    }

    fn defaults() -> Vec<Value> {
        vec![
            json!({"name": "Desktop", "image-path": "desktop.png"}),
            json!({"name": "Steam Big Picture", "cmd": "steam://open/bigpicture", "image-path": "steam.png"}),
        ]
    }

    /// Applies until nothing is left to do, and checks that it settles.
    fn sync(apps: &mut Vec<Value>, wanted: &[Wanted]) -> usize {
        let changes = plan(apps, wanted);
        apply(apps, &changes);
        assert_eq!(
            plan(apps, wanted),
            [],
            "a second run should find nothing to do"
        );
        changes.len()
    }

    #[test]
    fn games_are_added_once_and_the_rest_is_left_alone() {
        let mut apps = defaults();
        let games = [steam("620", "Portal 2"), steam("730", "Counter-Strike 2")];
        assert_eq!(sync(&mut apps, &games), 2);
        assert_eq!(sync(&mut apps, &games), 0);
        assert_eq!(apps[..2], defaults()[..]);
        assert_eq!(apps[2]["detached"], json!(["steam://rungameid/620"]));
        assert_eq!(apps[2]["cmd"], "");
    }

    #[test]
    fn games_that_are_no_longer_wanted_are_taken_out() {
        let mut apps = defaults();
        sync(&mut apps, &[steam("620", "Portal 2"), steam("730", "CS2")]);
        sync(&mut apps, &[steam("730", "CS2")]);
        assert_eq!(apps.len(), 3);
        sync(&mut apps, &[]);
        assert_eq!(apps, defaults());
    }

    #[test]
    fn an_entry_the_user_made_is_respected() {
        let mut apps = defaults();
        apps.push(json!({"name": "portal 2", "cmd": "C:\\my\\way.bat"}));
        apps.push(json!({"name": "My shooter", "detached": ["steam://rungameid/730"]}));
        let before = apps.clone();
        let games = [steam("620", "Portal 2"), steam("730", "Counter-Strike 2")];
        assert_eq!(sync(&mut apps, &games), 0);
        assert!(is_listed(&apps, &games[1]));
        // Not even when the games are gone.
        assert_eq!(sync(&mut apps, &[]), 0);
        assert_eq!(apps, before);
    }

    #[test]
    fn a_changed_game_is_updated_unless_the_user_edited_the_entry() {
        let mut apps = defaults();
        sync(&mut apps, &[steam("620", "Portal 2"), steam("730", "CS")]);
        apps[3]["prep-cmd"] = json!([{"do": "set-resolution.exe", "undo": ""}]);

        let mut renamed = [steam("620", "Portal Two"), steam("730", "Counter-Strike 2")];
        renamed[0].picture = Some(r"C:\covers\new.png".into());
        assert_eq!(sync(&mut apps, &renamed), 1);
        assert_eq!(apps[2]["name"], "Portal Two");
        assert_eq!(apps[3]["name"], "CS", "an edited entry stays as it is");
    }

    /// Sunshine drops empty lists and may turn `false` into `"false"`.
    #[test]
    fn what_sunshine_does_when_saving_is_not_an_edit() {
        let mut apps = defaults();
        let game = steam("620", "Portal 2");
        sync(&mut apps, std::slice::from_ref(&game));
        let entry = apps[2].as_object_mut().unwrap();
        entry.remove("prep-cmd");
        entry.insert("elevated".into(), json!("false"));
        assert!(plan(&apps, std::slice::from_ref(&game)).is_empty());
        assert_eq!(plan(&apps, &[steam("620", "Portal II")]).len(), 1);
    }

    #[test]
    fn dollar_signs_are_not_variables() {
        let game = Wanted {
            key: "exe/x".into(),
            name: "Ca$h Out".into(),
            run: Run::Program {
                line: r#""D:\$Games\cash.exe" -a"#.into(),
                folder: Some(r"D:\$Games".into()),
            },
            picture: None,
        };
        let entry = game.entry();
        assert_eq!(entry["name"], "Ca$$h Out");
        assert_eq!(entry["cmd"], r#""D:\$$Games\cash.exe" -a"#);
        assert_eq!(entry["working-dir"], r"D:\$$Games");
        let mut apps = Vec::new();
        assert_eq!(sync(&mut apps, &[game]), 1);
    }

    #[test]
    fn saving_again_changes_nothing_and_never_uses_an_entry_of_the_user() {
        let mut apps = defaults();
        assert_eq!(save_again(&apps), None);
        sync(&mut apps, &[steam("620", "Portal 2")]);
        let before = apps.clone();
        let again = save_again(&apps).unwrap();
        assert!(matches!(again, Change::Replace(2, _)));
        apply(&mut apps, &[again]);
        assert_eq!(apps, before);
    }

    #[test]
    fn a_doubled_entry_is_cleaned_up() {
        let game = steam("620", "Portal 2");
        let mut apps = vec![game.entry(), game.entry()];
        sync(&mut apps, &[game]);
        assert_eq!(apps.len(), 1);
    }

    /// Every version's save code reads these without checking they exist.
    #[test]
    fn entries_carry_every_field_older_versions_need() {
        let entry = steam("620", "Portal 2").entry();
        for field in [
            "name",
            "cmd",
            "output",
            "prep-cmd",
            "detached",
            "image-path",
            "working-dir",
            "exclude-global-prep-cmd",
            "elevated",
            "auto-detach",
            "wait-all",
            "exit-timeout",
        ] {
            assert!(entry.get(field).is_some(), "{field}");
        }
    }
}
