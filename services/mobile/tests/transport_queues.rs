//! K2 (FRIDAY Live roadmap D2-D3): commands wait in two bounded queues (control and
//! ordinary) and a full one answers `busy`, so no command is accepted and then
//! silently lost (V12). The real daemon runs against the fake model, whose answer
//! step is held (`FAKE_MODEL_DELAY_answer`); the held model call shows in its call
//! log, the barrier for "a goal is holding" (no sleep stands in for it).
//!
//! Four clients flood 1,000 commands at once. How many the daemon takes before a
//! lane fills depends on the machine's speed, so the test asserts only what holds
//! at any speed: every command is answered (ok, or `busy`), and a cancel sent in
//! the middle of the flood is answered ok, never `busy`. The deterministic hold
//! (a lane full for certain) is in the transport's own tests.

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

const CLIENTS: usize = 4;
const PER_CLIENT: usize = 250;

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn every_command_from_four_clients_is_answered_and_a_cancel_is_never_busy() {
    let w = std::env::temp_dir().join(format!("friday-k2-queues-{}", std::process::id()));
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

    // The daemon: a private home, no proxies, the fake model as its only provider.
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

    // Four clients. Every result any of them sees: (client, command id, ok, admission).
    let (res_tx, mut res_rx) =
        tokio::sync::mpsc::unbounded_channel::<(usize, String, bool, String)>();
    let mut writers = Vec::new();
    for client in 0..CLIENTS {
        let (ws, _) = tokio_tungstenite::connect_async(format!("ws://{listen}"))
            .await
            .expect("connect to the daemon");
        let (tx, mut rx) = ws.split();
        writers.push(tx);
        let res_tx = res_tx.clone();
        tokio::spawn(async move {
            while let Some(Ok(msg)) = rx.next().await {
                let Message::Text(t) = msg else { continue };
                let v: serde_json::Value = serde_json::from_str(&t).unwrap_or_default();
                if v["type"] == "command_result" {
                    let _ = res_tx.send((
                        client,
                        v["id"].as_str().unwrap_or("").into(),
                        v["ok"] == true,
                        // `busy`, or the refusal's own words for anything else.
                        v["result"]["admission"]
                            .as_str()
                            .or(v["result"]["error"].as_str())
                            .unwrap_or("")
                            .into(),
                    ));
                }
            }
        });
    }
    drop(res_tx);

    // A goal that holds: its model call has arrived at the fake model.
    writers[0]
        .send(command(
            "held",
            "planner.goal",
            &token,
            Some("K2 held goal"),
        ))
        .await
        .unwrap();
    until("the goal to reach its held model call", 60, || {
        std::fs::read_to_string(&calls)
            .ok()
            .filter(|c| c.lines().any(|l| l.starts_with("answer ")))
    })
    .await;

    // The flood: all four clients at once, nothing waits for an answer. Client 0
    // sends a cancel a third of the way through.
    let mut floods = Vec::new();
    for (client, mut tx) in writers.into_iter().enumerate() {
        let token = token.clone();
        floods.push(tokio::spawn(async move {
            for n in 0..PER_CLIENT {
                tx.send(command(
                    &format!("c{client}-{n}"),
                    "planner.goal",
                    &token,
                    Some("K2 flood"),
                ))
                .await
                .unwrap();
                if client == 0 && n == PER_CLIENT / 3 {
                    let mut cancel = command("cancel", "task.cancel", &token, None);
                    if let Message::Text(t) = &mut cancel {
                        let mut v: serde_json::Value = serde_json::from_str(t).unwrap();
                        v["params"]["task_id"] = serde_json::json!("k2-no-such-task");
                        *t = v.to_string();
                    }
                    tx.send(cancel).await.unwrap();
                }
            }
            tx // keep the connection open until the test ends
        }));
    }
    let mut _open = Vec::new();
    for f in floods {
        _open.push(f.await.unwrap());
    }

    // Every command is answered: ok, or busy. Nothing else, and nothing silent.
    let mut answered: std::collections::HashMap<(usize, String), (bool, String)> =
        std::collections::HashMap::new();
    let want = CLIENTS * PER_CLIENT + 1;
    let end = Instant::now() + Duration::from_secs(90);
    let mut mine = 0;
    while mine < want {
        match tokio::time::timeout(Duration::from_secs(1), res_rx.recv()).await {
            Ok(Some((client, id, ok, admission))) => {
                let own = id.starts_with(&format!("c{client}-")) || (client == 0 && id == "cancel");
                if own && answered.insert((client, id), (ok, admission)).is_none() {
                    mine += 1;
                }
            }
            Ok(None) => break,
            Err(_) => assert!(
                Instant::now() < end,
                "{} of {want} commands unanswered",
                want - mine
            ),
        }
    }
    assert_eq!(
        mine, want,
        "every command is answered (ok or busy), none silently"
    );
    let busy = answered
        .values()
        .filter(|(ok, a)| !ok && a == "busy")
        .count();
    for ((client, id), (ok, admission)) in &answered {
        assert!(
            *ok || admission == "busy",
            "{id} from client {client} was refused for another reason: {admission}"
        );
    }
    let (cancel_ok, cancel_admission) = &answered[&(0, "cancel".to_string())];
    assert!(
        *cancel_ok && cancel_admission.is_empty(),
        "the cancel was answered ok, not busy"
    );
    println!("{want} commands: {} ok, {busy} busy", want - busy);
    assert!(
        daemon.0.try_wait().unwrap().is_none(),
        "the daemon is still running"
    );
    let _ = std::fs::remove_dir_all(&w);
}
