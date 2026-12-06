//! What FRIDAY did without asking, from the action log: one list for the
//! person to read (`friday ledger`) and one line for the morning brief. It
//! only reads `actions.jsonl`; nothing is added to it and nothing is sent.

use std::path::Path;

/// One thing done without asking.
#[derive(Debug, PartialEq, Eq)]
pub struct Entry {
    pub at: i64,
    pub tool: String,
    pub action: String,
    /// What set it going, when the log line says (one of [`BY`]).
    pub by: Option<String>,
}

/// The only classes a log line's `by` may name: what triggered the action,
/// never the goal's own words. Anything else in a line is ignored.
pub const BY: [&str; 4] = [
    "your ask",
    "standing task or mission",
    "unit watch",
    "power profile",
];

/// The end of the log (at most 4 MB, from a whole line): it only grows, and the
/// ledger looks at recent days.
pub(crate) fn tail_of(path: &Path) -> String {
    use std::io::{Read, Seek, SeekFrom};
    const MAX: u64 = 4 * 1024 * 1024;
    let Ok(mut f) = std::fs::File::open(path) else {
        return String::new();
    };
    let len = f.metadata().map(|m| m.len()).unwrap_or(0);
    if len > MAX && f.seek(SeekFrom::Start(len - MAX)).is_err() {
        return String::new();
    }
    let mut bytes = Vec::new();
    let _ = f.read_to_end(&mut bytes);
    let text = String::from_utf8_lossy(&bytes).into_owned();
    if len > MAX {
        // Drop the cut first line.
        text.split_once('\n')
            .map(|(_, rest)| rest.to_string())
            .unwrap_or_default()
    } else {
        text
    }
}

/// Entries since `since` (unix seconds), oldest first.
pub fn unasked(state_dir: &Path, since: i64) -> Vec<Entry> {
    let text = tail_of(&state_dir.join(crate::action_log::FILE));
    text.lines()
        .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
        .filter(|v| v["verb"] == "did_without_asking")
        .filter_map(|v| {
            let at = chrono::DateTime::parse_from_rfc3339(v["ts"].as_str()?)
                .ok()?
                .timestamp();
            (at >= since).then(|| Entry {
                at,
                tool: v["tool"].as_str().unwrap_or("").to_string(),
                action: v["action"].as_str().unwrap_or("").to_string(),
                by: v["by"]
                    .as_str()
                    .filter(|b| BY.contains(b))
                    .map(str::to_string),
            })
        })
        .collect()
}

/// Which entries failed: `did_not_complete` lines in the log take out the
/// latest matching entry each, as the phone's feed does (`undo_feed`).
fn failed_flags(state_dir: &Path, entries: &[Entry]) -> Vec<bool> {
    let text = tail_of(&state_dir.join(crate::action_log::FILE));
    let mut failed: std::collections::HashMap<(String, String), usize> = Default::default();
    for v in text
        .lines()
        .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
        .filter(|v| v["verb"] == "did_not_complete")
    {
        let key = (
            v["tool"].as_str().unwrap_or("").to_string(),
            v["action"].as_str().unwrap_or("").to_string(),
        );
        *failed.entry(key).or_insert(0) += 1;
    }
    let mut flags = vec![false; entries.len()];
    for (i, e) in entries.iter().enumerate().rev() {
        if let Some(n) = failed.get_mut(&(e.tool.clone(), e.action.clone())) {
            if *n > 0 {
                *n -= 1;
                flags[i] = true;
            }
        }
    }
    flags
}

/// The list for `friday ledger`, with how many failed and can be undone.
pub fn report_in(state_dir: &Path, days: i64, now: i64) -> String {
    let entries = unasked(state_dir, now - days * 86_400);
    let failed = failed_flags(state_dir, &entries);
    let since = entries.first().map_or(now, |e| e.at);
    let undoable = crate::undo_feed::undoable_since(state_dir, since);
    render(&entries, &failed, undoable, days, now)
}

/// The list without failure or undo information (the brief).
pub fn report(entries: &[Entry], days: i64) -> String {
    render(
        entries,
        &vec![false; entries.len()],
        0,
        days,
        chrono::Utc::now().timestamp(),
    )
}

fn local_dt(at: i64) -> Option<chrono::DateTime<chrono::Local>> {
    chrono::DateTime::from_timestamp(at, 0).map(|t| t.with_timezone(&chrono::Local))
}

fn day_groups(entries: &[Entry], failed: &[bool]) -> Vec<(Option<chrono::NaiveDate>, Vec<usize>)> {
    let mut groups = Vec::new();
    let mut i = 0;
    while i < entries.len() {
        let day = local_dt(entries[i].at).map(|t| t.date_naive());
        let mut j = i;
        while j < entries.len() && local_dt(entries[j].at).map(|t| t.date_naive()) == day {
            j += 1;
        }
        let mut rows: Vec<usize> = (i..j).collect();
        rows.sort_by_key(|&k| !failed[k]); // stable: failed first, then in order
        groups.push((day, rows));
        i = j;
    }
    groups
}

/// Marks each undoable receipt line in a `report_in(state_dir, days, now)`
/// output with `(undo: friday undo)` so the daily report gives a concrete undo
/// command per undoable entry without altering `report_in`.
pub(crate) fn attach_undo_hints(state_dir: &Path, days: i64, now: i64, report: &str) -> String {
    let entries = unasked(state_dir, now - days * 86_400);
    if entries.is_empty() {
        return report.to_string();
    }
    let failed = failed_flags(state_dir, &entries);
    let since = entries.first().map_or(now, |e| e.at);
    let mut undoable: std::collections::HashMap<(i64, String, String), usize> = Default::default();
    for key in crate::undo_feed::undoable_entries_since(state_dir, since) {
        *undoable.entry(key).or_insert(0) += 1;
    }
    if undoable.is_empty() {
        return report.to_string();
    }
    let mut is_undoable = vec![false; entries.len()];
    for (k, e) in entries.iter().enumerate().rev() {
        if failed[k] {
            continue;
        }
        if let Some(n) = undoable.get_mut(&(e.at, e.tool.clone(), e.action.clone())) {
            if *n > 0 {
                *n -= 1;
                is_undoable[k] = true;
            }
        }
    }
    let mut lines = report.lines();
    let Some(header) = lines.next() else {
        return report.to_string();
    };
    let mut out = vec![header.to_string()];
    for (_day, rows) in day_groups(&entries, &failed) {
        let Some(day_header) = lines.next() else {
            return report.to_string();
        };
        out.push(day_header.to_string());
        for k in rows {
            for _ in 0..entries[k].action.matches('\n').count() {
                let Some(extra) = lines.next() else {
                    return report.to_string();
                };
                out.push(extra.to_string());
            }
            let Some(row) = lines.next() else {
                return report.to_string();
            };
            if is_undoable[k] {
                out.push(format!("{row}  (undo: friday undo)"));
            } else {
                out.push(row.to_string());
            }
        }
    }
    for rest in lines {
        out.push(rest.to_string());
    }
    out.join("\n")
}

fn render(entries: &[Entry], failed: &[bool], undoable: usize, days: i64, now: i64) -> String {
    if entries.is_empty() {
        return format!(
            "Nothing was done without asking in the last {days} day(s). (It happens at friday autonomy act.)"
        );
    }
    let n = entries.len();
    let mut out = format!(
        "{n} thing{} done without asking in the last {}",
        if n == 1 { "" } else { "s" },
        if days == 1 {
            "day".to_string()
        } else {
            format!("{days} days")
        }
    );
    let nfailed = failed.iter().filter(|f| **f).count();
    if nfailed > 0 {
        out.push_str(&format!(", {nfailed} failed"));
    }
    if undoable > 0 {
        out.push_str(&format!(", {undoable} can be undone"));
    }
    out.push_str(":\n");
    let today = local_dt(now).map(|t| t.date_naive());
    for (day, rows) in day_groups(entries, failed) {
        let nf = rows.iter().filter(|&&k| failed[k]).count();
        let name = match (day, today) {
            (Some(d), Some(t)) if d == t => "Today".to_string(),
            (Some(d), Some(t)) if t.pred_opt() == Some(d) => "Yesterday".to_string(),
            (Some(d), _) => d.format("%a %d %b").to_string(),
            _ => String::new(),
        };
        if nf > 0 {
            out.push_str(&format!("{name} ({nf} failed)\n"));
        } else {
            out.push_str(&format!("{name}\n"));
        }
        for k in rows {
            let e = &entries[k];
            let when = local_dt(e.at)
                .map(|t| {
                    t.format(if days > 1 { "%a %d %b %H:%M" } else { "%H:%M" })
                        .to_string()
                })
                .unwrap_or_default();
            let by =
                e.by.as_ref()
                    .map(|b| format!("  ({b})"))
                    .unwrap_or_default();
            out.push_str(&format!("  {when}  {}: {}{by}\n", e.tool, e.action));
        }
    }
    out.push_str("Files it wrote can be put back: friday undo.");
    out
}

/// One line for the brief, or nothing when nothing was done.
pub fn brief_line(state_dir: &Path, since: i64) -> Option<String> {
    let all = unasked(state_dir, since);
    if all.is_empty() {
        return None;
    }
    let shown: Vec<String> = all
        .iter()
        .rev()
        .take(3)
        .map(|e| e.action.chars().take(60).collect())
        .collect();
    Some(format!(
        "I did {} thing(s) without asking{}: {}. (friday ledger)",
        all.len(),
        if all.len() > 3 { ", the latest" } else { "" },
        shown.join("; ")
    ))
}

/// A question about what FRIDAY did on its own ("how did it go?", "what did
/// you do?"): the last day's ledger, for the answer to give in the first
/// person. None for anything else, and when nothing was done.
pub fn recall_for(request: &str, state_dir: &Path, now: i64) -> Option<String> {
    let q = request.to_lowercase();
    const ASKS: [&str; 7] = [
        "how did it go",
        "what did you do",
        "what have you done",
        "what did you get done",
        "did you do anything",
        "anything you did",
        "what have you been up to",
    ];
    if !ASKS.iter().any(|a| q.contains(a)) || q.chars().count() > 120 {
        return None;
    }
    let entries = unasked(state_dir, now - 36 * 3600);
    if entries.is_empty() {
        return None;
    }
    let mut out = String::from(
        "What FRIDAY did on its own in the last day (its own log). Answer in the first person, \
         as the one who did it, and mention that it can be undone with friday undo where that applies:\n",
    );
    for e in entries.iter().rev().take(12).rev() {
        let when = chrono::DateTime::from_timestamp(e.at, 0)
            .map(|d| {
                d.with_timezone(&chrono::Local)
                    .format("%a %H:%M")
                    .to_string()
            })
            .unwrap_or_default();
        out.push_str(&format!(
            "- {when}: {}\n",
            e.action.chars().take(120).collect::<String>()
        ));
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir() -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("ledger-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn log(d: &Path, verb: &str, action: &str, ts: &str) {
        crate::action_log::append(
            d,
            &serde_json::json!({"ts": ts, "verb": verb, "tool": "terminal", "action": action}),
        );
    }

    #[test]
    fn only_what_was_done_unasked_and_lately_is_listed() {
        let d = dir();
        log(
            &d,
            "did_without_asking",
            "mkdir -p out",
            "2026-11-30T09:00:00+00:00",
        );
        log(&d, "launch_app", "firefox", "2026-11-30T09:05:00+00:00");
        log(
            &d,
            "did_without_asking",
            "touch a.txt",
            "2026-11-29T09:00:00+00:00",
        );
        let since = chrono::DateTime::parse_from_rfc3339("2026-11-30T00:00:00+00:00")
            .unwrap()
            .timestamp();
        let got = unasked(&d, since);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].action, "mkdir -p out");
        assert!(report(&got, 1).contains("mkdir -p out"));
        assert!(brief_line(&d, since).unwrap().contains("1 thing(s)"));
        assert!(brief_line(&d, since + 86_400).is_none());
        std::fs::remove_dir_all(d).ok();
    }

    #[test]
    fn a_long_log_is_read_from_its_tail() {
        let d = dir();
        let mut text = String::new();
        for _ in 0..40_000 {
            text.push_str(
                "{\"ts\":\"2026-11-01T09:00:00+00:00\",\"verb\":\"did_without_asking\",\"tool\":\"terminal\",\"action\":\"ls -la padding padding padding padding padding padding\"}\n",
            );
        }
        text.push_str("{\"ts\":\"2026-11-30T09:00:00+00:00\",\"verb\":\"did_without_asking\",\"tool\":\"terminal\",\"action\":\"mkdir -p fresh\"}\n");
        std::fs::write(d.join(crate::action_log::FILE), text).unwrap();
        let since = chrono::DateTime::parse_from_rfc3339("2026-11-29T00:00:00+00:00")
            .unwrap()
            .timestamp();
        let got = unasked(&d, since);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].action, "mkdir -p fresh");
        std::fs::remove_dir_all(d).ok();
    }

    #[test]
    fn nothing_done_says_so() {
        assert!(report(&[], 2).contains("Nothing was done without asking"));
    }

    fn ts(day: u32, h: u32) -> i64 {
        use chrono::TimeZone;
        chrono::Local
            .with_ymd_and_hms(2026, 12, day, h, 0, 0)
            .unwrap()
            .timestamp()
    }

    fn log_at(d: &Path, verb: &str, tool: &str, action: &str, at: i64) {
        let t = chrono::DateTime::from_timestamp(at, 0)
            .unwrap()
            .to_rfc3339();
        crate::action_log::append(
            d,
            &serde_json::json!({"ts": t, "verb": verb, "tool": tool, "action": action}),
        );
    }

    #[test]
    fn header_counts_failed_and_undoable_and_rows_are_grouped_by_day() {
        let d = dir();
        let file = d.join("out.txt");
        std::fs::write(&file, "hello").unwrap();
        let sum: String = <sha2::Sha256 as sha2::Digest>::digest(b"hello")
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        let action = format!("write {}", file.display());
        std::fs::write(
            d.join("undo.jsonl"),
            format!(
                "{{\"kind\":\"file\",\"ts\":1,\"args\":[{:?},\"\",\"{sum}\"]}}\n",
                file.display().to_string()
            ),
        )
        .unwrap();
        log_at(&d, "did_without_asking", "terminal", "mkdir a", ts(2, 9));
        log_at(&d, "did_without_asking", "terminal", "rm-ish b", ts(4, 8));
        log_at(&d, "did_not_complete", "terminal", "rm-ish b", ts(4, 8));
        log_at(&d, "did_without_asking", "terminal", "touch c", ts(4, 9));
        log_at(
            &d,
            "did_without_asking",
            "filesystem.write",
            &action,
            ts(4, 10),
        );
        let now = ts(4, 12);
        let out = report_in(&d, 3, now);
        let lines: Vec<&str> = out.lines().collect();
        assert_eq!(
            lines[0],
            "4 things done without asking in the last 3 days, 1 failed, 1 can be undone:"
        );
        let two_days_ago = chrono::DateTime::from_timestamp(ts(2, 9), 0)
            .unwrap()
            .with_timezone(&chrono::Local)
            .format("%a %d %b")
            .to_string();
        assert_eq!(lines[1], two_days_ago);
        assert!(lines[2].ends_with("terminal: mkdir a"));
        assert_eq!(lines[3], "Today (1 failed)");
        // Failed first, the rest in order, rows keep their old text.
        assert!(lines[4].starts_with("  ") && lines[4].ends_with("  terminal: rm-ish b"));
        assert!(lines[5].ends_with("  terminal: touch c"));
        assert!(lines[6].ends_with(&format!("  filesystem.write: {action}")));
        assert!(lines[7].starts_with("Files it wrote"));
        std::fs::remove_dir_all(d).ok();
    }

    #[test]
    fn yesterday_is_named_and_a_clean_day_has_no_failure_note() {
        let entries = vec![
            Entry {
                at: ts(3, 9),
                tool: "t".into(),
                action: "a".into(),
                by: None,
            },
            Entry {
                at: ts(4, 9),
                tool: "t".into(),
                action: "b".into(),
                by: None,
            },
        ];
        let out = render(&entries, &[false, false], 0, 1, ts(4, 12));
        assert!(out.starts_with("2 things done without asking in the last day:\nYesterday\n"));
        assert!(out.contains("\nToday\n"));
        assert!(!out.contains("failed") && !out.contains("undone"));
    }

    #[test]
    fn a_row_names_what_set_it_going_only_when_the_line_says_so_and_only_a_known_class() {
        let d = dir();
        let now = ts(4, 12);
        let t = chrono::DateTime::from_timestamp(now - 600, 0)
            .unwrap()
            .to_rfc3339();
        let line = |extra: &str, action: &str| {
            format!(
                "{{\"ts\":\"{t}\",\"verb\":\"did_without_asking\",\"tool\":\"terminal\",\"action\":\"{action}\"{extra}}}\n"
            )
        };
        let log = [
            line("", "old line"),
            line(",\"by\":\"unit watch\"", "watched"),
            line(",\"by\":\"fix my secret goal\"", "odd"),
        ]
        .concat();
        std::fs::write(d.join(crate::action_log::FILE), log).unwrap();
        let out = report_in(&d, 1, now);
        assert!(out.contains("  terminal: old line\n"), "{out}");
        assert!(out.contains("  terminal: watched  (unit watch)\n"), "{out}");
        assert!(out.contains("  terminal: odd\n"), "{out}");
        assert!(!out.contains("secret"), "{out}");
        std::fs::remove_dir_all(d).ok();
    }

    #[test]
    fn how_did_it_go_is_answered_from_the_last_days_ledger_and_nothing_else_is() {
        let d = dir();
        let now = chrono::Utc::now().timestamp();
        let ts = chrono::DateTime::from_timestamp(now - 3600, 0)
            .unwrap()
            .to_rfc3339();
        let line = format!(
            "{{\"ts\":\"{ts}\",\"verb\":\"did_without_asking\",\"tool\":\"desktop\",\"action\":\"moved a window\"}}\n"
        );
        std::fs::write(d.join(crate::action_log::FILE), line).unwrap();
        let said = recall_for("Friday, how did it go?", &d, now).unwrap();
        assert!(said.contains("moved a window") && said.contains("first person"));
        assert!(recall_for("what is the weather", &d, now).is_none());
        assert!(recall_for("how did it go?", &dir(), now).is_none());
    }
}
