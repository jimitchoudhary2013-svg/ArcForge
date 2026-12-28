//! Reading another program's SQLite file without getting in its way.

use sqlx::sqlite::{SqliteConnectOptions, SqliteRow};
use sqlx::{ConnectOptions, Connection};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

/// Runs one query against a private copy, so the launcher's own file is never
/// opened for writing, locked or changed, even while it is running.
pub fn read<T>(
    database: &Path,
    sql: &'static str,
    row: fn(&SqliteRow) -> Option<T>,
) -> Result<Vec<T>, String> {
    let copy = Copy::of(database).map_err(|err| err.to_string())?;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|err| err.to_string())?;
    let rows = runtime.block_on(async {
        let mut connection = SqliteConnectOptions::new()
            .filename(&copy.file)
            .connect()
            .await?;
        let rows = sqlx::query(sql).fetch_all(&mut connection).await?;
        connection.close().await?;
        Ok::<_, sqlx::Error>(rows)
    });
    Ok(rows
        .map_err(|err| err.to_string())?
        .iter()
        .filter_map(row)
        .collect())
}

struct Copy {
    folder: PathBuf,
    file: PathBuf,
}

impl Copy {
    fn of(database: &Path) -> std::io::Result<Self> {
        let name = database
            .file_name()
            .ok_or(std::io::ErrorKind::InvalidInput)?
            .to_string_lossy()
            .into_owned();
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let folder = std::env::temp_dir().join(format!(
            "gamedeck-copy-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&folder)?;
        let copy = Self {
            file: folder.join(&name),
            folder,
        };
        std::fs::copy(database, &copy.file)?;
        // Recent changes may still be waiting in the write-ahead log.
        let log = database.with_file_name(format!("{name}-wal"));
        if log.is_file() {
            std::fs::copy(log, copy.folder.join(format!("{name}-wal")))?;
        }
        Ok(copy)
    }
}

impl Drop for Copy {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

/// Builds a database for a test.
#[cfg(test)]
pub fn create(path: &Path, statements: &[&str]) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        let mut connection = SqliteConnectOptions::new()
            .filename(path)
            .create_if_missing(true)
            .connect()
            .await
            .unwrap();
        for statement in statements {
            sqlx::query(sqlx::AssertSqlSafe(statement.to_string()))
                .execute(&mut connection)
                .await
                .unwrap();
        }
        connection.close().await.unwrap();
    });
}
