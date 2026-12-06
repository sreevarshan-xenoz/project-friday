//! `friday-ctl panic drill [--json]`: a dry run of the panic switch that
//! reports what would stop right now and whether each part is reachable,
//! without stopping or changing anything.
//!
//! Outputs counts and kinds only — never commands, paths, titles, goal text,
//! or agent run IDs.

use std::path::Path;

use serde::Serialize;

/// Outcome of probing the Windows desktop host (`friday-windows-host`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DesktopHostProbe {
    Reachable,
    Unreachable(String),
}

/// Pure inputs gathered from the daemon, state files, and platform probes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PanicDrillInput {
    pub daemon_reachable: bool,
    pub daemon_why: Option<String>,
    pub daemon_running: bool,
    pub active_goals: usize,
    pub active_agent_runs: usize,
    pub active_missions: usize,
    pub active_standing_tasks: usize,
    pub voice_listening: bool,
    pub voice_speaking: bool,
    pub desktop_host: Option<DesktopHostProbe>,
}

/// One target row in the panic drill report.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PanicTarget {
    pub kind: &'static str,
    pub summary: String,
    pub ok: bool,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub why: String,
}

/// Complete panic drill result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PanicDrillReport {
    pub ok: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub turned_off: bool,
    pub verdict: String,
    pub targets: Vec<PanicTarget>,
}

/// Result when the `panic-drill` feature switch is off.
pub fn turned_off() -> PanicDrillReport {
    PanicDrillReport {
        ok: true,
        turned_off: true,
        verdict: "The panic drill is turned off (friday feature panic-drill on).".to_string(),
        targets: Vec::new(),
    }
}

/// Evaluates all panic drill targets without touching disk or network.
pub fn evaluate(input: &PanicDrillInput) -> PanicDrillReport {
    let daemon_why = input
        .daemon_why
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("daemon is not reachable");

    let daemon = if !input.daemon_reachable {
        PanicTarget {
            kind: "daemon",
            summary: format!("daemon: unreachable ({daemon_why})"),
            ok: false,
            why: daemon_why.to_string(),
        }
    } else if input.daemon_running {
        PanicTarget {
            kind: "daemon",
            summary: "daemon: would stop".to_string(),
            ok: true,
            why: String::new(),
        }
    } else {
        PanicTarget {
            kind: "daemon",
            summary: "daemon: not running".to_string(),
            ok: true,
            why: String::new(),
        }
    };

    let count_target = |kind: &'static str, count: usize| {
        if !input.daemon_reachable {
            PanicTarget {
                kind,
                summary: format!("{kind}: unreachable ({daemon_why})"),
                ok: false,
                why: daemon_why.to_string(),
            }
        } else if count > 0 {
            PanicTarget {
                kind,
                summary: format!("{kind}: {count} would stop"),
                ok: true,
                why: String::new(),
            }
        } else {
            PanicTarget {
                kind,
                summary: format!("{kind}: none running"),
                ok: true,
                why: String::new(),
            }
        }
    };

    let voice_summary = match (input.voice_listening, input.voice_speaking) {
        (true, true) => "voice: would stop listening and speaking",
        (true, false) => "voice: would stop listening",
        (false, true) => "voice: would stop speaking",
        (false, false) => "voice: none running",
    };

    let mut targets = vec![
        daemon,
        count_target("goals", input.active_goals),
        count_target("agent runs", input.active_agent_runs),
        count_target("missions", input.active_missions),
        count_target("standing tasks", input.active_standing_tasks),
        PanicTarget {
            kind: "voice",
            summary: voice_summary.to_string(),
            ok: true,
            why: String::new(),
        },
    ];

    if let Some(host) = &input.desktop_host {
        let target = match host {
            DesktopHostProbe::Reachable => PanicTarget {
                kind: "desktop host",
                summary: "desktop host: reachable".to_string(),
                ok: true,
                why: String::new(),
            },
            DesktopHostProbe::Unreachable(why) => PanicTarget {
                kind: "desktop host",
                summary: format!("desktop host: unreachable ({why})"),
                ok: false,
                why: why.clone(),
            },
        };
        targets.push(target);
    }

    let (ok, verdict) = match targets.iter().find(|t| !t.ok) {
        Some(bad) => (false, format!("could not reach {}: {}", bad.kind, bad.why)),
        None => (
            true,
            "the kill switch would reach everything it should".to_string(),
        ),
    };

    PanicDrillReport {
        ok,
        turned_off: false,
        verdict,
        targets,
    }
}

/// Formats the panic drill report as plain lines matching `friday panic drill`.
pub fn format_text(report: &PanicDrillReport) -> String {
    if report.turned_off {
        return report.verdict.clone();
    }
    let mut lines: Vec<&str> = report.targets.iter().map(|t| t.summary.as_str()).collect();
    lines.push(report.verdict.as_str());
    lines.join("\n")
}

/// Formats the panic drill report as JSON.
pub fn format_json(report: &PanicDrillReport) -> String {
    serde_json::to_string(report).unwrap_or_else(|_| "{}".to_string())
}

/// Counts active goals from `state.json` (0 or 1; read-only).
pub fn count_active_goals(state_path: &Path) -> usize {
    let Ok(text) = std::fs::read_to_string(state_path) else {
        return 0;
    };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) else {
        return 0;
    };
    usize::from(
        v.get("current")
            .and_then(|c| c.get("active"))
            .and_then(|a| a.as_bool())
            == Some(true),
    )
}

/// Counts active agent runs (`running`, `queued`, `waiting_for_you`) from
/// `agents/r*.json` without reading or returning task/request strings.
pub fn count_active_agent_runs(agents_dir: &Path) -> usize {
    let Ok(entries) = std::fs::read_dir(agents_dir) else {
        return 0;
    };
    let mut count = 0;
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if !name.starts_with('r') || !name.ends_with(".json") {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) else {
            continue;
        };
        if matches!(
            v.get("status").and_then(|s| s.as_str()),
            Some("running" | "queued" | "waiting_for_you")
        ) {
            count += 1;
        }
    }
    count
}

/// Counts unpaused `(missions, standing_tasks)` from `standing.json`.
pub fn count_standing(standing_path: &Path) -> (usize, usize) {
    let Ok(text) = std::fs::read_to_string(standing_path) else {
        return (0, 0);
    };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) else {
        return (0, 0);
    };
    let Some(tasks) = v.get("tasks").and_then(|t| t.as_array()) else {
        return (0, 0);
    };
    let mut missions = 0;
    let mut standing = 0;
    for task in tasks {
        if task.get("paused").and_then(|p| p.as_bool()) == Some(true) {
            continue;
        }
        if task.get("mission").is_some_and(|m| !m.is_null()) {
            missions += 1;
        } else {
            standing += 1;
        }
    }
    (missions, standing)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn active_input() -> PanicDrillInput {
        PanicDrillInput {
            daemon_reachable: true,
            daemon_why: None,
            daemon_running: true,
            active_goals: 1,
            active_agent_runs: 2,
            active_missions: 1,
            active_standing_tasks: 1,
            voice_listening: true,
            voice_speaking: false,
            desktop_host: Some(DesktopHostProbe::Reachable),
        }
    }

    #[test]
    fn reachable_drill_reports_all_counts_and_verdict() {
        let report = evaluate(&active_input());
        assert!(report.ok);
        assert!(!report.turned_off);
        assert_eq!(
            report.verdict,
            "the kill switch would reach everything it should"
        );
        let text = format_text(&report);
        assert!(text.contains("daemon: would stop"), "{text}");
        assert!(text.contains("goals: 1 would stop"), "{text}");
        assert!(text.contains("agent runs: 2 would stop"), "{text}");
        assert!(text.contains("missions: 1 would stop"), "{text}");
        assert!(text.contains("standing tasks: 1 would stop"), "{text}");
        assert!(text.contains("voice: would stop listening"), "{text}");
        assert!(text.contains("desktop host: reachable"), "{text}");
        assert!(
            text.contains("the kill switch would reach everything it should"),
            "{text}"
        );
    }

    #[test]
    fn idle_drill_reports_none_running_and_passes() {
        let report = evaluate(&PanicDrillInput {
            daemon_reachable: true,
            daemon_why: None,
            daemon_running: true,
            active_goals: 0,
            active_agent_runs: 0,
            active_missions: 0,
            active_standing_tasks: 0,
            voice_listening: false,
            voice_speaking: false,
            desktop_host: Some(DesktopHostProbe::Reachable),
        });
        assert!(report.ok);
        let text = format_text(&report);
        assert!(text.contains("goals: none running"), "{text}");
        assert!(text.contains("agent runs: none running"), "{text}");
        assert!(text.contains("missions: none running"), "{text}");
        assert!(text.contains("standing tasks: none running"), "{text}");
        assert!(text.contains("voice: none running"), "{text}");
    }

    #[test]
    fn unreachable_daemon_fails_and_names_first_bad_part() {
        let report = evaluate(&PanicDrillInput {
            daemon_reachable: false,
            daemon_why: Some("daemon did not answer".to_string()),
            daemon_running: false,
            active_goals: 0,
            active_agent_runs: 0,
            active_missions: 0,
            active_standing_tasks: 0,
            voice_listening: false,
            voice_speaking: false,
            desktop_host: Some(DesktopHostProbe::Reachable),
        });
        assert!(!report.ok);
        assert_eq!(
            report.verdict,
            "could not reach daemon: daemon did not answer"
        );
        let text = format_text(&report);
        assert!(
            text.contains("daemon: unreachable (daemon did not answer)"),
            "{text}"
        );
    }

    #[test]
    fn unreachable_desktop_host_fails_and_names_host() {
        let mut input = active_input();
        input.desktop_host = Some(DesktopHostProbe::Unreachable(
            "Windows desktop host is not reachable".to_string(),
        ));
        let report = evaluate(&input);
        assert!(!report.ok);
        assert_eq!(
            report.verdict,
            "could not reach desktop host: Windows desktop host is not reachable"
        );
    }

    #[test]
    fn state_readers_count_only_and_never_leak_or_mutate() {
        let dir = std::env::temp_dir().join(format!("friday-panic-drill-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let agents_dir = dir.join("agents");
        std::fs::create_dir_all(&agents_dir).unwrap();

        let state_file = dir.join("state.json");
        std::fs::write(
            &state_file,
            r#"{"status":"running","current":{"active":true,"goal":"SECRET_GOAL_TEXT"}}"#,
        )
        .unwrap();
        std::fs::write(
            agents_dir.join("r111111.json"),
            r#"{"id":"r111111","status":"running","request":"SECRET_REQ_1","folder":"/secret/a"}"#,
        )
        .unwrap();
        std::fs::write(
            agents_dir.join("r222222.json"),
            r#"{"id":"r222222","status":"waiting_for_you","request":"SECRET_REQ_2","pending":{"step":"SECRET_CMD"}}"#,
        )
        .unwrap();
        std::fs::write(
            agents_dir.join("r333333.json"),
            r#"{"id":"r333333","status":"done","request":"done"}"#,
        )
        .unwrap();
        let standing_file = dir.join("standing.json");
        std::fs::write(
            &standing_file,
            r#"{"tasks":[{"id":"t1","goal":"SECRET_MISSION","paused":false,"mission":{"notes":[]}},{"id":"t2","goal":"SECRET_TASK","paused":false,"mission":null},{"id":"t3","goal":"paused","paused":true,"mission":{"notes":[]}}]}"#,
        )
        .unwrap();

        let active_goals = count_active_goals(&state_file);
        let active_agent_runs = count_active_agent_runs(&agents_dir);
        let (active_missions, active_standing_tasks) = count_standing(&standing_file);

        assert_eq!(active_goals, 1);
        assert_eq!(active_agent_runs, 2);
        assert_eq!(active_missions, 1);
        assert_eq!(active_standing_tasks, 1);

        let report = evaluate(&PanicDrillInput {
            daemon_reachable: true,
            daemon_why: None,
            daemon_running: true,
            active_goals,
            active_agent_runs,
            active_missions,
            active_standing_tasks,
            voice_listening: true,
            voice_speaking: true,
            desktop_host: None,
        });
        let text = format_text(&report);
        let json = format_json(&report);
        for secret in [
            "SECRET_GOAL_TEXT",
            "SECRET_REQ_1",
            "SECRET_REQ_2",
            "SECRET_CMD",
            "SECRET_MISSION",
            "SECRET_TASK",
            "/secret/a",
            "r111111",
            "r222222",
        ] {
            assert!(!text.contains(secret), "leaked {secret} in text: {text}");
            assert!(!json.contains(secret), "leaked {secret} in json: {json}");
        }
        assert!(!dir.join("panic").exists());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn turned_off_report_formats_cleanly() {
        let report = turned_off();
        assert!(report.ok);
        assert!(report.turned_off);
        assert!(format_text(&report).contains("turned off"));
        let parsed: serde_json::Value = serde_json::from_str(&format_json(&report)).unwrap();
        assert_eq!(parsed["turned_off"], true);
    }
}
