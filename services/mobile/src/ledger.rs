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
}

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
            })
        })
        .collect()
}

/// The list for `friday ledger`.
pub fn report(entries: &[Entry], days: i64) -> String {
    if entries.is_empty() {
        return format!(
            "Nothing was done without asking in the last {days} day(s). (It happens at friday autonomy act.)"
        );
    }
    let mut out = format!(
        "{} thing(s) done without asking in the last {days} day(s):\n",
        entries.len()
    );
    for e in entries {
        let when = chrono::DateTime::from_timestamp(e.at, 0)
            .map(|t| {
                t.with_timezone(&chrono::Local)
                    .format(if days > 1 { "%a %d %b %H:%M" } else { "%H:%M" })
                    .to_string()
            })
            .unwrap_or_default();
        out.push_str(&format!("  {when}  {}: {}\n", e.tool, e.action));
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
