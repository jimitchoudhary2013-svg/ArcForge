//! Which games are offered to Moonlight through Sunshine.

use super::*;
use std::collections::HashSet;

/// Games the user switched on or off by hand, on top of the general setting.
const ALWAYS: &str = "sunshine_games_on";
const NEVER: &str = "sunshine_games_off";
pub const AUTOMATIC: &str = "sunshine_automatic";
pub const CERTIFICATE: &str = "sunshine_certificate";

async fn ids(pool: &SqlitePool, key: &str) -> AppResult<HashSet<i64>> {
    Ok(get_setting(pool, key)
        .await?
        .and_then(|json| serde_json::from_str(&json).ok())
        .unwrap_or_default())
}

async fn save_ids(pool: &SqlitePool, key: &str, ids: &HashSet<i64>) -> AppResult<()> {
    set_setting(pool, key, &serde_json::to_string(ids)?).await
}

pub struct Choice {
    pub automatic: bool,
    always: HashSet<i64>,
    never: HashSet<i64>,
}

impl Choice {
    pub fn includes(&self, game_id: i64) -> bool {
        self.always.contains(&game_id) || (self.automatic && !self.never.contains(&game_id))
    }
}

pub async fn choice(pool: &SqlitePool) -> AppResult<Choice> {
    Ok(Choice {
        automatic: is_on(pool, AUTOMATIC, false).await?,
        always: ids(pool, ALWAYS).await?,
        never: ids(pool, NEVER).await?,
    })
}

pub async fn choose(pool: &SqlitePool, game_id: i64, streamed: bool) -> AppResult<()> {
    let mut choice = choice(pool).await?;
    if streamed {
        choice.never.remove(&game_id);
        choice.always.insert(game_id);
    } else {
        choice.always.remove(&game_id);
        choice.never.insert(game_id);
    }
    save_ids(pool, ALWAYS, &choice.always).await?;
    save_ids(pool, NEVER, &choice.never).await
}

/// "Add my games automatically". Turning it on is a fresh start: games switched
/// off one by one earlier stay off, everything else is included.
pub async fn set_automatic(pool: &SqlitePool, on: bool) -> AppResult<()> {
    set_setting(pool, AUTOMATIC, if on { "1" } else { "0" }).await?;
    if !on {
        // Without this, games added by hand before would linger in the list
        // after the user asked for all of them to go.
        save_ids(pool, ALWAYS, &HashSet::new()).await?;
    }
    Ok(())
}

pub async fn linked_games(pool: &SqlitePool) -> AppResult<HashSet<i64>> {
    let ids: Vec<i64> = sqlx::query_scalar("SELECT game_id FROM sunshine_links")
        .fetch_all(pool)
        .await?;
    Ok(ids.into_iter().collect())
}

/// Remembers what Sunshine's list holds after a successful change.
pub async fn set_linked(
    pool: &SqlitePool,
    games: &[(i64, String)],
    written_by: &str,
) -> AppResult<()> {
    let mut tx = pool.begin().await?;
    sqlx::query("DELETE FROM sunshine_links")
        .execute(&mut *tx)
        .await?;
    for (game_id, name) in games {
        sqlx::query(
            "INSERT INTO sunshine_links (game_id, sunshine_app_name, write_path, synced_at) \
             VALUES (?1, ?2, ?3, ?4)",
        )
        .bind(game_id)
        .bind(name)
        .bind(written_by)
        .bind(now_unix())
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pc::fake::FakePc;

    #[tokio::test]
    async fn single_choices_win_over_the_general_setting() {
        let fake = FakePc::new();
        let pool = crate::db::connect(&fake.path("library.db")).await.unwrap();
        let includes = |id| {
            let pool = pool.clone();
            async move { choice(&pool).await.unwrap().includes(id) }
        };
        assert!(!includes(1).await, "nothing is shared until asked");

        choose(&pool, 1, true).await.unwrap();
        assert!(includes(1).await && !includes(2).await);

        set_automatic(&pool, true).await.unwrap();
        choose(&pool, 2, false).await.unwrap();
        assert!(includes(1).await && !includes(2).await && includes(3).await);

        set_automatic(&pool, false).await.unwrap();
        assert!(!includes(1).await && !includes(3).await);
    }
}
