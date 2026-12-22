//! K5 (FRIDAY Live roadmap D7-D9): a cancel stops work that is held at the model. The real
//! daemon runs against the fake model, whose reply for one stage is held
//! (`FAKE_MODEL_DELAY_<stage>`): at the investigation, at a desktop step and at the answer.
//! The ask is cancelled by its id once the held call has arrived (its call log is the
//! barrier, no sleep stands in for it), and the goal must end as `cancelled` and say what
//! became of its work (`last_goal.cancel`).
//!
//! The daemon gives a model call 15 s, so a held ask that was NOT stopped by the cancel
//! ends by itself after about 15 s, but not as `cancelled` (the investigation falls back
//! and the ask completes; a held answer fails): "ended as cancelled" is what shows the
//! cancel did it, and holds at any speed as long as the cancel arrives inside the 15 s.
//! The measured milliseconds are printed; only generous bounds are asserted.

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

/// Kills the child it holds (by its own handle) when the test ends, pass or fail.
struct Proc(Child);
impl Drop for Proc {
    fn drop(&mut self) {
        // Its whole process group (it was started as the leader of one): a stand-in
        // program the daemon started goes too.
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

fn command(id: &str, method: &str, params: serde_json::Value) -> Message {
    Message::Text(
        serde_json::json!({ "type": "command", "id": id, "method": method, "params": params })
            .to_string(),
    )
}

/// A daemon on a private home with the fake model, holding `stage` for two minutes.
/// `bin_dir`, when given, comes first on the daemon's PATH (a fake `hyprctl`), and the
/// daemon then believes it is on a Hyprland session so its desktop tool is on.
struct Rig {
    calls: PathBuf,
    state_file: PathBuf,
    token: String,
    tx: futures::stream::SplitSink<
        tokio_tungstenite::WebSocketStream<
            tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>,
        >,
        Message,
    >,
    results: tokio::sync::mpsc::UnboundedReceiver<(serde_json::Value, Instant)>,
    _procs: (Proc, Proc, TempDir),
}

async fn rig(stage: &str, bin_dir: Option<&Path>) -> Rig {
    rig_with(stage, bin_dir, &[]).await
}

/// As `rig`, with more environment for the daemon (a made-up application menu, say).
async fn rig_with(stage: &str, bin_dir: Option<&Path>, extra_env: &[(&str, &Path)]) -> Rig {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let w = std::env::temp_dir().join(format!("friday-k5-{stage}-{}-{nanos}", std::process::id()));
    let _ = std::fs::remove_dir_all(&w);
    let cleanup = TempDir(w.clone());
    std::fs::create_dir_all(w.join("home/config")).unwrap();
    let fake_script =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/e2e/fake_model.py");
    let calls = w.join("calls");
    let fake = Proc(
        Command::new("python3")
            .arg(&fake_script)
            .arg(w.join("port"))
            .arg(w.join("model.log"))
            .env("FAKE_MODEL_PAUSE", "0")
            .env("FAKE_MODEL_CALL_LOG", &calls)
            .env(format!("FAKE_MODEL_DELAY_{stage}"), "120")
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
    let state_file = w.join("state.json");
    // Nothing here may start a program of the person running the test: the daemon sees an EMPTY
    // application menu (an "open X" ask then goes to the model, as these tests need), and a
    // `gtk-launch` that only records is on the PATH after any the test brings.
    let shim = w.join("shim");
    std::fs::create_dir_all(&shim).unwrap();
    {
        use std::os::unix::fs::PermissionsExt;
        let launcher = shim.join("gtk-launch");
        std::fs::write(
            &launcher,
            format!(
                "#!/bin/sh\necho \"$*\" >> {}\nexit 1\n",
                w.join("launcher-calls").display()
            ),
        )
        .unwrap();
        std::fs::set_permissions(&launcher, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let path = match bin_dir {
        Some(d) => format!("{}:{}:/usr/bin:/bin", d.display(), shim.display()),
        None => format!("{}:/usr/bin:/bin", shim.display()),
    };
    let daemon = Proc(
        Command::new(env!("CARGO_BIN_EXE_friday-linux-daemon"))
            .env_clear()
            .env("XDG_DATA_HOME", w.join("home/data"))
            .env("XDG_DATA_DIRS", w.join("home/empty-menu"))
            .env("FRIDAY_TEST_APP_DIRS", w.join("home/empty-menu"))
            .envs(extra_env.iter().copied())
            .env("PATH", path)
            .env("HOME", w.join("home"))
            .env("XDG_CONFIG_HOME", w.join("home/config"))
            .env("XDG_RUNTIME_DIR", w.join("home"))
            .env("HYPRLAND_INSTANCE_SIGNATURE", "e2e")
            .env("FRIDAY_STATE_FILE", &state_file)
            .env("FRIDAY_MEMORY_DIR", w.join("memory"))
            .env("FRIDAY_LISTEN", "127.0.0.1:0")
            .env("FRIDAY_OPENCODE_CLI", "off")
            .env("LLAMACPP_ENABLED", "1")
            .env(
                "LLAMACPP_BASE_URL",
                format!("http://127.0.0.1:{}/v1", port.trim()),
            )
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
                let _ = res_tx.send((v, Instant::now()));
            }
        }
    });
    Rig {
        calls,
        state_file,
        token,
        tx,
        results,
        _procs: (daemon, fake, cleanup),
    }
}

impl Rig {
    /// Send a command and wait for its own result (a bounded wait): the result and how long it took.
    async fn call(
        &mut self,
        id: &str,
        method: &str,
        params: serde_json::Value,
    ) -> (serde_json::Value, Duration) {
        let sent = Instant::now();
        self.tx.send(command(id, method, params)).await.unwrap();
        loop {
            let (v, at) = until("a command result", 60, || self.results.try_recv().ok()).await;
            if v["id"] == id {
                return (v, at.duration_since(sent));
            }
        }
    }

    /// Ask `goal` and wait for the model call of `stage` to arrive (the barrier: no sleep).
    async fn ask_until_held(&mut self, stage: &str, goal: &str) -> String {
        let token = self.token.clone();
        let (a, _) = self
            .call(
                "ask",
                "planner.goal",
                serde_json::json!({ "token": token, "goal": goal }),
            )
            .await;
        assert_eq!(a["result"]["admission"], "running", "{a}");
        let id = a["result"]["request_id"].as_str().unwrap().to_string();
        let calls = self.calls.clone();
        until("the ask to reach its held model call", 60, || {
            std::fs::read_to_string(&calls)
                .ok()
                .filter(|c| c.lines().any(|l| l.starts_with(&format!("{stage} "))))
        })
        .await;
        id
    }

    async fn cancel(&mut self, id: &str) -> (serde_json::Value, Duration) {
        let token = self.token.clone();
        self.call(
            "cancel",
            "task.cancel",
            serde_json::json!({ "token": token, "task_id": id }),
        )
        .await
    }

    /// `last_goal` once it is the ask `id` (a bounded wait).
    /// Ask `command` as a goal that needs a yes, and return the id of the card FRIDAY
    /// issued for it (K8: a yes counts only with its card's id).
    async fn card_for(&mut self, command: &str) -> String {
        let token = self.token.clone();
        let (a, _) = self
            .call(
                "ask-card",
                "planner.goal",
                serde_json::json!({ "token": token, "goal": format!("run {command}") }),
            )
            .await;
        let id = a["result"]["request_id"].as_str().unwrap().to_string();
        let last = self.ended(&id).await;
        last["needs_confirmation"]["approval_id"]
            .as_str()
            .unwrap_or_else(|| panic!("a card with an id: {last}"))
            .to_string()
    }

    async fn ended(&self, id: &str) -> serde_json::Value {
        let doc = until("the held ask to end", 60, || {
            state(&self.state_file).filter(|d| d["last_goal"]["id"] == id)
        })
        .await;
        doc["last_goal"].clone()
    }
}

/// One held stage: the `goal` asked, the cancel by id after the held call arrived.
/// Returns (ack ms, end ms, `last_goal`).
async fn cancel_a_held_stage(stage: &str, goal: &str) -> (u128, u128, serde_json::Value) {
    let mut rig = rig(stage, None).await;
    let id = rig.ask_until_held(stage, goal).await;
    let cancelled_at = Instant::now();
    let (r, ack) = rig.cancel(&id).await;
    assert_eq!(r["result"]["cancel"], "acknowledged", "{r}");
    let last = rig.ended(&id).await;
    let ended = cancelled_at.elapsed();
    println!(
        "K5 measured ({stage} held): cancel acknowledged {} ms, goal ended {} ms after the cancel",
        ack.as_millis(),
        ended.as_millis()
    );
    (ack.as_millis(), ended.as_millis(), last)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_cancel_ends_an_ask_held_at_the_investigation_the_step_and_the_answer() {
    for (stage, goal) in [
        ("investigation", "What does the Rust error E0308 mean?"),
        ("step", "open Firefox"),
        ("answer", "What does the Rust error E0308 mean?"),
    ] {
        let (ack, ended, last) = cancel_a_held_stage(stage, goal).await;
        assert_eq!(
            last["outcome"], "cancelled",
            "held at {stage}: the cancel must end the ask, not the model's own timeout: {last}"
        );
        assert!(ack < 5_000, "held at {stage}: acknowledged in {ack} ms");
        assert!(
            ended < 12_000,
            "held at {stage}: ended {ended} ms after the cancel (the model hold is 15 s)"
        );
        assert!(
            last["cancel"].is_string(),
            "{stage}: says what became of its work: {last}"
        );
    }
}

/// A desktop verb that does not return: the fake `hyprctl` says it started and then stays
/// until the test releases it (the real daemon runs it in a blocking thread, which dropping the
/// request cannot stop). The cancel is answered at once as `terminating`; the goal ends
/// cancelled with `cancel: "terminating"`; when the verb returns, `last_goal` gains
/// `released_ms`. The ask itself is never held at the model here (the fake model answers
/// every stage at once).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_cancel_during_a_hung_desktop_verb_is_terminating_and_then_released() {
    let bin = std::env::temp_dir().join(format!("friday-k5-bin-{}", std::process::id()));
    let _bin_cleanup = TempDir(bin.clone());
    std::fs::create_dir_all(&bin).unwrap();
    let started = bin.join("hyprctl.started");
    let release = bin.join("hyprctl.release");
    let shim = bin.join("hyprctl");
    std::fs::write(
        &shim,
        // Only the windows listing (the desktop tool's first verb) stays, until the test
        // creates the release file (a barrier; 60 s at most, so a failed test leaves
        // nothing running); every other call (the version probe, the window in front)
        // answers at once.
        format!(
            "#!/bin/sh\ncase \"$*\" in\n  \"-j clients\") touch {}; n=0; while [ ! -e {} ] && [ $n -lt 1200 ]; do n=$((n+1)); sleep 0.05; done; echo '[]' ;;\n  *) echo '{{}}' ;;\nesac\n",
            started.display(),
            release.display()
        ),
    )
    .unwrap();
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&shim, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    // Nothing is held at the model (a stage that is never asked).
    let mut rig = rig("never", Some(&bin)).await;
    let token = rig.token.clone();
    let (a, _) = rig
        .call(
            "ask",
            "planner.goal",
            serde_json::json!({ "token": token, "goal": "open Firefox" }),
        )
        .await;
    let id = a["result"]["request_id"].as_str().unwrap().to_string();
    // The barrier: the verb has reached the shim and is running.
    until("the desktop verb to start", 60, || {
        started.exists().then_some(())
    })
    .await;
    let (r, ack) = rig.cancel(&id).await;
    println!(
        "K5 measured (hung desktop verb): cancel answered {} ms",
        ack.as_millis()
    );
    assert_eq!(r["result"]["cancel"], "terminating", "{r}");
    assert_eq!(r["result"]["terminating"], true);
    assert_eq!(r["result"]["dispatched"], true);
    let last = rig.ended(&id).await;
    assert_eq!(last["outcome"], "cancelled", "{last}");
    assert_eq!(last["cancel"], "terminating", "{last}");
    // Then the verb returns (the test lets it) and the desktop is released.
    std::fs::write(&release, "").unwrap();
    let state_file = rig.state_file.clone();
    let released = until("the verb to return and be reported", 60, || {
        state(&state_file)
            .map(|d| d["last_goal"].clone())
            .filter(|l| l["id"] == id.as_str() && l["released_ms"].is_u64())
    })
    .await;
    println!(
        "K5 measured: the desktop was released {} ms after the cancel",
        released["released_ms"]
    );
    assert_eq!(released["cancel"], "dispatched", "{released}");
}

/// K6: stand-ins for the programs the desktop adapter runs, in a private folder. Every
/// call is appended to `calls` (the program and its arguments). `playerctl`, the one that
/// acts (it pauses the music), first touches `started` and, when `hang` is set, stays until
/// `release` exists (60 s at most, so a failed test leaves nothing running); the reads
/// (`hyprctl`) answer at once.
struct Shims {
    dir: PathBuf,
    _cleanup: TempDir,
}

impl Shims {
    fn new(name: &str, hang: bool) -> Self {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let dir =
            std::env::temp_dir().join(format!("friday-k6-{name}-{}-{nanos}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let write = |prog: &str, body: String| {
            use std::os::unix::fs::PermissionsExt;
            let path = dir.join(prog);
            std::fs::write(&path, body).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        };
        let (calls, started, release) =
            (dir.join("calls"), dir.join("started"), dir.join("release"));
        let wait = if hang {
            format!(
                "n=0; while [ ! -e {} ] && [ $n -lt 1200 ]; do n=$((n+1)); sleep 0.05; done; ",
                release.display()
            )
        } else {
            String::new()
        };
        write(
            "playerctl",
            format!(
                "#!/bin/sh\necho \"playerctl $*\" >> {}\ntouch {}\n{wait}exit 0\n",
                calls.display(),
                started.display()
            ),
        );
        write(
            "hyprctl",
            format!(
                "#!/bin/sh\necho \"hyprctl $*\" >> {}\ncase \"$*\" in\n  \"-j clients\") echo '[]' ;;\n  *) echo '{{}}' ;;\nesac\n",
                calls.display()
            ),
        );
        Self {
            _cleanup: TempDir(dir.clone()),
            dir,
        }
    }

    /// What the stand-ins were asked to do: the acting calls only (`playerctl`, and
    /// `hyprctl dispatch`), not the reads.
    fn acts(&self) -> Vec<String> {
        std::fs::read_to_string(self.dir.join("calls"))
            .unwrap_or_default()
            .lines()
            .filter(|l| l.starts_with("playerctl") || l.starts_with("hyprctl dispatch"))
            .map(str::to_string)
            .collect()
    }
}

/// K6 (daemon): an ask held at its desktop step and then cancelled sends nothing to the
/// OS: the stand-ins recorded no acting call, and the goal's end says `prevented`. The
/// held reply is cut off by the daemon's own 15 s model-call timeout, so the cancel must
/// come inside that (it does, by far).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_cancel_held_at_the_step_sends_nothing_and_is_prevented() {
    let shims = Shims::new("held", false);
    let mut rig = rig("step", Some(&shims.dir)).await;
    let id = rig.ask_until_held("step", "pause the music").await;
    let (r, _) = rig.cancel(&id).await;
    assert_eq!(r["result"]["cancel"], "acknowledged", "{r}");
    let last = rig.ended(&id).await;
    assert_eq!(last["outcome"], "cancelled", "{last}");
    assert_eq!(last["cancel"], "prevented", "{last}");
    assert!(
        shims.acts().is_empty(),
        "nothing acted on the OS: {:?}",
        shims.acts()
    );
}

/// K6 (daemon): a cancel after the acting program started is `dispatched`: the reply and
/// the goal's end say it was sent (`terminating` while it still runs), and the stand-in
/// recorded exactly one call.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_cancel_after_the_acting_program_started_is_dispatched() {
    let shims = Shims::new("started", true);
    let mut rig = rig("never", Some(&shims.dir)).await;
    let token = rig.token.clone();
    let (a, _) = rig
        .call(
            "ask",
            "planner.goal",
            serde_json::json!({ "token": token, "goal": "pause the music" }),
        )
        .await;
    let id = a["result"]["request_id"].as_str().unwrap().to_string();
    let started = shims.dir.join("started");
    until("the acting program to start", 60, || {
        started.exists().then_some(())
    })
    .await;
    let (r, _) = rig.cancel(&id).await;
    assert_eq!(r["result"]["dispatched"], true, "{r}");
    assert!(
        matches!(
            r["result"]["cancel"].as_str(),
            Some("terminating" | "dispatched")
        ),
        "{r}"
    );
    let last = rig.ended(&id).await;
    assert_eq!(last["outcome"], "cancelled", "{last}");
    assert!(
        matches!(last["cancel"].as_str(), Some("terminating" | "dispatched")),
        "{last}"
    );
    std::fs::write(shims.dir.join("release"), "").unwrap();
    let state_file = rig.state_file.clone();
    let released = until("the program to return and be reported", 60, || {
        state(&state_file)
            .map(|d| d["last_goal"].clone())
            .filter(|l| l["id"] == id.as_str() && l["released_ms"].is_u64())
    })
    .await;
    assert_eq!(released["cancel"], "dispatched", "{released}");
    assert_eq!(shims.acts(), vec!["playerctl pause".to_string()]);
}

/// K7 (D11-D12, daemon): a terminal command that acts and then fails is not run again.
/// The command appends a line to a marker file and then ends the shell (`exit`), so the
/// terminal reports that the session closed: the command was sent and may have done its
/// work. The Executive used to run it three times (three marker lines); it must run it
/// once, and the answer says so plainly. The marker file counts the runs, so no timing
/// stands in for anything: the goal has ended when `last_goal` says so, and every attempt
/// it would make has been made by then.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_terminal_command_that_acts_then_fails_runs_once_and_says_it_may_have_run() {
    let mut rig = rig("never", None).await;
    let marker = rig.state_file.parent().unwrap().join("marker");
    let command = format!("echo hit >> {}; exit 3", marker.display());
    let card = rig.card_for(&command).await;
    let token = rig.token.clone();
    let (a, _) = rig
        .call(
            "ask",
            "planner.goal",
            serde_json::json!({
                "token": token,
                "goal": format!("run {command}"),
                "confirm": command,
                "confirm_id": card,
            }),
        )
        .await;
    let id = a["result"]["request_id"].as_str().unwrap().to_string();
    let last = rig.ended(&id).await;
    assert_eq!(last["outcome"], "failed", "{last}");
    let said = last["error"].as_str().unwrap_or_default();
    assert!(
        said.contains("It may already have run; I did not retry it."),
        "the answer says it was not retried: {last}"
    );
    assert_eq!(last["retry_withheld"], "dispatched", "{last}");
    let runs = std::fs::read_to_string(&marker).unwrap_or_default();
    assert_eq!(
        runs.lines().count(),
        1,
        "the command acted exactly once (three times before): {runs:?}"
    );
}

/// K9 (D13-D14, daemon): a command that fails is not a success. The terminal used to be
/// "successful" whenever the shell answered, whatever the command's exit status; now the
/// goal ends as failed, the answer says the exit code, the goal's `effect` is `failed`, and
/// the command ran once.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_command_that_exits_non_zero_is_a_failure_that_says_its_exit_code() {
    let mut rig = rig("never", None).await;
    let marker = rig.state_file.parent().unwrap().join("marker");
    let command = format!(
        "echo hit >> {}; ls /friday-no-such-folder",
        marker.display()
    );
    let card = rig.card_for(&command).await;
    let token = rig.token.clone();
    let (a, _) = rig
        .call(
            "ask",
            "planner.goal",
            serde_json::json!({
                "token": token,
                "goal": format!("run {command}"),
                "confirm": command,
                "confirm_id": card,
            }),
        )
        .await;
    let id = a["result"]["request_id"].as_str().unwrap().to_string();
    let last = rig.ended(&id).await;
    assert_eq!(last["outcome"], "failed", "not a success: {last}");
    let said = last["error"].as_str().unwrap_or_default();
    assert!(
        said.contains("exit status 2"),
        "the exit code is in the answer: {last}"
    );
    assert_eq!(last["effect"], "failed", "{last}");
    assert_eq!(
        std::fs::read_to_string(&marker)
            .unwrap_or_default()
            .lines()
            .count(),
        1,
        "it ran once, and was not tried again"
    );
}

/// A command that succeeds is `dispatched` (the shell took it and it exited 0), never
/// "verified": nothing looked at its effect. The answer is not worded as checked either.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_command_that_exits_zero_is_dispatched_not_verified() {
    let mut rig = rig("never", None).await;
    let command = "echo fine";
    // A harmless command needs no yes, so none is sent.
    let token = rig.token.clone();
    let (a, _) = rig
        .call(
            "ask",
            "planner.goal",
            serde_json::json!({ "token": token, "goal": format!("run {command}") }),
        )
        .await;
    let id = a["result"]["request_id"].as_str().unwrap().to_string();
    let last = rig.ended(&id).await;
    assert_eq!(last["outcome"], "completed", "{last}");
    assert_eq!(last["effect"], "dispatched", "{last}");
    let evidence = last["evidence"].as_str().unwrap_or_default();
    assert!(
        !evidence.starts_with("checked"),
        "never worded as checked: {last}"
    );
}

/// K9 (daemon): an ask that launches an app through the stand-ins (a made-up menu, a
/// `gtk-launch` that records the call) ends `effect: dispatched`: the launch was requested,
/// and nothing saw a window. The answer and the label never say it is open, checked or
/// verified. Holds at any runner speed: it asserts what the goal says, not when.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_launch_through_the_stand_in_ends_dispatched_and_is_never_called_open() {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let dir = std::env::temp_dir().join(format!("friday-k9-launch-{}-{nanos}", std::process::id()));
    let _cleanup = TempDir(dir.clone());
    let (bin, menu) = (dir.join("bin"), dir.join("share"));
    let menu_apps = menu.join("applications");
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::create_dir_all(menu.join("applications")).unwrap();
    std::fs::write(
        menu.join("applications/brave-browser.desktop"),
        "[Desktop Entry]\nType=Application\nName=Brave Web Browser\nGenericName=Web Browser\nExec=brave %U\n",
    )
    .unwrap();
    let launched = dir.join("launched");
    let write = |prog: &str, body: String| {
        use std::os::unix::fs::PermissionsExt;
        let path = bin.join(prog);
        std::fs::write(&path, body).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    };
    write(
        "gtk-launch",
        format!(
            "#!/bin/sh\n[ \"$1\" = \"--\" ] && shift\necho \"$*\" >> {}\n",
            launched.display()
        ),
    );
    write(
        "hyprctl",
        "#!/bin/sh\ncase \"$*\" in\n  \"-j clients\") echo '[]' ;;\n  *) echo '{}' ;;\nesac\n"
            .to_string(),
    );
    let mut rig = rig_with(
        "never",
        Some(&bin),
        &[
            ("FRIDAY_TEST_APP_DIRS", menu_apps.as_path()),
            ("FRIDAY_UI_ENGINE", Path::new("agent-desktop")),
        ],
    )
    .await;
    let token = rig.token.clone();
    let (a, _) = rig
        .call(
            "ask",
            "planner.goal",
            serde_json::json!({ "token": token, "goal": "launch the brave browser (findlaunch-e2e brave)" }),
        )
        .await;
    let id = a["result"]["request_id"].as_str().unwrap().to_string();
    let last = rig.ended(&id).await;
    assert_eq!(last["outcome"], "completed", "{last}");
    assert_eq!(
        std::fs::read_to_string(&launched)
            .unwrap_or_default()
            .trim(),
        "brave-browser",
        "the stand-in was asked to start exactly the one app: {last}"
    );
    assert_eq!(last["effect"], "dispatched", "{last}");
    let said = last["result"].as_str().unwrap_or_default().to_lowercase();
    for word in ["open", "verified", "checked"] {
        assert!(
            !said.contains(word),
            "the answer says {word:?} without a check: {last}"
        );
    }
    let evidence = last["evidence"].as_str().unwrap_or_default();
    assert!(!evidence.starts_with("checked"), "{last}");
}
