use crate::error::AppResult;
use sha2::{Digest, Sha384};
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous};
use sqlx::SqlitePool;
use std::path::Path;
use std::time::Duration;

/// Migrations are embedded at compile time, so the shipped binary can upgrade a
/// user's existing library without any files alongside it. sqlx records applied
/// versions in `_sqlx_migrations` and refuses to run a modified one, which is
/// what keeps a library from being silently corrupted by an app update.
pub static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("./migrations");

pub async fn connect(db_path: &Path) -> AppResult<SqlitePool> {
    if let Some(parent) = db_path.parent() {
        std::fs::create_dir_all(parent)?;
    }

    let options = SqliteConnectOptions::new()
        .filename(db_path)
        .create_if_missing(true)
        // Enforced per connection: the migration runner wraps each file in a
        // transaction, where the pragma would be ignored.
        .foreign_keys(true)
        .journal_mode(SqliteJournalMode::Wal)
        .synchronous(SqliteSynchronous::Normal)
        .busy_timeout(Duration::from_secs(10));

    let pool = SqlitePoolOptions::new()
        .max_connections(4)
        .acquire_timeout(Duration::from_secs(15))
        .connect_with(options)
        .await?;

    ignore_line_ending_differences(&pool).await?;
    MIGRATOR.run(&pool).await?;

    Ok(pool)
}

/// sqlx refuses to open a library if a migration it already applied has
/// changed, and it compares byte for byte. The first GameDeck build checked
/// these files out with Windows line endings, so the same migration can have
/// two checksums. Treat those as equal; any other change is still refused.
async fn ignore_line_ending_differences(pool: &SqlitePool) -> AppResult<()> {
    let has_history: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = '_sqlx_migrations')",
    )
    .fetch_one(pool)
    .await?;
    if !has_history {
        return Ok(());
    }

    for migration in MIGRATOR.iter() {
        let unix = migration.sql.as_str().replace("\r\n", "\n");
        let windows = unix.replace('\n', "\r\n");
        for variant in [unix, windows] {
            sqlx::query(
                "UPDATE _sqlx_migrations SET checksum = ?1 WHERE version = ?2 AND checksum = ?3",
            )
            .bind(migration.checksum.as_ref())
            .bind(migration.version)
            .bind(Sha384::digest(variant).to_vec())
            .execute(pool)
            .await?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn reopen_after_checksum_of(name: &str, edit: impl Fn(&str) -> String) -> AppResult<()> {
        let path = std::env::temp_dir().join(format!("gamedeck-{name}-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let pool = connect(&path).await?;
        for migration in MIGRATOR.iter() {
            sqlx::query("UPDATE _sqlx_migrations SET checksum = ?1 WHERE version = ?2")
                .bind(Sha384::digest(edit(migration.sql.as_str())).to_vec())
                .bind(migration.version)
                .execute(&pool)
                .await?;
        }
        pool.close().await;
        connect(&path).await.map(|_| ())
    }

    #[tokio::test]
    async fn a_library_from_a_build_with_windows_line_endings_opens() {
        let windows = |sql: &str| sql.replace("\r\n", "\n").replace('\n', "\r\n");
        reopen_after_checksum_of("crlf", windows).await.unwrap();
    }

    #[tokio::test]
    async fn a_migration_that_really_changed_is_still_refused() {
        let changed = |sql: &str| format!("{sql} -- edited");
        assert!(reopen_after_checksum_of("edited", changed).await.is_err());
    }
}
