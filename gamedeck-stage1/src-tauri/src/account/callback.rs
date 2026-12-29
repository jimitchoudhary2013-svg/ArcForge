//! The address on this PC that the browser comes back to after Google. It only
//! exists while somebody is signing in, and only this PC can reach it.

use std::net::{Ipv4Addr, Ipv6Addr};
use std::time::Duration;
use tauri::Url;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;

const LARGEST_QUESTION: usize = 16 * 1024;
const PATIENCE: Duration = Duration::from_secs(10);

pub struct Callback {
    /// Where the server should send the browser.
    pub address: String,
    path: String,
    listeners: Vec<TcpListener>,
}

/// What the browser brought back, and the browser itself, still waiting to be
/// told how it went.
pub struct Visit {
    pub outcome: Outcome,
    browser: TcpStream,
}

#[derive(Debug, PartialEq)]
pub enum Outcome {
    Code(String),
    /// The person said no on Google's page.
    Refused,
    Failed(String),
}

impl Callback {
    /// `secret` makes the address impossible to guess, so another website
    /// can't end a sign-in by calling it.
    pub async fn open(secret: &str) -> std::io::Result<Self> {
        let first = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
        let port = first.local_addr()?.port();
        let mut listeners = vec![first];
        // Windows may understand "localhost" as either of the two.
        if let Ok(second) = TcpListener::bind((Ipv6Addr::LOCALHOST, port)).await {
            listeners.push(second);
        }
        Ok(Self {
            address: format!("http://localhost:{port}/{secret}"),
            path: format!("/{secret}"),
            listeners,
        })
    }

    /// Waits for the browser. Whoever calls this decides how long.
    pub async fn wait(self) -> std::io::Result<Visit> {
        let (found, mut visits) = mpsc::channel(1);
        let mut doors = tokio::task::JoinSet::new();
        for listener in self.listeners {
            let (found, path) = (found.clone(), self.path.clone());
            doors.spawn(async move {
                // Browsers open connections they never use, so one that says
                // nothing must not keep the real one waiting.
                let mut talks = tokio::task::JoinSet::new();
                loop {
                    let Ok((browser, _)) = listener.accept().await else {
                        break;
                    };
                    let (found, path) = (found.clone(), path.clone());
                    talks.spawn(async move {
                        let talk = tokio::time::timeout(PATIENCE, answer(browser, &path));
                        if let Ok(Some(visit)) = talk.await {
                            let _ = found.send(visit).await;
                        }
                    });
                }
            });
        }
        drop(found);
        visits
            .recv()
            .await
            .ok_or_else(|| std::io::Error::other("nobody can reach this PC's own address"))
    }
}

async fn answer(mut browser: TcpStream, path: &str) -> Option<Visit> {
    let mut asked = Vec::new();
    let mut part = [0u8; 2048];
    while !asked.windows(4).any(|end| end == b"\r\n\r\n") {
        let count = browser.read(&mut part).await.ok()?;
        if count == 0 || asked.len() + count > LARGEST_QUESTION {
            return None;
        }
        asked.extend_from_slice(&part[..count]);
    }
    let asked = String::from_utf8_lossy(&asked);
    let mut words = asked.lines().next()?.split(' ');
    let (method, target) = (words.next()?, words.next()?);
    let outcome = (method == "GET")
        .then(|| understand(target, path))
        .flatten();
    match outcome {
        Some(outcome) => Some(Visit { outcome, browser }),
        None => {
            let _ = browser
                .write_all(
                    b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                )
                .await;
            None
        }
    }
}

fn understand(target: &str, path: &str) -> Option<Outcome> {
    let url = Url::parse("http://localhost").ok()?.join(target).ok()?;
    if url.path() != path {
        return None;
    }
    let value = |name: &str| {
        url.query_pairs()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.into_owned())
            .filter(|value| !value.is_empty())
    };
    if let Some(error) = value("error") {
        return Some(
            if error == "access_denied" && value("error_code").is_none() {
                Outcome::Refused
            } else {
                Outcome::Failed(value("error_description").unwrap_or(error))
            },
        );
    }
    value("code").map(Outcome::Code)
}

impl Visit {
    /// The last thing the browser shows. It also takes the used code out of the
    /// address bar and the history.
    pub async fn reply(mut self, title: &str, text: &str) {
        let page = include_str!("done.html")
            .replace("{title}", title)
            .replace("{text}", text);
        let head = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\n\
             Cache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nConnection: close\r\n\r\n",
            page.len()
        );
        let _ = self.browser.write_all(head.as_bytes()).await;
        let _ = self.browser.write_all(page.as_bytes()).await;
        let _ = self.browser.shutdown().await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_secret_address_counts() {
        assert_eq!(
            understand("/abc?code=1-2", "/abc"),
            Some(Outcome::Code("1-2".into()))
        );
        assert_eq!(understand("/other?code=1-2", "/abc"), None);
        assert_eq!(understand("/favicon.ico", "/abc"), None);
        assert_eq!(understand("/abc", "/abc"), None);
        assert_eq!(understand("/abc?code=", "/abc"), None);
    }

    #[test]
    fn saying_no_is_not_a_failure() {
        assert_eq!(
            understand("/abc?error=access_denied&error_description=No", "/abc"),
            Some(Outcome::Refused)
        );
        assert_eq!(
            understand("/abc?error=server_error&error_code=unexpected_failure&error_description=Unable+to+exchange", "/abc"),
            Some(Outcome::Failed("Unable to exchange".into()))
        );
        // The server itself refusing somebody is worth reading.
        assert_eq!(
            understand(
                "/abc?error=access_denied&error_code=user_banned&error_description=User+is+banned",
                "/abc"
            ),
            Some(Outcome::Failed("User is banned".into()))
        );
    }

    #[tokio::test]
    async fn a_silent_connection_does_not_hold_up_the_real_one() {
        let callback = Callback::open("abc").await.unwrap();
        let host = callback.address["http://".len()..]
            .split('/')
            .next()
            .unwrap()
            .to_string();
        let port: u16 = host.split(':').nth(1).unwrap().parse().unwrap();
        let waiting = tokio::spawn(callback.wait());
        let _silent = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        let mut wrong = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        wrong
            .write_all(b"GET /guess?code=evil HTTP/1.1\r\n\r\n")
            .await
            .unwrap();
        let mut text = String::new();
        wrong.read_to_string(&mut text).await.unwrap();
        assert!(text.starts_with("HTTP/1.1 404"));

        let mut right = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        right
            .write_all(b"GET /abc?code=good HTTP/1.1\r\n\r\n")
            .await
            .unwrap();
        let visit = waiting.await.unwrap().unwrap();
        assert_eq!(visit.outcome, Outcome::Code("good".into()));
        visit.reply("Done", "Go back").await;
        let mut text = String::new();
        right.read_to_string(&mut text).await.unwrap();
        assert!(text.contains("Go back") && text.contains("no-store"));
    }
}
