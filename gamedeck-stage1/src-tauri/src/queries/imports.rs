//! Merging what launchers and folder scans found into the library.
//!
//! The rules, in order of importance:
//!   * a game added by hand is never changed,
//!   * a game removed from the library stays removed,
//!   * the same game never appears twice, whoever reports it,
//!   * a game that was uninstalled keeps its playtime and its place.

use super::*;
use crate::finder::Candidate;
use sqlx::{Sqlite, Transaction};
use std::collections::HashSet;

const REMOVED: &str = "removed_games";
const DIRECT: &str = "start_directly";

/// An automatically found game, ready to be stored.
#[derive(Debug, Clone, Default)]
pub struct Import {
    /// The launcher's id for it; for a folder scan, its path.
    pub app_id: String,
    pub title: String,
    /// `None` for a program that shares its folder with other things.
    pub folder: Option<String>,
    pub size: Option<i64>,
    pub programs: Vec<Candidate>,
    pub args: String,
    pub working_dir: Option<String>,
    pub last_played: Option<i64>,
}

#[derive(Debug, Default)]
pub struct Imported {
    pub added: Vec<i64>,
    /// Installed again after having been gone.
    pub returned: usize,
    /// No longer installed.
    pub gone: usize,
    /// Which library entry each found game ended up as, by `app_id`.
    pub ids: HashMap<String, i64>,
}

/// Paths are compared without caring about capitals or kinds of slashes.
pub fn path_key(path: &str) -> String {
    path.replace('\\', "/").trim_end_matches('/').to_lowercase()
}

fn is_inside(path: &str, folder: &str) -> bool {
    path.strip_prefix(folder)
        .is_some_and(|rest| rest.starts_with('/'))
}

struct Known {
    id: i64,
    source: String,
    app_id: Option<String>,
    folder: Option<String>,
    primary: Option<String>,
    programs: Vec<String>,
}

impl Known {
    /// Is this library entry the game that was just found?
    fn is_same(&self, found: &Import) -> bool {
        let from_launcher = !matches!(self.source.as_str(), "manual" | "scan");
        let mine = self.folder.as_deref().map(path_key);
        if let Some(folder) = found.folder.as_deref().map(path_key) {
            if mine.as_deref() == Some(&folder)
                || self
                    .programs
                    .iter()
                    .any(|program| is_inside(program, &folder))
            {
                return true;
            }
            // A scan may land in a subfolder of a launcher's game.
            if from_launcher && mine.is_some_and(|mine| is_inside(&folder, &mine)) {
                return true;
            }
        }
        found.programs.iter().any(|program| {
            let program = path_key(&program.path.to_string_lossy());
            self.programs.contains(&program)
        })
    }
}

async fn load(tx: &mut Transaction<'_, Sqlite>) -> AppResult<Vec<Known>> {
    let mut programs: HashMap<i64, Vec<(i64, String)>> = HashMap::new();
    for row in sqlx::query("SELECT id, game_id, path FROM game_executables")
        .fetch_all(&mut **tx)
        .await?
    {
        programs
            .entry(row.try_get("game_id")?)
            .or_default()
            .push((row.try_get("id")?, row.try_get("path")?));
    }
    let rows =
        sqlx::query("SELECT id, source, source_app_id, install_path, primary_exe_id FROM games")
            .fetch_all(&mut **tx)
            .await?;
    rows.into_iter()
        .map(|row| {
            let id: i64 = row.try_get("id")?;
            let primary: Option<i64> = row.try_get("primary_exe_id")?;
            let mine = programs.remove(&id).unwrap_or_default();
            Ok(Known {
                id,
                source: row.try_get("source")?,
                app_id: row.try_get("source_app_id")?,
                folder: row.try_get("install_path")?,
                primary: mine
                    .iter()
                    .find(|(exe, _)| Some(*exe) == primary)
                    .map(|(_, path)| path.clone()),
                programs: mine.iter().map(|(_, path)| path_key(path)).collect(),
            })
        })
        .collect()
}

/// The folder is gone while its drive is there. A drive that is unplugged says
/// nothing about what is on it.
fn was_deleted(folder: &Path) -> bool {
    !folder.is_dir() && folder.ancestors().last().is_some_and(Path::is_dir)
}

/// `complete`: the source listed everything it has, so whatever is missing has
/// been uninstalled.
pub async fn import(
    pool: &SqlitePool,
    source: &str,
    found: &[Import],
    complete: bool,
) -> AppResult<Imported> {
    let removed: HashSet<String> = removed_games(pool).await?.into_iter().collect();
    let mut result = Imported::default();
    let mut tx = pool.begin().await?;
    let known = load(&mut tx).await?;

    for game in found {
        let same_id = known
            .iter()
            .find(|entry| entry.source == source && entry.app_id.as_deref() == Some(&game.app_id));
        if let Some(entry) = same_id {
            update(&mut tx, entry, game).await?;
            result.returned += usize::from(entry.folder.is_none() && game.folder.is_some());
            result.ids.insert(game.app_id.clone(), entry.id);
            continue;
        }
        if removed.contains(&removal_key(source, &game.app_id)) {
            continue;
        }
        if let Some(twin) = known.iter().find(|entry| entry.is_same(game)) {
            // Found by a folder scan first, and now claimed by its launcher.
            if twin.source == "scan" && source != "scan" {
                sqlx::query("UPDATE games SET source = ?2, source_app_id = ?3 WHERE id = ?1")
                    .bind(twin.id)
                    .bind(source)
                    .bind(&game.app_id)
                    .execute(&mut *tx)
                    .await?;
                update(&mut tx, twin, game).await?;
            }
            result.ids.insert(game.app_id.clone(), twin.id);
            continue;
        }
        let id = insert(&mut tx, source, game).await?;
        result.added.push(id);
        result.ids.insert(game.app_id.clone(), id);
    }

    let present: HashSet<&str> = found.iter().map(|game| game.app_id.as_str()).collect();
    for entry in &known {
        let Some(folder) = entry.folder.as_deref().filter(|_| entry.source == source) else {
            continue;
        };
        let missing = entry
            .app_id
            .as_deref()
            .is_some_and(|id| !present.contains(id));
        // Without the launcher nobody can list its games, but a game whose
        // folder was deleted is gone all the same. A folder scan never decides
        // this: only the user knows where such a game went.
        if missing && (complete || (source != "scan" && was_deleted(Path::new(folder)))) {
            sqlx::query("UPDATE games SET install_path = NULL, updated_at = ?2 WHERE id = ?1")
                .bind(entry.id)
                .bind(now_unix())
                .execute(&mut *tx)
                .await?;
            result.gone += 1;
        }
    }
    tx.commit().await?;
    Ok(result)
}

async fn insert(tx: &mut Transaction<'_, Sqlite>, source: &str, game: &Import) -> AppResult<i64> {
    let now = now_unix();
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO games (title, sort_title, source, source_app_id, install_path, install_size, \
         launch_args, working_dir, last_played_at, added_at, updated_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?10) RETURNING id",
    )
    .bind(&game.title)
    .bind(sort_title(&game.title))
    .bind(source)
    .bind(&game.app_id)
    .bind(&game.folder)
    .bind(game.size)
    .bind(&game.args)
    .bind(&game.working_dir)
    .bind(game.last_played)
    .bind(now)
    .fetch_one(&mut **tx)
    .await?;
    save_programs(tx, id, &game.programs, true).await?;
    Ok(id)
}

/// Refreshes what the launcher knows better, and leaves what the user can edit.
async fn update(tx: &mut Transaction<'_, Sqlite>, entry: &Known, game: &Import) -> AppResult<()> {
    sqlx::query(
        "UPDATE games SET install_path = ?2, install_size = COALESCE(?3, install_size), \
         last_played_at = CASE WHEN COALESCE(?4, 0) > COALESCE(last_played_at, 0) \
                               THEN ?4 ELSE last_played_at END \
         WHERE id = ?1",
    )
    .bind(entry.id)
    .bind(&game.folder)
    .bind(game.size)
    .bind(game.last_played)
    .execute(&mut **tx)
    .await?;

    // A game update can move or rename the file. A choice that still works is
    // kept, whatever the launcher thinks.
    let works = entry
        .primary
        .as_deref()
        .is_some_and(|path| Path::new(path).is_file());
    save_programs(tx, entry.id, &game.programs, !works).await
}

/// Stores the candidates; `choose` makes the first one the file to start.
async fn save_programs(
    tx: &mut Transaction<'_, Sqlite>,
    game_id: i64,
    programs: &[Candidate],
    choose: bool,
) -> AppResult<()> {
    let mut first = None;
    for program in programs {
        let id: i64 = sqlx::query_scalar(
            "INSERT INTO game_executables (game_id, path, file_size, rank_score, rank_reason, detected_by) \
             VALUES (?1, ?2, ?3, ?4, ?5, 'scan') \
             ON CONFLICT(game_id, path) DO UPDATE SET file_size = excluded.file_size RETURNING id",
        )
        .bind(game_id)
        .bind(crate::util::pretty_path(&program.path))
        .bind(program.size)
        .bind(program.score)
        .bind(&program.reason)
        .fetch_one(&mut **tx)
        .await?;
        first = first.or(Some(id));
    }
    if let (true, Some(exe)) = (choose, first) {
        sqlx::query("UPDATE games SET primary_exe_id = ?2 WHERE id = ?1")
            .bind(game_id)
            .bind(exe)
            .execute(&mut **tx)
            .await?;
    }
    Ok(())
}

/// Adds the programs found in a game's folder after it was imported.
pub async fn add_programs(
    pool: &SqlitePool,
    game_id: i64,
    programs: &[Candidate],
) -> AppResult<()> {
    let mut tx = pool.begin().await?;
    let chosen: Option<i64> = sqlx::query_scalar("SELECT primary_exe_id FROM games WHERE id = ?1")
        .bind(game_id)
        .fetch_optional(&mut *tx)
        .await?
        .flatten();
    save_programs(&mut tx, game_id, programs, chosen.is_none()).await?;
    tx.commit().await?;
    Ok(())
}

// --------------------------------------------------- unfinished business

/// An installed game that still misses something.
#[derive(Debug, sqlx::FromRow)]
pub struct Unfinished {
    pub id: i64,
    pub title: String,
    pub install_path: String,
}

pub async fn without_programs(pool: &SqlitePool) -> AppResult<Vec<Unfinished>> {
    Ok(sqlx::query_as(
        "SELECT id, title, install_path FROM games \
         WHERE install_path IS NOT NULL AND source NOT IN ('manual', 'scan') \
           AND NOT EXISTS (SELECT 1 FROM game_executables WHERE game_id = games.id) \
         ORDER BY last_played_at DESC, sort_title",
    )
    .fetch_all(pool)
    .await?)
}

pub async fn without_size(pool: &SqlitePool) -> AppResult<Vec<Unfinished>> {
    Ok(sqlx::query_as(
        "SELECT id, title, install_path FROM games \
         WHERE install_path IS NOT NULL AND source <> 'manual' AND install_size IS NULL \
         ORDER BY last_played_at DESC, sort_title",
    )
    .fetch_all(pool)
    .await?)
}

pub async fn set_size(pool: &SqlitePool, game_id: i64, size: i64) -> AppResult<()> {
    sqlx::query("UPDATE games SET install_size = ?2 WHERE id = ?1")
        .bind(game_id)
        .bind(size)
        .execute(pool)
        .await?;
    Ok(())
}

/// `(id, has a cover, has a hero picture)`
pub async fn art_state(pool: &SqlitePool) -> AppResult<HashMap<i64, (bool, bool)>> {
    let rows: Vec<(i64, bool, bool)> =
        sqlx::query_as("SELECT id, cover_path IS NOT NULL, hero_path IS NOT NULL FROM games")
            .fetch_all(pool)
            .await?;
    Ok(rows
        .into_iter()
        .map(|(id, cover, hero)| (id, (cover, hero)))
        .collect())
}

/// Fills an empty spot. A picture the user chose is never replaced.
pub async fn fill_art(
    pool: &SqlitePool,
    game_id: i64,
    kind: crate::art::Kind,
    path: &str,
) -> AppResult<()> {
    let sql = match kind {
        crate::art::Kind::Cover => {
            "UPDATE games SET cover_path = ?2 WHERE id = ?1 AND cover_path IS NULL"
        }
        crate::art::Kind::Hero => {
            "UPDATE games SET hero_path = ?2 WHERE id = ?1 AND hero_path IS NULL"
        }
    };
    sqlx::query(sql)
        .bind(game_id)
        .bind(path)
        .execute(pool)
        .await?;
    Ok(())
}

/// Every picture in use: covers, then hero pictures.
pub async fn art_in_use(pool: &SqlitePool) -> AppResult<(Vec<String>, Vec<String>)> {
    let covers = sqlx::query_scalar("SELECT cover_path FROM games WHERE cover_path IS NOT NULL")
        .fetch_all(pool)
        .await?;
    let heroes = sqlx::query_scalar("SELECT hero_path FROM games WHERE hero_path IS NOT NULL")
        .fetch_all(pool)
        .await?;
    Ok((covers, heroes))
}

// ------------------------------------------------------------- removed games

fn removal_key(source: &str, app_id: &str) -> String {
    format!("{source}/{app_id}")
}

pub async fn removed_games(pool: &SqlitePool) -> AppResult<Vec<String>> {
    Ok(get_setting(pool, REMOVED)
        .await?
        .and_then(|json| serde_json::from_str(&json).ok())
        .unwrap_or_default())
}

/// Deletes a game. One that was found automatically is remembered, so the next
/// scan does not bring it straight back.
pub async fn remove_game(pool: &SqlitePool, id: i64) -> AppResult<()> {
    let row = sqlx::query("SELECT source, source_app_id FROM games WHERE id = ?1")
        .bind(id)
        .fetch_optional(pool)
        .await?
        .ok_or(AppError::UnknownGame(id))?;
    let source: String = row.try_get("source")?;
    let app_id: Option<String> = row.try_get("source_app_id")?;
    if let Some(app_id) = app_id {
        let mut removed = removed_games(pool).await?;
        let key = removal_key(&source, &app_id);
        if !removed.contains(&key) {
            removed.push(key);
            set_setting(pool, REMOVED, &serde_json::to_string(&removed)?).await?;
        }
    }
    delete_game(pool, id).await
}

/// Lets removed games come back with the next scan.
pub async fn forget_removed(pool: &SqlitePool) -> AppResult<()> {
    set_setting(pool, REMOVED, "[]").await
}

/// The games a search of this folder added, leaving out any that another
/// folder still being searched would only add again.
pub async fn games_from_folder(pool: &SqlitePool, folder_id: i64) -> AppResult<Vec<i64>> {
    let folders = super::list_scan_folders(pool).await?;
    let Some(folder) = folders.iter().find(|folder| folder.id == folder_id) else {
        return Ok(Vec::new());
    };
    let covers = |folder: &str, game: &str| game == folder || is_inside(game, folder);
    let gone = path_key(&folder.path);
    let kept: Vec<String> = folders
        .iter()
        .filter(|other| other.id != folder_id && other.enabled)
        .map(|other| path_key(&other.path))
        .collect();
    let rows = sqlx::query("SELECT id, source_app_id FROM games WHERE source = 'scan'")
        .fetch_all(pool)
        .await?;
    let mut games = Vec::new();
    for row in rows {
        let Some(place) = row.try_get::<Option<String>, _>("source_app_id")? else {
            continue;
        };
        if covers(&gone, &place) && !kept.iter().any(|other| covers(other, &place)) {
            games.push(row.try_get("id")?);
        }
    }
    Ok(games)
}

/// Every game that searching a folder added, whether or not the folder is
/// still on the list.
pub async fn games_from_folders(pool: &SqlitePool) -> AppResult<Vec<i64>> {
    let rows = sqlx::query("SELECT id FROM games WHERE source = 'scan'")
        .fetch_all(pool)
        .await?;
    rows.iter().map(|row| Ok(row.try_get("id")?)).collect()
}

// ---------------------------------------------------------- starting directly

/// Games the user wants started from their own file instead of the launcher.
pub async fn direct_starts(pool: &SqlitePool) -> AppResult<HashSet<i64>> {
    Ok(get_setting(pool, DIRECT)
        .await?
        .and_then(|json| serde_json::from_str(&json).ok())
        .unwrap_or_default())
}

pub async fn set_direct_start(pool: &SqlitePool, game_id: i64, direct: bool) -> AppResult<()> {
    let mut games = direct_starts(pool).await?;
    let changed = if direct {
        games.insert(game_id)
    } else {
        games.remove(&game_id)
    };
    if changed {
        set_setting(pool, DIRECT, &serde_json::to_string(&games)?).await?;
    }
    Ok(())
}

/// Does another game's file live in this folder too? Then the folder cannot be
/// used to recognise this game's processes, or to stop them.
pub async fn is_shared_folder(pool: &SqlitePool, game_id: i64, folder: &str) -> AppResult<bool> {
    let folder = path_key(folder);
    let others: Vec<String> = sqlx::query_scalar(
        "SELECT e.path FROM game_executables e JOIN games g ON g.id = e.game_id \
         WHERE g.primary_exe_id = e.id AND g.id <> ?1",
    )
    .bind(game_id)
    .fetch_all(pool)
    .await?;
    Ok(others
        .iter()
        .any(|path| is_inside(&path_key(path), &folder)))
}

pub struct Owner {
    pub id: i64,
    pub title: String,
    pub source: String,
}

/// The game in the library that a running program belongs to: one of its own
/// files, or something in a folder that is that game's alone.
pub async fn game_of_program(pool: &SqlitePool, program: &str) -> AppResult<Option<Owner>> {
    let program = path_key(program);
    let rows = sqlx::query(
        "SELECT g.id, g.title, g.source, g.install_path, e.path FROM games g \
         LEFT JOIN game_executables e ON e.game_id = g.id",
    )
    .fetch_all(pool)
    .await?;
    let mut inside = None;
    for row in rows {
        let owner = || -> Result<Owner, sqlx::Error> {
            Ok(Owner {
                id: row.try_get("id")?,
                title: row.try_get("title")?,
                source: row.try_get("source")?,
            })
        };
        let file: Option<String> = row.try_get("path")?;
        if file.is_some_and(|file| path_key(&file) == program) {
            return Ok(Some(owner()?));
        }
        let folder: Option<String> = row.try_get("install_path")?;
        // A game added by hand may sit in Downloads, among everything else.
        if folder.is_some_and(|folder| is_inside(&program, &path_key(&folder)))
            && row.try_get::<String, _>("source")? != "manual"
        {
            inside = Some(owner()?);
        }
    }
    Ok(inside)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pc::fake::FakePc;

    async fn pool(fake: &FakePc) -> SqlitePool {
        crate::db::connect(&fake.path("library.db")).await.unwrap()
    }

    fn program(path: &Path) -> Candidate {
        Candidate {
            path: path.to_path_buf(),
            size: 1,
            score: 50.0,
            reason: "Largest file".into(),
        }
    }

    fn game(fake: &FakePc, id: &str, title: &str) -> Import {
        let exe = fake.file(&format!("D/{title}/{title}.exe"), "x");
        Import {
            app_id: id.into(),
            title: title.into(),
            folder: Some(exe.parent().unwrap().display().to_string()),
            programs: vec![program(&exe)],
            ..Default::default()
        }
    }

    async fn titles(pool: &SqlitePool) -> Vec<String> {
        let games = list_games(pool, true).await.unwrap();
        games.into_iter().map(|view| view.game.title).collect()
    }

    #[tokio::test]
    async fn a_folder_gives_back_only_the_games_it_added() {
        let fake = FakePc::new();
        let pool = pool(&fake).await;
        let folder = |path: &str| fake.path(path).display().to_string();
        for path in ["D", "D/Kept"] {
            fake.file(&format!("{path}/.keep"), "x");
        }
        let found = |name: &str| {
            let mut found = game(&fake, name, name);
            found.app_id = path_key(&folder(&format!("D/{name}")));
            found
        };
        let scanned = [found("Hades"), found("Celeste"), found("Kept")];
        import(&pool, "scan", &scanned, false).await.unwrap();
        import(&pool, "steam", &[game(&fake, "1", "Portal")], true)
            .await
            .unwrap();
        let all = super::super::add_scan_folder(&pool, &folder("D"), 4)
            .await
            .unwrap();
        super::super::add_scan_folder(&pool, &folder("D/Kept"), 4)
            .await
            .unwrap();

        // Neither the Steam game nor the one another folder would find again.
        assert_eq!(games_from_folder(&pool, all).await.unwrap().len(), 2);
        assert!(games_from_folder(&pool, all + 100)
            .await
            .unwrap()
            .is_empty());
        // All of them, still without the Steam one.
        assert_eq!(games_from_folders(&pool).await.unwrap().len(), 3);
    }

    #[tokio::test]
    async fn importing_twice_adds_once() {
        let fake = FakePc::new();
        let pool = pool(&fake).await;
        let found = [game(&fake, "1", "Hades"), game(&fake, "2", "Celeste")];
        assert_eq!(
            import(&pool, "steam", &found, true)
                .await
                .unwrap()
                .added
                .len(),
            2
        );
        let again = import(&pool, "steam", &found, true).await.unwrap();
        assert_eq!((again.added.len(), again.returned, again.gone), (0, 0, 0));
        assert_eq!(titles(&pool).await, ["Celeste", "Hades"]);
    }

    /// Edits survive, and so does everything about a game that comes and goes.
    #[tokio::test]
    async fn uninstalling_and_reinstalling_keeps_the_game() {
        let fake = FakePc::new();
        let pool = pool(&fake).await;
        let found = [game(&fake, "1", "Hades")];
        let id = import(&pool, "steam", &found, true).await.unwrap().added[0];
        let edit = GameUpdate {
            title: Some("Hades (my favourite)".into()),
            tags: Some(vec!["roguelike".into()]),
            ..Default::default()
        };
        update_game(&pool, id, edit).await.unwrap();

        assert_eq!(import(&pool, "steam", &[], true).await.unwrap().gone, 1);
        assert_eq!(get_game(&pool, id).await.unwrap().game.install_path, None);
        // Being away is only reported once.
        assert_eq!(import(&pool, "steam", &[], true).await.unwrap().gone, 0);

        let back = import(&pool, "steam", &found, true).await.unwrap();
        assert_eq!((back.added.len(), back.returned), (0, 1));
        let view = get_game(&pool, id).await.unwrap();
        assert_eq!(view.game.title, "Hades (my favourite)");
        assert_eq!(view.tags, ["roguelike"]);
        assert!(view.exe_exists);
    }

    /// Removing Steam deletes its games as well, and leaves nobody to ask.
    #[tokio::test]
    async fn games_that_went_away_with_their_launcher_leave_the_library() {
        let fake = FakePc::new();
        let pool = pool(&fake).await;
        let found = [game(&fake, "1", "Hades"), game(&fake, "2", "Portal 2")];
        let ids = import(&pool, "steam", &found, true).await.unwrap().ids;
        std::fs::remove_dir_all(found[0].folder.as_ref().unwrap()).unwrap();

        // Steam is not there any more, so its list is empty and incomplete.
        assert_eq!(import(&pool, "steam", &[], false).await.unwrap().gone, 1);
        let folder = |view: GameView| view.game.install_path;
        assert_eq!(folder(get_game(&pool, ids["1"]).await.unwrap()), None);
        // This one is still on the disk, in a library Steam did not delete.
        assert!(folder(get_game(&pool, ids["2"]).await.unwrap()).is_some());
    }

    #[test]
    fn an_unplugged_drive_does_not_uninstall_anything() {
        let fake = FakePc::new();
        assert!(was_deleted(&fake.path("D/Hades")));
        assert!(!was_deleted(&fake.root));
        if cfg!(windows) {
            assert!(!was_deleted(Path::new(r"Q:\SteamLibrary\Hades")));
        }
    }

    /// If a launcher could not be read, nothing is marked as uninstalled.
    #[tokio::test]
    async fn an_incomplete_list_removes_nothing() {
        let fake = FakePc::new();
        let pool = pool(&fake).await;
        import(&pool, "steam", &[game(&fake, "1", "Hades")], true)
            .await
            .unwrap();
        assert_eq!(import(&pool, "steam", &[], false).await.unwrap().gone, 0);
        // Nor does another launcher's list.
        assert_eq!(import(&pool, "epic", &[], true).await.unwrap().gone, 0);
    }

    #[tokio::test]
    async fn a_game_added_by_hand_is_left_exactly_as_it_is() {
        let fake = FakePc::new();
        let pool = pool(&fake).await;
        let found = game(&fake, "1", "Hades");
        let exe = found.programs[0].path.display().to_string();
        let mine = NewGame {
            title: Some("My Hades".into()),
            exe_path: exe,
            launch_args: Some("-windowed".into()),
            working_dir: None,
            run_as_admin: None,
            source: None,
        };
        let id = insert_manual_game(&pool, mine).await.unwrap();

        let result = import(&pool, "steam", &[found], true).await.unwrap();
        assert!(result.added.is_empty());
        assert_eq!(result.ids["1"], id);
        let view = get_game(&pool, id).await.unwrap();
        assert_eq!(
            (view.game.title.as_str(), view.game.source.as_str()),
            ("My Hades", "manual")
        );
        assert_eq!(view.game.launch_args, "-windowed");
    }

    #[tokio::test]
    async fn two_launchers_reporting_one_folder_make_one_game() {
        let fake = FakePc::new();
        let pool = pool(&fake).await;
        import(&pool, "steam", &[game(&fake, "1", "Titanfall 2")], true)
            .await
            .unwrap();
        let mut same = game(&fake, "ea-1", "Titanfall 2");
        same.programs.clear();
        assert!(import(&pool, "ea", &[same], true)
            .await
            .unwrap()
            .added
            .is_empty());
        // A folder scan that lands inside it is the same game as well.
        let inner = fake.file("D/Titanfall 2/bin/tool.exe", "x");
        let scanned = Import {
            app_id: "x".into(),
            title: "bin".into(),
            folder: Some(inner.parent().unwrap().display().to_string()),
            programs: vec![program(&inner)],
            ..Default::default()
        };
        assert!(import(&pool, "scan", &[scanned], false)
            .await
            .unwrap()
            .added
            .is_empty());
        assert_eq!(titles(&pool).await, ["Titanfall 2"]);
    }

    #[tokio::test]
    async fn a_scanned_game_moves_to_its_launcher() {
        let fake = FakePc::new();
        let pool = pool(&fake).await;
        let id = import(&pool, "scan", &[game(&fake, "d:/hades", "Hades")], false)
            .await
            .unwrap()
            .added[0];
        assert!(import(&pool, "epic", &[game(&fake, "Min", "Hades")], true)
            .await
            .unwrap()
            .added
            .is_empty());
        let view = get_game(&pool, id).await.unwrap();
        assert_eq!(
            (
                view.game.source.as_str(),
                view.game.source_app_id.as_deref()
            ),
            ("epic", Some("Min"))
        );
    }

    #[tokio::test]
    async fn a_removed_game_stays_removed_until_asked_back() {
        let fake = FakePc::new();
        let pool = pool(&fake).await;
        let found = [game(&fake, "1", "Hades")];
        let id = import(&pool, "steam", &found, true).await.unwrap().added[0];
        remove_game(&pool, id).await.unwrap();
        assert!(import(&pool, "steam", &found, true)
            .await
            .unwrap()
            .added
            .is_empty());
        assert_eq!(removed_games(&pool).await.unwrap(), ["steam/1"]);

        forget_removed(&pool).await.unwrap();
        assert_eq!(
            import(&pool, "steam", &found, true)
                .await
                .unwrap()
                .added
                .len(),
            1
        );
    }

    #[tokio::test]
    async fn a_file_that_moved_is_replaced_but_a_working_choice_is_kept() {
        let fake = FakePc::new();
        let pool = pool(&fake).await;
        let mut found = game(&fake, "1", "Hades");
        let old = found.programs[0].path.clone();
        let other = fake.file("D/Hades/x64/Hades.exe", "x");
        let id = import(&pool, "epic", &[found.clone()], true)
            .await
            .unwrap()
            .added[0];

        found.programs = vec![program(&other)];
        import(&pool, "epic", &[found.clone()], true).await.unwrap();
        let primary = |view: GameView| view.primary_exe_path.unwrap();
        assert_eq!(
            primary(get_game(&pool, id).await.unwrap()),
            old.display().to_string()
        );

        std::fs::remove_file(old).unwrap();
        import(&pool, "epic", &[found], true).await.unwrap();
        assert_eq!(
            primary(get_game(&pool, id).await.unwrap()),
            other.display().to_string()
        );
    }

    #[tokio::test]
    async fn a_folder_with_two_games_is_nobodys_own() {
        let fake = FakePc::new();
        let pool = pool(&fake).await;
        let ids = import(
            &pool,
            "steam",
            &[game(&fake, "1", "Hades"), game(&fake, "2", "Celeste")],
            true,
        )
        .await
        .unwrap()
        .added;
        let folder = |path: &str| fake.path(path).display().to_string();
        assert!(is_shared_folder(&pool, ids[0], &folder("D")).await.unwrap());
        assert!(!is_shared_folder(&pool, ids[0], &folder("D/Hades"))
            .await
            .unwrap());
    }

    #[tokio::test]
    async fn a_running_program_is_matched_to_its_game() {
        let fake = FakePc::new();
        let pool = pool(&fake).await;
        let found = [game(&fake, "1", "Hades"), game(&fake, "2", "Hades 2")];
        let ids = import(&pool, "steam", &found, true).await.unwrap().ids;
        let owner = |path: &str| {
            let (pool, path) = (pool.clone(), fake.path(path).display().to_string());
            async move {
                game_of_program(&pool, &path)
                    .await
                    .unwrap()
                    .map(|owner| owner.id)
            }
        };
        assert_eq!(owner("D/Hades/Hades.exe").await, Some(ids["1"]));
        assert_eq!(owner("D/Hades 2/bin/game.exe").await, Some(ids["2"]));
        assert_eq!(owner("D/Browser/browser.exe").await, None);
    }

    #[tokio::test]
    async fn starting_directly_is_remembered_per_game() {
        let fake = FakePc::new();
        let pool = pool(&fake).await;
        set_direct_start(&pool, 7, true).await.unwrap();
        set_direct_start(&pool, 9, true).await.unwrap();
        set_direct_start(&pool, 7, false).await.unwrap();
        assert_eq!(direct_starts(&pool).await.unwrap(), HashSet::from([9]));
    }

    #[test]
    fn paths_are_compared_the_way_windows_does() {
        assert_eq!(path_key(r"D:\Games\HADES\"), "d:/games/hades");
        assert!(is_inside("d:/games/hades/x.exe", "d:/games/hades"));
        assert!(!is_inside("d:/games/hades 2/x.exe", "d:/games/hades"));
        assert!(!is_inside("d:/games/hades", "d:/games/hades"));
    }
}
