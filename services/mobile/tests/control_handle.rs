//! K4 (FRIDAY Live roadmap D6-D7): the control path never waits, and a cancel can never
//! hit the wrong request. The real daemon runs against the fake model, whose answer step
//! is held (`FAKE_MODEL_DELAY_answer`); the held model call shows in its call log, the
//! barrier for "a goal is held at the model" (no sleep stands in for it).
//!
//! The daemon gives a model call 15 s, so a held goal that was not stopped would end by
//! itself 15 s after its answer call arrives. Since K5 the cancel stops the held answer at
//! once (`cancel_stops_work.rs`); here B, which nobody cancels, ends that way.
//! A is held at the answer step, where the Executive's lock is already free, so this test
//! shows the daemon path and the reply, not an approve parked on a held Executive (the
//! `goal_runner` unit test holds the lock for that). The whole test stays inside the hold: ask A is held, B and C wait; a `task.approve`
//! goes in first and a cancel for A right behind it, and the cancel is answered with its
//! state (`acknowledged`, measured and printed; asserted under a generous bound that
//! holds on a slow runner); a cancel naming another generation touches nothing
//! (`unknown`); a waiting ask's cancel is `prevented`. A ends as cancelled (the approve
//! did not hold the cancel up), B starts, and a late cancel or pause for A is `finished`
//! and never reaches B: B is never cancelled.
//!
//! Only properties that hold at any speed are asserted: B may or may not still be held
//! when the late cancel arrives on a very slow machine, and the test reports which.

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

fn answer_calls(calls: &Path) -> usize {
    std::fs::read_to_string(calls)
        .map(|c| c.lines().filter(|l| l.starts_with("answer ")).count())
        .unwrap_or(0)
}

fn command(id: &str, method: &str, params: serde_json::Value) -> Message {
    Message::Text(
        serde_json::json!({ "type": "command", "id": id, "method": method, "params": params })
            .to_string(),
    )
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_cancel_behind_an_approve_is_answered_at_once_and_a_late_one_never_hits_the_next_ask() {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let w = std::env::temp_dir().join(format!("friday-k4-control-{}-{nanos}", std::process::id()));
    let _ = std::fs::remove_dir_all(&w);
    let _cleanup = TempDir(w.clone());
    std::fs::create_dir_all(w.join("home/config")).unwrap();
    let fake_script =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/e2e/fake_model.py");

    // The fake model: its answer step is held for two minutes.
    let calls = w.join("calls");
    let _fake = Proc(
        Command::new("python3")
            .arg(&fake_script)
            .arg(w.join("port"))
            .arg(w.join("model.log"))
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

    // The daemon: a private home, no proxies, the fake model as its only provider.
    let state_file = w.join("state.json");
    let _daemon = Proc(
        Command::new(env!("CARGO_BIN_EXE_friday-linux-daemon"))
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("HOME", w.join("home"))
            .env("XDG_CONFIG_HOME", w.join("home/config"))
            .env("XDG_RUNTIME_DIR", w.join("home"))
            .env("FRIDAY_STATE_FILE", &state_file)
            .env("FRIDAY_MEMORY_DIR", w.join("memory"))
            .env("FRIDAY_LISTEN", "127.0.0.1:0")
            .env("FRIDAY_OPENCODE_CLI", "off")
            .env("LLAMACPP_ENABLED", "1")
            .env(
                "LLAMACPP_BASE_URL",
                format!("http://127.0.0.1:{}/v1", port.trim()),
            )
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
    let (mut tx, mut rx) = ws.split();
    // Every command result, with the moment it arrived.
    let (res_tx, mut res_rx) =
        tokio::sync::mpsc::unbounded_channel::<(serde_json::Value, Instant)>();
    tokio::spawn(async move {
        while let Some(Ok(msg)) = rx.next().await {
            let Message::Text(t) = msg else { continue };
            let v: serde_json::Value = serde_json::from_str(&t).unwrap_or_default();
            if v["type"] == "command_result" {
                let _ = res_tx.send((v, Instant::now()));
            }
        }
    });
    // Send a command and wait for its own result (a bounded wait).
    macro_rules! call {
        ($id:expr, $method:expr, $params:expr) => {{
            let sent = Instant::now();
            tx.send(command($id, $method, $params)).await.unwrap();
            let (v, at) = loop {
                let (v, at) = until("a command result", 60, || res_rx.try_recv().ok()).await;
                if v["id"] == $id {
                    break (v, at);
                }
            };
            (v, at.duration_since(sent))
        }};
    }
    let ask = |n: &str| serde_json::json!({ "token": token, "goal": format!("K4 ask {n}") });
    let ctl = |id: &str, gen: Option<u64>| {
        let mut p = serde_json::json!({ "token": token, "task_id": id });
        if let Some(g) = gen {
            p["generation"] = serde_json::json!(g);
        }
        p
    };

    // A runs and is held at the model; B and C wait behind it. Each reply carries the
    // request id and its generation.
    let (a, _) = call!("a", "planner.goal", ask("A"));
    assert_eq!(a["result"]["admission"], "running", "{a}");
    let (ra, ga) = (
        a["result"]["request_id"].as_str().unwrap().to_string(),
        a["result"]["generation"].as_u64().expect("a generation"),
    );
    until("A to reach its held model call", 60, || {
        (answer_calls(&calls) >= 1).then_some(())
    })
    .await;
    let (b, _) = call!("b", "planner.goal", ask("B"));
    let (c, _) = call!("c", "planner.goal", ask("C"));
    assert_eq!(b["result"]["admission"], "queued", "{b}");
    assert_eq!(c["result"]["admission"], "queued", "{c}");
    let rb = b["result"]["request_id"].as_str().unwrap().to_string();
    let (rc, gc) = (
        c["result"]["request_id"].as_str().unwrap().to_string(),
        c["result"]["generation"].as_u64().unwrap(),
    );
    let gb = b["result"]["generation"].as_u64().unwrap();
    assert!(
        ga < gb && gb < gc,
        "generations come in order: {ga} {gb} {gc}"
    );

    // Not this request: C named with A's generation changes nothing.
    let (r, _) = call!("c-wrong", "task.cancel", ctl(&rc, Some(ga)));
    assert_eq!(r["ok"], true);
    assert_eq!(r["result"]["cancel"], "unknown", "{r}");

    // Pause by id (while A is held): a waiting ask has nothing to pause; an unknown id pauses nothing.
    let (r, _) = call!("pause-b", "task.pause", ctl(&rb, None));
    assert_eq!(r["result"]["pause"], "queued", "{r}");
    let (r, _) = call!("pause-x", "task.pause", ctl("goal-nope", None));
    assert_eq!(r["result"]["pause"], "unknown", "{r}");

    // An approve first (ordinary lane, handled off the control path), then a cancel for
    // A right behind it: answered with its state, not after the held cycle.
    tx.send(command(
        "approve",
        "task.approve",
        serde_json::json!({ "token": token, "task_id": "ep-held-by-nobody" }),
    ))
    .await
    .unwrap();
    let (r, took) = call!("cancel-a", "task.cancel", ctl(&ra, Some(ga)));
    println!(
        "K4 measured: cancel acknowledged {} ms after an approve, with A held at the model",
        took.as_millis()
    );
    assert_eq!(r["ok"], true);
    assert_eq!(r["result"]["accepted"], true);
    assert_eq!(r["result"]["cancel"], "acknowledged", "{r}");
    assert_eq!(r["result"]["request_id"], ra.as_str());
    assert_eq!(r["result"]["generation"], ga);
    assert!(
        took < Duration::from_secs(5),
        "the cancel was answered in {took:?}, as if it waited on the held goal"
    );

    // A ends as cancelled: the approve did not keep the cancel from reaching it (it
    // would have ended on its own only when the model's 15 s ran out, as a failure).
    // Then B, the next ask, starts.
    let doc = until("A to end", 90, || {
        state(&state_file).filter(|d| d["last_goal"]["id"] == ra.as_str())
    })
    .await;
    assert_eq!(doc["last_goal"]["outcome"], "cancelled", "{doc}");
    let doc = until("B to start", 60, || {
        state(&state_file)
            .filter(|d| d["current"]["id"] == rb.as_str() || d["last_goal"]["id"] == rb.as_str())
    })
    .await;
    assert!(
        doc["queue"]
            .as_array()
            .is_none_or(|q| q.iter().all(|e| e["id"] == rc.as_str())),
        "only C may still wait: {doc}"
    );

    // A waiting ask's cancel: prevented, and it never starts. (Only now: since K5 A ends
    // within milliseconds of its cancel, and a cancel for C sent right behind it would have
    // taken `last_goal` before this test looked at A's end.)
    let (r, _) = call!("cancel-c", "task.cancel", ctl(&rc, Some(gc)));
    assert_eq!(r["result"]["cancel"], "prevented", "{r}");
    // The finished replies carry the generation they were admitted under.

    // The late cancel (and pause) for A, with its own generation, after A ended and B
    // began: A has finished, and B is untouched.
    let before = state(&state_file).unwrap();
    let b_was_running = before["current"]["id"] == rb.as_str();
    let (r, _) = call!("late-cancel-a", "task.cancel", ctl(&ra, Some(ga)));
    assert_eq!(r["result"]["cancel"], "finished", "{r}");
    assert_eq!(r["result"]["outcome"], "cancelled");
    assert_eq!(r["result"]["generation"], ga);
    let (r, _) = call!("late-pause-a", "task.pause", ctl(&ra, None));
    assert_eq!(r["result"]["pause"], "finished", "{r}");
    // C was cancelled while waiting, so it never started and is not B's business.
    println!("K4: B was still running when the late cancel for A arrived: {b_was_running}");

    // B ends by itself, and never as cancelled.
    let doc = until("B to end", 90, || {
        state(&state_file).filter(|d| d["last_goal"]["id"] == rb.as_str())
    })
    .await;
    assert_ne!(
        doc["last_goal"]["outcome"], "cancelled",
        "a cancel for A reached B: {doc}"
    );
    // The model heard of A and B only (C never ran).
    let heard = std::fs::read_to_string(w.join("model.log")).unwrap_or_default();
    assert!(!heard.contains("K4 ask C"), "C never reached the model");
}
