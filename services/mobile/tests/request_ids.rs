//! K3 (FRIDAY Live roadmap D3-D5): every ask gets a request id before it is accepted,
//! waits in a bounded runner inbox (1 running + 4 waiting), and ends in a disposition.
//! The real daemon runs against the fake model, whose answer step is held
//! (`FAKE_MODEL_DELAY_answer`); the held model call shows in its call log, the barrier
//! for "a goal is running" (no sleep stands in for it).
//!
//! The daemon gives a model call 15 s, so the held goal ends by itself 15 s after its
//! answer call arrives; everything below that depends on it running is a few local
//! messages and two `friday-ctl` runs, and the test says so if the hold ran out first.
//!
//! What it asserts holds at any speed: the first ask runs and stays held, so the next
//! four wait and the other five are `busy`, whatever the machine's speed. Ten asks, ten
//! dispositions; `friday-ctl goal` exits 1 on `busy`; `friday-ctl cancel --id` ends a
//! waiting ask as cancelled (it never reaches the model); `state.json` `queue` is the
//! table's (ids and ages, no goal text); after a restart nothing waiting is replayed.

#![cfg(unix)]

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

/// Kills the child it holds (by its own handle) when the test ends, pass or fail.
struct Proc(Child);
impl Drop for Proc {
    fn drop(&mut self) {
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

fn queue_ids(doc: &serde_json::Value) -> Vec<String> {
    doc["queue"]
        .as_array()
        .map(|q| {
            q.iter()
                .map(|e| e["id"].as_str().unwrap_or("").to_string())
                .collect()
        })
        .unwrap_or_default()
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

/// The daemon: a private home, no proxies, the fake model as its only provider.
fn start_daemon(w: &Path, state_file: &Path, port: &str) -> Proc {
    Proc(
        Command::new(env!("CARGO_BIN_EXE_friday-linux-daemon"))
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
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("the daemon starts"),
    )
}

/// `friday-ctl <args>` against the daemon whose state file this is: (exit code, stdout).
fn ctl(w: &Path, state_file: &Path, args: &[&str]) -> (Option<i32>, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_friday-ctl"))
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("HOME", w.join("home"))
        .env("XDG_CONFIG_HOME", w.join("home/config"))
        .env("XDG_RUNTIME_DIR", w.join("home"))
        .env("FRIDAY_STATE_FILE", state_file)
        .args(args)
        .stdin(Stdio::null())
        .output()
        .expect("friday-ctl runs");
    (
        out.status.code(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
    )
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn ten_asks_get_ten_dispositions_a_waiting_one_cancels_and_a_restart_replays_none() {
    let w = std::env::temp_dir().join(format!("friday-k3-ids-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&w);
    let _cleanup = TempDir(w.clone());
    std::fs::create_dir_all(w.join("home/config")).unwrap();
    let fake_script =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/e2e/fake_model.py");

    // The fake model: its answer step is held for two minutes.
    let calls = w.join("calls");
    let model_log = w.join("model.log");
    let _fake = Proc(
        Command::new("python3")
            .arg(&fake_script)
            .arg(w.join("port"))
            .arg(&model_log)
            .env("FAKE_MODEL_PAUSE", "0")
            .env("FAKE_MODEL_CALL_LOG", &calls)
            .env("FAKE_MODEL_DELAY_answer", "120")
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
    let port = port.trim().to_string();

    let state_file = w.join("state.json");
    let mut daemon = start_daemon(&w, &state_file, &port);
    let st = until("the daemon to report running", 60, || {
        state(&state_file).filter(|s| s["status"] == "running" && s["listen"] != "")
    })
    .await;
    let token = st["token"].as_str().unwrap().to_string();
    let listen = st["listen"].as_str().unwrap().to_string();

    let (ws, _) = tokio_tungstenite::connect_async(format!("ws://{listen}"))
        .await
        .expect("connect to the daemon");
    let (mut tx, mut rx) = ws.split();
    let (res_tx, mut res_rx) = tokio::sync::mpsc::unbounded_channel::<serde_json::Value>();
    tokio::spawn(async move {
        while let Some(Ok(msg)) = rx.next().await {
            let Message::Text(t) = msg else { continue };
            let v: serde_json::Value = serde_json::from_str(&t).unwrap_or_default();
            if v["type"] == "command_result" {
                let _ = res_tx.send(v);
            }
        }
    });

    // Ask 1 runs: its reply says so and carries its id; its answer call is held.
    tx.send(ask("a1", &token, "K3 ask 1")).await.unwrap();
    let first = until("the reply to ask 1", 60, || res_rx.try_recv().ok()).await;
    assert_eq!(first["id"], "a1");
    assert_eq!(first["ok"], true);
    assert_eq!(first["result"]["admission"], "running");
    let r1 = first["result"]["request_id"].as_str().unwrap().to_string();
    assert!(r1.starts_with("goal-"), "{r1}");
    until("ask 1 to reach its held model call", 60, || {
        (answer_calls(&calls) >= 1).then_some(())
    })
    .await;

    // Nine more at once. One goal runs, so four wait and five are turned away: nine
    // replies, in the order sent (one connection, one queue).
    for n in 2..=10 {
        tx.send(ask(&format!("a{n}"), &token, &format!("K3 ask {n}")))
            .await
            .unwrap();
    }
    let mut waiting = Vec::new();
    let mut busy = 0;
    for n in 2..=10 {
        let r = until("the reply to an ask", 60, || res_rx.try_recv().ok()).await;
        assert_eq!(r["id"], format!("a{n}"), "one disposition each, in order");
        if n <= 5 {
            assert_eq!(r["ok"], true, "{r}");
            assert_eq!(r["result"]["admission"], "queued", "{r}");
            assert_eq!(r["result"]["position"], n - 1, "{r}");
            waiting.push(r["result"]["request_id"].as_str().unwrap().to_string());
        } else {
            assert_eq!(r["ok"], false, "{r}");
            assert_eq!(r["result"]["admission"], "busy", "{r}");
            assert!(r["result"].get("request_id").is_none(), "{r}");
            busy += 1;
        }
    }
    assert_eq!((waiting.len(), busy), (4, 5));
    let all: std::collections::HashSet<_> = waiting.iter().chain([&r1]).collect();
    assert_eq!(all.len(), 5, "five different ids");

    // state.json says the same as the table: ask 1 current, the four waiting in order,
    // ids and ages and no goal text.
    let doc = until("state.json to show the queue", 60, || {
        state(&state_file).filter(|d| queue_ids(d) == waiting)
    })
    .await;
    assert_eq!(doc["current"]["id"], r1.as_str());
    assert!(doc["queue"][0]["age_ms"].is_u64());
    assert!(doc["queue"][0].get("goal").is_none());
    assert!(!doc["queue"].to_string().contains("K3 ask"));

    // The sixth over the command line: exit 1 and `busy`, nothing admitted.
    let (code, out) = ctl(&w, &state_file, &["goal", "K3 ask 11"]);
    assert_eq!(code, Some(1), "busy exits 1: {out}");
    assert!(out.contains("busy"), "{out}");

    // Cancel the second waiting ask by its id: it ends as cancelled and never starts.
    // A global flag before the subcommand changes nothing, and an empty --id is refused
    // (it never means "the goal in flight").
    let (code, out) = ctl(&w, &state_file, &["--addr", &listen, "cancel", "--id", ""]);
    assert_eq!(code, Some(2), "an empty --id is an error: {out}");
    let (code, out) = ctl(
        &w,
        &state_file,
        &["--addr", &listen, "cancel", "--id", &waiting[1]],
    );
    assert_eq!(code, Some(0), "{out}");
    let doc = until("the waiting ask to be cancelled", 60, || {
        state(&state_file).filter(|d| d["last_goal"]["id"] == waiting[1].as_str())
    })
    .await;
    assert_eq!(doc["last_goal"]["outcome"], "cancelled");
    assert!(doc["last_goal"]["started_ms"].is_null(), "it never started");
    let want: Vec<_> = [0usize, 2, 3].iter().map(|i| waiting[*i].clone()).collect();
    let doc = until("the queue to lose it", 60, || {
        state(&state_file).filter(|d| queue_ids(d) == want)
    })
    .await;
    assert_eq!(
        doc["current"]["id"],
        r1.as_str(),
        "the running ask is untouched"
    );
    assert!(doc["current"]["active"] == true);
    assert_eq!(
        answer_calls(&calls),
        1,
        "nothing else reached the model (or the 15 s hold ran out first)"
    );

    // A restart replays nothing: the daemon comes up empty, and the only goal the model
    // ever hears of afterwards is the new one.
    let before = std::fs::read_to_string(&model_log).unwrap_or_default();
    assert!(before.contains("K3 ask 1") && !before.contains("K3 ask 2"));
    drop(tx);
    let _ = daemon.0.kill();
    let _ = daemon.0.wait();
    let mut daemon = start_daemon(&w, &state_file, &port);
    let st = until("the restarted daemon to report running", 60, || {
        state(&state_file).filter(|s| {
            s["status"] == "running" && s["token"] != token.as_str() && s["listen"] != ""
        })
    })
    .await;
    assert!(st["current"].is_null(), "{st}");
    assert!(queue_ids(&st).is_empty(), "no queue after a restart");
    // An old id means nothing now: cancelling it changes nothing and says nothing new.
    let (code, _) = ctl(&w, &state_file, &["cancel", "--id", &waiting[0]]);
    assert_eq!(code, Some(0));
    // A fresh ask runs; it is the first thing the model hears of.
    let listen = st["listen"].as_str().unwrap().to_string();
    let token2 = st["token"].as_str().unwrap().to_string();
    let (ws, _) = tokio_tungstenite::connect_async(format!("ws://{listen}"))
        .await
        .expect("connect to the restarted daemon");
    let (mut tx, _rx) = ws.split();
    tx.send(ask("b1", &token2, "K3 after restart"))
        .await
        .unwrap();
    until("the new ask's model call", 60, || {
        (answer_calls(&calls) >= 2).then_some(())
    })
    .await;
    let after = std::fs::read_to_string(&model_log).unwrap_or_default();
    for n in 2..=5 {
        assert!(
            !after.contains(&format!("K3 ask {n}")),
            "ask {n} was replayed after the restart"
        );
    }
    assert!(after.contains("K3 after restart"));
    drop(tx);
    let _ = daemon.0.kill();
}
