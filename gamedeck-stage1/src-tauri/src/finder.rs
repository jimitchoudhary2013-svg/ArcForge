//! Finding games in ordinary folders, and working out which file starts one.
//!
//! Nothing found here is ever started by Radium on its own: a file has to be
//! in the library, and Play has to be pressed.

use std::path::{Path, PathBuf};

/// Programs that come with games without being one.
const JUNK_STARTS: &[&str] = &[
    "unins",
    "uninstall",
    "setup",
    "install",
    "vcredist",
    "vc_redist",
    "dxsetup",
    "directx",
    "dxwebsetup",
    "dotnet",
    "ndp4",
    "oalinst",
    "physx",
    "crashhandler",
    "crashreport",
    "crashpad",
    "crashsender",
    "crashdump",
    "bugreport",
    "bugsplat",
    "unitycrashhandler",
    "ue4prereq",
    "ueprereq",
    "easyanticheat",
    "eac_",
    "beservice",
    "battleye",
    "cefprocess",
    "cefsub",
    "touchup",
    "cleanup",
    "activationui",
    "notification_helper",
    "7z",
    "unrar",
    "ffmpeg",
    "ffprobe",
    "steamcmd",
    "dxcap",
    "pythonw",
    "createdump",
];
const JUNK_CONTAINS: &[&str] = &[
    "crashhandler",
    "crashreport",
    "launcher-helper",
    "_eac",
    "easyanticheat",
    "vcredist",
    "vc_redist",
    "prereq",
    "uninstall",
    "webhelper",
    "redist",
];
/// The launchers themselves. Their games are found through [`crate::stores`].
const LAUNCHERS: &[&str] = &[
    "steam",
    "steamservice",
    "epicgameslauncher",
    "galaxyclient",
    "eadesktop",
    "ealauncher",
    "origin",
    "ubisoftconnect",
    "upc",
    "uplay",
    "battle.net",
    "battle.net launcher",
    "riotclientservices",
    "rockstarservice",
    "amazon games",
    "itch",
    "playnite.desktopapp",
    "playnite.fullscreenapp",
    "gamedeck",
    "arcforge",
    "galideck",
    "sunshine",
    "moonlight",
];
/// Folders that never hold the game itself.
const SKIP_FOLDERS: &[&str] = &[
    "redist",
    "_redist",
    "redists",
    "redistributable",
    "redistributables",
    "_commonredist",
    "commonredist",
    "directx",
    "dotnet",
    "vcredist",
    "thirdparty",
    "__installer",
    "installers",
    "prerequisites",
    "prereqs",
    "easyanticheat",
    "battleye",
    "crashreporter",
    "crashreportclient",
    "monobleedingedge",
    "jre",
    "jdk",
    "java",
    "python",
    "node_modules",
    "$recycle.bin",
    "system volume information",
    "windows",
    "windowsapps",
    "steamapps",
    "appdata",
    "docs",
    "documentation",
    "manual",
    "soundtrack",
    "artbook",
];
/// Folders named after how a game was built rather than which game it is.
const GENERIC_FOLDERS: &[&str] = &[
    "bin",
    "bin32",
    "bin64",
    "bin_x64",
    "binaries",
    "win32",
    "win64",
    "wingdk",
    "windows",
    "windowsnoeditor",
    "windowsclient",
    "win",
    "x64",
    "x86",
    "x86_64",
    "amd64",
    "game",
    "app",
    "build",
    "builds",
    "dist",
    "release",
    "retail",
    "shipping",
    "client",
    "launcher",
    "engine",
    "exe",
    "program",
    "data",
    "content",
    "files",
    "root",
    "main",
    "tools",
    "editor",
    "support",
    "system",
    "system32",
];

const MAX_CANDIDATES: usize = 12;

#[derive(Debug, Clone, PartialEq)]
pub struct Candidate {
    pub path: PathBuf,
    pub size: i64,
    pub score: f64,
    /// Why it scored that way, for the list in the details window.
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FolderGame {
    pub title: String,
    pub folder: PathBuf,
    /// A single program lying among other things, so the folder is not its own.
    pub loose: bool,
    /// Best guess first.
    pub candidates: Vec<Candidate>,
}

struct Program {
    path: PathBuf,
    size: i64,
}

fn stem_of(path: &Path) -> String {
    path.file_stem()
        .map(|stem| stem.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

fn name_of(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

pub fn is_junk(path: &Path) -> bool {
    let stem = stem_of(path);
    JUNK_STARTS.iter().any(|junk| stem.starts_with(junk))
        || JUNK_CONTAINS.iter().any(|junk| stem.contains(junk))
        || LAUNCHERS.contains(&stem.as_str())
        // Not by name: there are games called Radium too.
        || std::env::current_exe().is_ok_and(|me| me == path)
}

fn is_skipped(folder: &Path) -> bool {
    let name = name_of(folder).to_lowercase();
    name.starts_with('.') || SKIP_FOLDERS.contains(&name.as_str())
}

fn is_generic(folder: &Path) -> bool {
    GENERIC_FOLDERS.contains(&name_of(folder).to_lowercase().as_str())
}

/// Programs directly inside a folder, and the folders inside it. Links are not
/// followed, so a folder that contains itself cannot trap the scan.
fn look_in(folder: &Path) -> (Vec<Program>, Vec<PathBuf>) {
    let mut programs = Vec::new();
    let mut folders = Vec::new();
    let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
    for entry in entries {
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        let path = entry.path();
        if kind.is_dir() {
            if !is_skipped(&path) {
                folders.push(path);
            }
        } else if kind.is_file()
            && path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
            && !is_junk(&path)
        {
            let size = entry.metadata().map_or(0, |meta| meta.len() as i64);
            programs.push(Program { path, size });
        }
    }
    folders.sort();
    (programs, folders)
}

/// A folder believed to be one game, or one loose program.
struct Group {
    folder: PathBuf,
    programs: Vec<Program>,
    loose: bool,
}

/// Folders people keep games in. Never a game themselves.
fn is_shelf(folder: &Path) -> bool {
    const SHELVES: &[&str] = &[
        "games",
        "my games",
        "pc games",
        "epic games",
        "gog games",
        "ea games",
        "origin games",
        "amazon games",
        "xboxgames",
        "program files",
        "program files (x86)",
        "downloads",
        "desktop",
        "documents",
        "apps",
        "common",
        "library",
    ];
    // A drive has no name.
    folder.file_name().is_none() || SHELVES.contains(&name_of(folder).to_lowercase().as_str())
}

/// Decides where one game ends and the next begins.
///
/// A folder with a program in it is a game, and everything below belongs to it.
/// So does a folder whose programs sit in "bin" or "Win64". Any other folder is
/// just a shelf, like `D:\Games\RPG`, and each game on it counts by itself.
fn group(folder: &Path, depth: usize, stop: &dyn Fn() -> bool) -> Vec<Group> {
    if stop() {
        return Vec::new();
    }
    let (programs, folders) = look_in(folder);
    let below = if depth == 0 {
        Vec::new()
    } else {
        folders
            .iter()
            .flat_map(|inner| group(inner, depth - 1, stop))
            .collect()
    };
    settle(folder, programs, below, 4)
}

/// `crowd`: with this many games of their own below, a folder is a shelf even
/// if a program is lying around on it.
fn settle(folder: &Path, programs: Vec<Program>, below: Vec<Group>, crowd: usize) -> Vec<Group> {
    let separate = below
        .iter()
        .filter(|group| !is_generic(&group.folder))
        .count();
    let built_in = below
        .iter()
        .any(|group| is_generic(&group.folder) && group.folder.parent() == Some(folder));
    let is_game = !is_shelf(folder)
        && ((!programs.is_empty() && separate < crowd) || (built_in && separate < 2));

    if is_game {
        let mut all = programs;
        all.extend(below.into_iter().flat_map(|group| group.programs));
        return vec![Group {
            folder: folder.to_path_buf(),
            programs: all,
            loose: false,
        }];
    }
    let mut groups = below;
    groups.extend(programs.into_iter().map(|program| Group {
        folder: folder.to_path_buf(),
        programs: vec![program],
        loose: true,
    }));
    groups
}

/// Looks through a folder the user picked. `step` is told how far along it is.
pub fn scan_folder(
    root: &Path,
    max_depth: usize,
    stop: &dyn Fn() -> bool,
    step: &mut dyn FnMut(usize, usize),
) -> Vec<FolderGame> {
    let (programs, folders) = look_in(root);
    let mut below: Vec<Group> = Vec::new();
    for (index, folder) in folders.iter().enumerate() {
        step(index, folders.len());
        below.extend(group(folder, max_depth.saturating_sub(1), stop));
        if stop() {
            return Vec::new();
        }
    }
    step(folders.len(), folders.len());

    settle(root, programs, below, 2)
        .into_iter()
        .filter_map(|group| {
            let first = group.programs.first()?.path.to_string_lossy().into_owned();
            let title = if group.loose || is_generic(&group.folder) {
                crate::util::title_from_exe(&first)
            } else {
                title_from_folder(&group.folder)
            };
            let candidates = if group.loose {
                rank(&title, &group.folder, group.programs)
            } else {
                // Looks deeper than the scan did, now that this is one game.
                candidates(&title, &group.folder)
            };
            (!candidates.is_empty()).then_some(FolderGame {
                title,
                folder: group.folder,
                loose: group.loose,
                candidates,
            })
        })
        .collect()
}

/// The programs in one known game's folder, best guess first.
pub fn candidates(title: &str, folder: &Path) -> Vec<Candidate> {
    fn collect(folder: &Path, depth: usize, found: &mut Vec<Program>) {
        let (programs, folders) = look_in(folder);
        found.extend(programs);
        if depth > 0 {
            for inner in folders {
                collect(&inner, depth - 1, found);
            }
        }
    }
    let mut programs = Vec::new();
    collect(folder, 6, &mut programs);
    rank(title, folder, programs)
}

fn rank(title: &str, folder: &Path, programs: Vec<Program>) -> Vec<Candidate> {
    let biggest = programs
        .iter()
        .map(|program| program.size)
        .max()
        .unwrap_or(0);
    let folder_title = name_of(folder);

    let mut ranked: Vec<Candidate> = programs
        .into_iter()
        .map(|program| {
            let stem = stem_of(&program.path);
            let mut reasons: Vec<&str> = Vec::new();

            let share = program.size as f64 / biggest.max(1) as f64;
            let mut score = 40.0 * share.sqrt();
            if program.size == biggest {
                reasons.push("largest file");
            }

            let likeness = likeness(&stem, title).max(likeness(&stem, &folder_title));
            score += 35.0 * likeness;
            if likeness >= 0.6 {
                reasons.push("named like the game");
            }
            if stem.contains("shipping") {
                score += 25.0;
                reasons.push("the finished build");
            }

            let place = program
                .path
                .parent()
                .map(|dir| dir.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            if stem.contains("64") || place.contains("64") {
                score += 3.0;
            } else if stem.contains("32") || place.contains("32") || place.contains("x86") {
                score -= 3.0;
                reasons.push("32-bit");
            }
            let depth = program
                .path
                .strip_prefix(folder)
                .map_or(0, |inside| inside.components().count().saturating_sub(1));
            score -= 1.5 * depth as f64;

            const HELPERS: &[(&str, f64, &str)] = &[
                ("launcher", 12.0, "a launcher"),
                ("config", 35.0, "a settings tool"),
                ("settings", 35.0, "a settings tool"),
                ("options", 30.0, "a settings tool"),
                ("server", 35.0, "a server"),
                ("editor", 30.0, "an editor"),
                ("modkit", 30.0, "an editor"),
                ("benchmark", 25.0, "a benchmark"),
                ("updater", 40.0, "an updater"),
                ("patcher", 40.0, "an updater"),
                ("debug", 20.0, "a test build"),
                ("report", 30.0, "a helper"),
                ("helper", 30.0, "a helper"),
                ("tool", 25.0, "a tool"),
            ];
            for (word, penalty, reason) in HELPERS {
                if stem.contains(word) && !title.to_lowercase().contains(word) {
                    score -= penalty;
                    reasons.push(reason);
                    break;
                }
            }

            Candidate {
                path: program.path,
                size: program.size,
                score: (score * 10.0).round() / 10.0,
                reason: sentence(&reasons),
            }
        })
        .collect();
    ranked.sort_by(|a, b| {
        b.score
            .total_cmp(&a.score)
            .then_with(|| a.path.as_os_str().len().cmp(&b.path.as_os_str().len()))
            .then_with(|| a.path.cmp(&b.path))
    });
    ranked.truncate(MAX_CANDIDATES);
    ranked
}

fn sentence(reasons: &[&str]) -> String {
    let joined = reasons.join(", ");
    let mut chars = joined.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}

fn squeeze(text: &str) -> String {
    text.chars()
        .filter(|ch| ch.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// 1 for the same name, 0 for nothing in common.
fn likeness(stem: &str, title: &str) -> f64 {
    let stem = squeeze(
        &stem
            .replace("-win64", "")
            .replace("-wingdk", "")
            .replace("-shipping", ""),
    );
    let whole = squeeze(title);
    if stem.is_empty() || whole.is_empty() {
        return 0.0;
    }
    if stem == whole {
        return 1.0;
    }
    if stem.len() >= 3 && (whole.contains(&stem) || stem.contains(&whole)) {
        return 0.8;
    }
    // "hk.exe" in "Hollow Knight", "tw3.exe" in "The Witcher 3".
    let initials: String = title
        .split(|ch: char| !ch.is_alphanumeric())
        .filter_map(|word| word.chars().next())
        .flat_map(char::to_lowercase)
        .collect();
    if initials.len() >= 2 && stem == initials {
        return 0.7;
    }
    let words: Vec<String> = title
        .split(|ch: char| !ch.is_alphanumeric())
        .map(squeeze)
        .filter(|word| word.len() >= 4)
        .collect();
    if words.iter().any(|word| stem.contains(word.as_str())) {
        return 0.5;
    }
    0.0
}

/// "Hollow_Knight.v1.5.78 [x64]" → "Hollow Knight"
pub fn title_from_folder(folder: &Path) -> String {
    let raw = name_of(folder);
    let mut plain = String::new();
    let mut inside = 0usize;
    for ch in raw.chars() {
        match ch {
            '[' | '{' => inside += 1,
            ']' | '}' => inside = inside.saturating_sub(1),
            _ if inside == 0 => plain.push(ch),
            _ => {}
        }
    }
    if !plain.trim().contains(' ') {
        plain = plain.replace(['_', '.'], " ");
    } else {
        plain = plain.replace('_', " ");
    }

    let mut words: Vec<&str> = plain.split_whitespace().collect();
    while words.len() > 1 && words.last().is_some_and(|word| is_build_word(word)) {
        words.pop();
    }
    // A version split up by the dots that were just replaced: "v1 5 78".
    if let Some(at) = words.iter().skip(1).position(|word| is_version(word)) {
        words.truncate(at + 1);
    }
    let title = words.join(" ").trim_matches(['-', ' ']).to_string();
    if title.is_empty() {
        raw
    } else {
        title
    }
}

fn is_version(word: &str) -> bool {
    let word = word.trim_matches(['(', ')', ',']).to_lowercase();
    let Some(rest) = word.strip_prefix('v') else {
        return false;
    };
    rest.starts_with(|ch: char| ch.is_ascii_digit())
        && rest
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '.')
}

fn is_build_word(word: &str) -> bool {
    let word = word.trim_matches(['(', ')', '-', ',']).to_lowercase();
    let dotted = word.contains('.') && word.chars().all(|ch| ch.is_ascii_digit() || ch == '.');
    dotted
        || is_version(&word)
        || matches!(
            word.as_str(),
            "" | "win"
                | "win32"
                | "win64"
                | "windows"
                | "x64"
                | "x86"
                | "64bit"
                | "32bit"
                | "pc"
                | "portable"
                | "gog"
                | "steam"
                | "build"
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pc::fake::FakePc;

    fn scan(fake: &FakePc, root: &str) -> Vec<FolderGame> {
        let mut games = scan_folder(&fake.path(root), 4, &|| false, &mut |_, _| {});
        games.sort_by(|a, b| a.title.cmp(&b.title));
        games
    }

    fn titles(games: &[FolderGame]) -> Vec<&str> {
        games.iter().map(|game| game.title.as_str()).collect()
    }

    fn best(game: &FolderGame) -> String {
        name_of(&game.candidates[0].path)
    }

    /// One entry per game, whatever its folder looks like inside.
    #[test]
    fn a_shelf_of_games_becomes_one_entry_each() {
        let fake = FakePc::new();
        // Unity
        fake.file("D/Games/Hollow Knight/hollow_knight.exe", [0; 600]);
        fake.file("D/Games/Hollow Knight/UnityCrashHandler64.exe", [0; 1200]);
        // Unreal: a tiny starter in front of the real game
        fake.file("D/Games/Satisfactory/FactoryGame.exe", [0; 20]);
        fake.file(
            "D/Games/Satisfactory/Engine/Binaries/Win64/CrashReportClient.exe",
            [0; 900],
        );
        fake.file(
            "D/Games/Satisfactory/FactoryGame/Binaries/Win64/FactoryGame-Win64-Shipping.exe",
            [0; 5000],
        );
        // Programs only in "bin"
        fake.file("D/Games/The Witcher 3/bin/x64/witcher3.exe", [0; 4000]);
        fake.file("D/Games/The Witcher 3/REDprelauncher.exe", [0; 100]);
        fake.file("D/Games/Portal 2/bin/portal2.exe", [0; 300]);
        // Sorted by genre
        fake.file("D/Games/RPG/Disco Elysium/disco.exe", [0; 700]);
        fake.file("D/Games/RPG/Baldurs Gate 3/bin/bg3.exe", [0; 9000]);
        // Nothing to play
        fake.file("D/Games/Mods/readme.txt", "x");
        fake.file("D/Games/_CommonRedist/vcredist_x64.exe", [0; 100]);

        let games = scan(&fake, "D/Games");
        assert_eq!(
            titles(&games),
            [
                "Baldurs Gate 3",
                "Disco Elysium",
                "Hollow Knight",
                "Portal 2",
                "Satisfactory",
                "The Witcher 3"
            ]
        );
        assert_eq!(best(&games[2]), "hollow_knight.exe");
        assert_eq!(games[2].candidates.len(), 1);
        assert_eq!(best(&games[4]), "FactoryGame-Win64-Shipping.exe");
        assert_eq!(best(&games[5]), "witcher3.exe");
        // The other file stays available to switch to.
        assert_eq!(name_of(&games[5].candidates[1].path), "REDprelauncher.exe");
        assert_eq!(games[4].folder, fake.path("D/Games/Satisfactory"));
    }

    #[test]
    fn picking_a_games_own_folder_finds_that_game() {
        let fake = FakePc::new();
        fake.file("D/Games/Celeste/Celeste.exe", [0; 100]);
        fake.file("D/Games/Celeste/Content/tool.exe", [0; 10]);
        let games = scan(&fake, "D/Games/Celeste");
        assert_eq!(titles(&games), ["Celeste"]);
        assert_eq!(best(&games[0]), "Celeste.exe");
    }

    #[test]
    fn picking_a_game_that_keeps_its_program_in_bin_works_too() {
        let fake = FakePc::new();
        fake.file("D/Games/The Witcher 3/bin/x64/witcher3.exe", [0; 100]);
        let games = scan(&fake, "D/Games/The Witcher 3");
        assert_eq!(titles(&games), ["The Witcher 3"]);
        assert_eq!(games[0].folder, fake.path("D/Games/The Witcher 3"));
    }

    #[test]
    fn a_tools_folder_does_not_glue_a_shelf_together() {
        let fake = FakePc::new();
        fake.file("D/Stuff/RPG/tools/dice.exe", [0; 100]);
        fake.file("D/Stuff/RPG/Hades/Hades.exe", [0; 100]);
        fake.file("D/Stuff/RPG/Celeste/Celeste.exe", [0; 100]);
        assert_eq!(
            titles(&scan(&fake, "D/Stuff")),
            ["Celeste", "Dice", "Hades"]
        );
    }

    #[test]
    fn a_game_deep_on_a_shelf_still_gets_its_real_program() {
        let fake = FakePc::new();
        fake.file("D/Games/Shooters/Big/Big.exe", [0; 20]);
        fake.file(
            "D/Games/Shooters/Big/BigGame/Binaries/Win64/Big-Win64-Shipping.exe",
            [0; 5000],
        );
        let games = scan(&fake, "D/Games");
        assert_eq!(titles(&games), ["Big"]);
        assert_eq!(best(&games[0]), "Big-Win64-Shipping.exe");
    }

    #[test]
    fn a_loose_program_does_not_swallow_its_neighbours() {
        let fake = FakePc::new();
        fake.file("D/Games/doom.exe", [0; 100]);
        fake.file("D/Games/Hades/Hades.exe", [0; 100]);
        fake.file("D/Games/Celeste/Celeste.exe", [0; 100]);
        let games = scan(&fake, "D/Games");
        assert_eq!(titles(&games), ["Celeste", "Doom", "Hades"]);
        assert_eq!(
            games.iter().map(|game| game.loose).collect::<Vec<_>>(),
            [false, true, false]
        );
    }

    #[test]
    fn helpers_lose_to_the_game() {
        let fake = FakePc::new();
        fake.file("D/G/Terraria/Terraria.exe", [0; 100]);
        fake.file("D/G/Terraria/TerrariaServer.exe", [0; 110]);
        fake.file("D/G/Skyrim/SkyrimSELauncher.exe", [0; 400]);
        fake.file("D/G/Skyrim/SkyrimSE.exe", [0; 600]);
        let games = scan(&fake, "D/G");
        assert_eq!(best(&games[0]), "SkyrimSE.exe");
        assert_eq!(best(&games[1]), "Terraria.exe");
        assert!(games[1].candidates[1].reason.contains("server"));
    }

    #[test]
    fn a_scan_can_be_stopped() {
        let fake = FakePc::new();
        fake.file("D/Games/Hades/Hades.exe", [0; 100]);
        assert!(scan_folder(&fake.path("D/Games"), 4, &|| true, &mut |_, _| {}).is_empty());
    }

    #[test]
    fn an_unreadable_folder_is_just_empty() {
        assert!(scan_folder(Path::new("/does/not/exist"), 4, &|| false, &mut |_, _| {}).is_empty());
    }

    #[test]
    fn launchers_and_installers_are_not_games() {
        for name in [
            "unins000.exe",
            "Setup.exe",
            "vcredist_x64.exe",
            "EasyAntiCheat_Setup.exe",
            "FortniteClient-Win64-Shipping_EAC.exe",
            "BEService_x64.exe",
            "steam.exe",
            "CrashReportClient.exe",
            "UnityCrashHandler64.exe",
            "launcher-helper.exe",
        ] {
            assert!(is_junk(Path::new(name)), "{name}");
        }
        for name in [
            "Hades.exe",
            "witcher3.exe",
            "SteamWorld Dig.exe",
            "Origins.exe",
            "Game.exe",
        ] {
            assert!(!is_junk(Path::new(name)), "{name}");
        }
    }

    #[test]
    fn folder_names_become_titles() {
        for (folder, title) in [
            ("Hollow_Knight.v1.5.78 [x64]", "Hollow Knight"),
            ("Hollow Knight v1.5.78.11833", "Hollow Knight"),
            ("Stardew.Valley.v1.6", "Stardew Valley"),
            ("DOOM (2016)", "DOOM (2016)"),
            ("Portal 2", "Portal 2"),
            (
                "S.T.A.L.K.E.R. Shadow of Chernobyl",
                "S.T.A.L.K.E.R. Shadow of Chernobyl",
            ),
            ("Celeste 1.4.0.0 win64", "Celeste"),
            ("Cyberpunk 2077", "Cyberpunk 2077"),
            ("[x]", "[x]"),
        ] {
            assert_eq!(title_from_folder(Path::new(folder)), title);
        }
    }
}
