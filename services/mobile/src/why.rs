//! "What happened, and why?" (`friday why`, switch: `why`).
//!
//! One list, in time order, of what went wrong lately and what changed just
//! before: errors from the user's own journal (and the system's, if the user
//! may read it), the packages that were installed or upgraded, crash dumps,
//! services that are failed now, and what FRIDAY itself saw (`incidents`).
//! Then, when the first problem came soon after a package change, one careful
//! line saying so ("likely": timing is not proof). It reads logs and runs
//! nothing that changes anything, and it masks secrets before showing a line.

use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Package,
    Error,
    Crash,
    Incident,
    FailedNow,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Event {
    pub ts: i64,
    pub kind: Kind,
    pub text: String,
}

/// A problem this soon after a package change is worth mentioning.
const NEAR: i64 = 30 * 60;
const MAX_ERRORS: usize = 25;
const MAX_LINE: usize = 160;

/// Package changes from pacman's log: `[2026-12-01T14:03:11+0530] [ALPM]
/// upgraded foo (1 -> 2)`. Only those at or after `since`.
pub fn parse_pacman_log(text: &str, since: i64) -> Vec<Event> {
    let mut out = Vec::new();
    for line in text.lines() {
        let Some(rest) = line.strip_prefix('[') else {
            continue;
        };
        let Some((stamp, after)) = rest.split_once("] [ALPM] ") else {
            continue;
        };
        if !["upgraded ", "installed ", "removed ", "downgraded "]
            .iter()
            .any(|w| after.starts_with(*w))
        {
            continue;
        }
        let Ok(when) = chrono::DateTime::parse_from_str(stamp, "%Y-%m-%dT%H:%M:%S%z") else {
            continue;
        };
        if when.timestamp() < since {
            continue;
        }
        out.push(Event {
            ts: when.timestamp(),
            kind: Kind::Package,
            text: format!("package: {}", after.trim()),
        });
    }
    out
}

/// Errors from `journalctl -o json`, the same message once with a count.
pub fn parse_journal(text: &str, since: i64) -> Vec<Event> {
    let mut groups: Vec<(String, Event, usize)> = Vec::new();
    for v in text
        .lines()
        .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
    {
        let micros: i64 = v["__REALTIME_TIMESTAMP"]
            .as_str()
            .and_then(|s| s.parse().ok())
            .unwrap_or(0);
        let ts = micros / 1_000_000;
        if ts < since {
            continue;
        }
        let who = v["SYSLOG_IDENTIFIER"]
            .as_str()
            .or_else(|| v["_COMM"].as_str())
            .unwrap_or("?");
        let msg = match &v["MESSAGE"] {
            serde_json::Value::String(s) => s.clone(),
            _ => continue,
        };
        // The same line with other numbers (pids, ports) is the same story.
        let shape: String = msg.chars().filter(|c| !c.is_ascii_digit()).collect();
        let key = format!("{who}|{shape}");
        if let Some(g) = groups.iter_mut().find(|g| g.0 == key) {
            g.2 += 1;
            continue;
        }
        groups.push((
            key,
            Event {
                ts,
                kind: Kind::Error,
                text: format!("{who}: {}", msg.replace('\n', " ")),
            },
            1,
        ));
    }
    groups
        .into_iter()
        .map(|(_, mut e, n)| {
            if n > 1 {
                e.text.push_str(&format!("  (x{n})"));
            }
            e
        })
        .collect()
}

/// Crash dumps from `coredumpctl list --json=short`.
pub fn parse_coredumps(text: &str, since: i64) -> Vec<Event> {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(text) else {
        return Vec::new();
    };
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(|c| {
            let ts = c["time"].as_i64()? / 1_000_000;
            if ts < since {
                return None;
            }
            let exe = c["exe"].as_str().unwrap_or("?");
            let name = exe.rsplit('/').next().unwrap_or(exe);
            let sig = match c["sig"].as_i64() {
                Some(6) => "aborted".to_string(),
                Some(11) => "crashed (segfault)".to_string(),
                Some(9) => "was killed".to_string(),
                Some(n) => format!("stopped by signal {n}"),
                None => "stopped".to_string(),
            };
            Some(Event {
                ts,
                kind: Kind::Crash,
                text: format!("{name} {sig}"),
            })
        })
        .collect()
}

/// FRIDAY's own incidents (`incidents.jsonl`).
pub fn parse_incidents(text: &str, since: i64) -> Vec<Event> {
    text.lines()
        .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
        .filter_map(|v| {
            let ts = v["ts"].as_i64()?;
            if ts < since {
                return None;
            }
            let text = if v["kind"] == "pressure" {
                let who = v["culprit"]
                    .as_str()
                    .map_or(String::new(), |c| format!(", most waiting: {c}"));
                format!(
                    "the computer waited for {}{who}",
                    v["resource"].as_str().unwrap_or("?")
                )
            } else {
                let what = if v["kind"] == "crash-loop" {
                    "keeps failing"
                } else {
                    "failed"
                };
                format!("{} {what}", v["unit"].as_str().unwrap_or("?"))
            };
            Some(Event {
                ts,
                kind: Kind::Incident,
                text,
            })
        })
        .collect()
}

/// Failed units now, from `systemctl --failed --no-legend` (one per line).
pub fn parse_failed_now(text: &str, now: i64, scope: &str) -> Vec<Event> {
    text.lines()
        .filter_map(|l| {
            let unit = l
                .trim_start_matches(['●', '*', ' '])
                .split_whitespace()
                .next()?;
            (unit.contains('.')).then(|| Event {
                ts: now,
                kind: Kind::FailedNow,
                text: format!("{unit} is failed now ({scope})"),
            })
        })
        .collect()
}

/// The package change before the first problem, if the problem came within
/// half an hour of it: (the change, the problem).
pub fn likely_cause(events: &[Event]) -> Option<(Event, Event)> {
    let mut sorted: Vec<&Event> = events.iter().collect();
    sorted.sort_by_key(|e| e.ts);
    let first_problem = sorted
        .iter()
        .find(|e| matches!(e.kind, Kind::Error | Kind::Crash | Kind::Incident))?;
    let change = sorted.iter().rev().find(|e| {
        e.kind == Kind::Package && e.ts <= first_problem.ts && first_problem.ts - e.ts <= NEAR
    })?;
    // A change in the same minutes as several others is one update.
    Some(((**change).clone(), (**first_problem).clone()))
}

fn clock(ts: i64) -> String {
    chrono::DateTime::from_timestamp(ts, 0)
        .map(|d| {
            d.with_timezone(&chrono::Local)
                .format("%a %H:%M")
                .to_string()
        })
        .unwrap_or_default()
}

/// The same crash, incident or failure again becomes one line with a count
/// (at the time of the first).
pub fn group_repeats(events: Vec<Event>) -> Vec<Event> {
    let mut out: Vec<(Event, usize)> = Vec::new();
    for e in events {
        if matches!(e.kind, Kind::Crash | Kind::Incident | Kind::FailedNow) {
            if let Some(g) = out
                .iter_mut()
                .find(|g| g.0.kind == e.kind && g.0.text == e.text)
            {
                g.1 += 1;
                g.0.ts = g.0.ts.min(e.ts);
                continue;
            }
        }
        out.push((e, 1));
    }
    out.into_iter()
        .map(|(mut e, n)| {
            if n > 1 {
                e.text.push_str(&format!("  (x{n})"));
            }
            e
        })
        .collect()
}

/// The text `friday why` prints.
pub fn render(events: Vec<Event>, hours: i64) -> String {
    let mut events = group_repeats(events);
    events.sort_by_key(|e| (e.ts, e.kind));
    if !events.iter().any(|e| e.kind != Kind::Package) {
        return format!("Nothing went wrong in the last {hours} hours that I can see (journal errors, crashes, failed services).");
    }
    let mut out = vec![format!(
        "What happened in the last {hours} hours (local times):"
    )];
    // Several package changes in a row are one update: say how many.
    let mut i = 0;
    while i < events.len() {
        let e = &events[i];
        if e.kind == Kind::Package {
            let mut j = i;
            while j + 1 < events.len()
                && events[j + 1].kind == Kind::Package
                && events[j + 1].ts - events[i].ts <= 300
            {
                j += 1;
            }
            let n = j - i + 1;
            if n > 3 {
                out.push(format!(
                    "{}  {} packages changed (first: {})",
                    clock(e.ts),
                    n,
                    e.text.trim_start_matches("package: ")
                ));
                i = j + 1;
                continue;
            }
        }
        let (masked, _) = friday_goal_execution::mask_secrets(&e.text);
        let line: String = masked.chars().take(MAX_LINE).collect();
        out.push(format!("{}  {}", clock(e.ts), line));
        i += 1;
    }
    if let Some((change, problem)) = likely_cause(&events) {
        out.push(String::new());
        out.push(format!(
            "Likely: the first problem ({}) came {} minutes after {} ({}). Timing is a clue, not proof.",
            clock(problem.ts),
            (problem.ts - change.ts) / 60,
            change.text.trim_start_matches("package: "),
            clock(change.ts)
        ));
    }
    out.join("\n")
}

fn run(program: &str, args: &[&str]) -> String {
    std::process::Command::new("timeout")
        .arg("6")
        .arg(program)
        .args(args)
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default()
}

/// Gathers everything for the last `hours` hours and renders it.
pub fn why(state_dir: &Path, hours: i64, now: i64) -> String {
    let since = now - hours * 3600;
    let back = format!("-{hours}h");
    let mut events = Vec::new();
    events.extend(parse_pacman_log(
        &std::fs::read_to_string("/var/log/pacman.log").unwrap_or_default(),
        since,
    ));
    // The user's journal always; the system's only if the user's groups allow
    // (without them it simply has nothing to say).
    let mut journal = run(
        "journalctl",
        &[
            "--user",
            "-p",
            "err",
            "-S",
            &back,
            "-o",
            "json",
            "--no-pager",
            "-q",
        ],
    );
    journal.push('\n');
    journal.push_str(&run(
        "journalctl",
        &["-p", "err", "-S", &back, "-o", "json", "--no-pager", "-q"],
    ));
    // One pass over both, so a line the two journals share is counted once.
    let mut errors = parse_journal(&journal, since);
    errors.sort_by_key(|e| std::cmp::Reverse(e.ts));
    errors.truncate(MAX_ERRORS);
    events.extend(errors);
    events.extend(parse_coredumps(
        &run(
            "coredumpctl",
            &["list", "--no-pager", "--json=short", "-S", &back],
        ),
        since,
    ));
    events.extend(parse_incidents(
        &std::fs::read_to_string(state_dir.join("incidents.jsonl")).unwrap_or_default(),
        since,
    ));
    events.extend(parse_failed_now(
        &run(
            "systemctl",
            &["--user", "--failed", "--no-legend", "--no-pager"],
        ),
        now,
        "user",
    ));
    events.extend(parse_failed_now(
        &run("systemctl", &["--failed", "--no-legend", "--no-pager"]),
        now,
        "system",
    ));
    render(events, hours)
}

#[cfg(test)]
mod tests {
    use super::*;

    const T0: i64 = 1_800_000_000;

    #[test]
    fn package_changes_come_out_of_pacmans_log() {
        let log = "[2026-12-01T14:03:11+0530] [ALPM] upgraded mesa (1.0-1 -> 1.1-1)\n[2026-12-01T14:03:12+0530] [PACMAN] Running 'pacman -Syu'\n[2026-12-01T14:03:13+0530] [ALPM] installed foo (1-1)\n[2026-11-01T14:03:13+0530] [ALPM] upgraded old (1 -> 2)\n";
        let since = chrono::DateTime::parse_from_rfc3339("2026-12-01T00:00:00+05:30")
            .unwrap()
            .timestamp();
        let e = parse_pacman_log(log, since);
        assert_eq!(e.len(), 2);
        assert!(e[0].text.contains("upgraded mesa") && e[1].text.contains("installed foo"));
    }

    #[test]
    fn the_same_journal_error_is_one_line_with_a_count() {
        let l = |t: i64, msg: &str| {
            format!(
                r#"{{"__REALTIME_TIMESTAMP":"{}","SYSLOG_IDENTIFIER":"app","MESSAGE":"{msg}"}}"#,
                t * 1_000_000
            )
        };
        let text = [
            l(T0, "port 80 busy"),
            l(T0 + 5, "port 81 busy"),
            l(T0 + 9, "disk bad"),
        ]
        .join("\n");
        let e = parse_journal(&text, T0 - 1);
        assert_eq!(e.len(), 2);
        assert!(e[0].text.contains("(x2)") && e[1].text.contains("disk bad"));
        assert!(parse_journal(&text, T0 + 100).is_empty());
    }

    #[test]
    fn crashes_incidents_and_failed_units_are_read() {
        let core = format!(
            r#"[{{"time":{},"sig":11,"exe":"/usr/bin/firefox"}}]"#,
            T0 * 1_000_000
        );
        let c = parse_coredumps(&core, 0);
        assert_eq!(c[0].text, "firefox crashed (segfault)");
        let inc = format!(
            "{{\"ts\":{T0},\"unit\":\"a.service\",\"kind\":\"crash-loop\"}}\n{{\"ts\":{T0},\"kind\":\"pressure\",\"resource\":\"memory\",\"culprit\":\"firefox\"}}\n"
        );
        let i = parse_incidents(&inc, 0);
        assert!(
            i[0].text.contains("a.service keeps failing")
                && i[1].text.contains("most waiting: firefox")
        );
        let f = parse_failed_now("● x.service loaded failed failed X\n", T0, "user");
        assert!(f[0].text.contains("x.service is failed now (user)"));
    }

    #[test]
    fn a_problem_soon_after_an_update_is_called_likely_and_a_distant_one_is_not() {
        let pkg = Event {
            ts: T0,
            kind: Kind::Package,
            text: "package: upgraded mesa (1 -> 2)".into(),
        };
        let bad = |t| Event {
            ts: t,
            kind: Kind::Error,
            text: "gpu: hang".into(),
        };
        let near = likely_cause(&[pkg.clone(), bad(T0 + 120)]).unwrap();
        assert!(near.0.text.contains("mesa") && near.1.ts == T0 + 120);
        assert!(likely_cause(&[pkg.clone(), bad(T0 + 3 * 3600)]).is_none());
        // A problem before the update is not blamed on it.
        assert!(likely_cause(&[bad(T0 - 60), pkg]).is_none());
        let said = render(
            vec![
                Event {
                    ts: T0,
                    kind: Kind::Package,
                    text: "package: upgraded mesa (1 -> 2)".into(),
                },
                bad(T0 + 120),
            ],
            6,
        );
        assert!(
            said.contains("Likely: the first problem")
                && said.contains("Timing is a clue, not proof")
        );
    }

    #[test]
    fn the_same_crash_again_is_one_line_with_a_count() {
        let crash = |t| Event {
            ts: t,
            kind: Kind::Crash,
            text: "app aborted".into(),
        };
        let g = group_repeats(vec![crash(T0 + 50), crash(T0), crash(T0 + 90)]);
        assert_eq!(g.len(), 1);
        assert!(g[0].text.ends_with("(x3)") && g[0].ts == T0);
    }

    #[test]
    fn a_quiet_machine_says_so_and_secrets_are_masked() {
        assert!(render(vec![], 6).starts_with("Nothing went wrong in the last 6 hours"));
        let leak = Event {
            ts: T0,
            kind: Kind::Error,
            text: "app: token=ghp_abcdefghijklmnopqrstuvwxyz0123456789ABCD failed".into(),
        };
        let said = render(vec![leak], 6);
        assert!(!said.contains("ghp_abcdefghijklmnopqrstuvwxyz0123456789ABCD"));
    }
}
