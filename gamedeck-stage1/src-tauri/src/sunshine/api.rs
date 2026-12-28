//! Sunshine's own API, on this PC only.
//!
//! Sunshine makes its own certificate, which nobody vouches for. ARCFORGE
//! remembers the one it saw when the user signed in, and refuses to send the
//! password to anything that shows a different one.

use super::plan::Change;
use reqwest::{redirect, Client, Method, RequestBuilder, Response, StatusCode};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::time::Duration;

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ApiError {
    #[error("Sunshine isn't running. Start it and try again.")]
    NotRunning,
    #[error("Sunshine didn't accept that user name and password.")]
    WrongPassword,
    #[error("Sunshine has no user name and password yet. Open Sunshine's page, create them there, then come back.")]
    NotSetUp,
    #[error("Something is answering in Sunshine's place, or Sunshine was reinstalled. ARCFORGE didn't send your password. Sign in again to trust it.")]
    CertificateChanged,
    #[error("Sunshine doesn't allow this PC to change its settings. Check \"Origin Web UI Allowed\" in Sunshine's network settings.")]
    NotAllowed,
    #[error("Sunshine answered with something unexpected: {0}")]
    Unexpected(String),
}

pub struct Api {
    client: Client,
    base: String,
    username: String,
    password: String,
    /// Fingerprint of the certificate everything must come from.
    certificate: String,
}

impl Api {
    /// `trusted`: the certificate seen last time, or `None` when the user is
    /// signing in right now.
    pub async fn sign_in(
        port: u16,
        username: &str,
        password: &str,
        trusted: Option<&str>,
    ) -> Result<Self, ApiError> {
        let client = Client::builder()
            // Checked by hand below, before anything secret is sent.
            .tls_danger_accept_invalid_certs(true)
            .tls_info(true)
            .no_proxy()
            .redirect(redirect::Policy::none())
            .connect_timeout(Duration::from_secs(3))
            .timeout(Duration::from_secs(20))
            .build()
            .map_err(|err| ApiError::Unexpected(err.to_string()))?;
        let base = format!("https://localhost:{port}");

        // No password yet: this only asks who is there.
        let hello = client
            .get(format!("{base}/"))
            .send()
            .await
            .map_err(offline)?;
        let certificate = certificate_of(&hello)
            .ok_or_else(|| ApiError::Unexpected("no certificate".to_string()))?;
        if trusted.is_some_and(|trusted| trusted != certificate) {
            return Err(ApiError::CertificateChanged);
        }

        let api = Self {
            client,
            base,
            username: username.to_string(),
            password: password.to_string(),
            certificate,
        };
        api.apps().await?;
        Ok(api)
    }

    pub fn certificate(&self) -> &str {
        &self.certificate
    }

    fn request(&self, method: Method, path: &str) -> RequestBuilder {
        self.client
            .request(method, format!("{}{path}", self.base))
            .basic_auth(&self.username, Some(&self.password))
    }

    async fn send(&self, request: RequestBuilder) -> Result<Response, ApiError> {
        let response = request.send().await.map_err(offline)?;
        if certificate_of(&response).is_some_and(|seen| seen != self.certificate) {
            return Err(ApiError::CertificateChanged);
        }
        match response.status() {
            status if status.is_success() => Ok(response),
            StatusCode::UNAUTHORIZED => Err(ApiError::WrongPassword),
            StatusCode::FORBIDDEN => Err(ApiError::NotAllowed),
            // Sends browsers to its welcome page until a password exists.
            status if status.is_redirection() => Err(ApiError::NotSetUp),
            status => {
                let body = response.text().await.unwrap_or_default();
                let reason = serde_json::from_str::<Value>(&body)
                    .ok()
                    .and_then(|json| json.get("error")?.as_str().map(str::to_string))
                    .unwrap_or_else(|| status.to_string());
                Err(ApiError::Unexpected(reason))
            }
        }
    }

    /// The list as Sunshine has it now.
    pub async fn apps(&self) -> Result<Vec<Value>, ApiError> {
        let list: Value = self
            .send(self.request(Method::GET, "/api/apps"))
            .await?
            .json()
            .await
            .map_err(|err| ApiError::Unexpected(err.to_string()))?;
        list.get("apps")
            .and_then(Value::as_array)
            .cloned()
            .ok_or_else(|| ApiError::Unexpected("a list without games".to_string()))
    }

    /// Changes one entry. Positions shift afterwards, so ask for the list again
    /// before the next replacement or removal.
    pub async fn change(&self, change: &Change) -> Result<(), ApiError> {
        let request = |api: &Self| match change {
            Change::Add(entry) => api.saving(entry, -1),
            Change::Replace(index, entry) => api.saving(entry, *index as i64),
            Change::Remove(index) => api.request(Method::DELETE, &format!("/api/apps/{index}")),
        };
        match self.send(request(self)).await {
            // Some 2026 versions wanted this from every program, not only
            // from browsers.
            Err(ApiError::Unexpected(reason)) if reason.contains("CSRF") => {
                let token: Value = self
                    .send(self.request(Method::GET, "/api/csrf-token"))
                    .await?
                    .json()
                    .await
                    .map_err(|err| ApiError::Unexpected(err.to_string()))?;
                let token = token
                    .get("csrf_token")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                self.send(request(self).header("X-CSRF-Token", token))
                    .await
                    .map(|_| ())
            }
            other => other.map(|_| ()),
        }
    }

    fn saving(&self, entry: &Value, index: i64) -> RequestBuilder {
        let mut entry = entry.clone();
        entry["index"] = json!(index);
        self.request(Method::POST, "/api/apps").json(&entry)
    }

    /// Sunshine goes away before it can answer.
    pub async fn restart(&self) -> Result<(), ApiError> {
        match self.send(self.request(Method::POST, "/api/restart")).await {
            Ok(_) | Err(ApiError::NotRunning) => Ok(()),
            Err(err) => Err(err),
        }
    }
}

fn offline(err: reqwest::Error) -> ApiError {
    if err.is_connect() || err.is_timeout() || err.is_request() {
        ApiError::NotRunning
    } else {
        ApiError::Unexpected(err.to_string())
    }
}

fn certificate_of(response: &Response) -> Option<String> {
    let certificate = response
        .extensions()
        .get::<reqwest::tls::TlsInfo>()?
        .peer_certificate()?;
    Some(
        Sha256::digest(certificate)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect(),
    )
}

/// Is somebody playing over Moonlight right now? Sunshine tells anyone who
/// asks, without a password.
pub async fn is_streaming(port: u16) -> bool {
    let Ok(client) = Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(2))
        .build()
    else {
        return false;
    };
    let Ok(response) = client
        .get(format!("http://127.0.0.1:{port}/serverinfo"))
        .send()
        .await
    else {
        return false;
    };
    let text = response.text().await.unwrap_or_default();
    text.contains("_SERVER_BUSY</state>")
}
