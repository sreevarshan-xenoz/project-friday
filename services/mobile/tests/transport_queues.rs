//! K2 (FRIDAY Live roadmap D2-D3): commands wait in two bounded queues (control and
//! ordinary) and a full one answers `busy`, so no command is accepted and then
//! silently lost (V12). The real daemon runs against the fake model, whose answer
//! step is held (`FAKE_MODEL_DELAY_answer`); the held model call shows in its call
//! log, the barrier for "a goal is holding" (no sleep stands in for it).
//!
//! Four clients flood 1,000 commands at once. How many the daemon takes before a
//! lane fills depends on the machine's speed, so the test asserts only what holds
//! at any speed: every reply that arrives is `ok` or `busy` (never another refusal,
//! never twice), and once the flood is over the daemon still answers a cancel
//! (control lane) and an ordinary command. A `busy` goes straight to the sender's
//! socket; the result of a command that was taken goes through the shared outbound
//! broadcast, which can drop it for a client that falls behind (V7, fixed in K11),
//! so this test does not claim every taken command's result arrives. The exact
//! hold (a lane full for certain, 256 queued + 744 busy, none silent) is in the
//! transport's own tests.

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
async fn a_flood_from_four_clients_gets_only_ok_or_busy_and_the_daemon_still_answers_controls() {
    let w = std::env::temp_dir().join(format!("friday-k2-queues-{}", std::process::id()));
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
                if client == CLIENTS - 1 {
                    // This client reads slowly on purpose, so it falls behind the
                    // outbound broadcast and loses results the others do not.
                    tokio::time::sleep(Duration::from_millis(2)).await;
                }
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

    // What arrived during and after the flood. Each reply is ok or busy, and none
    // comes twice. (A reply lost to a lagging client's outbound broadcast is K11's.)
    // Then the controls: a cancel and an ordinary command sent now are answered ok
    // (asked again if their reply is lost to that same lag, until one arrives).
    let mut seen = std::collections::HashSet::new();
    let (mut ok_replies, mut busy_replies) = (0, 0);
    let mut cancel_ok = false;
    let mut info_ok = false;
    let end = Instant::now() + Duration::from_secs(90);
    let mut probe = 0;
    while !(cancel_ok && info_ok) {
        probe += 1;
        let mut cancel = command(
            &format!("cancel-after-{probe}"),
            "task.cancel",
            &token,
            None,
        );
        if let Message::Text(t) = &mut cancel {
            let mut v: serde_json::Value = serde_json::from_str(t).unwrap();
            v["params"]["task_id"] = serde_json::json!("k2-no-such-task");
            *t = v.to_string();
        }
        _open[0].send(cancel).await.unwrap();
        _open[0]
            .send(command(
                &format!("info-after-{probe}"),
                "system.info",
                &token,
                None,
            ))
            .await
            .unwrap();
        let round_end = Instant::now() + Duration::from_secs(5);
        while !(cancel_ok && info_ok) && Instant::now() < round_end {
            let Ok(Some((client, id, ok, admission))) =
                tokio::time::timeout(Duration::from_millis(500), res_rx.recv()).await
            else {
                continue;
            };
            assert!(
                ok || admission == "busy",
                "{id} to client {client} was refused for another reason: {admission}"
            );
            if id.starts_with("cancel-after-") && client == 0 {
                assert!(
                    ok,
                    "a cancel was answered busy: the control lane was not free"
                );
                cancel_ok = true;
            } else if id.starts_with("info-after-") && client == 0 {
                info_ok |= ok;
            } else if id == "cancel" {
                assert!(ok, "the cancel sent mid-flood was answered busy");
            } else {
                assert!(
                    seen.insert((client, id.clone())),
                    "{id} was answered twice to client {client}"
                );
                if ok {
                    ok_replies += 1;
                } else {
                    busy_replies += 1;
                }
            }
        }
        assert!(
            Instant::now() < end,
            "no answer to a cancel or a command after the flood"
        );
    }
    println!("{ok_replies} ok and {busy_replies} busy replies seen");
    assert!(
        daemon.0.try_wait().unwrap().is_none(),
        "the daemon is still running"
    );
}
