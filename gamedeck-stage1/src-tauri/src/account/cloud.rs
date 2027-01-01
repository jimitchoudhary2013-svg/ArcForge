//! Radium's own server: accounts and profiles. Every rule about who may see
//! or change what is enforced there, not here.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::time::Duration;

const ADDRESS: &str = "https://minposkrnmtuiagkffok.supabase.co";
/// Meant to be public: it says which project is asked, and allows nothing by
/// itself.
const KEY: &str = "sb_publishable_JkYk7FO2PtWqHoqRNSdL2A_fP1Vj2--";
const PROFILE: &str = "id,username,display_name,avatar_path,created_at";
const LARGEST_ANSWER: usize = 1024 * 1024;

pub struct Cloud {
    address: String,
    client: Option<reqwest::Client>,
}

#[derive(Debug, thiserror::Error, PartialEq)]
pub enum CloudError {
    #[error("Radium's server can't be reached. Check your internet connection and try again.")]
    Offline,
    /// This sign-in is over: ended elsewhere, expired, or the account is gone.
    #[error("Your sign-in has ended. Sign in again to go on.")]
    Ended,
    /// The access token ran out. A new one may work.
    #[error("Your sign-in needs a moment. Try again.")]
    Stale,
    /// The server's own words, written for people.
    #[error("{0}")]
    Said(String),
    #[error("Radium's server had a problem ({0}). Try again in a few minutes.")]
    Broken(u16),
}

type Answer<T> = Result<T, CloudError>;

#[derive(Debug, Deserialize)]
pub struct Tokens {
    pub access_token: String,
    pub refresh_token: String,
    pub expires_in: u64,
    pub user: User,
}

#[derive(Debug, Clone, Deserialize)]
pub struct User {
    pub id: String,
    pub email: Option<String>,
    #[serde(default)]
    pub user_metadata: Value,
}

impl User {
    fn said(&self, names: &[&str]) -> Option<String> {
        names
            .iter()
            .find_map(|name| self.user_metadata[*name].as_str())
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(str::to_string)
    }

    pub fn name(&self) -> Option<String> {
        self.said(&["full_name", "name"])
    }

    pub fn picture(&self) -> Option<String> {
        self.said(&["avatar_url", "picture"])
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProfileRow {
    pub id: String,
    pub username: String,
    pub display_name: String,
    pub avatar_path: Option<String>,
    pub created_at: String,
}

impl Cloud {
    pub fn new() -> Self {
        #[cfg(debug_assertions)]
        if let Ok(other) = std::env::var("RADIUM_SERVER") {
            return Self::at(&other);
        }
        Self::at(ADDRESS)
    }

    pub fn at(address: &str) -> Self {
        Self {
            address: address.to_string(),
            client: reqwest::Client::builder()
                // Only a stand-in on this PC, during tests, may be plain http.
                .https_only(!address.starts_with("http://127.0.0.1:"))
                .timeout(Duration::from_secs(20))
                .user_agent(concat!("Radium/", env!("CARGO_PKG_VERSION")))
                .build()
                .ok(),
        }
    }

    /// The page that takes the person to Google and then to `back_to`.
    pub fn google_page(&self, back_to: &str, challenge: &str) -> String {
        let mut url = tauri::Url::parse(&format!("{}/auth/v1/authorize", self.address))
            .expect("the server's address is a valid one");
        url.query_pairs_mut()
            .append_pair("provider", "google")
            .append_pair("redirect_to", back_to)
            .append_pair("code_challenge", challenge)
            .append_pair("code_challenge_method", "s256")
            // Always ask which account, so signing out and in can change it.
            .append_pair("prompt", "select_account");
        url.into()
    }

    pub async fn trade_code(&self, code: &str, verifier: &str) -> Answer<Tokens> {
        self.tokens(
            "pkce",
            json!({ "auth_code": code, "code_verifier": verifier }),
        )
        .await
    }

    pub async fn renew(&self, refresh_token: &str) -> Answer<Tokens> {
        match self
            .tokens("refresh_token", json!({ "refresh_token": refresh_token }))
            .await
        {
            // The server knows this token no more. Nothing else to be done.
            Err(CloudError::Said(_) | CloudError::Stale) => Err(CloudError::Ended),
            other => other,
        }
    }

    async fn tokens(&self, grant: &str, body: Value) -> Answer<Tokens> {
        let path = format!("/auth/v1/token?grant_type={grant}");
        let bytes = self
            .send(self.ask(reqwest::Method::POST, &path)?.json(&body))
            .await?;
        serde_json::from_slice(&bytes).map_err(|_| CloudError::Broken(200))
    }

    /// `everywhere` ends the sign-in on every PC, otherwise only this one.
    pub async fn sign_out(&self, token: &str, everywhere: bool) -> Answer<()> {
        let scope = if everywhere { "global" } else { "local" };
        let path = format!("/auth/v1/logout?scope={scope}");
        self.send(self.ask(reqwest::Method::POST, &path)?.bearer_auth(token))
            .await
            .map(drop)
    }

    pub async fn profile(&self, token: &str, user_id: &str) -> Answer<Option<ProfileRow>> {
        let path = format!("/rest/v1/profiles?select={PROFILE}&id=eq.{user_id}");
        let bytes = self
            .send(self.ask(reqwest::Method::GET, &path)?.bearer_auth(token))
            .await?;
        first(&bytes)
    }

    /// Where the open line starts. The key only says which project.
    pub fn line_address(&self) -> String {
        let address = self.address.replacen("http", "ws", 1);
        format!("{address}/realtime/v1/websocket?apikey={KEY}&vsn=1.0.0")
    }

    pub async fn read<T: serde::de::DeserializeOwned>(&self, token: &str, path: &str) -> Answer<T> {
        let bytes = self
            .send(self.ask(reqwest::Method::GET, path)?.bearer_auth(token))
            .await?;
        serde_json::from_slice(&bytes).map_err(|_| CloudError::Broken(200))
    }

    /// Asks one of the server's own functions and reads its answer.
    pub async fn call<T: serde::de::DeserializeOwned>(
        &self,
        token: &str,
        name: &str,
        with: Value,
    ) -> Answer<T> {
        let bytes = self.run(token, name, with).await?;
        serde_json::from_slice(&bytes).map_err(|_| CloudError::Broken(200))
    }

    pub async fn tell(&self, token: &str, name: &str, with: Value) -> Answer<()> {
        self.run(token, name, with).await.map(drop)
    }

    async fn run(&self, token: &str, name: &str, with: Value) -> Answer<Vec<u8>> {
        let path = format!("/rest/v1/rpc/{name}");
        self.send(
            self.ask(reqwest::Method::POST, &path)?
                .bearer_auth(token)
                .json(&with),
        )
        .await
    }

    pub async fn create_profile(
        &self,
        token: &str,
        username: &str,
        display_name: &str,
        old_enough: bool,
    ) -> Answer<()> {
        let request = self
            .ask(reqwest::Method::POST, "/rest/v1/rpc/create_profile")?
            .bearer_auth(token)
            .json(&json!({
                "username": username,
                "display_name": display_name,
                "old_enough": old_enough,
            }));
        self.send(request).await.map(drop)
    }

    pub async fn change_profile(
        &self,
        token: &str,
        user_id: &str,
        change: Value,
    ) -> Answer<ProfileRow> {
        let path = format!("/rest/v1/profiles?select={PROFILE}&id=eq.{user_id}");
        let request = self
            .ask(reqwest::Method::PATCH, &path)?
            .bearer_auth(token)
            .header("Prefer", "return=representation")
            .json(&change);
        first(&self.send(request).await?)?
            .ok_or_else(|| CloudError::Said("Your profile can't be changed right now.".into()))
    }

    pub async fn put_avatar(&self, token: &str, path: &str, jpeg: Vec<u8>) -> Answer<()> {
        let request = self
            .ask(
                reqwest::Method::POST,
                &format!("/storage/v1/object/avatars/{path}"),
            )?
            .bearer_auth(token)
            .header("Content-Type", "image/jpeg")
            // A new picture always gets a new name.
            .header("Cache-Control", "max-age=31536000")
            .body(jpeg);
        self.send(request).await.map(drop)
    }

    pub async fn remove_avatar(&self, token: &str, path: &str) -> Answer<()> {
        let path = format!("/storage/v1/object/avatars/{path}");
        self.send(self.ask(reqwest::Method::DELETE, &path)?.bearer_auth(token))
            .await
            .map(drop)
    }

    pub fn avatar_url(&self, path: &str) -> String {
        format!("{}/storage/v1/object/public/avatars/{path}", self.address)
    }

    /// The person's own picture at Google, only when they ask for it.
    pub async fn google_picture(&self, url: &str) -> Answer<Vec<u8>> {
        let wrong = || CloudError::Said("Google didn't give a picture for this account.".into());
        let parsed = tauri::Url::parse(url).map_err(|_| wrong())?;
        let known = parsed
            .host_str()
            .is_some_and(|host| host.ends_with(".googleusercontent.com"));
        if parsed.scheme() != "https" || !known {
            return Err(wrong());
        }
        let client = self.client.as_ref().ok_or(CloudError::Offline)?;
        self.send(client.get(parsed)).await
    }

    fn ask(&self, method: reqwest::Method, path: &str) -> Answer<reqwest::RequestBuilder> {
        let client = self.client.as_ref().ok_or(CloudError::Offline)?;
        Ok(client
            .request(method, format!("{}{path}", self.address))
            .header("apikey", KEY))
    }

    async fn send(&self, request: reqwest::RequestBuilder) -> Answer<Vec<u8>> {
        let mut response = request.send().await.map_err(|_| CloudError::Offline)?;
        let status = response.status();
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|_| CloudError::Offline)? {
            bytes.extend_from_slice(&chunk);
            if bytes.len() > LARGEST_ANSWER {
                return Err(CloudError::Broken(status.as_u16()));
            }
        }
        if status.is_success() {
            return Ok(bytes);
        }
        Err(understand(status.as_u16(), &bytes))
    }
}

fn first(bytes: &[u8]) -> Answer<Option<ProfileRow>> {
    let rows: Vec<ProfileRow> =
        serde_json::from_slice(bytes).map_err(|_| CloudError::Broken(200))?;
    Ok(rows.into_iter().next())
}

fn understand(status: u16, bytes: &[u8]) -> CloudError {
    let said: Value = serde_json::from_slice(bytes).unwrap_or_default();
    // The sign-in part says "error_code", the database "code".
    let code = said["error_code"]
        .as_str()
        .or(said["code"].as_str())
        .unwrap_or_default();
    match (status, code) {
        (429, _) => {
            return CloudError::Said(
                "That was a lot of tries in a row. Wait a minute, then try again.".into(),
            )
        }
        (500.., _) => return CloudError::Broken(status),
        (
            _,
            "session_not_found"
            | "session_expired"
            | "user_not_found"
            | "refresh_token_not_found"
            | "refresh_token_already_used",
        ) => return CloudError::Ended,
        (_, "flow_state_not_found" | "flow_state_expired" | "bad_code_verifier") => {
            return CloudError::Said("That sign-in had already run out. Try again.".into())
        }
        (_, "user_banned") => return CloudError::Said("This account is banned.".into()),
        // Raised by our own functions, in words meant for people.
        (_, "P0001" | "42501" | "28000") => {
            if let Some(words) = said["message"].as_str() {
                // Postgres' own refusals are not meant for people.
                if !words.starts_with("permission denied") && !words.contains("row-level") {
                    return CloudError::Said(words.to_string());
                }
            }
        }
        (401, _) => return CloudError::Stale,
        _ => {}
    }
    // The picture server reports an old token as 400 with 403 inside.
    if said["statusCode"].as_str() == Some("403") && said.to_string().contains("exp") {
        return CloudError::Stale;
    }
    CloudError::Said(format!("Radium's server said no ({status}). Try again."))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_server_is_understood() {
        let said = |status, text: &str| understand(status, text.as_bytes());
        assert_eq!(
            said(
                400,
                r#"{"code":"P0001","message":"That username is taken."}"#
            ),
            CloudError::Said("That username is taken.".into())
        );
        assert_eq!(
            said(
                400,
                r#"{"code":400,"error_code":"refresh_token_not_found","msg":"x"}"#
            ),
            CloudError::Ended
        );
        assert_eq!(said(401, r#"{"code":"PGRST301"}"#), CloudError::Stale);
        assert_eq!(said(503, "<html>"), CloudError::Broken(503));
        // Nothing technical reaches the window.
        let shown = said(
            403,
            r#"{"code":"42501","message":"permission denied for table x"}"#,
        );
        assert!(!shown.to_string().contains("table"));
    }

    #[tokio::test]
    async fn google_pictures_only_come_from_google() {
        let cloud = Cloud::at("http://127.0.0.1:1");
        for url in [
            "http://lh3.googleusercontent.com/a",
            "https://googleusercontent.com.evil.test/a",
            "https://evil.test/a?x=.googleusercontent.com",
            "file:///C:/secret.jpg",
        ] {
            assert!(
                matches!(cloud.google_picture(url).await, Err(CloudError::Said(_))),
                "{url}"
            );
        }
    }
}
