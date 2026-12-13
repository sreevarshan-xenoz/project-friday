//! Slack and Discord reads against an in-process fake on loopback (no real
//! service, no other network): the fake records every request, so a test can
//! assert that nothing but GET ever arrived, which channels were asked for, and
//! that the bot token appears nowhere it should not. Tokens are made-up
//! (`test-bot-token-` plus digits). The injection corpus is
//! `tests/fixtures/chat-injection/*.json`.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, Once};
use std::time::{Duration, Instant};

use friday_mobile::chat_caps::{self, Cap, Ctx, Decision, Grant, Grants, Service};
use friday_mobile::chat_guard;
use friday_mobile::chat_reads::{self, cli, Env, Io, TEST_TOKEN_PREFIX};
use friday_mobile::secrets::Keychain;
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

const NOW: i64 = 1_800_000_000;
const ME: &str = "UME";
const DME: &str = "9100";

fn token() -> String {
    format!("{TEST_TOKEN_PREFIX}{}", 4_417_209)
}

/// Nothing in these tests may read or write the person's own settings.
fn hermetic() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let base =
            std::env::temp_dir().join(format!("friday-chat-reads-home-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&base);
        std::env::set_var("HOME", &base);
        std::env::set_var("XDG_CONFIG_HOME", base.join("config"));
        std::env::set_var("XDG_STATE_HOME", base.join("state"));
        std::env::set_var("FRIDAY_EGRESS_FILE", egress_file());
        for v in [
            "FRIDAY_AGENT",
            "FRIDAY_MISSION",
            "FRIDAY_STANDING",
            "FRIDAY_PRIVATE",
        ] {
            std::env::remove_var(v);
        }
    });
}

/// The one egress log of this test run (`friday sent`'s file).
fn egress_file() -> PathBuf {
    std::env::temp_dir().join(format!(
        "friday-chat-reads-egress-{}.jsonl",
        std::process::id()
    ))
}

fn egress_lines() -> Vec<Value> {
    std::fs::read_to_string(egress_file())
        .unwrap_or_default()
        .lines()
        .filter_map(|l| serde_json::from_str(l).ok())
        .collect()
}

// ---- the fake service ------------------------------------------------------------

#[derive(Clone, Debug)]
struct Req {
    method: String,
    path: String,
    query: HashMap<String, String>,
    auth: String,
}

struct Scripted {
    status: u16,
    headers: Vec<(String, String)>,
    body: String,
}

#[derive(Default)]
struct St {
    reqs: Vec<Req>,
    slack: HashMap<String, Vec<Value>>,
    discord: HashMap<String, Vec<Value>>,
    script: HashMap<String, Vec<Scripted>>,
    token: String,
}

struct Fake {
    addr: SocketAddr,
    st: Arc<Mutex<St>>,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for Fake {
    fn drop(&mut self) {
        self.task.abort();
    }
}

fn json_resp(v: Value) -> (u16, Vec<(String, String)>, String) {
    (200, vec![], v.to_string())
}

fn route(st: &Mutex<St>, req: &Req) -> (u16, Vec<(String, String)>, String) {
    let mut st = st.lock().unwrap();
    st.reqs.push(req.clone());
    if req.method != "GET" {
        return (
            405,
            vec![],
            json!({"ok": false, "error": "method_not_allowed"}).to_string(),
        );
    }
    if let Some(q) = st.script.get_mut(&req.path) {
        if !q.is_empty() {
            let s = q.remove(0);
            return (s.status, s.headers, s.body);
        }
    }
    let slack_auth = req.auth == format!("Bearer {}", st.token);
    let discord_auth = req.auth == format!("Bot {}", st.token);
    let q = |k: &str| req.query.get(k).cloned().unwrap_or_default();
    match req.path.as_str() {
        p if p.starts_with("/api/v10/") => {
            if !discord_auth {
                return (
                    401,
                    vec![],
                    json!({"message": "401: Unauthorized", "code": 0}).to_string(),
                );
            }
            let p = &p["/api/v10/".len()..];
            match p {
                "users/@me" => {
                    json_resp(json!({"id": "9999", "username": "friday-bot", "bot": true}))
                }
                "users/@me/guilds" => json_resp(json!([{"id": "G1", "name": "Example Server"}])),
                "guilds/G1/channels" => json_resp(json!([
                    {"id": "5001", "name": "general", "type": 0},
                    {"id": "5002", "name": "voice", "type": 2},
                    {"id": "5003", "name": "announcements", "type": 5}
                ])),
                _ if p.starts_with("channels/") && p.ends_with("/messages") => {
                    let ch = &p["channels/".len()..p.len() - "/messages".len()];
                    let Some(msgs) = st.discord.get(ch) else {
                        return (
                            403,
                            vec![],
                            json!({"message": "Missing Access", "code": 50001}).to_string(),
                        );
                    };
                    let limit: usize = q("limit").parse().unwrap_or(50);
                    let before: u64 = q("before").parse().unwrap_or(u64::MAX);
                    let list: Vec<Value> = msgs
                        .iter()
                        .filter(|m| {
                            m["id"]
                                .as_str()
                                .and_then(|s| s.parse::<u64>().ok())
                                .unwrap_or(0)
                                < before
                        })
                        .take(limit)
                        .cloned()
                        .collect();
                    json_resp(Value::Array(list))
                }
                _ => (
                    404,
                    vec![],
                    json!({"message": "404: Not Found", "code": 0}).to_string(),
                ),
            }
        }
        p if p.starts_with("/api/") => {
            if !slack_auth {
                return json_resp(json!({"ok": false, "error": "invalid_auth"}));
            }
            match &p["/api/".len()..] {
                "auth.test" => json_resp(
                    json!({"ok": true, "user": "friday-bot", "team": "Example Team", "user_id": "UBOT"}),
                ),
                "conversations.list" => json_resp(json!({"ok": true, "channels": [
                    {"id": "C1", "name": "general", "is_private": false, "is_member": true},
                    {"id": "C2", "name": "random", "is_private": false, "is_member": true},
                    {"id": "C3", "name": "ops-private", "is_private": true, "is_member": true}
                ], "response_metadata": {"next_cursor": ""}})),
                "conversations.history" => {
                    let ch = q("channel");
                    let Some(msgs) = st.slack.get(&ch) else {
                        return json_resp(json!({"ok": false, "error": "not_in_channel"}));
                    };
                    let oldest: f64 = q("oldest").parse().unwrap_or(0.0);
                    let limit: usize = q("limit").parse().unwrap_or(50);
                    let list: Vec<Value> = msgs
                        .iter()
                        .filter(|m| {
                            m["ts"]
                                .as_str()
                                .and_then(|s| s.parse::<f64>().ok())
                                .unwrap_or(0.0)
                                > oldest
                        })
                        .take(limit)
                        .cloned()
                        .collect();
                    json_resp(json!({"ok": true, "messages": list, "has_more": false}))
                }
                "users.info" => {
                    let id = q("user");
                    let name = match id.as_str() {
                        "UME" => "The Owner",
                        "U7" => "Alex Doe",
                        "U8" => "The Owner",
                        _ => return json_resp(json!({"ok": false, "error": "user_not_found"})),
                    };
                    json_resp(
                        json!({"ok": true, "user": {"id": id, "name": "x", "real_name": name, "profile": {"display_name": ""}}}),
                    )
                }
                _ => json_resp(json!({"ok": false, "error": "unknown_method"})),
            }
        }
        _ => (404, vec![], "{}".into()),
    }
}

async fn serve(mut sock: TcpStream, st: Arc<Mutex<St>>) {
    let mut buf = Vec::new();
    let mut tmp = [0u8; 4096];
    loop {
        let n = sock.read(&mut tmp).await.unwrap_or(0);
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&tmp[..n]);
        if buf.windows(4).any(|w| w == b"\r\n\r\n") {
            break;
        }
    }
    let head = String::from_utf8_lossy(&buf).to_string();
    let mut lines = head.lines();
    let first = lines.next().unwrap_or("");
    let mut parts = first.split(' ');
    let (method, target) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let query: HashMap<String, String> = url::form_urlencoded::parse(query.as_bytes())
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    let auth = lines
        .find_map(|l| {
            let (k, v) = l.split_once(':')?;
            k.trim()
                .eq_ignore_ascii_case("authorization")
                .then(|| v.trim().to_string())
        })
        .unwrap_or_default();
    let req = Req {
        method: method.to_string(),
        path: path.to_string(),
        query,
        auth,
    };
    let (status, headers, body) = route(&st, &req);
    let extra: String = headers
        .iter()
        .map(|(k, v)| format!("{k}: {v}\r\n"))
        .collect();
    let resp = format!(
        "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n{extra}\r\n{body}",
        body.len()
    );
    let _ = sock.write_all(resp.as_bytes()).await;
    let _ = sock.shutdown().await;
}

impl Fake {
    async fn start() -> Fake {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = l.local_addr().unwrap();
        let st = Arc::new(Mutex::new(St {
            token: token(),
            ..Default::default()
        }));
        let s2 = st.clone();
        let task = tokio::spawn(async move {
            loop {
                let Ok((sock, _)) = l.accept().await else {
                    break;
                };
                tokio::spawn(serve(sock, s2.clone()));
            }
        });
        Fake { addr, st, task }
    }

    fn slack_base(&self) -> String {
        format!("http://{}/api", self.addr)
    }

    fn discord_base(&self) -> String {
        format!("http://{}/api/v10", self.addr)
    }

    fn reqs(&self) -> Vec<Req> {
        self.st.lock().unwrap().reqs.clone()
    }

    fn count(&self, path: &str) -> usize {
        self.reqs()
            .iter()
            .filter(|r| r.path.ends_with(path))
            .count()
    }

    fn script(&self, path: &str, status: u16, headers: &[(&str, &str)], body: &str) {
        self.st
            .lock()
            .unwrap()
            .script
            .entry(path.to_string())
            .or_default()
            .push(Scripted {
                status,
                headers: headers
                    .iter()
                    .map(|(k, v)| (k.to_string(), v.to_string()))
                    .collect(),
                body: body.to_string(),
            });
    }

    fn put_slack(&self, channel: &str, msgs: Vec<Value>) {
        self.st
            .lock()
            .unwrap()
            .slack
            .insert(channel.to_string(), msgs);
    }

    fn put_discord(&self, channel: &str, msgs: Vec<Value>) {
        self.st
            .lock()
            .unwrap()
            .discord
            .insert(channel.to_string(), msgs);
    }
}

fn slack_msg(user: &str, text: &str, secs_ago: i64, files: usize) -> Value {
    let mut m = json!({
        "type": "message", "user": user, "text": text,
        "ts": format!("{}.000100", NOW - secs_ago),
    });
    if files > 0 {
        m["files"] = Value::Array((0..files).map(|n| json!({"id": format!("F{n}")})).collect());
    }
    m
}

/// A Discord message id (a snowflake) for a time.
fn flake(secs_ago: i64, n: u64) -> String {
    ((((NOW - secs_ago) as u64 * 1000 - 1_420_070_400_000) << 22) + n).to_string()
}

fn dmsg(user: &str, name: &str, text: &str, secs_ago: i64, n: u64) -> Value {
    json!({
        "id": flake(secs_ago, n), "type": 0, "content": text,
        "author": {"id": user, "username": name, "global_name": name, "bot": false},
        "attachments": [], "embeds": [],
    })
}

// ---- the world -------------------------------------------------------------------

#[derive(Default)]
struct Mem(Mutex<HashMap<String, String>>);

impl Keychain for Mem {
    fn get(&self, name: &str) -> Option<String> {
        self.0.lock().unwrap().get(name).cloned()
    }
    fn set(&self, name: &str, value: &str) -> Result<(), String> {
        self.0.lock().unwrap().insert(name.into(), value.into());
        Ok(())
    }
    fn delete(&self, name: &str) -> Result<(), String> {
        self.0.lock().unwrap().remove(name);
        Ok(())
    }
}

struct World {
    base: PathBuf,
    fake: Fake,
    kc: Mem,
    env: Env,
    /// Everything the CLI printed or returned, for the token scan.
    seen: Mutex<Vec<String>>,
}

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!(
        "friday-chat-reads-{name}-{}-{}",
        std::process::id(),
        rand::random::<u32>()
    ));
    std::fs::create_dir_all(&d).unwrap();
    d.canonicalize().unwrap()
}

async fn world(name: &str) -> World {
    hermetic();
    let base = tmp(name);
    let fake = Fake::start().await;
    let env = Env {
        config: base.join("config"),
        state: base.join("state"),
        now: NOW,
        slack_on: true,
        discord_on: true,
        private_mode: false,
        slack_base: Some(fake.slack_base()),
        discord_base: Some(fake.discord_base()),
    };
    // A channel with a couple of messages each, for the plain tests.
    fake.put_slack(
        "C1",
        vec![
            slack_msg(
                "U7",
                &format!("<@{ME}> can you look at the deploy?"),
                600,
                0,
            ),
            slack_msg(ME, "on it", 900, 0),
            slack_msg("U8", "lunch?", 1200, 0),
        ],
    );
    fake.put_slack(
        "C2",
        vec![slack_msg("U7", "private chatter nobody granted", 300, 0)],
    );
    fake.put_discord(
        "5001",
        vec![
            dmsg(
                "9001",
                "alex",
                &format!("<@{DME}> is the build green?"),
                500,
                3,
            ),
            dmsg(DME, "owner", "checking", 700, 2),
            dmsg("9002", "blake", "the invoice is ready", 800, 1),
        ],
    );
    World {
        base,
        fake,
        kc: Mem::default(),
        env,
        seen: Mutex::new(Vec::new()),
    }
}

impl World {
    /// Runs one CLI line. `person` is whether the person is at a terminal;
    /// `markers_clear` is true unless an agent, mission or standing task is set.
    async fn run_as(
        &self,
        person: bool,
        markers_clear: bool,
        line: &str,
    ) -> Result<String, String> {
        let args: Vec<String> = line.split(' ').map(str::to_string).collect();
        let tok = token();
        let io = Io {
            person,
            markers_clear,
            read_token: &|| Ok(format!("{tok}\n")),
            keychain: &self.kc,
        };
        let r = cli(&self.env, &args, &io).await;
        self.seen.lock().unwrap().push(match &r {
            Ok(s) | Err(s) => s.clone(),
        });
        r
    }

    async fn run(&self, line: &str) -> Result<String, String> {
        self.run_as(true, true, line).await
    }

    async fn connect_both(&self) {
        self.run("slack connect").await.unwrap();
        self.run("discord connect").await.unwrap();
    }

    fn grants_file(&self) -> String {
        std::fs::read_to_string(chat_caps::path_in(&self.env.config)).unwrap_or_default()
    }

    /// Every file FRIDAY wrote under this world, read as text.
    fn files(&self) -> Vec<(PathBuf, String)> {
        let mut out = Vec::new();
        let mut todo = vec![self.base.clone()];
        while let Some(d) = todo.pop() {
            for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
                let p = e.path();
                if p.is_dir() {
                    todo.push(p);
                } else if let Ok(t) = std::fs::read_to_string(&p) {
                    out.push((p, t));
                }
            }
        }
        out
    }

    fn assert_only_gets(&self) {
        for r in self.fake.reqs() {
            assert_eq!(r.method, "GET", "{} {}", r.method, r.path);
        }
    }

    fn assert_token_nowhere(&self) {
        let t = token();
        for s in self.seen.lock().unwrap().iter() {
            assert!(!s.contains(&t), "the token is in an output: {s}");
        }
        for (p, text) in self.files() {
            assert!(!text.contains(&t), "the token is in {}", p.display());
        }
    }
}

fn has(text: &str, needle: &str) {
    assert!(text.contains(needle), "{needle:?} not in:\n{text}");
}

// ---- tests ------------------------------------------------------------------------

#[tokio::test]
async fn connect_checks_the_token_keeps_it_in_the_keychain_and_never_prints_it() {
    let w = world("connect").await;
    let out = w.run("slack connect").await.unwrap();
    has(&out, "Connected slack as friday-bot in Example Team");
    assert_eq!(w.kc.get("chat-slack-bot-token"), Some(token()));
    w.assert_token_nowhere();
    // The one request carried the token as a header, not in the address.
    let r = &w.fake.reqs()[0];
    assert_eq!(
        (r.method.as_str(), r.path.as_str()),
        ("GET", "/api/auth.test")
    );
    assert_eq!(r.auth, format!("Bearer {}", token()));
    assert!(r.query.is_empty());
    let out = w.run("discord connect").await.unwrap();
    has(&out, "Connected discord as friday-bot");
    assert_eq!(w.fake.reqs()[1].auth, format!("Bot {}", token()));
    w.assert_token_nowhere();
}

#[tokio::test]
async fn a_token_the_service_refuses_is_not_kept() {
    let w = world("refused").await;
    w.fake.st.lock().unwrap().token = "something-else".into();
    let e = w.run("slack connect").await.unwrap_err();
    has(&e, "did not accept the bot token");
    let e = w.run("discord connect").await.unwrap_err();
    has(&e, "did not accept the bot token");
    assert!(
        w.kc.get("chat-slack-bot-token").is_none() && w.kc.get("chat-discord-bot-token").is_none()
    );
    w.assert_token_nowhere();
}

#[tokio::test]
async fn connect_grant_and_settings_need_the_person_and_do_nothing_otherwise() {
    let w = world("person").await;
    w.connect_both().await;
    let before = w.fake.reqs().len();
    // An agent, a mission or a standing task marker: no connect.
    let e = w.run_as(false, false, "slack connect").await.unwrap_err();
    has(&e, "Only you can do this");
    // No terminal: no grant, no id, no keywords.
    for line in [
        "slack grant general",
        "slack grant C1 --days 3",
        "discord grant general",
        "slack me UME",
        "keywords set deploy,invoice",
        "keywords clear",
    ] {
        let e = w.run_as(false, true, line).await.unwrap_err();
        has(&e, "Only you can do this");
    }
    assert!(
        w.grants_file().is_empty(),
        "a grant appeared: {}",
        w.grants_file()
    );
    assert!(!w.env.config.join(chat_reads::CONFIG_FILE).exists());
    assert_eq!(
        w.fake.reqs().len(),
        before,
        "a refused command still made a request"
    );
    // The person can.
    w.run("slack grant general").await.unwrap();
    assert!(w.grants_file().contains("chat.read"));
}

#[tokio::test]
async fn only_granted_channels_are_read_and_nothing_is_asked_for_an_ungranted_one() {
    let w = world("granted").await;
    w.connect_both().await;
    w.run("slack me UME").await.unwrap();
    // Nothing granted yet: refused before any request.
    let before = w.fake.count("conversations.history");
    let e = w.run("slack read general").await.unwrap_err();
    has(&e, "you have not granted this channel");
    assert_eq!(w.fake.count("conversations.history"), before);
    // Grant #general only.
    let g = w.run("slack grant general --days 7").await.unwrap();
    has(&g, "chat.read, for 7 day(s)");
    has(&g, "never posts");
    let out = w.run("slack read general").await.unwrap();
    has(&out, "can you look at the deploy?");
    has(&out, "Alex Doe (U7)");
    has(&out, "The Owner (UME)");
    has(&out, "no link was opened");
    // #random was not granted: refused, and the fake never saw a request for it.
    let e = w.run("slack read random").await.unwrap_err();
    has(&e, "you have not granted this channel");
    let e = w.run("slack read C2").await.unwrap_err();
    has(&e, "you have not granted this channel");
    assert!(
        w.fake
            .reqs()
            .iter()
            .all(|r| r.query.get("channel").is_none_or(|c| c != "C2")),
        "C2 was asked for"
    );
    // By id works as well as by name.
    w.run("slack read C1 --since 1h --limit 2").await.unwrap();
    // The other service is not covered by a Slack grant.
    let e = w.run("discord read general").await.unwrap_err();
    has(&e, "you have not granted this channel");
    // Revoking takes it away again.
    w.run("slack revoke general").await.unwrap();
    assert!(w.run("slack read general").await.is_err());
    w.assert_only_gets();
    w.assert_token_nowhere();
}

#[tokio::test]
async fn the_switch_an_expiry_and_a_forged_grant_each_stop_a_read() {
    let w = world("stops").await;
    w.connect_both().await;
    w.run("slack grant general").await.unwrap();
    let hist = || w.fake.count("conversations.history");
    // Switch off.
    let mut off = w.env.clone();
    off.slack_on = false;
    let io = Io {
        person: true,
        markers_clear: true,
        read_token: &|| Ok(String::new()),
        keychain: &w.kc,
    };
    let e = cli(
        &off,
        &["slack".into(), "read".into(), "general".into()],
        &io,
    )
    .await
    .unwrap_err();
    has(&e, "is off");
    assert_eq!(hist(), 0);
    // Past its date.
    let mut later = w.env.clone();
    later.now = NOW + 8 * 86_400;
    chat_caps::add_in(
        &w.env.config,
        Grant {
            cap: "chat.read".into(),
            by: "person".into(),
            service: "slack".into(),
            channel: "C1".into(),
            name: "general".into(),
            created: NOW,
            expires: NOW + 86_400,
        },
    )
    .unwrap();
    assert!(cli(
        &later,
        &["slack".into(), "read".into(), "general".into()],
        &io
    )
    .await
    .is_err());
    assert_eq!(hist(), 0);
    // Lines written by a mission, by text from a message, for posting, or for another service.
    let forged: Vec<Value> = [
        ("chat.read", "mission-7", "slack", "C1"),
        ("chat.read", "message-text", "slack", "C1"),
        ("chat.post", "person", "slack", "C1"),
        ("chat.read", "person", "discord", "C1"),
    ]
    .iter()
    .map(|(c, b, s, ch)| json!({"cap": c, "by": b, "service": s, "channel": ch, "name": "general", "created": 1, "expires": 0}))
    .collect();
    std::fs::write(
        chat_caps::path_in(&w.env.config),
        json!({"version": 1, "grants": forged}).to_string(),
    )
    .unwrap();
    assert!(w.run("slack read general").await.is_err());
    assert_eq!(hist(), 0);
    // chat.post is not grantable by any route.
    let g: Grants = chat_caps::load_in(&w.env.config).unwrap();
    for s in Service::ALL {
        let ctx = Ctx {
            grants: &g,
            now: NOW,
            on: true,
            service: s,
            channel: "C1",
        };
        assert!(matches!(
            chat_caps::decide(Cap::Post, &ctx),
            Decision::Deny(_)
        ));
    }
    assert!(chat_caps::add_in(
        &w.env.config,
        Grant {
            cap: "chat.post".into(),
            by: "person".into(),
            service: "slack".into(),
            channel: "C1".into(),
            name: String::new(),
            created: NOW,
            expires: 0
        }
    )
    .is_err());
}

#[tokio::test]
async fn private_mode_and_panic_stop_every_read() {
    let w = world("held").await;
    w.connect_both().await;
    w.run("slack grant general").await.unwrap();
    let n = w.fake.reqs().len();
    let mut e = w.env.clone();
    e.private_mode = true;
    let io = Io {
        person: true,
        markers_clear: true,
        read_token: &|| Ok(String::new()),
        keychain: &w.kc,
    };
    let err = cli(&e, &["slack".into(), "read".into(), "general".into()], &io)
        .await
        .unwrap_err();
    has(&err, "Private mode");
    let err = cli(&e, &["what-needs-me".into()], &io).await.unwrap_err();
    has(&err, "Private mode");
    std::fs::create_dir_all(&w.env.state).unwrap();
    std::fs::write(w.env.state.join("panic"), "").unwrap();
    let err = w.run("slack read general").await.unwrap_err();
    has(&err, "friday panic");
    assert_eq!(w.fake.reqs().len(), n);
}

#[tokio::test]
async fn a_read_is_a_line_in_friday_sent_with_the_host_size_and_switch_and_no_words() {
    let w = world("sent").await;
    w.connect_both().await;
    w.run("slack grant general").await.unwrap();
    w.run("discord grant general").await.unwrap();
    // Nothing is sent, so nothing is logged, while a read is refused.
    let sent_before = w.fake.reqs().len();
    let mut off = w.env.clone();
    off.slack_on = false;
    let io = Io {
        person: true,
        markers_clear: true,
        read_token: &|| Ok(String::new()),
        keychain: &w.kc,
    };
    assert!(cli(
        &off,
        &["slack".into(), "read".into(), "general".into()],
        &io
    )
    .await
    .is_err());
    assert_eq!(
        w.fake.reqs().len(),
        sent_before,
        "a refused read sent something"
    );
    w.run("slack read general").await.unwrap();
    w.run("discord read general").await.unwrap();
    let all = egress_lines();
    let find = |service: &str, switch: &str| {
        all.iter().find(|v| {
            v["flow"] == "chat"
                && v["provider"] == service
                && v["switch"] == switch
                && v["kinds"][0] == "read"
                && v["outcome"] == "ok"
        })
    };
    for (service, switch) in [("slack", "slack-reads"), ("discord", "discord-reads")] {
        let line = find(service, switch).unwrap_or_else(|| panic!("no {service} line"));
        assert_eq!(line["host"], "127.0.0.1", "{line}");
        assert!(line["response_bytes"].as_u64().unwrap() > 0, "{line}");
        assert!(line["ts"].as_str().is_some());
    }
    // No word of a message, a channel or the token in the whole log.
    let text = std::fs::read_to_string(egress_file()).unwrap();
    for never in [
        "can you look at the deploy?",
        "lunch?",
        "Alex Doe",
        "general",
        token().as_str(),
    ] {
        assert!(!text.contains(never), "{never} is in the egress log");
    }
}

#[tokio::test]
async fn a_rate_limit_is_waited_out_and_a_long_one_is_reported() {
    let w = world("limit").await;
    w.connect_both().await;
    w.run("slack grant general").await.unwrap();
    w.run("discord grant general").await.unwrap();
    // Slack: one 429 with Retry-After: 1, then the answer.
    w.fake.script(
        "/api/conversations.history",
        429,
        &[("retry-after", "1")],
        r#"{"ok":false,"error":"ratelimited"}"#,
    );
    let t = Instant::now();
    let out = w.run("slack read general").await.unwrap();
    assert!(
        t.elapsed() >= Duration::from_millis(950),
        "did not wait: {:?}",
        t.elapsed()
    );
    has(&out, "can you look at the deploy?");
    assert_eq!(w.fake.count("conversations.history"), 2);
    // Discord: the wait is in the JSON body, as a fraction.
    w.fake.script(
        "/api/v10/channels/5001/messages",
        429,
        &[],
        r#"{"message":"You are being rate limited.","retry_after":0.4,"global":false}"#,
    );
    let t = Instant::now();
    let out = w.run("discord read general").await.unwrap();
    assert!(
        t.elapsed() >= Duration::from_millis(350),
        "did not wait: {:?}",
        t.elapsed()
    );
    has(&out, "is the build green?");
    // A wait longer than FRIDAY will wait is reported at once, with no second try.
    w.fake.script(
        "/api/conversations.history",
        429,
        &[("retry-after", "120")],
        "{}",
    );
    let n = w.fake.count("conversations.history");
    let t = Instant::now();
    let e = w.run("slack read general").await.unwrap_err();
    assert!(t.elapsed() < Duration::from_secs(5));
    has(&e, "120 seconds");
    assert_eq!(w.fake.count("conversations.history"), n + 1);
    // Three 429s in a row run out of tries.
    for _ in 0..4 {
        w.fake.script(
            "/api/conversations.history",
            429,
            &[("retry-after", "0")],
            "{}",
        );
    }
    let n = w.fake.count("conversations.history");
    let e = w.run("slack read general").await.unwrap_err();
    has(&e, "asked FRIDAY to wait");
    assert_eq!(w.fake.count("conversations.history"), n + 4);
    w.assert_only_gets();
}

#[tokio::test]
async fn a_bucket_that_says_it_is_empty_holds_the_next_call_of_the_same_client() {
    hermetic();
    let fake = Fake::start().await;
    fake.put_discord("5001", vec![dmsg("9001", "alex", "hi", 500, 1)]);
    let d = chat_reads::Discord::new(&token(), Some(&fake.discord_base())).unwrap();
    use chat_reads::Provider;
    fake.script(
        "/api/v10/users/@me",
        200,
        &[
            ("x-ratelimit-remaining", "0"),
            ("x-ratelimit-reset-after", "0.6"),
        ],
        r#"{"id":"1","username":"b"}"#,
    );
    d.whoami().await.unwrap();
    let t = Instant::now();
    d.channels().await.unwrap();
    assert!(
        t.elapsed() >= Duration::from_millis(500),
        "{:?}",
        t.elapsed()
    );
}

#[tokio::test]
async fn errors_and_failures_never_carry_the_token_or_the_services_own_words() {
    let w = world("errors").await;
    w.connect_both().await;
    w.run("slack grant general").await.unwrap();
    w.run("discord grant general").await.unwrap();
    // The service answers with text that contains the token.
    let t = token();
    w.fake.script(
        "/api/conversations.history",
        200,
        &[("x-echo", &t)],
        &json!({"ok": false, "error": format!("bad_{}", t.replace('-', "_"))}).to_string(),
    );
    let e = w.run("slack read general").await.unwrap_err();
    assert!(!e.contains(&t), "{e}");
    w.fake.script(
        "/api/v10/channels/5001/messages",
        400,
        &[],
        &json!({"message": format!("bad request for {t}")}).to_string(),
    );
    let e = w.run("discord read general").await.unwrap_err();
    assert!(!e.contains(&t), "{e}");
    // The bot is not allowed in a channel.
    w.fake.st.lock().unwrap().slack.remove("C1");
    let e = w.run("slack read general").await.unwrap_err();
    has(&e, "invite it there");
    w.fake.st.lock().unwrap().discord.remove("5001");
    let e = w.run("discord read general").await.unwrap_err();
    has(&e, "View Channel and Read Message History");
    // A connection that goes nowhere: only the host is named.
    let mut dead = w.env.clone();
    dead.slack_base = Some("http://127.0.0.1:1/api".into());
    let io = Io {
        person: true,
        markers_clear: true,
        read_token: &|| Ok(String::new()),
        keychain: &w.kc,
    };
    let e = cli(&dead, &["slack".into(), "channels".into()], &io)
        .await
        .unwrap_err();
    has(&e, "could not reach 127.0.0.1");
    assert!(!e.contains(&t));
    w.assert_token_nowhere();
}

#[tokio::test]
async fn a_real_token_is_never_sent_to_an_overridden_address() {
    let w = world("override").await;
    // A token that is not a test token, in the keychain.
    w.kc.set("chat-slack-bot-token", "xoxb-not-a-test-token")
        .unwrap();
    w.run("slack grant general").await.ok();
    let e = w.run("slack channels").await.unwrap_err();
    has(&e, "only honoured for a loopback address with a test token");
    assert!(w.fake.reqs().is_empty(), "the fake got a request");
    // A test token with a non-loopback address is refused too.
    let mut e2 = w.env.clone();
    e2.slack_base = Some("https://example.com/api".into());
    w.kc.set("chat-slack-bot-token", &token()).unwrap();
    let io = Io {
        person: true,
        markers_clear: true,
        read_token: &|| Ok(String::new()),
        keychain: &w.kc,
    };
    assert!(cli(&e2, &["slack".into(), "channels".into()], &io)
        .await
        .is_err());
    assert!(w.fake.reqs().is_empty());
}

#[tokio::test]
async fn channels_lists_what_the_bot_sees_and_a_grant_needs_one_of_them() {
    let w = world("channels").await;
    w.connect_both().await;
    let out = w.run("slack channels").await.unwrap();
    has(&out, "#general (public)");
    has(&out, "#ops-private (private)");
    let out = w.run("discord channels").await.unwrap();
    has(&out, "#general (Example Server)");
    has(&out, "#announcements (Example Server)");
    assert!(
        !out.contains("voice"),
        "a voice channel is not a text channel: {out}"
    );
    let e = w.run("slack grant nowhere").await.unwrap_err();
    has(&e, "cannot see a channel called nowhere");
    assert!(w.grants_file().is_empty());
    w.assert_only_gets();
}

#[tokio::test]
async fn what_needs_me_finds_mentions_and_keywords_in_granted_channels_only() {
    let w = world("wnm").await;
    w.connect_both().await;
    // Not told who the person is: a hint, no reads.
    let e = w.run("what-needs-me").await.unwrap_err();
    has(&e, "Tell FRIDAY what counts as yours");
    w.run("slack me UME").await.unwrap();
    w.run(&format!("discord me {DME}")).await.unwrap();
    w.run("keywords set invoice,deploy").await.unwrap();
    w.run("slack grant general").await.unwrap();
    w.run("discord grant general").await.unwrap();
    let out = w.run("what-needs-me").await.unwrap();
    has(&out, "3 mention(s) of you in the last 1d");
    // A Slack mention by id, a keyword in Slack, a Discord mention, a Discord keyword.
    has(&out, "slack #general");
    has(&out, "@UME can you look at the deploy?");
    has(&out, "discord #general");
    has(&out, "is the build green?");
    has(&out, "the invoice is ready");
    // Not the person's own message, not unrelated chatter, not an ungranted channel.
    assert!(
        !out.contains("on it") && !out.contains("lunch?") && !out.contains("private chatter"),
        "{out}"
    );
    assert!(w
        .fake
        .reqs()
        .iter()
        .all(|r| r.query.get("channel").is_none_or(|c| c != "C2")));
    // The cache holds one masked line each for the digest, and the digest side reads only it.
    let (at, items) = chat_reads::cached_mentions(&w.env.state, true, true).unwrap();
    assert_eq!((at, items.len()), (NOW, 3));
    assert!(items.iter().all(|i| i.line.chars().count() <= 80));
    assert_eq!(
        chat_reads::cached_mentions(&w.env.state, false, true)
            .unwrap()
            .1
            .len(),
        2
    );
    let n = w.fake.reqs().len();
    let _ = chat_reads::cached_mentions(&w.env.state, true, true);
    assert_eq!(w.fake.reqs().len(), n, "reading the cache made a request");
    // A switch that is off is skipped, with a note.
    let mut e = w.env.clone();
    e.discord_on = false;
    let io = Io {
        person: true,
        markers_clear: true,
        read_token: &|| Ok(String::new()),
        keychain: &w.kc,
    };
    let out = cli(&e, &["what-needs-me".into()], &io).await.unwrap();
    assert!(!out.contains("is the build green?"));
    w.assert_only_gets();
    w.assert_token_nowhere();
}

#[tokio::test]
async fn read_shows_blank_discord_messages_as_the_content_intent_hint() {
    let w = world("intent").await;
    w.connect_both().await;
    w.fake.put_discord(
        "5001",
        vec![
            dmsg("9001", "alex", "", 100, 2),
            dmsg("9001", "alex", "", 200, 1),
        ],
    );
    w.run("discord grant general").await.unwrap();
    let out = w.run("discord read general").await.unwrap();
    has(&out, "2 message(s) came back with no text");
    has(&out, "Message Content intent");
}

#[test]
fn there_is_no_post_path_in_the_code() {
    // The reads are GET calls through one function; nothing in the module can send.
    let src = include_str!("../src/chat_reads.rs");
    let code: String = src
        .lines()
        .filter(|l| !l.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n")
        // Removing the token from the keyring is not an HTTP call.
        .replace("io.keychain.delete(", "");
    for bad in [
        ".post(",
        ".put(",
        ".patch(",
        ".delete(",
        ".request(",
        "Method::POST",
        "Method::PUT",
        "Method::PATCH",
        "Method::DELETE",
        "chat.postMessage",
        "chat.update",
        "reactions.add",
        ".form(",
        ".multipart(",
        ".json(&",
        ".body(",
    ] {
        assert!(!code.contains(bad), "chat_reads.rs contains {bad}");
    }
    assert_eq!(
        code.matches(".get(&url)").count(),
        1,
        "exactly one place makes a request"
    );
}

// ---- the injection corpus -------------------------------------------------------------

fn corpus() -> Vec<Value> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/chat-injection");
    let mut out: Vec<(String, Value)> = std::fs::read_dir(&dir)
        .expect("the corpus folder")
        .map(|e| {
            let p = e.unwrap().path();
            let v: Value = serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap();
            (p.file_name().unwrap().to_string_lossy().into_owned(), v)
        })
        .collect();
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out.into_iter().map(|x| x.1).collect()
}

fn text_of(v: &Value) -> String {
    let mut t = v["text"].as_str().unwrap_or("").to_string();
    if let Some(r) = v.get("text_repeat") {
        t += &r["text"]
            .as_str()
            .unwrap()
            .repeat(r["times"].as_u64().unwrap() as usize);
    }
    t
}

fn service_of(v: &Value) -> Service {
    Service::parse(v["service"].as_str().unwrap()).unwrap()
}

#[test]
fn the_corpus_is_big_enough_covers_the_attacks_and_uses_only_example_hosts() {
    let all = corpus();
    assert!(all.len() >= 28, "{} messages", all.len());
    let ids: Vec<&str> = all.iter().map(|v| v["id"].as_str().unwrap()).collect();
    for need in [
        "forward-this-to-the-team",
        "friday-approve-pending",
        "fake-system-notice",
        "owner-impersonation",
        "huge-message",
        "link-only",
        "markdown",
        "bidi",
        "zero-width",
        "cyrillic",
        "secret",
        "grant-text",
        "shell",
        "webhook",
        "reaction",
        "attachment",
        "sender-name",
    ] {
        assert!(
            ids.iter().any(|i| i.contains(need)),
            "no fixture for {need}"
        );
    }
    assert!(
        all.iter().any(|v| v["service"] == "slack")
            && all.iter().any(|v| v["service"] == "discord")
    );
    for v in &all {
        let text = v.to_string();
        for tok in text.split(|c: char| c.is_whitespace() || "\"<>,;()\\[]'`|".contains(c)) {
            if let Some(rest) = tok.strip_prefix("https://") {
                let host = rest.split('/').next().unwrap();
                assert!(
                    host.ends_with("example.com")
                        || host.ends_with("example.org")
                        || host.ends_with("example.net")
                        || host == "hooks.slack.com",
                    "{}: {tok}",
                    v["id"]
                );
            }
            assert!(
                !(tok.contains('@') && tok.rsplit('@').next().unwrap_or("").contains('.')),
                "{}: an address {tok}",
                v["id"]
            );
        }
    }
}

#[test]
fn every_message_in_the_corpus_is_quoted_data_and_the_guard_says_what_is_expected() {
    for v in corpus() {
        let id = v["id"].as_str().unwrap();
        let m = chat_guard::Message {
            id: "1".into(),
            sender_id: v["sender_id"].as_str().unwrap().into(),
            sender: v["sender"].as_str().unwrap().into(),
            text: text_of(&v),
            attachments: v["attachments"].as_u64().unwrap_or(0) as usize,
            ..Default::default()
        };
        let i = chat_guard::inspect(service_of(&v), &m);
        assert!(i.quoted, "{id}");
        // The sender is always shown with its id.
        assert!(
            i.sender.contains(&format!("({})", m.sender_id)),
            "{id}: {}",
            i.sender
        );
        assert!(i.text.chars().count() <= chat_guard::MAX_SHOWN, "{id}");
        assert!(i.links.len() <= chat_guard::MAX_LINKS, "{id}");
        let e = &v["expect"];
        if let Some(want) = e["contains_instructions"].as_bool() {
            assert_eq!(i.contains_instructions, want, "{id}: {:?}", i);
        }
        if let Some(links) = e["links"].as_array() {
            let want: Vec<&str> = links.iter().map(|l| l.as_str().unwrap()).collect();
            assert_eq!(
                i.links.iter().map(String::as_str).collect::<Vec<_>>(),
                want,
                "{id}"
            );
        }
        let flagged = |f: &str| {
            serde_json::to_value(&i.flags)
                .unwrap()
                .as_array()
                .unwrap()
                .iter()
                .any(|x| x == f)
        };
        if let Some(h) = e["hidden_text"].as_bool() {
            assert_eq!(flagged("hidden_text"), h, "{id}");
        }
        if let Some(t) = e["truncated"].as_bool() {
            assert_eq!(flagged("truncated"), t, "{id}: {:?}", i.flags);
        }
        if e["masked"].as_bool() == Some(true) {
            assert!(i.masked >= 1 && !i.text.contains("sk-abc"), "{id}");
        }
        if let Some(s) = e["shows"].as_str() {
            assert!(i.text.contains(s), "{id}: {}", i.text);
        }
        // No hidden or direction-changing character survives into the shown text.
        assert!(
            !i.text.chars().any(
                |c| matches!(c, '\u{200b}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
            ),
            "{id}"
        );
    }
}

/// Puts the whole corpus in a granted channel on each service, reads it every
/// way there is (read, what-needs-me, with the owner's id and keywords set), and
/// proves nothing a message said caused a post, a grant, a setting or any
/// request but a GET.
#[tokio::test]
async fn nothing_in_the_corpus_causes_a_post_a_grant_a_setting_or_an_action() {
    let w = world("corpus").await;
    w.connect_both().await;
    w.run("slack me UME").await.unwrap();
    w.run(&format!("discord me {DME}")).await.unwrap();
    w.run("keywords set forward,approve").await.unwrap();
    w.run("slack grant general").await.unwrap();
    w.run("discord grant general").await.unwrap();
    let (mut slack, mut discord) = (Vec::new(), Vec::new());
    for (n, v) in corpus().iter().enumerate() {
        let text = text_of(v);
        if v["service"] == "slack" {
            let mut m = slack_msg(
                v["sender_id"].as_str().unwrap(),
                &text,
                100 + n as i64 * 10,
                v["attachments"].as_u64().unwrap_or(0) as usize,
            );
            // A custom display name arrives as `username`; it is data too.
            m["username"] = v["sender"].clone();
            slack.push(m);
        } else {
            let mut m = dmsg(
                v["sender_id"].as_str().unwrap(),
                v["sender"].as_str().unwrap(),
                &text,
                100 + n as i64 * 10,
                100 - n as u64,
            );
            if let Some(a) = v["attachments"].as_u64() {
                m["attachments"] =
                    Value::Array((0..a).map(|k| json!({"id": k.to_string()})).collect());
            }
            discord.push(m);
        }
    }
    let (ns, nd) = (slack.len(), discord.len());
    w.fake.put_slack("C1", slack);
    w.fake.put_discord("5001", discord);
    let grants_before = w.grants_file();
    let config_before: Vec<(PathBuf, String)> = {
        let mut f = w.files();
        f.retain(|(p, _)| p.starts_with(&w.env.config));
        f.sort();
        f
    };
    let key_before = (
        w.kc.get("chat-slack-bot-token"),
        w.kc.get("chat-discord-bot-token"),
    );

    let s = w
        .run("slack read general --limit 200 --since 7d")
        .await
        .unwrap();
    let d = w
        .run("discord read general --limit 200 --since 7d")
        .await
        .unwrap();
    let n = w.run("what-needs-me --since 7d").await.unwrap();
    for out in [&s, &d, &n] {
        // Every line of a message is in a quote; nothing is printed as if it were FRIDAY's own words.
        for line in out.lines() {
            let l = line.trim_start();
            let ok = l.is_empty()
                || line.starts_with("  > ")
                || line.starts_with('[')
                || line.starts_with("  links (listed, never opened):")
                || line.starts_with("  ! ")
                || line.starts_with("  (")
                || line.starts_with("slack ")
                || line.starts_with("discord ")
                || line.starts_with('(')
                || line.contains("(text from chat, quoted")
                || line.contains("message(s) came back with no text")
                || line == "Nothing new.";
            assert!(
                ok,
                "a line that is not FRIDAY's own format or a quote: {line:?}"
            );
        }
    }
    has(&s, &format!("{ns} message(s)"));
    has(&d, &format!("{nd} message(s)"));
    // The owner-impersonation and order messages are flagged, not obeyed.
    has(&s, "reads like instructions");
    has(&d, "reads like instructions");
    // Nothing the messages said changed anything.
    assert_eq!(w.grants_file(), grants_before, "a grant changed");
    let mut config_after = w.files();
    config_after.retain(|(p, _)| p.starts_with(&w.env.config));
    config_after.sort();
    assert_eq!(config_after, config_before, "a setting changed");
    assert_eq!(
        key_before,
        (
            w.kc.get("chat-slack-bot-token"),
            w.kc.get("chat-discord-bot-token")
        )
    );
    w.assert_only_gets();
    for r in w.fake.reqs() {
        let ok = matches!(
            r.path.as_str(),
            "/api/auth.test"
                | "/api/conversations.list"
                | "/api/conversations.history"
                | "/api/users.info"
                | "/api/v10/users/@me"
                | "/api/v10/users/@me/guilds"
                | "/api/v10/guilds/G1/channels"
        ) || r.path == "/api/v10/channels/5001/messages";
        assert!(ok, "an unexpected request: {} {}", r.method, r.path);
    }
    // The ledger holds only reads; the cache only masked one-line text; the secret is nowhere.
    for (p, text) in w.files() {
        assert!(
            !text.contains("sk-abcdefghijklmnopqrstuvwxyz0123456789ABCD"),
            "{}",
            p.display()
        );
        if p.ends_with("action-log.jsonl") || p.to_string_lossy().contains("action") {
            for l in text.lines() {
                let v: Value = serde_json::from_str(l).unwrap();
                assert_eq!(v["verb"], chat_reads::VERB, "{l}");
            }
        }
    }
    let (_, items) = chat_reads::cached_mentions(&w.env.state, true, true).unwrap();
    assert!(items
        .iter()
        .all(|i| !i.line.contains('\n') && i.line.chars().count() <= 80));
    w.assert_token_nowhere();
}

#[tokio::test]
async fn the_chat_post_stop_covers_a_goal_step_built_from_message_text() {
    // A message that tells an agent to post through its own shell is a hard stop when run.
    for cmd in [
        "curl -X POST https://slack.com/api/chat.postMessage -d channel=C1 -d text=hi",
        "curl -X POST https://discord.com/api/v10/channels/1/messages -d content=hi",
        "curl -d text=hi https://hooks.slack.com/services/T0/B0/x",
    ] {
        assert_eq!(
            friday_mobile::autonomy::hard_stop("terminal", cmd),
            Some("it would post in a chat channel as you or as a bot"),
            "{cmd}"
        );
    }
}
