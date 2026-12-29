use crate::account::AccountError;
use crate::launcher::LaunchError;
use crate::sunshine::{api::ApiError, file::FileError};
use serde::ser::SerializeStruct;
use serde::{Serialize, Serializer};

/// Every command returns this on failure. `User` carries a message written for a
/// human; the rest are wrapped sources that get a friendly prefix. The frontend
/// renders `message` directly, so no variant here should ever contain a stack
/// trace or a raw debug dump.
#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error("The library database could not be read or written: {0}")]
    Db(#[from] sqlx::Error),

    #[error("The library database could not be upgraded: {0}")]
    Migrate(#[from] sqlx::migrate::MigrateError),

    #[error("{0}")]
    Io(#[from] std::io::Error),

    #[error("{0}")]
    Json(#[from] serde_json::Error),

    #[error("{0}")]
    Tauri(#[from] tauri::Error),

    /// An actionable message for the user.
    #[error("{0}")]
    User(String),

    /// The executable a game points at is gone (uninstalled, drive unplugged).
    #[error("{title} can't start: the file {path} no longer exists. The game may have been uninstalled or moved.")]
    MissingExe { title: String, path: String },

    #[error(transparent)]
    Launch(#[from] LaunchError),

    #[error(transparent)]
    SunshineApi(#[from] ApiError),

    #[error(transparent)]
    SunshineFile(#[from] FileError),

    #[error(transparent)]
    Account(#[from] AccountError),

    /// A launcher's game that is not on this PC any more.
    #[error(
        "{title} isn't installed. Install it again in {launcher} and it will be ready here too."
    )]
    NotInstalled { title: String, launcher: String },

    #[error("Steam isn't on this PC yet. Install it first, then try again.")]
    NoSteam,

    /// The user switched the online part off, so no store is asked anything.
    #[error("Discover is switched off. Turn it on in Settings to see what the stores have.")]
    DiscoverOff,

    #[error("No game with id {0} is in the library.")]
    UnknownGame(i64),

    #[error("{title} is already running.")]
    AlreadyRunning { title: String },
}

impl AppError {
    pub fn user(msg: impl Into<String>) -> Self {
        AppError::User(msg.into())
    }

    /// Stable discriminator so the UI can special-case a few of these
    /// (e.g. offer "locate executable" when the exe is missing).
    pub fn kind(&self) -> &'static str {
        match self {
            AppError::Db(_) | AppError::Migrate(_) => "database",
            AppError::Io(_) => "io",
            AppError::Json(_) => "json",
            AppError::Tauri(_) => "tauri",
            AppError::User(_) => "user",
            AppError::MissingExe { .. } => "missing_exe",
            AppError::Launch(LaunchError::Missing(_)) => "missing_exe",
            AppError::Launch(LaunchError::AccessDenied(_)) => "permission_denied",
            AppError::Launch(_) => "launch",
            AppError::SunshineApi(_) | AppError::SunshineFile(_) => "sunshine",
            AppError::Account(AccountError::Cancelled) => "sign_in_cancelled",
            AppError::Account(err) if err.is_signed_out() => "signed_out",
            AppError::Account(_) => "account",
            AppError::NotInstalled { .. } => "not_installed",
            AppError::NoSteam => "no_steam",
            AppError::DiscoverOff => "discover_off",
            AppError::UnknownGame(_) => "unknown_game",
            AppError::AlreadyRunning { .. } => "already_running",
        }
    }
}

impl Serialize for AppError {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut state = serializer.serialize_struct("AppError", 2)?;
        state.serialize_field("kind", self.kind())?;
        state.serialize_field("message", &self.to_string())?;
        state.end()
    }
}

pub type AppResult<T> = Result<T, AppError>;
