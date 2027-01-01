//! The open line to the server: who is online, and the notes two PCs pass each
//! other to set up a call. The voices themselves never come through here; they
//! go straight from one PC to the other.
//!
//! Every friend has one private channel, which the server only lets the two of
//! them join. It is Supabase Realtime, which speaks Phoenix' protocol.

use super::friends::Friends;
use super::{other, Account, AccountError, Answer, CloudError};
use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use tokio::sync::{mpsc, Notify};
use tokio::time::{interval, sleep, timeout, Instant, MissedTickBehavior};
use tokio_tungstenite::tungstenite::Message;

const HEARTBEAT: Duration = Duration::from_secs(25);
/// The server takes this many channels on one connection, and one is our own.
const MOST_FRIENDS: usize = 95;
/// A call's largest note is a few kilobytes.
const LARGEST_NOTE: usize = 48 * 1024;

/// What the window should hear about.
#[derive(Debug, Clone, PartialEq)]
pub enum News {
    /// Friends, requests, who is online, or the connection changed.
    Friends,
    Call {
        friend: String,
        /// Sent by this same person, from another PC.
        mine: bool,
        note: Value,
    },
}

#[derive(Default)]
pub struct Line {
    inside: Mutex<Inside>,
    /// Signed in or out: start over.
    changed: Notify,
}

#[derive(Default)]
struct Inside {
    connected: bool,
    /// Which channel belongs to which friend.
    chats: HashMap<String, String>,
    /// For each channel, the friend's PCs that are there.
    present: HashMap<String, HashSet<String>>,
    out: Option<mpsc::UnboundedSender<(String, Value)>>,
}

impl Line {
    fn inside(&self) -> MutexGuard<'_, Inside> {
        self.inside.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn is_connected(&self) -> bool {
        self.inside().connected
    }

    pub fn is_online(&self, friend: &str) -> bool {
        let inside = self.inside();
        inside.chats.iter().any(|(chat, who)| {
            who == friend && inside.present.get(chat).is_some_and(|pcs| !pcs.is_empty())
        })
    }

    pub fn start_over(&self) {
        self.changed.notify_one();
    }
}

fn topic(chat: &str) -> String {
    format!("realtime:chat:{chat}")
}

fn chat_of(topic: &str) -> Option<&str> {
    topic.strip_prefix("realtime:chat:")
}

/// The friend's PCs in one list of who is there. Only two people can be.
fn theirs(list: &Value, me: &str) -> HashSet<String> {
    list.as_object()
        .into_iter()
        .flatten()
        .filter(|(who, _)| *who != me)
        .flat_map(|(_, one)| one["metas"].as_array().into_iter().flatten())
        .filter_map(|meta| meta["phx_ref"].as_str().map(str::to_string))
        .collect()
}

impl Account {
    /// Passes a note about a call to a friend.
    pub fn pass_note(&self, friend: &str, note: Value) -> Answer<()> {
        if note.to_string().len() > LARGEST_NOTE {
            return Err(other("That was too much to send."));
        }
        let inside = self.line.inside();
        let chat = inside
            .chats
            .iter()
            .find(|(_, who)| *who == friend)
            .map(|(chat, _)| chat.clone());
        match (chat, &inside.out) {
            (Some(chat), Some(out)) if inside.connected => out
                .send((chat, note))
                .map_err(|_| CloudError::Offline.into()),
            (None, Some(_)) if inside.connected => Err(other("You can only call friends.")),
            _ => Err(CloudError::Offline.into()),
        }
    }

    /// Keeps the line open for as long as Radium runs and somebody is signed
    /// in.
    pub async fn keep_line(&self, tell: impl Fn(News)) {
        const WAITS: [u64; 5] = [2, 5, 15, 30, 60];
        let mut failures = 0;
        loop {
            let since = Instant::now();
            let ended = tokio::select! {
                ended = self.hold_line(&tell) => ended,
                () = self.line.changed.notified() => Ok(()),
            };
            let was_connected = {
                let mut inside = self.line.inside();
                let was = inside.connected;
                *inside = Inside::default();
                was
            };
            if was_connected {
                tell(News::Friends);
            }
            if since.elapsed() > Duration::from_secs(60) {
                failures = 0;
            }
            let wait = match ended {
                Ok(()) => continue,
                // Nobody is signed in, or there is no profile yet. Signing in
                // wakes this up; the time is only for anything unforeseen.
                Err(AccountError::SignedOut)
                | Err(AccountError::Cloud(CloudError::Ended | CloudError::Said(_))) => 300,
                Err(err) => {
                    eprintln!("the line to the server was lost: {err}");
                    WAITS[failures.min(WAITS.len() - 1)]
                }
            };
            failures += 1;
            tokio::select! {
                () = sleep(Duration::from_secs(wait)) => {}
                () = self.line.changed.notified() => failures = 0,
            }
        }
    }

    async fn hold_line(&self, tell: &impl Fn(News)) -> Answer<()> {
        let mut session = self.session().await?;
        let me = session.user.id.clone();
        let friends = self.friends().await?;
        let (socket, _) = timeout(
            Duration::from_secs(20),
            tokio_tungstenite::connect_async(self.cloud.line_address()),
        )
        .await
        .map_err(|_| CloudError::Offline)?
        .map_err(|err| {
            eprintln!("could not open the line: {err}");
            CloudError::Offline
        })?;
        let (mut to, mut from) = socket.split();
        let (out, mut outgoing) = mpsc::unbounded_channel();
        let mut count = 0u64;
        let mut number = || {
            count += 1;
            count.to_string()
        };

        // Our own channel is where the server says that something changed.
        let own = format!("realtime:user:{me}");
        let mut joined: HashMap<String, String> = HashMap::new();
        let mut wanted = vec![own.clone()];
        wanted.extend(self.note_chats(&friends));
        {
            let mut inside = self.line.inside();
            inside.out = Some(out);
        }
        let mut beat = interval(HEARTBEAT);
        beat.set_missed_tick_behavior(MissedTickBehavior::Delay);
        let mut answered = true;

        loop {
            // Join what is new, and leave what is over.
            for topic in &wanted {
                if joined.contains_key(topic) {
                    continue;
                }
                let join = number();
                let note = json!({
                    "topic": topic, "event": "phx_join", "ref": join, "join_ref": join,
                    "payload": {
                        "access_token": session.access_token,
                        "config": {
                            "private": true,
                            "broadcast": { "ack": false, "self": false },
                            "presence": { "key": me, "enabled": *topic != own },
                            "postgres_changes": [],
                        },
                    },
                });
                send(&mut to, &note).await?;
                joined.insert(topic.clone(), join);
            }
            let over: Vec<String> = joined
                .keys()
                .filter(|topic| !wanted.contains(topic))
                .cloned()
                .collect();
            for topic in over {
                joined.remove(&topic);
                let note =
                    json!({ "topic": topic, "event": "phx_leave", "ref": number(), "payload": {} });
                send(&mut to, &note).await?;
            }

            tokio::select! {
                _ = beat.tick() => {
                    if !answered {
                        return Err(CloudError::Offline.into());
                    }
                    answered = false;
                    let note = json!({ "topic": "phoenix", "event": "heartbeat", "ref": "beat", "payload": {} });
                    send(&mut to, &note).await?;
                    // A new token before the old one runs out, or the server
                    // ends every channel.
                    let now = self.session().await?;
                    if now.access_token != session.access_token {
                        session = now;
                        for (topic, join) in &joined {
                            let note = json!({
                                "topic": topic, "event": "access_token", "ref": number(), "join_ref": join,
                                "payload": { "access_token": session.access_token },
                            });
                            send(&mut to, &note).await?;
                        }
                    }
                }
                Some((chat, mut note)) = outgoing.recv() => {
                    let topic = topic(&chat);
                    note["from"] = json!(me);
                    let note = json!({
                        "topic": topic, "event": "broadcast", "ref": number(), "join_ref": joined.get(&topic),
                        "payload": { "type": "broadcast", "event": "call", "payload": note },
                    });
                    send(&mut to, &note).await?;
                }
                heard = from.next() => {
                    let text = match heard {
                        Some(Ok(Message::Text(text))) => text,
                        Some(Ok(Message::Close(_)) | Err(_)) | None => return Err(CloudError::Offline.into()),
                        Some(Ok(_)) => continue,
                    };
                    let Ok(said) = serde_json::from_str::<Value>(&text) else { continue };
                    let topic = said["topic"].as_str().unwrap_or_default().to_string();
                    let payload = &said["payload"];
                    match said["event"].as_str().unwrap_or_default() {
                        "phx_reply" if topic == "phoenix" => answered = true,
                        "phx_reply" if joined.get(&topic).is_some_and(|join| said["ref"] == **join) => {
                            if payload["status"] != "ok" {
                                eprintln!("the server closed {topic}: {}", payload["response"]);
                                if topic == own {
                                    return Err(CloudError::Offline.into());
                                }
                                continue;
                            }
                            if topic == own {
                                self.line.inside().connected = true;
                                tell(News::Friends);
                            } else {
                                let note = json!({
                                    "topic": topic, "event": "presence", "ref": number(), "join_ref": joined.get(&topic),
                                    "payload": { "type": "presence", "event": "track", "payload": {} },
                                });
                                send(&mut to, &note).await?;
                            }
                        }
                        // One channel failing means the token or the server is
                        // in trouble. Starting over sorts out both.
                        "phx_error" | "phx_close" if joined.contains_key(&topic) => {
                            return Err(CloudError::Offline.into());
                        }
                        "presence_state" => {
                            if let Some(chat) = chat_of(&topic) {
                                let there = theirs(payload, &me);
                                self.line.inside().present.insert(chat.to_string(), there);
                                tell(News::Friends);
                            }
                        }
                        "presence_diff" => {
                            if let Some(chat) = chat_of(&topic) {
                                let came = theirs(&payload["joins"], &me);
                                let left = theirs(&payload["leaves"], &me);
                                if came.is_empty() && left.is_empty() {
                                    continue;
                                }
                                {
                                    let mut inside = self.line.inside();
                                    let there = inside.present.entry(chat.to_string()).or_default();
                                    there.retain(|pc| !left.contains(pc));
                                    there.extend(came);
                                }
                                tell(News::Friends);
                            }
                        }
                        "broadcast" => match (payload["event"].as_str(), chat_of(&topic)) {
                            (Some("friends_changed"), None) if topic == own => {
                                wanted = vec![own.clone()];
                                wanted.extend(self.note_chats(&self.friends().await?));
                                tell(News::Friends);
                            }
                            (Some("call"), Some(chat)) => {
                                let friend = self.line.inside().chats.get(chat).cloned();
                                if let Some(friend) = friend {
                                    let note = payload["payload"].clone();
                                    tell(News::Call { friend, mine: note["from"] == *me, note });
                                }
                            }
                            _ => {}
                        },
                        _ => {}
                    }
                }
            }
        }
    }

    /// Remembers whose channel is whose, and answers with the channels.
    fn note_chats(&self, all: &Friends) -> Vec<String> {
        let chats: HashMap<String, String> = all
            .friends
            .iter()
            .filter_map(|friend| Some((friend.chat.clone()?, friend.person.id.clone())))
            .take(MOST_FRIENDS)
            .collect();
        let topics = chats.keys().map(|chat| topic(chat)).collect();
        let mut inside = self.line.inside();
        inside.present.retain(|chat, _| chats.contains_key(chat));
        inside.chats = chats;
        topics
    }
}

async fn send<S>(to: &mut S, note: &Value) -> Answer<()>
where
    S: SinkExt<Message> + Unpin,
{
    timeout(
        Duration::from_secs(15),
        to.send(Message::text(note.to_string())),
    )
    .await
    .ok()
    .and_then(Result::ok)
    .ok_or_else(|| CloudError::Offline.into())
}
