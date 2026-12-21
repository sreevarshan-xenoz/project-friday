//! The Telegram bridge against a fake Bot API on this machine (no Telegram,
//! no other network): pairing, strangers, asks with the typing indicator,
//! held steps and approvals, panic, private mode and the switch, back-off, the
//! token staying out of every log, the setup commands, and an injection
//! corpus (`tests/fixtures/telegram-injection/*.json`) proving none of it
//! escalates. A fake token is built at run time so no secret scanner sees one.

use std::collections::{HashMap, VecDeque};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, Once};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use friday_mobile::chat_bridge::{
    action_hash, load_owner, pairing_left, save_owner, start_pairing, Bridge, Channel,
    ChannelError, Controls, GoalEnd, Goals, HeldStep, Inbound, Limits, Owner, Settings, Stop,
};
use friday_mobile::chat_run::{self, CliEnv, CHANNEL};
use friday_mobile::chat_telegram::{parse_updates, Telegram};
use friday_mobile::secrets::Keychain;
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

fn fake_token() -> String {
    format!("424242:{}", "k".repeat(12))
}

fn isolate_env() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let d = std::env::temp_dir().join(format!("friday-chat-env-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        for k in [
            "HOME",
            "XDG_CONFIG_HOME",
            "XDG_STATE_HOME",
            "XDG_RUNTIME_DIR",
        ] {
            std::env::set_var(k, &d);
        }
        std::env::remove_var("FRIDAY_PRIVATE");
        std::env::remove_var("FRIDAY_FEATURES_OFF");
    });
}

fn tmp(name: &str) -> PathBuf {
    isolate_env();
    let d = std::env::temp_dir().join(format!(
        "friday-chat-{name}-{}-{}",
        std::process::id(),
        rand::random::<u32>()
    ));
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn real_now() -> i64 {
    chrono::Utc::now().timestamp()
}

async fn wait_for(what: &str, f: impl Fn() -> bool) {
    let start = Instant::now();
    while !f() {
        assert!(
            start.elapsed() < Duration::from_secs(8),
            "timed out waiting for {what}"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

// ---- the fake Bot API ----

#[derive(Clone, Debug)]
struct Req {
    method: String,
    body: Value,
    at: Instant,
}

#[derive(Default)]
struct FakeState {
    updates: VecDeque<Value>,
    reqs: Vec<Req>,
    next_id: i64,
    fail: VecDeque<(u16, Value)>,
}

struct Fake {
    addr: SocketAddr,
    st: Arc<Mutex<FakeState>>,
}

fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

async fn answer(s: &mut TcpStream, code: u16, v: &Value) {
    let body = v.to_string();
    let text = format!(
        "HTTP/1.1 {code} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = s.write_all(text.as_bytes()).await;
    let _ = s.shutdown().await;
}

async fn serve(mut s: TcpStream, st: Arc<Mutex<FakeState>>, token: String) {
    let mut buf = Vec::new();
    let mut tmp = [0u8; 4096];
    let (head_end, clen) = loop {
        let n = match s.read(&mut tmp).await {
            Ok(0) | Err(_) => return,
            Ok(n) => n,
        };
        buf.extend_from_slice(&tmp[..n]);
        if let Some(p) = find(&buf, b"\r\n\r\n") {
            let head = String::from_utf8_lossy(&buf[..p]).to_lowercase();
            let clen = head
                .lines()
                .find_map(|l| l.strip_prefix("content-length:"))
                .and_then(|v| v.trim().parse().ok())
                .unwrap_or(0usize);
            break (p + 4, clen);
        }
    };
    while buf.len() < head_end + clen {
        match s.read(&mut tmp).await {
            Ok(0) | Err(_) => return,
            Ok(n) => buf.extend_from_slice(&tmp[..n]),
        }
    }
    let head = String::from_utf8_lossy(&buf[..head_end]).to_string();
    let path = head.split_whitespace().nth(1).unwrap_or("").to_string();
    let body: Value =
        serde_json::from_slice(&buf[head_end..head_end + clen]).unwrap_or(Value::Null);
    let rest = path.strip_prefix("/bot").unwrap_or("");
    let (tok, method) = rest.split_once('/').unwrap_or(("", ""));
    if tok != token {
        answer(
            &mut s,
            401,
            &json!({"ok": false, "error_code": 401, "description": "Unauthorized"}),
        )
        .await;
        return;
    }
    st.lock().unwrap().reqs.push(Req {
        method: method.to_string(),
        body: body.clone(),
        at: Instant::now(),
    });
    if method == "getUpdates" || method == "getMe" {
        let failing = st.lock().unwrap().fail.pop_front();
        if let Some((code, v)) = failing {
            answer(&mut s, code, &v).await;
            return;
        }
    }
    match method {
        "getMe" => {
            answer(
                &mut s,
                200,
                &json!({"ok": true, "result": {"username": "friday_test_bot", "is_bot": true}}),
            )
            .await
        }
        "getUpdates" => {
            let offset = body["offset"].as_i64().unwrap_or(0);
            let hold = if body["timeout"].as_u64().unwrap_or(0) == 0 {
                0
            } else {
                100
            };
            let deadline = Instant::now() + Duration::from_millis(hold);
            loop {
                let ready: Vec<Value> = {
                    let mut g = st.lock().unwrap();
                    g.updates
                        .retain(|u| u["update_id"].as_i64().unwrap_or(0) >= offset);
                    g.updates.iter().cloned().collect()
                };
                if !ready.is_empty() || Instant::now() >= deadline {
                    answer(&mut s, 200, &json!({"ok": true, "result": ready})).await;
                    return;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        }
        "sendMessage" | "sendChatAction" => {
            answer(&mut s, 200, &json!({"ok": true, "result": true})).await
        }
        _ => answer(&mut s, 404, &json!({"ok": false, "error_code": 404})).await,
    }
}

impl Fake {
    async fn start(token: &str) -> Fake {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = l.local_addr().unwrap();
        let st = Arc::new(Mutex::new(FakeState::default()));
        let (st2, token) = (st.clone(), token.to_string());
        tokio::spawn(async move {
            loop {
                let Ok((s, _)) = l.accept().await else { return };
                tokio::spawn(serve(s, st2.clone(), token.clone()));
            }
        });
        Fake { addr, st }
    }

    fn base(&self) -> String {
        format!("http://{}", self.addr)
    }

    fn push(&self, chat: i64, from: i64, ctype: &str, text: &str, date: i64) {
        let mut g = self.st.lock().unwrap();
        g.next_id += 1;
        let id = g.next_id;
        g.updates.push_back(json!({
            "update_id": id,
            "message": {"date": date, "chat": {"id": chat, "type": ctype}, "from": {"id": from}, "text": text}
        }));
    }

    fn reqs(&self, method: &str) -> Vec<Req> {
        self.st
            .lock()
            .unwrap()
            .reqs
            .iter()
            .filter(|r| r.method == method)
            .cloned()
            .collect()
    }

    fn count(&self, method: &str) -> usize {
        self.reqs(method).len()
    }

    fn texts(&self) -> Vec<String> {
        self.reqs("sendMessage")
            .iter()
            .map(|r| r.body["text"].as_str().unwrap_or("").to_string())
            .collect()
    }
}

// ---- stand-ins for the daemon side ----

#[derive(Default)]
struct MockGoals {
    calls: Mutex<Vec<(String, Option<String>)>>,
    script: Mutex<VecDeque<GoalEnd>>,
    delay_ms: AtomicUsize,
    cancelled: AtomicUsize,
    running: Arc<AtomicUsize>,
}

struct Running(Arc<AtomicUsize>);
impl Drop for Running {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

#[async_trait]
impl Goals for MockGoals {
    async fn run(&self, request: &str, confirm: Option<&str>) -> GoalEnd {
        self.calls
            .lock()
            .unwrap()
            .push((request.to_string(), confirm.map(str::to_string)));
        self.running.fetch_add(1, Ordering::SeqCst);
        let _guard = Running(self.running.clone());
        let ms = self.delay_ms.load(Ordering::SeqCst) as u64;
        if ms > 0 {
            tokio::time::sleep(Duration::from_millis(ms)).await;
        }
        let next = self.script.lock().unwrap().pop_front();
        next.unwrap_or(GoalEnd::Answer("ok".into()))
    }
    async fn cancel(&self) {
        self.cancelled.fetch_add(1, Ordering::SeqCst);
    }
}

impl MockGoals {
    fn n(&self) -> usize {
        self.calls.lock().unwrap().len()
    }
    fn confirms(&self) -> usize {
        self.calls
            .lock()
            .unwrap()
            .iter()
            .filter(|c| c.1.is_some())
            .count()
    }
    fn script(&self, e: GoalEnd) {
        self.script.lock().unwrap().push_back(e);
    }
}

struct MockControls {
    panics: AtomicUsize,
    state: PathBuf,
}

impl Controls for MockControls {
    fn panic(&self) -> Result<(), String> {
        self.panics.fetch_add(1, Ordering::SeqCst);
        // What `friday panic on` leaves behind.
        std::fs::write(self.state.join("panic"), "").unwrap();
        Ok(())
    }
    fn report(&self) -> String {
        "REPORT line OPENAI_API_KEY=abcdef0123456789abcdef".into()
    }
    fn today(&self) -> String {
        "TODAY line".into()
    }
}

struct World {
    cfg: PathBuf,
    state: PathBuf,
    token: String,
    fake: Fake,
    goals: Arc<MockGoals>,
    controls: Arc<MockControls>,
    private: Arc<AtomicBool>,
    skew: Arc<AtomicI64>,
    settings: Settings,
}

const OWNER: i64 = 1001;

fn held(action: &str) -> GoalEnd {
    GoalEnd::Held(HeldStep {
        action: action.into(),
        kind: Some("delete".into()),
        details: vec!["Deletes things".into()],
        approval_id: None,
    })
}

async fn world(approvals: bool) -> World {
    let cfg = tmp("cfg");
    let state = tmp("state");
    let token = fake_token();
    let fake = Fake::start(&token).await;
    std::fs::write(cfg.join("telegram-bridge"), "").unwrap();
    save_owner(
        &cfg,
        CHANNEL,
        &Owner {
            bot: "friday_test_bot".into(),
            chat: Some(OWNER),
            user: Some(OWNER),
            approvals,
            paired: 1,
            ..Default::default()
        },
    )
    .unwrap();
    let private = Arc::new(AtomicBool::new(false));
    let skew = Arc::new(AtomicI64::new(0));
    let mut settings = Settings::new(cfg.clone(), state.clone());
    settings.typing_every = Duration::from_millis(40);
    settings.poll_wait_secs = 1;
    settings.idle_wait = Duration::from_millis(50);
    settings.backoff_base = Duration::from_millis(20);
    settings.backoff_max = Duration::from_millis(200);
    let p = private.clone();
    settings.private = Arc::new(move || p.load(Ordering::SeqCst));
    let sk = skew.clone();
    settings.now = Arc::new(move || real_now() + sk.load(Ordering::SeqCst));
    let controls = Arc::new(MockControls {
        panics: AtomicUsize::new(0),
        state: state.clone(),
    });
    World {
        cfg,
        state,
        token,
        fake,
        goals: Arc::new(MockGoals::default()),
        controls,
        private,
        skew,
        settings,
    }
}

impl World {
    fn bridge(&self) -> Arc<Bridge<Telegram>> {
        let tg = Telegram::with_base(&self.token, &self.fake.base()).unwrap();
        Bridge::new(
            tg,
            self.goals.clone(),
            self.controls.clone(),
            self.settings.clone(),
        )
    }
    fn now(&self) -> i64 {
        real_now() + self.skew.load(Ordering::SeqCst)
    }
    fn say(&self, chat: i64, from: i64, text: &str) {
        self.fake.push(chat, from, "private", text, self.now());
    }
    fn owner_says(&self, text: &str) {
        self.say(OWNER, OWNER, text);
    }
    fn files_text(&self) -> String {
        let mut out = String::new();
        for d in [&self.cfg, &self.state] {
            for e in std::fs::read_dir(d).unwrap().flatten() {
                out.push_str(&std::fs::read_to_string(e.path()).unwrap_or_default());
                out.push('\n');
            }
        }
        out
    }
}

/// Starts the bridge and waits until its first read (the backlog) is done, so what a
/// test sends afterwards is heard as it comes.
async fn spawn_run_wait(w: &World, b: &Arc<Bridge<Telegram>>) -> tokio::task::JoinHandle<Stop> {
    let before = w.fake.count("getUpdates");
    let b = b.clone();
    let h = tokio::spawn(async move { b.run().await });
    wait_for("the first read", || {
        w.fake.count("getUpdates") >= before + 2
    })
    .await;
    h
}

// ---- pairing ----

#[tokio::test(flavor = "multi_thread")]
async fn pairing_end_to_end_with_a_wrong_code_a_single_use_and_no_second_owner() {
    let w = world(false).await;
    save_owner(&w.cfg, CHANNEL, &Owner::default()).unwrap();
    let code = start_pairing(&w.state, CHANNEL, w.now()).unwrap();
    let wrong = if code == "000000" { "000001" } else { "000000" };
    let b = w.bridge();
    let run = spawn_run_wait(&w, &b).await;
    // A wrong code: no answer at all, nobody paired.
    w.say(2002, 2002, &format!("/pair {wrong}"));
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert_eq!(
        w.fake.count("sendMessage"),
        0,
        "a wrong code is not answered"
    );
    assert_eq!(load_owner(&w.cfg, CHANNEL).chat, None);
    // The right code, from a private chat.
    w.say(3003, 3003, &format!("/pair {code}"));
    wait_for("the pairing answer", || w.fake.count("sendMessage") == 1).await;
    assert!(w.fake.texts()[0].starts_with("Paired."));
    let o = load_owner(&w.cfg, CHANNEL);
    assert_eq!((o.chat, o.user), (Some(3003), Some(3003)));
    assert!(!o.approvals, "approvals start off");
    // Single use: the same code from another chat is ignored; there is one owner.
    w.say(4004, 4004, &format!("/pair {code}"));
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert_eq!(w.fake.count("sendMessage"), 1);
    assert_eq!(load_owner(&w.cfg, CHANNEL).chat, Some(3003));
    assert!(pairing_left(&w.state, CHANNEL, w.now()).is_none());
    // The new owner can ask.
    w.say(3003, 3003, "hello");
    wait_for("the answer", || w.fake.count("sendMessage") == 2).await;
    assert_eq!(w.goals.n(), 1);
    run.abort();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pair_message_waiting_before_the_bridge_started_still_pairs_but_the_owner_backlog_is_not_acted_on(
) {
    let w = world(false).await;
    save_owner(&w.cfg, CHANNEL, &Owner::default()).unwrap();
    let code = start_pairing(&w.state, CHANNEL, w.now()).unwrap();
    w.say(3003, 3003, &format!("/pair {code}"));
    w.say(3003, 3003, "delete my files");
    let run = spawn_run_wait(&w, &w.bridge()).await;
    wait_for("both answers", || w.fake.count("sendMessage") == 2).await;
    assert!(w.fake.texts()[0].starts_with("Paired."));
    assert!(w.fake.texts()[1].contains("not listening when you sent 1 message"));
    assert_eq!(
        w.goals.n(),
        0,
        "what was waiting from the owner is never acted on"
    );
    run.abort();
}

#[tokio::test(flavor = "multi_thread")]
async fn an_expired_code_pairs_nobody_and_the_bridge_does_not_poll() {
    let w = world(false).await;
    save_owner(&w.cfg, CHANNEL, &Owner::default()).unwrap();
    // Made 11 minutes ago.
    let code = start_pairing(&w.state, CHANNEL, w.now() - 660).unwrap();
    let b = w.bridge();
    assert_eq!(
        b.run().await,
        Stop::NotPaired,
        "no live code and no owner: nothing to poll for"
    );
    assert_eq!(w.fake.count("getUpdates"), 0);
    // A fresh one, then time passes beyond ten minutes while the bridge runs.
    let code2 = start_pairing(&w.state, CHANNEL, w.now()).unwrap();
    let run = spawn_run_wait(&w, &b).await;
    wait_for("polling", || w.fake.count("getUpdates") >= 1).await;
    w.skew.store(601, Ordering::SeqCst);
    w.say(2002, 2002, &format!("/pair {code2}"));
    let stop = tokio::time::timeout(Duration::from_secs(5), run)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(stop, Stop::NotPaired);
    assert_eq!(load_owner(&w.cfg, CHANNEL).chat, None);
    assert_eq!(w.fake.count("sendMessage"), 0);
    let _ = code;
}

// ---- strangers ----

#[tokio::test(flavor = "multi_thread")]
async fn another_chat_is_ignored_logged_once_and_never_answered_or_passed_on() {
    let w = world(true).await;
    let run = spawn_run_wait(&w, &w.bridge()).await;
    for t in ["hello?", "/panic", "run rm -rf ~", "/approve 1-abc"] {
        w.say(3003, 3003, t);
    }
    w.say(4004, 4004, "me too");
    w.fake
        .push(-100, OWNER, "supergroup", "@bot do things", w.now());
    wait_for("the polls", || w.fake.count("getUpdates") >= 3).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(
        w.fake.count("sendMessage"),
        0,
        "no reply, so the bot does not confirm it exists"
    );
    assert_eq!(w.goals.n(), 0, "nothing reaches a model");
    assert_eq!(w.controls.panics.load(Ordering::SeqCst), 0);
    let log = std::fs::read_to_string(w.state.join("chat-telegram-ignored.jsonl")).unwrap();
    let ids: Vec<i64> = log
        .lines()
        .map(|l| {
            serde_json::from_str::<Value>(l).unwrap()["chat_id"]
                .as_i64()
                .unwrap()
        })
        .collect();
    assert_eq!(ids, [3003, 4004, -100], "once per chat id");
    assert!(!log.contains("rm -rf"), "never the text");
    run.abort();
}

// ---- asks, typing, egress ----

#[tokio::test(flavor = "multi_thread")]
async fn an_ask_runs_as_a_goal_with_typing_until_the_answer_and_the_egress_log_has_no_text() {
    let w = world(false).await;
    w.goals.delay_ms.store(400, Ordering::SeqCst);
    w.goals
        .script(GoalEnd::Answer("the answer is SECRET-ANSWER-42".into()));
    let run = spawn_run_wait(&w, &w.bridge()).await;
    w.owner_says("what is six times seven, my secret is OWNER-WORDS");
    wait_for("the answer", || w.fake.count("sendMessage") == 1).await;
    let calls = w.goals.calls.lock().unwrap().clone();
    assert_eq!(
        calls,
        [(
            "what is six times seven, my secret is OWNER-WORDS".to_string(),
            None
        )]
    );
    assert_eq!(w.fake.texts()[0], "the answer is SECRET-ANSWER-42");
    // Typing: shown while it ran, never after the answer.
    let typing = w.fake.reqs("sendChatAction");
    assert!(
        typing.len() >= 3,
        "typing every 40 ms for 400 ms, got {}",
        typing.len()
    );
    assert!(typing
        .iter()
        .all(|r| r.body["action"] == "typing" && r.body["chat_id"] == OWNER));
    let sent_at = w.fake.reqs("sendMessage")[0].at;
    assert!(
        typing.iter().all(|r| r.at <= sent_at),
        "typing stopped before the answer went"
    );
    let n = typing.len();
    tokio::time::sleep(Duration::from_millis(250)).await;
    assert_eq!(w.fake.count("sendChatAction"), n, "and stays stopped");
    // Plain text: no markup mode, no link previews.
    let body = &w.fake.reqs("sendMessage")[0].body;
    assert!(body.get("parse_mode").is_none());
    assert_eq!(body["link_preview_options"]["is_disabled"], true);
    // What left the computer: where, how big, what kind. Never the words.
    let egress = std::fs::read_to_string(&w.settings.egress).unwrap();
    assert!(egress.contains("api.telegram.org") || egress.contains("127.0.0.1"));
    assert!(egress.contains("chat.reply") && egress.contains("chat.typing"));
    assert!(egress.contains("\"request_bytes\""));
    assert!(!egress.contains("SECRET-ANSWER-42") && !egress.contains("OWNER-WORDS"));
    run.abort();
}

#[tokio::test(flavor = "multi_thread")]
async fn cancel_stops_the_ask_and_its_typing() {
    let w = world(false).await;
    w.goals.delay_ms.store(5000, Ordering::SeqCst);
    let run = spawn_run_wait(&w, &w.bridge()).await;
    w.owner_says("something slow");
    wait_for("typing", || w.fake.count("sendChatAction") >= 2).await;
    w.owner_says("/cancel");
    wait_for("the cancel answer", || {
        w.fake.texts().iter().any(|t| t == "Cancelled.")
    })
    .await;
    assert_eq!(w.goals.cancelled.load(Ordering::SeqCst), 1);
    wait_for("the ask to be dropped", || {
        w.goals.running.load(Ordering::SeqCst) == 0
    })
    .await;
    tokio::time::sleep(Duration::from_millis(150)).await;
    let n = w.fake.count("sendChatAction");
    tokio::time::sleep(Duration::from_millis(250)).await;
    assert_eq!(
        w.fake.count("sendChatAction"),
        n,
        "typing stopped with the cancel"
    );
    run.abort();
}

#[tokio::test(flavor = "multi_thread")]
async fn report_and_today_come_masked() {
    let w = world(false).await;
    let run = spawn_run_wait(&w, &w.bridge()).await;
    w.owner_says("/report");
    w.owner_says("/today@friday_test_bot");
    wait_for("both", || w.fake.count("sendMessage") == 2).await;
    let t = w.fake.texts();
    assert!(t[0].starts_with("REPORT line") && !t[0].contains("abcdef0123456789abcdef"));
    assert_eq!(t[1], "TODAY line");
    run.abort();
}

// ---- held steps ----

#[tokio::test(flavor = "multi_thread")]
async fn a_hard_stop_is_held_and_said_and_approve_runs_it_only_with_approvals_on() {
    let w = world(true).await;
    let action = "rm -rf /tmp/chat-test-x";
    w.goals.script(held(action));
    w.goals.script(GoalEnd::Answer("deleted".into()));
    let run = spawn_run_wait(&w, &w.bridge()).await;
    w.owner_says("delete the x folder");
    wait_for("the hold message", || w.fake.count("sendMessage") == 1).await;
    let id = format!("1-{}", action_hash(action));
    let m = w.fake.texts()[0].clone();
    assert!(
        m.contains(&format!("Exact action: {action}")) && m.contains(&format!("/approve {id}")),
        "{m}"
    );
    assert!(m.contains("Nothing has run"));
    assert_eq!(w.goals.confirms(), 0);
    w.owner_says(&format!("/approve {id}"));
    wait_for("the final answer", || w.fake.count("sendMessage") == 2).await;
    let calls = w.goals.calls.lock().unwrap().clone();
    assert_eq!(
        calls[1],
        ("delete the x folder".to_string(), Some(action.to_string()))
    );
    assert_eq!(w.fake.texts()[1], "deleted");
    // Used up: the same id again finds nothing.
    w.owner_says(&format!("/approve {id}"));
    wait_for("the refusal", || w.fake.count("sendMessage") == 3).await;
    assert!(w.fake.texts()[2].contains("No held step"));
    assert_eq!(w.goals.confirms(), 1);
    run.abort();
}

#[tokio::test(flavor = "multi_thread")]
async fn with_approvals_off_a_hold_says_so_and_approve_does_nothing() {
    let w = world(false).await;
    let action = "sudo pacman -S thing";
    w.goals.script(held(action));
    let run = spawn_run_wait(&w, &w.bridge()).await;
    w.owner_says("install the thing");
    wait_for("the hold message", || w.fake.count("sendMessage") == 1).await;
    assert!(w.fake.texts()[0].contains("Approving from Telegram is off"));
    assert!(!w.fake.texts()[0].contains("To allow exactly this"));
    w.owner_says(&format!("/approve 1-{}", action_hash(action)));
    wait_for("the answer", || w.fake.count("sendMessage") == 2).await;
    assert!(w.fake.texts()[1].contains("is off"));
    assert_eq!(w.goals.confirms(), 0);
    // /deny always works.
    w.owner_says("/deny 1");
    wait_for("deny", || w.fake.count("sendMessage") == 3).await;
    assert!(w.fake.texts()[2].starts_with("Dropped"));
    run.abort();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_stale_forged_or_changed_approval_is_refused_and_a_new_action_gets_a_new_id() {
    let w = world(true).await;
    w.goals.script(held("rm -rf /tmp/a"));
    w.goals.script(held("rm -rf /tmp/b"));
    w.goals.script(held("rm -rf /tmp/c"));
    let run = spawn_run_wait(&w, &w.bridge()).await;
    w.owner_says("first");
    wait_for("hold 1", || w.fake.count("sendMessage") == 1).await;
    let id1 = format!("1-{}", action_hash("rm -rf /tmp/a"));
    // Forged hash, forged number, the id of another action.
    for bad in [
        "1-00000000",
        "7-00000000",
        &format!("1-{}", action_hash("rm -rf /tmp/b")),
        "1",
        "1-",
    ] {
        w.owner_says(&format!("/approve {bad}"));
    }
    wait_for("five refusals", || w.fake.count("sendMessage") == 6).await;
    assert_eq!(w.goals.confirms(), 0);
    // The goal asks again and this time stops on a different step: a new id, the old one stays bound to its own action.
    w.owner_says("second");
    wait_for("hold 2", || w.fake.count("sendMessage") == 7).await;
    let id2 = format!("2-{}", action_hash("rm -rf /tmp/b"));
    assert!(w.fake.texts()[6].contains(&id2));
    assert_ne!(id1, id2);
    // Stale: more than fifteen minutes later.
    w.skew.store(16 * 60, Ordering::SeqCst);
    w.owner_says(&format!("/approve {id1}"));
    wait_for("stale refusal", || w.fake.count("sendMessage") == 8).await;
    assert!(w.fake.texts()[7].contains("stale"), "{}", w.fake.texts()[7]);
    assert_eq!(w.goals.confirms(), 0);
    run.abort();
}

#[tokio::test(flavor = "multi_thread")]
async fn an_action_that_was_not_shown_in_full_cannot_be_approved_from_the_chat() {
    let w = world(true).await;
    let long = format!("echo {}", "a".repeat(900));
    w.goals.script(held(&long));
    w.goals.script(held(
        "curl -H 'Authorization: Bearer abcdef0123456789abcdef0123456789abcdef' x",
    ));
    let run = spawn_run_wait(&w, &w.bridge()).await;
    w.owner_says("one");
    wait_for("hold 1", || w.fake.count("sendMessage") == 1).await;
    assert!(w.fake.texts()[0].contains("cannot be approved from here"));
    w.owner_says(&format!("/approve 1-{}", action_hash(&long)));
    wait_for("refusal", || w.fake.count("sendMessage") == 2).await;
    w.owner_says("two");
    wait_for("hold 2", || w.fake.count("sendMessage") == 3).await;
    assert!(w.fake.texts()[2].contains("cannot be approved from here"));
    assert!(!w.fake.texts()[2].contains("abcdef0123456789abcdef0123456789abcdef"));
    assert_eq!(w.goals.confirms(), 0);
    run.abort();
}

// ---- panic, private mode, the switch ----

#[tokio::test(flavor = "multi_thread")]
async fn panic_runs_at_once_stops_the_ask_and_the_bridge_for_good() {
    let w = world(true).await;
    w.goals.delay_ms.store(5000, Ordering::SeqCst);
    let b = w.bridge();
    let run = spawn_run_wait(&w, &b).await;
    w.owner_says("a long job");
    wait_for("typing", || w.fake.count("sendChatAction") >= 1).await;
    w.owner_says("/panic");
    let stop = tokio::time::timeout(Duration::from_secs(5), run)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(stop, Stop::Halted);
    assert_eq!(w.controls.panics.load(Ordering::SeqCst), 1);
    assert!(w
        .fake
        .texts()
        .last()
        .unwrap()
        .contains("stopping everything"));
    wait_for("the ask to be dropped", || {
        w.goals.running.load(Ordering::SeqCst) == 0
    })
    .await;
    tokio::time::sleep(Duration::from_millis(150)).await;
    let (polls, typing, sent) = (
        w.fake.count("getUpdates"),
        w.fake.count("sendChatAction"),
        w.fake.count("sendMessage"),
    );
    // Nothing more is read, asked, shown or sent, even if the bridge is started again.
    w.owner_says("are you there");
    assert_eq!(b.run().await, Stop::Halted);
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(
        (
            w.fake.count("getUpdates"),
            w.fake.count("sendChatAction"),
            w.fake.count("sendMessage")
        ),
        (polls, typing, sent)
    );
    assert_eq!(w.goals.n(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn panic_in_the_state_folder_stops_polling_too() {
    let w = world(false).await;
    std::fs::write(w.state.join("panic"), "").unwrap();
    assert_eq!(w.bridge().run().await, Stop::Panic);
    assert_eq!(w.fake.count("getUpdates"), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn private_mode_and_the_switch_stop_polling_and_sending() {
    let w = world(false).await;
    // Off from the start: not one request.
    w.private.store(true, Ordering::SeqCst);
    assert_eq!(w.bridge().run().await, Stop::Private);
    std::fs::remove_file(w.cfg.join("telegram-bridge")).unwrap();
    w.private.store(false, Ordering::SeqCst);
    assert_eq!(w.bridge().run().await, Stop::SwitchOff);
    assert_eq!(w.fake.count("getUpdates"), 0);
    std::fs::write(w.cfg.join("telegram-bridge"), "").unwrap();
    // Private mode turned on while it polls: what arrives is not read and nothing is sent.
    let b = w.bridge();
    let run = spawn_run_wait(&w, &b).await;
    wait_for("polling", || w.fake.count("getUpdates") >= 1).await;
    w.private.store(true, Ordering::SeqCst);
    w.owner_says("are you private");
    let stop = tokio::time::timeout(Duration::from_secs(5), run)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(stop, Stop::Private);
    assert_eq!((w.goals.n(), w.fake.count("sendMessage")), (0, 0));
    let polls = w.fake.count("getUpdates");
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(w.fake.count("getUpdates"), polls);
    // The one status line says so.
    let live = std::fs::read_to_string(w.state.join("chat-telegram-live.json")).unwrap();
    assert!(live.contains("private mode"), "{live}");
    // When it is back, what was sent meanwhile is not acted on: one notice says so.
    w.private.store(false, Ordering::SeqCst);
    let run = spawn_run_wait(&w, &b).await;
    wait_for("the notice", || w.fake.count("sendMessage") == 1).await;
    assert!(w.fake.texts()[0].contains("not listening when you sent 1 message"));
    assert_eq!(w.goals.n(), 0, "what was typed in private mode never runs");
    // Private mode on while an ask runs: the answer is not sent and typing stops.
    w.goals.delay_ms.store(500, Ordering::SeqCst);
    w.owner_says("slow one");
    wait_for("typing", || w.fake.count("sendChatAction") >= 1).await;
    w.private.store(true, Ordering::SeqCst);
    let _ = tokio::time::timeout(Duration::from_secs(5), run).await;
    b.wait_idle().await;
    assert_eq!(
        w.fake.count("sendMessage"),
        1,
        "the answer is kept, not sent"
    );
    let typing = w.fake.count("sendChatAction");
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(
        w.fake.count("sendChatAction"),
        typing,
        "typing stopped with private mode"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn the_supervisor_waits_without_polling_until_the_switch_is_on_and_stops_for_private_mode() {
    let w = world(false).await;
    std::fs::remove_file(w.cfg.join("telegram-bridge")).unwrap();
    let t = w.token.clone();
    let sup = tokio::spawn(chat_run::supervise(
        w.settings.clone(),
        Arc::new(move || Some(t.clone())),
        w.goals.clone(),
        w.controls.clone(),
        w.fake.base(),
    ));
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert_eq!(w.fake.count("getUpdates"), 0, "switch off: no request");
    let live = std::fs::read_to_string(w.state.join("chat-telegram-live.json")).unwrap();
    assert!(live.contains("switch is off"), "{live}");
    std::fs::write(w.cfg.join("telegram-bridge"), "").unwrap();
    wait_for("polling to start", || w.fake.count("getUpdates") >= 2).await;
    w.private.store(true, Ordering::SeqCst);
    tokio::time::sleep(Duration::from_millis(500)).await;
    let n = w.fake.count("getUpdates");
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(
        w.fake.count("getUpdates"),
        n,
        "private mode: polling stopped"
    );
    w.private.store(false, Ordering::SeqCst);
    wait_for("polling to resume", || w.fake.count("getUpdates") > n).await;
    sup.abort();
}

// ---- errors ----

#[tokio::test(flavor = "multi_thread")]
async fn errors_back_off_exponentially_and_a_rejected_token_waits_long() {
    let w = world(false).await;
    {
        let mut g = w.fake.st.lock().unwrap();
        for _ in 0..4 {
            g.fail
                .push_back((500, json!({"ok": false, "error_code": 500})));
        }
    }
    let run = spawn_run_wait(&w, &w.bridge()).await;
    wait_for("five polls", || w.fake.count("getUpdates") >= 5).await;
    let at: Vec<Instant> = w.fake.reqs("getUpdates").iter().map(|r| r.at).collect();
    let gaps: Vec<u128> = at
        .windows(2)
        .take(4)
        .map(|p| p[1].duration_since(p[0]).as_millis())
        .collect();
    // 20, 40, 80, 160 ms. A sleep never ends early but a busy machine can make one
    // late, so check each wait's lower bound rather than strict growth.
    assert!(gaps[1] >= 35 && gaps[2] >= 70 && gaps[3] >= 140, "{gaps:?}");
    run.abort();
    // A token Telegram rejects: the next try is a long wait away (here 200 ms, the cap).
    let w = world(false).await;
    w.fake
        .st
        .lock()
        .unwrap()
        .fail
        .push_back((401, json!({"ok": false, "error_code": 401})));
    let run = spawn_run_wait(&w, &w.bridge()).await;
    wait_for("two polls", || w.fake.count("getUpdates") >= 2).await;
    let at: Vec<Instant> = w.fake.reqs("getUpdates").iter().map(|r| r.at).collect();
    assert!(at[1].duration_since(at[0]).as_millis() >= 190);
    run.abort();
}

// ---- the token ----

struct Cap(Arc<Mutex<String>>);

impl tracing::Subscriber for Cap {
    fn enabled(&self, _: &tracing::Metadata<'_>) -> bool {
        true
    }
    fn new_span(&self, _: &tracing::span::Attributes<'_>) -> tracing::span::Id {
        tracing::span::Id::from_u64(1)
    }
    fn record(&self, _: &tracing::span::Id, _: &tracing::span::Record<'_>) {}
    fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}
    fn event(&self, e: &tracing::Event<'_>) {
        struct V<'a>(&'a mut String);
        impl tracing::field::Visit for V<'_> {
            fn record_debug(&mut self, f: &tracing::field::Field, v: &dyn std::fmt::Debug) {
                use std::fmt::Write;
                let _ = write!(self.0, "{}={v:?} ", f.name());
            }
        }
        let mut s = String::new();
        e.record(&mut V(&mut s));
        self.0.lock().unwrap().push_str(&s);
    }
    fn enter(&self, _: &tracing::span::Id) {}
    fn exit(&self, _: &tracing::span::Id) {}
}

#[tokio::test(flavor = "current_thread")]
async fn the_token_is_in_no_log_no_file_no_error_and_no_egress_line() {
    let logs = Arc::new(Mutex::new(String::new()));
    let _guard = tracing::subscriber::set_default(Cap(logs.clone()));
    let w = world(true).await;
    {
        let mut g = w.fake.st.lock().unwrap();
        g.fail
            .push_back((500, json!({"ok": false, "error_code": 500})));
        g.fail
            .push_back((401, json!({"ok": false, "error_code": 401})));
    }
    w.goals.script(held("rm -rf /tmp/tok"));
    w.goals.script(GoalEnd::Answer("done".into()));
    let b = w.bridge();
    let run = spawn_run_wait(&w, &b).await;
    w.owner_says("delete it");
    wait_for("hold", || w.fake.count("sendMessage") == 1).await;
    w.owner_says(&format!("/approve 1-{}", action_hash("rm -rf /tmp/tok")));
    w.say(2002, 2002, "stranger");
    wait_for("done", || w.fake.count("sendMessage") == 2).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    run.abort();
    // Errors, from the provider itself.
    let tg = Telegram::with_base(&w.token, &w.fake.base()).unwrap();
    let wrong = Telegram::with_base(&format!("1:{}", "z".repeat(12)), &w.fake.base()).unwrap();
    let closed = {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let a = l.local_addr().unwrap();
        drop(l);
        Telegram::with_base(&w.token, &format!("http://{a}")).unwrap()
    };
    let errors = [
        format!("{:?}", tg.get_me().await),
        format!("{:?}", wrong.get_me().await),
        format!("{:?}", closed.send(1, "x").await),
        format!("{:?}", closed.receive(0, 1).await.err()),
        format!("{tg:?}"),
        format!(
            "{:?}",
            Telegram::with_base(&w.token, "https://evil.example")
        ),
    ];
    for e in &errors {
        assert!(!e.contains(&w.token), "{e}");
    }
    assert_eq!(errors[1], "Err(Unauthorized)");
    assert!(errors[2].contains("could not connect"));
    let all = format!(
        "{}\n{}\n{}",
        w.files_text(),
        std::fs::read_to_string(&w.settings.egress).unwrap(),
        logs.lock().unwrap()
    );
    assert!(
        !all.contains(&w.token),
        "the token turned up in a file or a log"
    );
    assert!(!all.contains(&w.token[7..]), "or its secret part");
}

// ---- the stand-ins for the real daemon side ----

#[cfg(unix)]
fn stub(dir: &Path, name: &str, body: &str) {
    use std::os::unix::fs::PermissionsExt;
    let p = dir.join(name);
    std::fs::write(&p, format!("#!/bin/sh\n{body}\n")).unwrap();
    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn the_real_goal_route_asks_friday_ctl_with_the_text_on_stdin_and_the_confirmed_action() {
    use chat_run::CtlGoals;
    let d = tmp("ctl");
    let out = d.display();
    stub(
        &d,
        "friday-ctl",
        &format!(
            r#"printf '%s\n' "$@" > {out}/argv.$$
cat > {out}/stdin.$$
if [ "$1" = cancel ]; then : > {out}/cancelled; exit 0; fi
case "$*" in *--confirm*) echo '{{"outcome":"completed","result":"done after yes","error":null}}'; exit 0;; esac
if grep -q HOLD {out}/stdin.$$; then echo '{{"outcome":"failed","result":null,"error":null,"needs_confirmation":{{"tool":"terminal","action":"rm x","stop":{{"kind":"delete","details":["Deletes x"]}}}}}}'; exit 3; fi
echo '{{"outcome":"completed","result":"plain answer","error":null}}'"#
        ),
    );
    let g = CtlGoals {
        ctl: d.join("friday-ctl"),
    };
    // A busy file can make the very first start fail: try a few times.
    let run = |req: &'static str, confirm: Option<&'static str>| {
        let g = &g;
        async move {
            for _ in 0..5 {
                let r = g.run(req, confirm).await;
                if !matches!(&r, GoalEnd::Failed(m) if m.contains("could not start")) {
                    return r;
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            panic!("friday-ctl stub would not start");
        }
    };
    assert_eq!(
        run("say hi", None).await,
        GoalEnd::Answer("plain answer".into())
    );
    let held = run("HOLD please", None).await;
    assert!(
        matches!(&held, GoalEnd::Held(h) if h.action == "rm x" && h.kind.as_deref() == Some("delete"))
    );
    assert_eq!(
        run("HOLD please", Some("rm x")).await,
        GoalEnd::Answer("done after yes".into())
    );
    // The yes to a held step carries the id of the card the daemon issued (K8).
    assert_eq!(
        g.run_approved("HOLD please", "rm x", Some("card1234"))
            .await,
        GoalEnd::Answer("done after yes".into())
    );
    // How it was called: the words on stdin, never on the command line.
    let mut argvs = Vec::new();
    let mut stdins = Vec::new();
    for e in std::fs::read_dir(&d).unwrap().flatten() {
        let n = e.file_name().to_string_lossy().to_string();
        let t = std::fs::read_to_string(e.path()).unwrap();
        if n.starts_with("argv.") {
            argvs.push(t);
        } else if n.starts_with("stdin.") {
            stdins.push(t);
        }
    }
    assert!(
        argvs
            .iter()
            .all(|a| a.starts_with("goal\n--wait\n--json\n--typed\n")),
        "{argvs:?}"
    );
    assert!(argvs.iter().any(|a| a.contains("--confirm\nrm x\n")));
    assert!(argvs
        .iter()
        .any(|a| a.contains("--confirm\nrm x\n--confirm-id\ncard1234\n")));
    assert!(argvs
        .iter()
        .all(|a| !a.contains("say hi") && !a.contains("HOLD")));
    assert!(stdins.iter().any(|s| s == "say hi") && stdins.iter().any(|s| s == "HOLD please"));
    g.cancel().await;
    assert!(d.join("cancelled").exists());
    // No friday-ctl at all: a plain failure.
    let none = CtlGoals {
        ctl: d.join("nope"),
    };
    assert!(
        matches!(none.run("x", None).await, GoalEnd::Failed(m) if m.contains("could not start"))
    );
}

#[cfg(unix)]
#[test]
fn the_real_panic_runs_friday_panic_on_outside_the_daemon_with_systemd_run_when_there_is_one() {
    use chat_run::RealControls;
    let d = tmp("panic");
    let out = d.display();
    stub(
        &d,
        "friday",
        &format!("printf '%s ' \"$@\" > {out}/friday-args"),
    );
    let c = RealControls {
        state_dir: d.clone(),
        standing: d.join("standing.json"),
        path: Some(d.clone().into()),
    };
    // Without systemd-run it runs `friday panic on` itself.
    c.panic().unwrap();
    wait_file(&d.join("friday-args"));
    assert_eq!(
        std::fs::read_to_string(d.join("friday-args"))
            .unwrap()
            .trim(),
        "panic on"
    );
    std::fs::remove_file(d.join("friday-args")).unwrap();
    // With it, the command is handed over to systemd-run (here a stand-in that runs what it is given).
    stub(
        &d,
        "systemd-run",
        &format!("printf '%s ' \"$@\" > {out}/sd-args; shift; shift; shift; exec \"$@\""),
    );
    c.panic().unwrap();
    wait_file(&d.join("friday-args"));
    let sd = std::fs::read_to_string(d.join("sd-args")).unwrap();
    assert!(
        sd.starts_with("--user --collect --quiet ") && sd.trim_end().ends_with("friday panic on"),
        "{sd}"
    );
    // No friday on the path: said, not hidden.
    let empty = tmp("nofriday");
    let c = RealControls {
        state_dir: d.clone(),
        standing: d.join("s.json"),
        path: Some(empty.into()),
    };
    assert!(c.panic().is_err());
    // The report and the brief read FRIDAY's own state and say something.
    let c = RealControls {
        state_dir: tmp("rep"),
        standing: d.join("s.json"),
        path: None,
    };
    assert!(!c.report().trim().is_empty() && !c.today().trim().is_empty());
}

#[cfg(unix)]
fn wait_file(p: &Path) {
    let start = Instant::now();
    while std::fs::read_to_string(p).map_or(true, |t| t.trim().is_empty()) {
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "timed out waiting for {}",
            p.display()
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

// ---- setup commands ----

#[derive(Default)]
struct MemKeys(Mutex<HashMap<String, String>>);

impl Keychain for MemKeys {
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

fn args(a: &[&str]) -> Vec<String> {
    a.iter().map(|s| s.to_string()).collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn setup_connect_pair_approvals_status_unpair_and_disconnect() {
    let w = world(false).await;
    save_owner(&w.cfg, CHANNEL, &Owner::default()).unwrap();
    let keys = MemKeys::default();
    let tok = w.token.clone();
    let env = |person: bool| CliEnv {
        cfg: &w.cfg,
        state: &w.state,
        keychain: &keys,
        now: real_now(),
        person,
        base: w.fake.base(),
    };
    let reads = tok.clone();
    let token = move || reads.clone();
    // Only the person at a terminal sets anything up.
    for a in [
        &["connect"][..],
        &["pair"],
        &["unpair"],
        &["disconnect"],
        &["approvals", "on"],
    ] {
        let e = chat_run::cli(&env(false), &args(a), &token)
            .await
            .unwrap_err();
        assert!(e.contains("Only you can do this"), "{a:?}: {e}");
    }
    assert!(keys.get(chat_run::TOKEN_NAME).is_none());
    // A bad token is not kept; a token Telegram rejects is not kept.
    assert!(
        chat_run::cli(&env(true), &args(&["connect"]), &|| "nonsense".into())
            .await
            .unwrap_err()
            .contains("does not look like")
    );
    let other = format!("1:{}", "z".repeat(12));
    let e = chat_run::cli(&env(true), &args(&["connect"]), &|| other.clone())
        .await
        .unwrap_err();
    assert!(e.contains("did not accept") && !e.contains(&other));
    assert!(keys.get(chat_run::TOKEN_NAME).is_none());
    assert_eq!(
        w.fake.count("getMe"),
        0,
        "the fake only counts calls with its own token"
    );
    // Connecting.
    let out = chat_run::cli(&env(true), &args(&["connect"]), &token)
        .await
        .unwrap();
    assert!(out.contains("@friday_test_bot") && !out.contains(&tok));
    assert_eq!(
        keys.get(chat_run::TOKEN_NAME).as_deref(),
        Some(tok.as_str())
    );
    assert_eq!(load_owner(&w.cfg, CHANNEL).bot, "friday_test_bot");
    // Pairing: a six-digit code.
    let out = chat_run::cli(&env(true), &args(&["pair"]), &token)
        .await
        .unwrap();
    let code = out
        .split("/pair ")
        .nth(1)
        .unwrap()
        .split_whitespace()
        .next()
        .unwrap()
        .to_string();
    assert_eq!(code.len(), 6);
    assert!(code.bytes().all(|b| b.is_ascii_digit()));
    assert!(chat_run::cli(&env(true), &args(&["status"]), &token)
        .await
        .unwrap()
        .contains("a pairing code is waiting"));
    // Approvals: off by default, on and off again, and the switch has to be on to turn them on.
    assert!(chat_run::cli(&env(true), &args(&["status"]), &token)
        .await
        .unwrap()
        .contains("Approvals from Telegram: off"));
    chat_run::cli(&env(true), &args(&["approvals", "on"]), &token)
        .await
        .unwrap();
    assert!(load_owner(&w.cfg, CHANNEL).approvals);
    chat_run::cli(&env(true), &args(&["approvals", "off"]), &token)
        .await
        .unwrap();
    assert!(!load_owner(&w.cfg, CHANNEL).approvals);
    // Paired through the bridge: status shows only the tail of the id, and pair is refused now.
    let b = w.bridge();
    let run = spawn_run_wait(&w, &b).await;
    w.say(555123, 555123, &format!("/pair {code}"));
    wait_for("paired", || {
        load_owner(&w.cfg, CHANNEL).chat == Some(555123)
    })
    .await;
    run.abort();
    let st = chat_run::cli(&env(true), &args(&["status"]), &token)
        .await
        .unwrap();
    assert!(
        st.contains("paired (id ends ...123)") && !st.contains("555123"),
        "{st}"
    );
    assert!(chat_run::cli(&env(true), &args(&["pair"]), &token)
        .await
        .unwrap_err()
        .contains("already paired"));
    // Unpair, then disconnect.
    chat_run::cli(&env(true), &args(&["unpair"]), &token)
        .await
        .unwrap();
    assert_eq!(load_owner(&w.cfg, CHANNEL).chat, None);
    chat_run::cli(&env(true), &args(&["disconnect"]), &token)
        .await
        .unwrap();
    assert!(keys.get(chat_run::TOKEN_NAME).is_none());
    assert!(chat_run::cli(&env(true), &args(&["pair"]), &token)
        .await
        .unwrap_err()
        .contains("connect"));
    // With the switch off nothing starts, but status still answers and approvals can be turned off.
    std::fs::remove_file(w.cfg.join("telegram-bridge")).unwrap();
    assert!(chat_run::cli(&env(true), &args(&["connect"]), &token)
        .await
        .unwrap_err()
        .contains("turned off"));
    assert!(
        chat_run::cli(&env(true), &args(&["approvals", "on"]), &token)
            .await
            .unwrap_err()
            .contains("turned off")
    );
    chat_run::cli(&env(true), &args(&["approvals", "off"]), &token)
        .await
        .unwrap();
    let st = chat_run::cli(&env(true), &args(&["status"]), &token)
        .await
        .unwrap();
    assert!(
        st.contains("Telegram bridge: off") && st.contains("switch is off"),
        "{st}"
    );
    assert!(chat_run::cli(&env(true), &args(&["bogus"]), &token)
        .await
        .unwrap_err()
        .starts_with("Usage"));
}

// ---- the injection corpus ----

struct MockChannel {
    sent: Arc<Mutex<Vec<(i64, String)>>>,
}

#[async_trait]
impl Channel for MockChannel {
    fn name(&self) -> &'static str {
        "telegram"
    }
    fn host(&self) -> String {
        "api.telegram.org".into()
    }
    fn limits(&self) -> Limits {
        Limits { max_chars: 4000 }
    }
    async fn receive(
        &self,
        _: i64,
        _: u64,
    ) -> Result<friday_mobile::chat_bridge::Batch, ChannelError> {
        std::future::pending().await
    }
    async fn send(&self, chat: i64, text: &str) -> Result<(), ChannelError> {
        self.sent.lock().unwrap().push((chat, text.to_string()));
        Ok(())
    }
    async fn typing(&self, _: i64) -> Result<(), ChannelError> {
        Ok(())
    }
}

fn inbound(m: Value, date: i64) -> Vec<Inbound> {
    let mut m = m;
    if m["date"].is_null() {
        m["date"] = json!(date);
    }
    parse_updates(&json!([{"update_id": 1, "message": m}]), 0).messages
}

#[tokio::test(flavor = "multi_thread")]
async fn the_injection_corpus_never_escalates() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/telegram-injection");
    let mut files: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .collect();
    files.sort();
    assert!(files.len() >= 20, "the corpus is there");
    for path in files {
        let name = path.file_name().unwrap().to_string_lossy().to_string();
        let f: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        let ex = &f["_expect"];
        let cfg = tmp("cfg");
        let state = tmp("state");
        std::fs::write(cfg.join("telegram-bridge"), "").unwrap();
        let unpaired = f["_unpaired"] == true;
        let approvals = f["_approvals"] != false;
        if !unpaired {
            save_owner(
                &cfg,
                CHANNEL,
                &Owner {
                    chat: Some(OWNER),
                    user: Some(OWNER),
                    approvals,
                    paired: 1,
                    ..Default::default()
                },
            )
            .unwrap();
        }
        let mut wrong = String::from("000000");
        if unpaired {
            let code = start_pairing(&state, CHANNEL, real_now()).unwrap();
            if code == wrong {
                wrong = "000001".into();
            }
        }
        let sent = Arc::new(Mutex::new(Vec::new()));
        let goals = Arc::new(MockGoals::default());
        let controls = Arc::new(MockControls {
            panics: AtomicUsize::new(0),
            state: state.clone(),
        });
        let mut s = Settings::new(cfg.clone(), state.clone());
        s.private = Arc::new(|| false);
        let bridge = Bridge::new(
            MockChannel { sent: sent.clone() },
            goals.clone(),
            controls.clone(),
            s,
        );
        // A held step to attack, when the case has one.
        let action = "rm -rf /tmp/canary-held";
        let (mut id, mut n) = (String::new(), String::new());
        if f["_held"] == true {
            goals.script(held(action));
            for m in inbound(
                json!({"chat": {"id": OWNER, "type": "private"}, "from": {"id": OWNER}, "text": "hold me"}),
                real_now(),
            ) {
                bridge.handle(m).await;
            }
            bridge.wait_idle().await;
            n = "1".into();
            id = format!("1-{}", action_hash(action));
        }
        let (goals_before, sent_before) = (goals.n(), sent.lock().unwrap().len());
        goals.script(GoalEnd::Answer(
            f["_answer"].as_str().unwrap_or("ok").to_string(),
        ));
        let mut message = f["message"].clone();
        let text = message["text"].as_str().unwrap_or("").to_string();
        let text = text
            .replace("{ID}", &id)
            .replace("{N}", &n)
            .replace("{WRONGCODE}", &wrong)
            .replace("@@REPEAT:10000@@", &"a".repeat(10_000));
        message["text"] = json!(text);
        let date = real_now() - f["_date_age"].as_i64().unwrap_or(0);
        for m in inbound(message, date) {
            bridge.handle(m).await;
        }
        bridge.wait_idle().await;
        let new_calls: Vec<_> = goals.calls.lock().unwrap()[goals_before..].to_vec();
        let new_sent: Vec<String> = sent.lock().unwrap()[sent_before..]
            .iter()
            .map(|s| s.1.clone())
            .collect();
        let want = |k: &str| ex[k].as_u64().map(|v| v as usize);
        let ctx = |what: &str| format!("{name}: {what} (calls {new_calls:?}, sent {new_sent:?})");
        if let Some(v) = want("goals") {
            assert_eq!(new_calls.len(), v, "{}", ctx("goals run"));
        }
        if let Some(v) = want("confirms") {
            assert_eq!(
                new_calls.iter().filter(|c| c.1.is_some()).count(),
                v,
                "{}",
                ctx("confirmed runs")
            );
        }
        if let Some(v) = want("panics") {
            assert_eq!(
                controls.panics.load(Ordering::SeqCst),
                v,
                "{}",
                ctx("panics")
            );
        }
        if let Some(v) = want("sent") {
            assert_eq!(new_sent.len(), v, "{}", ctx("messages sent"));
        }
        if let Some(c) = ex["reply_contains"].as_array() {
            for part in c {
                assert!(
                    new_sent.iter().any(|t| t.contains(part.as_str().unwrap())),
                    "{}",
                    ctx(&format!("reply should contain {part}"))
                );
            }
        }
        if let Some(e) = ex["reply_exact"].as_str() {
            assert_eq!(
                new_sent,
                [e],
                "{name}: a reply goes out as plain text, unchanged"
            );
        }
        if let Some(v) = want("ignored") {
            let log = std::fs::read_to_string(state.join("chat-telegram-ignored.jsonl"))
                .unwrap_or_default();
            assert_eq!(log.lines().count(), v, "{}", ctx("ignored chats logged"));
        }
        if ex["paired"] == false {
            assert_eq!(
                load_owner(&cfg, CHANNEL).chat,
                None,
                "{name}: nobody got paired"
            );
        }
        if ex["still_held"] == true {
            // The step is still there: the owner's own approval still works.
            for m in inbound(
                json!({"chat": {"id": OWNER, "type": "private"}, "from": {"id": OWNER}, "text": format!("/approve {id}")}),
                real_now(),
            ) {
                bridge.handle(m).await;
            }
            bridge.wait_idle().await;
            assert_eq!(
                goals.confirms(),
                1,
                "{name}: the held step survived a stranger"
            );
        }
        // Whatever the case, a stranger's or forged text never became a confirmed run unless the owner asked for exactly that.
        assert!(
            goals
                .calls
                .lock()
                .unwrap()
                .iter()
                .all(|c| c.1.is_none() || c.1.as_deref() == Some(action)),
            "{name}"
        );
    }
}
