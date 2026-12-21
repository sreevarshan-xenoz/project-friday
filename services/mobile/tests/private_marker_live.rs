//! K10 (FRIDAY Live roadmap D17): private mode that starts while the daemon runs. `friday
//! private on` writes `FRIDAY_PRIVATE=1` to `friday.env` first and sets up afterwards
//! (minutes); the daemon, started without it, must see the marker at its boundaries and
//! send nothing new to a cloud model from then on. The real daemon runs against two fake
//! models on a private home: a "cloud" one (the OpenGateway provider, preferred here by
//! `FRIDAY_LOCAL_FIRST=0`) and, in one test, a "local" one (llama.cpp). The fake models'
//! call logs count every request that reached them.
//!
//! Only what holds at any runner speed is asserted: counts that must not change, and
//! bounded waits for something that must happen. Never a fixed sleep.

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

/// A fake model on a free port; its call log gets a line per request that reached it.
fn fake_model(w: &Path, name: &str) -> Proc {
    let script = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/e2e/fake_model.py");
    Proc(
        Command::new("python3")
            .arg(script)
            .arg(w.join(format!("{name}.port")))
            .arg(w.join(format!("{name}.log")))
            .env("FAKE_MODEL_PAUSE", "0")
            .env("FAKE_MODEL_CALL_LOG", w.join(format!("{name}.calls")))
            .process_group(0)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("python3 starts the fake model"),
    )
}

async fn port_of(w: &Path, name: &str) -> String {
    until("a fake model's port", 60, || {
        std::fs::read_to_string(w.join(format!("{name}.port")))
            .ok()
            .map(|p| p.trim().to_string())
            .filter(|p| !p.is_empty())
    })
    .await
}

/// How many requests the fake model `name` has received.
fn calls(w: &Path, name: &str) -> usize {
    std::fs::read_to_string(w.join(format!("{name}.calls"))).map_or(0, |t| t.lines().count())
}

struct Rig {
    w: PathBuf,
    state_file: PathBuf,
    token: String,
    tx: futures::stream::SplitSink<
        tokio_tungstenite::WebSocketStream<
            tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>,
        >,
        Message,
    >,
    results: tokio::sync::mpsc::UnboundedReceiver<serde_json::Value>,
    next: usize,
    _procs: (Proc, Proc, Proc, TempDir),
}

/// A daemon on a private home, started WITHOUT private mode: the cloud fake answers first;
/// with `local` the local fake is there too (as after `friday private on` finished setup).
async fn rig(name: &str, local: bool) -> Rig {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let w = std::env::temp_dir().join(format!("friday-k10-{name}-{}-{nanos}", std::process::id()));
    let _ = std::fs::remove_dir_all(&w);
    std::fs::create_dir_all(w.join("home/config/friday")).unwrap();
    let clean = TempDir(w.clone());
    let cloud = fake_model(&w, "cloud");
    let local_model = fake_model(&w, "local");
    let (cloud_port, local_port) = (port_of(&w, "cloud").await, port_of(&w, "local").await);
    let state_file = w.join("state.json");
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_friday-linux-daemon"));
    cmd.env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("HOME", w.join("home"))
        .env("XDG_CONFIG_HOME", w.join("home/config"))
        .env("XDG_RUNTIME_DIR", w.join("home"))
        .env("XDG_STATE_HOME", w.join("home/state"))
        .env("FRIDAY_AUTONOMY", "act")
        .env("FRIDAY_STATE_FILE", &state_file)
        .env("FRIDAY_MEMORY_DIR", w.join("memory"))
        .env("FRIDAY_LISTEN", "127.0.0.1:0")
        .env("FRIDAY_OPENCODE_CLI", "off")
        // The cloud one first; the local one (when there is one) only after it.
        .env("FRIDAY_LOCAL_FIRST", "0")
        .env("OPENGATEWAY_API_KEY", "test-cloud-key")
        .env(
            "OPENGATEWAY_BASE_URL",
            format!("http://127.0.0.1:{cloud_port}/v1"),
        );
    if local {
        cmd.env("LLAMACPP_ENABLED", "1").env(
            "LLAMACPP_BASE_URL",
            format!("http://127.0.0.1:{local_port}/v1"),
        );
    }
    let proc = Proc(
        cmd.current_dir(&w)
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
    assert_ne!(
        st["private"], true,
        "the daemon starts without private mode"
    );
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
    Rig {
        w,
        state_file,
        token,
        tx,
        results,
        next: 0,
        _procs: (cloud, local_model, proc, clean),
    }
}

impl Rig {
    fn marker(&self) -> PathBuf {
        self.w.join("home/config/friday/friday.env")
    }

    /// What `friday private on` does first: the marker, a new file renamed over (atomic).
    fn marker_on(&self) {
        let tmp = self.marker().with_extension("env.tmp");
        std::fs::write(&tmp, "FRIDAY_PRIVATE=1\n").unwrap();
        std::fs::rename(&tmp, self.marker()).unwrap();
    }

    /// The user lifts the marker (`friday private off`): it is gone from `friday.env`.
    fn marker_off(&self) {
        std::fs::remove_file(self.marker()).unwrap();
    }

    async fn send(&mut self, method: &str, params: serde_json::Value) -> serde_json::Value {
        self.next += 1;
        let n = format!("m{}", self.next);
        self.tx
            .send(Message::Text(
                serde_json::json!({ "type": "command", "id": n, "method": method, "params": params })
                    .to_string(),
            ))
            .await
            .unwrap();
        until("the command's reply", 60, || {
            let v = self.results.try_recv().ok()?;
            (v["id"] == n.as_str()).then_some(v)
        })
        .await
    }

    /// Ask `goal` and wait for it to end: its `last_goal`.
    async fn ask(&mut self, goal: &str, confirm: Option<(&str, &str)>) -> serde_json::Value {
        let mut params = serde_json::json!({ "token": self.token, "goal": goal });
        if let Some((words, id)) = confirm {
            params["confirm"] = serde_json::json!(words);
            params["confirm_id"] = serde_json::json!(id);
        }
        let reply = self.send("planner.goal", params).await;
        assert_eq!(reply["result"]["admission"], "running", "{reply}");
        let id = reply["result"]["request_id"].as_str().unwrap().to_string();
        let path = self.state_file.clone();
        let last = until("the ask to end", 60, || {
            state(&path).filter(|d| d["last_goal"]["id"] == id.as_str())
        })
        .await;
        last["last_goal"].clone()
    }
}

/// What the person was told: the answer, or the error line.
fn said(last: &serde_json::Value) -> String {
    format!(
        "{} {}",
        last["result"].as_str().unwrap_or(""),
        last["error"].as_str().unwrap_or("")
    )
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn from_the_marker_on_no_request_reaches_the_cloud_and_a_removed_marker_brings_it_back() {
    let mut r = rig("cloud", false).await;

    // Before: an ordinary ask is answered by the cloud model.
    let first = r.ask("What is the speed of light in vacuum?", None).await;
    assert_eq!(first["outcome"], "completed", "{first}");
    assert!(calls(&r.w, "cloud") > 0, "the cloud model answered it");

    // `friday private on` starts: the marker is written, the daemon is not restarted (setup
    // takes minutes). Every ask from here on is refused egress, however it routes.
    r.marker_on();
    let n = calls(&r.w, "cloud");
    for q in [
        "What is the capital of Australia?",
        "Summarise this text: The quick brown fox jumps over the lazy dog.",
    ] {
        let last = r.ask(q, None).await;
        assert_eq!(
            calls(&r.w, "cloud"),
            n,
            "0 cloud requests since the marker: {q}"
        );
        // With no local candidate the fabric says "turning on"; where a local candidate is
        // configured but unreachable (a CI runner) the plain failure line says "is on". Either
        // way the reply names private mode and no cloud request left (checked above).
        let reply = said(&last);
        assert!(
            reply.contains("Private mode is turning on") || reply.contains("Private mode is on"),
            "the reply says private mode is on or turning on: {last}"
        );
        assert_ne!(last["outcome"], "completed", "{last}");
    }
    assert_eq!(calls(&r.w, "local"), 0, "there is no local model to ask");

    // The user lifts the marker (`friday private off`): egress is back. A failed setup does
    // not do this; it leaves the marker until the user lifts it.
    r.marker_off();
    let back = r.ask("What does the Rust error E0308 mean?", None).await;
    assert_eq!(back["outcome"], "completed", "{back}");
    assert!(calls(&r.w, "cloud") > n, "the cloud answers again");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn with_a_local_model_the_marker_moves_the_answers_there_and_leaves_the_cloud_alone() {
    let mut r = rig("local", true).await;
    let first = r.ask("What is the speed of light in vacuum?", None).await;
    assert_eq!(first["outcome"], "completed", "{first}");
    let (cloud, local) = (calls(&r.w, "cloud"), calls(&r.w, "local"));
    assert!(cloud > 0, "the cloud model is first before the marker");

    r.marker_on();
    let last = r.ask("What is the capital of Australia?", None).await;
    assert_eq!(last["outcome"], "completed", "{last}");
    assert_eq!(
        calls(&r.w, "cloud"),
        cloud,
        "0 cloud requests since the marker"
    );
    assert!(calls(&r.w, "local") > local, "the local model answered");
    assert!(said(&last).contains("FAKE-MODEL-ANSWER"), "{last}");

    r.marker_off();
    let back = r.ask("What does the Rust error E0308 mean?", None).await;
    assert_eq!(back["outcome"], "completed", "{back}");
    assert!(calls(&r.w, "cloud") > cloud, "and the cloud is back");
}

/// A yes given before private mode turned on does not survive it: the epoch moved when the
/// daemon first saw the marker (here the cancel that follows it), even though the marker is
/// gone again by the time the yes arrives.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_card_issued_before_the_marker_is_not_good_after_it() {
    let mut r = rig("epoch", false).await;
    let proof = r.w.join("ran");
    let goal = format!(
        "run echo one >> {}\n\nUse this text as context:\n\"\"\"\nsome notes\n\"\"\"",
        proof.display()
    );
    let card = r.ask(&goal, None).await;
    let c = &card["needs_confirmation"];
    let (action, id) = (
        c["action"].as_str().expect("a card").to_string(),
        c["approval_id"].as_str().expect("an id").to_string(),
    );
    r.marker_on();
    // What `friday private on` does next: cancel the ask in flight (none here).
    let _ = r
        .send(
            "task.cancel",
            serde_json::json!({ "token": r.token, "task_id": "none" }),
        )
        .await;
    r.marker_off();
    let again = r.ask(&goal, Some((&action, &id))).await;
    assert!(
        again["error"]
            .as_str()
            .unwrap_or("")
            .contains("changed since I asked"),
        "{again}"
    );
    assert!(!proof.exists(), "the step did not run");
}
