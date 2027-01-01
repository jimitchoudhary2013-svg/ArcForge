//! Friends: finding people, asking, answering. The server decides who may see
//! and reach whom; this only asks it.

use super::cloud::ProfileRow;
use super::{other, Account, Answer};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::HashMap;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Person {
    pub id: String,
    pub username: String,
    pub display_name: String,
    pub picture: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Friend {
    #[serde(flatten)]
    pub person: Person,
    pub online: bool,
    /// The line the two share. Missing when the server wouldn't open one.
    #[serde(skip)]
    pub chat: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Friends {
    pub friends: Vec<Friend>,
    /// People waiting for this person's answer.
    pub asked_me: Vec<Person>,
    pub asked_them: Vec<Person>,
    /// Connected, so who is online is known and calls can be made.
    pub connected: bool,
}

#[derive(Deserialize)]
struct Friendship {
    user_a: String,
    user_b: String,
    asked_by: String,
    accepted_at: Option<String>,
}

#[derive(Deserialize)]
struct Chat {
    chat_id: String,
    other_id: Option<String>,
}

#[derive(Deserialize)]
struct Found {
    id: String,
    username: String,
    display_name: String,
    avatar_path: Option<String>,
}

/// Ids go into addresses, so nothing but an id may pass for one.
pub fn is_id(text: &str) -> bool {
    text.len() == 36
        && text.bytes().enumerate().all(|(at, byte)| match at {
            8 | 13 | 18 | 23 => byte == b'-',
            _ => byte.is_ascii_hexdigit(),
        })
}

fn checked(id: &str) -> Answer<&str> {
    if is_id(id) {
        Ok(id)
    } else {
        Err(other("Radium doesn't know that person."))
    }
}

impl Account {
    /// Everyone this person is friends with or is waiting on.
    pub async fn friends(&self) -> Answer<Friends> {
        let me = self.session().await?.user.id;
        let pairs: Vec<Friendship> = self
            .ask(|session| async move {
                self.cloud
                    .read(
                        &session.access_token,
                        "/rest/v1/friendships?select=user_a,user_b,asked_by,accepted_at",
                    )
                    .await
            })
            .await?;
        if pairs.is_empty() {
            return Ok(self.with_presence(Friends::default()));
        }
        let them = |pair: &Friendship| {
            if pair.user_a == me {
                pair.user_b.clone()
            } else {
                pair.user_a.clone()
            }
        };
        let ids: Vec<String> = pairs.iter().map(them).filter(|id| is_id(id)).collect();
        let path = format!(
            "/rest/v1/profiles?select=id,username,display_name,avatar_path,created_at&id=in.({})",
            ids.join(",")
        );
        let people: HashMap<String, Person> = self
            .ask(|session| {
                let path = &path;
                async move {
                    self.cloud
                        .read::<Vec<ProfileRow>>(&session.access_token, path)
                        .await
                }
            })
            .await?
            .into_iter()
            .map(|row| {
                let person = Person {
                    picture: row.avatar_path.map(|path| self.cloud.avatar_url(&path)),
                    id: row.id,
                    username: row.username,
                    display_name: row.display_name,
                };
                (person.id.clone(), person)
            })
            .collect();
        let chats: HashMap<String, String> = self
            .call::<Vec<Chat>>("my_chats", json!({}))
            .await?
            .into_iter()
            .filter_map(|chat| Some((chat.other_id?, chat.chat_id)))
            .collect();

        let mut all = Friends::default();
        for pair in &pairs {
            let Some(person) = people.get(&them(pair)).cloned() else {
                continue;
            };
            if pair.accepted_at.is_none() {
                if pair.asked_by == me {
                    all.asked_them.push(person);
                } else {
                    all.asked_me.push(person);
                }
                continue;
            }
            let chat = match chats.get(&person.id) {
                Some(chat) => Some(chat.clone()),
                // Calls ring over it, so it has to be there before the first.
                None => self
                    .call::<String>("open_chat", json!({ "who": person.id }))
                    .await
                    .ok(),
            };
            all.friends.push(Friend {
                person,
                online: false,
                chat: chat.filter(|chat| is_id(chat)),
            });
        }
        let by_name = |a: &Person, b: &Person| {
            a.display_name
                .to_lowercase()
                .cmp(&b.display_name.to_lowercase())
        };
        all.friends.sort_by(|a, b| by_name(&a.person, &b.person));
        all.asked_me.sort_by(by_name);
        all.asked_them.sort_by(by_name);
        Ok(self.with_presence(all))
    }

    fn with_presence(&self, mut all: Friends) -> Friends {
        all.connected = self.line.is_connected();
        for friend in &mut all.friends {
            friend.online = self.line.is_online(&friend.person.id);
        }
        all
    }

    pub async fn find_people(&self, words: &str) -> Answer<Vec<Person>> {
        let words = words.trim().trim_start_matches('@');
        let found: Vec<Found> = self.call("find_people", json!({ "words": words })).await?;
        Ok(found
            .into_iter()
            .map(|one| Person {
                picture: one.avatar_path.map(|path| self.cloud.avatar_url(&path)),
                id: one.id,
                username: one.username,
                display_name: one.display_name,
            })
            .collect())
    }

    /// True when they are friends now, because the other one had asked first.
    pub async fn ask_to_be_friends(&self, who: &str) -> Answer<bool> {
        let came_of_it: String = self
            .call("ask_to_be_friends", json!({ "who": checked(who)? }))
            .await?;
        Ok(came_of_it == "friends")
    }

    pub async fn answer_friend(&self, who: &str, yes: bool) -> Answer<()> {
        self.tell(
            "answer_friend_request",
            json!({ "who": checked(who)?, "yes": yes }),
        )
        .await
    }

    /// Also takes back a request.
    pub async fn remove_friend(&self, who: &str) -> Answer<()> {
        self.tell("remove_friend", json!({ "who": checked(who)? }))
            .await
    }

    pub async fn block(&self, who: &str) -> Answer<()> {
        self.tell("block_person", json!({ "who": checked(who)? }))
            .await
    }

    /// One of the server's own functions, for its answer.
    async fn call<T: serde::de::DeserializeOwned>(
        &self,
        name: &str,
        with: serde_json::Value,
    ) -> Answer<T> {
        self.ask(|session| {
            let with = with.clone();
            async move { self.cloud.call(&session.access_token, name, with).await }
        })
        .await
    }

    /// The same, when there is no answer to wait for.
    async fn tell(&self, name: &str, with: serde_json::Value) -> Answer<()> {
        self.ask(|session| {
            let with = with.clone();
            async move { self.cloud.tell(&session.access_token, name, with).await }
        })
        .await
    }
}
