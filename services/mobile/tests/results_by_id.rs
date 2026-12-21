//! K11 (FRIDAY Live roadmap D18-D19): every admitted ask has a terminal disposition
//! retrievable by its request id, and a result goes only to the session that sent the ask.
//! The real daemon runs against the fake model, which holds each answer for two seconds so
//! that five asks queue behind the first.
//!
//! What it asserts holds at any speed: five sessions each ask once (two of them with the
//! same words) and each is told only its own reply (no other session's command id or
//! request id ever reaches it); each ask is found by its id, with its own answer text, once
//! `last_goal` has moved on; five newer asks push the older ids out of `recent`, and an
//! id FRIDAY no longer holds is `unknown` (exit 6); an ask waited on by `friday-ctl goal
//! --wait` when the daemon restarts ends as `unknown` (exit 6, "FRIDAY restarted...") and
//! is never sent again (the model hears it once).

#![cfg(unix)]

use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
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

/// Kills the process group of the child it holds when the test ends, pass or fail.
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

fn answer_calls(calls: &Path) -> usize {
    std::fs::read_to_string(calls)
        .map(|c| c.lines().filter(|l| l.starts_with("answer ")).count())
        .unwrap_or(0)
}

fn ask(id: &str, token: &str, goal: &str) -> Message {
    Message::Text(
        serde_json::json!({ "type": "command", "id": id, "method": "planner.goal",
            "params": { "token": token, "goal": goal } })
        .to_string(),
    )
}

/// A private copy of a built program, taken once at the start: the daemon restarts itself
/// when the file it was started from is replaced, and a build running meanwhile (another
/// checkout sharing one target folder) does that.
fn private_copy(w: &Path, exe: &str) -> PathBuf {
    let dir = w.join("bin");
    std::fs::create_dir_all(&dir).unwrap();
    let to = dir.join(Path::new(exe).file_name().unwrap());
    std::fs::copy(exe, &to).expect("the program is copied");
    to
}

/// A fake model whose answer step is held for `hold` seconds, and its call log.
struct Fake {
    _proc: Proc,
    port: String,
    calls: PathBuf,
    log: PathBuf,
}

async fn start_fake(w: &Path, name: &str, hold: &str) -> Fake {
    let script = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/e2e/fake_model.py");
    let calls = w.join(format!("{name}.calls"));
    let log = w.join(format!("{name}.log"));
    let port_file = w.join(format!("{name}.port"));
    let proc = Proc(
        Command::new("python3")
            .arg(&script)
            .arg(&port_file)
            .arg(&log)
            .env("FAKE_MODEL_PAUSE", "0")
            .env("FAKE_MODEL_CALL_LOG", &calls)
            .env("FAKE_MODEL_DELAY_answer", hold)
            .process_group(0)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("python3 starts the fake model"),
    );
    let port = until("the fake model's port", 60, || {
        std::fs::read_to_string(&port_file)
            .ok()
            .filter(|p| !p.trim().is_empty())
    })
    .await;
    Fake {
        _proc: proc,
        port: port.trim().to_string(),
        calls,
        log,
    }
}

/// The daemon: a private home, no proxies, the fake model as its only provider.
fn start_daemon(w: &Path, state_file: &Path, port: &str) -> Proc {
    Proc(
        Command::new(w.join("bin/friday-linux-daemon"))
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("HOME", w.join("home"))
            .env("XDG_CONFIG_HOME", w.join("home/config"))
            .env("XDG_RUNTIME_DIR", w.join("home"))
            .env("FRIDAY_STATE_FILE", state_file)
            .env("FRIDAY_MEMORY_DIR", w.join("memory"))
            .env("FRIDAY_LISTEN", "127.0.0.1:0")
            .env("FRIDAY_OPENCODE_CLI", "off")
            .env("LLAMACPP_ENABLED", "1")
            .env("LLAMACPP_BASE_URL", format!("http://127.0.0.1:{port}/v1"))
            .process_group(0)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("the daemon starts"),
    )
}

/// A daemon that reports running, with its token and address.
async fn running(state_file: &Path, not_token: &str) -> (String, String) {
    let st = until("the daemon to report running", 60, || {
        state(state_file)
            .filter(|s| s["status"] == "running" && s["listen"] != "" && s["token"] != not_token)
    })
    .await;
    (
        st["token"].as_str().unwrap().to_string(),
        st["listen"].as_str().unwrap().to_string(),
    )
}

fn ctl_command(w: &Path, state_file: &Path, args: &[&str]) -> Command {
    let mut c = Command::new(w.join("bin/friday-ctl"));
    c.env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("HOME", w.join("home"))
        .env("XDG_CONFIG_HOME", w.join("home/config"))
        .env("XDG_RUNTIME_DIR", w.join("home"))
        .env("FRIDAY_STATE_FILE", state_file)
        .args(args)
        .stdin(Stdio::null());
    c
}

/// `friday-ctl <args>` run to the end: (exit code, stdout).
fn ctl(w: &Path, state_file: &Path, args: &[&str]) -> (Option<i32>, String) {
    let out = ctl_command(w, state_file, args)
        .output()
        .expect("friday-ctl runs");
    (
        out.status.code(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
    )
}

/// What a guarded child printed and how it ended (it stays guarded: killed on drop).
fn read_to_end(child: &mut Proc) -> std::process::Output {
    use std::io::Read;
    let mut stdout = Vec::new();
    child
        .0
        .stdout
        .take()
        .expect("piped stdout")
        .read_to_end(&mut stdout)
        .unwrap();
    let status = child.0.wait().unwrap();
    std::process::Output {
        status,
        stdout,
        stderr: Vec::new(),
    }
}

/// The last JSON object a ctl run printed.
fn last_json(out: &str) -> serde_json::Value {
    out.lines()
        .rev()
        .find_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
        .unwrap_or_default()
}

/// One client session: its socket's sender, every text frame it was sent, and its replies.
struct Session {
    tx: futures::stream::SplitSink<
        tokio_tungstenite::WebSocketStream<
            tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>,
        >,
        Message,
    >,
    frames: Arc<Mutex<Vec<String>>>,
}

async fn connect(listen: &str) -> Session {
    let (ws, _) = tokio_tungstenite::connect_async(format!("ws://{listen}"))
        .await
        .expect("connect to the daemon");
    let (tx, mut rx) = ws.split();
    let frames = Arc::new(Mutex::new(Vec::new()));
    let seen = frames.clone();
    tokio::spawn(async move {
        while let Some(Ok(msg)) = rx.next().await {
            if let Message::Text(t) = msg {
                seen.lock().unwrap().push(t);
            }
        }
    });
    Session { tx, frames }
}

impl Session {
    /// The reply to the command `id`, once it arrives.
    async fn reply(&self, id: &str) -> serde_json::Value {
        until("the reply to an ask", 60, || {
            self.frames
                .lock()
                .unwrap()
                .iter()
                .filter_map(|f| serde_json::from_str::<serde_json::Value>(f).ok())
                .find(|v| v["type"] == "command_result" && v["id"] == id)
        })
        .await
    }

    fn heard(&self) -> String {
        self.frames.lock().unwrap().join("\n")
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn five_asks_each_get_their_own_answer_by_id_and_a_restart_leaves_old_ids_unknown() {
    let w = std::env::temp_dir().join(format!("friday-k11-results-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&w);
    let _cleanup = TempDir(w.clone());
    std::fs::create_dir_all(w.join("home/config")).unwrap();
    private_copy(&w, env!("CARGO_BIN_EXE_friday-linux-daemon"));
    private_copy(&w, env!("CARGO_BIN_EXE_friday-ctl"));

    // Answers held for two seconds each: asks queue behind the first.
    let fast = start_fake(&w, "fast", "2").await;
    let state_file = w.join("state.json");
    let daemon = start_daemon(&w, &state_file, &fast.port);
    let (token, listen) = running(&state_file, "").await;

    // Five sessions, one ask each; two ask the same words. Ask 1 runs (its model call is the
    // barrier), the other four are sent behind it.
    let texts = [
        "K11 first",
        "K11 same words",
        "K11 same words",
        "K11 fourth",
        "K11 fifth",
    ];
    let mut sessions = Vec::new();
    for _ in 0..texts.len() {
        sessions.push(connect(&listen).await);
    }
    let mut request_ids = Vec::new();
    for (n, text) in texts.iter().enumerate() {
        let cmd = format!("c{n}");
        sessions[n].tx.send(ask(&cmd, &token, text)).await.unwrap();
        let reply = sessions[n].reply(&cmd).await;
        assert_eq!(reply["ok"], true, "{reply}");
        request_ids.push(reply["result"]["request_id"].as_str().unwrap().to_string());
        if n == 0 {
            until("ask 1 to reach its model call", 60, || {
                (answer_calls(&fast.calls) >= 1).then_some(())
            })
            .await;
        }
    }
    let distinct: std::collections::HashSet<_> = request_ids.iter().collect();
    assert_eq!(distinct.len(), 5, "five different ids: {request_ids:?}");

    // Every ask ends, each in `recent` under its own id with its own answer text, though
    // `last_goal` holds only the newest.
    let end = Instant::now() + Duration::from_secs(120);
    let doc = loop {
        let doc = state(&state_file).unwrap_or_default();
        if doc["recent"]
            .as_array()
            .is_some_and(|r| r.len() == 5 && r.iter().all(|g| g["outcome"] == "completed"))
        {
            break doc;
        }
        assert!(Instant::now() < end, "five asks did not end: {doc:#}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    };
    assert_eq!(doc["last_goal"]["id"], request_ids[4].as_str());
    for (n, id) in request_ids.iter().enumerate() {
        let (code, out) = ctl(&w, &state_file, &["result", id, "--json"]);
        assert_eq!(code, Some(0), "result {id}: {out}");
        let got = last_json(&out);
        assert_eq!(got["outcome"], "completed", "{out}");
        assert_eq!(got["request_id"], id.as_str());
        assert!(
            got["result"].as_str().unwrap_or("").contains(texts[n]),
            "ask {n} ({}) got {out}",
            texts[n]
        );
    }

    // A session is told only its own reply: no other session's command id or request id
    // ever reached it.
    for (n, s) in sessions.iter().enumerate() {
        let heard = s.heard();
        assert!(heard.contains(&request_ids[n]), "session {n} lost its own");
        for (m, id) in request_ids.iter().enumerate().filter(|(m, _)| *m != n) {
            assert!(
                !heard.contains(id.as_str()),
                "session {n} was sent ask {m}'s request id"
            );
            assert!(
                !heard.contains(&format!("\"id\":\"c{m}\"")),
                "session {n} was sent ask {m}'s result"
            );
        }
    }
    drop(sessions);

    // Five more asks through `friday-ctl goal --json`, each waiting for its own id (two
    // with the same words): each prints its own request id and answer, and they differ.
    let ctl_texts = [
        "K11 ctl one",
        "K11 ctl same",
        "K11 ctl same",
        "K11 ctl four",
        "K11 ctl five",
    ];
    let children: Vec<_> = ctl_texts
        .iter()
        .map(|t| {
            Proc(
                ctl_command(&w, &state_file, &["goal", "--json", t])
                    .stdout(Stdio::piped())
                    .stderr(Stdio::null())
                    .process_group(0)
                    .spawn()
                    .expect("friday-ctl starts"),
            )
        })
        .collect();
    let mut ctl_ids = Vec::new();
    for (n, mut child) in children.into_iter().enumerate() {
        let out = tokio::task::spawn_blocking(move || read_to_end(&mut child))
            .await
            .unwrap();
        let text = String::from_utf8_lossy(&out.stdout).into_owned();
        assert_eq!(out.status.code(), Some(0), "ctl ask {n}: {text}");
        let got = last_json(&text);
        assert_eq!(got["outcome"], "completed", "{text}");
        assert!(
            got["result"].as_str().unwrap_or("").contains(ctl_texts[n]),
            "ctl ask {n} ({}) got {text}",
            ctl_texts[n]
        );
        ctl_ids.push(got["request_id"].as_str().expect("an id").to_string());
    }
    let distinct: std::collections::HashSet<_> = ctl_ids.iter().collect();
    assert_eq!(distinct.len(), 5, "five different ids: {ctl_ids:?}");

    // Only the last five are kept: the first batch has been pushed out, and FRIDAY says it
    // doesn't know them (exit 6), where the second batch is still answered.
    let (code, out) = ctl(&w, &state_file, &["result", &request_ids[0], "--json"]);
    assert_eq!(code, Some(6), "{out}");
    assert_eq!(last_json(&out)["outcome"], "unknown");
    let (code, _) = ctl(&w, &state_file, &["result", &ctl_ids[0], "--json"]);
    assert_eq!(code, Some(0));

    // A restart forgets everything: the old ids are unknown, and nothing is sent again.
    drop(daemon);
    let slow = start_fake(&w, "slow", "120").await;
    let daemon = start_daemon(&w, &state_file, &slow.port);
    let (token2, _) = running(&state_file, &token).await;
    let (code, out) = ctl(&w, &state_file, &["result", &ctl_ids[0], "--json"]);
    assert_eq!(code, Some(6), "an id from before the restart: {out}");
    assert_eq!(last_json(&out)["outcome"], "unknown");

    // An ask waited on by id while the daemon restarts is `unknown` (exit 6), never run
    // again: the held model call is the barrier that it was running.
    let mut waiter = Proc(
        ctl_command(
            &w,
            &state_file,
            &["goal", "--json", "K11 held across a restart"],
        )
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
        .expect("friday-ctl starts"),
    );
    until("the held ask to reach the model", 60, || {
        (answer_calls(&slow.calls) >= 1).then_some(())
    })
    .await;
    drop(daemon);
    let daemon = start_daemon(&w, &state_file, &slow.port);
    let (token3, listen3) = running(&state_file, &token2).await;
    let out = tokio::task::spawn_blocking(move || read_to_end(&mut waiter))
        .await
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    assert_eq!(out.status.code(), Some(6), "{text}");
    let got = last_json(&text);
    assert_eq!(got["outcome"], "unknown", "{text}");
    assert!(
        got["error"].as_str().unwrap_or("").contains("restarted"),
        "{text}"
    );
    // A fresh ask is the next thing the model hears; the held one was not heard again.
    let mut fresh = connect(&listen3).await;
    fresh
        .tx
        .send(ask("n1", &token3, "K11 after the restart"))
        .await
        .unwrap();
    until("the new ask's model call", 60, || {
        (answer_calls(&slow.calls) >= 2).then_some(())
    })
    .await;
    // The model's answer requests, in order, by the question each one carries: the held
    // ask's, then the fresh one's. A replay would have run before the fresh ask and shown
    // up as a second request for the held question.
    let asked: Vec<String> = std::fs::read_to_string(&slow.log)
        .unwrap_or_default()
        .lines()
        .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
        .filter_map(|e| e["prompt"].as_str().map(str::to_string))
        .filter(|p| !p.contains("Investigation Engine") && !p.contains("You control the person's"))
        .filter_map(|p| {
            let mut lines = p.lines();
            lines.find(|l| l.trim() == "Request:")?;
            lines.next().map(str::to_string)
        })
        .collect();
    assert_eq!(asked.len(), 2, "{asked:?}");
    assert!(asked[0].contains("K11 held across a restart"), "{asked:?}");
    assert!(
        asked[1].contains("K11 after the restart"),
        "the ask was sent again after the restart: {asked:?}"
    );
    let _ = fresh.tx.close().await;
    drop(daemon);
}
