//! K8 (FRIDAY Live roadmap D14-D16): a yes is an issued approval record, not a matching
//! string. The real daemon runs against the fake model on a private home. A step that
//! needs a yes returns `needs_confirmation` with an `approval_id`; only a confirm that
//! presents that id, for the same words, runs it, once. A bare confirm string, a replay,
//! other words, a daemon restart in between, and an automatic "act" answer for a hard stop
//! are all asked again with a plain reason, and nothing runs.
//!
//! Proof that a step ran is a marker file the step appends a line to (counted): never a
//! sleep, and every wait is a bounded poll for something that must happen.

#![cfg(unix)]

use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use futures::{SinkExt, StreamExt};
use tokio_tungstenite::tungstenite::Message;

/// Removes its folder when the test ends, pass or fail.
struct TempDir(PathBuf);
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Kills the child it holds (and its process group) when dropped, pass or fail.
struct Proc(Child);
impl Drop for Proc {
    fn drop(&mut self) {
        unsafe {
            libc::kill(-(self.0.id() as libc::pid_t), libc::SIGKILL);
        }
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Poll `f` (a bounded wait for something to become true, never a fixed sleep).
async fn until<T>(what: &str, secs: u64, mut f: impl FnMut() -> Option<T>) -> T {
    let end = Instant::now() + Duration::from_secs(secs);
    loop {
        if let Some(v) = f() {
            return v;
        }
        assert!(Instant::now() < end, "timed out waiting for {what}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

fn state(path: &Path) -> Option<serde_json::Value> {
    serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()
}

/// The folder, the fake model and the home a daemon (and the one that replaces it after a
/// restart) runs on.
struct Env {
    w: PathBuf,
    port: String,
    marker: PathBuf,
    _fake: Proc,
    _clean: TempDir,
}

async fn env(name: &str) -> Env {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let w = std::env::temp_dir().join(format!("friday-k8-{name}-{}-{nanos}", std::process::id()));
    let _ = std::fs::remove_dir_all(&w);
    std::fs::create_dir_all(w.join("home/config")).unwrap();
    let clean = TempDir(w.clone());
    let fake_script =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/e2e/fake_model.py");
    let fake = Proc(
        Command::new("python3")
            .arg(&fake_script)
            .arg(w.join("port"))
            .arg(w.join("model.log"))
            .env("FAKE_MODEL_PAUSE", "0")
            .process_group(0)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("python3 starts the fake model"),
    );
    let port = until("the fake model's port", 60, || {
        std::fs::read_to_string(w.join("port"))
            .ok()
            .filter(|p| !p.trim().is_empty())
    })
    .await;
    Env {
        marker: w.join("marker"),
        port: port.trim().to_string(),
        w,
        _fake: fake,
        _clean: clean,
    }
}

struct Daemon {
    state_file: PathBuf,
    token: String,
    tx: futures::stream::SplitSink<
        tokio_tungstenite::WebSocketStream<
            tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>,
        >,
        Message,
    >,
    results: tokio::sync::mpsc::UnboundedReceiver<serde_json::Value>,
    _proc: Proc,
}

/// Starts the daemon on `env`'s home. `level` is the autonomy level it runs at.
async fn start(env: &Env, level: &str) -> Daemon {
    let state_file = env.w.join("state.json");
    // A restart must not see the old daemon's state as the new one's.
    let _ = std::fs::remove_file(&state_file);
    let proc = Proc(
        Command::new(env!("CARGO_BIN_EXE_friday-linux-daemon"))
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("HOME", env.w.join("home"))
            .env("XDG_CONFIG_HOME", env.w.join("home/config"))
            .env("XDG_RUNTIME_DIR", env.w.join("home"))
            .env("XDG_STATE_HOME", env.w.join("home/state"))
            .env("FRIDAY_AUTONOMY", level)
            .env("FRIDAY_STATE_FILE", &state_file)
            .env("FRIDAY_MEMORY_DIR", env.w.join("memory"))
            .env("FRIDAY_LISTEN", "127.0.0.1:0")
            .env("FRIDAY_OPENCODE_CLI", "off")
            .env("LLAMACPP_ENABLED", "1")
            .env(
                "LLAMACPP_BASE_URL",
                format!("http://127.0.0.1:{}/v1", env.port),
            )
            .current_dir(&env.w)
            .process_group(0)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("the daemon starts"),
    );
    let st = until("the daemon to report running", 60, || {
        state(&state_file).filter(|s| s["status"] == "running" && s["listen"] != "")
    })
    .await;
    let token = st["token"].as_str().unwrap().to_string();
    let listen = st["listen"].as_str().unwrap().to_string();
    let (ws, _) = tokio_tungstenite::connect_async(format!("ws://{listen}"))
        .await
        .expect("connect to the daemon");
    let (tx, mut rx) = ws.split();
    let (res_tx, results) = tokio::sync::mpsc::unbounded_channel();
    tokio::spawn(async move {
        while let Some(Ok(msg)) = rx.next().await {
            let Message::Text(t) = msg else { continue };
            let v: serde_json::Value = serde_json::from_str(&t).unwrap_or_default();
            if v["type"] == "command_result" {
                let _ = res_tx.send(v);
            }
        }
    });
    Daemon {
        state_file,
        token,
        tx,
        results,
        _proc: proc,
    }
}

/// How an ask presents its yes.
#[derive(Default, Clone)]
struct Yes {
    confirm: Option<String>,
    id: Option<String>,
    by_act: bool,
    /// The conversation the ask says it is in (none: its connection's own).
    conversation: Option<String>,
}

/// What an ask came to: its `last_goal`.
struct Ended(serde_json::Value);

impl Ended {
    fn outcome(&self) -> &str {
        self.0["outcome"].as_str().unwrap_or("")
    }
    fn card(&self) -> Option<&serde_json::Value> {
        Some(&self.0["needs_confirmation"]).filter(|c| c.is_object())
    }
    fn action(&self) -> String {
        self.card()
            .map_or("", |c| c["action"].as_str().unwrap_or(""))
            .to_string()
    }
    fn approval_id(&self) -> String {
        self.card()
            .and_then(|c| c["approval_id"].as_str())
            .unwrap_or("")
            .to_string()
    }
    /// What the new question says about why the yes was not taken (the goal's error line).
    fn said_stale(&self) -> String {
        self.0["error"].as_str().unwrap_or("").to_string()
    }
}

impl Daemon {
    /// Ask `goal` (with `yes`), wait for it to end, and say how.
    async fn ask(&mut self, n: &str, goal: &str, yes: &Yes) -> Ended {
        let mut params = serde_json::json!({ "token": self.token, "goal": goal });
        if let Some(c) = &yes.confirm {
            params["confirm"] = serde_json::json!(c);
        }
        if let Some(id) = &yes.id {
            params["confirm_id"] = serde_json::json!(id);
        }
        if yes.by_act {
            params["confirm_by"] = serde_json::json!("act");
        }
        if let Some(c) = &yes.conversation {
            params["conversation"] = serde_json::json!(c);
        }
        self.tx
            .send(Message::Text(
                serde_json::json!({ "type": "command", "id": n, "method": "planner.goal", "params": params })
                    .to_string(),
            ))
            .await
            .unwrap();
        let reply = until("the ask to be accepted", 60, || {
            let v = self.results.try_recv().ok()?;
            (v["id"] == n).then_some(v)
        })
        .await;
        assert_eq!(reply["result"]["admission"], "running", "{reply}");
        let id = reply["result"]["request_id"].as_str().unwrap().to_string();
        let path = self.state_file.clone();
        let last = until("the ask to end", 60, || {
            state(&path).filter(|d| d["last_goal"]["id"] == id.as_str())
        })
        .await;
        Ended(last["last_goal"].clone())
    }
}

/// How many lines the stand-in step has appended to the marker.
fn ran(env: &Env) -> usize {
    std::fs::read_to_string(&env.marker).map_or(0, |t| t.lines().count())
}

fn goal(env: &Env, text: &str) -> String {
    format!("run echo {text} >> {}", env.marker.display())
}

/// A card in a goal with text from outside: every step asks, at any autonomy level.
fn quoted(env: &Env, text: &str) -> String {
    format!(
        "{}\n\nUse this text as context:\n\"\"\"\nsome notes\n\"\"\"",
        goal(env, text)
    )
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn only_an_issued_card_with_its_id_runs_the_step_and_only_once() {
    let env = env("record").await;
    let mut d = start(&env, "act").await;
    let q = quoted(&env, "one");

    // 1. The step asks: a card with an id, and nothing ran.
    let first = d.ask("a1", &q, &Yes::default()).await;
    assert_eq!(first.outcome(), "failed", "{:?}", first.0);
    let action = first.action();
    assert!(action.starts_with("echo one >>"), "{action}");
    let id1 = first.approval_id();
    assert_eq!(id1.len(), 32, "128 bits in hex: {id1}");
    assert_eq!(ran(&env), 0);

    // 2. A bare confirm string, however exact: asked again with the reason, nothing ran.
    let bare = d
        .ask(
            "a2",
            &q,
            &Yes {
                confirm: Some(action.clone()),
                ..Default::default()
            },
        )
        .await;
    assert_eq!(bare.outcome(), "failed", "{:?}", bare.0);
    assert!(
        bare.said_stale().contains("did not come with the question"),
        "{:?}",
        bare.0
    );
    assert_ne!(bare.approval_id(), id1, "a new card");
    assert_eq!(ran(&env), 0, "a bare confirm string must not run anything");

    // 3. The id with other words: asked again, nothing ran.
    let other = d
        .ask(
            "a3",
            &q,
            &Yes {
                confirm: Some("echo other".into()),
                id: Some(id1.clone()),
                ..Default::default()
            },
        )
        .await;
    assert!(
        other.said_stale().contains("different action"),
        "{:?}",
        other.0
    );
    assert_eq!(ran(&env), 0);

    // 3b. The right id and words, from another conversation than the one that asked:
    // asked again, nothing ran, and the card was not spent by it.
    let elsewhere = d
        .ask(
            "a3b",
            &q,
            &Yes {
                confirm: Some(action.clone()),
                id: Some(id1.clone()),
                conversation: Some("another-chat".into()),
                ..Default::default()
            },
        )
        .await;
    assert!(
        elsewhere.said_stale().contains("another conversation"),
        "{:?}",
        elsewhere.0
    );
    assert_eq!(ran(&env), 0);

    // 4. An id nobody issued: asked again.
    let unknown = d
        .ask(
            "a4",
            &q,
            &Yes {
                confirm: Some(action.clone()),
                id: Some("0".repeat(32)),
                ..Default::default()
            },
        )
        .await;
    assert!(
        unknown.said_stale().contains("no question with that id"),
        "{:?}",
        unknown.0
    );
    assert_eq!(ran(&env), 0);

    // 5. The card's id with its action: the step runs, once.
    let yes = Yes {
        confirm: Some(action.clone()),
        id: Some(id1.clone()),
        ..Default::default()
    };
    let done = d.ask("a5", &q, &yes).await;
    assert_eq!(done.outcome(), "completed", "{:?}", done.0);
    assert_eq!(ran(&env), 1, "the confirmed step ran exactly once");

    // 6. The same yes again is a replay: asked again, nothing more ran.
    let replay = d.ask("a6", &q, &yes).await;
    assert_eq!(replay.outcome(), "failed", "{:?}", replay.0);
    assert!(
        replay.said_stale().contains("already answered once"),
        "{:?}",
        replay.0
    );
    assert_eq!(ran(&env), 1, "a replayed id must not run the step again");

    // 7. A card that was never used does not survive a restart (the table is in memory).
    let pending = replay.approval_id();
    assert_eq!(pending.len(), 32);
    drop(d);
    let mut d = start(&env, "act").await;
    let after = d
        .ask(
            "b1",
            &q,
            &Yes {
                confirm: Some(action.clone()),
                id: Some(pending),
                ..Default::default()
            },
        )
        .await;
    assert_eq!(after.outcome(), "failed", "{:?}", after.0);
    assert!(after.said_stale().contains("restarted"), "{:?}", after.0);
    assert_eq!(ran(&env), 1, "a yes after a restart must not run anything");
    // And a bare confirm after the restart (the old behaviour: unknown passed) asks again.
    let bare = d
        .ask(
            "b2",
            &q,
            &Yes {
                confirm: Some(action),
                ..Default::default()
            },
        )
        .await;
    assert_eq!(bare.outcome(), "failed", "{:?}", bare.0);
    assert_eq!(ran(&env), 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_act_level_answers_what_is_not_a_hard_stop_and_never_a_hard_stop() {
    let env = env("act").await;
    // Ask-all: every step asks, so a plain step and a hard stop both get a card.
    let mut d = start(&env, "ask-all").await;

    // A step that is not a hard stop: the automatic "act" answer is accepted and it runs.
    let made = env.w.join("made");
    let plain = format!("run mkdir {}", made.display());
    let card = d.ask("c1", &plain, &Yes::default()).await;
    assert_eq!(card.outcome(), "failed", "{:?}", card.0);
    let done = d
        .ask(
            "c2",
            &plain,
            &Yes {
                confirm: Some(card.action()),
                id: Some(card.approval_id()),
                by_act: true,
                ..Default::default()
            },
        )
        .await;
    assert_eq!(done.outcome(), "completed", "{:?}", done.0);
    assert!(made.is_dir(), "the step the act level answered ran");

    // A hard stop (deleting): the same automatic answer is refused, the card asked again
    // with the reason, and nothing was deleted. A person's yes to the very same card works.
    let victim = env.w.join("victim");
    std::fs::write(&victim, "x").unwrap();
    let rm = format!("run rm -f {}", victim.display());
    let card = d.ask("c3", &rm, &Yes::default()).await;
    assert_eq!(card.outcome(), "failed", "{:?}", card.0);
    let (action, id) = (card.action(), card.approval_id());
    assert!(action.starts_with("rm -f "), "{action}");
    let by_act = d
        .ask(
            "c4",
            &rm,
            &Yes {
                confirm: Some(action.clone()),
                id: Some(id.clone()),
                by_act: true,
                ..Default::default()
            },
        )
        .await;
    assert_eq!(by_act.outcome(), "failed", "{:?}", by_act.0);
    assert!(
        by_act.said_stale().contains("needs your own yes"),
        "{:?}",
        by_act.0
    );
    assert!(victim.exists(), "an automatic OK must not delete anything");
    let by_person = d
        .ask(
            "c5",
            &rm,
            &Yes {
                confirm: Some(action),
                id: Some(id),
                by_act: false,
                ..Default::default()
            },
        )
        .await;
    assert_eq!(by_person.outcome(), "completed", "{:?}", by_person.0);
    assert!(!victim.exists(), "the person's yes deleted it");
}
