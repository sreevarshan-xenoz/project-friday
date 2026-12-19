//! `friday-ctl check [--json]`: a short, cross-platform check of whether FRIDAY
//! is set up to work (daemon, AI, desktop/host, voice, and state folder).

use std::collections::HashMap;
use std::path::Path;

use serde::Serialize;

/// Outcome of probing the desktop/host part on this platform.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DesktopProbe {
    Reachable,
    NotChecked,
    Unreachable(String),
}

/// Outcome of checking the voice engine against the `speak` flag.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VoiceProbe {
    Off,
    Ready(String),
    NotInstalled,
}

/// What the music player riff is doing, for the Windows check (Linux's
/// `friday doctor` has its own line for it).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RiffProbe {
    Off,
    Running,
    NotRunning,
}

/// Inputs gathered from the environment/daemon/filesystem before pure evaluation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckInput {
    pub windows: bool,
    pub daemon_reachable: bool,
    /// The panic switch is on: an unreachable daemon is the point, not a fault.
    pub panic: bool,
    pub key_providers: Vec<String>,
    pub local_models: Vec<String>,
    pub private_mode: bool,
    pub free_default_available: bool,
    pub desktop: DesktopProbe,
    pub voice: VoiceProbe,
    pub state_writable: bool,
    /// `Some` adds a `riff` row (the Windows check); `None` leaves it out.
    pub riff: Option<RiffProbe>,
}

/// One row of `friday-ctl check` output.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CheckItem {
    pub name: &'static str,
    pub status: &'static str,
    pub ok: bool,
    pub hint: String,
}

/// Evaluates all five setup checks without touching the network or disk.
pub fn evaluate(input: &CheckInput) -> Vec<CheckItem> {
    let daemon = if input.daemon_reachable {
        CheckItem {
            name: "daemon",
            status: "ok",
            ok: true,
            hint: "Daemon is reachable.".to_string(),
        }
    } else if input.panic {
        CheckItem {
            name: "daemon",
            status: "stopped",
            ok: false,
            hint: crate::hard_switches::stopped_by_panic_text().to_string(),
        }
    } else {
        let fix = if input.windows {
            "Daemon is not reachable; start FRIDAY from the Start menu or tray icon."
        } else {
            "Daemon is not reachable; start it with: friday daemon start."
        };
        CheckItem {
            name: "daemon",
            status: "needs attention",
            ok: false,
            hint: fix.to_string(),
        }
    };

    let ai = evaluate_ai(input);

    let desktop = match &input.desktop {
        DesktopProbe::Reachable => CheckItem {
            name: "desktop",
            status: "ok",
            ok: true,
            hint: if input.windows {
                "Windows desktop host is reachable.".to_string()
            } else {
                "Desktop session variables are set.".to_string()
            },
        },
        DesktopProbe::NotChecked => CheckItem {
            name: "desktop",
            status: "not checked",
            ok: true,
            hint: "not checked (no graphical session variables in this shell).".to_string(),
        },
        DesktopProbe::Unreachable(fix) => CheckItem {
            name: "desktop",
            status: "needs attention",
            ok: false,
            hint: fix.clone(),
        },
    };

    let voice = match &input.voice {
        VoiceProbe::Off => CheckItem {
            name: "voice",
            status: "ok",
            ok: true,
            hint: "voice is off.".to_string(),
        },
        VoiceProbe::Ready(kind) => CheckItem {
            name: "voice",
            status: "ok",
            ok: true,
            hint: format!("Voice engine is ready ({kind})."),
        },
        VoiceProbe::NotInstalled => CheckItem {
            name: "voice",
            status: "needs attention",
            ok: false,
            hint: if input.windows {
                "Voice is on, but no voice is installed; set it up in Settings -> Voice."
                    .to_string()
            } else {
                "Voice is on, but no voice engine is installed; run: friday voice speak setup."
                    .to_string()
            },
        },
    };

    let state = if input.state_writable {
        CheckItem {
            name: "state",
            status: "ok",
            ok: true,
            hint: "State folder is writable.".to_string(),
        }
    } else {
        CheckItem {
            name: "state",
            status: "needs attention",
            ok: false,
            hint: "State folder is not writable; check folder permissions or free disk space."
                .to_string(),
        }
    };

    let mut items = vec![daemon, ai, desktop, voice, state];
    // riff not running is not a problem: the media keys still work.
    if let Some(probe) = input.riff {
        let hint = match probe {
            RiffProbe::Off => "riff control is off (friday feature riff-control on).",
            RiffProbe::Running => "riff is running (friday-ctl riff now).",
            RiffProbe::NotRunning => {
                "riff isn't running; FRIDAY uses the media keys of the app that is playing until you start it."
            }
        };
        items.push(CheckItem {
            name: "riff",
            status: "ok",
            ok: true,
            hint: hint.to_string(),
        });
    }
    items
}

fn evaluate_ai(input: &CheckInput) -> CheckItem {
    let key_flag = if input.key_providers.is_empty() {
        "no"
    } else {
        "yes"
    };
    if !input.private_mode && !input.key_providers.is_empty() {
        return CheckItem {
            name: "ai",
            status: "ok",
            ok: true,
            hint: format!(
                "a key is set: {key_flag} ({}).",
                input.key_providers.join(", ")
            ),
        };
    }
    if !input.local_models.is_empty() {
        return CheckItem {
            name: "ai",
            status: "ok",
            ok: true,
            hint: format!(
                "a key is set: {key_flag}; local model ready ({}).",
                input.local_models.join(", ")
            ),
        };
    }
    if input.private_mode {
        let fix = if input.windows {
            "private mode is on with no local model, so set up one in Settings -> Local AI."
        } else {
            "private mode is on with no local model, so install one with: friday local-ai setup."
        };
        return CheckItem {
            name: "ai",
            status: "needs attention",
            ok: false,
            hint: format!("a key is set: {key_flag}; {fix}"),
        };
    }
    if input.free_default_available {
        let free = crate::provider_status::display_name("opencode");
        return CheckItem {
            name: "ai",
            status: "ok",
            ok: true,
            hint: format!("a key is set: {key_flag}; free default available ({free})."),
        };
    }
    let fix = if input.windows {
        "no AI provider is available, so add a key or local model in Settings."
    } else {
        "no AI provider is available, so run: friday setup-ai."
    };
    CheckItem {
        name: "ai",
        status: "needs attention",
        ok: false,
        hint: format!("a key is set: {key_flag}; {fix}"),
    }
}

/// Returns `true` when no item needs attention (`"not checked"` does not fail).
pub fn all_ok(items: &[CheckItem]) -> bool {
    items.iter().all(|i| i.ok)
}

/// Formats check items as one line per item.
pub fn format_text(items: &[CheckItem]) -> String {
    items
        .iter()
        .map(|i| format!("{}: {} - {}", i.name, i.status, i.hint))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Formats check items as a JSON array.
pub fn format_json(items: &[CheckItem]) -> String {
    serde_json::to_string(items).unwrap_or_else(|_| "[]".to_string())
}

/// The FRIDAY programs whose memory a hardware pass reports.
const PASS_PROGRAMS: [&str; 4] = [
    "friday-linux-daemon",
    "friday-daemon",
    "friday-tray",
    "quickshell",
];

/// Which of `PASS_PROGRAMS` a process is (`friday-tray.exe` on Windows; Linux
/// cuts a process name to 15 characters, so `friday-linux-da` is the daemon).
pub fn pass_program(process: &str) -> Option<&'static str> {
    let n = process.to_lowercase();
    let n = n.trim_end_matches(".exe");
    PASS_PROGRAMS
        .into_iter()
        .find(|p| *p == n || (n.len() == 15 && p.starts_with(n)))
}

/// One row per FRIDAY program from a process list of (name, is a thread of
/// another process, resident bytes). On Linux the list holds every thread as
/// well as every process and a thread shares its process's memory, so threads
/// are left out: each process is counted, and its memory added, once.
pub fn pass_rows(
    procs: impl IntoIterator<Item = (String, bool, u64)>,
) -> Vec<(&'static str, usize, u64)> {
    let mut rows: Vec<(&'static str, usize, u64)> = Vec::new();
    for (name, is_thread, bytes) in procs {
        if is_thread {
            continue;
        }
        let Some(program) = pass_program(&name) else {
            continue;
        };
        let mb = bytes / 1_048_576;
        match rows.iter_mut().find(|(n, _, _)| *n == program) {
            Some(row) => {
                row.1 += 1;
                row.2 += mb;
            }
            None => rows.push((program, 1, mb)),
        }
    }
    rows.sort();
    rows
}

/// What `friday-ctl check --pass` adds after the check, to paste back from a
/// real-hardware pass: counts, sizes and versions only. `hardware` is
/// `local_ai::Hardware::lines()`; `programs` holds each program's name,
/// process count and memory in MB. No names, ids, paths or addresses.
pub fn format_pass(
    version: &str,
    os: &str,
    hardware: &str,
    battery: bool,
    programs: &[(&str, usize, u64)],
) -> String {
    let mut out = format!(
        "\n== Hardware pass (counts and versions only) ==\nfriday-ctl: {version}\nos: {os}\n{hardware}battery: {}\n",
        if battery { "present" } else { "none" }
    );
    if programs.is_empty() {
        out.push_str("running: none of the FRIDAY programs\n");
    }
    for (name, n, mb) in programs {
        out.push_str(&format!("{name}: {n} process, {mb} MB\n"));
    }
    out
}

/// Cheap Linux desktop/portal session check from environment variables.
pub fn linux_desktop_probe(env: &HashMap<String, String>) -> DesktopProbe {
    let has = |k: &str| env.get(k).is_some_and(|v| !v.trim().is_empty());
    let has_session = has("HYPRLAND_INSTANCE_SIGNATURE")
        || has("NIRI_SOCKET")
        || has("WAYLAND_DISPLAY")
        || has("DISPLAY");
    if !has_session {
        return DesktopProbe::NotChecked;
    }
    if has("DBUS_SESSION_BUS_ADDRESS") {
        DesktopProbe::Reachable
    } else {
        DesktopProbe::Unreachable(
            "Desktop session bus variable is missing; sign in to a graphical session.".to_string(),
        )
    }
}

/// Checks whether `dir` exists (or can be created) and accepts a write probe.
pub fn is_dir_writable(dir: &Path) -> bool {
    if std::fs::create_dir_all(dir).is_err() {
        return false;
    }
    let probe = dir.join(format!(".friday-check-{}", std::process::id()));
    let ok = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .open(&probe)
        .is_ok();
    let _ = std::fs::remove_file(&probe);
    ok
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base_ok() -> CheckInput {
        CheckInput {
            windows: false,
            daemon_reachable: true,
            panic: false,
            key_providers: vec!["Groq".to_string()],
            local_models: vec![],
            private_mode: false,
            free_default_available: true,
            desktop: DesktopProbe::Reachable,
            voice: VoiceProbe::Off,
            state_writable: true,
            riff: None,
        }
    }

    #[test]
    fn an_unreachable_daemon_under_panic_says_panic_not_start_friday() {
        let mut input = base_ok();
        input.daemon_reachable = false;
        input.panic = true;
        let daemon = &evaluate(&input)[0];
        assert!(!daemon.ok);
        assert!(daemon.hint.contains("panic"), "{}", daemon.hint);
        assert!(!daemon.hint.contains("start FRIDAY"), "{}", daemon.hint);
        input.panic = false;
        assert!(evaluate(&input)[0].hint.contains("not reachable"));
    }

    #[test]
    fn all_ok_passes_and_formats_five_lines() {
        let items = evaluate(&base_ok());
        assert_eq!(items.len(), 5);
        assert!(all_ok(&items));
        let text = format_text(&items);
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 5, "{text}");
        assert!(text.contains("daemon: ok"), "{text}");
        assert!(text.contains("a key is set: yes (Groq)"), "{text}");
        assert!(text.contains("voice is off"), "{text}");
        assert!(text.contains("state: ok"), "{text}");
    }

    #[test]
    fn a_riff_row_is_added_only_when_asked_for_and_never_fails_the_check() {
        let mut input = base_ok();
        for (probe, want) in [
            (RiffProbe::Running, "riff is running"),
            (RiffProbe::NotRunning, "riff isn't running"),
            (RiffProbe::Off, "riff control is off"),
        ] {
            input.riff = Some(probe);
            let items = evaluate(&input);
            assert_eq!(items.len(), 6);
            assert_eq!(items[5].name, "riff");
            assert!(items[5].ok && all_ok(&items));
            assert!(items[5].hint.contains(want), "{}", items[5].hint);
        }
    }

    #[test]
    fn the_pass_rows_count_each_process_once_and_never_its_threads() {
        // What Linux lists for one shell: the process and four threads that
        // share its memory (about 860 MB), plus a daemon and one thread.
        let mb = 1_048_576u64;
        let rows = pass_rows([
            ("quickshell".to_string(), false, 860 * mb),
            ("quickshell".to_string(), true, 860 * mb),
            ("quickshell".to_string(), true, 860 * mb),
            ("QDBusConnection".to_string(), true, 860 * mb),
            ("quickshell".to_string(), true, 860 * mb),
            ("friday-linux-da".to_string(), false, 49 * mb),
            ("friday-linux-da".to_string(), true, 49 * mb),
            ("firefox".to_string(), false, 500 * mb),
        ]);
        assert_eq!(
            rows,
            vec![("friday-linux-daemon", 1, 49), ("quickshell", 1, 860)]
        );
        // Two real processes of one program are two rows' worth, summed.
        let two = pass_rows([
            ("friday-tray.exe".to_string(), false, 10 * mb),
            ("friday-tray.exe".to_string(), false, 20 * mb),
        ]);
        assert_eq!(two, vec![("friday-tray", 2, 30)]);
    }

    #[test]
    fn the_pass_block_is_counts_and_versions_and_names_each_friday_program() {
        let hw = "ram_mb=16000\ngpu=nvidia\ngpu_discrete=yes\nvram_mb=8192\ncpu_threads=16\navx2=yes\ndisk_free_mb=90000\n";
        let out = format_pass(
            "0.29.0",
            "Windows 11 (26100)",
            hw,
            true,
            &[("friday-daemon", 1, 85), ("friday-tray", 1, 140)],
        );
        assert!(out.contains("== Hardware pass (counts and versions only) =="));
        assert!(out.contains("friday-ctl: 0.29.0\nos: Windows 11 (26100)\nram_mb=16000\n"));
        assert!(out.contains("vram_mb=8192\n"));
        assert!(out.contains("battery: present\n"));
        assert!(out.contains("friday-tray: 1 process, 140 MB\n"));
        let none = format_pass("0.29.0", "Arch Linux", hw, false, &[]);
        assert!(none.contains("battery: none\n"));
        assert!(none.contains("running: none of the FRIDAY programs"));
    }

    #[test]
    fn only_friday_programs_are_picked_from_the_process_list() {
        assert_eq!(pass_program("friday-tray.exe"), Some("friday-tray"));
        assert_eq!(pass_program("Friday-Daemon.EXE"), Some("friday-daemon"));
        assert_eq!(pass_program("quickshell"), Some("quickshell"));
        // Linux cuts the name to 15 characters.
        assert_eq!(pass_program("friday-linux-da"), Some("friday-linux-daemon"));
        // Something else, or merely alike, is not counted.
        assert_eq!(pass_program("friday-ctl"), None);
        assert_eq!(pass_program("firefox"), None);
        assert_eq!(pass_program("friday-"), None);
        assert_eq!(pass_program(""), None);
    }

    #[test]
    fn one_failing_item_marks_all_ok_false_with_plain_fix() {
        let mut input = base_ok();
        input.daemon_reachable = false;
        let items = evaluate(&input);
        assert!(!all_ok(&items));
        assert!(!items[0].ok);
        assert_eq!(items[0].status, "needs attention");
        assert!(items[0].hint.contains("friday daemon start"));
        assert!(items[1..].iter().all(|i| i.ok));
    }

    #[test]
    fn json_shape_has_names_ok_booleans_and_one_line_hints() {
        let items = evaluate(&base_ok());
        let json = format_json(&items);
        let parsed: serde_json::Value = serde_json::from_str(&json).unwrap();
        let arr = parsed.as_array().unwrap();
        assert_eq!(arr.len(), 5);
        for item in arr {
            assert!(item["name"].is_string());
            assert!(item["status"].is_string());
            assert!(item["ok"].is_boolean());
            let hint = item["hint"].as_str().unwrap();
            assert!(!hint.is_empty() && !hint.contains('\n'));
        }
        assert_eq!(arr[0]["name"], "daemon");
        assert_eq!(arr[0]["ok"], true);
    }

    #[test]
    fn no_secrets_appear_in_output_when_a_fake_key_is_planted() {
        let fake_key = "gsk_fake_canary_secret_987654321";
        let mut env = HashMap::new();
        env.insert("GROQ_API_KEY".to_string(), fake_key.to_string());
        env.insert(
            "OPENROUTER_API_KEY".to_string(),
            "sk-or-fake-canary-12345".to_string(),
        );
        let providers = crate::provider_status::configured_key_providers(&env);
        let mut input = base_ok();
        input.key_providers = providers;
        let items = evaluate(&input);
        let text = format_text(&items);
        let json = format_json(&items);
        assert!(text.contains("a key is set: yes"));
        assert!(text.contains("Groq") && text.contains("OpenRouter"));
        assert!(!text.contains(fake_key), "{text}");
        assert!(!json.contains(fake_key), "{json}");
        assert!(!text.contains("sk-or-fake-canary-12345"), "{text}");
        assert!(!json.contains("sk-or-fake-canary-12345"), "{json}");
    }

    #[test]
    fn not_checked_handling_does_not_fail_overall_check() {
        let mut input = base_ok();
        input.desktop = linux_desktop_probe(&HashMap::new());
        assert_eq!(input.desktop, DesktopProbe::NotChecked);
        let items = evaluate(&input);
        assert!(all_ok(&items));
        assert_eq!(items[2].name, "desktop");
        assert_eq!(items[2].status, "not checked");
        assert!(items[2].ok);
        assert!(items[2].hint.contains("not checked"));
        let text = format_text(&items);
        assert!(text.contains("desktop: not checked"), "{text}");
    }

    #[test]
    fn voice_on_without_engine_needs_attention() {
        let mut input = base_ok();
        input.voice = VoiceProbe::NotInstalled;
        let items = evaluate(&input);
        assert!(!all_ok(&items));
        assert_eq!(items[3].name, "voice");
        assert_eq!(items[3].status, "needs attention");
        assert!(!items[3].ok);
    }

    #[test]
    fn private_mode_without_local_model_needs_attention() {
        let mut input = base_ok();
        input.private_mode = true;
        input.local_models = vec![];
        let items = evaluate(&input);
        assert!(!all_ok(&items));
        assert_eq!(items[1].status, "needs attention");
        assert!(items[1].hint.contains("a key is set: yes"));
    }

    #[test]
    fn free_default_works_when_no_key_is_set() {
        let mut input = base_ok();
        input.key_providers = vec![];
        let items = evaluate(&input);
        assert!(all_ok(&items));
        assert!(items[1].hint.contains("a key is set: no"));
        assert!(items[1].hint.contains("OpenCode Zen"));
    }
}
