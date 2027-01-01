//! The person's Radium account: signing in with Google, staying signed in,
//! and the profile. Nothing in the library needs any of this.
//!
//! What lets Radium sign in again is kept by Windows Credential Manager. The
//! short-lived token used for everything else only exists in memory, and
//! neither is ever sent to the window.

mod callback;
mod cloud;
mod friends;
mod line;

use crate::art;
use crate::secrets::{Drawer, SignIn};
use base64::prelude::{Engine, BASE64_URL_SAFE_NO_PAD};
use callback::{Callback, Outcome};
use cloud::{Cloud, CloudError, ProfileRow, Tokens};
pub use friends::{Friends, Person};
pub use line::News;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::{Arc, PoisonError};
use std::time::{Duration, Instant};
use tokio::sync::{Mutex, Notify};

/// The server forgets a sign-in that takes longer than this.
const TIME_TO_SIGN_IN: Duration = Duration::from_secs(5 * 60);
/// Renewed this long before it would run out.
const EARLY: Duration = Duration::from_secs(90);
const AVATAR_SIZE: u32 = 384;

pub struct Account {
    line: line::Line,
    cloud: Cloud,
    drawer: Drawer,
    /// The profile as last seen, so it shows without the internet too.
    remembered: PathBuf,
    /// Held while renewing: a refresh token only works once.
    session: Mutex<Option<Session>>,
    signing_in: std::sync::Mutex<Option<SigningIn>>,
}

#[derive(Clone)]
struct Session {
    user: cloud::User,
    access_token: String,
    good_until: Instant,
}

#[derive(Clone)]
struct SigningIn {
    page: String,
    stop: Arc<Notify>,
}

/// What the window knows about the account.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub signed_in: bool,
    /// Signed in, but the server can't be reached to check.
    pub offline: bool,
    /// There was a sign-in, and the server ended it.
    pub ended: bool,
    pub email: Option<String>,
    /// Google's name for them, to start the profile with.
    pub suggested_name: Option<String>,
    pub has_google_picture: bool,
    pub profile: Option<Profile>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Profile {
    pub username: String,
    pub display_name: String,
    pub picture: Option<String>,
    pub since: String,
}

#[derive(Debug, thiserror::Error)]
pub enum AccountError {
    #[error("Sign-in cancelled.")]
    Cancelled,
    #[error("That took too long, so the sign-in was stopped. Try again.")]
    TooLong,
    #[error("Sign in first.")]
    SignedOut,
    #[error("{0}")]
    Other(String),
    #[error(transparent)]
    Cloud(#[from] CloudError),
}

impl AccountError {
    pub fn is_signed_out(&self) -> bool {
        matches!(self, Self::SignedOut | Self::Cloud(CloudError::Ended))
    }
}

type Answer<T> = Result<T, AccountError>;

fn other(text: impl Into<String>) -> AccountError {
    AccountError::Other(text.into())
}

impl Account {
    pub fn new(app_data: &Path) -> Self {
        Self::with(app_data, Cloud::new(), Drawer::ACCOUNT)
    }

    fn with(app_data: &Path, cloud: Cloud, drawer: Drawer) -> Self {
        Self {
            line: line::Line::default(),
            cloud,
            drawer,
            remembered: app_data.join("profile.json"),
            session: Mutex::new(None),
            signing_in: std::sync::Mutex::new(None),
        }
    }

    // --------------------------------------------------------- signing in

    /// Opens Google in the browser and waits for the person to come back.
    /// `open` is how a web page is opened on this PC.
    pub async fn sign_in<Opened>(&self, open: impl FnOnce(String) -> Opened) -> Answer<Status>
    where
        Opened: Future<Output = Result<(), String>>,
    {
        let secret = random()?;
        let verifier = format!("{}{}", random()?, random()?);
        let challenge = BASE64_URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
        let callback = Callback::open(&secret)
            .await
            .map_err(|err| other(format!("Radium couldn't get ready for the browser: {err}")))?;
        let signing_in = SigningIn {
            page: self.cloud.google_page(&callback.address, &challenge),
            stop: Arc::default(),
        };
        // A second try replaces the first.
        self.cancel();
        *self.signing_in() = Some(signing_in.clone());
        let _over = Over(self, signing_in.stop.clone());

        open(signing_in.page).await.map_err(other)?;

        let visit = tokio::select! {
            visit = callback.wait() => visit.map_err(|err| other(err.to_string()))?,
            () = signing_in.stop.notified() => return Err(AccountError::Cancelled),
            () = tokio::time::sleep(TIME_TO_SIGN_IN) => return Err(AccountError::TooLong),
        };
        let result = match &visit.outcome {
            Outcome::Code(code) => self.finish(code, &verifier).await,
            Outcome::Refused => Err(AccountError::Cancelled),
            Outcome::Failed(why) => {
                eprintln!("sign-in refused by the server: {why}");
                Err(other(if why.starts_with("Unable to exchange") {
                    "Google and Radium's server don't agree at the moment. Try again later."
                        .to_string()
                } else if why.to_lowercase().contains("banned") {
                    "This account is banned.".to_string()
                } else {
                    "Google sign-in didn't work this time. Try again.".to_string()
                }))
            }
        };
        match &result {
            Ok(_) => {
                visit
                    .reply("You're in.", "Go back to Radium. You can close this tab.")
                    .await;
            }
            Err(AccountError::Cancelled) => {
                visit
                    .reply("Not signed in.", "You can close this tab.")
                    .await;
            }
            Err(_) => {
                visit
                    .reply(
                        "That didn't work.",
                        "Go back to Radium to see what happened.",
                    )
                    .await;
            }
        }
        result
    }

    async fn finish(&self, code: &str, verifier: &str) -> Answer<Status> {
        let tokens = self
            .cloud
            .trade_code(code, verifier)
            .await
            .map_err(|err| match err {
                CloudError::Ended | CloudError::Stale => {
                    other("That sign-in had already run out. Try again.")
                }
                err => err.into(),
            })?;
        let session = {
            let mut session = self.session.lock().await;
            self.keep(&mut session, tokens)?
        };
        self.look(session).await
    }

    pub fn cancel(&self) {
        if let Some(signing_in) = self.signing_in().take() {
            signing_in.stop.notify_one();
        }
    }

    /// The page the person should be on, for when they closed it.
    pub fn page(&self) -> Option<String> {
        self.signing_in().as_ref().map(|one| one.page.clone())
    }

    fn signing_in(&self) -> std::sync::MutexGuard<'_, Option<SigningIn>> {
        self.signing_in
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    // ---------------------------------------------------- staying signed in

    /// Saves what is needed to sign in again before anything else: the old
    /// token stopped working the moment these were made.
    fn keep(&self, session: &mut Option<Session>, tokens: Tokens) -> Answer<Session> {
        let new = Session {
            user: tokens.user,
            access_token: tokens.access_token,
            good_until: Instant::now() + Duration::from_secs(tokens.expires_in),
        };
        *session = Some(new.clone());
        self.drawer
            .save(&SignIn {
                username: new.user.id.clone(),
                password: tokens.refresh_token,
            })
            .map_err(|err| {
                other(format!(
                    "Windows Credential Manager didn't save your sign-in, so you'll have to sign \
                     in again next time: {err}"
                ))
            })?;
        Ok(new)
    }

    async fn session(&self) -> Answer<Session> {
        self.session_unless(None).await
    }

    /// `worn_out` is a token the server just refused.
    async fn session_unless(&self, worn_out: Option<&str>) -> Answer<Session> {
        let mut session = self.session.lock().await;
        if let Some(now) = session.as_ref() {
            if now.good_until > Instant::now() + EARLY && worn_out != Some(&now.access_token) {
                return Ok(now.clone());
            }
        }
        let saved = self.drawer.load().ok_or(AccountError::SignedOut)?;
        match self.cloud.renew(&saved.password).await {
            Ok(tokens) => self.keep(&mut session, tokens),
            Err(CloudError::Ended) => {
                *session = None;
                self.forget();
                Err(CloudError::Ended.into())
            }
            Err(err) => Err(err.into()),
        }
    }

    /// Asks the server something as this person, once more with a new token if
    /// the first one was too old.
    async fn ask<T, Reply>(&self, question: impl Fn(Session) -> Reply) -> Answer<T>
    where
        Reply: Future<Output = Result<T, CloudError>>,
    {
        let session = self.session().await?;
        match question(session.clone()).await {
            Err(CloudError::Stale) => {
                let session = self.session_unless(Some(&session.access_token)).await?;
                Ok(question(session).await?)
            }
            Err(CloudError::Ended) => {
                *self.session.lock().await = None;
                self.forget();
                Err(CloudError::Ended.into())
            }
            answer => Ok(answer?),
        }
    }

    fn forget(&self) {
        self.drawer.forget();
        let _ = std::fs::remove_file(&self.remembered);
    }

    pub async fn status(&self) -> Answer<Status> {
        match self.session().await {
            Ok(session) => self.look(session).await,
            Err(AccountError::SignedOut) => Ok(Status::default()),
            Err(AccountError::Cloud(CloudError::Ended)) => Ok(Status {
                ended: true,
                ..Status::default()
            }),
            // Without the internet people stay signed in.
            Err(AccountError::Cloud(_)) => Ok(self.remembered_status()),
            Err(err) => Err(err),
        }
    }

    async fn look(&self, session: Session) -> Answer<Status> {
        let found = self
            .ask(|session| async move {
                self.cloud
                    .profile(&session.access_token, &session.user.id)
                    .await
            })
            .await;
        match found {
            Ok(row) => {
                self.remember(row.as_ref());
                Ok(self.describe(&session.user, row))
            }
            Err(AccountError::Cloud(CloudError::Ended)) => Ok(Status {
                ended: true,
                ..Status::default()
            }),
            Err(AccountError::Cloud(_)) => Ok(Status {
                email: session.user.email,
                ..self.remembered_status()
            }),
            Err(err) => Err(err),
        }
    }

    fn describe(&self, user: &cloud::User, row: Option<ProfileRow>) -> Status {
        Status {
            signed_in: true,
            email: user.email.clone(),
            suggested_name: user.name(),
            has_google_picture: user.picture().is_some(),
            profile: row.map(|row| self.show(row)),
            ..Status::default()
        }
    }

    fn show(&self, row: ProfileRow) -> Profile {
        Profile {
            username: row.username,
            display_name: row.display_name,
            picture: row.avatar_path.map(|path| self.cloud.avatar_url(&path)),
            since: row.created_at,
        }
    }

    fn remember(&self, row: Option<&ProfileRow>) {
        let done = match row {
            Some(row) => serde_json::to_vec(row)
                .map_err(std::io::Error::other)
                .and_then(|bytes| art::write_whole(&self.remembered, &bytes)),
            None => return,
        };
        if let Err(err) = done {
            eprintln!("could not remember the profile: {err}");
        }
    }

    fn remembered_status(&self) -> Status {
        let row = std::fs::read(&self.remembered)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<ProfileRow>(&bytes).ok())
            // Not somebody else's, from before.
            .filter(|row| {
                self.drawer
                    .load()
                    .is_some_and(|saved| saved.username == row.id)
            });
        Status {
            signed_in: true,
            offline: true,
            profile: row.map(|row| self.show(row)),
            ..Status::default()
        }
    }

    /// Somebody else, or nobody, is signed in now.
    pub fn changed_hands(&self) {
        self.line.start_over();
    }

    /// Signing out on this PC always works, even without the internet.
    pub async fn sign_out(&self, everywhere: bool) -> Answer<Status> {
        let ended = self
            .ask(async |session| self.cloud.sign_out(&session.access_token, everywhere).await)
            .await;
        if everywhere {
            // This one is a promise about other PCs, so it has to be true.
            match ended {
                Ok(()) | Err(AccountError::Cloud(CloudError::Ended)) => {}
                Err(err) => return Err(err),
            }
        }
        *self.session.lock().await = None;
        self.forget();
        Ok(Status::default())
    }

    // ------------------------------------------------------------ profile

    pub async fn create_profile(
        &self,
        username: &str,
        display_name: &str,
        old_enough: bool,
    ) -> Answer<Status> {
        self.ask(|session| async move {
            self.cloud
                .create_profile(&session.access_token, username, display_name, old_enough)
                .await
        })
        .await?;
        self.status().await
    }

    pub async fn rename(&self, display_name: &str) -> Answer<Status> {
        let name = display_name.trim();
        if name.is_empty() || name.chars().count() > 32 {
            return Err(other("Use 1 to 32 characters for your name."));
        }
        self.change(serde_json::json!({ "display_name": name }))
            .await
    }

    async fn change(&self, change: serde_json::Value) -> Answer<Status> {
        let row = self
            .ask(|session| {
                let change = change.clone();
                async move {
                    self.cloud
                        .change_profile(&session.access_token, &session.user.id, change)
                        .await
                }
            })
            .await?;
        self.remember(Some(&row));
        let user = self.session().await?.user;
        Ok(self.describe(&user, Some(row)))
    }

    /// A picture from this PC.
    pub async fn set_picture(&self, file: PathBuf) -> Answer<Status> {
        let bytes = tokio::task::spawn_blocking(move || art::read_file(&file))
            .await
            .map_err(|_| other("That picture could not be read."))?
            .map_err(other)?;
        self.upload(bytes).await
    }

    pub async fn use_google_picture(&self) -> Answer<Status> {
        let url = self
            .session()
            .await?
            .user
            .picture()
            .ok_or_else(|| other("Your Google account has no picture."))?;
        let bytes = self.cloud.google_picture(&larger(&url)).await?;
        self.upload(bytes).await
    }

    async fn upload(&self, bytes: Vec<u8>) -> Answer<Status> {
        // Saved again as a small square, which also drops the place and time
        // photos carry inside.
        let jpeg = tokio::task::spawn_blocking(move || art::square(&bytes, AVATAR_SIZE))
            .await
            .map_err(|_| other("That picture could not be read."))?
            .map_err(other)?;
        let name = random()?;
        let (before, path) = self
            .ask(|session| {
                let (name, jpeg) = (&name, jpeg.clone());
                async move {
                    let id = &session.user.id;
                    let before = self.cloud.profile(&session.access_token, id).await?;
                    let path = format!("{id}/{name}.jpg");
                    self.cloud
                        .put_avatar(&session.access_token, &path, jpeg)
                        .await?;
                    Ok((before.and_then(|row| row.avatar_path), path))
                }
            })
            .await?;
        let status = self
            .change(serde_json::json!({ "avatar_path": path }))
            .await;
        // Whichever picture is not used now shouldn't stay on the server.
        self.throw_away(if status.is_ok() { before } else { Some(path) })
            .await;
        status
    }

    pub async fn remove_picture(&self) -> Answer<Status> {
        let before = self
            .ask(|session| async move {
                self.cloud
                    .profile(&session.access_token, &session.user.id)
                    .await
            })
            .await?
            .and_then(|row| row.avatar_path);
        let status = self
            .change(serde_json::json!({ "avatar_path": null }))
            .await?;
        self.throw_away(before).await;
        Ok(status)
    }

    async fn throw_away(&self, path: Option<String>) {
        let Some(path) = path else { return };
        let done = self
            .ask(|session| {
                let path = &path;
                async move { self.cloud.remove_avatar(&session.access_token, path).await }
            })
            .await;
        if let Err(err) = done {
            eprintln!("an old profile picture stayed on the server: {err}");
        }
    }
}

/// Forgets a sign-in when it is over, unless a newer one took its place.
struct Over<'a>(&'a Account, Arc<Notify>);

impl Drop for Over<'_> {
    fn drop(&mut self) {
        let mut now = self.0.signing_in();
        if now
            .as_ref()
            .is_some_and(|one| Arc::ptr_eq(&one.stop, &self.1))
        {
            *now = None;
        }
    }
}

/// 128 bits nobody can guess, as text.
fn random() -> Answer<String> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|_| other("Windows gave no random numbers. Try again."))?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

/// Google's pictures end in the size they come in, 96 pixels unless asked.
fn larger(url: &str) -> String {
    match url.rsplit_once("=s") {
        Some((start, size)) if size.starts_with(|c: char| c.is_ascii_digit()) => {
            format!("{start}=s{AVATAR_SIZE}-c")
        }
        _ => url.to_string(),
    }
}

#[cfg(test)]
mod tests;
