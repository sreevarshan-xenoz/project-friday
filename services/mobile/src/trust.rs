//! Earned trust summary (`friday trust`, switch: `trust-page`): reads
//! `actions.jsonl` (via [`crate::ledger::unasked`]) and undo records
//! (`undo.jsonl`, including `file_undo` entries, plus undone lessons) to show
//! how each `(tool, verb)` action class has gone over the last 30 days.
//! Read-only; never auto-promotes, auto-demotes, or changes what FRIDAY may do.

use std::collections::BTreeMap;
use std::path::Path;

/// How far back `friday trust` looks.
pub const WINDOW_DAYS: i64 = 30;
const WINDOW_SECS: i64 = WINDOW_DAYS * 86_400;
/// Clean unasked runs required before a class is noted as clean enough to keep silent.
const CLEAN_MIN_RUNS: usize = 10;

/// One undo record (from `undo.jsonl`, including `kind: "file"` from `file_undo`,
/// or a `lessons.jsonl` entry saved by `friday undo`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Undo {
    pub at: i64,
    pub kind: String,
    pub said: String,
    pub target: String,
}

/// Summary for one `(tool, verb)` action class over the last 30 days.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub tool: String,
    pub verb: String,
    pub runs: usize,
    pub undone: usize,
    pub hard_stop: bool,
    pub promotable: bool,
    pub always_allow_eligible: bool,
}

/// First word of the action (stripping `"desktop "` prefix on desktop actions,
/// and directory prefix on terminal commands).
pub fn verb_of(tool: &str, action: &str) -> String {
    let trimmed = action.trim();
    let rest = if tool == "desktop" {
        trimmed.strip_prefix("desktop ").unwrap_or(trimmed).trim()
    } else {
        trimmed
    };
    let first = rest.split_whitespace().next().unwrap_or("");
    if tool == "terminal" {
        first.rsplit('/').next().unwrap_or(first).to_string()
    } else {
        first.to_string()
    }
}

/// Pure hard-stop check for an action entry.
///
/// `autonomy::hard_stop("filesystem.write", ...)` checks `Path::exists()` on
/// disk, which would be impure and would turn true after FRIDAY created a new
/// file. Treat `filesystem.write` `"write ..."` entries as non-hard-stop here
/// (they only reach `did_without_asking` when the file did not exist), while
/// still catching explicit `"overwrite ..."` or any other tool's hard stops.
pub(crate) fn touches_hard_stop(tool: &str, action: &str) -> bool {
    if tool == "filesystem.write" {
        return verb_of(tool, action) != "write";
    }
    crate::autonomy::hard_stop(tool, action).is_some()
}

/// Whether `friday always-allow` (`friday_harmless_action`) applies to this class.
fn is_always_allow_eligible(tool: &str, verb: &str) -> bool {
    match tool {
        "windows.open" => !verb.is_empty(),
        "terminal" => matches!(verb, "xdg-open" | "gio" | "kde-open" | "wl-copy"),
        _ => false,
    }
}

/// Maps an undo record's `kind` and `said` description back to `(tool, verb)`.
pub(crate) fn undo_class(u: &Undo) -> Option<(String, String)> {
    let said_lower = u.said.to_ascii_lowercase();
    match u.kind.as_str() {
        "file" => Some(("filesystem.write".to_string(), "write".to_string())),
        "window" => Some(("desktop".to_string(), "move_window".to_string())),
        "sound" => Some(("desktop".to_string(), "volume".to_string())),
        "dnd" => Some(("desktop".to_string(), "dnd".to_string())),
        "text" => Some(("desktop".to_string(), "ui_type_text".to_string())),
        "" => {
            if said_lower.starts_with("writing ") {
                Some(("filesystem.write".to_string(), "write".to_string()))
            } else if said_lower.starts_with("moving ") {
                Some(("desktop".to_string(), "move_window".to_string()))
            } else if said_lower.contains("volume") || said_lower.contains("mute") {
                Some(("desktop".to_string(), "volume".to_string()))
            } else if said_lower.starts_with("do not disturb") {
                Some(("desktop".to_string(), "dnd".to_string()))
            } else {
                None
            }
        }
        tool => {
            let verb = verb_of(tool, &u.said);
            (!verb.is_empty()).then(|| (tool.to_string(), verb))
        }
    }
}

#[derive(Default)]
struct Acc {
    runs: usize,
    undone: usize,
    hard_stop: bool,
    always_allow_eligible: bool,
}

/// Summarizes unasked runs and undos over the last 30 days (`now - 30d ..= now`),
/// grouped by `(tool, verb)`. Pure: performs no I/O and changes no settings.
pub fn summarize(entries: &[crate::ledger::Entry], undos: &[Undo], now: i64) -> Vec<Row> {
    let since = now - WINDOW_SECS;
    let mut classes: BTreeMap<(String, String), Acc> = BTreeMap::new();

    for e in entries {
        if e.at < since {
            continue;
        }
        let verb = verb_of(&e.tool, &e.action);
        if e.tool.is_empty() || verb.is_empty() {
            continue;
        }
        let stop = touches_hard_stop(&e.tool, &e.action);
        let allow_ok = is_always_allow_eligible(&e.tool, &verb);
        let acc = classes.entry((e.tool.clone(), verb)).or_default();
        acc.runs += 1;
        acc.hard_stop |= stop;
        acc.always_allow_eligible |= allow_ok;
    }

    for u in undos {
        if u.at < since {
            continue;
        }
        if let Some(key) = undo_class(u) {
            if let Some(acc) = classes.get_mut(&key) {
                acc.undone += 1;
            }
        }
    }

    let mut rows: Vec<Row> = classes
        .into_iter()
        .map(|((tool, verb), acc)| {
            let promotable = !acc.hard_stop && acc.undone == 0 && acc.runs >= CLEAN_MIN_RUNS;
            Row {
                tool,
                verb,
                runs: acc.runs,
                undone: acc.undone,
                hard_stop: acc.hard_stop,
                promotable,
                always_allow_eligible: acc.always_allow_eligible,
            }
        })
        .collect();

    rows.sort_by(|a, b| {
        b.runs
            .cmp(&a.runs)
            .then_with(|| a.tool.cmp(&b.tool))
            .then_with(|| a.verb.cmp(&b.verb))
    });
    rows
}

fn runs_word(n: usize) -> &'static str {
    if n == 1 {
        "run"
    } else {
        "runs"
    }
}

/// Renders the plain-text trust report from summarized rows.
pub fn render(rows: &[Row]) -> String {
    render_with(rows, crate::evidence_labels::enabled())
}

pub(crate) fn render_with(rows: &[Row], evidence: bool) -> String {
    use crate::evidence_labels::{label, Stage};
    if rows.is_empty() {
        return format!("Nothing was done without asking in the last {WINDOW_DAYS} days.");
    }
    let mut out = vec![format!(
        "Earned trust (last {WINDOW_DAYS} days; read-only, nothing changes on its own):"
    )];
    for r in rows {
        let verdict = if r.hard_stop {
            format!(
                "hard stop: {} {}, always asks (never promotable)",
                r.runs,
                runs_word(r.runs)
            )
        } else if r.undone > 0 {
            let base = format!("undone {} of {}", r.undone, r.runs);
            if evidence {
                format!("{base} ({})", label(Stage::Failed, Some(&base)))
            } else {
                base
            }
        } else {
            let base = format!("clean: {} {}, no undo", r.runs, runs_word(r.runs));
            if evidence {
                format!("{base} ({})", label(Stage::Claimed, None))
            } else {
                base
            }
        };
        out.push(format!("  {} / {}: {verdict}", r.tool, r.verb));
        if r.promotable {
            let suggestion = if r.always_allow_eligible {
                "choose Always allow when asked to keep it silent for 30 days (friday always-allow list)"
            } else {
                "nothing to change (already runs without asking at friday autonomy act)"
            };
            out.push(format!("    suggestion: {suggestion}"));
        }
    }
    out.join("\n")
}

fn parse_ts(v: &serde_json::Value) -> Option<i64> {
    if let Some(s) = v.as_str() {
        chrono::DateTime::parse_from_rfc3339(s)
            .ok()
            .map(|d| d.timestamp())
    } else {
        v.as_i64()
    }
}

/// Reads undo records since `since` from `undo.jsonl` (including `kind: "file"`
/// entries from `file_undo`) and `lessons.jsonl` (`"the person undid it"`).
pub fn load_undos(state_dir: &Path, since: i64) -> Vec<Undo> {
    let mut out = Vec::new();
    let undo_text = std::fs::read_to_string(state_dir.join("undo.jsonl")).unwrap_or_default();
    for v in undo_text
        .lines()
        .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
    {
        let Some(at) = parse_ts(&v["ts"]) else {
            continue;
        };
        if at < since {
            continue;
        }
        out.push(Undo {
            at,
            kind: v["kind"].as_str().unwrap_or("").to_string(),
            said: v["said"].as_str().unwrap_or("").to_string(),
            target: v["args"][0].as_str().unwrap_or("").to_string(),
        });
    }

    let lessons_text = std::fs::read_to_string(state_dir.join("lessons.jsonl")).unwrap_or_default();
    for v in lessons_text
        .lines()
        .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
    {
        if v["failed"].as_str() != Some("the person undid it") {
            continue;
        }
        let Some(at) = parse_ts(&v["ts"]) else {
            continue;
        };
        if at < since {
            continue;
        }
        out.push(Undo {
            at,
            kind: String::new(),
            said: v["goal"].as_str().unwrap_or("").to_string(),
            target: String::new(),
        });
    }
    out
}

/// Reads `actions.jsonl` and undo records in `state_dir` and renders `friday trust`.
pub fn report(state_dir: &Path, now: i64) -> String {
    let since = now - WINDOW_SECS;
    let entries = crate::ledger::unasked(state_dir, since);
    let undos = load_undos(state_dir, since);
    render(&summarize(&entries, &undos, now))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ledger::Entry;

    const NOW: i64 = 1_800_000_000;

    fn entry(tool: &str, action: &str, days_ago: i64) -> Entry {
        Entry {
            at: NOW - days_ago * 86_400,
            tool: tool.to_string(),
            action: action.to_string(),
            by: None,
        }
    }

    fn undo(kind: &str, said: &str, target: &str, days_ago: i64) -> Undo {
        Undo {
            at: NOW - days_ago * 86_400,
            kind: kind.to_string(),
            said: said.to_string(),
            target: target.to_string(),
        }
    }

    #[test]
    fn clean_class_with_at_least_ten_runs_suggests_once() {
        let mut entries: Vec<Entry> = (0..12)
            .map(|i| entry("terminal", &format!("mkdir -p dir_{i}"), i % 10))
            .collect();
        entries.extend((0..10).map(|i| entry("windows.open", "firefox", i)));
        let rows = summarize(&entries, &[], NOW);
        assert_eq!(rows.len(), 2);

        assert_eq!(rows[0].tool, "terminal");
        assert_eq!(rows[0].verb, "mkdir");
        assert_eq!(rows[0].runs, 12);
        assert_eq!(rows[0].undone, 0);
        assert!(!rows[0].hard_stop);
        assert!(rows[0].promotable);

        assert_eq!(rows[1].tool, "windows.open");
        assert_eq!(rows[1].verb, "firefox");
        assert_eq!(rows[1].runs, 10);
        assert!(rows[1].promotable);
        assert!(rows[1].always_allow_eligible);

        let text = render(&rows);
        assert!(text.contains("clean: 12 runs, no undo"), "{text}");
        assert!(text.contains("nothing to change"), "{text}");
        assert!(text.contains("clean: 10 runs, no undo"), "{text}");
        assert!(text.contains("friday always-allow"), "{text}");
    }

    #[test]
    fn undone_class_reports_ratio_and_is_not_promotable() {
        let entries: Vec<Entry> = (0..9)
            .map(|i| entry("filesystem.write", &format!("write /tmp/f{i}.txt"), 1))
            .collect();
        let undos = vec![
            undo("file", "writing f1.txt", "/tmp/f1.txt", 1),
            undo("file", "writing f2.txt", "/tmp/f2.txt", 2),
        ];
        let rows = summarize(&entries, &undos, NOW);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].runs, 9);
        assert_eq!(rows[0].undone, 2);
        assert!(!rows[0].promotable);

        let text = render(&rows);
        assert!(text.contains("undone 2 of 9"), "{text}");
        assert!(!text.contains("suggestion:"), "{text}");
        // Do not claim FRIDAY asks again unless that is already true.
        assert!(!text.contains("FRIDAY now asks about this again"), "{text}");
    }

    #[test]
    fn too_few_runs_is_clean_but_not_promotable() {
        let entries: Vec<Entry> = (0..5)
            .map(|i| entry("desktop", &format!("move_window {{\"i\":{i}}}"), 1))
            .collect();
        let rows = summarize(&entries, &[], NOW);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].runs, 5);
        assert_eq!(rows[0].undone, 0);
        assert!(!rows[0].promotable);

        let text = render(&rows);
        assert!(text.contains("clean: 5 runs, no undo"), "{text}");
        assert!(!text.contains("suggestion:"), "{text}");
    }

    #[test]
    fn hard_stop_class_is_never_promotable() {
        let entries: Vec<Entry> = (0..12)
            .map(|i| entry("terminal", &format!("rm -rf /tmp/old_{i}"), 1))
            .chain((0..10).map(|_| entry("desktop", "close_window {\"target\":\"kitty\"}", 1)))
            .collect();
        let rows = summarize(&entries, &[], NOW);
        assert_eq!(rows.len(), 2);
        for row in &rows {
            assert!(row.hard_stop, "{row:?}");
            assert!(!row.promotable, "{row:?}");
        }
        let text = render(&rows);
        assert!(text.contains("hard stop"), "{text}");
        assert!(!text.contains("suggestion:"), "{text}");
        assert!(!text.contains("always-allow"), "{text}");
    }

    #[test]
    fn entries_and_undos_older_than_thirty_days_are_ignored() {
        let mut entries: Vec<Entry> = (0..10).map(|_| entry("terminal", "ls -la", 31)).collect();
        entries.push(entry("terminal", "ls -la", 2));
        let undos = vec![undo("terminal", "ls -la", "", 35)];
        let rows = summarize(&entries, &undos, NOW);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].runs, 1);
        assert_eq!(rows[0].undone, 0);
    }

    #[test]
    fn report_reads_actions_undo_and_lessons_from_state_dir() {
        let d = std::env::temp_dir().join(format!("friday-trust-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&d).unwrap();
        let ts = chrono::DateTime::from_timestamp(NOW - 3600, 0)
            .unwrap()
            .to_rfc3339();
        let mut actions = String::new();
        for i in 0..10 {
            actions.push_str(&format!(
                "{{\"ts\":\"{ts}\",\"verb\":\"did_without_asking\",\"tool\":\"terminal\",\"action\":\"mkdir -p d{i}\"}}\n"
            ));
        }
        actions.push_str(&format!(
            "{{\"ts\":\"{ts}\",\"verb\":\"did_without_asking\",\"tool\":\"desktop\",\"action\":\"move_window {{\\\"target\\\":\\\"kitty\\\"}}\"}}\n"
        ));
        std::fs::write(d.join(crate::action_log::FILE), actions).unwrap();
        std::fs::write(
            d.join("undo.jsonl"),
            format!("{{\"ts\":\"{ts}\",\"said\":\"moving kitty to workspace 2\",\"kind\":\"window\",\"args\":[\"0x1\",\"1\"]}}\n"),
        )
        .unwrap();
        let out = report(&d, NOW);
        assert!(
            out.contains("terminal / mkdir: clean: 10 runs, no undo"),
            "{out}"
        );
        assert!(
            out.contains("desktop / move_window: undone 1 of 1"),
            "{out}"
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn trust_rows_never_claim_checked_without_a_check_and_name_failures() {
        let entries = vec![
            entry("terminal", "mkdir -p a", 1),
            entry("desktop", "move_window {\"target\":\"kitty\"}", 1),
        ];
        let undos = vec![undo("window", "moving kitty", "0x1", 1)];
        let rows = summarize(&entries, &undos, NOW);
        let on = render_with(&rows, true);
        assert!(
            on.contains("reported done by the agent, nothing checked it"),
            "{on}"
        );
        assert!(on.contains("failed: undone 1 of 1"), "{on}");
        assert!(
            !on.contains("checked:"),
            "unasked log rows have no check and must never be called checked: {on}"
        );

        let off = render_with(&rows, false);
        assert!(!off.contains("reported done by the agent"), "{off}");
        assert!(off.contains("clean: 1 run, no undo"), "{off}");
    }
}
