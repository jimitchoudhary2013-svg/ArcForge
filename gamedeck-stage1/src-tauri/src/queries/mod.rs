//! Every SQL statement in the app lives here. Commands call these; the frontend
//! never sees SQL.

pub mod imports;
pub mod streaming;

use crate::error::{AppError, AppResult};
use crate::models::*;
use crate::stores::Store;
use crate::util::{now_unix, sort_title, title_from_exe};
use sqlx::{Row, SqlitePool};
use std::collections::HashMap;
use std::path::Path;

// ---------------------------------------------------------------- reads

pub async fn list_games(pool: &SqlitePool, include_hidden: bool) -> AppResult<Vec<GameView>> {
    // Two literals rather than one assembled string: sqlx 0.9 only accepts
    // `&'static str` as SQL, which keeps dynamic text out of queries entirely.
    let games: Vec<Game> = if include_hidden {
        sqlx::query_as(
            "SELECT id, title, sort_title, source, source_app_id, install_path, install_size, \
             primary_exe_id, launch_args, working_dir, run_as_admin, pre_launch_cmd, \
             post_exit_cmd, cover_path, hero_path, hidden, last_played_at, launch_count, \
             added_at, updated_at \
             FROM games ORDER BY sort_title ASC",
        )
        .fetch_all(pool)
        .await?
    } else {
        sqlx::query_as(
            "SELECT id, title, sort_title, source, source_app_id, install_path, install_size, \
             primary_exe_id, launch_args, working_dir, run_as_admin, pre_launch_cmd, \
             post_exit_cmd, cover_path, hero_path, hidden, last_played_at, launch_count, \
             added_at, updated_at \
             FROM games WHERE hidden = 0 ORDER BY sort_title ASC",
        )
        .fetch_all(pool)
        .await?
    };
    assemble(pool, games).await
}

pub async fn get_game(pool: &SqlitePool, id: i64) -> AppResult<GameView> {
    let game: Option<Game> = sqlx::query_as(
        "SELECT id, title, sort_title, source, source_app_id, install_path, install_size, \
         primary_exe_id, launch_args, working_dir, run_as_admin, pre_launch_cmd, \
         post_exit_cmd, cover_path, hero_path, hidden, last_played_at, launch_count, \
         added_at, updated_at \
         FROM games WHERE id = ?1",
    )
    .bind(id)
    .fetch_optional(pool)
    .await?;
    let game = game.ok_or(AppError::UnknownGame(id))?;
    let mut views = assemble(pool, vec![game]).await?;
    views.pop().ok_or(AppError::UnknownGame(id))
}

/// Attaches executables, tags and playtime to a set of games using a fixed
/// number of queries rather than one per game.
async fn assemble(pool: &SqlitePool, games: Vec<Game>) -> AppResult<Vec<GameView>> {
    if games.is_empty() {
        return Ok(Vec::new());
    }

    let exes: Vec<GameExecutable> = sqlx::query_as(
        "SELECT id, game_id, path, file_size, rank_score, rank_reason, detected_by \
         FROM game_executables ORDER BY rank_score DESC, path ASC",
    )
    .fetch_all(pool)
    .await?;

    let mut exe_by_game: HashMap<i64, Vec<GameExecutable>> = HashMap::new();
    let mut exe_path_by_id: HashMap<i64, String> = HashMap::new();
    for exe in exes {
        exe_path_by_id.insert(exe.id, exe.path.clone());
        exe_by_game.entry(exe.game_id).or_default().push(exe);
    }

    let mut tags_by_game: HashMap<i64, Vec<String>> = HashMap::new();
    let tag_rows = sqlx::query(
        "SELECT gt.game_id AS game_id, t.name AS name \
         FROM game_tags gt JOIN tags t ON t.id = gt.tag_id ORDER BY t.name ASC",
    )
    .fetch_all(pool)
    .await?;
    for row in tag_rows {
        let gid: i64 = row.try_get("game_id")?;
        let name: String = row.try_get("name")?;
        tags_by_game.entry(gid).or_default().push(name);
    }

    let mut play_by_game: HashMap<i64, (i64, i64)> = HashMap::new();
    let play_rows = sqlx::query(
        "SELECT game_id, COALESCE(SUM(duration_s), 0) AS total, COUNT(*) AS runs \
         FROM play_sessions WHERE ended_at IS NOT NULL GROUP BY game_id",
    )
    .fetch_all(pool)
    .await?;
    for row in play_rows {
        let gid: i64 = row.try_get("game_id")?;
        let total: i64 = row.try_get("total")?;
        let runs: i64 = row.try_get("runs")?;
        play_by_game.insert(gid, (total, runs));
    }

    let direct = imports::direct_starts(pool).await?;
    let streamed = streaming::linked_games(pool).await?;

    let mut out = Vec::with_capacity(games.len());
    for game in games {
        let primary_exe_path = game
            .primary_exe_id
            .and_then(|id| exe_path_by_id.get(&id).cloned());
        let exe_exists = primary_exe_path
            .as_deref()
            .map(|p| Path::new(p).is_file())
            .unwrap_or(false);
        let (playtime_s, session_count) = play_by_game.get(&game.id).copied().unwrap_or((0, 0));

        let store = Store::from_id(&game.source);
        let start_directly = store.is_some() && direct.contains(&game.id);
        let ready = match store {
            Some(_) if !start_directly => game
                .install_path
                .as_deref()
                .is_some_and(|folder| Path::new(folder).is_dir()),
            _ => exe_exists,
        };

        out.push(GameView {
            ready,
            // These have no launcher in between; their file is all there is.
            starts_with: store
                .filter(|store| !matches!(store, Store::Gog | Store::Ea | Store::Itch))
                .map(|store| store.name().to_string()),
            start_directly,
            icon_path: crate::art::game_icon(game.id).map(|path| path.display().to_string()),
            in_sunshine: streamed.contains(&game.id),
            executables: exe_by_game.remove(&game.id).unwrap_or_default(),
            tags: tags_by_game.remove(&game.id).unwrap_or_default(),
            playtime_s,
            session_count,
            primary_exe_path,
            exe_exists,
            game,
        });
    }
    Ok(out)
}

// ---------------------------------------------------------------- writes

/// Only files Windows can start directly are accepted, so a game can never be
/// saved in a state where pressing Play is guaranteed to fail.
fn checked_exe_path(raw: &str) -> AppResult<String> {
    // Explorer's "Copy as path" wraps the path in quotes.
    let exe_path = raw.trim().trim_matches('"').to_string();
    if exe_path.is_empty() {
        return Err(AppError::user("Pick the game's .exe file first."));
    }
    let path = Path::new(&exe_path);
    if !path.is_file() {
        return Err(AppError::user(format!(
            "There is no file at {exe_path}. Pick the game's .exe file."
        )));
    }
    let launchable = path.extension().is_some_and(|ext| {
        ["exe", "bat", "cmd"]
            .iter()
            .any(|known| ext.eq_ignore_ascii_case(known))
    });
    if cfg!(windows) && !launchable {
        return Err(AppError::user(
            "ARCFORGE can start .exe, .bat and .cmd files. For a shortcut, right-click it, \
             choose \"Open file location\", and pick the .exe you find there.",
        ));
    }
    Ok(exe_path)
}

/// Points a game at a different file, for when it was moved or reinstalled.
pub async fn set_executable(pool: &SqlitePool, game_id: i64, raw_path: &str) -> AppResult<()> {
    let exe_path = checked_exe_path(raw_path)?;
    let path = Path::new(&exe_path);
    let file_size = std::fs::metadata(path).ok().map(|m| m.len() as i64);
    let install_path = path.parent().map(crate::util::pretty_path);

    let mut tx = pool.begin().await?;
    let exe_id: i64 = sqlx::query_scalar(
        "INSERT INTO game_executables (game_id, path, file_size, rank_score, rank_reason, detected_by) \
         VALUES (?1, ?2, ?3, 100.0, 'Chosen by hand', 'manual') \
         ON CONFLICT(game_id, path) DO UPDATE SET file_size = excluded.file_size RETURNING id",
    )
    .bind(game_id)
    .bind(&exe_path)
    .bind(file_size)
    .fetch_one(&mut *tx)
    .await?;
    sqlx::query(
        "UPDATE games SET primary_exe_id = ?2, install_path = ?3, updated_at = ?4 WHERE id = ?1",
    )
    .bind(game_id)
    .bind(exe_id)
    .bind(install_path)
    .bind(now_unix())
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(())
}

/// Inserts a game plus its first executable and points `primary_exe_id` at it.
pub async fn insert_manual_game(pool: &SqlitePool, new: NewGame) -> AppResult<i64> {
    let exe_path = checked_exe_path(&new.exe_path)?;
    let path = Path::new(&exe_path);

    let existing = sqlx::query(
        "SELECT g.title AS title, g.hidden AS hidden FROM game_executables e \
         JOIN games g ON g.id = e.game_id WHERE LOWER(e.path) = LOWER(?1) LIMIT 1",
    )
    .bind(&exe_path)
    .fetch_optional(pool)
    .await?;
    if let Some(row) = existing {
        let title: String = row.try_get("title")?;
        let hidden: bool = row.try_get("hidden")?;
        return Err(AppError::user(if hidden {
            format!("{title} is already in your library, but it is hidden. Look under Hidden in your library.")
        } else {
            format!("{title} is already in your library.")
        }));
    }

    let title = new
        .title
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| title_from_exe(&exe_path));

    let install_path = path.parent().map(crate::util::pretty_path);
    let file_size = std::fs::metadata(path).ok().map(|m| m.len() as i64);
    let now = now_unix();

    let mut tx = pool.begin().await?;

    let game_id: i64 = sqlx::query(
        "INSERT INTO games (title, sort_title, source, install_path, launch_args, \
         working_dir, run_as_admin, added_at, updated_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?8) RETURNING id",
    )
    .bind(&title)
    .bind(sort_title(&title))
    .bind(new.source.unwrap_or_else(|| "manual".to_string()))
    .bind(&install_path)
    .bind(new.launch_args.unwrap_or_default())
    .bind(new.working_dir.filter(|w| !w.trim().is_empty()))
    .bind(new.run_as_admin.unwrap_or(false))
    .bind(now)
    .fetch_one(&mut *tx)
    .await?
    .try_get("id")?;

    let exe_id: i64 = sqlx::query(
        "INSERT INTO game_executables (game_id, path, file_size, rank_score, rank_reason, detected_by) \
         VALUES (?1, ?2, ?3, 100.0, 'Chosen by hand', 'manual') RETURNING id",
    )
    .bind(game_id)
    .bind(&exe_path)
    .bind(file_size)
    .fetch_one(&mut *tx)
    .await?
    .try_get("id")?;

    sqlx::query("UPDATE games SET primary_exe_id = ?1 WHERE id = ?2")
        .bind(exe_id)
        .bind(game_id)
        .execute(&mut *tx)
        .await?;

    tx.commit().await?;
    Ok(game_id)
}

pub async fn update_game(pool: &SqlitePool, id: i64, patch: GameUpdate) -> AppResult<()> {
    let exists: Option<i64> = sqlx::query_scalar("SELECT id FROM games WHERE id = ?1")
        .bind(id)
        .fetch_optional(pool)
        .await?;
    if exists.is_none() {
        return Err(AppError::UnknownGame(id));
    }

    // The primary executable must be one of this game's own candidates.
    if let Some(exe_id) = patch.primary_exe_id {
        let owned: Option<i64> =
            sqlx::query_scalar("SELECT id FROM game_executables WHERE id = ?1 AND game_id = ?2")
                .bind(exe_id)
                .bind(id)
                .fetch_optional(pool)
                .await?;
        if owned.is_none() {
            return Err(AppError::user(
                "That executable does not belong to this game.",
            ));
        }
    }

    let new_title = patch
        .title
        .as_ref()
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty());
    let new_sort = new_title.as_deref().map(sort_title);

    let mut tx = pool.begin().await?;

    // NULL in a bind means "leave alone"; an empty string clears a nullable
    // text column.
    sqlx::query(
        "UPDATE games SET
            title           = COALESCE(?2, title),
            sort_title      = COALESCE(?3, sort_title),
            launch_args     = COALESCE(?4, launch_args),
            working_dir     = CASE WHEN ?5 IS NULL THEN working_dir WHEN ?5 = '' THEN NULL ELSE ?5 END,
            run_as_admin    = COALESCE(?6, run_as_admin),
            pre_launch_cmd  = CASE WHEN ?7 IS NULL THEN pre_launch_cmd WHEN ?7 = '' THEN NULL ELSE ?7 END,
            post_exit_cmd   = CASE WHEN ?8 IS NULL THEN post_exit_cmd WHEN ?8 = '' THEN NULL ELSE ?8 END,
            cover_path      = CASE WHEN ?9 IS NULL THEN cover_path WHEN ?9 = '' THEN NULL ELSE ?9 END,
            hero_path       = CASE WHEN ?10 IS NULL THEN hero_path WHEN ?10 = '' THEN NULL ELSE ?10 END,
            hidden          = COALESCE(?11, hidden),
            primary_exe_id  = COALESCE(?12, primary_exe_id),
            updated_at      = ?13
         WHERE id = ?1",
    )
    .bind(id)
    .bind(new_title)
    .bind(new_sort)
    .bind(patch.launch_args)
    .bind(patch.working_dir)
    .bind(patch.run_as_admin)
    .bind(patch.pre_launch_cmd)
    .bind(patch.post_exit_cmd)
    .bind(patch.cover_path)
    .bind(patch.hero_path)
    .bind(patch.hidden)
    .bind(patch.primary_exe_id)
    .bind(now_unix())
    .execute(&mut *tx)
    .await?;

    if let Some(tags) = patch.tags {
        sqlx::query("DELETE FROM game_tags WHERE game_id = ?1")
            .bind(id)
            .execute(&mut *tx)
            .await?;
        for raw in tags {
            let name = raw.trim();
            if name.is_empty() {
                continue;
            }
            sqlx::query("INSERT OR IGNORE INTO tags (name) VALUES (?1)")
                .bind(name)
                .execute(&mut *tx)
                .await?;
            sqlx::query(
                "INSERT OR IGNORE INTO game_tags (game_id, tag_id) \
                 SELECT ?1, id FROM tags WHERE name = ?2",
            )
            .bind(id)
            .bind(name)
            .execute(&mut *tx)
            .await?;
        }
    }

    tx.commit().await?;
    Ok(())
}

pub async fn delete_game(pool: &SqlitePool, id: i64) -> AppResult<()> {
    let result = sqlx::query("DELETE FROM games WHERE id = ?1")
        .bind(id)
        .execute(pool)
        .await?;
    if result.rows_affected() == 0 {
        return Err(AppError::UnknownGame(id));
    }
    Ok(())
}

pub async fn all_tags(pool: &SqlitePool) -> AppResult<Vec<String>> {
    let rows = sqlx::query("SELECT name FROM tags ORDER BY name ASC")
        .fetch_all(pool)
        .await?;
    rows.into_iter()
        .map(|r| r.try_get::<String, _>("name").map_err(AppError::from))
        .collect()
}

// ---------------------------------------------------------------- sessions

pub async fn start_session(pool: &SqlitePool, game_id: i64, exe_path: &str) -> AppResult<i64> {
    let now = now_unix();
    let mut tx = pool.begin().await?;

    let session_id: i64 = sqlx::query(
        "INSERT INTO play_sessions (game_id, exe_path, started_at) VALUES (?1, ?2, ?3) RETURNING id",
    )
    .bind(game_id)
    .bind(exe_path)
    .bind(now)
    .fetch_one(&mut *tx)
    .await?
    .try_get("id")?;

    sqlx::query(
        "UPDATE games SET last_played_at = ?2, launch_count = launch_count + 1, updated_at = ?2 \
         WHERE id = ?1",
    )
    .bind(game_id)
    .bind(now)
    .execute(&mut *tx)
    .await?;

    tx.commit().await?;
    Ok(session_id)
}

/// Records progress while a game runs. If ARCFORGE or the PC dies mid-session,
/// everything up to the last save survives.
pub async fn save_progress(pool: &SqlitePool, session_id: i64, played_s: i64) -> AppResult<()> {
    sqlx::query("UPDATE play_sessions SET duration_s = ?2 WHERE id = ?1 AND ended_at IS NULL")
        .bind(session_id)
        .bind(played_s)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn finish_session(
    pool: &SqlitePool,
    session_id: i64,
    ended_at: i64,
    played_s: i64,
    exit_code: Option<i64>,
    reason: &str,
) -> AppResult<()> {
    sqlx::query(
        "UPDATE play_sessions \
         SET ended_at = MAX(started_at, ?2), duration_s = ?3, exit_code = ?4, ended_reason = ?5 \
         WHERE id = ?1 AND ended_at IS NULL",
    )
    .bind(session_id)
    .bind(ended_at)
    .bind(played_s)
    .bind(exit_code)
    .bind(reason)
    .execute(pool)
    .await?;
    Ok(())
}

/// Takes back a launch that came to nothing, because its launcher never started
/// the game: it was not played, so it should not look as if it was.
pub async fn discard_session(pool: &SqlitePool, session_id: i64) -> AppResult<()> {
    let mut tx = pool.begin().await?;
    let game: Option<i64> =
        sqlx::query_scalar("DELETE FROM play_sessions WHERE id = ?1 RETURNING game_id")
            .bind(session_id)
            .fetch_optional(&mut *tx)
            .await?;
    if let Some(game) = game {
        sqlx::query(
            "UPDATE games SET launch_count = MAX(0, launch_count - 1), last_played_at = \
             (SELECT MAX(started_at) FROM play_sessions WHERE game_id = ?1) WHERE id = ?1",
        )
        .bind(game)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(())
}

/// Called at startup: a session with no end time means ARCFORGE stopped without
/// warning while a game was running. Keep the time that had been saved.
pub async fn close_orphaned_sessions(pool: &SqlitePool) -> AppResult<u64> {
    let result = sqlx::query(
        "UPDATE play_sessions \
         SET duration_s = COALESCE(duration_s, 0), \
             ended_at = started_at + COALESCE(duration_s, 0), \
             ended_reason = 'orphaned' \
         WHERE ended_at IS NULL",
    )
    .execute(pool)
    .await?;
    Ok(result.rows_affected())
}

// ---------------------------------------------------------------- settings

pub async fn get_setting(pool: &SqlitePool, key: &str) -> AppResult<Option<String>> {
    let value: Option<String> = sqlx::query_scalar("SELECT value FROM settings WHERE key = ?1")
        .bind(key)
        .fetch_optional(pool)
        .await?;
    Ok(value)
}

pub async fn set_setting(pool: &SqlitePool, key: &str, value: &str) -> AppResult<()> {
    sqlx::query(
        "INSERT INTO settings (key, value) VALUES (?1, ?2) \
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
    )
    .bind(key)
    .bind(value)
    .execute(pool)
    .await?;
    Ok(())
}

/// A yes/no setting, or `default` until the user has chosen.
pub async fn is_on(pool: &SqlitePool, key: &str, default: bool) -> AppResult<bool> {
    Ok(get_setting(pool, key)
        .await?
        .map_or(default, |value| value == "1"))
}

pub async fn all_settings(pool: &SqlitePool) -> AppResult<HashMap<String, String>> {
    let rows = sqlx::query("SELECT key, value FROM settings")
        .fetch_all(pool)
        .await?;
    let mut map = HashMap::new();
    for row in rows {
        map.insert(
            row.try_get::<String, _>("key")?,
            row.try_get::<String, _>("value")?,
        );
    }
    Ok(map)
}

// ---------------------------------------------------------------- scan folders

pub async fn list_scan_folders(pool: &SqlitePool) -> AppResult<Vec<ScanFolder>> {
    let folders = sqlx::query_as(
        "SELECT id, path, max_depth, enabled, added_at FROM scan_folders ORDER BY path ASC",
    )
    .fetch_all(pool)
    .await?;
    Ok(folders)
}

pub async fn add_scan_folder(pool: &SqlitePool, path: &str, max_depth: i64) -> AppResult<i64> {
    let trimmed = path.trim();
    if !Path::new(trimmed).is_dir() {
        return Err(AppError::user(format!("{trimmed} is not a folder.")));
    }
    let id: i64 = sqlx::query(
        "INSERT INTO scan_folders (path, max_depth, enabled, added_at) VALUES (?1, ?2, 1, ?3) \
         ON CONFLICT(path) DO UPDATE SET max_depth = excluded.max_depth, enabled = 1 \
         RETURNING id",
    )
    .bind(trimmed)
    .bind(max_depth.clamp(1, 12))
    .bind(now_unix())
    .fetch_one(pool)
    .await?
    .try_get("id")?;
    Ok(id)
}

pub async fn remove_scan_folder(pool: &SqlitePool, id: i64) -> AppResult<()> {
    sqlx::query("DELETE FROM scan_folders WHERE id = ?1")
        .bind(id)
        .execute(pool)
        .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn library() -> (SqlitePool, i64, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!(
            "gamedeck-db-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("Hades")).unwrap();
        let exe = dir.join("Hades").join("hades.exe");
        std::fs::write(&exe, b"x").unwrap();
        let pool = crate::db::connect(&dir.join("library.db")).await.unwrap();
        let id = insert_manual_game(&pool, new_game(&exe)).await.unwrap();
        (pool, id, exe)
    }

    fn new_game(exe: &Path) -> NewGame {
        NewGame {
            title: None,
            exe_path: exe.display().to_string(),
            launch_args: None,
            working_dir: None,
            run_as_admin: None,
            source: None,
        }
    }

    #[tokio::test]
    async fn playtime_survives_gamedeck_being_killed() {
        let (pool, id, _) = library().await;
        let session = start_session(&pool, id, "hades.exe").await.unwrap();
        save_progress(&pool, session, 5400).await.unwrap();

        // Next start after a crash.
        assert_eq!(close_orphaned_sessions(&pool).await.unwrap(), 1);
        assert_eq!(get_game(&pool, id).await.unwrap().playtime_s, 5400);
    }

    #[tokio::test]
    async fn a_finished_session_is_counted_once() {
        let (pool, id, _) = library().await;
        let session = start_session(&pool, id, "hades.exe").await.unwrap();
        save_progress(&pool, session, 30).await.unwrap();
        for _ in 0..2 {
            finish_session(&pool, session, now_unix(), 60, Some(0), "exited")
                .await
                .unwrap();
        }
        assert_eq!(close_orphaned_sessions(&pool).await.unwrap(), 0);
        let game = get_game(&pool, id).await.unwrap();
        assert_eq!((game.playtime_s, game.session_count), (60, 1));
        assert_eq!(game.game.launch_count, 1);
    }

    #[tokio::test]
    async fn a_launch_that_came_to_nothing_leaves_no_trace() {
        let (pool, id, _) = library().await;
        let real = start_session(&pool, id, "hades.exe").await.unwrap();
        finish_session(&pool, real, now_unix(), 600, None, "exited")
            .await
            .unwrap();
        let before = get_game(&pool, id).await.unwrap();

        let nothing = start_session(&pool, id, "").await.unwrap();
        discard_session(&pool, nothing).await.unwrap();
        discard_session(&pool, nothing).await.unwrap();
        let after = get_game(&pool, id).await.unwrap();
        assert_eq!(after.game.launch_count, 1);
        assert_eq!(after.game.last_played_at, before.game.last_played_at);
        assert_eq!((after.session_count, after.playtime_s), (1, 600));
    }

    #[tokio::test]
    async fn the_same_game_cannot_be_added_twice() {
        let (pool, id, exe) = library().await;
        let err = insert_manual_game(&pool, new_game(&exe)).await.unwrap_err();
        assert!(err.to_string().contains("already in your library"));

        let hide = GameUpdate {
            hidden: Some(true),
            ..Default::default()
        };
        update_game(&pool, id, hide).await.unwrap();
        let err = insert_manual_game(&pool, new_game(&exe)).await.unwrap_err();
        assert!(err.to_string().contains("hidden"));
    }

    #[tokio::test]
    async fn a_moved_game_can_be_pointed_at_its_new_location() {
        let (pool, id, exe) = library().await;
        let moved = exe.with_file_name("hades2.exe");
        std::fs::rename(&exe, &moved).unwrap();
        assert!(!get_game(&pool, id).await.unwrap().exe_exists);

        set_executable(&pool, id, &format!("\"{}\"", moved.display()))
            .await
            .unwrap();
        let game = get_game(&pool, id).await.unwrap();
        assert!(game.exe_exists);
        assert_eq!(game.executables.len(), 2);
    }

    #[tokio::test]
    async fn clearing_and_keeping_fields_are_different() {
        let (pool, id, _) = library().await;
        let patch = |dir: Option<&str>| GameUpdate {
            working_dir: dir.map(str::to_string),
            ..Default::default()
        };
        update_game(&pool, id, patch(Some("D:/Saves")))
            .await
            .unwrap();
        update_game(&pool, id, patch(None)).await.unwrap();
        let game = get_game(&pool, id).await.unwrap().game;
        assert_eq!(game.working_dir.as_deref(), Some("D:/Saves"));
        update_game(&pool, id, patch(Some(""))).await.unwrap();
        assert_eq!(get_game(&pool, id).await.unwrap().game.working_dir, None);
    }
}
