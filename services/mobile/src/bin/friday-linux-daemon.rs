//! FRIDAY Linux Daemon (R5-1-1) — the goal-owning Linux-graphical service that
//! bridges the Quickshell desktop to the FRIDAY runtime.
//!
//! ```text
//! FRIDAY runtime (EventBus)
//!      ├─ GoalRunner   ──▶ runs real Executive over real evidence adapters
//!      └─ shell_state  ──▶ ~/.local/state/friday/state.json  (file-backed contract)
//!             │
//!   WsServer (127.0.0.1:18432, loopback, token-gated) ◀── command ingress
//!             │  CommandGateway ──▶ plan.goal / task.* / system.info
//! ```
//!
//! The thin vertical slice that proves the two worlds live together:
//! boot → daemon starts → shell discovers `friday.shell` → shell renders live
//! state from `state.json` → shell issues one controlled command
//! (`planner.goal`) → the daemon runs it. No new IPC framework, no second event
//! bus, no second shell architecture. Reuses `GoalRunner`, `Executive`, the
//! evidence adapters, `WsServer`, `CommandGateway`, and
//! `VoiceIntake` exactly as the mobile daemon wires them, and adds only the
//! Linux-graphical pieces that were greenfield: goal ownership, `state.json`,
//! SIGTERM shutdown, and systemd readiness.

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use friday_context_collector::{ContextCollector, RealCommandRunner};
use friday_core::runtime::Friday;
use friday_goal_execution::MemoryJournal;
use friday_intelligence::InferenceFabric;
use friday_mobile::shell_state::{CommandRecord, ShellState};
use friday_mobile::{CommandGateway, GoalRunner, VoiceConfig, VoiceIntake, WsServer};
use tokio::sync::broadcast;
use tokio::sync::Mutex;

/// Default loopback address for the shell ingress. Intentional: the coarse
/// trust boundary is the loopback bind itself (never `0.0.0.0` for the shell).
const DEFAULT_LISTEN: &str = "127.0.0.1:18432";

/// Emit sd_notify readiness/stopping to systemd without a crate dependency.
/// `$NOTIFY_SOCKET` carries an AF_UNIX datagram socket; `READY=1` is enough for
/// a `Type=notify` user service. No socket = no-op (running under a bare
/// shell, not systemd).
#[cfg(unix)]
fn sd_notify(msg: &str) {
    let Ok(sock) = std::env::var("NOTIFY_SOCKET") else {
        return;
    };
    if sock.is_empty() {
        return;
    }
    use std::os::unix::net::UnixDatagram;
    let Ok(s) = UnixDatagram::unbound() else {
        return;
    };
    let _ = s.connect(&sock);
    let _ = s.send(msg.as_bytes());
}

#[cfg(not(unix))]
fn sd_notify(_msg: &str) {}

/// How often to tell systemd the daemon is alive, from the `WATCHDOG_USEC`
/// it passes to a unit with `WatchdogSec=`: a quarter of the limit, never
/// under a second. None when the unit has no watchdog (a bare shell, or
/// another init), so nothing runs there.
fn watchdog_interval(usec: Option<&str>) -> Option<Duration> {
    let usec: u64 = usec?.trim().parse().ok().filter(|u| *u > 0)?;
    Some(Duration::from_micros(usec / 4).max(Duration::from_secs(1)))
}

/// Generate a per-run session token the shell must present on command ingress.
fn generate_token() -> String {
    use rand::Rng;
    let mut rng = rand::thread_rng();
    let mut bytes = [0u8; 16];
    rng.fill(&mut bytes);
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// The refusal for a command that doesn't carry the run's token, or `None` if it does.
fn token_refusal(
    cmd: &friday_mobile::transport::Command,
    token: &str,
) -> Option<friday_mobile::protocol::ServerMessage> {
    let presented = cmd
        .params
        .get("token")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    if !presented.is_empty() && presented == token {
        return None;
    }
    Some(friday_mobile::protocol::ServerMessage::CommandResult {
        id: cmd.id.clone(),
        ok: false,
        result: serde_json::json!({ "error": "forbidden: missing or invalid token" }),
    })
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Atomically write the state document (tmp + rename) so any inotify watch
/// never observes a half-written file. Owner-only (0600): it carries the
/// session token that authorizes commands.
fn write_state(path: &std::path::Path, value: &serde_json::Value) {
    friday_mobile::shell_state::write_state(path, value);
}

fn render(state: &ShellState) -> serde_json::Value {
    friday_mobile::shell_state::render(state)
}

/// What `--version`, `-V`, `--help` or `-h` print: the daemon starts for nothing else.
fn info_for(arg: Option<&str>) -> Option<String> {
    match arg? {
        "--version" | "-V" => Some(format!("friday-linux-daemon {}", env!("CARGO_PKG_VERSION"))),
        "--help" | "-h" => Some(
            "friday-linux-daemon: the FRIDAY background service (run by systemd as a user unit; \
             friday daemon start|stop|restart|logs, friday doctor). It takes no options."
                .to_string(),
        ),
        _ => None,
    }
}

#[tokio::main]
async fn main() {
    if let Some(text) = info_for(std::env::args().nth(1).as_deref()) {
        println!("{text}");
        return;
    }
    friday_core::init_telemetry();
    // Keys kept in the keyring (`friday secrets keychain`), before anything reads them.
    friday_mobile::secrets::resolve_env();
    // A call recording left by a crash is deleted (speaker labels, opt-in).
    friday_mobile::meeting_speakers::sweep_on_start();
    // The timings writer sleeps on its queue; no stage ever has to start it.
    friday_mobile::timings::start_writer();
    tracing::info!("FRIDAY Linux daemon starting (R5-1-1)");

    // Snapshot the running executable identity to detect on-disk binary upgrades (e.g. pacman -Syu).
    let exe_path = match std::env::current_exe() {
        Ok(p) => Some(p),
        Err(e) => {
            tracing::warn!("cannot determine current exe path: {e}");
            None
        }
    };
    let initial_exe = exe_path
        .as_deref()
        .and_then(|p| friday_mobile::upgrade::ExeSnapshot::from_path(p).ok());

    // Graceful-shutdown flag shared with the signal handler and the WS loop.
    let stopping = Arc::new(AtomicBool::new(false));

    // Real FRIDAY runtime — the event bus every subsystem publishes to.
    let friday = Friday::new();
    let bus = friday.bus().clone();

    let explicit_listen: Option<SocketAddr> = std::env::var("FRIDAY_LISTEN")
        .ok()
        .and_then(|s| s.parse().ok());
    let listen: SocketAddr = explicit_listen.unwrap_or_else(|| DEFAULT_LISTEN.parse().unwrap());
    if !listen.ip().is_loopback() {
        tracing::warn!(
            "listen {listen} is not loopback; the shell contract expects loopback as the trust boundary"
        );
    }
    // Bind up front so the real address can be published in state.json. The
    // default port may belong to another user's daemon on the same machine;
    // then take any free loopback port (clients read `listen` from
    // state.json). An explicitly configured FRIDAY_LISTEN must be honoured or
    // fail.
    let listener = match tokio::net::TcpListener::bind(listen).await {
        Ok(l) => Ok(l),
        Err(e) if explicit_listen.is_none() && e.kind() == std::io::ErrorKind::AddrInUse => {
            tracing::warn!(
                "{listen} is in use (another user's FRIDAY?); using a free loopback port"
            );
            tokio::net::TcpListener::bind("127.0.0.1:0").await
        }
        Err(e) => Err(e),
    };

    // Shell ingress: loopback WebSocket, NO QR-pair auth (same host; the
    // loopback bind + per-run session token are the trust boundary).
    // The token is made first: it also gates what goes out (questions,
    // context, answers), not only the commands that come in.
    let token = generate_token();
    let mut server = WsServer::new(listen)
        .with_require_auth(false)
        .with_client_token(token.clone());
    tracing::info!("shell command ingress on {listen} (loopback, token-gated)");
    let outbound: broadcast::Sender<_> = server.broadcast_tx();
    let sessions = server.sessions();
    let friday_mobile::transport::CommandQueues {
        control: mut control_ingress,
        ordinary: mut ingress,
    } = server.take_command_queues();

    // The file-backed shell-state contract.
    let state_path = if let Ok(p) = std::env::var("FRIDAY_STATE_FILE") {
        PathBuf::from(p)
    } else {
        ShellState::default_path()
    };
    tracing::info!("shell state at {}", state_path.display());

    let state = Arc::new(Mutex::new(ShellState::starting(token.clone())));
    let listener = match listener {
        Ok(l) => l,
        Err(e) => {
            tracing::error!("cannot bind the command ingress on {listen}: {e}");
            let mut st = state.lock().await;
            st.status = "failed".into();
            write_state(&state_path, &render(&st));
            std::process::exit(1);
        }
    };
    let bound = listener
        .local_addr()
        .map(|a| a.to_string())
        .unwrap_or_else(|_| listen.to_string());
    state.lock().await.listen = bound.clone();
    tracing::info!("shell command ingress bound on {bound}");

    // Seed initial `starting` document so the shell sees something on first read.
    write_state(&state_path, &render(&*state.lock().await));

    // No standing system probe here: nothing on the desktop reads its
    // samples, and scanning every process every 2 s (and rewriting
    // state.json each time) was most of the idle daemon's CPU.
    // `friday-ctl system-info` still samples on request.

    // Model-backed investigation + heuristic fallback. Bounded request avoids
    // a hung-local-model stall (same fabric tuning as the mobile daemon).
    // Provider health and metrics live next to state.json (not in whatever
    // directory the daemon happened to start in, where another run's open
    // circuits would be inherited).
    let fabric_dir = state_path
        .parent()
        .map(|d| d.join("fabric"))
        .unwrap_or_else(|| std::path::PathBuf::from(".fabric"));
    let mut fabric = InferenceFabric::default_from_env_in(&fabric_dir);
    // Private mode turned on while this runs (`friday private on` writes its marker first):
    // the fabric asks once per request and then routes to local models only (K10).
    fabric.private_probe = Some(friday_mobile::find_launch::private_live);
    fabric.request_timeout = Some(Duration::from_secs(15));
    // Vision models require extra transmission and token encoding time for large
    // screenshot PNGs (2-8 MB), so screen asks get 45 s while text asks stay at 15 s.
    fabric.screen_request_timeout = Some(Duration::from_secs(45));
    // A busy free provider that hasn't started answering after 8 s hands over
    // to the next one instead of costing the whole 15 s (text asks only).
    fabric.first_words_timeout = Some(Duration::from_secs(8));
    // Private mode, from its variable or its marker (K10): these refreshes reach the
    // provider hosts, so none is made.
    if fabric.is_private() {
        tracing::info!("[providers] private mode: no catalog refresh; using built-in models");
    } else {
        // OpenCode Zen (the keyless default) rotates its free models: swap the
        // static fallback for the live free lineup. Bounded so a slow or offline
        // network never delays startup.
        match tokio::time::timeout(Duration::from_secs(8), fabric.refresh_opencode_catalog()).await
        {
            Ok(true) => tracing::info!("[providers] OpenCode Zen: live free models loaded"),
            _ => tracing::warn!(
                "[providers] OpenCode Zen catalog unavailable; using built-in free models"
            ),
        }
        // Kilo (keyless fallback) also rotates its free lineup: swap static
        // models for live ones when registered.
        if fabric.providers.contains_key("kilo") {
            match tokio::time::timeout(Duration::from_secs(8), fabric.refresh_kilo_catalog()).await
            {
                Ok(true) => tracing::info!("[providers] Kilo: live free models loaded"),
                _ => tracing::warn!(
                    "[providers] Kilo catalog unavailable; using built-in free models"
                ),
            }
        }
        // Empero (bring your own key): its chat models come from its public list.
        if fabric.providers.contains_key("empero") {
            match tokio::time::timeout(Duration::from_secs(8), fabric.refresh_empero_catalog())
                .await
            {
                Ok(true) => tracing::info!("[providers] Empero: live model list loaded"),
                _ => tracing::warn!("[providers] Empero list unavailable; using built-in models"),
            }
        }
    }
    let fabric = Arc::new(fabric);
    {
        let mut st = state.lock().await;
        st.r#private = fabric.private_mode;
    }
    tracing::info!(
        "[Investigation] fabric: {} providers / {} models registered",
        fabric.providers.len(),
        fabric.models.len()
    );

    // Persistent memory: one durable journal backs the Executive's admission
    // gate + memory tools. Episodes survive restarts.
    let memory_dir = friday_mobile::shell_state::memory_dir(
        std::env::var("FRIDAY_MEMORY_DIR").ok(),
        &state_path,
        std::path::Path::new("friday-data"),
    );
    let _ = std::fs::create_dir_all(&memory_dir);
    // A journal that can't be opened (a read-only or full disk) must not stop
    // FRIDAY: it runs with a memory kept for this run only, and says so.
    let journal = match MemoryJournal::open(memory_dir.join("episodes.jsonl")) {
        Ok(j) => j,
        Err(e) => {
            tracing::error!("can't open the memory journal ({e}); remembering this run only");
            let tmp = std::env::temp_dir().join(format!("friday-memory-{}", std::process::id()));
            MemoryJournal::open(tmp.join("episodes.jsonl")).expect("a journal in the temp folder")
        }
    };
    tracing::info!(
        "persistent memory journal at {}/episodes.jsonl: {} episode(s) replayed",
        memory_dir.display(),
        journal.len()
    );

    // Voice: configuration, never a requirement — a spoken turn becomes a
    // `plan.goal`, exactly like a typed goal.
    let voice = VoiceConfig::from_env();
    {
        let mut st = state.lock().await;
        st.voice = match &voice {
            VoiceConfig::Enabled(_) => "on".into(),
            VoiceConfig::Disabled => "off".into(),
            VoiceConfig::Misconfigured(_) => "misconfigured".into(),
        };
    }
    if let VoiceConfig::Enabled(cfg) = &voice {
        tracing::info!(
            "[voice] LIVE ON: real mic -> whisper (exe={}, model={})",
            cfg.executable.display(),
            cfg.model.display()
        );
    }
    if let Some(mic) = voice.sensor() {
        tracing::info!(
            "[voice] intake active: spoken turns enter plan.goal (capture: {}, endpoint: {})",
            mic.capture_available(),
            mic.capture_device_id()
        );
        let intake = VoiceIntake::new(bus.clone(), mic);
        tokio::spawn(intake.run(Duration::from_secs(1)));
    }
    write_state(&state_path, &render(&*state.lock().await));

    // R5-2-5-2: the explicit Screen context read.
    //   ContextCollector (real OS) → ContextGate → EgressGate → FabricSeam.
    // The screenshot goes to a vision model routed like any ask (the user's
    // provider before keyless OpenCode Zen), unless FRIDAY_CONTEXT_PROVIDER
    // names one provider to always use.
    let context_provider = std::env::var("FRIDAY_CONTEXT_PROVIDER")
        .ok()
        .filter(|p| !p.trim().is_empty());
    let context_label = context_provider.as_deref().unwrap_or("routed");
    let mut screen_reader = friday_mobile::context_read::ScreenReader::new(
        ContextCollector::new(RealCommandRunner::default()),
        friday_mobile::context_read::FabricProviderSeam::new(
            fabric.clone(),
            context_provider.as_deref(),
        ),
        context_label,
    );
    // On unless turned off (`friday screen-text off`, FRIDAY_SCREEN_TEXT=0): a
    // window whose app exposes enough words is asked about as text, which is
    // faster and sends less than a screenshot; otherwise the screenshot goes.
    // (A window's words can include text scrolled out of view, so it can be
    // turned off.) Off, the words are still read here, only so a screenshot
    // that shows a key never leaves (screen-secret-check).
    if let Some(ui) = friday_mobile::agent_desktop::detect().await {
        screen_reader = screen_reader.with_text(Arc::new(ui));
    }
    // A picked area's words, read by tesseract here; without tesseract (or
    // with too few words) the picture goes, as before.
    screen_reader = screen_reader.with_area_text(Arc::new(
        friday_mobile::context_read::LocalOcr::for_this_os(),
    ));
    if std::env::var("FRIDAY_SCREEN_TEXT").is_ok_and(|v| matches!(v.trim(), "0" | "false")) {
        screen_reader = screen_reader.check_only();
    }
    // "Where is ...?" and a point ask read the controls of the window in front:
    // on the accessibility bus on Linux, through the windows host's UI
    // Automation on Windows.
    #[cfg(target_os = "linux")]
    {
        screen_reader =
            screen_reader.with_controls(Arc::new(friday_mobile::show_me::AtspiControls));
    }
    #[cfg(windows)]
    {
        screen_reader = screen_reader.with_controls(Arc::new(
            friday_mobile::show_me_uia::UiaControls::for_current_session(),
        ));
    }
    // End-to-end tests (debug builds only) feed a fixed control list from a file.
    #[cfg(debug_assertions)]
    if let Some(file) = std::env::var_os("FRIDAY_TEST_CONTROLS") {
        screen_reader = screen_reader
            .with_controls(Arc::new(friday_mobile::show_me::FileControls(file.into())));
    }
    let screen_reader = Arc::new(screen_reader);
    tracing::info!(
        "[context.read] Screen reader armed (collector=Real, provider={context_label}); no ambient capture"
    );

    // The daemon never writes another tool's settings: the hooks in Claude
    // Code and agy are added only by the person's `friday feature
    // agent-control on`.

    // opencode sessions the person started: with `agent-control` on, FRIDAY
    // follows opencode's service and answers the routine permissions it
    // announces. The watcher looks at the switch each time round (every 30
    // s), so turning it on or off needs no restart, and while it is off it
    // reads nothing of opencode's.
    tokio::spawn(friday_mobile::agent_opencode::watch(
        friday_mobile::agent_runs::runs_dir(),
    ));

    // Standing tasks: run what is due ("every morning ...") as the person's
    // own ask would run: `friday ask` on Linux, the tray on Windows.
    if friday_mobile::standing::enabled() {
        #[cfg(windows)]
        let runner = Arc::new(friday_mobile::standing::TrayQueue(
            friday_mobile::standing::tray_queue_path(),
        ));
        #[cfg(not(windows))]
        let runner = Arc::new(friday_mobile::standing::FridayAsk);
        tokio::spawn(friday_mobile::standing::run_loop(
            friday_mobile::standing::store_path(),
            runner,
        ));
    }

    // The assistant loop. Consumes `plan.goal` and runs each goal through the
    // real Executive with real evidence adapters.
    let goal_runner = GoalRunner::with_fabric_and_memory(bus.clone(), fabric, journal, voice)
        .with_conversations(state_path.with_file_name("conversations.json"))
        .with_lessons(state_path.with_file_name("lessons.jsonl"))
        .with_timeline(
            state_path
                .parent()
                .map(Path::to_path_buf)
                .unwrap_or_default(),
        )
        .start();
    // The Telegram bridge: idle (no network) until its switch is on and a chat is paired.
    friday_mobile::chat_run::start();
    let screen_ask = friday_mobile::context_read::ScreenAskManager::new(screen_reader.clone())
        .with_bus(bus.clone());

    // Watch for package upgrades: if the binary on disk was replaced (e.g. pacman -Syu)
    // and no goal or screen ask is in flight, restart the daemon so systemd starts
    // the new executable.
    if let (Some(exe_path), Some(initial_exe)) = (exe_path, initial_exe) {
        let goal_runner = goal_runner.clone();
        let screen_ask_watch = screen_ask.clone();
        let state_upgrade = state.clone();
        let state_upgrade_path = state_path.clone();
        let stopping_upgrade = stopping.clone();

        tokio::spawn(async move {
            let mut interval = tokio::time::interval(Duration::from_secs(30));
            interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            // Skip the immediate initial tick so the first check runs after ~30 s.
            interval.tick().await;

            loop {
                interval.tick().await;
                if stopping_upgrade.load(Ordering::Relaxed) {
                    break;
                }

                if friday_mobile::upgrade::is_self_replaced(&initial_exe, &exe_path) {
                    let idle = goal_runner.is_idle() && !screen_ask_watch.is_in_flight().await;
                    if idle {
                        tracing::info!("friday-linux-daemon was upgraded; restarting");
                        eprintln!("friday-linux-daemon was upgraded; restarting");
                        let mut st = state_upgrade.lock().await;
                        st.status = "stopping".into();
                        write_state(&state_upgrade_path, &render(&st));
                        drop(st);
                        std::process::exit(1);
                    } else {
                        tracing::debug!(
                            "upgrade detected, but goal or screen ask is in flight; delaying restart"
                        );
                    }
                }
            }
        });
    }

    // State writer: keep `state.json` in step with bus lifecycle events and a
    // heartbeat so the shell always has fresh truth even when idle. It survives
    // a lag (K1): it counts what it missed, rebuilds current and queue from the
    // runner's request table (K3), and keeps writing.
    let state_bus = bus.subscribe();
    let request_table = {
        let goals = goal_runner.clone();
        Arc::new(move || goals.snapshot())
    };
    tokio::spawn(friday_mobile::shell_state::run_state_writer(
        state_bus,
        state.clone(),
        state_path.clone(),
        stopping.clone(),
        Duration::from_secs(30),
        Some(request_table),
    ));

    // Translate shell commands → real bus events, and echo the accepted one
    // into state.json so the UI can show it. This is the "one controlled
    // command" surface.
    let gateway =
        CommandGateway::new(bus.clone(), sessions.clone()).with_goals(goal_runner.clone());
    let result_out = outbound.clone();
    let state_cmd_lock = state.clone();
    let state_cmd_path = state_path.clone();

    // Task cancellation listener from the bus (e.g. from mobile or other sources)
    let mut cancel_bus = bus.subscribe();
    let screen_ask_cancel = screen_ask.clone();
    let result_out_cancel = outbound.clone();
    let state_cancel_lock = state.clone();
    let state_cancel_path = state_path.clone();
    // What only helped with one moment goes on its own: at start, then daily.
    {
        // The same state folder the rest of FRIDAY uses (FRIDAY_STATE_FILE's).
        let state_dir = friday_intelligence::egress::default_state_dir();
        friday_mobile::auto_disable::sync_version(&state_dir);
        tokio::spawn(async move {
            loop {
                if friday_mobile::features::on("retention") {
                    let gone =
                        friday_mobile::retention::sweep(&state_dir, chrono::Utc::now().timestamp());
                    if gone > 0 {
                        tracing::info!("[retention] removed {gone} old records");
                    }
                }
                tokio::time::sleep(Duration::from_secs(24 * 60 * 60)).await;
            }
        });
    }
    tokio::spawn(async move {
        while let Some(ev) = friday_mobile::next_event(&mut cancel_bus).await {
            if ev.kind == "task.cancel" {
                let task_id = ev
                    .payload
                    .get("task_id")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                screen_ask_cancel
                    .cancel(
                        task_id,
                        &result_out_cancel,
                        &state_cancel_lock,
                        &state_cancel_path,
                    )
                    .await;
            }
        }
    });

    // Control lane (cancel, pause): its own consumer, so a cancel never waits behind
    // ordinary commands. The token is checked against the run's token (it never
    // changes), not under the state lock the ordinary consumer writes under. The
    // gateway cancels or pauses by request id through the runner's control handle, in
    // one short critical section: it never waits for the runner, the Executive or a
    // `state.json` write (a screen ask's state record goes on its own task), and the
    // reply says what became of the request. The `task.*` event is still published
    // for observers.
    let control_gateway =
        CommandGateway::new(bus.clone(), sessions.clone()).with_goals(goal_runner.clone());
    let control_out = outbound.clone();
    let control_token = token.clone();
    let screen_ask_control = screen_ask.clone();
    let state_control_lock = state.clone();
    let state_control_path = state_path.clone();
    tokio::spawn(async move {
        while let Some(cmd) = control_ingress.recv().await {
            if let Some(refusal) = token_refusal(&cmd, &control_token) {
                let _ = control_out.send(refusal);
                continue;
            }
            // A screen ask is cancelled by its command id, and answers on its own: it is
            // stopped and its consent revoked before the reply below; only the
            // `state.json` record and its answer go on a task.
            if cmd.method == friday_mobile::method::TASK_CANCEL {
                let task_id = cmd
                    .params
                    .get("task_id")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                if let Some(ask_id) = screen_ask_control.stop(task_id).await {
                    let out = control_out.clone();
                    let state_lock = state_control_lock.clone();
                    let state_path = state_control_path.clone();
                    tokio::spawn(async move {
                        friday_mobile::context_read::announce_screen_cancel(
                            ask_id,
                            &out,
                            &state_lock,
                            &state_path,
                        )
                        .await;
                    });
                }
            }
            let result = control_gateway.dispatch(&cmd).await;
            let _ = control_out.send(result);
        }
    });

    // Ordinary lane: everything else, one at a time.
    let ordinary_token = token.clone();
    tokio::spawn(async move {
        while let Some(cmd) = ingress.recv().await {
            // Token gate: reject commands that don't present the current token.
            if let Some(refusal) = token_refusal(&cmd, &ordinary_token) {
                let _ = result_out.send(refusal);
                continue;
            }
            // R5-2-5-2: explicit Screen context read. Scoped to `Screen` only;
            // never ambient. Consent is a per-use, request-attributable opt-in.
            // Screen asks run in their own tokio task; at most one runs at a time.
            if cmd.method == friday_mobile::method::CONTEXT_READ
                || cmd.method == friday_mobile::method::UI_WHERE
            {
                if let Err(err_msg) = screen_ask
                    .try_start(
                        &cmd,
                        result_out.clone(),
                        state_cmd_lock.clone(),
                        state_cmd_path.clone(),
                    )
                    .await
                {
                    let _ = result_out.send(err_msg);
                }
                continue;
            }
            if cmd.method == friday_mobile::method::PLANNER_GOAL {
                let goal = cmd
                    .params
                    .get("goal")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string());
                let mut st = state_cmd_lock.lock().await;
                let prev = st.command.take();
                st.command = Some(CommandRecord {
                    method: cmd.method.clone(),
                    accepted_ms: now_ms(),
                    goal,
                });
                if let Err(e) =
                    friday_mobile::shell_state::try_write_state(&state_cmd_path, &render(&st))
                {
                    st.command = prev;
                    drop(st);
                    tracing::warn!(
                        "state: cannot record start of goal in {}: {e}",
                        state_cmd_path.display()
                    );
                    let _ =
                        result_out.send(friday_mobile::protocol::ServerMessage::CommandResult {
                            id: cmd.id.clone(),
                            ok: false,
                            result: serde_json::json!({
                                "error": friday_mobile::failures::plain_state_error(&e)
                            }),
                        });
                    continue;
                }
            }
            let result = gateway.dispatch(&cmd).await;
            // A broadcast send fails when no client is connected (the asker
            // went away first): drop the result, never the loop, or every
            // later command goes unanswered (same as the bus bridge).
            let _ = result_out.send(result);
        }
    });

    // Signal handling: SIGTERM/SIGINT → graceful stop. The ws loop below
    // selects on `stopping`.
    #[cfg(unix)]
    {
        use tokio::signal::unix::{signal, SignalKind};
        let flag = stopping.clone();
        tokio::spawn(async move {
            let mut term = signal(SignalKind::terminate()).expect("install SIGTERM handler");
            let mut int = signal(SignalKind::interrupt()).expect("install SIGINT handler");
            tokio::select! {
                _ = term.recv() => { flag.store(true, Ordering::Relaxed); }
                _ = int.recv() => { flag.store(true, Ordering::Relaxed); }
            }
            STOP_NOTIFY.notify_one();
        });
    }
    #[cfg(not(unix))]
    {
        let flag = stopping.clone();
        tokio::spawn(async move {
            tokio::signal::ctrl_c().await.ok();
            flag.store(true, Ordering::Relaxed);
            STOP_NOTIFY.notify_one();
        });
    }

    // systemd readiness (no-op without NOTIFY_SOCKET).
    sd_notify("READY=1\nSTATUS=FRIDAY running\n");
    // A hung daemon is restarted by systemd when it stops reporting in. The
    // report comes from the async runtime itself, so it proves the daemon is
    // running and not only that the process exists.
    if let Some(every) = watchdog_interval(std::env::var("WATCHDOG_USEC").ok().as_deref()) {
        tokio::spawn(async move {
            let mut tick = tokio::time::interval(every);
            tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            loop {
                tick.tick().await;
                // Switch `daemon-watchdog`: while it is on only the runtime reports in.
                if friday_mobile::features::on("daemon-watchdog") {
                    sd_notify("WATCHDOG=1");
                }
            }
        });
        // While it is off a plain thread reports in instead, so a hung
        // runtime is no longer restarted.
        std::thread::spawn(move || loop {
            std::thread::sleep(every);
            if !friday_mobile::features::on("daemon-watchdog") {
                sd_notify("WATCHDOG=1");
            }
        });
    }
    // Knows the moment a service fails, and when the computer struggles
    // (no polling: systemd and the kernel tell it).
    let state_dir = friday_mobile::shell_state::ShellState::default_path()
        .parent()
        .map(std::path::Path::to_path_buf)
        .unwrap_or_default();
    friday_mobile::unit_watch::start(state_dir.clone());
    friday_mobile::crash_watch::start(state_dir.clone());
    friday_mobile::win_watch::start(state_dir.clone());
    friday_mobile::pressure_watch::start(state_dir.clone());
    // Reflexes: events from mail triage and the calendar, when you turned them on.
    friday_mobile::reflex_run::start(state_dir.clone());
    // The morning digest: one card a day, when you turned it on.
    friday_mobile::digest::start(state_dir.clone());
    // The break nudge: one timer, only when you turned it on.
    friday_mobile::breaks::start(state_dir.clone());
    #[cfg(target_os = "linux")]
    friday_mobile::power_profile::start(state_dir.clone());

    // Mark state `running` and publish once for the shell's first read.
    {
        let mut st = state.lock().await;
        st.status = "running".into();
        write_state(&state_path, &render(&st));
    }

    tracing::info!("FRIDAY linux daemon listening on {listen}");

    // Run the WS server until told to stop.
    let failed = tokio::select! {
        r = server.run_on(listener) => {
            match r {
                Ok(()) => {
                    tracing::info!("shell ingress closed cleanly");
                    false
                }
                Err(e) => {
                    // e.g. another daemon (another user's session) already owns
                    // the port. Treat it as a failure, not a clean stop.
                    tracing::error!("shell ingress stopped: {e}");
                    true
                }
            }
        }
        _ = wait_for_stop(&stopping) => {
            tracing::info!("shutdown requested; stopping cleanly");
            let mut st = state.lock().await;
            st.status = "stopping".into();
            write_state(&state_path, &render(&st));
            false
        }
    };

    // Never leave state.json claiming "running" after exit: the bar, doctor
    // and friday-ctl all trust it.
    {
        let mut st = state.lock().await;
        st.status = if failed { "failed" } else { "stopped" }.into();
        write_state(&state_path, &render(&st));
    }
    #[cfg(target_os = "linux")]
    friday_mobile::power_profile::restore_on_exit(&state_dir).await;
    sd_notify("STOPPING=1\nSTATUS=FRIDAY stopped\n");
    tracing::info!("FRIDAY linux daemon stopped");
    if failed {
        // Non-zero so systemd marks the unit failed and Restart=on-failure
        // retries it.
        std::process::exit(1);
    }
}

/// Woken by the signal tasks, so waiting for a stop costs no timer ticks
/// (it used to poll the flag five times a second, awake for nothing).
static STOP_NOTIFY: tokio::sync::Notify = tokio::sync::Notify::const_new();

async fn wait_for_stop(flag: &Arc<AtomicBool>) {
    while !flag.load(Ordering::Relaxed) {
        STOP_NOTIFY.notified().await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_and_help_print_and_nothing_else_does() {
        assert!(info_for(Some("--version"))
            .unwrap()
            .starts_with("friday-linux-daemon "));
        assert_eq!(info_for(Some("-V")), info_for(Some("--version")));
        assert!(info_for(Some("--help"))
            .unwrap()
            .contains("takes no options"));
        assert_eq!(info_for(Some("-h")), info_for(Some("--help")));
        // No argument (how systemd runs it) and anything else: start as before.
        assert_eq!(info_for(None), None);
        assert_eq!(info_for(Some("--listen")), None);
    }

    #[test]
    fn the_watchdog_reports_in_four_times_a_limit() {
        // 120 s from the unit: every 30 s.
        assert_eq!(
            watchdog_interval(Some("120000000")),
            Some(Duration::from_secs(30))
        );
        // Never faster than once a second; nothing without a watchdog.
        assert_eq!(
            watchdog_interval(Some("1000")),
            Some(Duration::from_secs(1))
        );
        assert_eq!(watchdog_interval(None), None);
        assert_eq!(watchdog_interval(Some("0")), None);
        assert_eq!(watchdog_interval(Some("soon")), None);
    }
}
