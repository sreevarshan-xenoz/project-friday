//! friday-ctl — the shell's one-command interface to the FRIDAY Linux daemon.
//!
//! This is what `friday.shell` (the Quickshell plugin) calls to issue a
//! controlled command from the desktop, and what a human can run from a
//! terminal. It reads the daemon's session token + listen address from the
//! file-backed `state.json` (the same contract the plugin watches), connects
//! to the loopback WebSocket ingress, and sends one `planner.goal` command.
//!
//! Usage:
//!   friday-ctl goal "List the files in this folder"
//!   friday-ctl goal --wait "open chromium"   (block until the goal finishes;
//!                                            exit status = its outcome)
//!   friday-ctl goal --json "..."          (for scripts: waits, prints one
//!                                            JSON object, exit codes in
//!                                            specs/ask-json.md)
//!   friday-ctl goal --wait --stream "..."    (meanwhile print the answer so
//!                                            far: {"partial": ...} lines;
//!                                            also for context screen)
//!   friday-ctl system-info
//!   friday-ctl say "text"              (speak it with FRIDAY's voice on this
//!                                      computer; "-" reads the text from stdin;
//!                                      a new say replaces the one speaking)
//!   friday-ctl say --stop              (stop speaking)
//!   friday-ctl say --setup [linnet]    (download and install the voice, checked
//!                                      against pinned checksums)
//!   friday-ctl cancel                  (cancel the goal in flight)
//!   friday-ctl cancel --id <request>   (cancel that ask by the id `goal` printed,
//!                                      running or still waiting its turn)
//!   friday-ctl result <request>        (how the ask with that id stands, read from
//!                                      state.json: its answer once it ended, `unknown`
//!                                      (exit 6) when FRIDAY has no record of it)
//!   friday-ctl pause                   (pause the goal in flight; the Windows
//!                                      tray does this when you grab the mouse
//!                                      or keyboard while FRIDAY drives the UI)
//!   friday-ctl agent-hook claude|agy   (Claude Code's / agy's permission hook)
//!   friday-ctl agent-hooks on|off|remove|status (agent-control: FRIDAY in your own agent sessions, opt-in)
//!   friday-ctl agent-held [--json] (the last 20 steps the agent firewall held)
//!   friday-ctl context screen          (interactive consent)
//!   friday-ctl context screen --yes    (consent already collected by the shell panel)
//!   friday-ctl context screen --yes --ask "what does this error mean?"
//!                                      (answer a question about the screen)
//!   friday-ctl context screen --yes --picture --ask "what does this error mean?"
//!                                      (answer with a screenshot, not the window's text)
//!
//! The daemon's address comes from `state.json` (`listen`). `FRIDAY_CTL_ADDR`
//! and `FRIDAY_CTL_TOKEN` override the state-file values for
//! scripting/testing. `FRIDAY_CONTEXT_PROVIDER` names the provider a `context
//! screen` share goes to; unset, the daemon routes it to a vision model (the
//! user's provider before keyless OpenCode Zen).

use std::time::Duration;

use friday_mobile::protocol::{decode_server, ClientMessage, ServerMessage};
use friday_mobile::shell_state::ShellState;
use futures::{SinkExt, StreamExt};
use tokio_tungstenite::tungstenite::Message;

/// The disclosure text the terminal chooser must show **before** transmission.
/// Pulled from the frozen ContextGate so the client never duplicates the
/// system-of-record wording. A remote provider disclosure is always present.
fn screen_disclosure() -> String {
    friday_intelligence::ContextGate::new()
        .disclosure_for(
            friday_intelligence::ContextChannel::Screen,
            friday_intelligence::ProviderTarget::Subscription,
        )
        .unwrap_or("This sends a screen capture to a remote provider.")
        .to_string()
}

/// R5-2-5-3: the terminal reference implementation of the consent UX. It
/// explains what would be shared and to whom, shows data-use disclosure, then
/// demands an explicit `y` before anything is sent. Declining returns `false`
/// so the caller can abort before ever contacting the daemon — the provider is
/// guaranteed to see nothing.
fn confirm_context_consent() -> bool {
    let provider = std::env::var("FRIDAY_CONTEXT_PROVIDER")
        .ok()
        .filter(|p| !p.trim().is_empty())
        .unwrap_or_else(|| "your AI provider's vision model".to_string());

    println!("FRIDAY — share the current Screen with the assistant");
    println!();
    println!("What would be shared:");
    println!("  a screen capture of the current display (a still image)");
    println!();
    println!("Provider: {provider}");
    println!("Data use: {}", screen_disclosure());
    println!();
    print!("Share this screen? [y/N] ");
    let _ = std::io::Write::flush(&mut std::io::stdout());

    let mut answer = String::new();
    if std::io::stdin().read_line(&mut answer).is_err() {
        return false;
    }
    answer.trim().eq_ignore_ascii_case("y")
}

/// `friday-ctl say`: no daemon needed, the voice runs here.
/// `friday-ctl watch kitty <socket> <id> <command> | region <geometry> | stop`
/// (see `friday_mobile::watch`). Runs until it has something to say, is
/// replaced or stopped, or two hours pass.
fn watch(args: &[String]) -> std::process::ExitCode {
    use friday_mobile::watch::{self as w, Kitty, Region, RegionEvent};
    use std::process::{Command, ExitCode, Stdio};
    let pidfile = friday_mobile::runtime_dir().join("friday-watch.pid");
    // The watch running now, if any (the pid file names a live process).
    let running = std::fs::read_to_string(&pidfile)
        .ok()
        .and_then(|p| p.trim().parse::<u32>().ok())
        // A pid can be reused after a reboot or a crash: only a process run
        // as `friday-ctl watch …` counts.
        .filter(|pid| {
            std::fs::read(format!("/proc/{pid}/cmdline")).is_ok_and(|c| {
                let mut argv = c.split(|b| *b == 0);
                let exe = argv.next().unwrap_or_default();
                exe.rsplit(|b| *b == b'/').next() == Some(b"friday-ctl".as_slice())
                    && argv.next() == Some(b"watch".as_slice())
            })
        });
    let stop_running = || {
        if let Some(pid) = running {
            let _ = Command::new("kill").arg(pid.to_string()).status();
        }
        let _ = std::fs::remove_file(&pidfile);
    };
    let notify = |title: &str, body: &str| {
        let _ = Command::new("notify-send")
            .args(["-a", "FRIDAY", "--", title, body])
            .stderr(Stdio::null())
            .status();
    };
    let usage = || {
        eprintln!("usage: friday-ctl watch kitty <socket> <window id> <command> | region <X,Y WxH> | until <command> | gone <title words> | stop");
        ExitCode::from(2)
    };
    match args.first().map(String::as_str) {
        Some("stop") => {
            println!(
                "{}",
                if running.is_some() {
                    "Stopped watching."
                } else {
                    "Nothing is being watched."
                }
            );
            stop_running();
            return ExitCode::SUCCESS;
        }
        Some("kitty") if args.len() >= 4 && args[2].parse::<u64>().is_ok() => {}
        Some("region") if args.len() == 2 && w::valid_geometry(&args[1]) => {}
        Some("until") if args.len() >= 2 => {
            let cmd = args[1..].join(" ");
            if let Some(why) = friday_actions::blocklist::never_run(&cmd) {
                eprintln!("FRIDAY never runs that: {why}.");
                return ExitCode::from(2);
            }
        }
        Some("gone") if args.len() >= 2 => {
            let clients = Command::new("hyprctl")
                .args(["clients", "-j"])
                .output()
                .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
                .unwrap_or_default();
            if w::window_open(&clients, &args[1..].join(" ")) != Some(true) {
                println!("No window has \"{}\" in its title.", args[1..].join(" "));
                return ExitCode::FAILURE;
            }
        }
        _ => return usage(),
    }
    stop_running();
    let _ = std::fs::write(&pidfile, std::process::id().to_string());
    let deadline = std::time::Instant::now() + Duration::from_secs(w::MAX_SECS);
    let mut region = Region::default();
    let me = std::process::id().to_string();
    let mut blind = 0;
    let mut looks = 0;
    while std::time::Instant::now() < deadline {
        // Replaced by a newer watch (or stopped): this one ends quietly.
        if std::fs::read_to_string(&pidfile).ok().as_deref() != Some(me.as_str()) {
            return ExitCode::SUCCESS;
        }
        if args[0] == "until" || args[0] == "gone" {
            let what = args[1..].join(" ");
            let done = if args[0] == "until" {
                Command::new("timeout")
                    .args(["60", "sh", "-c", &what])
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status()
                    .is_ok_and(|s| s.success())
            } else {
                let clients = Command::new("hyprctl")
                    .args(["clients", "-j"])
                    .output()
                    .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
                    .unwrap_or_default();
                w::window_open(&clients, &what) == Some(false)
            };
            if done {
                let body = if args[0] == "until" {
                    format!("This works now: {what}")
                } else {
                    format!("The \"{what}\" window closed.")
                };
                notify("FRIDAY", &body);
                break;
            }
            // Self-paced: less often the longer it takes.
            let wait = Duration::from_secs(w::paced(looks));
            looks += 1;
            let until = std::time::Instant::now() + wait;
            while std::time::Instant::now() < until.min(deadline) {
                if std::fs::read_to_string(&pidfile).ok().as_deref() != Some(me.as_str()) {
                    return ExitCode::SUCCESS;
                }
                std::thread::sleep(Duration::from_secs(1));
            }
            continue;
        }
        if args[0] == "kitty" {
            let ls = Command::new("timeout")
                .args([
                    "5",
                    "kitten",
                    "@",
                    "--to",
                    &format!("unix:{}", args[1]),
                    "ls",
                ])
                .stderr(Stdio::null())
                .output()
                .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
                .unwrap_or_default();
            match w::kitty_state(&ls, args[2].parse().unwrap_or(0)) {
                Kitty::Running => {}
                Kitty::Finished(status) => {
                    let (title, body) = w::finished_message(&args[3..].join(" "), status);
                    notify(&title, &body);
                    break;
                }
                Kitty::Gone => {
                    notify("FRIDAY", "The window you asked me to watch was closed.");
                    break;
                }
            }
        } else if let Some(frame) = Command::new("timeout")
            .args(["5", "grim", "-g", &args[1], "-t", "ppm", "-"])
            .stderr(Stdio::null())
            .output()
            .ok()
            .map(|o| o.stdout)
            .filter(|f| w::parse_ppm(f).is_some())
        {
            blind = 0;
            match region.look(frame) {
                Some(RegionEvent::Changed) => {
                    notify("FRIDAY", "The area you're watching changed.");
                    break;
                }
                Some(RegionEvent::Stopped) => {
                    notify("FRIDAY", "The area you're watching has stopped changing.");
                    break;
                }
                None => {}
            }
        } else if args[0] == "region" {
            // No picture (the screen is locked, or grim failed): a minute of
            // that and the watch ends, saying why.
            blind += 1;
            if blind >= 30 {
                notify(
                    "FRIDAY",
                    "I can't see that area any more, so I stopped watching it.",
                );
                break;
            }
        }
        std::thread::sleep(Duration::from_secs(w::EVERY_SECS));
    }
    // Only our own pid file: a newer watch may have replaced it.
    if std::fs::read_to_string(&pidfile).ok().as_deref() == Some(me.as_str()) {
        let _ = std::fs::remove_file(&pidfile);
    }
    ExitCode::SUCCESS
}

/// `friday-ctl window-text <class> <title>`: the words of that window (the
/// one the caller checked, even if another took focus since), read from its
/// accessibility tree on this computer (nothing is sent anywhere), for an
/// ask that must stay local (a private window and the local model). Fails
/// when the window has too few words to read.
async fn window_text(args: &[String]) -> std::process::ExitCode {
    use friday_mobile::context_read::ScreenText;
    let [class, title] = args else {
        eprintln!("usage: friday-ctl window-text <class> <title>");
        return std::process::ExitCode::from(2);
    };
    if class.is_empty() {
        eprintln!("friday-ctl: no window given");
        return std::process::ExitCode::from(2);
    }
    let Some(reader) = friday_mobile::agent_desktop::detect().await else {
        eprintln!("friday-ctl: reading a window needs agent-desktop");
        return std::process::ExitCode::FAILURE;
    };
    match reader.window_text(class, title).await {
        Some(text) => {
            println!("{text}");
            std::process::ExitCode::SUCCESS
        }
        None => {
            eprintln!("friday-ctl: that window has too little text to read");
            std::process::ExitCode::FAILURE
        }
    }
}

/// `friday-ctl recall watch | search [--why] <question> | meaning status` (see
/// `friday_mobile::recall` and `recall_meaning`).
async fn recall(args: &[String]) -> std::process::ExitCode {
    use friday_mobile::context_read::ScreenText;
    use friday_mobile::recall::{self, Seen};
    let path = recall::file();
    let now = || chrono::Utc::now().timestamp();
    match args.first().map(String::as_str) {
        Some("search") => {
            use friday_mobile::recall_meaning as meaning;
            let why = args.get(1).map(String::as_str) == Some("--why");
            let question = args[if why { 2 } else { 1 }..].join(" ");
            let env = meaning::Env::real(path.parent().unwrap_or(std::path::Path::new(".")));
            let (hits, state) = meaning::search(&path, now(), &question, &env).await;
            let found: Vec<_> = hits
                .into_iter()
                .map(|h| {
                    let mut e = h.excerpt;
                    if why {
                        e.source = format!("{} · found by {}", e.source, h.via.label());
                    }
                    e
                })
                .collect();
            print!("{}", friday_mobile::local_docs::render(&found));
            if why {
                println!("{}", state.sentence());
            }
            std::process::ExitCode::SUCCESS
        }
        Some("meaning") if args.get(1).map(String::as_str) == Some("status") => {
            use friday_mobile::recall_meaning as meaning;
            let env = meaning::Env::real(path.parent().unwrap_or(std::path::Path::new(".")));
            let state = meaning::readiness(&env).await;
            println!("{}", state.sentence());
            std::process::ExitCode::from(u8::from(!matches!(state, meaning::Meaning::Used(_))))
        }
        Some("watch") => {
            let Some(reader) = friday_mobile::agent_desktop::detect().await else {
                eprintln!("friday-ctl: recall needs agent-desktop to read windows");
                return std::process::ExitCode::FAILURE;
            };
            loop {
                // Nothing is read while the screen is locked: what changes
                // behind the lock (a chat, a notification) wasn't looked at.
                let locked = std::process::Command::new("pidof")
                    .args(["hyprlock", "swaylock", "gtklock", "waylock"])
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null())
                    .status()
                    .is_ok_and(|s| s.success());
                if locked {
                    tokio::time::sleep(Duration::from_secs(recall::EVERY_SECS)).await;
                    continue;
                }
                let win: serde_json::Value = std::process::Command::new("hyprctl")
                    .args(["activewindow", "-j"])
                    .output()
                    .ok()
                    .and_then(|o| serde_json::from_slice(&o.stdout).ok())
                    .unwrap_or_default();
                let app = win["class"].as_str().unwrap_or_default();
                let title = win["title"].as_str().unwrap_or_default();
                let own_list = recall::own_list();
                // The reader takes only the window in front; still, while
                // any window of the app is private, none of it is kept.
                let clients: serde_json::Value = std::process::Command::new("hyprctl")
                    .args(["clients", "-j"])
                    .output()
                    .ok()
                    .and_then(|o| serde_json::from_slice(&o.stdout).ok())
                    .unwrap_or_default();
                let any_private = clients.as_array().into_iter().flatten().any(|c| {
                    c["class"].as_str() == Some(app)
                        && recall::private(app, c["title"].as_str().unwrap_or_default(), &own_list)
                });
                if !app.is_empty() && !any_private && !recall::private(app, title, &own_list) {
                    if let Some(text) = reader.window_text(app, title).await {
                        let kept = recall::add(
                            &path,
                            Seen {
                                ts: now(),
                                app: app.to_string(),
                                title: title.to_string(),
                                text,
                            },
                        );
                        // A new look gets its vector here, off any ask's way
                        // (only with `recall-meaning` on and a local model).
                        if kept.unwrap_or(false) {
                            let state = path.parent().unwrap_or(std::path::Path::new("."));
                            friday_mobile::recall_meaning::refresh(
                                &path,
                                now(),
                                &friday_mobile::recall_meaning::Env::real(state),
                            )
                            .await;
                        }
                    }
                }
                tokio::time::sleep(Duration::from_secs(recall::EVERY_SECS)).await;
            }
        }
        _ => {
            eprintln!(
                "usage: friday-ctl recall watch | search [--why] <question> | meaning status"
            );
            std::process::ExitCode::from(2)
        }
    }
}

/// `friday-ctl routine save|run|list|rm [<name>]` (see
/// `friday_mobile::routine`).
async fn routine(args: &[String]) -> std::process::ExitCode {
    use friday_mobile::routine::{self as r, Routine, Step};
    use std::process::ExitCode;
    let dir = r::dir();
    let name = args[1.min(args.len())..].join(" ");
    let named = |what: &str| -> Result<(), ExitCode> {
        if r::valid_name(&name) {
            return Ok(());
        }
        eprintln!(
            "friday-ctl: {what} needs a name made of letters, digits, spaces, - or _ (up to 40)"
        );
        Err(ExitCode::from(2))
    };
    // `friday routine record`: Hyprland's events while you work, kept in the
    // runtime folder until `finish <name>` turns them into a routine.
    let recording = friday_mobile::runtime_dir().join("friday-recording.txt");
    match args.first().map(String::as_str) {
        #[cfg(unix)]
        Some("record") => {
            use std::io::{BufRead, Write};
            let socket = std::env::var_os("XDG_RUNTIME_DIR")
                .zip(std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE"))
                .map(|(run, sig)| {
                    std::path::PathBuf::from(run)
                        .join("hypr")
                        .join(sig)
                        .join(".socket2.sock")
                });
            let Some(Ok(stream)) = socket.map(std::os::unix::net::UnixStream::connect) else {
                eprintln!("friday-ctl: recording a routine needs Hyprland");
                return ExitCode::FAILURE;
            };
            let clients: serde_json::Value = std::process::Command::new("hyprctl")
                .args(["-j", "clients"])
                .output()
                .ok()
                .and_then(|o| serde_json::from_slice(&o.stdout).ok())
                .unwrap_or_default();
            let open: Vec<(String, String)> = clients
                .as_array()
                .into_iter()
                .flatten()
                .map(|c| {
                    (
                        c["address"].as_str().unwrap_or("").to_string(),
                        c["class"].as_str().unwrap_or("").to_string(),
                    )
                })
                .collect();
            let mut opts = std::fs::OpenOptions::new();
            opts.write(true).create(true).truncate(true);
            std::os::unix::fs::OpenOptionsExt::mode(&mut opts, 0o600);
            let Ok(mut file) = opts.open(&recording) else {
                eprintln!("friday-ctl: couldn't write {}", recording.display());
                return ExitCode::FAILURE;
            };
            let _ = writeln!(
                file,
                "#open {}",
                serde_json::to_string(&open).unwrap_or_default()
            );
            // Its own pid, for `friday routine stop` (a wrapper's would be wrong).
            let _ = std::fs::write(
                recording.with_extension("pid"),
                std::process::id().to_string(),
            );
            for line in std::io::BufReader::new(stream).lines() {
                let Ok(line) = line else { break };
                // Only the events a routine can do again; never window titles.
                if let Some((event, data)) = line.split_once(">>") {
                    let keep = match event {
                        "openwindow" => data.splitn(4, ',').take(3).collect::<Vec<_>>().join(","),
                        "movewindowv2" | "workspacev2" => data.to_string(),
                        _ => continue,
                    };
                    let _ = writeln!(file, "{event}>>{keep}");
                }
            }
            ExitCode::SUCCESS
        }
        Some("finish") => {
            if let Err(c) = named("finish") {
                return c;
            }
            let text = std::fs::read_to_string(&recording).unwrap_or_default();
            let open: Vec<(String, String)> = text
                .lines()
                .next()
                .and_then(|l| l.strip_prefix("#open "))
                .and_then(|j| serde_json::from_str(j).ok())
                .unwrap_or_default();
            let steps = r::from_events(&text, &open);
            let _ = std::fs::remove_file(&recording);
            if steps.is_empty() {
                eprintln!("Nothing to save: open an app, move a window or switch workspaces while recording.");
                return ExitCode::FAILURE;
            }
            let routine = Routine {
                name: name.trim().to_string(),
                goal: "recorded by you".into(),
                steps,
            };
            if let Err(e) = r::save(&dir, &routine) {
                eprintln!("friday-ctl: couldn't save it: {e}");
                return ExitCode::FAILURE;
            }
            println!("Saved \"{}\": {} steps.", routine.name, routine.steps.len());
            for s in &routine.steps {
                println!("  {} {}", s.verb, s.params);
            }
            ExitCode::SUCCESS
        }
        // After an ask: when FRIDAY has now done the same desktop steps
        // three times, offer (once) to keep them as a routine.
        Some("suggest") => {
            let Some(audit) = friday_mobile::desktop_tool::audit_dir() else {
                return ExitCode::SUCCESS;
            };
            let log = std::fs::read_to_string(audit.join("actions.jsonl")).unwrap_or_default();
            let Some((rec, times)) = r::repeated(&log, &r::list(&dir)) else {
                return ExitCode::SUCCESS;
            };
            use sha2::Digest;
            let key: String = sha2::Sha256::digest(
                serde_json::to_string(&rec.steps)
                    .unwrap_or_default()
                    .as_bytes(),
            )
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
            let offered = audit.join("routine-offered");
            let seen = std::fs::read_to_string(&offered).unwrap_or_default();
            if seen.lines().any(|l| l == key) {
                return ExitCode::SUCCESS;
            }
            if !friday_mobile::interrupt_budget::allow(
                &audit,
                "routine-offer",
                chrono::Utc::now().timestamp(),
            ) {
                return ExitCode::SUCCESS;
            }
            let _ = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&offered)
                .and_then(|mut f| std::io::Write::write_all(&mut f, format!("{key}\n").as_bytes()));
            println!(
                "FRIDAY has done these {} steps {times} times now. Keep them as a routine: friday routine save <name>",
                rec.steps.len()
            );
            ExitCode::SUCCESS
        }
        Some("list") => {
            for x in r::list(&dir) {
                println!("{}\t{} steps\t{}", x.name, x.steps.len(), x.goal);
            }
            ExitCode::SUCCESS
        }
        Some("rm") => {
            if let Err(c) = named("rm") {
                return c;
            }
            if r::remove(&dir, &name) {
                println!("Removed the routine \"{name}\".");
                ExitCode::SUCCESS
            } else {
                eprintln!("There's no routine called \"{name}\".");
                ExitCode::FAILURE
            }
        }
        Some("save") => {
            if let Err(c) = named("save") {
                return c;
            }
            let log = friday_mobile::desktop_tool::audit_dir()
                .and_then(|d| std::fs::read_to_string(d.join("actions.jsonl")).ok())
                .unwrap_or_default();
            let Some(rec) = r::last_task(&log) else {
                eprintln!("FRIDAY hasn't done anything on your desktop to save yet. Ask it to (for example \"put Firefox on workspace 2\"), then save it.");
                return ExitCode::FAILURE;
            };
            let routine = Routine {
                name: name.trim().to_string(),
                goal: rec.goal,
                steps: rec.steps,
            };
            if let Err(e) = r::save(&dir, &routine) {
                eprintln!("friday-ctl: couldn't save it: {e}");
                return ExitCode::FAILURE;
            }
            println!(
                "Saved \"{}\": {} steps, from \"{}\".",
                routine.name,
                routine.steps.len(),
                routine.goal
            );
            if rec.left_out > 0 {
                println!(
                    "{} step(s) were left out (they needed your confirmation, or typed text, which isn't saved); do those yourself.",
                    rec.left_out
                );
            }
            ExitCode::SUCCESS
        }
        Some("run") => {
            if let Err(c) = named("run") {
                return c;
            }
            let Some(routine) = r::load(&dir, &name) else {
                eprintln!("There's no routine called \"{name}\".");
                return ExitCode::FAILURE;
            };
            struct Live {
                desktop: friday_actions::DesktopAdapter,
                #[cfg(target_os = "linux")]
                ui: friday_actions::UiAdapter,
            }
            #[async_trait::async_trait]
            impl r::Runner for Live {
                async fn run(&mut self, step: &Step) -> Result<(), String> {
                    use friday_actions::{ActionAdapter, ActionRequest};
                    let res = match step.verb.strip_prefix("ui_") {
                        #[cfg(target_os = "linux")]
                        Some(v) => {
                            // A click is found again by the label it had.
                            let mut p = step.params.clone();
                            if v == "click" {
                                p = serde_json::json!({
                                    "app": step.params["app"],
                                    "name": step.params["label"],
                                });
                            }
                            self.ui.execute(ActionRequest::new("ui", v, p)).await
                        }
                        #[cfg(not(target_os = "linux"))]
                        Some(_) => friday_actions::ActionResult::error("not on this system yet"),
                        None => {
                            self.desktop
                                .execute(ActionRequest::new(
                                    "desktop",
                                    &step.verb,
                                    step.params.clone(),
                                ))
                                .await
                        }
                    };
                    if res.success {
                        Ok(())
                    } else {
                        Err(res.error.unwrap_or_else(|| "failed".into()))
                    }
                }
            }
            // Destructive verbs ask each time: refuse them here too, in case
            // a file was edited by hand.
            if let Some(bad) = routine.steps.iter().find(|s| {
                friday_actions::desktop_risk_of(&s.verb)
                    == Some(friday_actions::DesktopRisk::Destructive)
            }) {
                eprintln!("The routine \"{}\" has a step ({}) that needs your confirmation each time, so it isn't run.", routine.name, bad.verb);
                return ExitCode::FAILURE;
            }
            let mut live = Live {
                desktop: friday_actions::DesktopAdapter::new(),
                #[cfg(target_os = "linux")]
                ui: friday_actions::UiAdapter::new(),
            };
            match r::replay(&routine, &mut live).await {
                Ok(n) => {
                    println!("Ran \"{}\": {n} steps.", routine.name);
                    // A routine run by hand is one of the asks reflex proposals count.
                    friday_mobile::reflex_propose::note_real(
                        friday_mobile::reflex_propose::Source::Routine,
                        &routine.name,
                    );
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    eprintln!("\"{}\" {e}", routine.name);
                    ExitCode::FAILURE
                }
            }
        }
        _ => {
            eprintln!("usage: friday-ctl routine save|run|rm <name> | list");
            ExitCode::from(2)
        }
    }
}

/// `friday-ctl local-ai detect | presets [--json] | model <budget_mb> |
/// local-first <model> <auto|local|cloud> [tokens/s]` (see
/// `friday_mobile::local_ai`): the same lines as the bash `friday local-ai`.
fn local_ai(args: &[String]) -> std::process::ExitCode {
    use friday_mobile::local_ai as l;
    match args.first().map(String::as_str) {
        Some("detect") => print!("{}", l::detect().lines()),
        Some("presets") => {
            let rows = l::presets(&l::detect());
            if args.iter().any(|a| a == "--json") {
                let json: Vec<serde_json::Value> = rows
                    .iter()
                    .map(|p| {
                        serde_json::json!({
                            "id": p.id, "label": p.label, "budget_mb": p.budget_mb,
                            "model": p.model, "download_mb": p.download_mb,
                            "vision": p.vision, "fast": p.fast,
                            "available": p.available, "note": p.note,
                        })
                    })
                    .collect();
                println!("{}", serde_json::Value::Array(json));
            } else {
                for p in rows {
                    println!("{}", p.line());
                }
            }
        }
        Some("model") => {
            let Some(mb) = args.get(1).and_then(|v| v.parse().ok()) else {
                eprintln!("usage: friday-ctl local-ai model <budget_mb>");
                return std::process::ExitCode::from(2);
            };
            println!("{}", l::model_for_budget(mb).map_or("", |m| m.id));
        }
        Some("local-first") => {
            let (Some(model), Some(order)) = (args.get(1), args.get(2)) else {
                eprintln!(
                    "usage: friday-ctl local-ai local-first <model> <auto|local|cloud> [tokens/s]"
                );
                return std::process::ExitCode::from(2);
            };
            // Like the bash script: no speed means unmeasured, one that isn't
            // a number counts as 0.
            let tps = args
                .get(3)
                .filter(|v| !v.is_empty())
                .map(|v| v.parse().unwrap_or(0.0));
            println!(
                "{}",
                l::local_first(model, l::Order::parse(order), tps) as u8
            );
        }
        _ => {
            eprintln!("usage: friday-ctl local-ai detect | presets [--json] | engines [--json] | pull <model> | install-llamacpp <model> [--gpu|--cpu] | model <mb> | local-first <model> <order> [tps]");
            return std::process::ExitCode::from(2);
        }
    }
    std::process::ExitCode::SUCCESS
}

/// `friday-ctl local-ai engines [--json]`: Ollama and llama.cpp on this
/// computer, running or not, with the models each already has.
async fn local_ai_engines(json: bool) -> std::process::ExitCode {
    use friday_mobile::local_ai as l;
    let engines = l::engines().await;
    if json {
        let v: Vec<serde_json::Value> = engines
            .iter()
            .map(|e| {
                serde_json::json!({
                    "engine": e.name, "installed": e.installed, "running": e.running,
                    "base_url": format!("{}/v1", e.base_url),
                    "models": e.models.iter().map(|m| serde_json::json!({
                        "name": m.name, "size_mb": m.size_mb, "vision": m.vision,
                    })).collect::<Vec<_>>(),
                })
            })
            .collect();
        println!("{}", serde_json::Value::Array(v));
    } else {
        for e in &engines {
            println!("{}", l::engine_line(e));
        }
    }
    std::process::ExitCode::SUCCESS
}

/// `friday-ctl models rank-screen [--json]`: ranks models on screen questions.
async fn models(args: &[String]) -> std::process::ExitCode {
    if args.first().map(String::as_str) != Some("rank-screen") {
        eprintln!("usage: friday-ctl models rank-screen [--json]");
        return std::process::ExitCode::from(2);
    }
    let json = args.iter().any(|a| a == "--json");
    // The keys the daemon reads (friday.env, which systemd hands it): this
    // runs from a terminal, so read them here too. Plain KEY=value lines
    // only, never run as a script; one already set in the environment wins.
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| std::path::Path::new(&h).join(".config")));
    if let Some(dir) = config {
        let text = std::fs::read_to_string(dir.join("friday/friday.env")).unwrap_or_default();
        for (k, v) in text.lines().filter_map(|l| l.split_once('=')) {
            let k = k.trim();
            if !k.is_empty()
                && k.chars()
                    .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
                && std::env::var_os(k).is_none()
            {
                std::env::set_var(k, v.trim().trim_matches('"'));
            }
        }
        friday_mobile::secrets::resolve_env();
    }

    // A folder of its own for provider health and timings: a benchmark's
    // slow or refused answers must never change how FRIDAY routes your asks.
    let fabric_dir = std::env::temp_dir().join(format!("friday-rank-{}", std::process::id()));
    // Removed on every way out of here.
    struct RemoveDir(std::path::PathBuf);
    impl Drop for RemoveDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let _cleanup = RemoveDir(fabric_dir.clone());
    let mut fabric = friday_intelligence::InferenceFabric::default_from_env_in(&fabric_dir);
    // A vision model on a free tier can be slow: the screen ask's own limit.
    fabric.request_timeout = Some(std::time::Duration::from_secs(45));
    fabric.screen_request_timeout = Some(std::time::Duration::from_secs(45));

    let needs_vision = friday_intelligence::RequestRequirements {
        vision: friday_intelligence::Requirement::Required,
        ..Default::default()
    };
    let mut vision: Vec<String> = fabric
        .models
        .iter()
        .filter(|m| {
            m.capabilities
                .contains(&friday_intelligence::ModelCapability::Vision)
        })
        .map(|m| m.provider.clone())
        .collect();
    vision.sort();
    vision.dedup();

    let candidates =
        match friday_mobile::context_read::screen_route(&fabric.user_providers(), &vision) {
            friday_mobile::context_read::ScreenRoute::Defaults => {
                fabric.select_preferring(&needs_vision, None, None)
            }
            friday_mobile::context_read::ScreenRoute::Among(providers) => {
                fabric.select_preferring(&needs_vision, None, Some(&providers))
            }
            friday_mobile::context_read::ScreenRoute::Refuse(why) => {
                if json {
                    println!(
                        "{}",
                        serde_json::json!({
                            "outcome": "refused",
                            "error": why,
                            "models": []
                        })
                    );
                } else {
                    eprintln!("friday-ctl: {why}");
                }
                return std::process::ExitCode::from(1);
            }
        };

    let mut model_names = Vec::new();
    for (m, _) in &candidates {
        let name = format!("{}/{}", m.provider, m.id);
        if !model_names.contains(&name) {
            model_names.push(name);
        }
    }
    model_names.truncate(6);

    if model_names.is_empty() {
        if json {
            println!("{}", serde_json::json!([]));
        } else {
            println!("No vision-capable models available to rank.");
        }
        return std::process::ExitCode::SUCCESS;
    }

    if !json {
        let total_reqs = model_names.len() * 8;
        println!(
            "Requests go to your providers: {} requests ({} models x 8).",
            total_reqs,
            model_names.len()
        );
    }

    struct FabricAsk {
        fabric: std::sync::Arc<friday_intelligence::InferenceFabric>,
    }

    #[async_trait::async_trait]
    impl friday_mobile::screen_rank::Ask for FabricAsk {
        async fn ask(&self, model: &str, prompt: &str) -> Result<(String, u64), String> {
            let (provider, id) = model.split_once('/').unwrap_or(("", model));
            let start = std::time::Instant::now();
            let req = friday_intelligence::RequestRequirements {
                vision: friday_intelligence::Requirement::Required,
                ..Default::default()
            };
            tracing::debug!(
                "screen_rank asking model {} with prompt len {}",
                model,
                prompt.len()
            );
            let res = self
                .fabric
                .complete_preferring(
                    &req,
                    Some(model),
                    Some(&[provider.to_string()]),
                    prompt,
                    None,
                )
                .await;
            let elapsed_ms = start.elapsed().as_millis() as u64;

            match res {
                Ok(text) => {
                    tracing::debug!(
                        "screen_rank received response from model {} len {}",
                        model,
                        text.len()
                    );
                    let served = {
                        let d = self.fabric.last_decision.lock().unwrap();
                        d.as_ref().and_then(|dec| dec.served.clone())
                    };
                    if let Some((p, m)) = served {
                        if p == provider && m == id {
                            return Ok((text, elapsed_ms));
                        }
                    }
                    Err(format!("model {} did not serve response", model))
                }
                Err(e) => Err(e),
            }
        }
    }

    let fabric = std::sync::Arc::new(fabric);
    let rows = friday_mobile::screen_rank::rank(&model_names, FabricAsk { fabric }).await;

    if json {
        let out: Vec<serde_json::Value> = rows
            .iter()
            .enumerate()
            .map(|(i, r)| {
                serde_json::json!({
                    "rank": i + 1,
                    "model": r.model,
                    "correct": r.correct,
                    "total": 8,
                    "median_ms": r.median_ms,
                    "median_s": (r.median_ms as f64) / 1000.0,
                    "failed": r.failed,
                    "rate_limited": r.rate_limited,
                    "unavailable": r.unavailable(),
                })
            })
            .collect();
        println!("{}", serde_json::Value::Array(out));
        return std::process::ExitCode::SUCCESS;
    }

    println!();
    println!(
        "{:<5} {:<35} {:<12} {:<10}",
        "Rank", "Model", "Correct", "Median"
    );
    for (i, r) in rows.iter().enumerate() {
        let rank_str = format!("{}", i + 1);
        let correct_str = format!("{}/8", r.correct);
        let median_str = if r.rate_limited && r.correct == 0 {
            "rate limited".to_string()
        } else if r.unavailable() {
            "unavailable".to_string()
        } else {
            format!("{:.2}s", (r.median_ms as f64) / 1000.0)
        };
        println!(
            "{:<5} {:<35} {:<12} {:<10}",
            rank_str, r.model, correct_str, median_str
        );
    }

    if rows.iter().any(|r| r.rate_limited) {
        println!("\n\"rate limited\": that provider said too many requests (free tiers cap how often you ask); try again later.");
    }
    // Only a model that answered something right is worth recommending.
    match rows.iter().find(|r| !r.unavailable() && r.correct > 0) {
        Some(best) => println!(
            "\nUse the best for screen asks: friday model screen {}",
            best.model
        ),
        None => println!("\nNo model answered these questions right now; nothing to recommend."),
    }

    std::process::ExitCode::SUCCESS
}

/// `friday-ctl docs "<question>"`: excerpts from the documentation on this
/// computer (nothing when nothing fits). `--prepare` unpacks the Arch wiki
/// for searching; a search starts that in the background when it's due.
/// `friday-ctl workspace save <name> | restore <name> | list | rm <name>`:
/// keep the windows and the work in them, and put them back
/// (`friday_mobile::workspace`).
fn workspace(args: &[String]) -> std::process::ExitCode {
    use friday_mobile::workspace as ws;
    use std::process::ExitCode;
    let dir = ws::dir();
    // --quiet (the session timer): no windows open is not an error, and
    // nothing is saved over the last session then.
    let quiet = args.iter().any(|a| a == "--quiet");
    let name = args
        .get(1..)
        .unwrap_or_default()
        .iter()
        .filter(|a| *a != "--quiet")
        .cloned()
        .collect::<Vec<_>>()
        .join(" ");
    let proc_root = std::path::Path::new("/proc");
    let now = chrono::Utc::now().timestamp();
    match (args.first().map(String::as_str), name.is_empty()) {
        (Some("save"), false) => match ws::capture(&ws::SystemHypr, proc_root, &name, now)
            .and_then(|s| ws::save(&dir, &s).map(|_| s).map_err(|e| e.to_string()))
        {
            Ok(_) | Err(_) if quiet => ExitCode::SUCCESS,
            Ok(s) => {
                println!(
                    "Saved workspace \"{}\": {} window(s){}. Bring it back: friday workspace restore {}",
                    s.name,
                    s.windows.len(),
                    s.project.map(|p| format!(", project {p}")).unwrap_or_default(),
                    ws::key(&s.name)
                );
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("Couldn't save the workspace: {e}");
                ExitCode::FAILURE
            }
        },
        (Some("restore"), false) => {
            let Some(saved) = ws::find(&dir, &name) else {
                eprintln!("No saved workspace called \"{name}\" (friday workspace list).");
                return ExitCode::FAILURE;
            };
            match ws::restore(&ws::SystemHypr, proc_root, &saved) {
                Ok(report) => {
                    println!("{}", report.text(&saved));
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    eprintln!("Couldn't restore the workspace: {e}");
                    ExitCode::FAILURE
                }
            }
        }
        (Some("rm"), false) => match ws::find(&dir, &name) {
            Some(s)
                if std::fs::remove_file(dir.join(format!("{}.json", ws::key(&s.name)))).is_ok() =>
            {
                println!("Removed workspace \"{}\".", s.name);
                ExitCode::SUCCESS
            }
            _ => {
                eprintln!("No saved workspace called \"{name}\".");
                ExitCode::FAILURE
            }
        },
        (Some("project"), _) => {
            // The project of the window in front (`friday ask` tags its answers).
            if let Some(p) = project_in_front() {
                println!("{p}");
            }
            ExitCode::SUCCESS
        }
        (Some("list") | None, _) => {
            let all = ws::list(&dir);
            if all.is_empty() {
                println!("No saved workspaces. Save the windows you have open: friday workspace save <name>");
            }
            for s in all {
                let when = chrono::DateTime::from_timestamp(s.saved, 0)
                    .map(|t| {
                        t.with_timezone(&chrono::Local)
                            .format("%Y-%m-%d %H:%M")
                            .to_string()
                    })
                    .unwrap_or_default();
                println!(
                    "{}  {} window(s)  saved {when}{}",
                    s.name,
                    s.windows.len(),
                    s.project.map(|p| format!("  {p}")).unwrap_or_default()
                );
            }
            ExitCode::SUCCESS
        }
        _ => {
            eprintln!(
                "usage: friday-ctl workspace save <name> | restore <name> | list | rm <name>"
            );
            ExitCode::from(2)
        }
    }
}

/// `friday-ctl mcp`: FRIDAY as an MCP server over stdio, one JSON-RPC
/// message per line (`friday_mobile::mcp_serve`). The allow list is read
/// again for every message, so `friday mcp allow` takes effect at once.
fn mcp_serve() -> std::process::ExitCode {
    use friday_mobile::{mcp_serve as mcp, thoughts as th, timeline};
    use std::io::{BufRead, Write};
    let state = friday_intelligence::default_state_dir();
    let run = |tool: &str, args: &serde_json::Value| -> Result<String, String> {
        let arg = |k: &str| {
            args.get(k)
                .and_then(serde_json::Value::as_str)
                .unwrap_or("")
                .trim()
                .to_string()
        };
        // What FRIDAY kept goes to another app, which may be a cloud one: not
        // in private mode (friday_ask is a goal, which keeps its own private gate).
        if tool != "friday_ask" && friday_mobile::decision_cards::is_private_mode(&state) {
            return Err("Private mode is on: FRIDAY shares nothing with other apps.".into());
        }
        match tool {
            "friday_thoughts" => {
                let text = th::render(&th::recent(&state, &arg("project"), 50, None));
                Ok(if text.is_empty() {
                    "No thoughts kept yet.".into()
                } else {
                    text
                })
            }
            "friday_timeline" => {
                let entries = timeline::collect(&state);
                let ask = match arg("when").as_str() {
                    "today" => "what did I do today",
                    "yesterday" => "what did I do yesterday",
                    "week" => "what did I do this week",
                    _ => "where was I",
                };
                Ok(match timeline::wants(ask, &entries, chrono::Local::now()) {
                    Some((from, to)) if !timeline::render(&entries, from, to).is_empty() => {
                        timeline::render(&entries, from, to)
                    }
                    _ => "Nothing in FRIDAY's logs for that yet.".into(),
                })
            }
            _ => {
                let question = arg("question");
                if question.is_empty() {
                    return Err("Ask a question (the question argument).".into());
                }
                let me = std::env::current_exe().map_err(|e| e.to_string())?;
                let out = std::process::Command::new(me)
                    // Its own conversation, and every action that can ask
                    // first does: the app's words aren't the person's.
                    .args([
                        "goal",
                        "--wait",
                        "--new-conversation",
                        &mcp::from_another_app(&question),
                    ])
                    .stderr(std::process::Stdio::null())
                    .output()
                    .map_err(|e| e.to_string())?;
                let text = String::from_utf8_lossy(&out.stdout);
                let last = serde_json::Deserializer::from_str(&text)
                    .into_iter::<serde_json::Value>()
                    .filter_map(Result::ok)
                    .filter(|v| v.get("outcome").is_some())
                    .last()
                    .unwrap_or_default();
                match (last["outcome"].as_str(), last["result"].as_str()) {
                    (Some("completed"), Some(answer)) => Ok(answer.to_string()),
                    _ => Err(last["error"]
                        .as_str()
                        .unwrap_or("FRIDAY didn't answer (is it running?)")
                        .to_string()),
                }
            }
        }
    };
    let stdin = std::io::stdin();
    let mut out = std::io::stdout();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        let Ok(msg) = serde_json::from_str::<serde_json::Value>(&line) else {
            continue;
        };
        let allow = std::fs::read_to_string(mcp::allow_file()).unwrap_or_default();
        if let Some(reply) = mcp::handle(&msg, &allow, &run) {
            let _ = writeln!(out, "{reply}");
            let _ = out.flush();
        }
    }
    std::process::ExitCode::SUCCESS
}

/// `friday-ctl timeline [today|yesterday|week]`: what FRIDAY's logs say
/// happened (the same text an ask about the past gets). Default: the last
/// day with anything on it.
fn timeline(args: &[String]) -> std::process::ExitCode {
    use friday_mobile::timeline;
    let entries = timeline::collect(&friday_intelligence::default_state_dir());
    let ask = match args.first().map(String::as_str) {
        None => "where was I".to_string(),
        Some("today") => "what did I do today".to_string(),
        Some("yesterday") => "what did I do yesterday".to_string(),
        Some("week") => "what did I do this week".to_string(),
        Some(_) => {
            eprintln!("usage: friday-ctl timeline [today|yesterday|week]");
            return std::process::ExitCode::from(2);
        }
    };
    match timeline::wants(&ask, &entries, chrono::Local::now()) {
        Some((from, to)) if !timeline::render(&entries, from, to).is_empty() => {
            print!("{}", timeline::render(&entries, from, to));
        }
        _ => println!("Nothing in FRIDAY's logs for that yet."),
    }
    std::process::ExitCode::SUCCESS
}

/// `friday-ctl day [today|yesterday|YYYY-MM-DD]`: a short summary of a day
/// by project, built here from FRIDAY's logs and kept in `days/` (so it
/// outlasts the logs); `friday-ctl day forget <YYYY-MM-DD|all>` deletes kept
/// summaries.
fn day(args: &[String], state: &std::path::Path) -> std::process::ExitCode {
    use friday_mobile::timeline;
    use std::process::ExitCode;
    let days = state.join("days");
    let date = |s: &str| chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").ok();
    let today = chrono::Local::now().date_naive();
    if args.first().map(String::as_str) == Some("forget") {
        return match args.get(1).map(String::as_str) {
            Some("all") => {
                let n = std::fs::read_dir(&days).map(|d| d.count()).unwrap_or(0);
                let _ = std::fs::remove_dir_all(&days);
                println!("Deleted {n} kept day summaries.");
                ExitCode::SUCCESS
            }
            Some(s) if date(s).is_some() => {
                match std::fs::remove_file(days.join(format!("{s}.md"))) {
                    Ok(()) => println!("Deleted the summary of {s}."),
                    Err(_) => println!("There's no kept summary of {s}."),
                }
                ExitCode::SUCCESS
            }
            _ => {
                eprintln!("usage: friday-ctl day forget <YYYY-MM-DD|all>");
                ExitCode::from(2)
            }
        };
    }
    let Some(on) = (match args.first().map(String::as_str) {
        None | Some("today") => Some(today),
        Some("yesterday") => today.pred_opt(),
        Some(s) => date(s),
    }) else {
        eprintln!(
            "usage: friday-ctl day [today|yesterday|YYYY-MM-DD] | day forget <YYYY-MM-DD|all>"
        );
        return ExitCode::from(2);
    };
    let kept = days.join(format!("{}.md", on.format("%Y-%m-%d")));
    let text = timeline::day_summary(&timeline::collect(state), on);
    if text.is_empty() {
        match std::fs::read_to_string(&kept) {
            Ok(t) => print!("{t}"),
            Err(_) => println!("Nothing in FRIDAY's logs for {}.", on.format("%Y-%m-%d")),
        }
        return ExitCode::SUCCESS;
    }
    let (masked, _) = friday_goal_execution::mask_secrets(&text);
    print!("{masked}");
    if std::fs::create_dir_all(&days).is_ok() {
        let _ = std::fs::write(&kept, &masked);
    }
    ExitCode::SUCCESS
}

/// `friday-ctl answers search <words…> [--since today|yesterday|week|month|<N>d]`:
/// past answers holding every word, newest first, with their dates.
/// `friday-ctl answers told <ask>`: the same for "what did you tell me
/// about X last week" (exit 1 when the ask isn't that). Read here only.
fn answers(args: &[String], state: &std::path::Path) -> std::process::ExitCode {
    use friday_mobile::timeline;
    use std::process::ExitCode;
    let text = ["answers.1.md", "answers.md"]
        .iter()
        .filter_map(|f| std::fs::read_to_string(state.join(f)).ok())
        .collect::<String>();
    let now = chrono::Local::now();
    let (words, since, topic) = match args.first().map(String::as_str) {
        Some("told") => match timeline::told_about(&args[1..].join(" "), now) {
            Some((topic, since)) => (timeline::search_words(&topic), since, topic),
            None => return ExitCode::FAILURE,
        },
        Some("search") => {
            let mut words = Vec::new();
            let mut since = 0;
            let mut rest = args[1..].iter();
            while let Some(a) = rest.next() {
                if a != "--since" {
                    words.push(a.clone());
                    continue;
                }
                let today = now.date_naive().and_hms_opt(0, 0, 0).unwrap_or_default();
                let midnight = |d: chrono::NaiveDateTime| {
                    d.and_local_timezone(chrono::Local)
                        .earliest()
                        .map_or(0, |t| t.timestamp())
                };
                since = match rest.next().map(String::as_str) {
                    Some("today") => midnight(today),
                    Some("yesterday") => midnight(today - chrono::Duration::days(1)),
                    Some("week") => (now - chrono::Duration::days(7)).timestamp(),
                    Some("month") => (now - chrono::Duration::days(30)).timestamp(),
                    Some(n) if n.ends_with('d') && n[..n.len() - 1].parse::<i64>().is_ok() => {
                        let days: i64 = n[..n.len() - 1].parse().unwrap_or(0);
                        (now - chrono::Duration::days(days.clamp(0, 3650))).timestamp()
                    }
                    _ => {
                        eprintln!("usage: friday-ctl answers search <words…> [--since today|yesterday|week|month|<N>d]");
                        return ExitCode::from(2);
                    }
                };
            }
            let topic = words.join(" ");
            (timeline::search_words(&topic), since, topic)
        }
        _ => {
            eprintln!("usage: friday-ctl answers search <words…> [--since …] | answers told <ask>");
            return ExitCode::from(2);
        }
    };
    if words.is_empty() {
        eprintln!("Say what to look for: friday answers search <words>");
        return ExitCode::from(2);
    }
    let found = timeline::search_answers(&text, &words, since, true, 10);
    if found.is_empty() {
        println!("Nothing in past answers about {topic}.");
    } else {
        println!(
            "Past answers about {topic}:\n{}",
            timeline::render_found(&found)
        );
    }
    ExitCode::SUCCESS
}

/// `friday-ctl thought add [idea|decision|question|action] <text> | list [words]`:
/// keep a thought under the project in front (the terminal's git repo), and
/// read a thread back (`friday_mobile::thoughts`).
fn thought(args: &[String]) -> std::process::ExitCode {
    use friday_mobile::thoughts::{self as th, Thought};
    use std::process::ExitCode;
    let state = friday_intelligence::default_state_dir();
    match args.first().map(String::as_str) {
        Some("add") => {
            let (kind, words) = match args.get(1).map(String::as_str) {
                Some(k) if th::KINDS.contains(&k) => (k, &args[2..]),
                _ => ("idea", &args[1..]),
            };
            let text = words.join(" ");
            if text.trim().is_empty() {
                eprintln!("usage: friday-ctl thought add [idea|decision|question|action] <text>");
                return ExitCode::from(2);
            }
            let project = project_in_front();
            let t = Thought {
                ts: chrono::Utc::now().timestamp(),
                project: project.clone(),
                kind: kind.to_string(),
                text,
            };
            match th::add(&state, &t) {
                Ok(()) => {
                    match project {
                        Some(p) => println!("Kept that {kind} under {}.", th::project_name(&p)),
                        None => println!("Kept that {kind}."),
                    }
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    eprintln!("Couldn't keep it: {e}");
                    ExitCode::FAILURE
                }
            }
        }
        Some("list") | None => {
            let goal = args.get(1..).unwrap_or_default().join(" ");
            let project =
                friday_mobile::project::resolve(&state, &friday_mobile::workspace::dir(), &goal)
                    .map(|p| th::project_name(&p.to_string_lossy()).to_string());
            let text = th::render(&th::recent(&state, &goal, 50, project.as_deref()));
            if text.is_empty() {
                println!("No thoughts kept yet. Say \"keep this idea: …\" in the ask box.");
            }
            print!("{text}");
            ExitCode::SUCCESS
        }
        _ => {
            eprintln!(
                "usage: friday-ctl thought add [idea|decision|question] <text> | list [project]"
            );
            ExitCode::from(2)
        }
    }
}

/// The project folder of the window in front: a terminal's git repository.
fn project_in_front() -> Option<String> {
    let out = std::process::Command::new("hyprctl")
        .args(["-j", "activewindow"])
        .output()
        .ok()?;
    let w: serde_json::Value = serde_json::from_slice(&out.stdout).ok()?;
    let pid = w["pid"].as_i64()?;
    let (dir, _) = friday_mobile::workspace::terminal_work(std::path::Path::new("/proc"), pid);
    friday_mobile::workspace::git_top(&dir?)
}

fn docs(args: &[String]) -> std::process::ExitCode {
    use friday_mobile::local_docs;
    let s = local_docs::Sources::system();
    // `friday folders`: the chosen folders (one per line in
    // ~/.config/friday/search-folders), minus private ones (folder lines in
    // private-windows), made searchable.
    if args.first().map(String::as_str) == Some("--prepare-folders") {
        let config = std::env::var_os("XDG_CONFIG_HOME")
            .filter(|v| !v.is_empty())
            .map(std::path::PathBuf::from)
            .or_else(|| {
                std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".config"))
            })
            .unwrap_or_default()
            .join("friday");
        let home = std::env::var_os("HOME")
            .map(std::path::PathBuf::from)
            .unwrap_or_default();
        let paths = |file: &str, folders_only: bool| -> Vec<std::path::PathBuf> {
            std::fs::read_to_string(config.join(file))
                .unwrap_or_default()
                .lines()
                .map(|l| l.trim())
                .map(|l| l.strip_prefix("never ").map_or(l, str::trim))
                .filter(|l| !folders_only || l.starts_with('/') || l.starts_with("~/"))
                .filter(|l| !l.is_empty() && !l.starts_with('#'))
                .map(|l| {
                    l.strip_prefix("~/")
                        .map_or_else(|| l.into(), |r| home.join(r))
                })
                .collect()
        };
        let folders = paths("search-folders", false);
        return match local_docs::prepare_folders(
            &folders,
            &paths("private-windows", true),
            &s.folders,
        ) {
            Ok(n) => {
                println!(
                    "{n} files from {} folder(s) are ready to search.",
                    folders.len()
                );
                std::process::ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("friday-ctl: couldn't read the folders: {e}");
                std::process::ExitCode::FAILURE
            }
        };
    }
    if args.first().map(String::as_str) == Some("--prepare") {
        let mut code = std::process::ExitCode::SUCCESS;
        if s.wiki_gz.exists() {
            match local_docs::prepare(&s) {
                Ok(()) => println!("The Arch wiki is ready to search."),
                Err(e) => {
                    eprintln!("friday-ctl: couldn't unpack the Arch wiki: {e}");
                    code = std::process::ExitCode::FAILURE;
                }
            }
        }
        // tealdeer keeps its pages in a cache it fetches once (given two
        // minutes, so a network that never answers can't hold this forever).
        let tealdeer = std::process::Command::new("tldr")
            .arg("--version")
            .output()
            .is_ok_and(|o| String::from_utf8_lossy(&o.stdout).contains("tealdeer"));
        if s.tldr.is_none() && tealdeer {
            let fetched = std::process::Command::new("timeout")
                .args(["120", "tldr", "--update"])
                .stdout(std::process::Stdio::null())
                .status()
                .is_ok_and(|st| st.success());
            if fetched {
                println!("tldr pages fetched.");
            } else {
                eprintln!("friday-ctl: couldn't fetch tldr pages (tldr --update)");
            }
        }
        return code;
    }
    if s.needs_prepare() {
        // One try an hour: a marker younger than that means one is running,
        // or failed recently.
        let marker = s.cache.with_extension("preparing");
        let busy = std::fs::metadata(&marker)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|age| age < Duration::from_secs(3600));
        if !busy {
            if let Some(dir) = marker.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let _ = std::fs::write(&marker, "");
            if let Ok(exe) = std::env::current_exe() {
                let mut cmd = std::process::Command::new(exe);
                cmd.args(["docs", "--prepare"])
                    .stdin(std::process::Stdio::null())
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null());
                // Its own process group: `timeout` around this search kills
                // its whole group when time runs out.
                #[cfg(unix)]
                std::os::unix::process::CommandExt::process_group(&mut cmd, 0);
                let _ = cmd.spawn();
            }
        }
    }
    // The question follows `--`, so one that reads "--prepare" is a question.
    let question = args.strip_prefix(&["--".to_string()]).unwrap_or(args);
    print!(
        "{}",
        local_docs::render(&local_docs::find(&question.join(" "), &s))
    );
    std::process::ExitCode::SUCCESS
}

/// `where`'s arguments: whether `--json` was given, and the words of what to find.
fn where_args(args: &[String]) -> (bool, String) {
    let json = args.iter().any(|a| a == "--json");
    let words: Vec<&str> = args
        .iter()
        .map(String::as_str)
        .filter(|a| *a != "--json")
        .collect();
    (json, words.join(" "))
}

/// `friday-ctl where [--json] <what>` (also `show`): where that control is in
/// the window in front, asked of the daemon (`ui.where`: it reads control names
/// only, asks the model only when the words don't settle it, and the model
/// answers with an id, never a place). With `--json` the daemon's answer is
/// printed whole: `{"found": true, "id", "name", "reason", "bounds": {"x", "y",
/// "width", "height"}}` or `{"found": false, "reason"}`. Exit 0 when found.
/// `friday-ctl find <words...>` prints the rows as JSON; `friday-ctl launch <key>`
/// runs one and prints `ok`, or says why nothing ran (exit 1). The same two
/// tools the desktop loop teaches the model (switch `find-launch`).
async fn find_launch_cmd(args: &[String]) -> std::process::ExitCode {
    use friday_mobile::find_launch as fl;
    if !friday_mobile::features::on("find-launch") {
        eprintln!("friday find and launch are turned off (friday feature find-launch on).");
        return std::process::ExitCode::FAILURE;
    }
    // Private mode as the rest of FRIDAY reads it: the environment, friday.env
    // (where `friday private on` keeps it) and the daemon's state.json.
    let ctx = fl::Ctx::for_cli(
        friday_mobile::desktop_tool::audit_dir(),
        &friday_mobile::features::config_dir(),
    );
    let adapter = friday_mobile::desktop_tool::default_adapter();
    let result = if args[0] == "find" {
        fl::find(adapter.as_ref(), &ctx, &args[1..].join(" "))
            .await
            .map(|rows| serde_json::to_string(&rows).unwrap_or_default())
    } else {
        let key = args.get(1).map(String::as_str).unwrap_or("");
        let now = chrono::Local::now().timestamp();
        fl::launch(adapter.as_ref(), &ctx, key, false, now).await
    };
    match result {
        Ok(out) => {
            println!("{out}");
            std::process::ExitCode::SUCCESS
        }
        Err(said) => {
            eprintln!("{said}");
            std::process::ExitCode::FAILURE
        }
    }
}

async fn where_cmd(args: &[String]) -> std::process::ExitCode {
    let (json, query) = where_args(args);
    if query.trim().is_empty() {
        eprintln!("usage: friday-ctl where [--json] <what>");
        return std::process::ExitCode::from(2);
    }
    let fail = |reason: &str| {
        if json {
            println!(
                "{}",
                serde_json::json!({ "found": false, "reason": reason })
            );
        } else {
            eprintln!("{reason}");
        }
        std::process::ExitCode::FAILURE
    };
    let state_path = std::env::var("FRIDAY_STATE_FILE")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|_| ShellState::default_path());
    let addr = std::env::var("FRIDAY_CTL_ADDR")
        .ok()
        .or_else(|| read_listen(&state_path))
        .unwrap_or_else(|| "127.0.0.1:18432".to_string());
    let token = std::env::var("FRIDAY_CTL_TOKEN")
        .ok()
        .filter(|t| !t.is_empty())
        .or_else(|| read_token(&state_path));
    let Some(token) = token else {
        return fail("FRIDAY isn't running (try: friday doctor).");
    };
    // Pressing the ask key or typing this command is the go-ahead for this one look.
    let params = serde_json::json!({ "token": token, "query": query, "consent": true });
    match exchange(
        &addr,
        friday_mobile::method::UI_WHERE,
        params,
        Duration::from_secs(60),
        false,
    )
    .await
    {
        Ok((true, result)) => {
            if json {
                println!("{result}");
            } else {
                let name = result["name"].as_str().unwrap_or("");
                match result["reason"].as_str().filter(|r| !r.is_empty()) {
                    Some(why) => println!("{name}: {why}"),
                    None => println!("{name}"),
                }
            }
            std::process::ExitCode::SUCCESS
        }
        Ok((false, result)) => fail(
            result["reason"]
                .as_str()
                .or_else(|| result["error"].as_str())
                .unwrap_or("FRIDAY couldn't find that."),
        ),
        Err(e) => fail(&e),
    }
}

fn say(args: &[String]) -> std::process::ExitCode {
    if let Some(at) = args.iter().position(|a| a == "--setup") {
        let name = args
            .get(at + 1)
            .map(String::as_str)
            .unwrap_or(friday_mobile::speech::Kind::default().name());
        let Some(kind) = friday_mobile::speech::kind_from_name(name) else {
            eprintln!(
                "friday-ctl: unknown voice \"{name}\" (linnet, phonon, pocket, tinyvoca, kokoro, supertonic or kitten)"
            );
            return std::process::ExitCode::from(2);
        };
        let size = match kind {
            friday_mobile::speech::Kind::TinyVoca => "about 50 MB",
            friday_mobile::speech::Kind::Linnet => "about 85 MB",
            _ => "about 150 MB",
        };
        println!("Downloading FRIDAY's voice ({size}, once)...");
        return match friday_mobile::speech::setup(&friday_mobile::speech::voice_dir(), kind) {
            Ok(()) => {
                println!("Voice installed.");
                std::process::ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("friday-ctl: {e}");
                std::process::ExitCode::from(1)
            }
        };
    }
    // The installed voice's names, one per line as "<number> <name>" (the number is what `voice N` takes).
    if args.iter().any(|a| a == "--voices") {
        let Some(voice) = friday_mobile::speech::detect(&friday_mobile::speech::voice_dir()) else {
            eprintln!("friday-ctl: FRIDAY's voice isn't installed");
            return std::process::ExitCode::from(1);
        };
        for (i, name) in friday_mobile::speech::voice_names(voice.kind)
            .iter()
            .enumerate()
        {
            println!("{i} {name}");
        }
        return std::process::ExitCode::SUCCESS;
    }
    if args.iter().any(|a| a == "--stop") {
        friday_mobile::speech::stop_running();
        return std::process::ExitCode::SUCCESS;
    }
    // "-": the text is read as it comes, so an answer piped in while it
    // streams is spoken from its first sentence.
    let said = if args == ["-"] {
        friday_mobile::speech::say_reader(std::io::stdin())
    } else {
        friday_mobile::speech::say(&args.join(" "))
    };
    match said {
        // Stopped before the end (friday say --stop, the talk key, talking
        // over it): its own exit code, so nothing listens for a follow-up.
        Ok(spoken) if spoken.stopped => std::process::ExitCode::from(5),
        Ok(_) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("friday-ctl: {e}");
            std::process::ExitCode::from(1)
        }
    }
}

/// `friday-ctl riff keep-local`: stops riff's stream when it comes from the
/// network. What `friday private on` and `friday panic on` (and their Windows
/// forms) run, so private mode and panic keep riff on the person's own files.
/// Best effort: silent when riff isn't running or has nothing online.
async fn riff_keep_local() {
    let state_dir = friday_mobile::desktop_tool::audit_dir().unwrap_or_default();
    let config_dir = friday_mobile::features::config_dir();
    let env = friday_mobile::music::Env {
        state_dir: &state_dir,
        config_dir: &config_dir,
        runner_private: true,
        now: chrono::Utc::now().timestamp(),
    };
    if let Some(said) =
        friday_mobile::music::stop_online_stream(&friday_actions::RiffAdapter::new(), &env).await
    {
        println!("{said}");
    }
}

/// `panic-pauses-music` (off until turned on): `panic on` also pauses riff, after
/// everything else is stopped. Best effort with a short timeout: a missing riff
/// or a failure changes nothing. `panic off` never resumes it.
async fn riff_pause_for_panic() {
    if !friday_mobile::features::opt_in_on("panic-pauses-music") {
        return;
    }
    let state_dir = friday_mobile::desktop_tool::audit_dir().unwrap_or_default();
    let config_dir = friday_mobile::features::config_dir();
    let env = friday_mobile::music::Env {
        state_dir: &state_dir,
        config_dir: &config_dir,
        runner_private: true,
        now: chrono::Utc::now().timestamp(),
    };
    let _ = tokio::time::timeout(
        Duration::from_secs(2),
        friday_mobile::music::run(
            &friday_actions::RiffAdapter::new(),
            &env,
            &friday_mobile::music::Cmd::Pause,
        ),
    )
    .await;
}

/// `friday-ctl riff <verb> [words]` (`friday music ...`): control riff, the
/// person's music player, over its local socket. `riff ask <words>` is the
/// instant-answers path: exit 3 when the words are not a music command, riff
/// isn't running or the switch is off, so the caller goes on as before.
async fn riff(args: &[String]) -> std::process::ExitCode {
    use friday_mobile::music::{self, Cmd, Env, Outcome};
    let (state_dir, closed) = music::state_dir_or_closed(friday_mobile::desktop_tool::audit_dir());
    let config_dir = friday_mobile::features::config_dir();
    let env = Env {
        state_dir: &state_dir,
        config_dir: &config_dir,
        // No state folder: private mode and panic can't be read, so closed.
        runner_private: closed,
        now: chrono::Utc::now().timestamp(),
    };
    let adapter = music::riff_adapter(std::sync::Arc::new(std::sync::atomic::AtomicBool::new(
        false,
    )));
    let rest = args.get(1..).unwrap_or_default();
    let words = rest.join(" ");
    let cmd = match args.first().map(String::as_str) {
        Some("keep-local") => {
            riff_keep_local().await;
            return std::process::ExitCode::SUCCESS;
        }
        Some("status") => {
            let line = if !friday_mobile::features::on(music::SWITCH) {
                "riff: disabled (friday feature riff-control on)"
            } else if friday_actions::RiffClient::new().running().await {
                "riff: running"
            } else {
                "riff: not running"
            };
            println!("{line}");
            return std::process::ExitCode::SUCCESS;
        }
        Some("ask") => {
            let Some(cmd) = music::parse(&words) else {
                return std::process::ExitCode::from(3);
            };
            return match music::run(&adapter, &env, &cmd).await {
                // riff is up but has nothing loaded: a pause or a skip is for
                // whichever other player has something.
                Outcome::Failed(t)
                    if t == "Nothing is playing."
                        && cmd.another_player_can()
                        && cmd != Cmd::Now =>
                {
                    std::process::ExitCode::from(3)
                }
                Outcome::Said(t) | Outcome::Failed(t) => {
                    println!("{t}");
                    std::process::ExitCode::SUCCESS
                }
                Outcome::NoRiff(_) | Outcome::Off => std::process::ExitCode::from(3),
            };
        }
        Some("play") if words.is_empty() => Some(Cmd::Resume),
        Some("play") => music::parse(&format!("play {words}")),
        Some("queue") => music::queue_words(rest),
        Some("skip-to") if !words.is_empty() => Some(Cmd::SkipTo(words.to_lowercase())),
        Some("pause") => Some(Cmd::Pause),
        Some("resume") => Some(Cmd::Resume),
        Some("stop") => Some(Cmd::Stop),
        Some("next") => Some(Cmd::Next),
        Some("previous" | "prev") => Some(Cmd::Previous),
        Some("now" | "now-playing") => Some(Cmd::Now),
        Some("volume") => match words.trim() {
            "up" => Some(Cmd::VolumeDelta(0.1)),
            "down" => Some(Cmd::VolumeDelta(-0.1)),
            v => v
                .trim_end_matches('%')
                .parse::<f64>()
                .ok()
                .filter(|n| (0.0..=100.0).contains(n))
                .map(|n| Cmd::VolumeLevel(n / 100.0)),
        },
        _ => None,
    };
    let Some(cmd) = cmd else {
        eprintln!(
            "usage: friday music play <what>|pause|resume|stop|next|previous|volume up|down|<0-100>|now|queue [<what>|add <what>|next <what>|remove [<song>]|top <song>|clear]|skip-to <song>"
        );
        return std::process::ExitCode::from(2);
    };
    match music::run(&adapter, &env, &cmd).await {
        Outcome::Said(t) => {
            println!("{t}");
            std::process::ExitCode::SUCCESS
        }
        other => {
            eprintln!("{}", other.text());
            std::process::ExitCode::from(1)
        }
    }
}

/// `friday-ctl help`: the commands people use most (there are many more).
const HELP: &str = "friday-ctl: talk to FRIDAY's daemon from a terminal.

  goal <words>             ask or give a task (--json, --web, --wait)
  cancel [--id <request>]  cancel the goal in flight, or one waiting its turn by its id
  result <request>         how the ask with that id stands (its answer once it ended)
  where <words>            show where a control is on screen
  check [--json|--pass]    is everything working (--pass: counts and versions for a hardware pass)
  report                   versions, system and process counts for a bug report (no questions or answers)
  panic [on|off|status|drill]  stop everything until off (drill: what it would stop)
  private [on|off|status]  private mode (Windows; on Linux: friday private)
  providers                how each AI provider is doing
  say <words> | listen     speak, or listen
  agents, memory, backup, undo-file, local-ai, system-info  more; see docs/USING.md
  --version, help          this text";

/// What `friday-ctl` with no arguments prints: the commands that exist on both platforms, and where the rest is.
const BARE_USAGE: &str = "usage: friday-ctl <goal|cancel|system-info|context screen> [goal text] [--json] [--web] [--thorough [--avoid <provider>/<model>]] [--new-conversation] [--addr <host:port>] [--token <tok>]\nfriday-ctl help lists the other commands.";

#[tokio::main]
async fn main() -> std::process::ExitCode {
    let raw: Vec<String> = std::env::args().skip(1).collect();
    match raw.first().map(String::as_str) {
        Some("--version" | "-V" | "version") => {
            println!("friday-ctl {}", env!("CARGO_PKG_VERSION"));
            return std::process::ExitCode::SUCCESS;
        }
        Some("help" | "--help" | "-h") => {
            println!("{HELP}");
            return std::process::ExitCode::SUCCESS;
        }
        _ => {}
    }
    // `friday-ctl egress-note ...`: one line in `friday sent` for a download the
    // shell made (host, size, switch; never a name or content).
    if raw.first().map(String::as_str) == Some("egress-note") {
        return match friday_mobile::sent_log::note(&raw[1..]) {
            Ok(()) => std::process::ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("{e}");
                std::process::ExitCode::from(2)
            }
        };
    }
    friday_mobile::secrets::resolve_env();
    if raw.first().map(String::as_str) == Some("models") {
        return models(&raw[1..]).await;
    }
    if raw.first().map(String::as_str) == Some("say") {
        return say(&raw[1..]);
    }
    if raw.first().map(String::as_str) == Some("riff") {
        return riff(&raw[1..]).await;
    }
    // `friday-ctl voice-task <words>`: what the wake word does with "cancel
    // that", "no, I meant X" and "resume", typed instead. Exit 3: not a command
    // for a task that is running.
    if raw.first().map(String::as_str) == Some("voice-task") {
        if !friday_mobile::features::on("voice-steer") {
            println!("Steering a task by voice is turned off (friday feature voice-steer on).");
            return std::process::ExitCode::SUCCESS;
        }
        let words = raw[1..].join(" ");
        if let Some(reply) = friday_mobile::voice_task::spoken(&words, false) {
            println!("{reply}");
            return std::process::ExitCode::SUCCESS;
        }
        println!(
            "Nothing to do: that is not cancel, resume or a change for a task that is running."
        );
        return std::process::ExitCode::from(3);
    }
    if raw.first().map(String::as_str) == Some("watch") {
        return watch(&raw[1..]);
    }
    // `friday-ctl doc-text <file> [max-chars]`: a document's text, for asks.
    if raw.first().map(String::as_str) == Some("doc-text") {
        let Some(path) = raw.get(1) else {
            eprintln!("usage: friday-ctl doc-text <file> [max-chars]");
            return std::process::ExitCode::from(2);
        };
        let max = raw.get(2).and_then(|m| m.parse().ok()).unwrap_or(8000);
        return match friday_mobile::local_docs::doc_text(std::path::Path::new(path), max) {
            Some(text) => {
                println!("{text}");
                std::process::ExitCode::SUCCESS
            }
            None => std::process::ExitCode::from(1),
        };
    }
    if raw.first().map(String::as_str) == Some("meeting-speakers") {
        return std::process::ExitCode::from(friday_mobile::meeting_speakers::cli(&raw[1..]));
    }
    if raw.first().map(String::as_str) == Some("recall") {
        return recall(&raw[1..]).await;
    }
    if raw.first().map(String::as_str) == Some("window-text") {
        return window_text(&raw[1..]).await;
    }
    if raw.first().map(String::as_str) == Some("routine") {
        return routine(&raw[1..]).await;
    }
    if raw.first().map(String::as_str) == Some("listen") {
        return match raw.get(1).map(String::as_str) {
            Some("captions") => std::process::ExitCode::from(friday_mobile::listen::run_captions(
                raw.iter().any(|a| a == "--mic"),
                raw.iter().any(|a| a == "--record"),
            )),
            Some("wake") => std::process::ExitCode::from(friday_mobile::listen::run_wake()),
            Some("hold") => std::process::ExitCode::from(friday_mobile::listen::run_hold(
                raw.iter().any(|a| a == "--at-press"),
            )),
            Some("bus") => {
                // What the hardware pass asks: what the default microphone says about itself,
                // and whether FRIDAY would open it before the hold.
                match friday_sensors::audio::capture_identity() {
                    Some(id) => println!(
                        "{} container={} form-factor={} {}",
                        id.enumerator,
                        id.container,
                        id.form_factor.map_or("-".into(), |f| f.to_string()),
                        if friday_sensors::audio::is_built_in(&id) {
                            "built-in (opens at the press)"
                        } else if friday_sensors::audio::bus_is_bluetooth(&id.enumerator) {
                            "bluetooth (opens at the hold)"
                        } else {
                            "not clearly built in (opens at the hold)"
                        }
                    ),
                    None => println!("unknown (opens at the hold)"),
                }
                std::process::ExitCode::SUCCESS
            }
            Some("file") => match raw.get(2) {
                Some(path) => std::process::ExitCode::from(friday_mobile::listen::run_file(path)),
                None => {
                    eprintln!("usage: friday-ctl listen file <recording.wav>");
                    std::process::ExitCode::from(2)
                }
            },
            Some("record") => match raw.get(2) {
                Some(path) => {
                    let max = match raw.iter().position(|a| a == "--max") {
                        None => Some(friday_mobile::listen::HOLD_MAX_SECS),
                        Some(i) => raw.get(i + 1).and_then(|s| s.parse().ok()),
                    };
                    let decide_at = raw.iter().position(|a| a == "--decide");
                    if decide_at.is_some_and(|i| raw.get(i + 1).is_none()) {
                        eprintln!("friday-ctl: --decide needs a file");
                        return std::process::ExitCode::from(2);
                    }
                    let hold_at_at = raw.iter().position(|a| a == "--hold-at");
                    let hold_at =
                        hold_at_at.map(|i| raw.get(i + 1).and_then(|s| s.parse::<u64>().ok()));
                    if hold_at == Some(None) {
                        eprintln!("friday-ctl: --hold-at needs a time in microseconds since 1970");
                        return std::process::ExitCode::from(2);
                    }
                    match max {
                        Some(max) => {
                            std::process::ExitCode::from(friday_mobile::listen::run_record(
                                path,
                                max,
                                !raw.iter().any(|a| a == "--no-gap-check"),
                                raw.iter()
                                    .position(|a| a == "--stop-flag")
                                    .and_then(|i| raw.get(i + 1))
                                    .map(String::as_str),
                                decide_at.and_then(|i| raw.get(i + 1)).map(String::as_str),
                                hold_at.flatten(),
                            ))
                        }
                        None => {
                            eprintln!("friday-ctl: --max needs a number of seconds");
                            std::process::ExitCode::from(2)
                        }
                    }
                }
                None => {
                    eprintln!("usage: friday-ctl listen record <recording.wav> [--max <seconds>] [--no-gap-check] [--stop-flag <file>] [--decide <file> [--hold-at <microseconds>]]");
                    std::process::ExitCode::from(2)
                }
            },
            Some("answer") => std::process::ExitCode::from(friday_mobile::listen::run_answer(
                raw.iter()
                    .position(|a| a == "--wait")
                    .and_then(|i| raw.get(i + 1))
                    .and_then(|s| s.parse().ok()),
            )),
            Some("barge") => std::process::ExitCode::from(friday_mobile::listen::run_barge()),
            Some("hear") => {
                let result = match raw.get(2).map(String::as_str) {
                    None | Some("status") => {
                        print!("{}", friday_mobile::hear::status());
                        Ok(())
                    }
                    Some("setup") => raw
                        .get(3)
                        .ok_or_else(|| "which engine? friday voice hear".to_string())
                        .and_then(|n| friday_mobile::hear::setup(n)),
                    // The default for English, without changing the person's choice.
                    Some("install") => friday_mobile::hear::setup_default().map(|name| {
                        println!("Hearing: {name} installed (the default for English).")
                    }),
                    Some(name) => friday_mobile::hear::choose(name),
                };
                match result {
                    Ok(()) => std::process::ExitCode::SUCCESS,
                    Err(e) => {
                        eprintln!("friday-ctl: {e}");
                        std::process::ExitCode::from(1)
                    }
                }
            }
            // The wake pre-filter's helper process (started by `listen wake`).
            Some("spotter") => std::process::ExitCode::from(match raw.get(2) {
                Some(root) => friday_mobile::wake_spotter::run_helper(std::path::Path::new(root)),
                None => 2,
            }),
            Some("prefilter") => {
                match raw.get(2).map(String::as_str) {
                    None | Some("status") => {
                        print!("{}", friday_mobile::wake_spotter::status());
                        std::process::ExitCode::SUCCESS
                    }
                    Some("setup") => match friday_mobile::wake_spotter::setup() {
                        Ok(()) => {
                            println!("The wake pre-filter is installed. Turn it on: friday voice wake on");
                            std::process::ExitCode::SUCCESS
                        }
                        Err(e) => {
                            eprintln!("friday-ctl: {e}");
                            std::process::ExitCode::from(1)
                        }
                    },
                    Some(_) => {
                        eprintln!("usage: friday-ctl listen prefilter [status|setup]");
                        std::process::ExitCode::from(2)
                    }
                }
            }
            Some("setup") => {
                match friday_mobile::listen::setup(&friday_mobile::listen::whisper_dir()) {
                    Ok(()) => {
                        println!("Voice is set up. Hold the ask key and speak.");
                        std::process::ExitCode::SUCCESS
                    }
                    Err(e) => {
                        eprintln!("friday-ctl: {e}");
                        std::process::ExitCode::from(1)
                    }
                }
            }
            _ => {
                eprintln!(
                    "usage: friday-ctl listen captions [--mic] [--record] | wake | hold | record <wav> | file <wav> | answer | barge | hear | prefilter | setup"
                );
                std::process::ExitCode::from(2)
            }
        };
    }
    if raw.first().map(String::as_str) == Some("local-ai")
        && raw.get(1).map(String::as_str) == Some("install-llamacpp")
    {
        let Some(model) = raw.get(2) else {
            eprintln!(
                "usage: friday-ctl local-ai install-llamacpp <model|file.gguf> [--gpu|--cpu]"
            );
            return std::process::ExitCode::from(2);
        };
        // The same "progress" lines as pull; "done vision=0|1" at the end.
        // Neither: the build already set up (a "Use" of another model).
        let gpu = if raw.iter().any(|a| a == "--gpu") {
            Some(true)
        } else if raw.iter().any(|a| a == "--cpu") {
            Some(false)
        } else {
            None
        };
        let result = friday_mobile::local_ai::install_llamacpp(model, gpu, |e| {
            use std::io::Write;
            if let friday_mobile::local_ai::PullEvent::Progress(p, d, t) = e {
                println!("progress {p} {d} {t}");
            }
            let _ = std::io::stdout().flush();
        })
        .await;
        return match result {
            Ok(vision) => {
                println!("done vision={}", u8::from(vision));
                std::process::ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("friday-ctl: {e}");
                std::process::ExitCode::from(1)
            }
        };
    }
    if raw.first().map(String::as_str) == Some("local-ai")
        && raw.get(1).map(String::as_str) == Some("pull")
    {
        let Some(model) = raw.get(2) else {
            eprintln!("usage: friday-ctl local-ai pull <model>");
            return std::process::ExitCode::from(2);
        };
        // "progress <percent> <MB in> <MB in all>" lines, then "done".
        let result = friday_mobile::local_ai::ollama_pull(model, |e| {
            use std::io::Write;
            match e {
                friday_mobile::local_ai::PullEvent::Progress(p, d, t) => {
                    println!("progress {p} {d} {t}")
                }
                friday_mobile::local_ai::PullEvent::Done => println!("done"),
                _ => {}
            }
            let _ = std::io::stdout().flush();
        })
        .await;
        return match result {
            Ok(()) => std::process::ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("friday-ctl: {e}");
                std::process::ExitCode::from(1)
            }
        };
    }
    if raw.first().map(String::as_str) == Some("local-ai")
        && raw.get(1).map(String::as_str) == Some("engines")
    {
        return local_ai_engines(raw.iter().any(|a| a == "--json")).await;
    }
    if raw.first().map(String::as_str) == Some("local-ai") {
        return local_ai(&raw[1..]);
    }
    // `docs ... -`, `show ... -`, `where ... -` and `browser find -`: the question comes on
    // stdin, so it isn't on the command line for every program to read.
    let mut raw = raw;
    let browser_find = raw.first().map(String::as_str) == Some("browser")
        && raw.get(1).map(String::as_str) == Some("find");
    if (browser_find
        || matches!(
            raw.first().map(String::as_str),
            Some("docs" | "show" | "where")
        ))
        && raw.last().map(String::as_str) == Some("-")
    {
        let mut text = String::new();
        let _ = std::io::Read::read_to_string(&mut std::io::stdin(), &mut text);
        *raw.last_mut().unwrap() = text.trim_end_matches('\n').to_string();
    }
    if raw.first().map(String::as_str) == Some("docs") {
        return docs(&raw[1..]);
    }
    if raw.first().map(String::as_str) == Some("workspace") {
        return workspace(&raw[1..]);
    }
    // The browser starts the host: through the Linux wrapper as
    // `browser-host`, or (Windows) directly, with the extension's origin
    // (Chromium) or the manifest's path (Firefox) as the first argument.
    let started_by_browser = raw.first().is_some_and(|a| {
        a == "browser-host"
            || a.starts_with("chrome-extension://")
            || (a.contains("org.friday.browser") && a.ends_with(".json"))
    });
    if started_by_browser {
        // On a thread of its own: main is already inside a Tokio runtime, and
        // the Windows host starts its own (a nested block_on panics, so Brave
        // saw "Native host has exited").
        let code = std::thread::spawn(friday_mobile::browser_host::run_host)
            .join()
            .unwrap_or(1);
        return std::process::ExitCode::from(code);
    }
    // `friday-ctl browser find <question>`: ring what it names on the page in front.
    if raw.first().map(String::as_str) == Some("browser")
        && raw.get(1).map(String::as_str) == Some("find")
    {
        return match friday_mobile::browser_host::find(&raw[2..].join(" ")) {
            Ok(v) if v.get("found").and_then(serde_json::Value::as_bool) == Some(true) => {
                println!("{v}");
                std::process::ExitCode::SUCCESS
            }
            Ok(v) => {
                println!("{v}");
                std::process::ExitCode::FAILURE
            }
            Err(e) => {
                eprintln!("friday-ctl: {e}");
                std::process::ExitCode::FAILURE
            }
        };
    }
    if raw.first().map(String::as_str) == Some("browser")
        && raw.get(1).map(String::as_str) == Some("tab")
    {
        return match friday_mobile::browser_host::tab() {
            Ok(v) => {
                println!("{v}");
                std::process::ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("friday-ctl: {e}");
                std::process::ExitCode::FAILURE
            }
        };
    }
    if raw.first().map(String::as_str) == Some("mcp") {
        return mcp_serve();
    }
    if raw.first().map(String::as_str) == Some("thought") {
        return thought(&raw[1..]);
    }
    if raw.first().map(String::as_str) == Some("timeline") {
        return timeline(&raw[1..]);
    }
    // `friday-ctl import [--apply]`: keys and a model from other assistants,
    // previewed (keys shown by their last 4 characters), then added.
    if raw.first().map(String::as_str) == Some("import") {
        use friday_mobile::import;
        let Some(home) = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
        else {
            return std::process::ExitCode::FAILURE;
        };
        let found = import::find_all(std::path::Path::new(&home));
        let env_path = friday_mobile::backup::folders()[0].1.join("friday.env");
        let env = std::fs::read_to_string(&env_path).unwrap_or_default();
        print!("{}", import::preview(&found, &env));
        if raw.get(1).map(String::as_str) != Some("--apply") {
            if import::apply(&found, &env).1 > 0 {
                println!("Nothing was changed. Add these: friday import --apply");
            }
            return std::process::ExitCode::SUCCESS;
        }
        let (text, added) = import::apply(&found, &env);
        if added == 0 {
            println!("Nothing new to add.");
            return std::process::ExitCode::SUCCESS;
        }
        let tmp = env_path.with_extension("env.tmp");
        let written = env_path
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| {
                let mut opts = std::fs::OpenOptions::new();
                opts.write(true).create(true).truncate(true);
                #[cfg(unix)]
                std::os::unix::fs::OpenOptionsExt::mode(&mut opts, 0o600);
                std::io::Write::write_all(&mut opts.open(&tmp)?, text.as_bytes())
            })
            .and_then(|()| std::fs::rename(&tmp, &env_path));
        return match written {
            Ok(()) => {
                println!("Added {added}.");
                std::process::ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("friday-ctl: couldn't write {}: {e}", env_path.display());
                std::process::ExitCode::FAILURE
            }
        };
    }
    // `friday-ctl mask [--] <text…>`: the text with keys and passwords
    // masked, for history the hosts keep (one rule for both).
    if raw.first().map(String::as_str) == Some("mask") {
        // `mask -`: all of stdin (a whole answer), printed as it came.
        if raw.get(1).map(String::as_str) == Some("-") {
            let mut text = String::new();
            let _ = std::io::Read::read_to_string(&mut std::io::stdin(), &mut text);
            print!("{}", friday_goal_execution::mask_secrets(&text).0);
            return std::process::ExitCode::SUCCESS;
        }
        let words: Vec<&str> = raw[1..]
            .iter()
            .map(String::as_str)
            .skip_while(|w| *w == "--")
            .collect();
        println!(
            "{}",
            friday_goal_execution::mask_secrets(&words.join(" ")).0
        );
        return std::process::ExitCode::SUCCESS;
    }
    if raw.first().map(String::as_str) == Some("answers") {
        return answers(&raw[1..], &friday_intelligence::default_state_dir());
    }
    if raw.first().map(String::as_str) == Some("day") {
        return day(&raw[1..], &friday_intelligence::default_state_dir());
    }
    if matches!(raw.first().map(String::as_str), Some("show" | "where")) {
        return where_cmd(&raw[1..]).await;
    }
    if matches!(raw.first().map(String::as_str), Some("find" | "launch")) {
        return find_launch_cmd(&raw).await;
    }
    if raw.first().map(String::as_str) == Some("agent-hook") {
        return agent_hook(&raw[1..]);
    }
    if raw.first().map(String::as_str) == Some("agent-hooks") {
        return agent_hooks(&raw[1..]);
    }
    if raw.first().map(String::as_str) == Some("agent-allow") {
        return agent_allow(&raw[1..]);
    }
    if raw.first().map(String::as_str) == Some("agent-held") {
        return agent_held(&raw[1..]);
    }
    // A selection that is a JWT, a timestamp, a colour, base64, JSON, a cron
    // line or percent-encoded text, read here with no model:
    // `friday-ctl transform [--check]` (the text on stdin; --check prints just
    // the kind and exits 1 when it is none of these).
    if raw.first().map(String::as_str) == Some("transform") {
        use std::io::Read;
        let mut text = String::new();
        let _ = std::io::stdin().take(100_000).read_to_string(&mut text);
        let found = friday_mobile::features::on("quick-transforms")
            .then(|| friday_mobile::transform::detect(&text))
            .flatten();
        return match found {
            None => std::process::ExitCode::FAILURE,
            Some(t) => {
                if raw.iter().any(|a| a == "--check") {
                    println!("{}", t.kind);
                } else {
                    println!("{}\n{}", t.kind, t.text);
                }
                std::process::ExitCode::SUCCESS
            }
        };
    }
    // The desktop pet's life: `pet wake`, `pet touch pet|poke|shush|ask`,
    // `pet family`, `pet switch <species>`. JSON for the shell; no model.
    if raw.first().map(String::as_str) == Some("pet") {
        return pet(&raw[1..]);
    }
    // What the person is doing now: `presence` shows it, `presence set` is the
    // shell reporting facts (never a title). No model, nothing sent anywhere.
    if raw.first().map(String::as_str) == Some("presence") {
        return presence_cmd(&raw[1..]);
    }
    // After `friday undo`: keep what was undone as a lesson, say one line.
    if raw.first().map(String::as_str) == Some("lesson-undone") {
        if !friday_mobile::features::on("owning-mistakes") {
            return std::process::ExitCode::SUCCESS;
        }
        let state = friday_mobile::shell_state::ShellState::default_path();
        let path = state.with_file_name("lessons.jsonl");
        let said = friday_goal_execution::mask_secrets(&raw[1..].join(" ")).0;
        let line = friday_mobile::lessons::owned(&path, chrono::Local::now().timestamp(), &said);
        if !line.is_empty() {
            println!("{line}");
        }
        return std::process::ExitCode::SUCCESS;
    }
    // What FRIDAY believes about your situation:
    // `context [wrong <key>|not-now <key>|pin <folder|off>|pin-task <text|off>]`.
    // The other forms (`context screen ...`, `context text ...`) are the ask's own.
    if raw.first().map(String::as_str) == Some("context")
        && matches!(
            raw.get(1).map(String::as_str),
            None | Some("wrong") | Some("not-now") | Some("pin") | Some("pin-task")
        )
    {
        return context_cmd(&raw[1..]);
    }
    // Per-project decisions journal:
    // `decisions remember "<text>" [--project <folder>] [--supersedes d-N]`
    // `decisions list [--project <folder>] [--all]`
    // `decisions revoke d-N [--project <folder>]`
    if raw.first().map(String::as_str) == Some("decisions") {
        return decisions_cmd(&raw[1..]);
    }
    // Read-only project view ("where did we stop?"):
    // `project view [--project <folder>]`
    if raw.first().map(String::as_str) == Some("project") {
        return project_cmd(&raw[1..]);
    }
    // Quiet hours: `quiet-hours <HH:MM-HH:MM>|off|status`; `quiet-learn on|dismiss`
    // counts one explicit act (counts only, never content).
    if raw.first().map(String::as_str) == Some("quiet-hours") {
        return quiet_hours_cmd(&raw[1..]);
    }
    // `quiet-for <duration>`: the quiet flag with an end (`friday quiet for 2h`), so it turns
    // itself off. The daemon is nudged to look at its dates.
    if raw.first().map(String::as_str) == Some("quiet-for") {
        let state_dir = friday_intelligence::default_state_dir();
        let now = chrono::Local::now().timestamp();
        let usage = "Usage: friday quiet for <duration> (like 30m, 2h or 1d; at most 90d)";
        let secs = raw
            .get(1)
            .filter(|_| raw.len() == 2)
            .and_then(|d| friday_mobile::standing::parse_span(d))
            .filter(|s| (60..=friday_mobile::reflex_trust::LEASE_MAX_SECS).contains(s));
        let Some(secs) = secs else {
            eprintln!("{usage}");
            return std::process::ExitCode::from(2);
        };
        return match friday_mobile::shell_state::quiet_for(&state_dir, now, secs) {
            Ok(end) => {
                friday_mobile::reflex_run::nudge(&state_dir);
                let until = chrono::DateTime::from_timestamp(end, 0)
                    .map(|d| d.with_timezone(&chrono::Local).format("%H:%M").to_string())
                    .unwrap_or_default();
                println!("Quiet: on until {until} (friday quiet off to end it sooner).");
                std::process::ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("{e}");
                std::process::ExitCode::FAILURE
            }
        };
    }
    if raw.first().map(String::as_str) == Some("budget") {
        return budget_cmd(&raw[1..]);
    }
    if raw.first().map(String::as_str) == Some("mute") {
        return mute_cmd(&raw[1..], true);
    }
    if raw.first().map(String::as_str) == Some("unmute") {
        return mute_cmd(&raw[1..], false);
    }
    if raw.first().map(String::as_str) == Some("quiet-learn") {
        if friday_mobile::features::on("learned-quiet") {
            let dir = friday_mobile::shell_state::ShellState::default_path();
            let dir = dir.parent().unwrap_or(std::path::Path::new("."));
            let on = raw.get(1).map(String::as_str) == Some("on");
            let _ = friday_mobile::quiet_hours::record(dir, on, chrono::Local::now().naive_local());
        }
        return std::process::ExitCode::SUCCESS;
    }
    // What FRIDAY could use, from its own counts: `wishes [no <id>]`.
    if raw.first().map(String::as_str) == Some("wishes") {
        if !friday_mobile::features::on("wish-list") {
            println!("The wish list is turned off (friday feature wish-list on).");
            return std::process::ExitCode::SUCCESS;
        }
        let state = friday_mobile::shell_state::ShellState::default_path();
        let dir = state.parent().unwrap_or(std::path::Path::new("."));
        let now = chrono::Local::now().timestamp();
        if raw.get(1).map(String::as_str) == Some("no") {
            let id = raw.get(2).map(String::as_str).unwrap_or_default();
            if friday_mobile::wishes::say_no(dir, id, now) {
                println!("Noted: I will not bring up {id} for 30 days.");
                return std::process::ExitCode::SUCCESS;
            }
            eprintln!("friday wishes no <id>: see friday wishes for the names.");
            return std::process::ExitCode::from(2);
        }
        println!("{}", friday_mobile::wishes::list(dir, now));
        return std::process::ExitCode::SUCCESS;
    }
    // Your calendar files, read only: `calendar [today|tomorrow|week]`.
    if raw.first().map(String::as_str) == Some("calendar") {
        if !friday_mobile::features::on("calendar") {
            println!("The calendar is turned off (friday feature calendar on).");
            return std::process::ExitCode::SUCCESS;
        }
        let now = chrono::Local::now().naive_local();
        let day = now.date().and_time(chrono::NaiveTime::MIN);
        let (from, days, title) = match raw.get(1).map(String::as_str) {
            None | Some("today") => (day, 1, "today"),
            Some("tomorrow") => (day + chrono::Duration::days(1), 1, "tomorrow"),
            Some("week") => (day, 7, "in the next 7 days"),
            _ => {
                eprintln!("Usage: friday calendar [today|tomorrow|week]");
                return std::process::ExitCode::from(2);
            }
        };
        let events = friday_mobile::calendar::load(from, from + chrono::Duration::days(days));
        println!(
            "{}",
            friday_mobile::calendar::list(&events, title, days > 1)
        );
        return std::process::ExitCode::SUCCESS;
    }
    // One honest page about FRIDAY itself, from its own records: `self`.
    if raw.first().map(String::as_str) == Some("self") {
        if !friday_mobile::features::on("self-card") {
            println!("friday self is turned off (friday feature self-card on).");
            return std::process::ExitCode::SUCCESS;
        }
        // The level and private mode live in friday.env (the daemon's file,
        // not this shell's): read those two lines, an already set one wins.
        let config = std::env::var_os("XDG_CONFIG_HOME")
            .map(std::path::PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| std::path::Path::new(&h).join(".config")));
        let text = config
            .map(|d| std::fs::read_to_string(d.join("friday/friday.env")).unwrap_or_default())
            .unwrap_or_default();
        for (k, v) in text.lines().filter_map(|l| l.split_once('=')) {
            let k = k.trim();
            if matches!(k, "FRIDAY_AUTONOMY" | "FRIDAY_PRIVATE") && std::env::var_os(k).is_none() {
                std::env::set_var(k, v.trim().trim_matches('"'));
            }
        }
        let state = friday_mobile::shell_state::ShellState::default_path();
        let dir = state.parent().unwrap_or(std::path::Path::new("."));
        let facts = friday_mobile::self_card::gather(dir, chrono::Local::now().timestamp());
        println!("{}", friday_mobile::self_card::render(&facts));
        if let Some(line) = friday_mobile::battery_sched::paused_line() {
            println!("{line}");
        }
        return std::process::ExitCode::SUCCESS;
    }
    // "My internet doesn't work": five checks in order, the first failure named.
    if raw.first().map(String::as_str) == Some("net") {
        if !friday_mobile::features::on("net-ladder") {
            println!("friday net is turned off (friday feature net-ladder on).");
            return std::process::ExitCode::SUCCESS;
        }
        println!("{}", friday_mobile::net_ladder::run());
        return std::process::ExitCode::SUCCESS;
    }
    // "Go back after a bad update": the steps as text; nothing is run.
    #[cfg(target_os = "linux")]
    if raw.first().map(String::as_str) == Some("downgrade") {
        if !friday_mobile::features::on("downgrade-help") {
            println!("friday downgrade is turned off (friday feature downgrade-help on).");
            return std::process::ExitCode::SUCCESS;
        }
        let Some(pkg) = raw.get(1) else {
            println!("Usage: friday downgrade <package>");
            return std::process::ExitCode::from(2);
        };
        println!("{}", friday_mobile::downgrade::steps(pkg));
        return std::process::ExitCode::SUCCESS;
    }
    // Safe user-data folder targets for `friday uninstall --purge`.
    if raw.first().map(String::as_str) == Some("uninstall-targets") {
        for p in friday_mobile::uninstall::purge_targets(|k| std::env::var(k).ok()) {
            println!("{}", p.display());
        }
        return std::process::ExitCode::SUCCESS;
    }
    // "Why is my computer slow?": one look at what is waiting and what is busy.
    if raw.first().map(String::as_str) == Some("slow") {
        if !friday_mobile::features::on("slow-why") {
            println!("friday slow is turned off (friday feature slow-why on).");
            return std::process::ExitCode::SUCCESS;
        }
        println!(
            "{}",
            friday_mobile::slow::render(&friday_mobile::slow::read())
        );
        return std::process::ExitCode::SUCCESS;
    }
    // Loose files in Downloads into folders by kind: `tidy [apply|undo] [folder]`.
    if raw.first().map(String::as_str) == Some("tidy") {
        if !friday_mobile::features::on("downloads-tidy") {
            println!("friday tidy is turned off (friday feature downloads-tidy on).");
            return std::process::ExitCode::SUCCESS;
        }
        let state = friday_mobile::shell_state::ShellState::default_path();
        let state_dir = state
            .parent()
            .unwrap_or(std::path::Path::new("."))
            .to_path_buf();
        let word = raw.get(1).map(String::as_str).unwrap_or("preview");
        if word == "undo" {
            let (put_back, left) = friday_mobile::tidy::undo_paths(&state_dir);
            let back = put_back.len();
            // A reflex that moved these files is paused, like after any undo.
            friday_mobile::reflex::note_undone(
                &friday_mobile::features::config_dir(),
                &state_dir,
                &put_back,
                chrono::Local::now().timestamp(),
            );
            println!(
                "{back} file(s) put back{}.",
                if left > 0 {
                    format!(", {left} left where they are (changed since)")
                } else {
                    String::new()
                }
            );
            return std::process::ExitCode::SUCCESS;
        }
        let folder = raw
            .iter()
            .skip(if word == "apply" || word == "preview" {
                2
            } else {
                1
            })
            .find(|a| !a.starts_with('-'))
            .map(std::path::PathBuf::from)
            .or_else(|| {
                std::env::var_os("HOME").map(|h| std::path::Path::new(&h).join("Downloads"))
            });
        let Some(folder) = folder.filter(|f| f.is_dir()) else {
            eprintln!("friday tidy: no Downloads folder here; name one: friday tidy <folder>");
            return std::process::ExitCode::from(2);
        };
        // The canary reflex's decoy files are never moved.
        let canaries =
            friday_mobile::reflex_sources::canary_names(&friday_mobile::features::config_dir());
        let moves =
            friday_mobile::tidy::plan_skipping(&folder, chrono::Utc::now().timestamp(), &|n| {
                canaries.iter().any(|c| c == n)
            });
        if word == "apply" {
            match friday_mobile::tidy::apply(&state_dir, &moves) {
                Ok(n) => println!("{n} file(s) moved. Put them back: friday tidy undo"),
                Err(e) => {
                    eprintln!("friday tidy: {e}");
                    return std::process::ExitCode::FAILURE;
                }
            }
        } else {
            println!("{}", friday_mobile::tidy::preview(&moves, &folder));
        }
        return std::process::ExitCode::SUCCESS;
    }
    // Disk SMART health: read-only, never uses sudo.
    #[cfg(target_os = "linux")]
    if raw.first().map(String::as_str) == Some("disk-health") {
        if !friday_mobile::features::on("disk-health") {
            println!("friday disk-health is turned off (friday feature disk-health on).");
            return std::process::ExitCode::SUCCESS;
        }
        println!("{}", friday_mobile::disk_health::cli_report());
        return std::process::ExitCode::SUCCESS;
    }
    // The last failure's cause and the one step to take: `fix-it`. Runs nothing.
    if raw.first().map(String::as_str) == Some("fix-it") {
        if !friday_mobile::features::on("fix-it") {
            println!("friday fix-it is turned off (friday feature fix-it on).");
            return std::process::ExitCode::SUCCESS;
        }
        let state = friday_mobile::shell_state::ShellState::default_path();
        let json: serde_json::Value = std::fs::read_to_string(&state)
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();
        let last = &json["last_goal"];
        let failed = matches!(
            last["outcome"].as_str(),
            Some("failed") | Some("recoverable")
        );
        match last["error"].as_str().filter(|_| failed) {
            Some(e) => {
                let (cause, step) = friday_mobile::failures::fix_it(e);
                println!("What went wrong: {cause}\nWhat to do: {step}");
            }
            None => println!("The last ask did not fail, so there is nothing to fix."),
        }
        return std::process::ExitCode::SUCCESS;
    }
    // What happened lately and what changed just before: `why [--hours N]`.
    if raw.first().map(String::as_str) == Some("why") {
        if !friday_mobile::features::on("why") {
            println!("friday why is turned off (friday feature why on).");
            return std::process::ExitCode::SUCCESS;
        }
        let state = friday_mobile::shell_state::ShellState::default_path();
        let dir = state.parent().unwrap_or(std::path::Path::new("."));
        let hours: i64 = raw
            .iter()
            .position(|a| a == "--hours")
            .and_then(|i| raw.get(i + 1))
            .and_then(|d| d.parse().ok())
            .filter(|d| (1..=168).contains(d))
            .unwrap_or(6);
        println!(
            "{}",
            friday_mobile::why::why(dir, hours, chrono::Local::now().timestamp())
        );
        return std::process::ExitCode::SUCCESS;
    }
    // Services that failed, as the daemon saw them happen: `incidents [--days N]`.
    if raw.first().map(String::as_str) == Some("incidents") {
        let state = friday_mobile::shell_state::ShellState::default_path();
        let dir = state.parent().unwrap_or(std::path::Path::new("."));
        let days: i64 = raw
            .iter()
            .position(|a| a == "--days")
            .and_then(|i| raw.get(i + 1))
            .and_then(|d| d.parse().ok())
            .filter(|d| (1..=365).contains(d))
            .unwrap_or(7);
        let since = chrono::Local::now().timestamp() - days * 86_400;
        println!("{}", friday_mobile::unit_watch::report(dir, since));
        return std::process::ExitCode::SUCCESS;
    }
    // The spending allowance (off by default): `spending [status|limit task|month <amount>|currency <code>]`.
    // `friday spending on|off` flips the switch in the friday script.
    if raw.first().map(String::as_str) == Some("spending") {
        return spending_cmd(&raw[1..]);
    }
    // What FRIDAY did without asking, from the action log: `ledger [--days N]`.
    if raw.first().map(String::as_str) == Some("ledger") {
        if !friday_mobile::features::on("ledger") {
            println!("The ledger is turned off (friday feature ledger on).");
            return std::process::ExitCode::SUCCESS;
        }
        let state = friday_mobile::shell_state::ShellState::default_path();
        let dir = state.parent().unwrap_or(std::path::Path::new("."));
        let days: i64 = raw
            .iter()
            .position(|a| a == "--days")
            .and_then(|i| raw.get(i + 1))
            .and_then(|d| d.parse().ok())
            .filter(|d| (1..=365).contains(d))
            .unwrap_or(1);
        println!(
            "{}",
            friday_mobile::ledger::report_in(dir, days, chrono::Local::now().timestamp())
        );
        return std::process::ExitCode::SUCCESS;
    }
    // `friday autonomy why`: the last step the confidence gate held, and why.
    if raw.first().map(String::as_str) == Some("autonomy-why") {
        let state = friday_mobile::shell_state::ShellState::default_path();
        let dir = state.parent().unwrap_or(std::path::Path::new("."));
        println!("{}", friday_mobile::confidence::why_in(dir));
        return std::process::ExitCode::SUCCESS;
    }
    // `friday autonomy classes [reset <class>|all]`: earned trust per class.
    if raw.first().map(String::as_str) == Some("autonomy-classes") {
        let state = friday_mobile::shell_state::ShellState::default_path();
        let dir = state.parent().unwrap_or(std::path::Path::new("."));
        let cfg = friday_mobile::features::config_dir();
        let now = chrono::Local::now().timestamp();
        return match raw.get(1).map(String::as_str) {
            None => {
                println!("{}", friday_mobile::earned_trust::report(dir, &cfg, now));
                std::process::ExitCode::SUCCESS
            }
            Some("reset") if raw.len() == 3 => {
                match friday_mobile::earned_trust::reset(dir, &cfg, &raw[2], now) {
                    Ok(m) => {
                        println!("{m}");
                        std::process::ExitCode::SUCCESS
                    }
                    Err(e) => {
                        eprintln!("{e}");
                        std::process::ExitCode::FAILURE
                    }
                }
            }
            _ => {
                eprintln!("Usage: friday autonomy classes [reset <class>|all]");
                std::process::ExitCode::FAILURE
            }
        };
    }
    // `friday privacy providers [list|forget <host>]`: the provider hosts FRIDAY has sent a first
    // request to, after you saw it (`first-send-preview`). Forgetting is for a person at a terminal.
    if raw.first().map(String::as_str) == Some("privacy") {
        use std::io::IsTerminal;
        let person =
            friday_mobile::notes_run::person_at_terminal(std::io::stdin().is_terminal(), |k| {
                std::env::var(k).ok()
            });
        let state = friday_intelligence::default_state_dir();
        return match friday_mobile::first_send::cli(&state, &raw[1..], person) {
            Ok(m) => {
                println!("{m}");
                std::process::ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("{e}");
                std::process::ExitCode::FAILURE
            }
        };
    }
    // `friday forge status|pr|draft|drafts|grants|grant`: GitHub and GitLab through your own
    // gh and glab. Reads and drafts only; posting always asks (docs/roadmap/integrations-2.md).
    if raw.first().map(String::as_str) == Some("forge") {
        use std::io::IsTerminal;
        let env = friday_mobile::forge_run::Env::from_process();
        let person =
            friday_mobile::forge_run::person_at_terminal(std::io::stdin().is_terminal(), |k| {
                std::env::var(k).ok()
            });
        return match friday_mobile::forge_run::cli(&env, &raw[1..], person) {
            Ok(m) => {
                println!("{m}");
                std::process::ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("{e}");
                std::process::ExitCode::FAILURE
            }
        };
    }
    // `friday-ctl reflex-note ask|goal -`: what `friday ask` and `friday goal` call (with the ask on
    // stdin) so reflex proposals can count it; nothing is printed and nothing fails the ask.
    if raw.first().map(String::as_str) == Some("reflex-note") {
        use std::io::Read;
        let src = match raw.get(1).map(String::as_str) {
            Some("ask") => friday_mobile::reflex_propose::Source::Ask,
            Some("goal") => friday_mobile::reflex_propose::Source::Goal,
            _ => return std::process::ExitCode::SUCCESS,
        };
        let mut text = String::new();
        let _ = std::io::stdin().take(1024).read_to_string(&mut text);
        friday_mobile::reflex_propose::note_real(src, text.trim());
        return std::process::ExitCode::SUCCESS;
    }
    // `friday reflex list|show|why|events|add|enable|disable|remove|on|off|goals`: events in,
    // reactions out, no model in the middle (docs/roadmap/proactive.md). Changes that widen what
    // FRIDAY does need you at a terminal.
    if raw.first().map(String::as_str) == Some("reflex") {
        use std::io::IsTerminal;
        let config_dir = friday_mobile::features::config_dir();
        let state_dir = friday_intelligence::default_state_dir();
        let env = friday_mobile::reflex_run::CliEnv {
            state_dir: &state_dir,
            config_dir: &config_dir,
            now: chrono::Local::now().timestamp(),
        };
        let person =
            friday_mobile::reflex_run::person_at_terminal(std::io::stdin().is_terminal(), |k| {
                std::env::var(k).ok()
            });
        return match friday_mobile::reflex_run::cli(&env, &raw[1..], person) {
            Ok(m) => {
                println!("{m}");
                std::process::ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("{e}");
                std::process::ExitCode::FAILURE
            }
        };
    }
    // `friday digest [show|at <HH:MM>|at first-activity|on|off|status]`: the morning "what needs
    // me today" digest, built from FRIDAY's own records (docs/roadmap/proactive.md).
    if raw.first().map(String::as_str) == Some("digest") {
        use std::io::IsTerminal;
        let config_dir = friday_mobile::features::config_dir();
        let state_dir = friday_intelligence::default_state_dir();
        let person =
            friday_mobile::reflex_run::person_at_terminal(std::io::stdin().is_terminal(), |k| {
                std::env::var(k).ok()
            });
        return match friday_mobile::digest::cli(
            &state_dir,
            &config_dir,
            chrono::Local::now().timestamp(),
            &raw[1..],
            person,
        ) {
            Ok(m) => {
                println!("{m}");
                std::process::ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("{e}");
                std::process::ExitCode::FAILURE
            }
        };
    }
    // `friday breaks [on|off|status|every <minutes>]`: the opt-in break nudge, a timer only.
    if raw.first().map(String::as_str) == Some("breaks") {
        use std::io::IsTerminal;
        let config_dir = friday_mobile::features::config_dir();
        let state = friday_mobile::shell_state::ShellState::default_path();
        let state_dir = state
            .parent()
            .unwrap_or(std::path::Path::new("."))
            .to_path_buf();
        let person =
            friday_mobile::reflex_run::person_at_terminal(std::io::stdin().is_terminal(), |k| {
                std::env::var(k).ok()
            });
        return match friday_mobile::breaks::cli(
            &state_dir,
            &config_dir,
            chrono::Local::now().timestamp(),
            &raw[1..],
            person,
        ) {
            Ok(m) => {
                println!("{m}");
                std::process::ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("{e}");
                std::process::ExitCode::FAILURE
            }
        };
    }
    // `friday subscriptions [list|forget <domain>|status]`: what your mail clearly says about
    // subscriptions (switch: subscription-list); never added up, guessed or acted on.
    if raw.first().map(String::as_str) == Some("subscriptions") {
        let config_dir = friday_mobile::features::config_dir();
        let state_dir = friday_intelligence::default_state_dir();
        return match friday_mobile::subscriptions::cli(
            &state_dir,
            &config_dir,
            chrono::Local::now().timestamp(),
            &raw[1..],
        ) {
            Ok(m) => {
                println!("{m}");
                std::process::ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("{e}");
                std::process::ExitCode::FAILURE
            }
        };
    }
    // `friday mode [status|list|off|focus|create|learn|care|set ...|workspace ...]`: modes and
    // attention (docs/roadmap/vnext.md N3). A mode with a saved workspace opens it with the same
    // restore as `friday workspace restore`.
    if raw.first().map(String::as_str) == Some("mode") {
        use std::io::IsTerminal;
        let config_dir = friday_mobile::features::config_dir();
        let state_dir = friday_intelligence::default_state_dir();
        let person =
            friday_mobile::reflex_run::person_at_terminal(std::io::stdin().is_terminal(), |k| {
                std::env::var(k).ok()
            });
        return match friday_mobile::attention::cli(
            &state_dir,
            &config_dir,
            chrono::Local::now().timestamp(),
            &raw[1..],
            person,
        ) {
            Ok(m) => {
                println!("{m}");
                if let [name] = &raw[1..] {
                    if let Some(ws) = friday_mobile::attention::workspace_of(&config_dir, name) {
                        return workspace(&["restore".to_string(), ws]);
                    }
                }
                std::process::ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("{e}");
                std::process::ExitCode::FAILURE
            }
        };
    }
    // `friday calendar connect|list|add|...` (friday-ctl caldav ...) and `friday contacts ...`: the person's own CalDAV server (read,
    // and add or move their own events that have no guests, with undo) and contacts (read
    // only). The app password comes on stdin, never on the command line.
    if matches!(raw.first().map(String::as_str), Some("caldav" | "contacts")) {
        use std::io::IsTerminal;
        let dir = friday_mobile::features::config_dir();
        let state_dir = friday_mobile::desktop_tool::audit_dir().unwrap_or_default();
        let home = std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .map(std::path::PathBuf::from)
            .unwrap_or_default();
        let keychain = friday_mobile::secrets::SecretService;
        let stdin_tty = std::io::stdin().is_terminal();
        // The person: a terminal on stdin, or (when the wrapper pipes the password in)
        // on both output streams. A pipe, an agent, a mission or a standing task is not.
        let person_tty =
            stdin_tty || (std::io::stdout().is_terminal() && std::io::stderr().is_terminal());
        let env = friday_mobile::caldav_run::Env {
            dir: &dir,
            state_dir: &state_dir,
            home: &home,
            keychain: &keychain,
            now: chrono::Local::now().timestamp(),
            write_on: friday_mobile::features::opt_in_on(friday_mobile::caldav_caps::SWITCH),
            contacts_on: friday_mobile::features::opt_in_on(
                friday_mobile::caldav_caps::CONTACTS_SWITCH,
            ),
            private_mode: friday_mobile::pet_life::is_private_in(&state_dir, &dir),
            actor: friday_mobile::caldav_caps::actor(person_tty, &|k| std::env::var(k).ok()),
            extra_root: None,
        };
        let ask = |card: &str, yes: bool| {
            println!("{card}");
            // `--yes` and the question both need a real terminal on stdin.
            if !stdin_tty {
                println!("Nothing was written: this needs you at a terminal to confirm.");
                return false;
            }
            if yes {
                return true;
            }
            print!("Go ahead? [y/N] ");
            let _ = std::io::Write::flush(&mut std::io::stdout());
            let mut a = String::new();
            let _ = std::io::stdin().read_line(&mut a);
            matches!(a.trim().to_lowercase().as_str(), "y" | "yes")
        };
        let confirm = friday_mobile::caldav_run::Confirm {
            ask: &ask,
            yes: false,
        };
        let password = || {
            let mut p = String::new();
            let _ = std::io::stdin().read_line(&mut p);
            p
        };
        let out = if raw[0] == "caldav" {
            friday_mobile::caldav_run::cli(&env, &raw[1..], &confirm, &password).await
        } else {
            friday_mobile::caldav_run::contacts_cli(&env, &raw[1..]).await
        };
        return match out {
            Ok(m) => {
                println!("{m}");
                std::process::ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("{e}");
                std::process::ExitCode::FAILURE
            }
        };
    }
    // `friday mail grants [list|revoke <n>|clear]`: the mail permission boundary.
    if raw.first().map(String::as_str) == Some("mail-grants") {
        let dir = friday_mobile::features::config_dir();
        let now = chrono::Local::now().timestamp();
        let out = match (raw.get(1).map(String::as_str), raw.len()) {
            (None | Some("list"), 1 | 2) => Ok(friday_mobile::mail_caps::list_in(&dir, now)),
            (Some("revoke"), 3) => match raw[2].parse::<usize>() {
                Ok(n) => friday_mobile::mail_caps::revoke_in(&dir, n),
                Err(_) => Err("Usage: friday mail grants revoke <n>".to_string()),
            },
            (Some("clear"), 2) => friday_mobile::mail_caps::clear_in(&dir),
            _ => Err("Usage: friday mail grants [list|revoke <n>|clear]".to_string()),
        };
        return match out {
            Ok(m) => {
                if !friday_mobile::features::opt_in_on(friday_mobile::mail_caps::SWITCH) {
                    println!("(mail-integration is off: friday feature mail-integration on)");
                }
                println!("{m}");
                std::process::ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("{e}");
                std::process::ExitCode::FAILURE
            }
        };
    }
    // `friday mail connect|accounts|disconnect|check`: read-only IMAP (step 2 of the
    // mail plan). The app password comes on stdin, never on the command line.
    if matches!(
        raw.first().map(String::as_str),
        Some(
            "mail-connect"
                | "mail-accounts"
                | "mail-disconnect"
                | "mail-check"
                | "mail-triage"
                | "mail-forget"
                | "mail-draft"
                | "mail-drafts"
        )
    ) {
        let dir = friday_mobile::features::config_dir();
        let state_dir = friday_intelligence::default_state_dir();
        let keychain = friday_mobile::secrets::SecretService;
        let env = friday_mobile::mail_accounts::Env {
            dir: &dir,
            keychain: &keychain,
            on: friday_mobile::features::opt_in_on(friday_mobile::mail_caps::SWITCH),
            now: chrono::Local::now().timestamp(),
            extra_root: None,
        };
        let out = match (raw[0].as_str(), raw.len()) {
            ("mail-connect", 6..=8) => {
                let mut password = String::new();
                let _ = std::io::stdin().read_line(&mut password);
                let password = password.trim_end_matches(['\r', '\n']);
                match raw[3].parse::<u16>() {
                    Ok(port) => {
                        let sort = raw.get(6).map(String::as_str) == Some("triage");
                        let connected = friday_mobile::mail_accounts::connect(
                            &env,
                            friday_mobile::mail_accounts::NewAccount {
                                label: &raw[1],
                                server: &raw[2],
                                port,
                                username: &raw[4],
                                password,
                                folders: raw[5]
                                    .split(',')
                                    .map(|f| f.trim().to_string())
                                    .filter(|f| !f.is_empty())
                                    .collect(),
                            },
                        )
                        .await;
                        match connected {
                            Ok(m) => {
                                let mut m = Ok(m);
                                if sort {
                                    m = m.and_then(|m| {
                                        friday_mobile::mail_triage_run::grant_triage(&env, &raw[4])
                                            .map(|g| format!("{m}\n{g}"))
                                    });
                                }
                                if raw.get(7).map(String::as_str) == Some("draft") {
                                    m = m.and_then(|m| {
                                        friday_mobile::mail_draft_run::grant_draft(&env, &raw[4])
                                            .map(|g| format!("{m}\n{g}"))
                                    });
                                }
                                m
                            }
                            other => other,
                        }
                    }
                    Err(_) => Err("the port must be a number (993 is the usual one)".to_string()),
                }
            }
            ("mail-accounts", 1) => friday_mobile::mail_accounts::list(&env),
            ("mail-disconnect", 2) => friday_mobile::mail_accounts::disconnect(&env, &raw[1]),
            ("mail-check", 1) => friday_mobile::mail_accounts::check(&env).await,
            ("mail-check", 3) if raw[1] == "--body" => {
                friday_mobile::mail_accounts::show(&env, &raw[2]).await
            }
            ("mail-forget", 1) => friday_mobile::mail_triage_run::forget(&state_dir),
            ("mail-triage", _) => {
                let (mut o, mut bad) = (friday_mobile::mail_triage_run::Options::default(), false);
                let mut it = raw[1..].iter();
                while let Some(a) = it.next() {
                    match a.as_str() {
                        "--refresh" => o.refresh = true,
                        "--json" => o.json = true,
                        "--account" => match it.next() {
                            Some(v) => o.account = Some(v.clone()),
                            None => bad = true,
                        },
                        _ => bad = true,
                    }
                }
                if bad {
                    Err("Usage: friday mail triage [--refresh] [--account <address>] [--json]".to_string())
                } else {
                    let run = friday_mobile::mail_triage_run::RunEnv {
                        mail: env,
                        state_dir: &state_dir,
                        private_mode: friday_mobile::pet_life::is_private_in(&state_dir, &dir),
                        model: None,
                        today: chrono::Local::now().date_naive(),
                    };
                    friday_mobile::mail_triage_run::run(&run, &o).await
                }
            }
            ("mail-drafts", 1) => Ok(friday_mobile::mail_draft_run::drafts(&state_dir)),
            ("mail-draft", _) => {
                use std::io::IsTerminal;
                let usage = "Usage: friday mail draft <message-id> [--text \"...\" | --ask \"what to say\"] [--cc <address>] [--yes]";
                let mut o = friday_mobile::mail_draft_run::Options::default();
                let mut bad = raw.len() < 2;
                let mut it = raw[1..].iter();
                while let Some(a) = it.next() {
                    match a.as_str() {
                        "--yes" => o.yes = true,
                        "--text" => match it.next() {
                            Some(v) => o.text = Some(v.clone()),
                            None => bad = true,
                        },
                        "--ask" => match it.next() {
                            Some(v) => o.ask = Some(v.clone()),
                            None => bad = true,
                        },
                        "--cc" => match it.next() {
                            Some(v) => o.cc.push(v.clone()),
                            None => bad = true,
                        },
                        id if !id.starts_with("--") && o.id.is_empty() => o.id = id.to_string(),
                        _ => bad = true,
                    }
                }
                let tty = std::io::stdin().is_terminal();
                if bad || o.id.is_empty() {
                    Err(usage.to_string())
                } else if let Err(e) = friday_mobile::mail_draft_run::needs_the_person(tty, &|k| std::env::var(k).ok()) {
                    Err(e)
                } else {
                    let color = std::io::stdout().is_terminal() && std::env::var_os("NO_COLOR").is_none();
                    let confirm = |card: &str, default_yes: bool, yes: bool| {
                        println!("{card}");
                        if yes {
                            return true;
                        }
                        print!("Save this draft? {} ", if default_yes { "[Y/n]" } else { "[y/N]" });
                        let _ = std::io::Write::flush(&mut std::io::stdout());
                        let mut a = String::new();
                        let _ = std::io::stdin().read_line(&mut a);
                        match a.trim().to_lowercase().as_str() {
                            "y" | "yes" => true,
                            "" => default_yes,
                            _ => false,
                        }
                    };
                    let run = friday_mobile::mail_draft_run::RunEnv {
                        mail: env,
                        state_dir: &state_dir,
                        private_mode: friday_mobile::pet_life::is_private_in(&state_dir, &dir),
                        model: None,
                        mission: None,
                        nonce: rand::random::<u64>(),
                        confirm: &confirm,
                        color,
                    };
                    friday_mobile::mail_draft_run::run(&run, &o).await
                }
            }
            _ => Err("Usage: friday mail connect | accounts | disconnect <account> | check [--body <id>] | triage | forget | draft <message-id> | drafts".to_string()),
        };
        return match out {
            Ok(m) => {
                println!("{m}");
                std::process::ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("{e}");
                std::process::ExitCode::FAILURE
            }
        };
    }
    // Earned trust per action class, read-only: `trust`.
    if raw.first().map(String::as_str) == Some("trust") {
        if !friday_mobile::features::on("trust-page") {
            println!("The trust page is turned off (friday feature trust-page on).");
            return std::process::ExitCode::SUCCESS;
        }
        let state = friday_mobile::shell_state::ShellState::default_path();
        let dir = state.parent().unwrap_or(std::path::Path::new("."));
        let now = chrono::Local::now().timestamp();
        println!("{}", friday_mobile::trust::report(dir, now));
        return std::process::ExitCode::SUCCESS;
    }
    // `friday notes vault|grants|grant|search|show|links|tags|new`: Obsidian vaults, read on
    // demand and added to one new note at a time (docs/roadmap/integrations-2.md).
    if raw.first().map(String::as_str) == Some("notes") {
        use std::io::IsTerminal;
        let env = friday_mobile::notes_run::Env::from_process();
        let uses_stdin = raw.iter().any(|a| a == "--stdin");
        // With --stdin the text comes on stdin, so the yes is read from the terminal itself.
        let tty_in = std::io::stdin().is_terminal();
        #[cfg(unix)]
        let tty_dev = std::fs::File::open("/dev/tty").ok();
        #[cfg(not(unix))]
        let tty_dev: Option<std::fs::File> = None;
        let can_ask = tty_in || (uses_stdin && tty_dev.is_some());
        let person =
            friday_mobile::notes_run::person_at_terminal(can_ask, |k| std::env::var(k).ok());
        let read_stdin = || {
            use std::io::Read;
            let mut s = String::new();
            std::io::stdin()
                .take(friday_mobile::notes::MAX_NOTE_BYTES + 1)
                .read_to_string(&mut s)
                .map_err(|e| format!("could not read the text from stdin: {e}"))?;
            Ok(s)
        };
        let confirm = |card: &str, default_yes: bool| {
            println!("{card}");
            print!(
                "Create this note? {} ",
                if default_yes { "[Y/n]" } else { "[y/N]" }
            );
            let _ = std::io::Write::flush(&mut std::io::stdout());
            let mut a = String::new();
            if tty_in && !uses_stdin {
                let _ = std::io::stdin().read_line(&mut a);
            } else if let Some(t) = &tty_dev {
                use std::io::BufRead;
                let _ = std::io::BufReader::new(t).read_line(&mut a);
            }
            match a.trim().to_lowercase().as_str() {
                "y" | "yes" => true,
                "" => default_yes,
                _ => false,
            }
        };
        let io = friday_mobile::notes_run::Io {
            person,
            read_stdin: &read_stdin,
            confirm: &confirm,
        };
        return match friday_mobile::notes_run::cli(&env, &raw[1..], &io) {
            Ok(m) => {
                println!("{m}");
                std::process::ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("{e}");
                std::process::ExitCode::FAILURE
            }
        };
    }
    // `friday chat slack|discord ...`, `what-needs-me`, `keywords`: read-only Slack and Discord
    // channels through a bot token the person made (docs/roadmap/integrations-2.md, step 6).
    // The wrapper reads the token at a terminal (no echo) and pipes it to `connect`.
    if raw.first().map(String::as_str) == Some("chat-reads") {
        use std::io::IsTerminal;
        let env = friday_mobile::chat_reads::Env::from_process();
        let keychain = friday_mobile::secrets::SecretService;
        let var = |k: &str| std::env::var(k).ok();
        let io = friday_mobile::chat_reads::Io {
            person: friday_mobile::notes_run::person_at_terminal(
                std::io::stdin().is_terminal(),
                var,
            ),
            markers_clear: friday_mobile::notes_run::person_at_terminal(true, var),
            read_token: &|| {
                let mut t = String::new();
                std::io::stdin()
                    .read_line(&mut t)
                    .map_err(|e| format!("could not read the token: {e}"))?;
                Ok(t)
            },
            keychain: &keychain,
        };
        return match friday_mobile::chat_reads::cli(&env, &raw[1..], &io).await {
            Ok(m) => {
                println!("{m}");
                std::process::ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("{e}");
                std::process::ExitCode::FAILURE
            }
        };
    }
    // `friday mcp grant|grants|revoke|review|servers` (`friday-ctl mcp` is FRIDAY as a server):
    // what FRIDAY may do with the MCP servers you added (docs/roadmap/integrations-2.md).
    if raw.first().map(String::as_str) == Some("mcp-guard") {
        use std::io::IsTerminal;
        let env = friday_mobile::mcp_run::Env::from_process();
        let tty_in = std::io::stdin().is_terminal();
        let person =
            friday_mobile::notes_run::person_at_terminal(tty_in, |k| std::env::var(k).ok());
        // Only a person's well-formed grant or review reads the server's tool list.
        let listing = match friday_mobile::mcp_run::wants_listing(&raw[1..]) {
            Some(name) if person => match friday_mobile::mcp_servers::load_servers().get(name) {
                Some(server) => Some(friday_mobile::mcp_servers::list_raw(server).await),
                None => None,
            },
            _ => None,
        };
        let confirm = |card: &str| {
            println!("{card}");
            print!("[y/N] ");
            let _ = std::io::Write::flush(&mut std::io::stdout());
            let mut a = String::new();
            let _ = std::io::stdin().read_line(&mut a);
            matches!(a.trim().to_lowercase().as_str(), "y" | "yes")
        };
        let io = friday_mobile::mcp_run::Io {
            person,
            listing,
            confirm: &confirm,
        };
        return match friday_mobile::mcp_run::cli(&env, &raw[1..], &io) {
            Ok(m) => {
                println!("{m}");
                std::process::ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("{e}");
                std::process::ExitCode::FAILURE
            }
        };
    }
    // `friday chat telegram connect|pair|status|approvals|unpair|disconnect`: the owner-only
    // Telegram bridge (docs/roadmap/integrations-2.md, step 4). The bot token comes on stdin
    // from the `friday` wrapper's hidden prompt, never on a command line.
    if raw.first().map(String::as_str) == Some("chat-telegram") {
        use std::io::IsTerminal;
        #[cfg(unix)]
        let tty_dev = std::fs::File::open("/dev/tty").is_ok();
        #[cfg(not(unix))]
        let tty_dev = false;
        let can_ask =
            std::io::stdout().is_terminal() && (std::io::stdin().is_terminal() || tty_dev);
        let cfg = friday_mobile::features::config_dir();
        let state = friday_intelligence::default_state_dir();
        let keychain = friday_mobile::secrets::SecretService;
        let env = friday_mobile::chat_run::CliEnv {
            cfg: &cfg,
            state: &state,
            keychain: &keychain,
            now: chrono::Utc::now().timestamp(),
            person: friday_mobile::notes_run::person_at_terminal(can_ask, |k| {
                std::env::var(k).ok()
            }),
            base: friday_mobile::chat_telegram::base_from_env(),
        };
        let read_token = || {
            use std::io::Read;
            let mut t = String::new();
            let _ = std::io::stdin().take(512).read_to_string(&mut t);
            t.lines().next().unwrap_or("").to_string()
        };
        return match friday_mobile::chat_run::cli(&env, &raw[1..], &read_token).await {
            Ok(m) => {
                println!("{m}");
                std::process::ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("{e}");
                std::process::ExitCode::FAILURE
            }
        };
    }
    // Missions: goals that last days, with notes between looks (standing tasks).
    if raw.first().map(String::as_str) == Some("mission") {
        return mission_cmd(&raw[1..]);
    }
    if raw.first().map(String::as_str) == Some("guard") {
        return guard_cmd(&raw[1..]);
    }
    if raw.first().map(String::as_str) == Some("page-watch") {
        return watch_cmd(&raw[1..]);
    }
    if raw.first().map(String::as_str) == Some("agent-check") {
        return agent_check(&raw[1..]);
    }
    // `friday letter`: read a letter or bill on this computer (read, text,
    // add, list); the model is only asked by the shell, and only on request.
    if raw.first().map(String::as_str) == Some("letter") {
        return letter(&raw[1..]);
    }
    // "What did I miss?": from FRIDAY's own state, nothing sent anywhere.
    if raw.first().map(String::as_str) == Some("brief") {
        if !friday_mobile::features::on("brief") {
            println!("The brief is turned off (friday feature brief on).");
            return std::process::ExitCode::SUCCESS;
        }
        let state = friday_mobile::shell_state::ShellState::default_path();
        let dir = state.parent().unwrap_or(std::path::Path::new("."));
        let now = chrono::Local::now().timestamp();
        let since = friday_mobile::brief::since(dir, now);
        let said =
            friday_mobile::brief::text(dir, &friday_mobile::standing::store_path(), since, now);
        println!("{said}");
        let _ = friday_mobile::brief::mark_seen(dir, now);
        if raw.iter().any(|a| a == "--say") {
            let _ = friday_mobile::speech::say(&said);
        }
        return std::process::ExitCode::SUCCESS;
    }
    // What people have said about a topic lately (Hacker News and
    // GitHub): a typed command only, never in private mode.
    // The research inbox: reports the background job left (`research inbox`).
    if raw.first().map(String::as_str) == Some("research")
        && raw.get(1).map(String::as_str) == Some("inbox")
    {
        if !friday_mobile::features::on("research-inbox") {
            println!("The research inbox is turned off (friday feature research-inbox on).");
            return std::process::ExitCode::SUCCESS;
        }
        let state = friday_mobile::shell_state::ShellState::default_path();
        let dir = state.parent().unwrap_or(std::path::Path::new("."));
        let now = chrono::Utc::now().timestamp();
        let n = raw.get(3).and_then(|s| s.parse::<usize>().ok());
        match (raw.get(2).map(String::as_str), n) {
            (None, _) => println!("{}", friday_mobile::research_inbox::list_text(dir, now)),
            (Some("show"), Some(n)) => {
                match friday_mobile::research_inbox::show_text(dir, n, now) {
                    Some(t) => println!("{t}"),
                    None => return std::process::ExitCode::from(1),
                }
            }
            (Some("save"), Some(n)) if friday_mobile::research_inbox::save(dir, n, now) => {
                println!("Kept: it will not expire.")
            }
            (Some("drop"), Some(n)) if friday_mobile::research_inbox::drop_one(dir, n, now) => {
                println!("Removed.")
            }
            _ => {
                eprintln!("usage: friday research inbox [show N | save N | drop N]");
                return std::process::ExitCode::from(2);
            }
        }
        return std::process::ExitCode::SUCCESS;
    }
    // The background job behind `friday look-into` (not called by hand).
    if raw.first().map(String::as_str) == Some("research-job") {
        return research_job(&raw[1..]).await;
    }
    if raw.first().map(String::as_str) == Some("research") {
        if !friday_mobile::features::on("research") {
            println!("Research is turned off (friday feature research on).");
            return std::process::ExitCode::SUCCESS;
        }
        let state_path = std::env::var("FRIDAY_STATE_FILE")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|_| ShellState::default_path());
        // The environment, state.json and friday.env, like every other private check.
        let private = friday_mobile::decision_cards::is_private_mode(
            state_path.parent().unwrap_or(std::path::Path::new(".")),
        );
        if private {
            println!("Private mode is on: research reads nothing from the web.");
            return std::process::ExitCode::SUCCESS;
        }
        let mut days = 30u32;
        let mut words = Vec::new();
        let mut args = raw[1..].iter();
        while let Some(a) = args.next() {
            if a == "--days" {
                match args
                    .next()
                    .and_then(|d| d.parse::<u32>().ok())
                    .filter(|d| (1..=365).contains(d))
                {
                    Some(d) => days = d,
                    None => {
                        eprintln!("friday-ctl: --days takes a number from 1 to 365");
                        return std::process::ExitCode::from(2);
                    }
                }
            } else {
                words.push(a.as_str());
            }
        }
        println!(
            "{}",
            friday_mobile::research::run(&words.join(" "), days, chrono::Utc::now().timestamp())
                .await
        );
        return std::process::ExitCode::SUCCESS;
    }
    // Evening wrap-up: skips empty days unless --force is passed.
    if raw.first().map(String::as_str) == Some("daily") {
        let state = friday_mobile::shell_state::ShellState::default_path();
        let dir = state.parent().unwrap_or(std::path::Path::new("."));
        let force = raw.iter().any(|a| a == "--force");
        let now = chrono::Local::now().timestamp();
        if let Some(text) = friday_mobile::brief::daily(dir, now, force) {
            println!("{text}");
        }
        return std::process::ExitCode::SUCCESS;
    }
    // Getting to know you: up to 5 optional questions, at most once a day.
    if raw.first().map(String::as_str) == Some("know") {
        if !friday_mobile::features::on("getting-to-know") {
            println!("Getting to know you is turned off (friday feature getting-to-know on).");
            return std::process::ExitCode::SUCCESS;
        }
        let state = friday_mobile::shell_state::ShellState::default_path();
        let dir = state.parent().unwrap_or(std::path::Path::new("."));
        let now = chrono::Local::now().timestamp();
        return match raw.get(1).map(String::as_str) {
            None | Some("status") => {
                println!("{}", friday_mobile::know::status(dir, now));
                std::process::ExitCode::SUCCESS
            }
            Some("answer") => {
                let id = raw.get(2).map(String::as_str).unwrap_or_default();
                let text = if raw.len() > 3 {
                    raw[3..].join(" ")
                } else {
                    String::new()
                };
                match friday_mobile::know::answer(dir, id, &text, now) {
                    Ok(msg) => {
                        println!("{msg}");
                        std::process::ExitCode::SUCCESS
                    }
                    Err(e) => {
                        eprintln!("{e}");
                        std::process::ExitCode::from(2)
                    }
                }
            }
            Some("skip") => {
                let id = raw.get(2).map(String::as_str).unwrap_or_default();
                match friday_mobile::know::skip(dir, id, now) {
                    Ok(msg) => {
                        println!("{msg}");
                        std::process::ExitCode::SUCCESS
                    }
                    Err(e) => {
                        eprintln!("{e}");
                        std::process::ExitCode::from(2)
                    }
                }
            }
            Some("reset") => match friday_mobile::know::reset(dir, now) {
                Ok(msg) => {
                    println!("{msg}");
                    std::process::ExitCode::SUCCESS
                }
                Err(e) => {
                    eprintln!("{e}");
                    std::process::ExitCode::from(1)
                }
            },
            _ => {
                eprintln!("Usage: friday know [answer <id> <text> | skip <id> | reset]");
                std::process::ExitCode::from(2)
            }
        };
    }
    // The week in numbers, from FRIDAY's own files: nothing sent anywhere.
    if raw.first().map(String::as_str) == Some("week") {
        if !friday_mobile::features::on("week-look-back") {
            println!("The week look back is turned off (friday feature week-look-back on).");
            return std::process::ExitCode::SUCCESS;
        }
        let state = friday_mobile::shell_state::ShellState::default_path();
        let dir = state.parent().unwrap_or(std::path::Path::new("."));
        let egress =
            std::fs::read_to_string(friday_intelligence::default_egress_path()).unwrap_or_default();
        println!(
            "{}",
            friday_mobile::brief::week(
                dir,
                &friday_mobile::standing::store_path(),
                &egress,
                chrono::Local::now().timestamp()
            )
        );
        return std::process::ExitCode::SUCCESS;
    }
    // `friday-ctl export <folder>`: memory notes, preferences, saved answers
    // and question history as one readable Markdown file in an empty folder.
    if raw.first().map(String::as_str) == Some("export") {
        let Some(dest) = raw.get(1) else {
            eprintln!("friday-ctl: usage: friday-ctl export <folder>");
            return std::process::ExitCode::from(1);
        };
        let own = friday_mobile::backup::folders();
        let src = friday_mobile::export::Sources::in_dirs(&own[0].1, &own[1].1);
        let env = std::fs::read_to_string(own[0].1.join("friday.env")).unwrap_or_default();
        let vars: Vec<(String, String)> = std::env::vars().collect();
        let secrets = friday_mobile::export::credential_values(&env, &vars);
        return match friday_mobile::export::run(std::path::Path::new(dest), &src, &own, &secrets) {
            Ok(p) => {
                println!("Wrote {}.", p.display());
                std::process::ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("friday-ctl: {e}");
                std::process::ExitCode::from(1)
            }
        };
    }
    // A checked backup of settings, memory and history, its check, and a
    // restore that checks first and keeps the current files aside.
    if raw.first().map(String::as_str) == Some("backup") {
        if !friday_mobile::features::on("backup") {
            println!("Backups are turned off (Settings, Features: backup).");
            return std::process::ExitCode::SUCCESS;
        }
        use friday_mobile::backup;
        let stamp = chrono::Local::now().format("%Y-%m-%d-%H%M%S").to_string();
        let said = match (raw.get(1).map(String::as_str), raw.get(2)) {
            (Some("check"), Some(dir)) => backup::check(std::path::Path::new(dir)).map(|m| {
                format!(
                    "The backup is whole: {} files, made {}.",
                    m.files.len(),
                    m.created
                )
            }),
            (Some("restore"), Some(dir)) => {
                let dir = std::path::Path::new(dir);
                backup::restore(dir, &backup::folders(), &stamp).map(|n| {
                    // Made on another computer: saved folders now name this home.
                    let moved = match backup::this_home() {
                        Some(home) if friday_mobile::features::on("backup-new-home") => {
                            backup::rehome(dir, &backup::folders(), &home)
                        }
                        _ => Ok(0),
                    };
                    let moved = match moved {
                        Ok(0) => String::new(),
                        Ok(n) => format!(" Saved folders in {n} files now point at this computer's home."),
                        Err(e) => format!(" Saved folders couldn't all be pointed at this computer's home ({e})."),
                    };
                    format!(
                        "Restored {n} files. What they replaced is in before-restore-{stamp} in FRIDAY's folders, and your API keys were kept.{moved} Restart FRIDAY to use them."
                    )
                })
            }
            (Some("check" | "restore"), None) => {
                Err("usage: friday-ctl backup [folder] | check <folder> | restore <folder>".into())
            }
            (folder, _) => {
                let parent = folder
                    .map(std::path::PathBuf::from)
                    .unwrap_or_else(backup::default_parent);
                backup::create(&backup::folders(), &parent, &stamp).map(|(dir, n)| {
                    format!(
                        "Backed up {n} files to {} and checked them. API keys and downloaded voices aren't in it.",
                        dir.display()
                    )
                })
            }
        };
        return match said {
            Ok(s) => {
                println!("{s}");
                std::process::ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("friday-ctl: {e}");
                std::process::ExitCode::from(1)
            }
        };
    }
    // What FRIDAY may do on its own: every tool action and whether it runs,
    // is watched, asks first or never runs.
    if raw.first().map(String::as_str) == Some("risks") {
        if !friday_mobile::features::on("risk-table") {
            println!("The risk table is turned off (Settings, Features: risk-table).");
            return std::process::ExitCode::SUCCESS;
        }
        println!("{}", friday_mobile::risk_table::report());
        return std::process::ExitCode::SUCCESS;
    }
    // The plan for a goal and each step's risk class; nothing runs.
    if raw.first().map(String::as_str) == Some("rehearse") {
        if !friday_mobile::features::on("rehearsal") {
            println!("Rehearsal is turned off (Settings, Features: rehearsal).");
            return std::process::ExitCode::SUCCESS;
        }
        let goal = raw[1..].join(" ");
        if goal.trim().is_empty() {
            eprintln!("usage: friday rehearse \"<goal>\"");
            return std::process::ExitCode::from(2);
        }
        println!(
            "{}",
            friday_mobile::rehearsal::render(&friday_mobile::rehearsal::plan_steps(&goal))
        );
        return std::process::ExitCode::SUCCESS;
    }
    // Whether the action log is as FRIDAY wrote it (each line chained to
    // the one before).
    if raw.first().map(String::as_str) == Some("verify-log") {
        let Some(dir) = friday_mobile::desktop_tool::audit_dir() else {
            eprintln!("friday-ctl: no state folder");
            return std::process::ExitCode::from(1);
        };
        return match friday_mobile::action_log::verify(&dir) {
            Ok(s) => {
                println!("{s}");
                std::process::ExitCode::SUCCESS
            }
            Err(e) => {
                println!("Changed: {e}");
                std::process::ExitCode::from(1)
            }
        };
    }
    // The current conversation as a document (friday phone send thread).
    if raw.first().map(String::as_str) == Some("thread") {
        let state_path = std::env::var("FRIDAY_STATE_FILE")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|_| ShellState::default_path());
        let id = std::fs::read_to_string(state_path.with_file_name("conversation"))
            .ok()
            .and_then(|t| t.split_whitespace().next().map(str::to_string))
            .unwrap_or_default();
        return match friday_mobile::goal_runner::thread_markdown(
            &state_path.with_file_name("conversations.json"),
            &id,
        ) {
            Some(md) => {
                print!("{md}");
                std::process::ExitCode::SUCCESS
            }
            None => {
                eprintln!("friday-ctl: there's no conversation to send yet");
                std::process::ExitCode::from(1)
            }
        };
    }
    // Agent steps waiting for an answer, runs going now, standing tasks and
    // runs finished lately, in one list.
    if raw.first().map(String::as_str) == Some("activity") {
        if !friday_mobile::features::on("activity") {
            println!("The activity list is turned off (Settings, Features: activity).");
            return std::process::ExitCode::SUCCESS;
        }
        println!(
            "{}",
            friday_mobile::activity::report(
                &friday_mobile::agent_runs::runs_dir(),
                &friday_mobile::standing::store_path(),
                chrono::Utc::now().timestamp()
            )
        );
        return std::process::ExitCode::SUCCESS;
    }
    // How each AI provider has done lately, from the local egress log.
    // How long each stage of an ask took lately (median and p95).
    if raw.first().map(String::as_str) == Some("timings") {
        let log =
            std::fs::read_to_string(friday_intelligence::default_egress_path()).unwrap_or_default();
        let since = chrono::Utc::now().timestamp() - 7 * 86400;
        println!(
            "{}",
            friday_mobile::timings::report(&friday_mobile::timings::read(), &log, since, 7)
        );
        return std::process::ExitCode::SUCCESS;
    }
    // What one past ask sent, to whom (host only), and how long each stage took.
    if raw.first().map(String::as_str) == Some("trace") {
        if !friday_mobile::features::on("trace") {
            println!("Ask traces are turned off (friday feature trace on).");
            return std::process::ExitCode::SUCCESS;
        }
        if raw.len() > 2 {
            eprintln!("usage: friday-ctl trace [ask-id|last]");
            return std::process::ExitCode::from(2);
        }
        let state_path = std::env::var("FRIDAY_STATE_FILE")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|_| ShellState::default_path());
        let dir = state_path.parent().unwrap_or(std::path::Path::new("."));
        let env_file = friday_mobile::features::config_dir().join("friday.env");
        let env_private = std::env::var("FRIDAY_PRIVATE")
            .is_ok_and(|v| v == "1" || v.eq_ignore_ascii_case("true"))
            || std::fs::read_to_string(env_file).is_ok_and(|t| {
                t.lines()
                    .any(|l| matches!(l.trim(), "FRIDAY_PRIVATE=1" | "FRIDAY_PRIVATE=true"))
            });
        return match friday_mobile::trace::from_state_dir(
            dir,
            &state_path,
            raw.get(1).map(String::as_str),
            env_private,
        ) {
            Ok(out) => {
                println!("{out}");
                std::process::ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("{e}");
                std::process::ExitCode::from(1)
            }
        };
    }
    // How long each kind of record stays.
    if raw.first().map(String::as_str) == Some("retention") {
        println!("{}", friday_mobile::retention::describe());
        return std::process::ExitCode::SUCCESS;
    }
    // A fact forgotten from every place it was copied to.
    if raw.first().map(String::as_str) == Some("forget-everywhere") {
        let words = raw[1..]
            .iter()
            .filter(|a| *a != "--daemon-stopped")
            .cloned()
            .collect::<Vec<_>>()
            .join(" ");
        let state_path = ShellState::default_path();
        // A running daemon holds conversations in memory and would write
        // them back: it stops first (friday memory forget does that, and
        // says so with --daemon-stopped).
        let running = std::fs::read_to_string(&state_path).is_ok_and(|s| {
            s.contains("\"status\": \"running\"") || s.contains("\"status\":\"running\"")
        });
        if running && raw.iter().all(|a| a != "--daemon-stopped") {
            eprintln!("friday-ctl: stop FRIDAY first (friday memory forget does it for you)");
            return std::process::ExitCode::from(1);
        }
        let state = state_path
            .parent()
            .map(std::path::Path::to_path_buf)
            .unwrap_or_default();
        let places = friday_mobile::forget::Places {
            memory: friday_mobile::shell_state::memory_dir(
                std::env::var("FRIDAY_MEMORY_DIR").ok(),
                &state_path,
                std::path::Path::new("friday-data"),
            ),
            state,
            proposal: friday_mobile::about::tidy_path(),
            meta: friday_mobile::about::meta_path(),
        };
        return match friday_mobile::forget::everywhere(&places, &words) {
            Ok(done) if done.is_empty() => {
                println!("No other copy had \"{words}\".");
                std::process::ExitCode::SUCCESS
            }
            Ok(done) => {
                let list: Vec<String> = done.iter().map(|(w, n)| format!("{n} from {w}")).collect();
                println!(
                    "Also forgot it everywhere it was copied: {}.",
                    list.join(", ")
                );
                std::process::ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("friday-ctl: {e}");
                std::process::ExitCode::from(2)
            }
        };
    }
    if raw.first().map(String::as_str) == Some("usage") {
        let days: u32 = raw
            .iter()
            .position(|a| a == "--days")
            .and_then(|i| raw.get(i + 1))
            .and_then(|d| d.parse().ok())
            .filter(|d| (1..=365).contains(d))
            .unwrap_or(7);
        let log =
            std::fs::read_to_string(friday_intelligence::default_egress_path()).unwrap_or_default();
        let since = chrono::Utc::now().timestamp() - i64::from(days) * 86400;
        println!("{}", friday_mobile::usage::report(&log, since, days));
        return std::process::ExitCode::SUCCESS;
    }
    if raw.first().map(String::as_str) == Some("free-models-train") {
        let dir = friday_mobile::features::config_dir();
        let var = friday_mobile::features::off_var(&dir);
        let (code, is_err, msg) = free_models_train_cmd_in(&dir, &var, &raw[1..]);
        if !msg.is_empty() {
            if is_err {
                eprintln!("{msg}");
            } else {
                println!("{msg}");
            }
        }
        return code;
    }
    // Another assistant's notes into memory.md: a preview first, --apply adds;
    // `memory refused` lists candidates FRIDAY chose not to keep.
    if raw.first().map(String::as_str) == Some("memory") {
        let done = match raw.get(1).map(String::as_str) {
            Some("tidy") => memory_tidy(&raw[2..]),
            Some("refused") => memory_refused(),
            Some("refuse") => memory_refuse(&raw[2..]),
            _ => memory_import(&raw[1..]),
        };
        return match done {
            Ok(()) => std::process::ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("friday-ctl: {e}");
                std::process::ExitCode::from(2)
            }
        };
    }
    // Proof that nothing left: the egress log and the daemon's connections.
    if raw.first().map(String::as_str) == Some("offline-proof") {
        let hours: i64 = raw
            .get(1)
            .and_then(|h| h.parse().ok())
            .unwrap_or(24)
            .clamp(1, 24 * 30);
        let state_path = std::env::var("FRIDAY_STATE_FILE")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|_| ShellState::default_path());
        let dir = state_path.parent().unwrap_or(std::path::Path::new("."));
        let egress = std::fs::read_to_string(dir.join("egress.jsonl")).ok();
        let private = std::fs::read_to_string(&state_path)
            .ok()
            .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
            .and_then(|v| v["private"].as_bool())
            .unwrap_or(false);
        let since = chrono::Utc::now() - chrono::Duration::hours(hours);
        let agent_runs = friday_mobile::agent_runs::list(&friday_mobile::agent_runs::runs_dir())
            .iter()
            .filter(|r| r.started >= since.timestamp())
            .count();
        let conns = friday_mobile::offline_proof::daemon_connections();
        println!(
            "{}",
            friday_mobile::offline_proof::report(
                since,
                hours,
                &friday_mobile::offline_proof::Seen {
                    egress: egress.as_deref(),
                    private,
                    connections: conns.as_deref(),
                    agent_runs,
                    covers: friday_mobile::offline_proof::COVERS,
                },
            )
        );
        return std::process::ExitCode::SUCCESS;
    }
    // Ready-made standing tasks: listed, or one added by name.
    if raw.first().map(String::as_str) == Some("tasks") {
        use friday_mobile::standing;
        let said = match (raw.get(1).map(String::as_str), raw.get(2)) {
            (Some("recipes"), _) => Ok(standing::RECIPES
                .iter()
                .map(|r| format!("{}: {}", r.id, r.what))
                .collect::<Vec<_>>()
                .join("\n")
                + "\nAdd one: friday tasks recipe <name>"),
            (Some("recipe"), Some(id)) => {
                standing::add_recipe(&standing::store_path(), id, chrono::Utc::now().timestamp())
            }
            _ => Err("usage: friday-ctl tasks recipes | recipe <name>".into()),
        };
        return match said {
            Ok(s) => {
                println!("{s}");
                std::process::ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("friday-ctl: {e}");
                std::process::ExitCode::from(1)
            }
        };
    }
    // `friday undo` of a file FRIDAY wrote: put back while it's unchanged.
    if raw.first().map(String::as_str) == Some("undo-file") {
        let (Some(path), Some(copy), Some(written), Some(dir)) = (
            raw.get(1),
            raw.get(2),
            raw.get(3),
            friday_mobile::desktop_tool::audit_dir(),
        ) else {
            eprintln!("usage: friday-ctl undo-file <path> <kept copy or \"\"> <hash>");
            return std::process::ExitCode::from(2);
        };
        return match friday_mobile::file_undo::undo(&dir, std::path::Path::new(path), copy, written)
        {
            Ok(s) => {
                println!("{s}");
                std::process::ExitCode::SUCCESS
            }
            Err(e) => {
                println!("Can't undo that: {e}.");
                std::process::ExitCode::from(1)
            }
        };
    }
    // Recent things FRIDAY did on its own for the paired phone, and phone file-undo.
    if raw.first().map(String::as_str) == Some("undo-feed") {
        let state = friday_mobile::shell_state::ShellState::default_path();
        let dir = state.parent().unwrap_or(std::path::Path::new("."));
        let json_mode = raw.iter().any(|a| a == "--json");
        if raw.get(1).map(String::as_str) == Some("count") {
            let since = raw
                .get(2)
                .filter(|s| !s.starts_with("--"))
                .and_then(|s| s.parse::<i64>().ok())
                .unwrap_or(0);
            let on = friday_mobile::features::on(friday_mobile::undo_feed::ARRIVE_FEATURE);
            let count = friday_mobile::undo_feed::count_since(dir, since);
            if json_mode {
                let mut out = serde_json::json!({ "count": count });
                if !on {
                    out["off"] = serde_json::Value::Bool(true);
                }
                println!("{out}");
            } else if !on {
                println!("The arrive card is turned off (friday feature arrive-card on).");
            } else {
                println!("{count}");
            }
            return std::process::ExitCode::SUCCESS;
        }
        if raw.get(1).map(String::as_str) == Some("undo") {
            let Some(id) = raw.get(2).filter(|s| !s.starts_with("--")) else {
                eprintln!("usage: friday-ctl undo-feed undo <id> [--json]");
                return std::process::ExitCode::from(2);
            };
            let reply = friday_mobile::undo_feed::undo(dir, id);
            if json_mode {
                println!("{}", serde_json::to_string(&reply).unwrap_or_default());
            } else if reply.ok {
                println!("{}", reply.message.as_deref().unwrap_or("Undone."));
            } else {
                println!(
                    "Can't undo that: {}.",
                    reply.error.as_deref().unwrap_or("failed")
                );
            }
            return if reply.ok {
                std::process::ExitCode::SUCCESS
            } else {
                std::process::ExitCode::from(1)
            };
        }
        let now = chrono::Local::now().timestamp();
        let feed = friday_mobile::undo_feed::read(dir, now);
        if json_mode {
            println!("{}", serde_json::to_string(&feed).unwrap_or_default());
        } else if feed.off {
            println!("The phone undo feed is turned off (friday feature phone-undo-feed on).");
        } else if feed.entries.is_empty() {
            println!("Nothing FRIDAY did on its own lately.");
        } else {
            for e in &feed.entries {
                let tag = if e.undoable { " [undo]" } else { "" };
                println!("{}  {}{}", e.when, e.what, tag);
            }
        }
        return std::process::ExitCode::SUCCESS;
    }
    // How many agent runs are going right now, for the phone's walk-away card.
    if raw.first().map(String::as_str) == Some("walk-away") {
        let dir = friday_mobile::agent_runs::runs_dir();
        let json_mode = raw.iter().any(|a| a == "--json");
        match friday_mobile::agent_runs::walk_away_report(&dir) {
            Some(n) => {
                if json_mode {
                    println!("{}", serde_json::json!({ "agents_running": n }));
                } else {
                    println!("{n} agent(s) running.");
                }
            }
            None => {
                if json_mode {
                    println!(r#"{{"off":true}}"#);
                } else {
                    println!(
                        "The walk-away card is turned off (friday feature walk-away-card on)."
                    );
                }
            }
        }
        return std::process::ExitCode::SUCCESS;
    }
    // A run's separate copy: brought in (staged) or dropped.
    if raw.first().map(String::as_str) == Some("agents") {
        let dir = friday_mobile::agent_runs::runs_dir();
        let done = match (raw.get(1).map(String::as_str), raw.get(2)) {
            (Some("accept"), Some(id)) => friday_mobile::agent_runs::accept(&dir, id),
            (Some("discard"), Some(id)) => friday_mobile::agent_runs::discard(&dir, id),
            (Some("compare"), Some(id)) => friday_mobile::agent_runs::compare(&dir, id),
            (Some("say"), Some(id)) if friday_mobile::features::on("agent-steer") => {
                let note = raw[3..].join(" ");
                friday_mobile::agent_steer::say(&dir, id, &note, chrono::Utc::now().timestamp())
            }
            (Some("notes"), Some(id)) if friday_mobile::features::on("agent-steer") => {
                friday_mobile::agent_steer::show_notes(&dir, id)
            }
            (Some("take"), Some(id)) if friday_mobile::features::on("agent-takeover") => {
                friday_mobile::agent_steer::take(&dir, id)
            }
            (Some("give-back"), Some(id)) if friday_mobile::features::on("agent-takeover") => {
                let yes = raw.iter().any(|a| a == "--yes");
                friday_mobile::agent_steer::give_back(&dir, id, yes)
            }
            (Some("capsule"), Some(id)) => friday_mobile::agent_runs::show_capsule(&dir, id),
            (Some("tidy"), _) => {
                // A --days that isn't 1 to 365 is refused, never read as 14.
                let days = match raw.iter().position(|a| a == "--days") {
                    None => Ok(14),
                    Some(i) => raw
                        .get(i + 1)
                        .and_then(|d| d.parse::<u32>().ok())
                        .filter(|d| (1..=365).contains(d))
                        .ok_or_else(|| "--days takes a number from 1 to 365".to_string()),
                };
                let apply = raw.iter().any(|a| a == "--yes");
                days.and_then(|days| {
                    friday_mobile::agent_runs::tidy(
                        &dir,
                        days,
                        apply,
                        chrono::Utc::now().timestamp(),
                    )
                })
            }
            _ => Err(
                "usage: friday-ctl agents accept|discard|compare|capsule|notes|take|give-back <id> | say <id> <note> | tidy [--days N] [--yes] (say and notes need the agent-steer feature, take and give-back agent-takeover)"
                    .into(),
            ),
        };
        return match done {
            Ok(said) => {
                println!("{said}");
                std::process::ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("friday-ctl: {e}");
                std::process::ExitCode::from(1)
            }
        };
    }
    // How each AI provider is doing, from the files next to state.json.
    if raw.first().map(String::as_str) == Some("providers") {
        let state_path = std::env::var("FRIDAY_STATE_FILE")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|_| ShellState::default_path());
        let dir = state_path.parent().unwrap_or(std::path::Path::new("."));
        print!(
            "{}",
            friday_mobile::provider_status::report(dir, chrono::Utc::now())
        );
        return std::process::ExitCode::SUCCESS;
    }
    if raw.first().map(String::as_str) == Some("check") {
        return run_check(&raw[1..]).await;
    }
    if raw.first().map(String::as_str) == Some("report") {
        print_pass();
        return std::process::ExitCode::SUCCESS;
    }
    if raw.first().map(String::as_str) == Some("panic") {
        return match raw.get(1).map(String::as_str) {
            Some("drill") => run_panic_drill(&raw[2..]).await,
            Some(w @ ("on" | "off" | "status")) if cfg!(windows) => run_panic_switch(w).await,
            _ if cfg!(windows) => {
                eprintln!("usage: friday-ctl panic [on|off|status|drill [--json]]");
                std::process::ExitCode::from(2)
            }
            _ => {
                eprintln!("usage: friday-ctl panic drill [--json] (friday panic on|off|status stops and starts FRIDAY here)");
                std::process::ExitCode::from(2)
            }
        };
    }
    if raw.first().map(String::as_str) == Some("private") {
        return run_private_switch(raw.get(1).map(String::as_str).unwrap_or("status")).await;
    }

    // Resolve the daemon address + token, in precedence order: explicit CLI
    // flags, then env overrides, then the file-backed state.
    let state_path = if let Ok(p) = std::env::var("FRIDAY_STATE_FILE") {
        std::path::PathBuf::from(p)
    } else {
        ShellState::default_path()
    };
    // Address precedence: --addr, then FRIDAY_CTL_ADDR, then the address the
    // daemon published in state.json (it is not always the default port),
    // then the default.
    let mut addr_str = std::env::var("FRIDAY_CTL_ADDR")
        .ok()
        .or_else(|| read_listen(&state_path))
        .unwrap_or_else(|| "127.0.0.1:18432".to_string());
    let mut token = std::env::var("FRIDAY_CTL_TOKEN").ok().unwrap_or_default();
    let mut wait = false;
    let mut stream = false;
    let mut json = false;
    // Optional goal fields: `--web`, `--thorough`, `--avoid <provider>/<model>`.
    let mut ask_opts = serde_json::Map::new();
    let mut question: Option<String> = None;
    let mut new_conversation = false;

    // Scan ALL tokens for flags (`--addr`/`--token`/`--wait` may appear before
    // or after the subcommand) so they never leak into the goal text. The first
    // non-flag token is the subcommand; the rest are goal words.
    let mut positional: Vec<String> = Vec::new();
    let mut i = 0;
    let mut confirm: Option<String> = None;
    let mut region: Option<String> = None;
    let mut picture = false;
    while i < raw.len() {
        let w = &raw[i];
        if w == "--addr" && i + 1 < raw.len() {
            addr_str = raw[i + 1].clone();
            i += 2;
        } else if w == "--token" && i + 1 < raw.len() {
            token = raw[i + 1].clone();
            i += 2;
        } else if w == "--ask" && i + 1 < raw.len() {
            question = Some(raw[i + 1].clone());
            i += 2;
        } else if w == "--region" && i + 1 < raw.len() {
            region = Some(raw[i + 1].clone());
            i += 2;
        } else if w == "--confirm" && i + 1 < raw.len() {
            confirm = Some(raw[i + 1].clone());
            i += 2;
        } else if w == "--confirm-id" && i + 1 < raw.len() {
            // The id of the card the yes answers (`needs_confirmation.approval_id`): a
            // confirm counts only with it (K8).
            ask_opts.insert("confirm_id".into(), serde_json::json!(raw[i + 1]));
            i += 2;
        } else if w == "--confirm-by" && i + 1 < raw.len() {
            // `act`: the host answered by itself at the owner's "act" level, not a person.
            ask_opts.insert("confirm_by".into(), serde_json::json!(raw[i + 1]));
            i += 2;
        } else if w == "--picture" {
            picture = true;
            i += 1;
        } else if w == "--wait" {
            wait = true;
            i += 1;
        } else if w == "--json" {
            // The stable form for scripts (specs/ask-json.md).
            json = true;
            wait = true;
            i += 1;
        } else if w == "--stream" {
            stream = true;
            i += 1;
        } else if w == "--web" {
            ask_opts.insert("web".into(), serde_json::json!(true));
            i += 1;
        } else if w == "--thorough" {
            ask_opts.insert("thorough".into(), serde_json::json!(true));
            i += 1;
        } else if w == "--scheduled" {
            // A standing task asking on its own: only what can be undone runs.
            ask_opts.insert("scheduled".into(), serde_json::json!(true));
            i += 1;
        } else if w == "--typed" {
            // Typed with nothing added: a public free tier may answer (LAI-6).
            ask_opts.insert("typed".into(), serde_json::json!(true));
            i += 1;
        } else if w == "--new-conversation" {
            new_conversation = true;
            i += 1;
        } else if w == "--avoid" && i + 1 < raw.len() {
            // `provider/model`; the model id may itself hold a `/`.
            if let Some((provider, model)) = raw[i + 1].split_once('/') {
                ask_opts.insert(
                    "avoid".into(),
                    serde_json::json!({ "provider": provider, "model": model }),
                );
            }
            i += 2;
        } else {
            positional.push(w.clone());
            i += 1;
        }
    }

    let Some(sub) = positional.first() else {
        eprintln!("{}", BARE_USAGE);
        return std::process::ExitCode::from(if json { 2 } else { 1 });
    };
    let sub = sub.clone();
    let mut goal_words = positional.into_iter().skip(1).collect::<Vec<_>>();
    // `goal -`: the question comes on stdin, so it (and any selection or page
    // text with it) isn't on the command line for every program to read.
    if sub == "goal" && goal_words.len() == 1 && goal_words[0] == "-" {
        let mut text = String::new();
        let _ = std::io::Read::read_to_string(&mut std::io::stdin(), &mut text);
        goal_words = vec![text.trim_end_matches('\n').to_string()];
    }
    if sub == "result" {
        return result_of(&state_path, &goal_words, json);
    }
    if json {
        // The contract (specs/ask-json.md) is for a question only, and its
        // one object leaves no room for {"partial": ...} lines.
        if sub != "goal" || goal_words.join(" ").trim().is_empty() {
            eprintln!("usage: friday-ctl goal --json [--web] [--new-conversation] <question>");
            return std::process::ExitCode::from(2);
        }
        stream = false;
    }
    if sub == "goal" {
        // A first request to a new provider host is shown only when a person is
        // there to be asked: not for a script (--json), a standing task, or a
        // run an agent or a mission started (`first-send-preview`).
        let person = !json
            && !ask_opts.contains_key("scheduled")
            && friday_mobile::notes_run::person_at_terminal(true, |k| std::env::var(k).ok());
        ask_opts.insert("person".into(), serde_json::json!(person));
        // Optional: when the host's hotkey fired, in ms since boot (`press` in the timings).
        if let Some(ms) = std::env::var("FRIDAY_PRESS_BOOT_MS")
            .ok()
            .and_then(|v| v.trim().parse::<u64>().ok())
        {
            ask_opts.insert("press_boot_ms".into(), serde_json::json!(ms));
            // Optional, with a press: when the host first drew a card for it (same clock).
            if let Some(shown) = std::env::var("FRIDAY_SHOWN_BOOT_MS")
                .ok()
                .and_then(|v| v.trim().parse::<u64>().ok())
            {
                ask_opts.insert("shown_boot_ms".into(), serde_json::json!(shown));
            }
        }
        ask_opts.insert(
            "conversation".into(),
            serde_json::json!(conversation_id(
                &state_path.with_file_name("conversation"),
                new_conversation,
                ask_opts.contains_key("confirm_id"),
                now_ms()
            )),
        );
    }

    if sub == "context" {
        // R5-2-5-3: consent + disclosure come first, before any daemon or
        // state-file access, so a decline never touches the daemon at all. The
        // provider sees nothing unless the user explicitly answers `y`.
        //
        // R5-2-5-3-1: `--yes` means the caller (the shell panel) already
        // collected explicit consent via its Share button, so the terminal
        // prompt is skipped. `consent: true` is still sent and still enforced
        // by the frozen ContextGate — this only skips the TTY prompt, it never
        // weakens the gate.
        let channel = goal_words.first().map(String::as_str).unwrap_or("");
        if channel != "screen" {
            eprintln!("friday-ctl context <screen> — only 'screen' context is supported");
            return std::process::ExitCode::FAILURE;
        }
        let assume_consent = goal_words.iter().any(|w| w == "--yes");
        if !assume_consent && !confirm_context_consent() {
            eprintln!("Aborted — nothing was shared; the provider was never contacted.");
            return std::process::ExitCode::SUCCESS;
        }
    }

    let explicit_token = token.clone();
    let cmd_token = if token.is_empty() {
        match read_token(&state_path) {
            Some(t) => t,
            None => {
                let hint = if cfg!(windows) {
                    "start FRIDAY from the Start menu"
                } else {
                    "try: friday doctor"
                };
                let said = format!(
                    "no token found; FRIDAY isn't running (no {}): {hint}",
                    state_path.display()
                );
                if json && sub == "goal" {
                    return json_unreachable(&said);
                }
                eprintln!("{said}");
                return std::process::ExitCode::FAILURE;
            }
        }
    } else {
        token
    };

    if sub == "context" {
        let region = match region.as_deref().map(parse_region) {
            None => None,
            Some(Some(r)) => Some(r),
            Some(None) => {
                eprintln!(
                    "friday-ctl: --region takes slurp's \"X,Y WxH\" (e.g. \"100,200 640x480\")"
                );
                return std::process::ExitCode::FAILURE;
            }
        };
        // The conversation `goal` asks keep: a screen ask joins it, so
        // "how do I fix it?" next knows what was on screen.
        let conversation = conversation_id(
            &state_path.with_file_name("conversation"),
            new_conversation,
            false,
            now_ms(),
        );
        return run_context(
            &addr_str,
            &cmd_token,
            question.as_deref(),
            region,
            picture,
            &conversation,
            stream,
        )
        .await;
    }
    if sub == "cancel" || sub == "pause" {
        // Cancel or pause the ask named by `--id` (the id `goal` printed: running or
        // waiting its turn), else the goal the daemon reports as in flight
        // (state.json `current`); the daemon matches it by request id.
        let task_id = match request_target(&goal_words) {
            Err(e) => {
                eprintln!("friday-ctl {sub}: {e}");
                return std::process::ExitCode::from(2);
            }
            Ok(Some(id)) => id,
            Ok(None) => match read_current_goal_id(&state_path) {
                Some(id) => id,
                None => {
                    eprintln!("no goal is running");
                    return std::process::ExitCode::FAILURE;
                }
            },
        };
        return send_command(
            &addr_str,
            if sub == "pause" {
                friday_mobile::method::TASK_PAUSE
            } else {
                friday_mobile::method::TASK_CANCEL
            },
            serde_json::json!({ "token": cmd_token, "task_id": task_id }),
            Duration::from_secs(10),
            false,
        )
        .await;
    }
    let goal = goal_words.join(" ");
    let submitted_ms = now_ms();
    let (accepted, request_id) = run(
        &addr_str,
        &cmd_token,
        &sub,
        goal_words,
        confirm.as_deref(),
        &ask_opts,
        json,
    )
    .await;
    if sub == "goal" && wait && accepted == std::process::ExitCode::SUCCESS {
        // The run's own token tells a restart apart: a daemon that came up since has another.
        let ask = Ask {
            goal: &goal,
            since_ms: submitted_ms,
            request_id: request_id.as_deref(),
            run_token: explicit_token.is_empty().then_some(cmd_token.as_str()),
        };
        return wait_for_goal(&state_path, &ask, stream, json).await;
    }
    accepted
}

/// `--json`'s exit codes (specs/ask-json.md): the contract scripts rely on.
const JSON_FAILED: u8 = 1;
const JSON_NEEDS_CONFIRMATION: u8 = 3;
const JSON_TIMED_OUT: u8 = 4;
const JSON_UNREACHABLE: u8 = 5;
/// An id FRIDAY doesn't know (it restarted, or the ask is too old to be kept): whether it
/// finished is not known, and it is never sent again.
const JSON_UNKNOWN: u8 = 6;
/// How long an id may be missing from `state.json` before it counts as unknown. The writer
/// puts an admitted ask there within moments; one still absent after this has been
/// forgotten (only the last few ended asks are kept).
const ABSENT_GRACE: Duration = Duration::from_secs(10);

fn json_unreachable(error: &str) -> std::process::ExitCode {
    println!(
        "{}",
        serde_json::json!({ "outcome": "unreachable", "result": null, "error": error })
    );
    std::process::ExitCode::from(JSON_UNREACHABLE)
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// The ask `--wait` follows: found by the request id the daemon gave it, so another ask
/// with the same words is never taken for it (K11). Only a daemon that sent no id (an older
/// one) has it found by its words and the time it was sent.
struct Ask<'a> {
    goal: &'a str,
    since_ms: u64,
    request_id: Option<&'a str>,
    /// The token the ask was sent with, when it came from `state.json`: a daemon that
    /// restarted since has made another.
    run_token: Option<&'a str>,
}

/// `--wait`: follow the daemon's `state.json` until `ask` reaches a terminal phase, then
/// print its outcome. Exits non-zero unless the goal completed. `FRIDAY_CTL_WAIT_SECS`
/// bounds the wait (default 180 s). With `stream` (`--stream`), the answer so far is
/// printed as it grows, one compact `{"partial": "..."}` line each time, before the final
/// outcome. It reads `state.json` every 300 ms (100 ms streaming): the daemon has no
/// per-ask event a client without a connection could wait on.
///
/// An id `state.json` has not got is `unknown` (exit 6) and is never sent again: after a
/// restart at once, and on the same daemon once it has been missing for `ABSENT_GRACE`.
async fn wait_for_goal(
    state_path: &std::path::Path,
    ask: &Ask<'_>,
    stream: bool,
    json: bool,
) -> std::process::ExitCode {
    use std::io::Write;
    let mut shown = String::new();
    let limit = wait_secs();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(limit);
    let mut absent_since: Option<tokio::time::Instant> = None;
    while tokio::time::Instant::now() < deadline {
        let state = std::fs::read_to_string(state_path)
            .ok()
            .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok());
        if stream {
            let partial = state.as_ref().and_then(|s| match ask.request_id {
                Some(id) => partial_answer_of(s, id),
                None => partial_answer(s, ask.goal),
            });
            if let Some(partial) = partial {
                if partial != shown {
                    let line = serde_json::json!({ "partial": partial });
                    let mut out = std::io::stdout().lock();
                    let _ = writeln!(out, "{line}");
                    let _ = out.flush();
                    shown = partial;
                }
            }
        }
        if let Some(state) = &state {
            match ask.request_id {
                None => {
                    if let Some(done) = finished_goal(state, ask.goal, ask.since_ms) {
                        return print_done(&done, None, json);
                    }
                }
                Some(id) => match find_request(state, id) {
                    Found::Done(done) => return print_done(&done, Some(id), json),
                    Found::Waiting | Found::Running => absent_since = None,
                    Found::Absent => {
                        let restarted = ask.run_token.is_some_and(|mine| {
                            state["token"]
                                .as_str()
                                .is_some_and(|now| !now.is_empty() && now != mine)
                        });
                        let since = *absent_since.get_or_insert_with(tokio::time::Instant::now);
                        if restarted || since.elapsed() >= ABSENT_GRACE {
                            return print_unknown(id, restarted, json);
                        }
                    }
                },
            }
        }
        let poll = if stream { 100 } else { 300 };
        tokio::time::sleep(Duration::from_millis(poll)).await;
    }
    let said = format!("timed out after {limit}s waiting for the goal to finish");
    if json {
        let mut out = serde_json::json!({ "outcome": "timed_out", "result": null, "error": said });
        if let Some(id) = ask.request_id {
            out["request_id"] = serde_json::json!(id);
        }
        println!("{out}");
        return std::process::ExitCode::from(JSON_TIMED_OUT);
    }
    eprintln!("{said}");
    std::process::ExitCode::FAILURE
}

/// Print how an ask ended, as `--wait` and `result` show it, and the exit code to match.
fn print_done(
    done: &serde_json::Value,
    request_id: Option<&str>,
    json: bool,
) -> std::process::ExitCode {
    let mut summary = serde_json::json!({
        // The contract promises one of its words, never null.
        "outcome": done["outcome"].as_str().unwrap_or("failed"),
        "result": done["result"],
        "error": done["error"],
    });
    if let Some(id) = request_id {
        summary["request_id"] = serde_json::json!(id);
    }
    if let Some(nc) = done.get("needs_confirmation").filter(|v| !v.is_null()) {
        summary["needs_confirmation"] = nc.clone();
    }
    if let Some(sb) = done.get("served_by").filter(|v| !v.is_null()) {
        summary["served_by"] = sb.clone();
    }
    if let Some(u) = done.get("used").filter(|v| !v.is_null()) {
        summary["used"] = u.clone();
    }
    if let Some(s) = done.get("sent").filter(|v| !v.is_null()) {
        summary["sent"] = s.clone();
    }
    if let Some(m) = done.get("masked").filter(|v| !v.is_null()) {
        summary["masked"] = m.clone();
    }
    if let Some(ev) = done.get("evidence").filter(|v| !v.is_null()) {
        summary["evidence"] = ev.clone();
    }
    if let Some(ef) = done.get("effect").filter(|v| !v.is_null()) {
        summary["effect"] = ef.clone();
    }
    if let Some(c) = done.get("cancel").filter(|v| !v.is_null()) {
        summary["cancel"] = c.clone();
    }
    if done["local"] == true {
        summary["local"] = serde_json::json!(true);
    }
    // --json: one line, so a script reads the last line.
    let shown = if json {
        summary.to_string()
    } else {
        serde_json::to_string_pretty(&summary).unwrap_or_default()
    };
    println!("{shown}");
    if done["outcome"] == "completed" {
        std::process::ExitCode::SUCCESS
    } else if done
        .get("needs_confirmation")
        .is_some_and(|nc| !nc.is_null())
    {
        std::process::ExitCode::from(JSON_NEEDS_CONFIRMATION)
    } else {
        std::process::ExitCode::from(JSON_FAILED)
    }
}

/// An id FRIDAY has no record of: say so in plain words (exit 6). Nothing is sent again.
fn print_unknown(id: &str, restarted: bool, json: bool) -> std::process::ExitCode {
    let said = if restarted {
        "FRIDAY restarted; I don't know whether it finished."
    } else {
        "FRIDAY no longer has a record of that ask; I don't know whether it finished."
    };
    let summary = serde_json::json!({ "outcome": "unknown", "result": null, "error": said, "request_id": id });
    if json {
        println!("{summary}");
    } else {
        println!(
            "{}",
            serde_json::to_string_pretty(&summary).unwrap_or_default()
        );
    }
    std::process::ExitCode::from(JSON_UNKNOWN)
}

/// Where an ask stands in a `state.json` document, by its request id.
#[derive(Debug, PartialEq)]
enum Found {
    /// Waiting its turn (`queue`).
    Waiting,
    /// Running now (`current`, still active).
    Running,
    /// Over: its record, with the answer text.
    Done(serde_json::Value),
    /// Not in the document: not written yet, forgotten, or from before a restart.
    Absent,
}

/// Look `id` up in `current`, `queue`, `last_goal` and `recent`. `last_goal` comes before
/// `recent` (it holds the whole answer); a paused or recoverable ask stays in `current`
/// with its outcome, and is over.
fn find_request(state: &serde_json::Value, id: &str) -> Found {
    let is = |g: &serde_json::Value| g["id"] == id;
    if let Some(cur) = state.get("current").filter(|c| is(c)) {
        return if cur["active"] == true || cur["outcome"].is_null() {
            Found::Running
        } else {
            Found::Done(cur.clone())
        };
    }
    if let Some(last) = state.get("last_goal").filter(|g| is(g)) {
        if last["active"] != true {
            return Found::Done(last.clone());
        }
    }
    if let Some(done) = state["recent"]
        .as_array()
        .and_then(|r| r.iter().find(|g| is(g)))
    {
        return Found::Done(done.clone());
    }
    if state["queue"].as_array().is_some_and(|q| q.iter().any(is)) {
        return Found::Waiting;
    }
    Found::Absent
}

/// `friday-ctl result <id>`: how that ask stands, read once from `state.json` and
/// printed as `--wait` prints an ended ask (`outcome` is `queued` or `running` while it
/// has not ended; exit 0 then). An id FRIDAY has no record of is `unknown` (exit 6).
fn result_of(state_path: &std::path::Path, words: &[String], json: bool) -> std::process::ExitCode {
    let Some(id) = words.first().filter(|w| !w.trim().is_empty()) else {
        eprintln!("usage: friday-ctl result <request id> [--json]   (the id `goal` printed)");
        return std::process::ExitCode::from(2);
    };
    let Some(state) = std::fs::read_to_string(state_path)
        .ok()
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
    else {
        eprintln!(
            "cannot read FRIDAY's state ({}): is it running?",
            state_path.display()
        );
        return std::process::ExitCode::from(JSON_UNREACHABLE);
    };
    match find_request(&state, id) {
        Found::Done(done) => print_done(&done, Some(id), json),
        Found::Absent => print_unknown(id, false, json),
        pending => {
            let outcome = if pending == Found::Waiting {
                "queued"
            } else {
                "running"
            };
            let summary = serde_json::json!({ "outcome": outcome, "result": null, "error": null, "request_id": id });
            println!("{summary}");
            std::process::ExitCode::SUCCESS
        }
    }
}

/// `friday-ctl agent-hook claude`: Claude Code's PermissionRequest hook.
/// Reads the request on stdin; prints FRIDAY's approval, or nothing to leave
/// the prompt to the person. Never fails the hook: any problem means "ask".
/// While `agent-control` is off (the default; also a hook an earlier version
/// left in the person's settings) it has no opinion at once: nothing is
/// decided, logged or notified, and no other process is contacted.
fn agent_hook(args: &[String]) -> std::process::ExitCode {
    use std::io::Read;
    let agent = args.first().map(String::as_str).unwrap_or("");
    if !["claude", "claude-pre", "agy"].contains(&agent) {
        eprintln!(
            "usage: friday-ctl agent-hook claude|claude-pre|agy   (the agent runs this; it reads stdin)"
        );
        return std::process::ExitCode::from(2u8);
    }
    if !friday_mobile::agent_hooks::enabled() {
        // No opinion, without reading stdin: a leftover hook never waits on the agent.
        if agent == "agy" {
            println!("{}", serde_json::json!({"decision": "ask"}));
        }
        return std::process::ExitCode::SUCCESS;
    }
    let mut input = String::new();
    let off = std::io::stdin().read_to_string(&mut input).is_err();
    let request = serde_json::from_str::<serde_json::Value>(&input).ok();
    let log_dir = friday_mobile::agent_runs::runs_dir();
    match (agent, request) {
        ("claude", Some(r)) if !off => {
            if let Some(answer) = friday_mobile::agent_hooks::claude_permission(&r, &log_dir) {
                println!("{answer}");
            }
        }
        ("claude-pre", Some(r)) if !off => {
            if let Some(answer) = friday_mobile::agent_hooks::claude_pre_tool(&r, &log_dir) {
                println!("{answer}");
            }
        }
        ("agy", Some(r)) if !off => {
            println!("{}", friday_mobile::agent_hooks::agy_pre_tool(&r, &log_dir));
        }
        // agy wants an answer every time: when FRIDAY can't decide, agy asks
        // the person as it would without FRIDAY.
        ("agy", _) => println!("{}", serde_json::json!({"decision": "ask"})),
        _ => {}
    }
    std::process::ExitCode::SUCCESS
}

/// `friday-ctl agent-check <command>`: what FRIDAY would do if a coding agent
/// asked to run this command in the current folder. Nothing is run.
fn agent_check(args: &[String]) -> std::process::ExitCode {
    use friday_mobile::agent_policy::{decide, firewall, Decision, Kind, Step};
    let cmd = args.join(" ");
    if cmd.trim().is_empty() {
        eprintln!("usage: friday agents test \"<command>\"   (nothing is run)");
        return std::process::ExitCode::from(2u8);
    }
    let folder = std::env::current_dir().unwrap_or_default();
    let step = Step {
        kind: Kind::Execute,
        command: Some(cmd),
        paths: Vec::new(),
    };
    match decide(&step, &folder) {
        Decision::Allow => println!("FRIDAY would approve this in {}.", folder.display()),
        Decision::Ask(why) => println!("FRIDAY would leave this to you: it {why}."),
        Decision::Deny(why) => println!("FRIDAY refuses this, whoever approves: {why}."),
    }
    if !friday_mobile::features::on("agent-firewall") {
        println!("The agent firewall is off (friday feature agent-firewall on): an agent running on its own isn't stopped.");
    } else if let Some(Decision::Ask(_)) = firewall(&step) {
        println!("The agent firewall holds it even when the agent runs on its own (friday feature agent-firewall).");
    } else if let Some(Decision::Ask(_)) = friday_mobile::agent_policy::firewall_with(&step, true) {
        println!("The strict agent firewall would hold it (it is off: friday feature agent-firewall-strict on).");
    }
    std::process::ExitCode::SUCCESS
}

/// `friday-ctl agent-allow [--always [--prefix]] [--list] [--remove <n>]`: lets
/// the step the agent firewall held last go through, once or for good.
fn agent_allow(args: &[String]) -> std::process::ExitCode {
    use friday_mobile::agent_allow as allow;
    let dir = friday_mobile::agent_runs::runs_dir();
    let config = friday_mobile::features::config_dir();
    let has = |f: &str| args.iter().any(|a| a == f);
    let result = if has("--list") {
        let folder = std::env::current_dir().unwrap_or_default();
        Ok(allow::list(&config, &folder))
    } else if let Some(i) = args.iter().position(|a| a == "--remove") {
        match args.get(i + 1).and_then(|n| n.parse::<usize>().ok()) {
            Some(n) => allow::remove(&config, n),
            None => Err("usage: friday agents allow --remove <n>   (n is from --list)".into()),
        }
    } else if has("--always") {
        allow::allow_always(&dir, &config, has("--prefix"))
    } else if args.is_empty() {
        allow::allow_once(&dir, chrono::Utc::now().timestamp())
    } else {
        Err("usage: friday agents allow [--always [--prefix]] | --list | --remove <n>".into())
    };
    match result {
        Ok(text) => {
            println!("{text}");
            std::process::ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("{e}");
            std::process::ExitCode::FAILURE
        }
    }
}

/// `friday-ctl agent-held [--json]`: the last 20 steps the agent firewall held
/// (secrets masked), newest first. Only the newest can be let through.
fn agent_held(args: &[String]) -> std::process::ExitCode {
    let held = friday_mobile::agent_allow::held_json(&friday_mobile::agent_runs::runs_dir(), 20);
    if args.iter().any(|a| a == "--json") {
        println!("{held}");
        return std::process::ExitCode::SUCCESS;
    }
    let steps = held.as_array().cloned().unwrap_or_default();
    if steps.is_empty() {
        println!("Nothing has been held lately.");
    }
    for s in &steps {
        let text = |k: &str| s[k].as_str().unwrap_or("").to_string();
        println!(
            "{}  {}: {} ({})",
            s["ts"],
            text("agent"),
            text("command"),
            text("why")
        );
    }
    std::process::ExitCode::SUCCESS
}

/// `friday-ctl agent-hooks on|off|remove|status|doctor`: `agent-control`, the one
/// opt-in switch for FRIDAY in the person's own agent sessions. `on` writes
/// FRIDAY's hooks into Claude Code's and agy's settings and lets the daemon
/// follow opencode's service; `off` removes only FRIDAY's own lines again
/// (`remove` does that and leaves the switch alone). `on` says exactly what
/// it will write, and where, before it writes anything, and needs a yes
/// (`--yes`, or "y" on stdin).
/// Where the agent-control switch is on this computer.
fn agent_control_switch() -> &'static str {
    if cfg!(windows) {
        "Settings, Agents, Agent control"
    } else {
        "friday feature agent-control on"
    }
}

fn agent_hooks(args: &[String]) -> std::process::ExitCode {
    use friday_mobile::agent_hooks::*;
    let (Some(claude), Some(agy)) = (claude_settings(), agy_hooks()) else {
        eprintln!("no home folder");
        return std::process::ExitCode::FAILURE;
    };
    let result: Result<(), String> = match args.first().map(String::as_str).unwrap_or("status") {
        "status" => {
            let line = |name: &str, on: bool| {
                if on {
                    println!("{name}: FRIDAY answers routine approvals in your own sessions; risky ones stay with you.");
                } else {
                    println!("{name}: FRIDAY isn't answering approvals in your own sessions.");
                }
            };
            println!(
                "agent control: {}",
                if enabled() { "on" } else { "off (opt-in)" }
            );
            line("Claude Code", enabled() && installed_claude(&claude));
            line("agy", enabled() && installed_agy(&agy));
            line("opencode", enabled());
            println!("Off until you turn it on: {} (and off to remove FRIDAY's lines again)", agent_control_switch());
            Ok(())
        }
        // The lines `friday doctor` shows, each "ok ..." or "warn ...".
        "doctor" => {
            println!(
                "ok agent control: {}",
                if enabled() { "on" } else { "off (opt-in)" }
            );
            if !enabled() {
                for (name, there) in [
                    ("Claude Code", installed_claude(&claude)),
                    ("agy", installed_agy(&agy)),
                ] {
                    if there {
                        println!(
                            "warn old FRIDAY agent hook found in {name}; inert while agent-control is off; remove with `{}`",
                            if cfg!(windows) { "friday-ctl agent-hooks remove" } else { "friday agents hooks remove" }
                        );
                    }
                }
            }
            Ok(())
        }
        "on" => std::env::current_exe().map_err(|e| e.to_string()).and_then(|ctl| {
            if dev_build(&ctl) && !args.iter().any(|a| a == "--allow-dev-build") {
                return Err(format!(
                    "{} is a development build (inside a cargo target folder), and the hook would point at it. Install FRIDAY first (the friday-git package or the MSI) and run this again, or add --allow-dev-build.",
                    ctl.display()
                ));
            }
            println!("Agent control writes this, and nothing else:");
            println!("  - {}: a PermissionRequest and a PreToolUse hook that run `{} agent-hook ...` (Claude Code)", claude.display(), ctl.display());
            println!("  - {}: a PreToolUse hook named \"friday\" that runs `{} agent-hook agy` (agy)", agy.display(), ctl.display());
            println!("  - opencode: nothing is written; FRIDAY follows its background service (the address and password come from its service.json, read only).");
            println!("Everything else in those files stays as it is. Turning it off ({}) removes only FRIDAY's own lines again.", agent_control_switch());
            if !args.iter().any(|a| a == "--yes") {
                use std::io::{IsTerminal, Write};
                print!("Turn agent control on? [y/N] ");
                let _ = std::io::stdout().flush();
                let mut answer = String::new();
                let read = std::io::stdin().read_line(&mut answer).unwrap_or(0);
                if read == 0 && !std::io::stdin().is_terminal() {
                    // Nobody to ask (a closed stdin): not a "no", so don't pretend it was one.
                    println!();
                    return Err("needs your yes: run it in a terminal, or use Settings > Agents".into());
                }
                if !matches!(answer.trim().to_lowercase().as_str(), "y" | "yes") {
                    println!("Nothing was written.");
                    return Ok(());
                }
            }
            install_claude(&claude, &ctl).map_err(|e| format!("{}: {e}", claude.display()))?;
            if let Err(e) = install_agy(&agy, &ctl) {
                // Nothing half-installed: take the Claude lines back out, leave the switch off.
                let undone = match uninstall_claude(&claude) {
                    Ok(_) => "FRIDAY's lines in the Claude Code settings were taken out again".to_string(),
                    Err(u) => format!("couldn't take FRIDAY's lines out of {} again ({u}): remove them with `friday agents hooks remove` after fixing the file", claude.display()),
                };
                return Err(format!("{}: {e}\nagent control stays off; {undone}.", agy.display()));
            }
            set_control(true).map_err(|e| e.to_string())?;
            println!("agent-control: on. FRIDAY now answers routine approvals in your own Claude Code, agy and opencode sessions (new sessions pick it up).");
            Ok(())
        }),
        "off" | "remove" => {
            let off = args[0] == "off";
            println!("This removes only FRIDAY's own hook lines, and nothing else:");
            println!("  - {} (Claude Code)", claude.display());
            println!("  - {} (agy)", agy.display());
            if off {
                println!("and stops FRIDAY following opencode's service.");
                // First, so FRIDAY goes quiet at once, whatever state the files are in.
                if let Err(e) = set_control(false) {
                    eprintln!("couldn't turn agent control off: {e}");
                    return std::process::ExitCode::FAILURE;
                }
                println!("agent-control: off. FRIDAY no longer answers approvals in your own agent sessions.");
            }
            // Each file on its own: one that can't be read or written must not stop the other.
            let mut problems = Vec::new();
            if let Err(e) = uninstall_claude(&claude) {
                problems.push(format!("{}: {e}", claude.display()));
            }
            if let Err(e) = uninstall_agy(&agy) {
                problems.push(format!("{}: {e}", agy.display()));
            }
            if problems.is_empty() {
                println!("FRIDAY's agent hooks are removed.");
                Ok(())
            } else {
                Err(format!(
                    "couldn't remove FRIDAY's lines from:\n  {}\n{}the hook there is inert; remove it with `friday agents hooks remove` after fixing the file",
                    problems.join("\n  "),
                    if off { "agent control is off; " } else { "" }
                ))
            }
        }
        _ => Err("usage: friday-ctl agent-hooks on [--yes] [--allow-dev-build]|off|remove|status|doctor".into()),
    };
    match result {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            std::process::ExitCode::FAILURE
        }
    }
}

/// The state document's `last_goal` when it is `goal`, finished, and
/// completed no earlier than `since_ms` (so an older run of the same goal
/// text is not mistaken for this one).
fn finished_goal(
    state: &serde_json::Value,
    goal: &str,
    since_ms: u64,
) -> Option<serde_json::Value> {
    let last = state.get("last_goal")?;
    let (masked_goal, _) = friday_goal_execution::mask_secrets(goal);
    let finished = (last["goal"] == goal || last["goal"] == masked_goal)
        && last["active"] != true
        && last["completed_ms"]
            .as_u64()
            .is_some_and(|ms| ms >= since_ms);
    finished.then(|| last.clone())
}

/// The answer so far of `goal` while it is in flight (state.json's
/// `current.partial`).
fn partial_answer(state: &serde_json::Value, goal: &str) -> Option<String> {
    let cur = state.get("current")?;
    let (masked_goal, _) = friday_goal_execution::mask_secrets(goal);
    if (cur["goal"] != goal && cur["goal"] != masked_goal) || cur["active"] != true {
        return None;
    }
    cur["partial"]
        .as_str()
        .filter(|p| !p.trim().is_empty())
        .map(str::to_string)
}

/// The answer so far of the ask with request id `id` while it is in flight.
fn partial_answer_of(state: &serde_json::Value, id: &str) -> Option<String> {
    let cur = state.get("current")?;
    if cur["id"] != id || cur["active"] != true {
        return None;
    }
    cur["partial"]
        .as_str()
        .filter(|p| !p.trim().is_empty())
        .map(str::to_string)
}

/// The ask `cancel` / `pause` names with `--id <request>`, read from the words after the
/// subcommand (so a global flag before it changes nothing). No `--id` is `None` (the goal
/// in flight); an `--id` without a usable id is an error, never the goal in flight.
fn request_target(words: &[String]) -> Result<Option<String>, String> {
    let Some(at) = words.iter().position(|w| w == "--id") else {
        return Ok(None);
    };
    match words.get(at + 1).map(|id| id.trim()) {
        Some(id) if !id.is_empty() && !id.starts_with("--") => Ok(Some(id.to_string())),
        _ => Err("--id needs the request id that `goal` printed".to_string()),
    }
}

/// The id of the goal the daemon reports as in flight, if any.
fn read_current_goal_id(path: &std::path::Path) -> Option<String> {
    let text = std::fs::read_to_string(path).ok()?;
    let st: ShellState = serde_json::from_str(&text).ok()?;
    st.current.map(|g| g.id).filter(|id| !id.is_empty())
}

/// The ingress address the daemon published in state.json, if any.
fn read_listen(path: &std::path::Path) -> Option<String> {
    let text = std::fs::read_to_string(path).ok()?;
    let st: ShellState = serde_json::from_str(&text).ok()?;
    (!st.listen.is_empty()).then_some(st.listen)
}

/// How long a conversation stays open between asks.
const CONVERSATION_IDLE_MS: u64 = 15 * 60 * 1000;

/// The conversation this ask belongs to: the one in `path` ("<id> <last ask
/// ms>") while it was used in the last 15 minutes, else a new one (always a
/// new one with `--new-conversation`). Shared by every client that asks
/// through friday-ctl: the CLI, FRIDAY Shell and the Windows tray.
///
/// `answering`: the ask is a yes to a card (`--confirm-id`). A card is good for 30
/// minutes, longer than a conversation stays open, and a yes only counts in the
/// conversation that asked, so it keeps the one in `path` however long it sat.
fn conversation_id(path: &std::path::Path, fresh: bool, answering: bool, now: u64) -> String {
    let kept = std::fs::read_to_string(path).ok().and_then(|text| {
        let (id, at) = text.trim().split_once(' ')?;
        let at: u64 = at.parse().ok()?;
        (!fresh && (answering || now.saturating_sub(at) < CONVERSATION_IDLE_MS) && !id.is_empty())
            .then(|| id.to_string())
    });
    let id = kept.unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
    let _ = std::fs::write(path, format!("{id} {now}"));
    id
}

fn read_token(path: &std::path::Path) -> Option<String> {
    let text = std::fs::read_to_string(path).ok()?;
    let st: ShellState = serde_json::from_str(&text).ok()?;
    if st.token.is_empty() {
        return None;
    }
    Some(st.token)
}

async fn run(
    addr: &str,
    token: &str,
    sub: &str,
    args: Vec<String>,
    confirm: Option<&str>,
    ask_opts: &serde_json::Map<String, serde_json::Value>,
    json: bool,
) -> (std::process::ExitCode, Option<String>) {
    use std::process::ExitCode;
    // Build the command. Only `goal`, `system-info`, and `context` are wired
    // for now — the "one controlled command" surface.
    let (method, params) = match sub {
        "goal" => {
            let goal = args.join(" ");
            if goal.trim().is_empty() {
                eprintln!("friday-ctl goal <text>: goal text required");
                return (ExitCode::from(if json { 2 } else { 1 }), None);
            }
            let mut p = serde_json::json!({ "goal": goal, "token": token });
            if let Ok(cwd) = std::env::current_dir() {
                p["cwd"] = serde_json::json!(cwd.to_string_lossy());
            }
            if let Some(c) = confirm {
                p["confirm"] = serde_json::json!(c);
            }
            for (k, v) in ask_opts {
                p[k] = v.clone();
            }
            (friday_mobile::method::PLANNER_GOAL.to_string(), p)
        }
        "system-info" => (
            friday_mobile::method::SYSTEM_INFO.to_string(),
            serde_json::json!({ "token": token }),
        ),
        other => {
            eprintln!("unknown subcommand: {other}");
            return (ExitCode::FAILURE, None);
        }
    };
    // The id the daemon gave the ask: the answer is found by it, not by the words.
    let id_of = |result: &serde_json::Value| {
        result["request_id"]
            .as_str()
            .filter(|id| !id.trim().is_empty())
            .map(str::to_string)
    };
    if !json {
        return match exchange(addr, &method, params, Duration::from_secs(10), false).await {
            Ok((ok, result)) => {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&result).unwrap_or_default()
                );
                let code = if ok {
                    ExitCode::SUCCESS
                } else {
                    ExitCode::FAILURE
                };
                (code, id_of(&result))
            }
            Err(e) => {
                eprintln!("{e}");
                (ExitCode::FAILURE, None)
            }
        };
    }
    // --json: the taking-it reply stays off stdout; one object comes at the end.
    match exchange(addr, &method, params, Duration::from_secs(10), false).await {
        Ok((true, result)) => (ExitCode::SUCCESS, id_of(&result)),
        Ok((false, result)) => {
            let error = match result.get("error").unwrap_or(&result) {
                serde_json::Value::String(s) => s.clone(),
                other => other.to_string(),
            };
            println!(
                "{}",
                serde_json::json!({ "outcome": "rejected", "result": null, "error": error })
            );
            (ExitCode::from(JSON_FAILED), None)
        }
        Err(e) => (json_unreachable(&e), None),
    }
}

/// R5-2-5-3: send the Screen `context.read`. `main` has already presented
/// disclosure and collected explicit consent; this only runs after the user
/// answered `y`, so it sends with a per-use `consent: true`.
/// The model answers the screenshot before the result comes back, so this
/// waits as long as `goal --wait` does (`FRIDAY_CTL_WAIT_SECS`, default 180 s),
/// not a plain command's 10 s; `stream` prints the answer as it arrives.
async fn run_context(
    addr: &str,
    token: &str,
    question: Option<&str>,
    region: Option<serde_json::Value>,
    picture: bool,
    conversation: &str,
    stream: bool,
) -> std::process::ExitCode {
    let mut params =
        serde_json::json!({ "token": token, "consent": true, "conversation": conversation });
    if let Some(q) = question {
        params["question"] = serde_json::Value::String(q.to_string());
    }
    if let Some(r) = region {
        params["region"] = r;
    }
    if picture {
        params["picture"] = serde_json::Value::Bool(true);
    }
    let wait = Duration::from_secs(wait_secs());
    send_command(
        addr,
        friday_mobile::method::CONTEXT_READ,
        params,
        wait,
        stream,
    )
    .await
}

/// `--region`: slurp's "X,Y WxH" as the daemon's `{x, y, w, h}`.
fn parse_region(s: &str) -> Option<serde_json::Value> {
    let (pos, size) = s.trim().split_once(' ')?;
    let (x, y) = pos.split_once(',')?;
    let (w, h) = size.trim().split_once('x')?;
    let n = |v: &str| v.trim().parse::<i64>().ok();
    let (x, y, w, h) = (n(x)?, n(y)?, n(w)?, n(h)?);
    (w > 0 && h > 0).then(|| serde_json::json!({ "x": x, "y": y, "w": w, "h": h }))
}

/// How long to wait for an answer: `FRIDAY_CTL_WAIT_SECS`, default 180 s.
fn wait_secs() -> u64 {
    std::env::var("FRIDAY_CTL_WAIT_SECS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(180)
}

/// The partial answer a `context.progress` event carries for command `id`.
fn context_progress(msg: &ServerMessage, id: &str) -> Option<String> {
    progress_field(msg, id, "partial")
}

/// What a `context.progress` event says left for the model, for command `id`.
fn context_receipt(msg: &ServerMessage, id: &str) -> Option<String> {
    progress_field(msg, id, "receipt")
}

/// The line printed for a receipt: `{"receipt": ...}`, with the place of the
/// control a point ask is about (`"anchor"`) after it when the daemon gave one.
/// The receipt stays first: `friday` finds the line by its start.
fn receipt_line(msg: &ServerMessage, receipt: &str) -> String {
    let receipt = serde_json::Value::String(receipt.to_string());
    match msg {
        ServerMessage::Event { payload, .. } if payload["anchor"].is_object() => {
            format!(r#"{{"receipt":{receipt},"anchor":{}}}"#, payload["anchor"])
        }
        _ => format!(r#"{{"receipt":{receipt}}}"#),
    }
}

fn progress_field(msg: &ServerMessage, id: &str, field: &str) -> Option<String> {
    match msg {
        ServerMessage::Event { topic, payload }
            if topic == "context.progress" && payload["id"] == id =>
        {
            payload[field].as_str().map(str::to_string)
        }
        _ => None,
    }
}

/// Connect to the daemon, send one command, and await the matching
/// `CommandResult` for up to `wait`. Other messages are skipped, except that
/// with `stream` this command's `context.progress` answers are printed as
/// `{"partial": ...}` lines as they arrive.
async fn send_command(
    addr: &str,
    method: &str,
    params: serde_json::Value,
    wait: Duration,
    stream: bool,
) -> std::process::ExitCode {
    match exchange(addr, method, params, wait, stream).await {
        Ok((ok, result)) => {
            println!(
                "{}",
                serde_json::to_string_pretty(&result).unwrap_or_default()
            );
            if ok {
                std::process::ExitCode::SUCCESS
            } else {
                std::process::ExitCode::FAILURE
            }
        }
        Err(e) => {
            eprintln!("{e}");
            std::process::ExitCode::FAILURE
        }
    }
}

/// Why the daemon can't be reached: with the panic switch on that is the answer, not the raw error.
fn connect_failure(ws_url: &str, error: &str, state_path: &std::path::Path) -> String {
    let state_dir = state_path.parent().unwrap_or(std::path::Path::new("."));
    if friday_mobile::hard_switches::panic_on(state_dir) {
        friday_mobile::hard_switches::stopped_by_panic_text().to_string()
    } else {
        format!("cannot reach daemon at {ws_url}: {error}")
    }
}

/// Sends one command and returns the daemon's answer (whether it took it, and
/// its result), or why it couldn't be reached.
async fn exchange(
    addr: &str,
    method: &str,
    params: serde_json::Value,
    wait: Duration,
    stream: bool,
) -> Result<(bool, serde_json::Value), String> {
    use std::io::Write;
    let ws_url = format!("ws://{addr}");
    let (mut ws, _) = tokio_tungstenite::connect_async(&ws_url)
        .await
        .map_err(|e| connect_failure(&ws_url, &e.to_string(), &resolved_state_path()))?;

    let id = uuid::Uuid::new_v4().to_string();
    let want_id = id.clone();

    // In open mode the server accepts a command directly; send ours and read
    // the matching CommandResult. Any welcome/events are consumed first.
    let client_msg = ClientMessage::Command {
        id: id.clone(),
        method: method.to_string(),
        params,
    };
    ws.send(Message::Text(serde_json::to_string(&client_msg).unwrap()))
        .await
        .map_err(|e| format!("couldn't send the command to the daemon: {e}"))?;

    // Loop until we see our CommandResult (skipping welcome/events).
    let deadline = tokio::time::Instant::now() + wait;
    loop {
        if tokio::time::Instant::now() > deadline {
            return Err("timed out waiting for command result".into());
        }
        let msg = match tokio::time::timeout(Duration::from_secs(5), ws.next()).await {
            Ok(Some(Ok(m))) => m,
            Ok(Some(Err(e))) => return Err(format!("ws error: {e}")),
            Ok(None) => {
                return Err(
                    "the daemon closed the connection before it answered (is it restarting?)"
                        .into(),
                )
            }
            // Nothing for a while: keep waiting until the deadline.
            Err(_) => continue,
        };
        if let Message::Text(t) = msg {
            let decoded = decode_server(&t);
            if let (true, Ok(m)) = (stream, &decoded) {
                let line = context_progress(m, &want_id)
                    .map(|partial| serde_json::json!({ "partial": partial }).to_string())
                    .or_else(|| {
                        context_receipt(m, &want_id).map(|receipt| receipt_line(m, &receipt))
                    });
                if let Some(line) = line {
                    let mut out = std::io::stdout().lock();
                    let _ = writeln!(out, "{line}");
                    let _ = out.flush();
                    continue;
                }
            }
            if let Ok(ServerMessage::CommandResult { id, ok, result }) = decoded {
                if id == want_id {
                    return Ok((ok, result));
                }
            }
        }
    }
}

/// `memory import <file> [--apply]`: what another assistant's notes would add
/// to memory.md, and with --apply, adds it.
/// `friday-ctl memory tidy [apply]`: when the memory file holds more than an
/// ask carries, the person's AI provider proposes a shorter list (the facts
/// go as quoted text: no action can come of it); the proposal is shown and
/// kept, and `apply` puts exactly it in place, the old file kept beside it.
fn memory_tidy(args: &[String]) -> Result<(), String> {
    use friday_mobile::{about, memory_refusals};
    if !friday_mobile::features::on("memory-file") || !friday_mobile::features::on("memory-tidy") {
        let _ = memory_refusals::record(
            memory_refusals::RefusalKind::Fact,
            memory_refusals::RefusalReason::SwitchedOff,
            Some("memory tidy is switched off"),
            None,
        );
        return Err("tidying memory is turned off (friday feature memory-tidy on)".into());
    }
    let dest = about::path();
    let text = about::read(&dest).map_err(|e| format!("{}: {e}", dest.display()))?;
    let have = about::facts(&text);
    let proposal = about::tidy_path();
    if args.first().map(String::as_str) == Some("apply") {
        let tidy = std::fs::read_to_string(&proposal).map_err(|_| {
            "there's no proposal to apply: run friday memory tidy first".to_string()
        })?;
        let new = about::facts(&tidy);
        if new.is_empty() {
            return Err("the proposal has no facts in it; nothing was changed".into());
        }
        let keep = dest.with_file_name("memory.before-tidy.md");
        std::fs::copy(&dest, &keep).map_err(|e| format!("{}: {e}", keep.display()))?;
        let tmp = dest.with_extension("md.tmp");
        std::fs::write(&tmp, about::with_facts(&text, &new))
            .and_then(|()| std::fs::rename(&tmp, &dest))
            .map_err(|e| format!("{}: {e}", dest.display()))?;
        let _ = about::note_tidied(&have, &new);
        let _ = std::fs::remove_file(&proposal);
        println!(
            "Memory now holds {} facts (was {}). The old file is {}.",
            new.len(),
            have.len(),
            keep.display()
        );
        return Ok(());
    }
    if !about::too_long(&have) {
        println!(
            "Everything fits: {} facts, all carried by every ask. Nothing to tidy.",
            have.len()
        );
        return Ok(());
    }
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    let out = std::process::Command::new(me)
        .args([
            "goal",
            "--wait",
            "--new-conversation",
            &about::tidy_prompt(&have),
        ])
        .stderr(std::process::Stdio::null())
        .output()
        .map_err(|e| e.to_string())?;
    let text_out = String::from_utf8_lossy(&out.stdout);
    let last = serde_json::Deserializer::from_str(&text_out)
        .into_iter::<serde_json::Value>()
        .filter_map(Result::ok)
        .filter(|v| v.get("outcome").is_some())
        .last()
        .unwrap_or_default();
    let answer = match (last["outcome"].as_str(), last["result"].as_str()) {
        (Some("completed"), Some(a)) => a.to_string(),
        _ => {
            return Err(last["error"]
                .as_str()
                .unwrap_or("FRIDAY didn't answer (is it running?)")
                .to_string())
        }
    };
    let new = about::facts(&answer);
    if new.is_empty() {
        return Err("the model didn't give a list; nothing was proposed".into());
    }
    let body = new
        .iter()
        .map(|f| format!("- {f}"))
        .collect::<Vec<_>>()
        .join("\n")
        + "\n";
    std::fs::write(&proposal, &body).map_err(|e| format!("{}: {e}", proposal.display()))?;
    println!(
        "Proposed: {} facts instead of {} (check nothing was lost):\n{body}",
        new.len(),
        have.len()
    );
    if about::too_long(&new) {
        println!("It's still more than an ask carries; trim it after.");
    }
    println!("Nothing changed yet. friday memory tidy apply puts this in place.");
    Ok(())
}

fn memory_refused() -> Result<(), String> {
    use friday_mobile::memory_refusals;
    if !friday_mobile::features::on("memory-refusals") {
        println!("Memory refusal log is turned off (friday feature memory-refusals on).");
        return Ok(());
    }
    let list = memory_refusals::list_newest_first_at(&memory_refusals::default_path());
    println!("{}", memory_refusals::format_list(&list));
    Ok(())
}

fn memory_refuse(args: &[String]) -> Result<(), String> {
    use friday_mobile::memory_refusals::{self, RefusalKind, RefusalReason};
    let (Some(kind_s), Some(reason_s)) = (
        args.first().map(String::as_str),
        args.get(1).map(String::as_str),
    ) else {
        return Err(
            "usage: friday-ctl memory refuse <fact|preference|note> <reason> [snippet]".into(),
        );
    };
    let kind = RefusalKind::parse(kind_s)
        .ok_or_else(|| format!("unknown memory refusal kind: {kind_s}"))?;
    let category = RefusalReason::parse(reason_s)
        .ok_or_else(|| format!("unknown memory refusal reason: {reason_s}"))?;
    let snippet = if args.len() > 2 {
        Some(args[2..].join(" "))
    } else {
        None
    };
    memory_refusals::record(kind, category, None, snippet.as_deref())
        .map_err(|e| format!("couldn't write memory refusal: {e}"))
}

fn memory_import(args: &[String]) -> Result<(), String> {
    use friday_mobile::{about, memory_refusals};
    let file = args.iter().skip(1).find(|a| !a.starts_with("--"));
    let (Some("import"), Some(file)) = (args.first().map(String::as_str), file) else {
        return Err("usage: friday-ctl memory import <file> [--apply]".into());
    };
    if !friday_mobile::features::on("memory-file") {
        let _ = memory_refusals::record(
            memory_refusals::RefusalKind::Fact,
            memory_refusals::RefusalReason::SwitchedOff,
            Some("memory file is switched off (memory-file)"),
            None,
        );
        return Err("the memory file is turned off (friday feature memory-file on)".into());
    }
    let apply = args.iter().any(|a| a == "--apply");
    let meta = std::fs::metadata(file).map_err(|e| format!("{file}: {e}"))?;
    if meta.len() > 1_000_000 {
        return Err(format!("{file} is over 1 MB: not a notes file"));
    }
    let notes = std::fs::read_to_string(file).map_err(|e| format!("{file}: {e}"))?;
    let dest = about::path();
    let have = about::facts(&about::read(&dest).map_err(|e| format!("{}: {e}", dest.display()))?);
    let new = if apply {
        about::importable_recording(
            &notes,
            &have,
            Some(&memory_refusals::default_path()),
            chrono::Utc::now().timestamp(),
        )
    } else {
        about::importable(&notes, &have)
    };
    if new.is_empty() {
        println!("Nothing new to bring in from {file}.");
        return Ok(());
    }
    let crowded = about::too_long(&[have.clone(), new.clone()].concat());
    if !apply {
        println!("Would add {} line(s) to {}:", new.len(), dest.display());
        // Worked out as --apply will do it (a later line can replace an earlier one).
        let text = about::read(&dest).unwrap_or_default();
        let (_, done) = about::apply(&text, &new, "today");
        for (f, closed) in &done {
            if closed.is_empty() {
                println!("- {f}");
            } else {
                println!("- {f}   (replaces: {})", closed.join("; "));
            }
        }
        if crowded {
            println!("That is more than an ask carries: later lines would be left out. Trim the file after.");
        }
        println!("Nothing was added. Run again with --apply to add them.");
        return Ok(());
    }
    let n = about::remember_all(&new).map_err(|e| format!("{}: {e}", dest.display()))?;
    println!("Added {n} line(s) to {}.", dest.display());
    if crowded {
        println!("It is now more than an ask carries: later lines are left out. Trim the file.");
    }
    Ok(())
}

/// The pet named in shell.json, if the owner chose one.
fn dirs_config_pet() -> Option<String> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| std::path::Path::new(&h).join(".config")))?;
    let text = std::fs::read_to_string(base.join("friday/shell.json")).ok()?;
    let v: serde_json::Value = serde_json::from_str(&text).ok()?;
    v.get("pet")?
        .as_str()
        .map(|p| friday_mobile::pet_life::canon(p).to_string())
}

/// Write `"pet": <species>` into shell.json, keeping every other key. Nothing
/// is written when the file is not valid JSON (the CLI's own `jq` writes would
/// not touch it either) or on Windows, where the pick is Settings'.
fn set_pet_in(conf: &std::path::Path, species: &str) {
    let mut v: serde_json::Value = match std::fs::read_to_string(conf) {
        Ok(t) => match serde_json::from_str(&t) {
            Ok(v) => v,
            Err(_) => return,
        },
        Err(_) => serde_json::json!({}),
    };
    let Some(obj) = v.as_object_mut() else {
        return;
    };
    if obj.get("pet").and_then(|p| p.as_str()) == Some(species) {
        return;
    }
    obj.insert("pet".into(), species.into());
    if let Some(dir) = conf.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let tmp = conf.with_extension("json.tmp");
    let body = serde_json::to_string_pretty(&v).unwrap_or_default() + "\n";
    if std::fs::write(&tmp, body).is_ok() {
        let _ = std::fs::rename(&tmp, conf);
    }
}

fn set_config_pet(species: &str) {
    if cfg!(windows) {
        return;
    }
    let Some(base) = std::env::var_os("XDG_CONFIG_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| std::path::Path::new(&h).join(".config")))
    else {
        return;
    };
    set_pet_in(&base.join("friday/shell.json"), species);
}

fn pet(args: &[String]) -> std::process::ExitCode {
    use friday_mobile::pet_life as life;
    if !friday_mobile::features::on("pet-life") {
        println!("{{\"off\":true}}");
        return std::process::ExitCode::SUCCESS;
    }
    let state = friday_mobile::shell_state::ShellState::default_path();
    let dir = state
        .parent()
        .unwrap_or(std::path::Path::new("."))
        .to_path_buf();
    let now = chrono::Local::now().timestamp();
    let hour = chrono::Timelike::hour(&chrono::Local::now());
    let mut family = life::load_family(&dir);
    // An install that has been used for a day or more already shows a pet
    // (shell.json's pick, else Cookie): it keeps that one. Only a new install
    // gets an egg.
    let existing = {
        let age = std::fs::read_dir(&dir).ok().and_then(|d| {
            d.flatten()
                .filter_map(|e| e.metadata().ok()?.modified().ok())
                .min()
        });
        let old = age
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|e| e.as_secs() > 86_400);
        let conf = dirs_config_pet();
        conf.or(old.then(|| "cookie".to_string()))
    };
    life::start(
        &mut family,
        now,
        now as u64 ^ u64::from(std::process::id()),
        existing.as_deref(),
    );
    let speak = friday_mobile::features::on("pet-speech");
    let sub = args.first().map(String::as_str).unwrap_or("wake");
    if matches!(sub, "phone" | "phone-touch") {
        if !life::phone_allowed(&dir) {
            println!("{{\"hidden\":true}}");
            return std::process::ExitCode::SUCCESS;
        }
        let _ = life::save_family(&dir, &family);
        let speak = speak && !friday_mobile::shell_state::quiet_on();
        let look = if sub == "phone-touch" {
            life::phone_touch(&dir, now, hour, speak)
        } else {
            life::phone_look(&dir, now, hour, speak)
        };
        match look {
            Some(l) => println!("{}", serde_json::to_string(&l).unwrap_or_default()),
            None => println!("{{\"hidden\":true}}"),
        }
        return std::process::ExitCode::SUCCESS;
    }
    if sub == "switch" {
        let ok = args
            .get(1)
            .is_some_and(|s| life::switch(&mut family, s, now));
        let _ = life::save_family(&dir, &family);
        // The shell watches shell.json, so this is also how a running shell
        // notices at once, and how the Control drawer shows the pet it has.
        if ok {
            if let Some(s) = args.get(1) {
                set_config_pet(s);
            }
        }
        println!("{{\"ok\":{ok},\"active\":\"{}\"}}", family.active);
        return std::process::ExitCode::SUCCESS;
    }
    // "egg later|out|turn <species>": the three quiet choices for an egg.
    if sub == "egg" {
        let (act, sp) = (
            args.get(1).map(String::as_str).unwrap_or(""),
            args.get(2).map(String::as_str).unwrap_or(""),
        );
        let ok = match act {
            "later" => life::later(&mut family, sp),
            "out" => life::take_out(&mut family, sp, now),
            "turn" => life::turn(&mut family, sp, now, now as u64).is_some(),
            _ => false,
        };
        let _ = life::save_family(&dir, &family);
        println!("{{\"ok\":{ok}}}");
        return std::process::ExitCode::SUCCESS;
    }
    // An egg whose time is up hatches only while you are there: a plain wake
    // or a touch (the shell asks when you come back).
    let hatched = if sub == "wake" || sub == "touch" {
        life::maybe_hatch(&mut family, now, true)
    } else {
        None
    };
    if sub == "den" {
        let rows = life::den(&dir, &family, now);
        println!("{}", serde_json::to_string(&rows).unwrap_or_default());
        return std::process::ExitCode::SUCCESS;
    }
    // An egg has no life yet; it only waits.
    let egg = family
        .members
        .iter()
        .find(|m| m.species == family.active)
        .filter(|m| m.is_egg(now));
    let mut out = serde_json::json!({ "active": family.active, "hatched": hatched });
    if egg.is_none() {
        let mut l = life::load(&dir, &family.active);
        // `pet act [walk]` (switch pet-living): what the idle pet does next.
        // Saved only when a count changed (once an hour at most when quiet).
        if sub == "act" {
            let before = l.clone();
            let mv = if friday_mobile::features::opt_in_on("pet-living") {
                life::pick(
                    &mut l,
                    now,
                    hour,
                    args.get(1).map(String::as_str) == Some("walk"),
                )
            } else {
                "idle"
            };
            if l != before {
                let _ = life::save(&dir, &family.active, &l);
            }
            println!("{{\"move\":\"{mv}\"}}");
            return std::process::ExitCode::SUCCESS;
        }
        let mut r = match sub {
            "touch" => life::touch(
                &mut l,
                args.get(1).map(String::as_str).unwrap_or(""),
                now,
                hour,
            ),
            _ => life::wake(&mut l, now, hour),
        };
        // The quiet contract (`friday quiet`) mutes its bubbles too.
        if !speak || friday_mobile::shell_state::quiet_on() {
            r.line = None;
        }
        // Its own talk on a wake counts against the interruption budget; a
        // reply to a touch does not.
        if sub != "touch" {
            r.line = life::unprompted(&dir, now, r.line);
        }
        let gift = if friday_mobile::features::on("pet-eggs") {
            life::maybe_gift(&mut family, &l, now, now as u64)
        } else {
            None
        };
        let _ = life::save(&dir, &family.active, &l);
        out["life"] = serde_json::to_value(&r).unwrap_or_default();
        out["gift"] = serde_json::json!(gift);
        // A rare sibling visit, only when the shell asks on a plain wake.
        if sub == "wake" {
            out["visit"] = serde_json::json!(life::maybe_visit(&mut family, now, hour, now as u64));
        }
    }
    out["family"] = serde_json::Value::Array(
        family
            .members
            .iter()
            .map(|m| serde_json::json!({ "species": m.species, "egg": m.is_egg(now), "hatch_at": m.hatch_at }))
            .collect(),
    );
    let _ = life::save_family(&dir, &family);
    println!("{out}");
    std::process::ExitCode::SUCCESS
}

fn presence_cmd(args: &[String]) -> std::process::ExitCode {
    use std::process::ExitCode;
    if !friday_mobile::features::on("presence") {
        println!("Presence is turned off (friday feature presence on).");
        return ExitCode::SUCCESS;
    }
    let state = friday_mobile::shell_state::ShellState::default_path();
    let dir = state.parent().unwrap_or(std::path::Path::new("."));
    let now = chrono::Local::now().timestamp();
    let arg = |name: &str| {
        args.iter()
            .position(|a| a == name)
            .and_then(|i| args.get(i + 1))
            .cloned()
    };
    if args.first().map(String::as_str) == Some("set") {
        let away = arg("--away").as_deref() == Some("1");
        let mic = arg("--mic").as_deref() == Some("1");
        let app = arg("--app").unwrap_or_default();
        // What the shell sees that says "do not interrupt", comma-separated; absent: not said.
        let holds = arg("--holds").map(|h| {
            h.split(',')
                .map(str::trim)
                .filter(|x| !x.is_empty())
                .map(String::from)
                .collect::<Vec<_>>()
        });
        return match friday_mobile::presence::report_with(dir, &app, away, mic, holds, now) {
            Ok(p) => {
                // The break nudge counts the stretch from each report (when it is on).
                let breaks_on = friday_mobile::features::opt_in_on(friday_mobile::breaks::FEATURE);
                friday_mobile::breaks::observe(dir, breaks_on, &p, now);
                // The morning digest waits for the first activity, and a break nudge may be
                // due: tell the daemon.
                if (!away && friday_mobile::digest::wants_nudge(dir, now))
                    || friday_mobile::breaks::wants_nudge(
                        dir,
                        &friday_mobile::features::config_dir(),
                        breaks_on,
                        now,
                    )
                {
                    friday_mobile::reflex_run::nudge(dir);
                }
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("Could not save presence: {e}");
                ExitCode::FAILURE
            }
        };
    }
    let p = friday_mobile::presence::current(dir, now);
    if args.iter().any(|a| a == "--json") {
        println!(
            "{}",
            serde_json::to_string(&p).unwrap_or_else(|_| "null".into())
        );
    } else {
        println!("{}", friday_mobile::presence::describe(p.as_ref(), now));
    }
    ExitCode::SUCCESS
}

fn context_cmd(args: &[String]) -> std::process::ExitCode {
    let state = friday_mobile::shell_state::ShellState::default_path();
    let dir = state.parent().unwrap_or(std::path::Path::new("."));
    let now = chrono::Local::now().timestamp();
    let (code, is_err, msg) = context_cmd_in(
        dir,
        &friday_mobile::workspace::dir(),
        args,
        now,
        friday_mobile::features::on("context-card"),
    );
    if is_err {
        eprintln!("{msg}");
    } else {
        println!("{msg}");
    }
    code
}

fn context_cmd_in(
    dir: &std::path::Path,
    workspaces: &std::path::Path,
    args: &[String],
    now: i64,
    enabled: bool,
) -> (std::process::ExitCode, bool, String) {
    use std::process::ExitCode;
    if !enabled {
        return (
            ExitCode::SUCCESS,
            false,
            "The context card is turned off (friday feature context-card on).".into(),
        );
    }
    let done = |r: std::io::Result<()>, said: String| match r {
        Ok(()) => (ExitCode::SUCCESS, false, said),
        Err(e) => (ExitCode::FAILURE, true, format!("Could not save that: {e}")),
    };
    let mask = |s: &str| friday_goal_execution::mask_secrets(s.trim()).0;
    let usage = || {
        (
            ExitCode::from(2),
            true,
            "Usage: friday context [wrong <app:name|project:name|task> | not-now <key> | pin <folder|off> | pin-task <text|off>]".into(),
        )
    };
    match (args.first().map(String::as_str), args.get(1)) {
        (Some("wrong"), Some(key)) if args.len() == 2 && !key.trim().is_empty() => {
            let shown = mask(key);
            done(
                friday_mobile::context_card::mark_wrong(dir, key, now),
                format!("Noted: I will not use {shown} for 30 days."),
            )
        }
        (Some("not-now"), Some(key)) if args.len() == 2 && !key.trim().is_empty() => {
            let shown = mask(key);
            done(
                friday_mobile::context_card::snooze(dir, key, now),
                format!("Noted: I will hide {shown} for 2 hours."),
            )
        }
        (Some("pin"), Some(f)) if args.len() == 2 && f == "off" => done(
            friday_mobile::context_card::pin(dir, None),
            "Project pin removed.".into(),
        ),
        (Some("pin"), Some(f)) if args.len() == 2 && !f.trim().is_empty() => {
            let shown = mask(f);
            done(
                friday_mobile::context_card::pin(dir, Some(f)),
                format!("Project pinned to {shown} (friday context pin off)."),
            )
        }
        (Some("pin-task"), Some(t)) if args.len() == 2 && t == "off" => done(
            friday_mobile::context_card::pin_task(dir, None),
            "Task pin removed.".into(),
        ),
        (Some("pin-task"), _) if args.len() >= 2 => {
            let raw_task = args[1..].join(" ");
            if raw_task.trim().is_empty() {
                return usage();
            }
            let r = friday_mobile::context_card::pin_task(dir, Some(&raw_task));
            let shown =
                friday_mobile::context_card::pinned_task(dir).unwrap_or_else(|| mask(&raw_task));
            done(
                r,
                format!("Task pinned to {shown} (friday context pin-task off)."),
            )
        }
        (None, _) => (
            ExitCode::SUCCESS,
            false,
            friday_mobile::context_card::render(dir, workspaces, now),
        ),
        _ => usage(),
    }
}

fn project_cmd(args: &[String]) -> std::process::ExitCode {
    let state = friday_mobile::shell_state::ShellState::default_path();
    let dir = state.parent().unwrap_or(std::path::Path::new("."));
    let cwd = std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("."));
    let now = chrono::Local::now().timestamp();
    let (code, is_err, msg) = project_cmd_in(
        dir,
        &friday_mobile::workspace::dir(),
        &cwd,
        args,
        now,
        friday_mobile::features::on(friday_mobile::decisions::FEATURE),
    );
    if is_err {
        eprintln!("{msg}");
    } else {
        println!("{msg}");
    }
    code
}

fn project_cmd_in(
    dir: &std::path::Path,
    workspaces: &std::path::Path,
    cwd: &std::path::Path,
    args: &[String],
    now: i64,
    enabled: bool,
) -> (std::process::ExitCode, bool, String) {
    use std::process::ExitCode;

    if !enabled {
        return (
            ExitCode::SUCCESS,
            false,
            "Project view is turned off (friday feature decisions on).".into(),
        );
    }
    let usage = || {
        (
            ExitCode::from(2),
            true,
            "Usage: friday project view [--project <folder>]".into(),
        )
    };
    if args.first().map(String::as_str) != Some("view") {
        return usage();
    }
    let mut project_arg: Option<String> = None;
    let mut i = 1;
    while i < args.len() {
        match take_flag_value(args, &mut i, "--project") {
            Ok(Some(v)) => {
                project_arg = Some(v.to_string());
                i += 1;
            }
            Ok(None) => return usage(),
            Err(e) => return (ExitCode::from(2), true, e),
        }
    }
    let folder =
        match friday_mobile::project::resolve_arg(dir, workspaces, cwd, project_arg.as_deref()) {
            Ok(f) => f,
            Err(msg) => return (ExitCode::FAILURE, true, msg),
        };
    let pv = friday_mobile::project::view(dir, workspaces, &folder, now);
    (ExitCode::SUCCESS, false, pv.render())
}

fn decisions_cmd(args: &[String]) -> std::process::ExitCode {
    let state = friday_mobile::shell_state::ShellState::default_path();
    let dir = state.parent().unwrap_or(std::path::Path::new("."));
    let cwd = std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("."));
    let now = chrono::Local::now().timestamp();
    let session_id = active_conversation_readonly(&state.with_file_name("conversation"), now_ms());
    let (code, is_err, msg) = decisions_cmd_with(
        dir,
        &friday_mobile::workspace::dir(),
        &cwd,
        args,
        now,
        friday_mobile::features::on(friday_mobile::decisions::FEATURE),
        friday_mobile::features::on(friday_mobile::decision_cards::FEATURE),
        friday_mobile::decision_cards::is_private_mode(dir),
        &session_id,
    );
    if is_err {
        eprintln!("{msg}");
    } else if !msg.is_empty() {
        println!("{msg}");
    }
    code
}

fn active_conversation_readonly(path: &std::path::Path, now: u64) -> String {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|text| {
            let (id, at) = text.trim().split_once(' ')?;
            let at: u64 = at.parse().ok()?;
            (now.saturating_sub(at) < CONVERSATION_IDLE_MS && !id.is_empty())
                .then(|| id.to_string())
        })
        .unwrap_or_default()
}

fn take_flag_value<'a>(
    args: &'a [String],
    i: &mut usize,
    flag: &str,
) -> Result<Option<&'a str>, String> {
    let cur = &args[*i];
    if cur == flag {
        let Some(val) = args.get(*i + 1) else {
            return Err(format!("Missing value for {flag}."));
        };
        *i += 1;
        Ok(Some(val.as_str()))
    } else if let Some(val) = cur.strip_prefix(&format!("{flag}=")) {
        Ok(Some(val))
    } else {
        Ok(None)
    }
}

#[cfg(test)]
fn decisions_cmd_in(
    dir: &std::path::Path,
    workspaces: &std::path::Path,
    cwd: &std::path::Path,
    args: &[String],
    now: i64,
    enabled: bool,
) -> (std::process::ExitCode, bool, String) {
    decisions_cmd_with(dir, workspaces, cwd, args, now, enabled, true, false, "")
}

#[allow(clippy::too_many_arguments)]
fn decisions_cmd_with(
    dir: &std::path::Path,
    workspaces: &std::path::Path,
    cwd: &std::path::Path,
    args: &[String],
    now: i64,
    enabled: bool,
    cards_on: bool,
    private_mode: bool,
    session_id: &str,
) -> (std::process::ExitCode, bool, String) {
    use friday_mobile::decision_cards as dc;
    use friday_mobile::decisions as dec;
    use std::process::ExitCode;

    if !enabled {
        if args.first().map(String::as_str) == Some("suggest") {
            return (ExitCode::SUCCESS, false, String::new());
        }
        return (
            ExitCode::SUCCESS,
            false,
            "The decisions journal is turned off (friday feature decisions on).".into(),
        );
    }

    let usage = || {
        (
            ExitCode::from(2),
            true,
            "Usage: friday decisions remember \"<text>\" [--project <folder>] [--supersedes d-N] | list [--project <folder>] [--all] | revoke d-N [--project <folder>] | suggest \"<text>\" [--project <folder>] | accept <candidate-id> | dismiss <candidate-id>".into(),
        )
    };

    let resolve_pid = |project_arg: Option<&str>| -> Result<(String, String), String> {
        let folder = friday_mobile::project::resolve_arg(dir, workspaces, cwd, project_arg)?;
        let folder_str = folder.to_string_lossy().into_owned();
        let pid = dec::project_id(&folder)
            .ok_or_else(|| format!("Cannot derive a project id from '{}'.", folder.display()))?;
        let pname = friday_mobile::thoughts::project_name(&folder_str).to_string();
        Ok((pid, pname))
    };

    match args.first().map(String::as_str) {
        Some("remember") => {
            let mut project_arg: Option<String> = None;
            let mut supersedes: Option<String> = None;
            let mut ask_id: Option<String> = None;
            let mut words: Vec<String> = Vec::new();
            let mut literal = false;
            let mut i = 1;
            while i < args.len() {
                let a = &args[i];
                if !literal && a == "--" {
                    literal = true;
                    i += 1;
                    continue;
                }
                if !literal {
                    match take_flag_value(args, &mut i, "--project") {
                        Ok(Some(v)) => {
                            project_arg = Some(v.to_string());
                            i += 1;
                            continue;
                        }
                        Ok(None) => {}
                        Err(e) => return (ExitCode::from(2), true, e),
                    }
                    match take_flag_value(args, &mut i, "--supersedes") {
                        Ok(Some(v)) => {
                            supersedes = Some(v.to_string());
                            i += 1;
                            continue;
                        }
                        Ok(None) => {}
                        Err(e) => return (ExitCode::from(2), true, e),
                    }
                    match take_flag_value(args, &mut i, "--ask-id") {
                        Ok(Some(v)) => {
                            ask_id = Some(v.to_string());
                            i += 1;
                            continue;
                        }
                        Ok(None) => {}
                        Err(e) => return (ExitCode::from(2), true, e),
                    }
                    match take_flag_value(args, &mut i, "--source-ask") {
                        Ok(Some(v)) => {
                            ask_id = Some(v.to_string());
                            i += 1;
                            continue;
                        }
                        Ok(None) => {}
                        Err(e) => return (ExitCode::from(2), true, e),
                    }
                    if a.starts_with('-') {
                        return (ExitCode::from(2), true, format!("Unknown option: {a}"));
                    }
                }
                words.push(a.clone());
                i += 1;
            }

            let text = words.join(" ");
            if text.trim().is_empty() {
                return usage();
            }

            let (pid, pname) = match resolve_pid(project_arg.as_deref()) {
                Ok(pair) => pair,
                Err(msg) => return (ExitCode::FAILURE, true, msg),
            };

            match dec::remember_if_enabled(
                dir,
                &pid,
                &text,
                ask_id.as_deref(),
                supersedes.as_deref(),
                now,
                enabled,
            ) {
                Ok(res) => {
                    let mut lines = Vec::new();
                    let head = if res.created {
                        match res.decision.supersedes.as_deref() {
                            Some(old) => format!(
                                "Remembered {} for {} (supersedes {}): {}",
                                res.decision.id, pname, old, res.decision.text
                            ),
                            None => format!(
                                "Remembered {} for {}: {}",
                                res.decision.id, pname, res.decision.text
                            ),
                        }
                    } else {
                        format!(
                            "Already remembered {} for {}: {}",
                            res.decision.id, pname, res.decision.text
                        )
                    };
                    lines.push(head);
                    if !res.related.is_empty() {
                        lines.push(format!(
                            "Related active decisions in {pname} (not superseded; pass --supersedes <id> to supersede):"
                        ));
                        for d in &res.related {
                            lines.push(format!(
                                "  {}  {}  ({}, {})",
                                d.id,
                                d.text,
                                dec::format_age(d.age_secs),
                                d.provenance
                            ));
                        }
                    }
                    (ExitCode::SUCCESS, false, lines.join("\n"))
                }
                Err(dec::DecisionError::Disabled) => (
                    ExitCode::SUCCESS,
                    false,
                    "The decisions journal is turned off (friday feature decisions on).".into(),
                ),
                Err(e) => (ExitCode::FAILURE, true, format!("{e}")),
            }
        }
        Some("list") => {
            let mut project_arg: Option<String> = None;
            let mut include_all = false;
            let mut i = 1;
            while i < args.len() {
                let a = &args[i];
                if a == "--all" {
                    include_all = true;
                    i += 1;
                    continue;
                }
                match take_flag_value(args, &mut i, "--project") {
                    Ok(Some(v)) => {
                        project_arg = Some(v.to_string());
                        i += 1;
                        continue;
                    }
                    Ok(None) => {}
                    Err(e) => return (ExitCode::from(2), true, e),
                }
                return usage();
            }

            let (pid, pname) = match resolve_pid(project_arg.as_deref()) {
                Ok(pair) => pair,
                Err(msg) => return (ExitCode::FAILURE, true, msg),
            };

            match dec::list_if_enabled(dir, &pid, include_all, now, enabled) {
                Ok(items) if items.is_empty() => {
                    let msg = if include_all {
                        format!("No decisions recorded for {pname}.")
                    } else {
                        format!("No active decisions for {pname}.")
                    };
                    (ExitCode::SUCCESS, false, msg)
                }
                Ok(items) => {
                    let mut lines = vec![if include_all {
                        format!("Decisions for {pname}:")
                    } else {
                        format!("Active decisions for {pname}:")
                    }];
                    for d in &items {
                        let age = dec::format_age(d.age_secs);
                        let mut status = Vec::new();
                        if d.revoked {
                            status.push("revoked".to_string());
                        }
                        if let Some(by) = &d.superseded_by {
                            status.push(format!("superseded by {by}"));
                        }
                        if let Some(old) = &d.supersedes {
                            status.push(format!("supersedes {old}"));
                        }
                        let suffix = if status.is_empty() {
                            String::new()
                        } else {
                            format!("  [{}]", status.join(", "))
                        };
                        lines.push(format!(
                            "  {}  {}  ({}, {}){}",
                            d.id, d.text, age, d.provenance, suffix
                        ));
                    }
                    (ExitCode::SUCCESS, false, lines.join("\n"))
                }
                Err(dec::DecisionError::Disabled) => (
                    ExitCode::SUCCESS,
                    false,
                    "The decisions journal is turned off (friday feature decisions on).".into(),
                ),
                Err(e) => (ExitCode::FAILURE, true, format!("{e}")),
            }
        }
        Some("revoke") => {
            let mut project_arg: Option<String> = None;
            let mut id_arg: Option<String> = None;
            let mut i = 1;
            while i < args.len() {
                let a = &args[i];
                match take_flag_value(args, &mut i, "--project") {
                    Ok(Some(v)) => {
                        project_arg = Some(v.to_string());
                        i += 1;
                        continue;
                    }
                    Ok(None) => {}
                    Err(e) => return (ExitCode::from(2), true, e),
                }
                if a.starts_with('-') || id_arg.is_some() {
                    return usage();
                }
                id_arg = Some(a.clone());
                i += 1;
            }
            let Some(id) = id_arg else {
                return usage();
            };

            let (pid, pname) = match resolve_pid(project_arg.as_deref()) {
                Ok(pair) => pair,
                Err(msg) => return (ExitCode::FAILURE, true, msg),
            };

            match dec::revoke_if_enabled(dir, &pid, &id, now, enabled) {
                Ok(res) if res.already_revoked => (
                    ExitCode::SUCCESS,
                    false,
                    format!("Decision {} in {pname} is already revoked.", res.id),
                ),
                Ok(res) => (
                    ExitCode::SUCCESS,
                    false,
                    format!("Revoked {} in {pname}.", res.id),
                ),
                Err(dec::DecisionError::Disabled) => (
                    ExitCode::SUCCESS,
                    false,
                    "The decisions journal is turned off (friday feature decisions on).".into(),
                ),
                Err(e) => (ExitCode::FAILURE, true, format!("{e}")),
            }
        }
        Some("suggest") => {
            let mut project_arg: Option<String> = None;
            let mut session_arg: Option<String> = None;
            let mut words: Vec<String> = Vec::new();
            let mut literal = false;
            let mut i = 1;
            while i < args.len() {
                let a = &args[i];
                if !literal && a == "--" {
                    literal = true;
                    i += 1;
                    continue;
                }
                if !literal {
                    match take_flag_value(args, &mut i, "--project") {
                        Ok(Some(v)) => {
                            project_arg = Some(v.to_string());
                            i += 1;
                            continue;
                        }
                        Ok(None) => {}
                        Err(e) => return (ExitCode::from(2), true, e),
                    }
                    match take_flag_value(args, &mut i, "--session") {
                        Ok(Some(v)) => {
                            session_arg = Some(v.to_string());
                            i += 1;
                            continue;
                        }
                        Ok(None) => {}
                        Err(e) => return (ExitCode::from(2), true, e),
                    }
                    if a.starts_with('-') {
                        return (ExitCode::from(2), true, format!("Unknown option: {a}"));
                    }
                }
                words.push(a.clone());
                i += 1;
            }

            let text = words.join(" ");
            if text.trim().is_empty() {
                return usage();
            }
            if !cards_on {
                return (ExitCode::SUCCESS, false, String::new());
            }

            let explicit = match project_arg.as_deref() {
                Some(p) => match friday_mobile::project::resolve_arg(dir, workspaces, cwd, Some(p))
                {
                    Ok(folder) => Some(folder),
                    Err(_) => return (ExitCode::SUCCESS, false, String::new()),
                },
                None => None,
            };
            let sess = session_arg.as_deref().unwrap_or(session_id);
            let cand = dc::suggest_dry_run_in(
                dir,
                workspaces,
                &text,
                explicit.as_deref(),
                Some(cwd),
                sess,
                private_mode,
                now,
                enabled,
                cards_on,
            );
            (ExitCode::SUCCESS, false, cand.unwrap_or_default())
        }
        Some("accept") => {
            if !cards_on {
                return (
                    ExitCode::SUCCESS,
                    false,
                    "Decision cards are turned off (friday feature decision-cards on).".into(),
                );
            }
            if args.len() != 2 || args[1].starts_with('-') {
                return usage();
            }
            match dc::accept_if_enabled(dir, &args[1], now, enabled, cards_on) {
                Ok(res) => {
                    let mut lines = Vec::new();
                    let head = if res.remember.created {
                        format!(
                            "Remembered {} for {}: {}",
                            res.remember.decision.id, res.project_name, res.remember.decision.text
                        )
                    } else {
                        format!(
                            "Already remembered {} for {}: {}",
                            res.remember.decision.id, res.project_name, res.remember.decision.text
                        )
                    };
                    lines.push(head);
                    if !res.remember.related.is_empty() {
                        lines.push(format!(
                            "Related active decisions in {} (not superseded; pass --supersedes <id> to supersede):",
                            res.project_name
                        ));
                        for d in &res.remember.related {
                            lines.push(format!(
                                "  {}  {}  ({}, {})",
                                d.id,
                                d.text,
                                dec::format_age(d.age_secs),
                                d.provenance
                            ));
                        }
                    }
                    (ExitCode::SUCCESS, false, lines.join("\n"))
                }
                Err(dec::DecisionError::Disabled) => (
                    ExitCode::SUCCESS,
                    false,
                    "The decisions journal is turned off (friday feature decisions on).".into(),
                ),
                Err(e) => (ExitCode::FAILURE, true, format!("{e}")),
            }
        }
        Some("dismiss") => {
            if !cards_on {
                return (
                    ExitCode::SUCCESS,
                    false,
                    "Decision cards are turned off (friday feature decision-cards on).".into(),
                );
            }
            if args.len() != 2 || args[1].starts_with('-') {
                return usage();
            }
            match dc::dismiss_if_enabled(dir, &args[1], enabled, cards_on) {
                Ok(res) if res.already_dismissed => (
                    ExitCode::SUCCESS,
                    false,
                    format!("Already dismissed {}.", res.candidate_id),
                ),
                Ok(res) => (
                    ExitCode::SUCCESS,
                    false,
                    format!("Dismissed {}.", res.candidate_id),
                ),
                Err(dec::DecisionError::Disabled) => (
                    ExitCode::SUCCESS,
                    false,
                    "The decisions journal is turned off (friday feature decisions on).".into(),
                ),
                Err(e) => (ExitCode::FAILURE, true, format!("{e}")),
            }
        }
        _ => usage(),
    }
}

fn quiet_hours_cmd(args: &[String]) -> std::process::ExitCode {
    use friday_mobile::quiet_hours as q;
    use std::process::ExitCode;
    if !friday_mobile::features::on("learned-quiet") {
        println!("Quiet hours are turned off (friday feature learned-quiet on).");
        return ExitCode::SUCCESS;
    }
    let state = friday_mobile::shell_state::ShellState::default_path();
    let dir = state.parent().unwrap_or(std::path::Path::new("."));
    match args.first().map(String::as_str) {
        None | Some("status") => {
            match q::get(dir) {
                Some((a, b)) => println!(
                    "Quiet hours: {}-{} (friday quiet hours off)",
                    q::clock(a),
                    q::clock(b)
                ),
                None => println!("Quiet hours: off (friday quiet hours 22:00-07:00)"),
            }
            ExitCode::SUCCESS
        }
        Some("off") => match q::set(dir, None) {
            Ok(()) => {
                println!("Quiet hours: off.");
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("Could not save that: {e}");
                ExitCode::FAILURE
            }
        },
        Some(w) => match q::parse(w) {
            Some(win) => match q::set(dir, Some(win)) {
                Ok(()) => {
                    println!("Quiet hours: {}-{}.", q::clock(win.0), q::clock(win.1));
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    eprintln!("Could not save that: {e}");
                    ExitCode::FAILURE
                }
            },
            None => {
                eprintln!("Usage: friday quiet hours <HH:MM-HH:MM>|off|status");
                ExitCode::from(2)
            }
        },
    }
}

fn budget_cmd(args: &[String]) -> std::process::ExitCode {
    use std::process::ExitCode;
    if !friday_mobile::features::on("interrupt-budget") {
        println!("The interruption budget is turned off (friday feature interrupt-budget on).");
        return ExitCode::SUCCESS;
    }
    if !args.is_empty() {
        eprintln!("Usage: friday budget");
        return ExitCode::from(2);
    }
    let state = friday_mobile::shell_state::ShellState::default_path();
    let dir = state.parent().unwrap_or(std::path::Path::new("."));
    let now = chrono::Utc::now().timestamp();
    println!(
        "{}",
        friday_mobile::interrupt_budget::status_line_in(dir, now)
    );
    ExitCode::SUCCESS
}

fn mute_cmd(args: &[String], mute: bool) -> std::process::ExitCode {
    use friday_mobile::interrupt_budget as ib;
    use std::process::ExitCode;
    if !friday_mobile::features::on("interrupt-budget") {
        println!("The interruption budget is turned off (friday feature interrupt-budget on).");
        return ExitCode::SUCCESS;
    }
    let state = friday_mobile::shell_state::ShellState::default_path();
    let dir = state.parent().unwrap_or(std::path::Path::new("."));
    let now = chrono::Utc::now().timestamp();
    if mute && args.first().map(String::as_str) == Some("list") && args.len() == 1 {
        println!("{}", ib::status_line_in(dir, now));
        return ExitCode::SUCCESS;
    }
    if args.len() != 1 {
        if mute {
            eprintln!("Usage: friday mute <kind|list>");
        } else {
            eprintln!("Usage: friday unmute <kind>");
        }
        return ExitCode::from(2);
    }
    let kind = args[0].as_str();
    if ib::is_exempt(kind) {
        eprintln!("{kind} is exempt from the interruption budget and cannot be muted.");
        return ExitCode::from(2);
    }
    if !ib::is_known_kind(kind) && (mute || !ib::is_muted_in(dir, kind)) {
        eprintln!(
            "Unknown kind \"{kind}\". Try one of: {}",
            ib::KINDS.join(", ")
        );
        return ExitCode::from(2);
    }
    let res = if mute {
        ib::mute_in(dir, kind)
    } else {
        ib::unmute_in(dir, kind)
    };
    match res {
        Ok(_) => {
            println!("{} {kind}.", if mute { "Muted" } else { "Unmuted" });
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("Could not save that: {e}");
            ExitCode::FAILURE
        }
    }
}

/// `friday guard "<command>" [--every 10m] [--then "<goal>"]`: when the
/// command starts failing, FRIDAY says so once and starts on the goal.
fn guard_cmd(args: &[String]) -> std::process::ExitCode {
    use friday_mobile::standing::{self, Store, Trigger};
    use std::process::ExitCode;
    if !friday_mobile::features::on("guard") {
        println!("Guarding is turned off (friday feature guard on).");
        return ExitCode::SUCCESS;
    }
    let flag = |name: &str| {
        args.iter()
            .position(|a| a == name)
            .and_then(|i| args.get(i + 1))
            .cloned()
    };
    let command = args
        .iter()
        .take_while(|a| !a.starts_with("--"))
        .cloned()
        .collect::<Vec<_>>()
        .join(" ");
    let minutes = match flag("--every") {
        None => 10,
        Some(e) => match standing::parse_span(&e).map(|s| s / 60) {
            Some(m) if (1..=24 * 60).contains(&m) => m as u32,
            _ => {
                eprintln!("--every takes a time like 10m or 1h");
                return ExitCode::from(2);
            }
        },
    };
    let goal = flag("--then").unwrap_or_else(|| {
        format!("`{command}` just started failing: look at why, say what you found, and fix it if that can be taken back")
    });
    let path = standing::store_path();
    let mut store = Store::load(&path);
    let now = chrono::Local::now().timestamp();
    let trigger = Trigger::CheckFails {
        command: command.clone(),
        minutes,
    };
    match store.add(&goal, trigger, now) {
        Ok(task) => {
            let id = task.id.clone();
            if let Err(e) = store.save(&path) {
                eprintln!("Could not save: {e}");
                return ExitCode::FAILURE;
            }
            println!("Guarding `{command}` every {minutes} minutes ({id}). When it starts failing FRIDAY says so once and starts on it. Stop: friday tasks delete {id}.");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("friday guard: {e}");
            ExitCode::FAILURE
        }
    }
}

/// `friday watch <url> [--every 6h]`, `friday watch list`, `friday watch stop
/// <id>`: tells when a web page changes. Looks only; nothing is acted on.
fn watch_cmd(args: &[String]) -> std::process::ExitCode {
    use friday_mobile::page_watch;
    use friday_mobile::standing::{self, Store, Trigger};
    use std::process::ExitCode;
    if !friday_mobile::features::on("page-watch") {
        println!("Page watching is turned off (friday feature page-watch on).");
        return ExitCode::SUCCESS;
    }
    let path = standing::store_path();
    let mut store = Store::load(&path);
    let watched = |t: &standing::Task| match &t.trigger {
        Trigger::PageChanges { url, minutes } => Some((url.clone(), *minutes)),
        _ => None,
    };
    match args.first().map(String::as_str) {
        None | Some("list") => {
            let seen = page_watch::load(&page_watch::state_path());
            let mut any = false;
            for t in &store.tasks {
                if let Some((url, minutes)) = watched(t) {
                    any = true;
                    let note = seen
                        .get(&t.id)
                        .map(|s| s.extract.chars().take(60).collect::<String>())
                        .filter(|e| !e.is_empty())
                        .map_or("not looked at yet".to_string(), |e| {
                            format!("last saw: {e}")
                        });
                    println!("{}  {url}  every {minutes} minutes  ({note})", t.id);
                }
            }
            if !any {
                println!("No pages are watched. Add one: friday watch <url> [--every 6h]");
            }
            ExitCode::SUCCESS
        }
        Some("stop") => {
            let Some(id) = args.get(1) else {
                eprintln!("usage: friday watch stop <id>");
                return ExitCode::from(2);
            };
            if !store
                .tasks
                .iter()
                .any(|t| &t.id == id && watched(t).is_some())
            {
                eprintln!("friday watch: no watched page {id} (friday watch list)");
                return ExitCode::FAILURE;
            }
            store.tasks.retain(|t| &t.id != id);
            if let Err(e) = store.save(&path) {
                eprintln!("Could not save: {e}");
                return ExitCode::FAILURE;
            }
            let sp = page_watch::state_path();
            let mut seen = page_watch::load(&sp);
            if seen.remove(id.as_str()).is_some() {
                page_watch::save(&sp, &seen);
            }
            println!("Stopped watching {id}.");
            ExitCode::SUCCESS
        }
        Some(url) => {
            let minutes = match args
                .iter()
                .position(|a| a == "--every")
                .and_then(|i| args.get(i + 1))
            {
                None => page_watch::DEFAULT_MINUTES,
                Some(e) => match standing::parse_span(e).map(|s| s / 60) {
                    Some(m) if m >= 1 => m.min(u32::MAX as i64) as u32,
                    _ => {
                        eprintln!("--every takes a time like 30m or 6h");
                        return ExitCode::from(2);
                    }
                },
            };
            let now = chrono::Local::now().timestamp();
            let trigger = Trigger::PageChanges {
                url: url.to_string(),
                minutes,
            };
            match store.add(&format!("Watch {url} for changes"), trigger, now) {
                Ok(task) => {
                    let id = task.id.clone();
                    if let Err(e) = store.save(&path) {
                        eprintln!("Could not save: {e}");
                        return ExitCode::FAILURE;
                    }
                    println!("Watching {url} every {minutes} minutes ({id}). FRIDAY says when it changes and does nothing else. Stop: friday watch stop {id}.");
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    eprintln!("friday watch: {e}");
                    ExitCode::FAILURE
                }
            }
        }
    }
}

/// `research-job <topic>`: gathers what people say (Hacker News, GitHub) and a
/// web-grounded answer, and leaves one report in the inbox. Never in private
/// mode, five a day at most; a report never carries a secret.
async fn research_job(args: &[String]) -> std::process::ExitCode {
    use friday_mobile::research_inbox as inbox;
    use std::io::Write;
    use std::process::ExitCode;
    if !friday_mobile::features::on("research-inbox") {
        println!("The research inbox is turned off (friday feature research-inbox on).");
        return ExitCode::SUCCESS;
    }
    let topic = args.join(" ");
    let topic = topic.trim();
    if topic.is_empty() || topic.chars().count() > 200 {
        eprintln!("usage: friday look-into \"<topic>\" (up to 200 characters)");
        return ExitCode::from(2);
    }
    let state = friday_mobile::shell_state::ShellState::default_path();
    let dir = state
        .parent()
        .unwrap_or(std::path::Path::new("."))
        .to_path_buf();
    // The environment, state.json and friday.env, like every other private check.
    if friday_mobile::decision_cards::is_private_mode(&dir) {
        println!("Private mode is on: nothing is looked up on the web.");
        return ExitCode::SUCCESS;
    }
    let (cfg, spend) = friday_intelligence::budget::default_dirs();
    if let Some(why) = inbox::budget_stop(
        friday_mobile::features::on("monthly-limit"),
        friday_intelligence::budget::limit_in(&cfg),
        friday_intelligence::budget::used_in(&spend, &friday_intelligence::budget::month_now()),
    ) {
        println!("{why}");
        return ExitCode::SUCCESS;
    }
    let now = chrono::Utc::now().timestamp();
    let started = std::time::Instant::now();
    if !inbox::take_job(&dir, now) {
        println!(
            "That is {} looks for today; the inbox keeps it small. Tomorrow.",
            inbox::JOBS_PER_DAY
        );
        return ExitCode::SUCCESS;
    }
    // Said out loud: a look that is not done in 15 minutes is owned in the brief.
    let promise_id = format!("look-into-{now}-{}", std::process::id());
    friday_mobile::promises::make(
        &dir,
        &promise_id,
        &format!("look into \"{topic}\""),
        now + 900,
    );
    // What people say: free sources, no model.
    let evidence = friday_mobile::research::run(topic, 30, now).await;
    let mut sources = inbox::sources_from(&evidence);
    // A written answer from the normal web-grounded ask, on its own clock.
    let answer = (|| {
        let exe = std::env::current_exe().ok()?;
        // `--new-conversation` rewrites the file that keeps the person's own
        // ask going; put it back afterwards.
        let kept_conversation = state.with_file_name("conversation");
        let before = std::fs::read(&kept_conversation).ok();
        let restore = || match &before {
            Some(b) => {
                let _ = std::fs::write(&kept_conversation, b);
            }
            None => {
                let _ = std::fs::remove_file(&kept_conversation);
            }
        };
        let mut child = std::process::Command::new("timeout")
            .args(["-k", "5", "240"])
            .arg(exe)
            .args([
                "goal",
                "--wait",
                "--json",
                "--web",
                "--new-conversation",
                "-",
            ])
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null())
            .spawn()
            .ok()?;
        child
            .stdin
            .take()?
            .write_all(inbox::prompt(topic).as_bytes())
            .ok()?;
        let out = child.wait_with_output();
        restore();
        let out = out.ok()?;
        let text = String::from_utf8_lossy(&out.stdout).into_owned();
        let v = serde_json::Deserializer::from_str(&text)
            .into_iter::<serde_json::Value>()
            .filter_map(Result::ok)
            .filter(|v| v.get("outcome").is_some())
            .last()?;
        let reply = v["result"].as_str()?.to_string();
        // The sources the model named come first.
        let named: Vec<String> = reply
            .split("\nSources:")
            .nth(1)
            .map(|t| {
                t.split("\nCould not confirm:")
                    .next()
                    .unwrap_or("")
                    .lines()
                    .map(str::trim)
                    .filter(|l| l.contains("https://") || l.contains("http://"))
                    .map(|l| l.trim_start_matches(['-', '*', ' ']).to_string())
                    .collect()
            })
            .unwrap_or_default();
        Some((inbox::answer_part(&reply), named))
    })();
    let (answer_text, named) = match answer {
        Some((a, n)) => (Some(a), n),
        None => (None, Vec::new()),
    };
    let mut all = named;
    all.append(&mut sources);
    let mut report = inbox::build(topic, now, answer_text.as_deref(), all);
    if friday_mobile::features::on("research-verify") {
        let reader = friday_mobile::page_read::DefaultPageReader::default();
        inbox::verify(&reader, &mut report).await;
    }
    report.took_secs = started.elapsed().as_secs();
    match inbox::add(&dir, &report) {
        Ok(()) => {
            friday_mobile::promises::keep(&dir, &promise_id);
            println!(
                "Done: a report on \"{}\" is waiting. Read it: friday research inbox",
                report.topic
            );
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("Could not save the report: {e}");
            ExitCode::FAILURE
        }
    }
}

fn mission_cmd(args: &[String]) -> std::process::ExitCode {
    use friday_mobile::standing::{self, Store};
    use std::process::ExitCode;
    if !friday_mobile::features::on("missions") {
        println!("Missions are turned off (friday feature missions on).");
        return ExitCode::SUCCESS;
    }
    let path = standing::store_path();
    let mut store = Store::load(&path);
    let now = chrono::Local::now().timestamp();
    let flag = |name: &str| {
        args.iter()
            .position(|a| a == name)
            .and_then(|i| args.get(i + 1))
            .cloned()
    };
    let word = args.first().map(String::as_str).unwrap_or("list");
    match word {
        "list" => {
            println!("{}", standing::mission_report(&store, now));
            ExitCode::SUCCESS
        }
        "say" => {
            let (Some(id), text) = (args.get(1), args.get(2..).unwrap_or(&[]).join(" ")) else {
                eprintln!("usage: friday mission say <id> <what to change>");
                return ExitCode::from(2);
            };
            let Some(m) = store
                .tasks
                .iter_mut()
                .find(|t| &t.id == id)
                .and_then(|t| t.mission.as_mut())
            else {
                eprintln!("No mission {id}. See: friday mission");
                return ExitCode::FAILURE;
            };
            if !m.steer_with(&text) {
                eprintln!("usage: friday mission say <id> <what to change>");
                return ExitCode::from(2);
            }
            match store.save(&path) {
                Ok(()) => {
                    println!("Noted. Its next look follows it.");
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    eprintln!("Could not save: {e}");
                    ExitCode::FAILURE
                }
            }
        }
        "wait" => {
            use friday_mobile::wait_park::{park, Condition};
            let (Some(id), Some(step), Some(kind)) = (args.get(1), args.get(2), args.get(3)) else {
                eprintln!("usage: friday mission wait <id> <step> file <path>|unit <name>|person");
                return ExitCode::from(2);
            };
            let arg = args.get(4).cloned().unwrap_or_default();
            let on = match (kind.as_str(), arg.is_empty()) {
                ("file", false) => Condition::FileExists(arg),
                ("unit", false) => Condition::UnitActive(arg),
                ("person", _) => Condition::PersonAnswers,
                _ => {
                    eprintln!(
                        "usage: friday mission wait <id> <step> file <path>|unit <name>|person"
                    );
                    return ExitCode::from(2);
                }
            };
            if !friday_mobile::features::on("wait-parking") {
                println!("Wait parking is turned off (friday feature wait-parking on).");
                return ExitCode::SUCCESS;
            }
            let Some(m) = store
                .tasks
                .iter_mut()
                .find(|t| &t.id == id)
                .and_then(|t| t.mission.as_mut())
            else {
                eprintln!("No mission {id}. See: friday mission");
                return ExitCode::FAILURE;
            };
            park(&mut m.waits, step, on, now);
            match store.save(&path) {
                Ok(()) => {
                    println!("Parked \"{step}\"; the rest carries on (friday mission list).");
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    eprintln!("Could not save: {e}");
                    ExitCode::FAILURE
                }
            }
        }
        "card" | "consent" => {
            let Some(id) = args.get(1) else {
                eprintln!("usage: friday mission card <id>   |   friday mission consent <id> web-search|screen-text|off");
                return ExitCode::from(2);
            };
            let Some(i) = store
                .tasks
                .iter()
                .position(|t| &t.id == id && t.mission.is_some())
            else {
                eprintln!("No mission {id}. See: friday mission");
                return ExitCode::FAILURE;
            };
            if word == "consent" {
                let what = args.get(2).map(String::as_str).unwrap_or("");
                let m = store.tasks[i].mission.as_mut().expect("a mission");
                if what == "off" {
                    m.consent = None;
                } else if standing::CONSENTS.contains(&what) {
                    m.consent = Some(what.to_string());
                } else {
                    eprintln!("A mission can hold one consent: web-search or screen-text (or off). Never the microphone or camera.");
                    return ExitCode::from(2);
                }
                if let Err(e) = store.save(&path) {
                    eprintln!("Could not save: {e}");
                    return ExitCode::FAILURE;
                }
            }
            let t = &store.tasks[i];
            let trust = format!("{:?}", friday_mobile::autonomy::level()).to_lowercase();
            println!(
                "{}",
                t.mission
                    .as_ref()
                    .expect("a mission")
                    .card_with_runs(&t.goal, &trust, t.runs, now)
            );
            ExitCode::SUCCESS
        }
        "notes" | "done" | "pause" | "resume" => {
            let Some(id) = args.get(1) else {
                eprintln!("usage: friday mission {word} <id>   (friday mission lists them)");
                return ExitCode::from(2);
            };
            let Some(i) = store
                .tasks
                .iter()
                .position(|t| &t.id == id && t.mission.is_some())
            else {
                eprintln!("No mission {id}. See: friday mission");
                return ExitCode::FAILURE;
            };
            match word {
                "notes" => {
                    let m = store.tasks[i].mission.as_ref().expect("a mission");
                    if m.notes.is_empty() {
                        println!("No notes yet: it has not looked yet.");
                    }
                    for n in &m.notes {
                        println!("- {n}");
                    }
                    return ExitCode::SUCCESS;
                }
                "done" => {
                    let removed = store.tasks.remove(i);
                    if friday_mobile::evidence_labels::enabled() {
                        let status = removed
                            .mission
                            .as_ref()
                            .map(|m| m.status_label(removed.runs))
                            .unwrap_or_default();
                        println!("Mission {id} stopped ({status}).");
                    } else {
                        println!("Mission {id} is done.");
                    }
                }
                "pause" => {
                    store.tasks[i].paused = true;
                    println!("Mission {id} paused (friday mission resume {id}).");
                }
                _ => {
                    store.tasks[i].paused = false;
                    println!("Mission {id} is going again.");
                }
            }
            match store.save(&path) {
                Ok(()) => ExitCode::SUCCESS,
                Err(e) => {
                    eprintln!("Could not save: {e}");
                    ExitCode::FAILURE
                }
            }
        }
        _ => {
            // friday mission "<goal>" [--until 7d|2026-12-08] [--every 3h]
            let goal = args
                .iter()
                .take_while(|a| !a.starts_with("--"))
                .cloned()
                .collect::<Vec<_>>()
                .join(" ");
            let every = match flag("--every") {
                None => standing::MISSION_EVERY_MINUTES,
                Some(e) => match standing::parse_span(&e).map(|s| s / 60) {
                    Some(m) if m >= i64::from(standing::MIN_EVERY_MINUTES) => m as u32,
                    _ => {
                        eprintln!("--every takes a time of at least 5m, like 90m or 3h");
                        return ExitCode::from(2);
                    }
                },
            };
            let until = match flag("--until") {
                None => None,
                Some(u) => match standing::parse_until(&u, now) {
                    Some(t) => Some(t),
                    None => {
                        eprintln!("--until takes a time from now (7d, 12h) or a date (2026-12-08)");
                        return ExitCode::from(2);
                    }
                },
            };
            let num =
                |name: &str| flag(name).and_then(|v| v.parse::<u32>().ok().filter(|n| *n > 0));
            match store.add_mission(&goal, every, until, now) {
                Ok(task) => {
                    let id = task.id.clone();
                    if let Some(m) = store.tasks.last_mut().and_then(|t| t.mission.as_mut()) {
                        m.done_when = flag("--done-when");
                        m.folders = flag("--folders")
                            .map(|f| {
                                f.split(',')
                                    .map(|d| d.trim().to_string())
                                    .filter(|d| !d.is_empty())
                                    .collect()
                            })
                            .unwrap_or_default();
                        m.max_steps = num("--max-steps");
                        m.max_tokens = num("--max-tokens");
                    }
                    if let Err(e) = store.save(&path) {
                        eprintln!("Could not save: {e}");
                        return ExitCode::FAILURE;
                    }
                    println!(
                        "Mission {id} started: \"{goal}\". FRIDAY looks every {} minutes{}, only doing what can be undone, and keeps notes (friday mission notes {id}). Stop it: friday mission done {id}.",
                        every,
                        until.map_or(String::new(), |u| format!(", until {}", chrono::DateTime::from_timestamp(u, 0).map(|d| d.with_timezone(&chrono::Local).format("%a %d %b").to_string()).unwrap_or_default()))
                    );
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    eprintln!("Could not start it: {e}");
                    ExitCode::from(2)
                }
            }
        }
    }
}

/// `friday-ctl letter read|text <file>` / `add <date> <label>` / `list`.
fn letter(args: &[String]) -> std::process::ExitCode {
    use friday_mobile::letter;
    let state = friday_mobile::shell_state::ShellState::default_path();
    let dir = state.parent().unwrap_or(std::path::Path::new("."));
    let today = chrono::Local::now().date_naive();
    let fail = |m: &str| {
        eprintln!("{m}");
        std::process::ExitCode::from(1)
    };
    match (args.first().map(String::as_str), args.get(1)) {
        (Some("list"), _) => println!("{}", letter::list_text(dir, today)),
        (Some("add"), Some(date)) => {
            let Ok(date) = chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d") else {
                return fail("usage: friday-ctl letter add YYYY-MM-DD <label>");
            };
            if letter::add(dir, date, &args[2..].join(" ")).is_err() {
                return fail("Couldn't keep the deadline.");
            }
        }
        (Some(kind @ ("read" | "text")), Some(file)) => {
            let Some(text) = letter::read_text(std::path::Path::new(file)) else {
                return fail("I couldn't read any text in that file (a scan has none: this version doesn't read images).");
            };
            if kind == "text" {
                println!("{}", text.chars().take(6000).collect::<String>());
            } else {
                let from = letter::from_line(&text);
                let due = letter::find_due(&text);
                println!(
                    "{}",
                    serde_json::json!({
                        "from": from,
                        "due": due.as_ref().map(|d| d.date.to_string()),
                        "summary": letter::summary(due.as_ref(), &from),
                    })
                );
            }
        }
        _ => return fail("usage: friday-ctl letter read|text <file> | add <date> <label> | list"),
    }
    std::process::ExitCode::SUCCESS
}

/// `friday-ctl free-models-train [yes|no|status|disclaimer]`:
/// explicit, one-time consent for keyless free models that may log/train on
/// prompts (`free-training-ok` + `free-training-asked`).
fn free_models_train_cmd_in(
    config_dir: &std::path::Path,
    features_off_var: &str,
    args: &[String],
) -> (std::process::ExitCode, bool, String) {
    use friday_intelligence::{
        free_training_choice_in, set_free_training_choice_in, FreeTrainingChoice,
        FREE_TRAINING_DISCLAIMER,
    };
    match args.first().map(String::as_str) {
        None | Some("status") if args.len() <= 1 => {
            let choice = free_training_choice_in(Some(config_dir), features_off_var);
            let state_line = match choice {
                FreeTrainingChoice::Unset => {
                    "Free models may train: unset (not asked yet; using named free models only)."
                }
                FreeTrainingChoice::Yes => {
                    "Free models may train: yes (Kilo router and fast keyless free models are first)."
                }
                FreeTrainingChoice::No => {
                    "Free models may train: no (using named free models only)."
                }
            };
            (
                std::process::ExitCode::SUCCESS,
                false,
                format!("{state_line}\n{FREE_TRAINING_DISCLAIMER}"),
            )
        }
        Some("yes") if args.len() == 1 => {
            if let Err(e) = set_free_training_choice_in(config_dir, true) {
                return (
                    std::process::ExitCode::FAILURE,
                    true,
                    format!("friday-ctl: couldn't save setting: {e}"),
                );
            }
            (
                std::process::ExitCode::SUCCESS,
                false,
                format!(
                    "Free models may train: yes (Kilo router and fast keyless free models are first).\n{FREE_TRAINING_DISCLAIMER}"
                ),
            )
        }
        Some("no") if args.len() == 1 => {
            if let Err(e) = set_free_training_choice_in(config_dir, false) {
                return (
                    std::process::ExitCode::FAILURE,
                    true,
                    format!("friday-ctl: couldn't save setting: {e}"),
                );
            }
            (
                std::process::ExitCode::SUCCESS,
                false,
                "Free models may train: no (using named free models only).".to_string(),
            )
        }
        Some("disclaimer") if args.len() == 1 => (
            std::process::ExitCode::SUCCESS,
            false,
            FREE_TRAINING_DISCLAIMER.to_string(),
        ),
        _ => (
            std::process::ExitCode::from(2),
            true,
            "usage: friday-ctl free-models-train [yes|no|status]".to_string(),
        ),
    }
}

/// `friday-ctl check [--json|--pass]`: checks daemon, AI, desktop/host, voice, and
/// state folder; `--pass` adds the counts and versions a hardware pass sends back.
async fn run_check(args: &[String]) -> std::process::ExitCode {
    use friday_mobile::check::{
        all_ok, evaluate, format_json, format_text, is_dir_writable, CheckInput, RiffProbe,
        VoiceProbe,
    };

    let mut json = false;
    let mut pass = false;
    let mut addr_override: Option<String> = None;
    let mut token_override: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--json" => {
                json = true;
                i += 1;
            }
            "--pass" => {
                pass = true;
                i += 1;
            }
            "--help" | "-h" => {
                println!("usage: friday-ctl check [--json|--pass]");
                return std::process::ExitCode::SUCCESS;
            }
            "--addr" if i + 1 < args.len() => {
                addr_override = Some(args[i + 1].clone());
                i += 2;
            }
            "--token" if i + 1 < args.len() => {
                token_override = Some(args[i + 1].clone());
                i += 2;
            }
            _ => {
                eprintln!("usage: friday-ctl check [--json|--pass]");
                return std::process::ExitCode::from(2);
            }
        }
    }
    if json && pass {
        eprintln!("usage: friday-ctl check [--json|--pass]");
        return std::process::ExitCode::from(2);
    }

    if !friday_mobile::features::on("setup-check") {
        if json {
            println!("[]");
        } else {
            println!("friday-ctl check is turned off (friday feature setup-check on).");
        }
        return std::process::ExitCode::SUCCESS;
    }

    let env = merged_check_env();
    let state_path = resolved_state_path();
    let state_dir = state_path.parent().unwrap_or(std::path::Path::new("."));
    let state_writable = is_dir_writable(state_dir);

    let (daemon_reachable, _) = probe_daemon(&state_path, addr_override, token_override).await;

    let key_providers = friday_mobile::provider_status::configured_key_providers(&env);
    let private_mode = env
        .get("FRIDAY_PRIVATE")
        .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
    let llamacpp_off = env.get("LLAMACPP_ENABLED").is_some_and(|v| v == "0");
    let engines = friday_mobile::local_ai::engines().await;
    let mut local_models: Vec<String> = Vec::new();
    for e in engines {
        if e.models.is_empty() || (e.name == "llamacpp" && llamacpp_off && !e.running) {
            continue;
        }
        let label = friday_mobile::provider_status::display_name(e.name);
        if !local_models.contains(&label) {
            local_models.push(label);
        }
    }
    let free_default_available =
        !private_mode && friday_mobile::provider_status::free_default_healthy(state_dir);

    let desktop = probe_desktop(&env).await;

    let voice_on = friday_mobile::features::config_dir()
        .join("speak")
        .is_file();
    let voice = if !voice_on {
        VoiceProbe::Off
    } else {
        match friday_mobile::speech::detect(&friday_mobile::speech::voice_dir()) {
            Some(v) => VoiceProbe::Ready(v.kind.name().to_string()),
            None => VoiceProbe::NotInstalled,
        }
    };

    // Windows has no `friday doctor`, so this check carries the riff line.
    let riff = if !cfg!(windows) {
        None
    } else if !friday_mobile::features::on(friday_mobile::music::SWITCH) {
        Some(RiffProbe::Off)
    } else if friday_actions::RiffClient::new().running().await {
        Some(RiffProbe::Running)
    } else {
        Some(RiffProbe::NotRunning)
    };
    let items = evaluate(&CheckInput {
        windows: cfg!(windows),
        daemon_reachable,
        panic: friday_mobile::hard_switches::panic_on(state_dir),
        key_providers,
        local_models,
        private_mode,
        free_default_available,
        desktop,
        voice,
        state_writable,
        riff,
    });
    if json {
        println!("{}", format_json(&items));
    } else {
        println!("{}", format_text(&items));
    }
    if pass {
        print_pass();
    }
    if all_ok(&items) {
        std::process::ExitCode::SUCCESS
    } else {
        std::process::ExitCode::from(1)
    }
}

/// The hardware-pass section of `check --pass` (and all of `friday-ctl report`):
/// versions, system and process counts, never a question, answer or name.
fn print_pass() {
    use friday_mobile::check::format_pass;
    {
        let mut sys = sysinfo::System::new();
        sys.refresh_processes(sysinfo::ProcessesToUpdate::All, true);
        // thread_kind() is Some for a Linux thread, which shares its process's memory.
        let programs = friday_mobile::check::pass_rows(sys.processes().values().map(|p| {
            (
                p.name().to_string_lossy().to_string(),
                p.thread_kind().is_some(),
                p.memory(),
            )
        }));
        let os = format!(
            "{} (kernel {})",
            sysinfo::System::long_os_version().unwrap_or_else(|| "unknown".to_string()),
            sysinfo::System::kernel_version().unwrap_or_else(|| "unknown".to_string()),
        );
        print!(
            "{}",
            format_pass(
                env!("CARGO_PKG_VERSION"),
                &os,
                &friday_mobile::local_ai::detect().lines(),
                friday_mobile::standing::read_battery().is_some(),
                &programs,
            )
        );
    }
}

fn merged_check_env() -> std::collections::HashMap<String, String> {
    let mut map = std::collections::HashMap::new();
    let env_path = friday_mobile::features::config_dir().join("friday.env");
    if let Ok(text) = std::fs::read_to_string(env_path) {
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some((k, v)) = line.split_once('=') {
                let k = k.trim();
                let v = v.trim().trim_matches('"');
                if !k.is_empty() && !v.is_empty() && v != friday_mobile::secrets::MARKER {
                    map.insert(k.to_string(), v.to_string());
                }
            }
        }
    }
    for (k, v) in std::env::vars() {
        if !v.is_empty() && v != friday_mobile::secrets::MARKER {
            map.insert(k, v);
        }
    }
    map
}

/// The host's pipe is named after FRIDAY_SESSION. The tray passes it (the
/// account's SID) only to the programs it starts, so a friday-ctl run from a
/// plain shell asks Windows for the same SID the tray uses.
#[cfg_attr(not(windows), allow(dead_code))]
fn host_session(env: &std::collections::HashMap<String, String>) -> String {
    session_from(env, account_sid)
}

#[cfg_attr(not(windows), allow(dead_code))]
fn session_from(
    env: &std::collections::HashMap<String, String>,
    sid: impl FnOnce() -> Option<String>,
) -> String {
    env.get("FRIDAY_SESSION")
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(sid)
        .unwrap_or_else(|| "default".into())
}

#[cfg(windows)]
fn account_sid() -> Option<String> {
    let out = std::process::Command::new("whoami")
        .args(["/user", "/fo", "csv", "/nh"])
        .output()
        .ok()?;
    whoami_sid_from_output(&out)
}

#[cfg_attr(not(windows), allow(dead_code))]
fn whoami_sid_from_output(out: &std::process::Output) -> Option<String> {
    out.status
        .success()
        .then(|| parse_whoami_sid(&String::from_utf8_lossy(&out.stdout)))
        .flatten()
}

#[cfg(not(windows))]
fn account_sid() -> Option<String> {
    None
}

/// `"HOST\\user","S-1-5-21-..."` (whoami /user /fo csv /nh) -> the SID.
#[cfg_attr(not(windows), allow(dead_code))]
fn parse_whoami_sid(out: &str) -> Option<String> {
    out.lines().find_map(|line| {
        line.rsplit(',')
            .map(|f| f.trim().trim_matches('"'))
            .find(|f| f.starts_with("S-1-"))
            .map(str::to_string)
    })
}

#[cfg(windows)]
async fn probe_desktop(
    env: &std::collections::HashMap<String, String>,
) -> friday_mobile::check::DesktopProbe {
    use friday_actions::ActionAdapter;
    let session = host_session(env);
    let adapter = friday_windows::WindowsAdapter::for_session(&session);
    let res = adapter
        .execute(friday_actions::ActionRequest::new(
            "windows",
            "list",
            serde_json::json!({}),
        ))
        .await;
    if res.success || res.error.as_deref() != Some("HostUnavailable") {
        friday_mobile::check::DesktopProbe::Reachable
    } else {
        friday_mobile::check::DesktopProbe::Unreachable(
            "Windows desktop host is not reachable; restart FRIDAY from the tray icon.".to_string(),
        )
    }
}

#[cfg(not(windows))]
async fn probe_desktop(
    env: &std::collections::HashMap<String, String>,
) -> friday_mobile::check::DesktopProbe {
    friday_mobile::check::linux_desktop_probe(env)
}

fn resolved_state_path() -> std::path::PathBuf {
    std::env::var("FRIDAY_STATE_FILE")
        .ok()
        .filter(|s| !s.is_empty())
        .map(std::path::PathBuf::from)
        .unwrap_or_else(ShellState::default_path)
}

async fn probe_daemon(
    state_path: &std::path::Path,
    addr_override: Option<String>,
    token_override: Option<String>,
) -> (bool, Option<String>) {
    let addr = addr_override
        .or_else(|| {
            std::env::var("FRIDAY_CTL_ADDR")
                .ok()
                .filter(|s| !s.is_empty())
        })
        .or_else(|| read_listen(state_path))
        .unwrap_or_else(|| "127.0.0.1:18432".to_string());
    let token = token_override
        .or_else(|| {
            std::env::var("FRIDAY_CTL_TOKEN")
                .ok()
                .filter(|s| !s.is_empty())
        })
        .or_else(|| read_token(state_path));

    let Some(tok) = token else {
        return (
            false,
            Some("daemon is not running (no state.json token)".to_string()),
        );
    };

    match tokio::time::timeout(
        Duration::from_secs(5),
        exchange(
            &addr,
            friday_mobile::method::SYSTEM_INFO,
            serde_json::json!({ "token": tok }),
            Duration::from_secs(5),
            false,
        ),
    )
    .await
    {
        Ok(Ok((true, _))) => (true, None),
        Ok(Ok((false, _))) => (false, Some("daemon refused system.info".to_string())),
        Ok(Err(_)) => (false, Some("daemon did not answer".to_string())),
        Err(_) => (false, Some("daemon timed out".to_string())),
    }
}

/// `friday-ctl panic on|off|status` (Windows; the `friday` command does this on
/// Linux): the marker everything checks, the goal in flight cancelled and any
/// speech stopped. The tray stops the daemon while the marker is there and
/// starts it again when it goes (the drill's "daemon: would stop").
async fn run_panic_switch(which: &str) -> std::process::ExitCode {
    use friday_mobile::hard_switches::{panic_end, panic_on, panic_start};
    let state_path = resolved_state_path();
    let state_dir = state_path.parent().unwrap_or(std::path::Path::new("."));
    let said = match which {
        "on" => {
            // Best effort: the goal in flight, then the marker, then speech.
            if let (Some(id), Some(addr), Some(token)) = (
                read_current_goal_id(&state_path),
                read_listen(&state_path),
                read_token(&state_path),
            ) {
                let _ = exchange(
                    &addr,
                    friday_mobile::method::TASK_CANCEL,
                    serde_json::json!({ "token": token, "task_id": id }),
                    Duration::from_secs(5),
                    false,
                )
                .await;
            }
            friday_mobile::speech::stop_running();
            let started = panic_start(state_dir, &friday_mobile::features::config_dir());
            // riff's stream from the network stops too (best effort).
            riff_keep_local().await;
            riff_pause_for_panic().await;
            started.map(|_| {
                "FRIDAY is stopped: agents, standing tasks, voice and reflexes, until: friday-ctl panic off (the tray stops the daemon within a couple of seconds)"
            })
        }
        "off" => panic_end(state_dir).map(|was| {
            if was {
                "FRIDAY is back on (the tray starts the daemon again). Reflexes stay off until you turn them on."
            } else {
                "FRIDAY isn't stopped."
            }
        }),
        _ => Ok(if panic_on(state_dir) {
            "Stopped by the panic switch (turn back on: friday-ctl panic off)"
        } else {
            "Not stopped (stop everything: friday-ctl panic on)"
        }),
    };
    match said {
        Ok(text) => {
            println!("{text}");
            std::process::ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("friday-ctl: couldn't change the panic switch: {e}");
            std::process::ExitCode::from(1)
        }
    }
}

/// `friday-ctl private on|off|status` (Windows; `friday private` does this on
/// Linux, and sets up a local model too): the `FRIDAY_PRIVATE` line in
/// `friday.env`, which the daemon, the tray and `friday` all read.
async fn run_private_switch(which: &str) -> std::process::ExitCode {
    if !cfg!(windows) {
        eprintln!(
            "usage: friday private [status|on [model]|off] (friday-ctl private is for Windows)"
        );
        return std::process::ExitCode::from(2);
    }
    let config = friday_mobile::features::config_dir();
    let state = resolved_state_path();
    let on = || friday_mobile::find_launch::private_in(&state, &config.join("friday.env"));
    let said = match which {
        "on" | "off" => friday_mobile::hard_switches::set_private(&config, which == "on").map(|()| {
            if which == "on" {
                "Private mode is on: nothing leaves this PC to a hosted model. Restart FRIDAY (tray menu) so the daemon picks it up; the tray already follows it."
            } else {
                "Private mode is off. Restart FRIDAY (tray menu) so the daemon picks it up."
            }
        }),
        "status" => Ok(if on() { "Private mode: on" } else { "Private mode: off" }),
        _ => {
            eprintln!("usage: friday-ctl private [status|on|off]");
            return std::process::ExitCode::from(2);
        }
    };
    if which == "on" && said.is_ok() {
        // riff's stream from the network stops too (best effort).
        riff_keep_local().await;
    }
    match said {
        Ok(text) => {
            println!("{text}");
            std::process::ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("friday-ctl: couldn't change private mode: {e}");
            std::process::ExitCode::from(1)
        }
    }
}

async fn run_panic_drill(args: &[String]) -> std::process::ExitCode {
    use friday_mobile::panic_drill::{
        count_active_agent_runs, count_active_goals, count_standing, evaluate, format_json,
        format_text, turned_off, DesktopHostProbe, PanicDrillInput,
    };

    let mut json = false;
    let mut addr_override: Option<String> = None;
    let mut token_override: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--json" => {
                json = true;
                i += 1;
            }
            "--help" | "-h" => {
                println!("usage: friday-ctl panic drill [--json]");
                return std::process::ExitCode::SUCCESS;
            }
            "--addr" if i + 1 < args.len() => {
                addr_override = Some(args[i + 1].clone());
                i += 2;
            }
            "--token" if i + 1 < args.len() => {
                token_override = Some(args[i + 1].clone());
                i += 2;
            }
            _ => {
                eprintln!("usage: friday-ctl panic drill [--json]");
                return std::process::ExitCode::from(2);
            }
        }
    }

    if !friday_mobile::features::on("panic-drill") {
        let report = turned_off();
        if json {
            println!("{}", format_json(&report));
        } else {
            println!("{}", format_text(&report));
        }
        return std::process::ExitCode::SUCCESS;
    }

    let state_path = resolved_state_path();
    let state_dir = state_path.parent().unwrap_or(std::path::Path::new("."));
    let (daemon_reachable, daemon_why) =
        probe_daemon(&state_path, addr_override, token_override).await;

    let active_goals = count_active_goals(&state_path);
    let active_agent_runs = count_active_agent_runs(&state_dir.join("agents"));
    let (active_missions, active_standing_tasks) = count_standing(&state_dir.join("standing.json"));
    let voice_listening = friday_mobile::features::config_dir().join("wake").is_file();
    let voice_speaking = friday_mobile::speech::speaking();

    #[cfg(windows)]
    let desktop_host = Some(match probe_desktop(&merged_check_env()).await {
        friday_mobile::check::DesktopProbe::Reachable => DesktopHostProbe::Reachable,
        friday_mobile::check::DesktopProbe::Unreachable(why) => DesktopHostProbe::Unreachable(why),
        friday_mobile::check::DesktopProbe::NotChecked => DesktopHostProbe::Reachable,
    });
    #[cfg(not(windows))]
    let desktop_host: Option<DesktopHostProbe> = None;

    let report = evaluate(&PanicDrillInput {
        daemon_reachable,
        daemon_why,
        daemon_running: daemon_reachable,
        active_goals,
        active_agent_runs,
        active_missions,
        active_standing_tasks,
        voice_listening,
        voice_speaking,
        desktop_host,
    });

    if json {
        println!("{}", format_json(&report));
    } else {
        println!("{}", format_text(&report));
    }
    if report.ok {
        std::process::ExitCode::SUCCESS
    } else {
        std::process::ExitCode::from(1)
    }
}

/// `friday-ctl spending ...`: shows or sets the limits. Turning the allowance
/// on or off is the switch (`friday spending on|off`).
fn spending_cmd(args: &[String]) -> std::process::ExitCode {
    use friday_mobile::spending as sp;
    let state = friday_mobile::shell_state::ShellState::default_path();
    let dir = state.parent().unwrap_or(std::path::Path::new("."));
    let mut cfg = sp::load_config().unwrap_or_default();
    let rest: Vec<&str> = args.iter().map(String::as_str).collect();
    let amount = |text: &str| sp::parse_minor(text).filter(|m| *m > 0);
    match rest.as_slice() {
        [] | ["status"] => {
            println!("{}", sp::status_text(dir, chrono::Local::now()));
            return std::process::ExitCode::SUCCESS;
        }
        ["limit", which @ ("task" | "month"), value] => {
            let Some(minor) = amount(value) else {
                eprintln!("friday-ctl: a limit is an amount like 20 or 20.50");
                return std::process::ExitCode::from(2);
            };
            if *which == "task" {
                cfg.task_limit = minor;
            } else {
                cfg.month_limit = minor;
            }
        }
        ["currency", code] if code.len() == 3 && code.chars().all(|c| c.is_ascii_alphabetic()) => {
            cfg.currency = code.to_ascii_uppercase();
        }
        // The payees FRIDAY may pay inside the limits (the first payment to a
        // new one always asks). Only the person at a terminal changes the list.
        ["payees"] | ["payees", "list"] => {
            let ids = sp::known_payees(dir);
            if ids.is_empty() {
                println!("No payees yet: the first payment to anyone always asks.");
            } else {
                println!("Payees you have approved a payment to ({}):", ids.len());
                for id in ids {
                    println!("  {id}");
                }
            }
            return std::process::ExitCode::SUCCESS;
        }
        ["payees", "forget", _] | ["payees", "clear"] => {
            use std::io::IsTerminal;
            if !friday_mobile::forge_run::person_at_terminal(std::io::stdin().is_terminal(), |k| {
                std::env::var(k).ok()
            }) {
                eprintln!("friday-ctl: the payee list is changed only by you at a terminal, never by an agent or a pipe");
                return std::process::ExitCode::from(2);
            }
            let what = rest.get(2).copied().filter(|_| rest[1] == "forget");
            return match sp::forget_payees(dir, what) {
                Ok(n) => {
                    println!("Forgot {n} payee(s): their next payment asks again.");
                    std::process::ExitCode::SUCCESS
                }
                Err(e) => {
                    eprintln!("friday-ctl: could not change the payee list: {e}");
                    std::process::ExitCode::FAILURE
                }
            };
        }
        _ => {
            eprintln!("Usage: friday spending [status|on|off|limit task <amount>|limit month <amount>|currency <code>|payees [list|forget <text>|clear]]");
            return std::process::ExitCode::from(2);
        }
    }
    if let Err(e) = sp::save_config(&cfg) {
        eprintln!("friday-ctl: could not save the spending limits: {e}");
        return std::process::ExitCode::FAILURE;
    }
    println!("{}", sp::status_text(dir, chrono::Local::now()));
    std::process::ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_failed_connect_under_panic_says_panic_and_how_to_resume() {
        let d = std::env::temp_dir().join(format!("friday-panicconn-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&d).unwrap();
        let state = d.join("state.json");
        let plain = super::connect_failure("ws://127.0.0.1:1", "refused", &state);
        assert!(plain.contains("cannot reach daemon") && plain.contains("refused"));
        std::fs::write(d.join("panic"), "").unwrap();
        let said = super::connect_failure("ws://127.0.0.1:1", "refused", &state);
        assert!(
            said.contains("panic switch") && said.contains("panic off"),
            "{said}"
        );
        assert!(!said.contains("refused"), "{said}");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn cancel_id_is_read_after_the_subcommand_and_never_falls_back_to_current() {
        let w = |s: &[&str]| s.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        assert_eq!(super::request_target(&w(&[])), Ok(None));
        assert_eq!(
            super::request_target(&w(&["--id", "goal-abc"])),
            Ok(Some("goal-abc".to_string()))
        );
        // An --id with no usable id is an error, not "the goal in flight".
        for bad in [
            &["--id", ""][..],
            &["--id", "  "],
            &["--id"],
            &["--id", "--json"],
        ] {
            assert!(super::request_target(&w(bad)).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn bare_usage_points_at_help_and_names_no_linux_command() {
        assert!(super::BARE_USAGE.contains("friday-ctl help"));
        assert!(!super::BARE_USAGE
            .replace("friday-ctl", "")
            .contains("friday "));
        // The pointer leads somewhere: help is a real command with its own text.
        assert!(super::HELP.contains("--version, help"));
    }

    #[test]
    fn a_pet_switch_writes_the_pick_into_shell_json_and_keeps_the_rest() {
        let d = std::env::temp_dir().join(format!("friday-petpick-{}", uuid::Uuid::new_v4()));
        let conf = d.join("friday/shell.json");
        // No file yet: it is made with just the pick.
        super::set_pet_in(&conf, "ferro");
        let v: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&conf).unwrap()).unwrap();
        assert_eq!(v, serde_json::json!({ "pet": "ferro" }));
        // Other keys stay; the pick changes.
        std::fs::write(&conf, r#"{"palette":"core","pet":"cookie","dock":true}"#).unwrap();
        super::set_pet_in(&conf, "iris");
        let v: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&conf).unwrap()).unwrap();
        assert_eq!(
            v,
            serde_json::json!({ "palette": "core", "pet": "iris", "dock": true })
        );
        // The same pick again does not rewrite the file (a running shell reloads on every write).
        let before = std::fs::metadata(&conf).unwrap().modified().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        super::set_pet_in(&conf, "iris");
        assert_eq!(
            std::fs::metadata(&conf).unwrap().modified().unwrap(),
            before
        );
        // A file that is not JSON is left alone.
        std::fs::write(&conf, "{ not json").unwrap();
        super::set_pet_in(&conf, "nox");
        assert_eq!(std::fs::read_to_string(&conf).unwrap(), "{ not json");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn where_takes_json_anywhere_and_the_rest_is_the_question() {
        let a = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(
            super::where_args(&a(&["--json", "output", "devices"])),
            (true, "output devices".to_string())
        );
        assert_eq!(
            super::where_args(&a(&["where's", "save", "--json"])),
            (true, "where's save".to_string())
        );
        assert_eq!(
            super::where_args(&a(&["dark mode"])),
            (false, "dark mode".to_string())
        );
        assert_eq!(super::where_args(&a(&[])), (false, String::new()));
    }

    #[test]
    fn host_session_is_the_env_value_else_the_account_sid_else_default() {
        let mut env = std::collections::HashMap::new();
        assert_eq!(super::session_from(&env, || None), "default");
        assert_eq!(
            super::session_from(&env, || Some("S-1-5-21-sid".into())),
            "S-1-5-21-sid"
        );
        for blank in ["", "   ", "\t\n"] {
            env.insert("FRIDAY_SESSION".to_string(), blank.to_string());
            assert_eq!(
                super::session_from(&env, || Some("S-1-5-21-sid".into())),
                "S-1-5-21-sid"
            );
            assert_eq!(super::session_from(&env, || None), "default");
        }
        env.insert("FRIDAY_SESSION".to_string(), "S-1-5-21-example".to_string());
        assert_eq!(
            super::session_from(&env, || Some("S-1-5-21-sid".into())),
            "S-1-5-21-example"
        );
    }

    #[test]
    fn whoami_output_gives_the_sid() {
        assert_eq!(
            super::parse_whoami_sid("\"PC\\tester\",\"S-1-5-21-1-2-3-1001\"\r\n").as_deref(),
            Some("S-1-5-21-1-2-3-1001")
        );
        assert_eq!(
            super::parse_whoami_sid(
                "\r\n\"User Name\",\"SID\"\r\n\"PC\\tester\",\"S-1-5-21-9-8-7-500\"\r\n"
            )
            .as_deref(),
            Some("S-1-5-21-9-8-7-500")
        );
        assert_eq!(super::parse_whoami_sid("ERROR: nope"), None);
        assert_eq!(super::parse_whoami_sid(""), None);
    }

    #[test]
    fn whoami_sid_requires_successful_exit_status() {
        #[cfg(unix)]
        let status_from = |code: i32| {
            use std::os::unix::process::ExitStatusExt;
            std::process::ExitStatus::from_raw(code << 8)
        };
        #[cfg(windows)]
        let status_from = |code: u32| {
            use std::os::windows::process::ExitStatusExt;
            std::process::ExitStatus::from_raw(code)
        };

        let failed = std::process::Output {
            status: status_from(1),
            stdout: b"\"PC\\tester\",\"S-1-5-21-1-2-3-1001\"\r\n".to_vec(),
            stderr: Vec::new(),
        };
        assert_eq!(super::whoami_sid_from_output(&failed), None);

        let ok = std::process::Output {
            status: status_from(0),
            stdout: b"\"PC\\tester\",\"S-1-5-21-1-2-3-1001\"\r\n".to_vec(),
            stderr: Vec::new(),
        };
        assert_eq!(
            super::whoami_sid_from_output(&ok).as_deref(),
            Some("S-1-5-21-1-2-3-1001")
        );
    }

    #[test]
    fn asks_share_a_conversation_until_it_goes_quiet() {
        let path = std::env::temp_dir().join(format!("friday-ctl-conv-{}", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let first = conversation_id(&path, false, false, 1_000);
        assert_eq!(
            conversation_id(&path, false, false, 60_000),
            first,
            "a minute later: same one"
        );
        let later = 60_000 + CONVERSATION_IDLE_MS + 1;
        // A yes to a card keeps the conversation that asked, however long the card sat
        // (a card lives 30 minutes, a conversation 15 quiet ones).
        assert_eq!(
            conversation_id(&path, false, true, later),
            first,
            "a yes to a card stays in its conversation"
        );
        let later = later + CONVERSATION_IDLE_MS + 1;
        let quiet = conversation_id(&path, false, false, later);
        assert_ne!(quiet, first, "after 15 quiet minutes: a new one");
        assert_ne!(
            conversation_id(&path, true, false, later + 1),
            quiet,
            "--new-conversation"
        );
        let _ = std::fs::remove_file(path);
    }

    use super::*;
    use serde_json::json;

    /// A daemon that hangs up without answering fails the command at once: it used to
    /// spin until the deadline and then say it had timed out.
    #[tokio::test]
    async fn a_daemon_that_hangs_up_fails_the_command_at_once() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap().to_string();
        tokio::spawn(async move {
            let (sock, _) = listener.accept().await.unwrap();
            let mut ws = tokio_tungstenite::accept_async(sock).await.unwrap();
            let _ = ws.close(None).await;
        });
        let started = std::time::Instant::now();
        let code = send_command(&addr, "x", json!({}), Duration::from_secs(60), false).await;
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "{:?}",
            started.elapsed()
        );
        assert_eq!(
            format!("{code:?}"),
            format!("{:?}", std::process::ExitCode::FAILURE)
        );
    }

    fn state(goal: &str, active: bool, completed_ms: Option<u64>) -> serde_json::Value {
        json!({ "last_goal": {
            "goal": goal, "active": active, "completed_ms": completed_ms,
            "outcome": "completed", "result": "done", "error": null
        }})
    }

    fn code_is(code: std::process::ExitCode, want: u8) -> bool {
        format!("{code:?}") == format!("{:?}", std::process::ExitCode::from(want))
    }

    fn goal_record(id: &str, goal: &str, outcome: &str, text: &str) -> serde_json::Value {
        json!({ "id": id, "goal": goal, "active": false, "outcome": outcome,
            "completed_ms": 1_000, "result": text, "error": null })
    }

    /// K11 (V17): an ask is found by its request id in `current`, `queue`, `last_goal` and
    /// `recent`, and an id the document has none of is absent.
    #[test]
    fn an_ask_is_found_by_its_request_id() {
        let st = json!({
            "current": { "id": "r6", "goal": "g", "active": true, "partial": "so far" },
            "queue": [ { "id": "r7", "age_ms": 5 } ],
            "last_goal": goal_record("r5", "same words", "completed", "answer 5"),
            "recent": [
                goal_record("r2", "same words", "completed", "answer 2"),
                goal_record("r3", "other", "failed", "")
            ],
        });
        assert_eq!(find_request(&st, "r6"), Found::Running);
        assert_eq!(find_request(&st, "r7"), Found::Waiting);
        assert!(matches!(find_request(&st, "r5"), Found::Done(d) if d["result"] == "answer 5"));
        assert!(matches!(find_request(&st, "r2"), Found::Done(d) if d["result"] == "answer 2"));
        assert!(matches!(find_request(&st, "r3"), Found::Done(d) if d["outcome"] == "failed"));
        assert_eq!(find_request(&st, "r9"), Found::Absent);
        assert_eq!(find_request(&json!({}), "r9"), Found::Absent);
        // A paused ask stays `current` with its outcome: it is over.
        let paused = json!({ "current": goal_record("r1", "g", "paused", "") });
        assert!(matches!(find_request(&paused, "r1"), Found::Done(d) if d["outcome"] == "paused"));
    }

    /// K11 (V17): two asks with the same words each get their own answer by id; by the
    /// words alone (the old way) they were mixed up.
    #[test]
    fn equal_words_are_told_apart_by_id_and_were_not_by_text() {
        let st = json!({
            "last_goal": goal_record("r5", "same words", "completed", "answer 5"),
            "recent": [ goal_record("r2", "same words", "completed", "answer 2") ],
        });
        let result = |id: &str| match find_request(&st, id) {
            Found::Done(d) => d["result"].as_str().unwrap().to_string(),
            other => panic!("{other:?}"),
        };
        assert_eq!(result("r2"), "answer 2");
        assert_eq!(result("r5"), "answer 5");
        // By words, whichever ask asked, the one in `last_goal` answers.
        let by_text = finished_goal(&st, "same words", 0).unwrap();
        assert_eq!(by_text["result"], "answer 5");
    }

    fn temp_state(doc: &serde_json::Value) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "ctl-wait-{}-{}",
            std::process::id(),
            uuid::Uuid::new_v4().simple()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("state.json");
        std::fs::write(&path, doc.to_string()).unwrap();
        path
    }

    /// K11: `--wait` hands back the answer of its own id (found in `recent`, not in
    /// `last_goal`) and an id that came from before a restart is `unknown` (exit 6) at once.
    #[tokio::test]
    async fn wait_matches_by_id_and_an_id_from_before_a_restart_is_unknown() {
        let doc = json!({
            "token": "run-2",
            "last_goal": goal_record("r5", "same words", "completed", "answer 5"),
            "recent": [ goal_record("r2", "same words", "failed", "") ],
        });
        let path = temp_state(&doc);
        let ask = |id: &'static str, token: &'static str| Ask {
            goal: "same words",
            since_ms: 0,
            request_id: Some(id),
            run_token: Some(token),
        };
        // r2 failed, whatever `last_goal` says for the same words.
        let code = wait_for_goal(&path, &ask("r2", "run-2"), false, true).await;
        assert!(code_is(code, JSON_FAILED));
        let code = wait_for_goal(&path, &ask("r5", "run-2"), false, true).await;
        assert!(code_is(code, 0));
        // An id the new run never heard of: the run's token has changed since it was sent.
        let code = wait_for_goal(&path, &ask("r1", "run-1"), false, true).await;
        assert!(code_is(code, JSON_UNKNOWN));
        assert_ne!(JSON_UNKNOWN, JSON_TIMED_OUT);
        assert_ne!(JSON_UNKNOWN, JSON_UNREACHABLE);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    /// An older daemon sent no id: the words and the time find the ask, as before.
    #[tokio::test]
    async fn without_an_id_the_words_find_the_ask_as_before() {
        let doc = json!({ "last_goal": goal_record("r5", "same words", "completed", "answer 5") });
        let path = temp_state(&doc);
        let ask = Ask {
            goal: "same words",
            since_ms: 500,
            request_id: None,
            run_token: None,
        };
        assert!(code_is(wait_for_goal(&path, &ask, false, true).await, 0));
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    /// `friday-ctl result <id>`: an ended ask's answer, one still waiting, and an unknown
    /// id (exit 6); no id is a usage error.
    #[test]
    fn result_reads_one_asks_standing() {
        let doc = json!({
            "queue": [ { "id": "r7", "age_ms": 5 } ],
            "recent": [ goal_record("r2", "g", "completed", "answer 2") ],
        });
        let path = temp_state(&doc);
        let words = |id: &str| vec![id.to_string()];
        assert!(code_is(result_of(&path, &words("r2"), true), 0));
        assert!(code_is(result_of(&path, &words("r7"), true), 0));
        assert!(code_is(
            result_of(&path, &words("nope"), true),
            JSON_UNKNOWN
        ));
        assert!(code_is(result_of(&path, &[], true), 2));
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    /// The answer so far that `--wait --stream` shows is the ask's own, by id.
    #[test]
    fn the_partial_answer_is_the_asks_own() {
        let st = json!({ "current": { "id": "r6", "goal": "same words", "active": true,
            "partial": "mine" } });
        assert_eq!(partial_answer_of(&st, "r6").as_deref(), Some("mine"));
        assert_eq!(partial_answer_of(&st, "r7"), None);
    }

    #[test]
    fn context_progress_is_only_this_commands() {
        let ev = |id: &str| ServerMessage::Event {
            topic: "context.progress".to_string(),
            payload: json!({"id": id, "partial": "The screen sh"}),
        };
        assert_eq!(
            context_progress(&ev("c1"), "c1").as_deref(),
            Some("The screen sh")
        );
        assert_eq!(context_progress(&ev("other"), "c1"), None);
        let other_topic = ServerMessage::Event {
            topic: "goal.progress".to_string(),
            payload: json!({"id": "c1", "partial": "x"}),
        };
        assert_eq!(context_progress(&other_topic, "c1"), None);
        let receipt = ServerMessage::Event {
            topic: "context.progress".to_string(),
            payload: json!({"id": "c1", "receipt": "firefox · the window's text, 2.1k chars"}),
        };
        assert_eq!(
            context_receipt(&receipt, "c1").as_deref(),
            Some("firefox · the window's text, 2.1k chars")
        );
        assert_eq!(context_progress(&receipt, "c1"), None);
        assert_eq!(context_receipt(&ev("c1"), "c1"), None);
    }

    #[test]
    fn a_receipt_line_starts_with_the_receipt_and_may_carry_the_anchor() {
        let ev = |payload| ServerMessage::Event {
            topic: "context.progress".to_string(),
            payload,
        };
        let plain = ev(json!({"id": "c1", "receipt": "x"}));
        assert_eq!(receipt_line(&plain, "x"), r#"{"receipt":"x"}"#);
        let anchored = ev(
            json!({"id": "c1", "receipt": "x", "anchor": {"x": 1, "y": 2, "width": 3, "height": 4}}),
        );
        let line = receipt_line(&anchored, "x");
        assert!(line.starts_with(r#"{"receipt":"x","anchor":"#), "{line}");
        let back: serde_json::Value = serde_json::from_str(&line).unwrap();
        assert_eq!(back["anchor"]["height"], 4);
    }

    #[test]
    fn partial_answer_is_only_the_goal_in_flight() {
        let st = serde_json::json!({
            "current": {"goal": "q", "active": true, "partial": "The ans"}
        });
        assert_eq!(partial_answer(&st, "q").as_deref(), Some("The ans"));
        assert_eq!(partial_answer(&st, "other"), None);
        let done = serde_json::json!({
            "current": {"goal": "q", "active": false, "partial": "The ans"}
        });
        assert_eq!(partial_answer(&done, "q"), None);
        let none = serde_json::json!({ "current": {"goal": "q", "active": true} });
        assert_eq!(partial_answer(&none, "q"), None);
    }

    #[test]
    fn wait_matches_only_this_goal_once_it_has_finished() {
        assert!(finished_goal(
            &state("open chromium", false, Some(200)),
            "open chromium",
            100
        )
        .is_some());
        assert!(
            finished_goal(
                &state("open chromium", true, Some(200)),
                "open chromium",
                100
            )
            .is_none(),
            "still running"
        );
        assert!(
            finished_goal(&state("open chromium", false, None), "open chromium", 100).is_none(),
            "not completed"
        );
        assert!(
            finished_goal(
                &state("open chromium", false, Some(50)),
                "open chromium",
                100
            )
            .is_none(),
            "an earlier run"
        );
        assert!(
            finished_goal(&state("open files", false, Some(200)), "open chromium", 100).is_none(),
            "another goal"
        );
        assert!(finished_goal(&json!({ "last_goal": null }), "open chromium", 100).is_none());
    }

    #[test]
    fn region_from_slurp() {
        assert_eq!(
            parse_region("100,-20 640x480"),
            Some(serde_json::json!({ "x": 100, "y": -20, "w": 640, "h": 480 }))
        );
        assert_eq!(parse_region("100,200 0x480"), None);
        assert_eq!(parse_region("100 200 640x480"), None);
        assert_eq!(parse_region(""), None);
    }

    #[tokio::test]
    async fn probe_daemon_checks_token_and_system_info() {
        let missing =
            std::env::temp_dir().join(format!("friday-probe-missing-{}", std::process::id()));
        let (ok, why) = probe_daemon(&missing, None, None).await;
        assert!(!ok);
        assert!(why.unwrap_or_default().contains("no state.json token"));

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap().to_string();
        tokio::spawn(async move {
            let (sock, _) = listener.accept().await.unwrap();
            let mut ws = tokio_tungstenite::accept_async(sock).await.unwrap();
            let welcome = friday_mobile::protocol::encode(&ServerMessage::Welcome {
                session_id: "s1".to_string(),
                requires_auth: false,
                protocol: "1.0".to_string(),
            })
            .unwrap();
            let _ = ws.send(Message::Text(welcome)).await;
            while let Some(Ok(Message::Text(txt))) = ws.next().await {
                if let Ok(ClientMessage::Command { id, method, .. }) =
                    friday_mobile::protocol::decode(&txt)
                {
                    if method == friday_mobile::method::SYSTEM_INFO {
                        let reply =
                            friday_mobile::protocol::encode(&ServerMessage::CommandResult {
                                id,
                                ok: true,
                                result: json!({"memory_total_mb": 8192}),
                            })
                            .unwrap();
                        let _ = ws.send(Message::Text(reply)).await;
                        break;
                    }
                }
            }
        });

        let (ok, why) = probe_daemon(&missing, Some(addr), Some("tok".to_string())).await;
        assert!(ok, "expected reachable, got {why:?}");
        assert!(why.is_none());
    }

    #[test]
    fn context_cmd_wires_not_now_and_pin_task_and_honours_switch() {
        let dir = std::env::temp_dir().join(format!("friday-ctl-ctx-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let ws = dir.join("ws");
        friday_mobile::presence::report(&dir, "kitty", false, false, 5000).unwrap();

        let (code, is_err, msg) = context_cmd_in(
            &dir,
            &ws,
            &["not-now".into(), "app:kitty".into()],
            5001,
            true,
        );
        assert_eq!(code, std::process::ExitCode::SUCCESS);
        assert!(!is_err);
        assert!(msg.contains("hide app:kitty for 2 hours"));

        let (_, _, card) = context_cmd_in(&dir, &ws, &[], 5002, true);
        assert!(!card.contains("kitty"));

        let (code, is_err, msg) = context_cmd_in(
            &dir,
            &ws,
            &["pin-task".into(), "review".into(), "PR".into()],
            5003,
            true,
        );
        assert_eq!(code, std::process::ExitCode::SUCCESS);
        assert!(!is_err);
        assert!(msg.contains("Task pinned to review PR"));

        let (_, _, card) = context_cmd_in(&dir, &ws, &[], 5004, true);
        assert!(card.contains("Task: review PR (source: you pinned it"));

        let (code, _, msg) =
            context_cmd_in(&dir, &ws, &["pin-task".into(), "off".into()], 5005, true);
        assert_eq!(code, std::process::ExitCode::SUCCESS);
        assert_eq!(msg, "Task pin removed.");
        assert_eq!(friday_mobile::context_card::pinned_task(&dir), None);

        let (code, _, msg) = context_cmd_in(&dir, &ws, &[], 5006, false);
        assert_eq!(code, std::process::ExitCode::SUCCESS);
        assert!(msg.contains("context-card"));
    }

    #[test]
    fn decisions_cmd_resolves_project_prints_related_and_honours_switch() {
        let root = std::env::temp_dir().join(format!("friday-ctl-dec-{}", uuid::Uuid::new_v4()));
        let state = root.join("state");
        let ws = root.join("ws");
        let proj = root.join("project-atlas");
        let ambig = root.join("friday");
        std::fs::create_dir_all(&state).unwrap();
        std::fs::create_dir_all(&ws).unwrap();
        std::fs::create_dir_all(&proj).unwrap();
        std::fs::create_dir_all(&ambig).unwrap();

        // Register known folders in answers.md: project-atlas, friday-mobile, friday-desktop.
        let answer = |p: &str| {
            format!("<!-- friday answer -->\n# q\n\n_2026-12-01 10:00_\n\n_project: {p}_\n\nA\n\n---\n\n")
        };
        std::fs::write(
            state.join("answers.md"),
            [
                answer(&proj.to_string_lossy()),
                answer("/c/friday-mobile"),
                answer("/c/friday-desktop"),
            ]
            .concat(),
        )
        .unwrap();

        // Ambiguous folder fails cleanly and writes nothing.
        let (code, is_err, msg) = decisions_cmd_in(
            &state,
            &ws,
            &ambig,
            &["remember".into(), "Use SQLite".into()],
            1_000,
            true,
        );
        assert_ne!(code, std::process::ExitCode::SUCCESS);
        assert!(is_err);
        assert!(msg.contains("Could not resolve"), "{msg}");
        assert!(!friday_mobile::decisions::dir(&state).exists());

        // Current folder resolved unambiguously via project.rs.
        let (code, is_err, msg) = decisions_cmd_in(
            &state,
            &ws,
            &proj,
            &["remember".into(), "Use SQLite for caching".into()],
            1_000,
            true,
        );
        assert_eq!(code, std::process::ExitCode::SUCCESS);
        assert!(!is_err);
        assert!(msg.contains("project-atlas"), "{msg}");
        assert!(msg.contains("Use SQLite for caching"), "{msg}");

        // Second decision sharing a significant word prints the related active decision
        // and does not auto-supersede.
        let (code, is_err, msg) = decisions_cmd_in(
            &state,
            &ws,
            &proj,
            &["remember".into(), "Enable SQLite WAL mode".into()],
            1_100,
            true,
        );
        assert_eq!(code, std::process::ExitCode::SUCCESS);
        assert!(!is_err);
        assert!(
            msg.contains("Related active decisions in project-atlas"),
            "{msg}"
        );
        assert!(msg.contains("d-1"), "{msg}");

        let (code, _, listed) = decisions_cmd_in(&state, &ws, &proj, &["list".into()], 1_200, true);
        assert_eq!(code, std::process::ExitCode::SUCCESS);
        assert!(listed.contains("d-1") && listed.contains("d-2"), "{listed}");

        // Explicit --supersedes supersedes d-1; revoke hides d-2.
        let (code, _, msg) = decisions_cmd_in(
            &state,
            &ws,
            &proj,
            &[
                "remember".into(),
                "Switch caching to Postgres".into(),
                "--supersedes".into(),
                "d-1".into(),
            ],
            1_300,
            true,
        );
        assert_eq!(code, std::process::ExitCode::SUCCESS);
        assert!(msg.contains("supersedes d-1"), "{msg}");

        let (code, _, listed_all) = decisions_cmd_in(
            &state,
            &ws,
            &proj,
            &["list".into(), "--all".into()],
            1_400,
            true,
        );
        assert_eq!(code, std::process::ExitCode::SUCCESS);
        assert!(listed_all.contains("superseded by d-3"), "{listed_all}");

        let (code, _, rev_msg) = decisions_cmd_in(
            &state,
            &ws,
            &proj,
            &["revoke".into(), "d-2".into()],
            1_500,
            true,
        );
        assert_eq!(code, std::process::ExitCode::SUCCESS);
        assert!(rev_msg.contains("Revoked d-2"), "{rev_msg}");

        // Switch off says so and writes nothing.
        let (code, is_err, off_msg) = decisions_cmd_in(
            &state,
            &ws,
            &proj,
            &["remember".into(), "Never saved".into()],
            1_600,
            false,
        );
        assert_eq!(code, std::process::ExitCode::SUCCESS);
        assert!(!is_err);
        assert!(off_msg.contains("decisions"), "{off_msg}");
        let (code, _, off_list) =
            decisions_cmd_in(&state, &ws, &proj, &["list".into()], 1_600, false);
        assert_eq!(code, std::process::ExitCode::SUCCESS);
        assert!(off_list.contains("decisions"), "{off_list}");

        let pid = friday_mobile::decisions::project_id(&proj).unwrap();
        let active =
            friday_mobile::decisions::list_if_enabled(&state, &pid, false, 1_700, true).unwrap();
        assert_eq!(active.len(), 1);
        assert_eq!(active[0].id, "d-3");

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn project_view_cmd_resolves_project_errors_when_ambiguous_and_honours_switch() {
        let root = std::env::temp_dir().join(format!("friday-ctl-pv-{}", uuid::Uuid::new_v4()));
        let state = root.join("state");
        let ws = root.join("ws");
        let proj = root.join("project-atlas");
        let ambig = root.join("friday");
        std::fs::create_dir_all(&state).unwrap();
        std::fs::create_dir_all(&ws).unwrap();
        std::fs::create_dir_all(&proj).unwrap();
        std::fs::create_dir_all(&ambig).unwrap();

        let answer = |p: &str| {
            format!("<!-- friday answer -->\n# q\n\n_2026-12-01 10:00_\n\n_project: {p}_\n\nA\n\n---\n\n")
        };
        std::fs::write(
            state.join("answers.md"),
            [
                answer(&proj.to_string_lossy()),
                answer("/c/friday-mobile"),
                answer("/c/friday-desktop"),
            ]
            .concat(),
        )
        .unwrap();

        let (code, is_err, msg) =
            project_cmd_in(&state, &ws, &ambig, &["view".into()], 1_000, true);
        assert_ne!(code, std::process::ExitCode::SUCCESS);
        assert!(is_err);
        assert!(msg.contains("Could not resolve"), "{msg}");

        let (code, is_err, msg) = project_cmd_in(
            &state,
            &ws,
            &root,
            &[
                "view".into(),
                "--project".into(),
                proj.to_string_lossy().into_owned(),
            ],
            1_000,
            true,
        );
        assert_eq!(code, std::process::ExitCode::SUCCESS);
        assert!(!is_err);
        assert!(msg.contains("Project: project-atlas"), "{msg}");
        assert!(msg.contains("[answers.md,"), "{msg}");
        assert!(msg.contains("(none recorded in git)"), "{msg}");

        let (code, is_err, off_msg) =
            project_cmd_in(&state, &ws, &proj, &["view".into()], 1_000, false);
        assert_eq!(code, std::process::ExitCode::SUCCESS);
        assert!(!is_err);
        assert!(off_msg.contains("decisions"), "{off_msg}");

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn decisions_suggest_is_dry_run_and_accept_dismiss_wire_through_journal() {
        let root = std::env::temp_dir().join(format!("friday-ctl-dc-{}", uuid::Uuid::new_v4()));
        let state = root.join("state");
        let ws = root.join("ws");
        let proj = root.join("project-atlas");
        let ambig = root.join("unknown");
        std::fs::create_dir_all(&state).unwrap();
        std::fs::create_dir_all(&ws).unwrap();
        std::fs::create_dir_all(&proj).unwrap();
        std::fs::create_dir_all(&ambig).unwrap();

        let answer = format!(
            "<!-- friday answer -->\n# q\n\n_2026-12-01 10:00_\n\n_project: {}_\n\nA\n\n---\n\n",
            proj.display()
        );
        std::fs::write(state.join("answers.md"), answer).unwrap();

        // Dry-run suggest prints candidate without writing any state file.
        let (code, is_err, msg) = decisions_cmd_with(
            &state,
            &ws,
            &proj,
            &[
                "suggest".into(),
                "We'll go with SQLite for local state.".into(),
            ],
            1_000,
            true,
            true,
            false,
            "sess-1",
        );
        assert_eq!(code, std::process::ExitCode::SUCCESS);
        assert!(!is_err);
        assert_eq!(msg, "We'll go with SQLite for local state.");
        assert!(!friday_mobile::decision_cards::file(&state).exists());
        assert!(!friday_mobile::interrupt_budget::file(&state).exists());
        assert!(!friday_mobile::decisions::dir(&state).exists());

        // Unresolved project, switch off, private mode -> prints nothing.
        let (_, _, none_ambig) = decisions_cmd_with(
            &state,
            &ws,
            &ambig,
            &["suggest".into(), "We'll go with SQLite.".into()],
            1_000,
            true,
            true,
            false,
            "sess-1",
        );
        assert!(none_ambig.is_empty());

        let (_, _, none_off) = decisions_cmd_with(
            &state,
            &ws,
            &proj,
            &["suggest".into(), "We'll go with SQLite.".into()],
            1_000,
            true,
            false,
            false,
            "sess-1",
        );
        assert!(none_off.is_empty());

        let (_, _, none_priv) = decisions_cmd_with(
            &state,
            &ws,
            &proj,
            &["suggest".into(), "We'll go with SQLite.".into()],
            1_000,
            true,
            true,
            true,
            "sess-1",
        );
        assert!(none_priv.is_empty());

        // Stage candidate via offer_if_enabled, then accept via CLI with provenance.
        let cand = friday_mobile::decision_cards::offer_if_enabled(
            &state,
            &ws,
            Some(&proj),
            None,
            "We'll go with SQLite for local state.",
            Some("goal-77"),
            "sess-1",
            false,
            1_000,
            true,
            true,
        )
        .unwrap();

        let (code, is_err, msg) = decisions_cmd_with(
            &state,
            &ws,
            &proj,
            &["accept".into(), cand.id.clone()],
            1_010,
            true,
            true,
            false,
            "sess-1",
        );
        assert_eq!(code, std::process::ExitCode::SUCCESS);
        assert!(!is_err);
        assert!(msg.contains("Remembered d-1 for project-atlas:"), "{msg}");

        // Idempotent repeat accept.
        let (code, is_err, msg2) = decisions_cmd_with(
            &state,
            &ws,
            &proj,
            &["accept".into(), cand.id.clone()],
            1_020,
            true,
            true,
            false,
            "sess-1",
        );
        assert_eq!(code, std::process::ExitCode::SUCCESS);
        assert!(!is_err);
        assert!(msg2.contains("Already remembered d-1"), "{msg2}");

        let pid = friday_mobile::decisions::project_id(&proj).unwrap();
        let active =
            friday_mobile::decisions::list_if_enabled(&state, &pid, false, 1_030, true).unwrap();
        assert_eq!(active.len(), 1);
        assert_eq!(active[0].provenance, "ask:goal-77");

        // Stage second candidate after cooldown, dismiss via CLI, and verify suppression.
        let cand2 = friday_mobile::decision_cards::offer_if_enabled(
            &state,
            &ws,
            Some(&proj),
            None,
            "Let's go with Quickshell.",
            Some("goal-88"),
            "sess-2",
            false,
            1_000 + friday_mobile::decision_cards::COOLDOWN_SECS,
            true,
            true,
        )
        .unwrap();
        let (code, is_err, dmsg) = decisions_cmd_with(
            &state,
            &ws,
            &proj,
            &["dismiss".into(), cand2.id.clone()],
            5_000,
            true,
            true,
            false,
            "sess-2",
        );
        assert_eq!(code, std::process::ExitCode::SUCCESS);
        assert!(!is_err);
        assert!(dmsg.contains("Dismissed"), "{dmsg}");

        let (_, _, suppressed) = decisions_cmd_with(
            &state,
            &ws,
            &proj,
            &["suggest".into(), "Let's go with Quickshell.".into()],
            10_000,
            true,
            true,
            false,
            "sess-3",
        );
        assert!(suppressed.is_empty());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn free_models_train_cmd_handles_unset_yes_no_status_and_idempotency() {
        use friday_intelligence::{
            free_training_choice_in, FreeTrainingChoice, FREE_TRAINING_ASKED_MARKER,
            FREE_TRAINING_DISCLAIMER, FREE_TRAINING_SWITCH,
        };
        let cfg = std::env::temp_dir().join(format!("friday-ctl-fmt-{}", uuid::Uuid::new_v4()));
        let _ = std::fs::remove_dir_all(&cfg);
        std::fs::create_dir_all(&cfg).unwrap();

        // Status when unset prints unset + disclaimer.
        let (code, is_err, msg) =
            super::free_models_train_cmd_in(&cfg, "", &["status".to_string()]);
        assert_eq!(code, std::process::ExitCode::SUCCESS);
        assert!(!is_err);
        assert!(msg.contains("unset"), "{msg}");
        assert!(msg.contains(FREE_TRAINING_DISCLAIMER), "{msg}");
        assert_eq!(
            free_training_choice_in(Some(&cfg), ""),
            FreeTrainingChoice::Unset
        );

        // Set yes (idempotent) prints yes + disclaimer and persists.
        for _ in 0..2 {
            let (code, is_err, msg) =
                super::free_models_train_cmd_in(&cfg, "", &["yes".to_string()]);
            assert_eq!(code, std::process::ExitCode::SUCCESS);
            assert!(!is_err);
            assert!(msg.contains("yes"), "{msg}");
            assert!(msg.contains(FREE_TRAINING_DISCLAIMER), "{msg}");
        }
        assert_eq!(
            free_training_choice_in(Some(&cfg), ""),
            FreeTrainingChoice::Yes
        );
        assert!(cfg.join(FREE_TRAINING_SWITCH).is_file());
        assert!(cfg.join(FREE_TRAINING_ASKED_MARKER).is_file());

        // Set no (idempotent) removes flag, keeps asked marker (distinct from unset).
        for _ in 0..2 {
            let (code, is_err, msg) =
                super::free_models_train_cmd_in(&cfg, "", &["no".to_string()]);
            assert_eq!(code, std::process::ExitCode::SUCCESS);
            assert!(!is_err);
            assert!(msg.contains("no"), "{msg}");
        }
        assert_eq!(
            free_training_choice_in(Some(&cfg), ""),
            FreeTrainingChoice::No
        );
        assert!(!cfg.join(FREE_TRAINING_SWITCH).exists());
        assert!(cfg.join(FREE_TRAINING_ASKED_MARKER).is_file());

        // Status after no still prints disclaimer.
        let (code, is_err, msg) = super::free_models_train_cmd_in(&cfg, "", &[]);
        assert_eq!(code, std::process::ExitCode::SUCCESS);
        assert!(!is_err);
        assert!(msg.contains("no"), "{msg}");
        assert!(msg.contains(FREE_TRAINING_DISCLAIMER), "{msg}");

        // Disclaimer subcommand prints only the shared constant.
        let (code, is_err, msg) =
            super::free_models_train_cmd_in(&cfg, "", &["disclaimer".to_string()]);
        assert_eq!(code, std::process::ExitCode::SUCCESS);
        assert!(!is_err);
        assert_eq!(msg, FREE_TRAINING_DISCLAIMER);

        // Invalid subcommand returns usage error.
        let (code, is_err, msg) = super::free_models_train_cmd_in(&cfg, "", &["maybe".to_string()]);
        assert_eq!(code, std::process::ExitCode::from(2));
        assert!(is_err);
        assert!(msg.contains("usage:"), "{msg}");

        let _ = std::fs::remove_dir_all(&cfg);
    }
}
