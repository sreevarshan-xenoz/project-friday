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
        if ![
            "upgraded ",
            "installed ",
            "removed ",
            "downgraded ",
            "reinstalled ",
        ]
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

/// What a kernel message means, in plain words, for the patterns that explain
/// freezes and resets (the journal's kernel stream, read only).
pub fn kernel_label(msg: &str) -> Option<&'static str> {
    let m = msg.to_lowercase();
    if m.contains("out of memory") || m.contains("oom-kill") || m.contains("oom_kill") {
        Some("ran out of memory; a program was killed")
    } else if m.contains("nvrm: xid")
        || (m.contains("amdgpu")
            && (m.contains("ring") && m.contains("timeout") || m.contains("gpu reset")))
        || m.contains("gpu hang")
    {
        Some("the graphics card hung")
    } else if m.contains("i/o error") && (m.contains("nvme") || m.contains("blk_update_request")) {
        Some("the disk reported read or write errors")
    } else if m.contains("btrfs error")
        || m.contains("ext4-fs error")
        || m.contains("xfs") && m.contains("corruption")
    {
        Some("the file system reported an error")
    } else if m.contains("machine check") || m.contains("mce:") && m.contains("hardware error") {
        Some("the processor reported a hardware error")
    } else if m.contains("throttled") && (m.contains("thermal") || m.contains("temperature")) {
        Some("the processor slowed down from heat")
    } else {
        None
    }
}

/// Errors from `journalctl -o json`, the same message once with a count.
pub fn parse_journal(text: &str, since: i64) -> Vec<Event> {
    let mut groups: Vec<(String, Event, usize)> = Vec::new();
    for v in text
        .lines()
        .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
    {
        let Some(micros) = v["__REALTIME_TIMESTAMP"]
            .as_str()
            .and_then(|s| s.parse::<i64>().ok())
        else {
            continue;
        };
        let ts = micros / 1_000_000;
        if ts < since {
            continue;
        }
        let who = v["SYSLOG_IDENTIFIER"]
            .as_str()
            .or_else(|| v["_COMM"].as_str())
            .unwrap_or("?");
        // journalctl writes a message with odd bytes as a list of numbers.
        let msg = match &v["MESSAGE"] {
            serde_json::Value::String(s) => s.clone(),
            serde_json::Value::Array(bytes) => {
                let raw: Vec<u8> = bytes
                    .iter()
                    .filter_map(|b| b.as_u64().and_then(|n| u8::try_from(n).ok()))
                    .collect();
                String::from_utf8_lossy(&raw).into_owned()
            }
            _ => continue,
        };
        // The same line with other numbers (pids, ports) is the same story.
        let shape: String = msg.chars().filter(|c| !c.is_ascii_digit()).collect();
        let key = format!("{who}|{shape}");
        if let Some(g) = groups.iter_mut().find(|g| g.0 == key) {
            g.2 += 1;
            g.1.ts = g.1.ts.min(ts);
            continue;
        }
        groups.push((
            key,
            Event {
                ts,
                kind: Kind::Error,
                // Cut here, so the count added later is never cut off.
                text: format!(
                    "{who}{}: {}",
                    // The kernel's own stream, named in plain words.
                    if who == "kernel" {
                        kernel_label(&msg).map_or(String::new(), |l| format!(" [{l}]"))
                    } else {
                        String::new()
                    },
                    msg.replace('\n', " ")
                )
                .chars()
                .take(MAX_LINE)
                .collect::<String>(),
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
            } else if v["kind"] == "crash" {
                format!("{} crashed", v["program"].as_str().unwrap_or("?"))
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
pub fn render(events: Vec<Event>, hours: i64, notes: &[String]) -> String {
    let mut events = group_repeats(events);
    events.sort_by_key(|e| (e.ts, e.kind));
    // Every line goes through the mask before it is shown.
    let shown = |line: String| friday_goal_execution::mask_secrets(&line).0;
    if !events.iter().any(|e| e.kind != Kind::Package) {
        let mut said = format!("Nothing went wrong in the last {hours} hours that I can see (journal errors, crashes, failed services).");
        if !notes.is_empty() {
            said = format!(
                "I could not see everything: {}\nSo I cannot say nothing went wrong.",
                notes.join("; ")
            );
        }
        return said;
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
                out.push(shown(format!(
                    "{}  {} packages changed (first: {})",
                    clock(e.ts),
                    n,
                    e.text.trim_start_matches("package: ")
                )));
                i = j + 1;
                continue;
            }
        }
        out.push(shown(format!("{}  {}", clock(e.ts), e.text)));
        i += 1;
    }
    if let Some((change, problem)) = likely_cause(&events) {
        out.push(String::new());
        out.push(shown(format!(
            "Likely: the first problem ({}) came {} minutes after {} ({}). Timing is a clue, not proof.",
            clock(problem.ts),
            (problem.ts - change.ts) / 60,
            change.text.trim_start_matches("package: "),
            clock(change.ts)
        )));
        let hint = cfg!(target_os = "linux") && crate::features::on("downgrade-help");
        if let (true, Some(pkg)) = (hint, changed_package(&change.text)) {
            out.push(format!("To go back: friday downgrade {pkg}"));
        }
    }
    if !notes.is_empty() {
        out.push(String::new());
        out.push(format!(
            "Note: could not see everything ({}), so this list may be incomplete.",
            notes.join("; ")
        ));
    }
    out.join("\n")
}

/// The package name in "package: upgraded mesa (1 -> 2)", if it is a plain one.
fn changed_package(text: &str) -> Option<&str> {
    let name = text
        .trim_start_matches("package: ")
        .split_whitespace()
        .nth(1)?;
    (!name.is_empty()
        && !name.starts_with('-')
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"@._+-".contains(&b)))
    .then_some(name)
}

/// Runs a read-only command for at most six seconds (then killed outright).
/// None when it timed out, so the list can say it is incomplete.
fn run(program: &str, args: &[&str]) -> Option<String> {
    let out = std::process::Command::new("timeout")
        .args(["-k", "2", "6"])
        .arg(program)
        .args(args)
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    // 124: stopped by timeout, 137: killed after it.
    if matches!(out.status.code(), Some(124) | Some(137)) {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Gathers everything for the last `hours` hours and renders it.
pub fn why(state_dir: &Path, hours: i64, now: i64) -> String {
    let since = now - hours * 3600;
    let back = format!("-{hours}h");
    let b = back.as_str();
    // The five commands run side by side (one slow one does not hold the rest).
    let (user_j, sys_j, cores, user_f, sys_f) = std::thread::scope(|sc| {
        let uj = sc.spawn(|| {
            run(
                "journalctl",
                &[
                    "--user",
                    "-p",
                    "err",
                    "-S",
                    b,
                    "-r",
                    "-n",
                    "2000",
                    "-o",
                    "json",
                    "--no-pager",
                    "-q",
                ],
            )
        });
        let sj = sc.spawn(|| {
            run(
                "journalctl",
                &[
                    "-p",
                    "err",
                    "-S",
                    b,
                    "-r",
                    "-n",
                    "2000",
                    "-o",
                    "json",
                    "--no-pager",
                    "-q",
                ],
            )
        });
        let cd = sc.spawn(|| {
            run(
                "coredumpctl",
                &["list", "--no-pager", "--json=short", "-S", b],
            )
        });
        let uf = sc.spawn(|| {
            run(
                "systemctl",
                &["--user", "--failed", "--no-legend", "--no-pager"],
            )
        });
        let sf = sc.spawn(|| run("systemctl", &["--failed", "--no-legend", "--no-pager"]));
        let j = |h: std::thread::ScopedJoinHandle<'_, Option<String>>| h.join().ok().flatten();
        (j(uj), j(sj), j(cd), j(uf), j(sf))
    });
    let mut notes = Vec::new();
    let mut events = parse_pacman_log(
        &std::fs::read_to_string("/var/log/pacman.log").unwrap_or_default(),
        since,
    );
    // The user's journal always; the system's only if the user's groups allow
    // (without them it simply has nothing to say). One pass over both, so a
    // line the two share is counted once.
    if user_j.is_none() {
        notes.push("the journal did not answer in time".to_string());
    }
    let mut journal = user_j.unwrap_or_default();
    journal.push('\n');
    journal.push_str(&sys_j.unwrap_or_default());
    let mut errors = parse_journal(&journal, since);
    errors.sort_by_key(|e| std::cmp::Reverse(e.ts));
    errors.truncate(MAX_ERRORS);
    events.extend(errors);
    if cores.is_none() {
        notes.push("crash dumps did not answer in time".to_string());
    }
    events.extend(parse_coredumps(&cores.unwrap_or_default(), since));
    events.extend(parse_incidents(
        &std::fs::read_to_string(state_dir.join("incidents.jsonl")).unwrap_or_default(),
        since,
    ));
    events.extend(parse_failed_now(&user_f.unwrap_or_default(), now, "user"));
    events.extend(parse_failed_now(&sys_f.unwrap_or_default(), now, "system"));
    render(events, hours, &notes)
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
    fn kernel_messages_that_explain_a_freeze_are_named() {
        for (msg, want) in [
            (
                "Out of memory: Killed process 4242 (chrome)",
                "out of memory",
            ),
            (
                "NVRM: Xid (PCI:0000:01:00): 79, GPU has fallen off the bus",
                "graphics card",
            ),
            (
                "amdgpu 0000:03:00.0: ring gfx timeout, signaled seq=1",
                "graphics card",
            ),
            ("nvme0n1: I/O error, dev nvme0n1, sector 5", "disk"),
            (
                "BTRFS error (device nvme0n1p2): bad tree block",
                "file system",
            ),
            (
                "mce: [Hardware Error]: Machine check events logged",
                "hardware error",
            ),
            (
                "CPU0: Core temperature above threshold, cpu clock throttled (thermal)",
                "heat",
            ),
        ] {
            let l = kernel_label(msg).unwrap_or_else(|| panic!("{msg}"));
            assert!(l.contains(want), "{msg}: {l}");
        }
        assert!(kernel_label("usb 1-1: new high-speed USB device").is_none());
        let j = r#"{"__REALTIME_TIMESTAMP":"1800000100000000","SYSLOG_IDENTIFIER":"kernel","MESSAGE":"Out of memory: Killed process 7 (x)"}"#;
        let e = parse_journal(j, 0);
        assert!(
            e[0].text.starts_with("kernel [ran out of memory"),
            "{}",
            e[0].text
        );
        let other = r#"{"__REALTIME_TIMESTAMP":"1800000100000000","SYSLOG_IDENTIFIER":"app","MESSAGE":"Out of memory in my own pool"}"#;
        assert!(!parse_journal(other, 0)[0].text.contains('['));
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
            &[],
        );
        assert!(
            said.contains("Likely: the first problem")
                && said.contains("Timing is a clue, not proof")
        );
        assert_eq!(
            said.contains("To go back: friday downgrade mesa"),
            crate::features::on("downgrade-help") && cfg!(target_os = "linux")
        );
        assert_eq!(
            changed_package("package: upgraded mesa (1 -> 2)"),
            Some("mesa")
        );
        assert_eq!(changed_package("package: upgraded $(x) (1 -> 2)"), None);
    }

    #[test]
    fn secrets_are_masked_on_every_line_including_package_groups_and_the_likely_line() {
        let secret = "ghp_abcdefghijklmnopqrstuvwxyz0123456789ABCD";
        let pkg = |t, n: usize| Event {
            ts: t,
            kind: Kind::Package,
            text: format!("package: upgraded tool{n} token={secret}"),
        };
        let mut ev: Vec<Event> = (0..5).map(|n| pkg(T0 + n as i64, n)).collect();
        ev.push(Event {
            ts: T0 + 100,
            kind: Kind::Error,
            text: "app: broke".into(),
        });
        let said = render(ev, 6, &[]);
        assert!(said.contains("packages changed") && said.contains("Likely"));
        assert!(!said.contains(secret), "{said}");
    }

    #[test]
    fn a_message_of_bytes_is_read_and_one_without_a_time_is_skipped() {
        let bytes = format!(
            r#"{{"__REALTIME_TIMESTAMP":"{}","SYSLOG_IDENTIFIER":"app","MESSAGE":[104,105,255]}}"#,
            T0 * 1_000_000
        );
        let e = parse_journal(&bytes, 0);
        assert_eq!(e.len(), 1);
        assert!(e[0].text.starts_with("app: hi"));
        assert!(parse_journal(r#"{"SYSLOG_IDENTIFIER":"app","MESSAGE":"x"}"#, 0).is_empty());
        // A long message keeps its count.
        let long = "x".repeat(400);
        let l = |t: i64| {
            format!(
                r#"{{"__REALTIME_TIMESTAMP":"{}","SYSLOG_IDENTIFIER":"a","MESSAGE":"{long}"}}"#,
                t * 1_000_000
            )
        };
        let two = parse_journal(&format!("{}\n{}", l(T0), l(T0 + 1)), 0);
        assert!(two[0].text.ends_with("(x2)"));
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
        assert!(render(vec![], 6, &[]).starts_with("Nothing went wrong in the last 6 hours"));
        // A collector that timed out means "nothing" cannot be claimed.
        let unsure = render(
            vec![],
            6,
            &["the journal did not answer in time".to_string()],
        );
        assert!(unsure.contains("cannot say nothing went wrong"));
        let leak = Event {
            ts: T0,
            kind: Kind::Error,
            text: "app: token=ghp_abcdefghijklmnopqrstuvwxyz0123456789ABCD failed".into(),
        };
        let said = render(vec![leak], 6, &[]);
        assert!(!said.contains("ghp_abcdefghijklmnopqrstuvwxyz0123456789ABCD"));
    }
}
