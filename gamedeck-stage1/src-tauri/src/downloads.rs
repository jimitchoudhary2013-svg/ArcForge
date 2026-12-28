//! What Steam is installing, read from the files Steam itself keeps. ARCFORGE
//! asks Steam to install something and then only reports what Steam wrote down:
//! it never guesses, and it cannot pause or cancel in Steam's place.

use crate::pc::{self, Hive, Pc};
use crate::stores::{steam, Block};
use crate::util::now_unix;
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::time::{Duration, SystemTime};

/// Where the installs asked for from here are remembered.
pub const REQUESTS: &str = "steam_installs";

const UPDATE_REQUIRED: i64 = 2;
const FULLY_INSTALLED: i64 = 4;
const UPDATE_PAUSED: i64 = 512;
/// Any of Steam's "busy with it now" marks: running, reconfiguring, validating,
/// preallocating, downloading, staging, committing.
const BUSY: i64 = 256 | 65_536 | 131_072 | 524_288 | 1_048_576 | 2_097_152 | 4_194_304;
/// Steam's window asks where to install before anything is written down.
const TIME_TO_ANSWER_S: i64 = 180;
/// A folder that changed this recently is being written to.
const JUST_NOW: Duration = Duration::from_secs(90);

/// An install asked for from here.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Request {
    pub app_id: String,
    pub title: String,
    pub asked_at: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum State {
    /// Steam was asked and is showing its own window.
    AskingInSteam,
    /// Steam never started it: closed, cancelled, or not signed in.
    NotStarted,
    /// In Steam's list, but Steam is not working on it.
    Waiting,
    Downloading,
    Paused,
    /// Everything is here and Steam is putting it in place.
    Finishing,
    Installed,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Download {
    pub app_id: String,
    pub title: String,
    pub state: State,
    /// An update to a game that is already here.
    pub update: bool,
    pub done: i64,
    /// 0 while Steam has not said how much there is.
    pub total: i64,
    /// Steam's own number for what went wrong.
    pub problem: Option<i64>,
    /// Asked for from here, so it can be taken off the list here too.
    pub asked_here: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Overview {
    pub steam_installed: bool,
    pub downloads: Vec<Download>,
}

pub fn overview(pc: &Pc, requests: &[Request]) -> Overview {
    let Some(folder) = steam::folder(pc) else {
        return Overview {
            steam_installed: false,
            downloads: Vec::new(),
        };
    };
    let mut downloads: Vec<Download> = Vec::new();
    for library in steam::libraries(&folder) {
        let apps = library.join("steamapps");
        for entry in std::fs::read_dir(&apps).into_iter().flatten().flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if !name.starts_with("appmanifest_") || !name.ends_with(".acf") {
                continue;
            }
            let Some(mut found) = read(pc, &apps, &entry.path()) else {
                continue;
            };
            found.asked_here = requests
                .iter()
                .any(|request| request.app_id == found.app_id);
            let known = downloads.iter().any(|known| known.app_id == found.app_id);
            // Games that are simply installed belong in the library, not here.
            if !known && (found.state != State::Installed || found.asked_here) {
                downloads.push(found);
            }
        }
    }
    for request in requests {
        if downloads.iter().any(|known| known.app_id == request.app_id) {
            continue;
        }
        let waited = now_unix() - request.asked_at;
        downloads.push(Download {
            app_id: request.app_id.clone(),
            title: request.title.clone(),
            state: if (0..TIME_TO_ANSWER_S).contains(&waited) {
                State::AskingInSteam
            } else {
                State::NotStarted
            },
            update: false,
            done: 0,
            total: 0,
            problem: None,
            asked_here: true,
        });
    }
    downloads.sort_by_key(|download| (rank(download.state), download.title.to_lowercase()));
    Overview {
        steam_installed: true,
        downloads,
    }
}

fn rank(state: State) -> u8 {
    match state {
        State::Downloading => 0,
        State::Finishing => 1,
        State::AskingInSteam => 2,
        State::Paused => 3,
        State::Waiting => 4,
        State::NotStarted => 5,
        State::Installed => 6,
    }
}

fn read(pc: &Pc, apps: &Path, manifest: &Path) -> Option<Download> {
    let file = Block::parse(&pc::read_text(manifest).ok()?);
    let app = file.block("AppState")?;
    let app_id = app
        .text("appid")
        .filter(|id| crate::shop::steam::is_id(id))?
        .to_string();
    let title = app.text("name").unwrap_or_default().trim().to_string();
    if title.is_empty() || steam::is_tool(&app_id, &title) {
        return None;
    }
    let number = |key: &str| app.number(key).unwrap_or(0).max(0);
    let flags = number("StateFlags");
    let (total, done) = (number("BytesToDownload"), number("BytesDownloaded"));

    let installed = flags & FULLY_INSTALLED != 0;
    // Steam also says so in the registry, and touches the folder it fills.
    let updating = pc
        .text(
            Hive::CurrentUser,
            &format!(r"Software\Valve\Steam\Apps\{app_id}"),
            "Updating",
        )
        .is_some_and(|value| value == "1");
    let working = flags & BUSY != 0
        || updating
        || (total > done && changed_just_now(&apps.join("downloading").join(&app_id)));
    let state = if installed && flags & (UPDATE_REQUIRED | BUSY) == 0 && !updating {
        State::Installed
    } else if flags & UPDATE_PAUSED != 0 {
        State::Paused
    } else if working && total > 0 && done >= total {
        State::Finishing
    } else if working {
        State::Downloading
    } else {
        State::Waiting
    };
    Some(Download {
        app_id,
        title,
        state,
        update: installed,
        done: done.min(total),
        total,
        // 1 is "something", 2 to 4 are "paused", "cancelled" and "later".
        problem: app
            .number("UpdateResult")
            .filter(|code| state != State::Installed && !matches!(code, 0 | 2 | 3 | 4)),
        asked_here: false,
    })
}

fn changed_just_now(folder: &Path) -> bool {
    std::fs::metadata(folder)
        .and_then(|meta| meta.modified())
        .ok()
        .is_some_and(|when| {
            SystemTime::now()
                .duration_since(when)
                .is_ok_and(|age| age < JUST_NOW)
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pc::fake::FakePc;

    fn steam_pc() -> FakePc {
        let mut fake = FakePc::new();
        fake.file("C/Steam/steam.exe", "x");
        let path = fake.path("C/Steam").display().to_string();
        fake.set(
            Hive::CurrentUser,
            r"Software\Valve\Steam",
            "SteamPath",
            path,
        );
        fake
    }

    fn manifest(fake: &FakePc, id: u32, name: &str, flags: i64, done: i64, total: i64) {
        fake.file(
            &format!("C/Steam/steamapps/appmanifest_{id}.acf"),
            format!(
                "\"AppState\" {{ \"appid\" \"{id}\" \"name\" \"{name}\" \"StateFlags\" \"{flags}\" \
                 \"installdir\" \"{name}\" \"UpdateResult\" \"0\" \"BytesToDownload\" \"{total}\" \
                 \"BytesDownloaded\" \"{done}\" }}"
            ),
        );
    }

    fn asked(id: &str, ago: i64) -> Request {
        Request {
            app_id: id.into(),
            title: format!("Game {id}"),
            asked_at: now_unix() - ago,
        }
    }

    fn states(fake: &FakePc, requests: &[Request]) -> Vec<(String, State)> {
        overview(&fake.pc(), requests)
            .downloads
            .into_iter()
            .map(|download| (download.app_id, download.state))
            .collect()
    }

    #[test]
    fn every_state_comes_from_what_steam_wrote() {
        let mut fake = steam_pc();
        manifest(&fake, 10, "Installed", 4, 0, 0);
        manifest(&fake, 11, "Downloading", 1_048_576 | 1026, 40, 100);
        manifest(&fake, 12, "Paused", 512 | 1026, 30, 100);
        manifest(&fake, 13, "Queued", 1026, 0, 100);
        manifest(&fake, 14, "Committing", 4_194_304 | 1026, 100, 100);
        manifest(&fake, 15, "Registry says so", 1026, 5, 100);
        fake.set(
            Hive::CurrentUser,
            r"Software\Valve\Steam\Apps\15",
            "Updating",
            1,
        );
        let found = states(&fake, &[]);
        let expected = [
            ("11", State::Downloading),
            ("15", State::Downloading),
            ("14", State::Finishing),
            ("12", State::Paused),
            ("13", State::Waiting),
        ];
        assert_eq!(found, expected.map(|(id, state)| (id.to_string(), state)));
        let all = overview(&fake.pc(), &[]).downloads;
        assert_eq!((all[0].done, all[0].total, all[0].update), (40, 100, false));
    }

    #[test]
    fn an_update_to_an_installed_game_is_told_apart() {
        let fake = steam_pc();
        manifest(&fake, 20, "Old game", 4 | 2 | 1024 | 1_048_576, 1, 10);
        let all = overview(&fake.pc(), &[]).downloads;
        assert!(all[0].update);
        assert_eq!(all[0].state, State::Downloading);
    }

    #[test]
    fn asking_steam_is_not_the_same_as_downloading() {
        let fake = steam_pc();
        // Nothing on disk: Steam is still showing its window, or was refused.
        let requests = [asked("30", 5), asked("31", 4000)];
        assert_eq!(
            states(&fake, &requests),
            [
                ("30".to_string(), State::AskingInSteam),
                ("31".to_string(), State::NotStarted)
            ]
        );
        assert!(overview(&fake.pc(), &requests)
            .downloads
            .iter()
            .all(|d| d.done == 0 && d.total == 0));
        // Now it really is installed, and only because Steam says so.
        manifest(&fake, 30, "Game 30", 4, 100, 100);
        assert_eq!(
            states(&fake, &requests)[1],
            ("30".to_string(), State::Installed)
        );
    }

    #[test]
    fn steams_own_error_is_passed_on() {
        let fake = steam_pc();
        fake.file(
            "C/Steam/steamapps/appmanifest_40.acf",
            "\"AppState\" { \"appid\" \"40\" \"name\" \"Full disk\" \"StateFlags\" \"1026\" \"UpdateResult\" \"12\" \"BytesToDownload\" \"9\" }",
        );
        assert_eq!(overview(&fake.pc(), &[]).downloads[0].problem, Some(12));
    }

    #[test]
    fn without_steam_there_is_nothing_to_show() {
        let fake = FakePc::new();
        let all = overview(&fake.pc(), &[asked("30", 5)]);
        assert!(!all.steam_installed && all.downloads.is_empty());
    }
}
