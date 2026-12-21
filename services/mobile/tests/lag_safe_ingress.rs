//! K1 (FRIDAY Live roadmap D2): a burst of commands while a goal holds must not
//! end the daemon's command ingress or its `state.json` writer. The real daemon
//! runs against the fake model (tests/e2e/fake_model.py), whose answer step is
//! held (`FAKE_MODEL_DELAY_answer`); the held model call shows in its call log,
//! which is the barrier that says "the goal is holding" (no sleep stands in
//! for it). Before K1 the first lag ended the ingress loop (F04) and the writer
//! (V2): every later command went unanswered.
//!
//! Since K2 the commands wait in bounded queues and a full one answers `busy`
//! (tests/transport_queues.rs), so the burst no longer loses commands; this
//! test keeps the other half: the ingress and the writer are alive after it.

#![cfg(unix)]

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use futures::{SinkExt, StreamExt};
use tokio_tungstenite::tungstenite::Message;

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

fn command(id: &str, method: &str, token: &str, goal: Option<&str>) -> Message {
    let mut params = serde_json::json!({ "token": token });
    if let Some(g) = goal {
        params["goal"] = serde_json::json!(g);
    }
    Message::Text(
        serde_json::json!({ "type": "command", "id": id, "method": method, "params": params })
            .to_string(),
    )
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_burst_while_a_goal_holds_does_not_end_the_ingress_or_the_writer() {
    let w = std::env::temp_dir().join(format!("friday-k1-lag-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&w);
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

    // The daemon: a private home, a dead proxy, the fake model as its only provider.
    let state_file = w.join("state.json");
    let mut daemon = Proc(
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
            // The held model call times out and the daemon would try the hosted free tiers: a
            // dead proxy (loopback stays direct) makes that a local refusal.
            .env("HTTPS_PROXY", "http://127.0.0.1:9")
            .env("HTTP_PROXY", "http://127.0.0.1:9")
            .env("ALL_PROXY", "http://127.0.0.1:9")
            .env("NO_PROXY", "127.0.0.1,localhost")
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
    // Every result the daemon sends, as (command id, ok, the request id of an ask it
    // admitted: "" for anything else).
    let (res_tx, mut res_rx) = tokio::sync::mpsc::unbounded_channel::<(String, bool, String)>();
    tokio::spawn(async move {
        while let Some(Ok(msg)) = rx.next().await {
            // Pings and the like are skipped; only results matter here.
            let Message::Text(t) = msg else { continue };
            let v: serde_json::Value = serde_json::from_str(&t).unwrap_or_default();
            if v["type"] == "command_result" {
                let _ = res_tx.send((
                    v["id"].as_str().unwrap_or("").into(),
                    v["ok"] == true,
                    v["result"]["request_id"].as_str().unwrap_or("").into(),
                ));
            }
        }
    });

    // A goal that holds: its model call has arrived at the fake model (the
    // answer step is in the call log) and the daemon shows it running.
    tx.send(command(
        "held",
        "planner.goal",
        &token,
        Some("K1 held goal"),
    ))
    .await
    .unwrap();
    until("the goal to reach its held model call", 60, || {
        std::fs::read_to_string(&calls)
            .ok()
            .filter(|c| c.lines().any(|l| l.starts_with("answer ")))
    })
    .await;
    until("the held goal to show as active", 20, || {
        state(&state_file).filter(|d| d["current"]["active"] == true)
    })
    .await;

    // The burst: far more commands than the 256 slots, sent without waiting.
    for n in 0..3000 {
        tx.send(command(
            &format!("burst-{n}"),
            "planner.goal",
            &token,
            Some("K1 burst"),
        ))
        .await
        .unwrap();
    }
    // The ingress is alive: a command sent after the burst is answered ok. The
    // burst may still fill the ordinary queue, which answers `busy` (not ok), so
    // ask again until one is taken.
    let end = Instant::now() + Duration::from_secs(60);
    let mut n = 0;
    let answered = loop {
        n += 1;
        let id = format!("after-burst-{n}");
        tx.send(command(&id, "system.info", &token, None))
            .await
            .unwrap();
        let ok = loop {
            match tokio::time::timeout(Duration::from_secs(1), res_rx.recv()).await {
                Ok(Some((got, ok, _))) if got == id => break Some(ok),
                Ok(Some(_)) => {}
                Ok(None) => panic!("the connection closed"),
                Err(_) => {
                    assert!(
                        Instant::now() < end,
                        "no answer to a command after the burst"
                    );
                    break None;
                }
            }
        };
        if ok == Some(true) {
            break true;
        }
    };
    assert!(answered, "the command after the burst got an ok result");

    // ...and so is the writer: an ask taken now shows in state.json (as `current` or in
    // `queue`, by its request id), which only the writer (from the bus event) puts there.
    // Since K3 the runner holds 1 + 4 asks and turns the rest away as `busy`, so ask
    // again until one is admitted (the held goal ends by itself, which makes room).
    let end = Instant::now() + Duration::from_secs(90);
    let mut stamp = None;
    let mut i = 0;
    while stamp.is_none() {
        i += 1;
        assert!(
            Instant::now() < end,
            "the writer never published an ask made after the burst"
        );
        let id = format!("marker-{i}");
        tx.send(command(
            &id,
            "planner.goal",
            &token,
            Some(&format!("K1 after the burst {i}")),
        ))
        .await
        .unwrap();
        let request_id = loop {
            match tokio::time::timeout(Duration::from_secs(1), res_rx.recv()).await {
                Ok(Some((got, ok, request_id))) if got == id => {
                    break (ok && !request_id.is_empty()).then_some(request_id)
                }
                Ok(Some(_)) => {}
                Ok(None) => panic!("the connection closed"),
                Err(_) => break None,
            }
        };
        let Some(request_id) = request_id else {
            // Busy (or its answer was lost to the outbound lag): try again shortly.
            tokio::time::sleep(Duration::from_millis(200)).await;
            continue;
        };
        let shown_until = Instant::now() + Duration::from_secs(8);
        while Instant::now() < shown_until && stamp.is_none() {
            stamp = state(&state_file)
                .filter(|s| {
                    s["current"]["id"] == request_id.as_str()
                        || s["queue"]
                            .as_array()
                            .is_some_and(|q| q.iter().any(|e| e["id"] == request_id.as_str()))
                })
                .and_then(|s| s["updated_ms"].as_u64());
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }
    let stamp = stamp.expect("the writer never published an ask made after the burst");
    // The heartbeat is ticking: the stamp keeps advancing on later writes.
    tx.send(command("marker2", "planner.goal", &token, Some("K1 last")))
        .await
        .unwrap();
    until("state.json to keep advancing", 60, || {
        state(&state_file).filter(|s| s["updated_ms"].as_u64().unwrap_or(0) > stamp)
    })
    .await;
    assert!(
        daemon.0.try_wait().unwrap().is_none(),
        "the daemon is still running"
    );
    let _ = std::fs::remove_dir_all(&w);
}
