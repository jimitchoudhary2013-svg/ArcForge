//! A small server that behaves like the real one where it matters: codes and
//! refresh tokens work once, and the code's challenge has to fit.

use super::*;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Mutex as StdMutex;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

const ME: &str = "11111111-2222-4333-8444-555555555555";

#[derive(Default)]
struct Server {
    challenge: String,
    codes: Vec<String>,
    refresh: Option<String>,
    access: Option<String>,
    made: usize,
    profile: Option<Value>,
    pictures: HashMap<String, usize>,
    down: bool,
}

impl Server {
    fn end_everything(&mut self) {
        (self.access, self.refresh) = (None, None);
    }

    fn tokens(&mut self) -> (u16, Value) {
        self.made += 1;
        let (access, refresh) = (format!("a{}", self.made), format!("r{}", self.made));
        (self.access, self.refresh) = (Some(access.clone()), Some(refresh.clone()));
        (
            200,
            json!({ "access_token": access, "refresh_token": refresh, "expires_in": 3600,
            "user": { "id": ME, "email": "me@example.com", "user_metadata": { "full_name": "Me Myself" } } }),
        )
    }

    fn answer(&mut self, line: &str, token: Option<&str>, body: &[u8]) -> (u16, Value) {
        let (method, target) = line.split_once(' ').unwrap();
        let sent: Value = serde_json::from_slice(body).unwrap_or_default();
        if self.down {
            return (503, Value::Null);
        }
        if target.ends_with("grant_type=pkce") {
            let verifier = sent["code_verifier"].as_str().unwrap();
            let fits = BASE64_URL_SAFE_NO_PAD.encode(Sha256::digest(verifier)) == self.challenge;
            let known = self
                .codes
                .iter()
                .position(|code| sent["auth_code"] == **code);
            return match known {
                Some(at) if fits => {
                    self.codes.remove(at);
                    self.tokens()
                }
                _ => (400, json!({ "error_code": "bad_code_verifier" })),
            };
        }
        if target.ends_with("grant_type=refresh_token") {
            return if self.refresh.is_some()
                && sent["refresh_token"].as_str() == self.refresh.as_deref()
            {
                self.tokens()
            } else {
                (400, json!({ "error_code": "refresh_token_not_found" }))
            };
        }
        if token.is_none() || token != self.access.as_deref() {
            return (401, json!({ "code": "PGRST303" }));
        }
        let path = target.split('?').next().unwrap();
        match (method, path) {
            ("POST", "/auth/v1/logout") => {
                (self.access, self.refresh) = (None, None);
                (200, Value::Null)
            }
            ("GET", "/rest/v1/profiles") => (200, json!(self.profile.iter().collect::<Vec<_>>())),
            ("POST", "/rest/v1/rpc/create_profile") => {
                if sent["username"] == "taken" {
                    return (
                        400,
                        json!({ "code": "P0001", "message": "That username is taken." }),
                    );
                }
                self.profile = Some(json!({ "id": ME, "username": sent["username"],
                    "display_name": sent["display_name"], "avatar_path": null, "created_at": "2026-12-29T00:00:00Z" }));
                (200, Value::Null)
            }
            ("PATCH", "/rest/v1/profiles") => {
                let profile = self.profile.as_mut().unwrap().as_object_mut().unwrap();
                profile.extend(sent.as_object().unwrap().clone());
                (200, json!([self.profile]))
            }
            ("POST", _) => {
                self.pictures
                    .insert(path.rsplit_once("avatars/").unwrap().1.into(), body.len());
                (200, json!({}))
            }
            ("DELETE", _) => {
                self.pictures
                    .remove(path.rsplit_once("avatars/").unwrap().1);
                (200, json!({}))
            }
            _ => (404, Value::Null),
        }
    }
}

async fn serve(server: Arc<StdMutex<Server>>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        loop {
            let (mut talk, _) = listener.accept().await.unwrap();
            let server = server.clone();
            tokio::spawn(async move {
                let mut all = Vec::new();
                let mut part = [0u8; 4096];
                let (head, length) = loop {
                    let count = talk.read(&mut part).await.unwrap_or(0);
                    if count == 0 {
                        return;
                    }
                    all.extend_from_slice(&part[..count]);
                    if let Some(end) = all.windows(4).position(|w| w == b"\r\n\r\n") {
                        let head = String::from_utf8_lossy(&all[..end]).to_string();
                        let find = |name: &str| {
                            head.lines().find_map(|line| {
                                let (key, value) = line.split_once(": ")?;
                                key.eq_ignore_ascii_case(name).then(|| value.to_string())
                            })
                        };
                        let length: usize =
                            find("content-length").map_or(0, |n| n.parse().unwrap());
                        let token = find("authorization").map(|t| t.replace("Bearer ", ""));
                        while all.len() < end + 4 + length {
                            let count = talk.read(&mut part).await.unwrap();
                            all.extend_from_slice(&part[..count]);
                        }
                        break ((head, token), end + 4);
                    }
                };
                let line = head
                    .0
                    .lines()
                    .next()
                    .unwrap()
                    .rsplit_once(' ')
                    .unwrap()
                    .0
                    .to_string();
                let (status, value) =
                    server
                        .lock()
                        .unwrap()
                        .answer(&line, head.1.as_deref(), &all[length..]);
                let text = value.to_string();
                let _ = talk
                    .write_all(
                        format!("HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{text}", text.len())
                            .as_bytes(),
                    )
                    .await;
            });
        }
    });
    address
}

struct Setup {
    server: Arc<StdMutex<Server>>,
    address: String,
    folder: crate::pc::fake::FakePc,
    drawer: Drawer,
}

impl Setup {
    async fn new(name: &'static str) -> Self {
        let server = Arc::new(StdMutex::new(Server::default()));
        let drawer = Drawer::for_a_test(name);
        drawer.forget();
        Self {
            address: serve(server.clone()).await,
            server,
            folder: crate::pc::fake::FakePc::new(),
            drawer,
        }
    }

    /// ARCFORGE as it is right after starting.
    fn start(&self) -> Account {
        Account::with(&self.folder.root, Cloud::at(&self.address), self.drawer)
    }

    /// Does what Google, the server and the browser do together.
    fn browser(
        &self,
        back: &'static str,
    ) -> impl FnOnce(String) -> std::future::Ready<Result<(), String>> {
        let server = self.server.clone();
        move |page: String| {
            let page = tauri::Url::parse(&page).unwrap();
            let ask: HashMap<_, _> = page.query_pairs().into_owned().collect();
            assert_eq!(ask["provider"], "google");
            {
                let mut server = server.lock().unwrap();
                server.challenge = ask["code_challenge"].clone();
                server.codes.push("the-code".into());
            }
            let home = tauri::Url::parse(&ask["redirect_to"]).unwrap();
            tokio::spawn(async move {
                let mut tab = TcpStream::connect(("127.0.0.1", home.port().unwrap()))
                    .await
                    .unwrap();
                tab.write_all(format!("GET {}?{back} HTTP/1.1\r\n\r\n", home.path()).as_bytes())
                    .await
                    .unwrap();
                let mut shown = String::new();
                let _ = tab.read_to_string(&mut shown).await;
            });
            std::future::ready(Ok(()))
        }
    }

    async fn signed_in(&self) -> Account {
        let account = self.start();
        account
            .sign_in(self.browser("code=the-code"))
            .await
            .unwrap();
        account
    }
}

#[tokio::test]
async fn signing_in_lasts_through_restarts_until_signing_out() {
    let setup = Setup::new("ARCFORGE/Test restart").await;
    let account = setup.start();
    assert_eq!(account.status().await.unwrap(), Status::default());

    let status = account
        .sign_in(setup.browser("code=the-code"))
        .await
        .unwrap();
    assert!(status.signed_in && status.profile.is_none());
    assert_eq!(status.suggested_name.as_deref(), Some("Me Myself"));
    assert!(account.page().is_none());

    let taken = account.create_profile("taken", "Me", true).await;
    assert_eq!(taken.unwrap_err().to_string(), "That username is taken.");
    account.create_profile("me_1", "Me", true).await.unwrap();

    // Twice: every start uses up one token and has to save the next.
    for _ in 0..2 {
        let status = setup.start().status().await.unwrap();
        assert_eq!(status.profile.unwrap().username, "me_1");
    }

    let account = setup.start();
    assert_eq!(account.sign_out(false).await.unwrap(), Status::default());
    assert!(setup.server.lock().unwrap().refresh.is_none());
    assert!(setup.drawer.load().is_none());
    assert_eq!(setup.start().status().await.unwrap(), Status::default());
}

#[tokio::test]
async fn no_internet_does_not_sign_anyone_out() {
    let setup = Setup::new("ARCFORGE/Test offline").await;
    setup
        .signed_in()
        .await
        .create_profile("me_1", "Me", true)
        .await
        .unwrap();
    setup.server.lock().unwrap().down = true;

    let account = setup.start();
    let status = account.status().await.unwrap();
    assert!(status.signed_in && status.offline && !status.ended);
    assert_eq!(status.profile.unwrap().username, "me_1");
    assert!(
        account.sign_out(true).await.is_err(),
        "it can't be promised now"
    );

    setup.server.lock().unwrap().down = false;
    assert!(!account.status().await.unwrap().offline);

    // Leaving on this PC always works.
    setup.server.lock().unwrap().down = true;
    account.sign_out(false).await.unwrap();
    assert!(setup.drawer.load().is_none());
}

#[tokio::test]
async fn a_sign_in_the_server_ended_is_over() {
    let setup = Setup::new("ARCFORGE/Test ended").await;
    let account = setup.signed_in().await;
    account.create_profile("me_1", "Me", true).await.unwrap();

    // An old access token alone is quietly replaced.
    setup.server.lock().unwrap().access = Some("newer".into());
    assert_eq!(
        account
            .rename("Still me")
            .await
            .unwrap()
            .profile
            .unwrap()
            .display_name,
        "Still me"
    );

    setup.server.lock().unwrap().end_everything();
    assert!(account
        .rename("Me again")
        .await
        .unwrap_err()
        .is_signed_out());
    assert!(setup.drawer.load().is_none());
    assert!(!setup.folder.root.join("profile.json").exists());
    assert_eq!(account.status().await.unwrap(), Status::default());
}

#[tokio::test]
async fn sign_ins_that_do_not_finish() {
    let setup = Setup::new("ARCFORGE/Test unfinished").await;
    let account = Arc::new(setup.start());

    let refused = account.sign_in(setup.browser("error=access_denied")).await;
    assert!(matches!(refused, Err(AccountError::Cancelled)));
    let wrong = account.sign_in(setup.browser("code=made-up")).await;
    assert!(matches!(wrong, Err(AccountError::Cloud(_))));
    let no_browser = account.sign_in(async |_| Err("No browser".into())).await;
    assert_eq!(no_browser.unwrap_err().to_string(), "No browser");
    assert!(account.page().is_none());

    // The tab is closed, and then Cancel is pressed.
    let trying = tokio::spawn({
        let account = account.clone();
        async move { account.sign_in(async |_| Ok(())).await }
    });
    while account.page().is_none() {
        tokio::task::yield_now().await;
    }
    account.cancel();
    assert!(matches!(
        trying.await.unwrap(),
        Err(AccountError::Cancelled)
    ));
    assert!(setup.drawer.load().is_none());
}

#[tokio::test]
async fn a_profile_picture_is_small_and_leaves_nothing_behind() {
    let setup = Setup::new("ARCFORGE/Test picture").await;
    let account = setup.signed_in().await;
    account.create_profile("me_1", "Me", true).await.unwrap();

    let file = setup.folder.root.join("photo.png");
    image::RgbImage::from_pixel(900, 600, image::Rgb([200, 20, 90]))
        .save(&file)
        .unwrap();
    for _ in 0..2 {
        let status = account.set_picture(file.clone()).await.unwrap();
        let shown = status.profile.unwrap().picture.unwrap();
        let server = setup.server.lock().unwrap();
        assert_eq!(server.pictures.len(), 1, "the one before is gone");
        assert!(shown.ends_with(server.pictures.keys().next().unwrap()));
    }
    account.remove_picture().await.unwrap();
    assert!(setup.server.lock().unwrap().pictures.is_empty());

    std::fs::write(&file, "not a picture").unwrap();
    assert!(account.set_picture(file).await.is_err());
}

#[test]
fn google_pictures_are_asked_for_large_enough() {
    assert_eq!(
        larger("https://lh3.googleusercontent.com/a/x=s96-c"),
        "https://lh3.googleusercontent.com/a/x=s384-c"
    );
    assert_eq!(
        larger("https://lh3.googleusercontent.com/a/x"),
        "https://lh3.googleusercontent.com/a/x"
    );
}
