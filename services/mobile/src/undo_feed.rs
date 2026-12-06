//! Phone feed of recent things FRIDAY did on its own (`actions.jsonl`) and
//! file-level undo from the phone (`file_undo` + `undo.jsonl`).
//!
//! Reads the latest `did_without_asking` entries, masks secrets, caps each
//! line at 120 characters, and marks an entry undoable only when a valid
//! `file_undo` record still matches the file on disk and the action is not a
//! hard stop. Hard-stop actions are never undone from the phone.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Feature switch name (`friday feature phone-undo-feed off`).
pub const FEATURE: &str = "phone-undo-feed";

/// Feature switch name (`friday feature arrive-card off`).
pub const ARRIVE_FEATURE: &str = "arrive-card";

/// Most entries returned to the phone.
pub const MAX_ENTRIES: usize = 10;

/// How many recent entries are still searchable when an Undo tap arrives.
const UNDO_LOOKBACK: usize = 50;

/// Most characters per line sent to the phone.
pub const MAX_LINE_CHARS: usize = 120;

/// One item in the phone's "FRIDAY did X" feed.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct FeedEntry {
    pub id: String,
    pub what: String,
    pub when: String,
    pub ts: i64,
    pub undoable: bool,
}

/// The feed payload sent to the phone.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Feed {
    pub entries: Vec<FeedEntry>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub off: bool,
}

/// Result of a phone Undo request (`done` / `can't`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct UndoReply {
    pub id: String,
    pub ok: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

struct ParsedAction {
    id: String,
    ts: i64,
    tool: String,
    action: String,
    ok: bool,
}

#[derive(Clone)]
struct UndoRecord {
    line_idx: usize,
    path: String,
    copy: String,
    written: String,
}

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn entry_id(raw_line: &str, occ: usize) -> String {
    let mut hasher = Sha256::new();
    hasher.update(occ.to_le_bytes());
    hasher.update(b":");
    hasher.update(raw_line.as_bytes());
    let digest = hasher.finalize();
    digest[..8].iter().map(|b| format!("{b:02x}")).collect()
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

fn clean_and_cap(text: &str) -> String {
    let (masked, _) = friday_goal_execution::mask_secrets(text);
    let single_line: String = masked
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let collapsed = single_line.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.chars().count() <= MAX_LINE_CHARS {
        return collapsed;
    }
    let cut: String = collapsed.chars().take(MAX_LINE_CHARS - 1).collect();
    format!("{}…", cut.trim_end())
}

fn format_when(ts: i64, now: i64) -> String {
    let Some(dt) = chrono::DateTime::from_timestamp(ts, 0) else {
        return String::new();
    };
    let local = dt.with_timezone(&chrono::Local);
    let same_day = chrono::DateTime::from_timestamp(now, 0)
        .map(|n| n.with_timezone(&chrono::Local).date_naive() == local.date_naive())
        .unwrap_or(false);
    let fmt = if same_day { "%H:%M" } else { "%b %d %H:%M" };
    local.format(fmt).to_string()
}

/// Pure hard-stop check for an action log entry, matching `trust::touches_hard_stop`
/// plus blocking login/startup and secret-path writes from the phone.
fn is_hard_stop(tool: &str, action: &str) -> bool {
    if tool == "filesystem.write" {
        let Some(path) = action.strip_prefix("write ").map(str::trim) else {
            return true;
        };
        if path.is_empty() {
            return true;
        }
        return crate::autonomy::runs_at_login(path)
            || crate::autonomy::is_secret_path(Path::new(path)).is_some();
    }
    crate::autonomy::hard_stop(tool, action).is_some()
}

fn write_path_of(tool: &str, action: &str) -> Option<String> {
    if tool != "filesystem.write" {
        return None;
    }
    let path = action.strip_prefix("write ")?.trim();
    (!path.is_empty()).then(|| path.to_string())
}

fn recent_actions(state_dir: &Path, limit: usize) -> Vec<ParsedAction> {
    let text = crate::ledger::tail_of(&state_dir.join(crate::action_log::FILE));
    let mut counts: HashMap<&str, usize> = HashMap::new();
    let mut out = Vec::new();
    // Actions that were allowed without asking but then failed, and how many
    // times: each takes out the latest matching entry, not every earlier one.
    let mut failed: HashMap<(String, String), usize> = HashMap::new();
    for line in text.lines() {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(line) {
            if v["verb"] == "did_not_complete" {
                *failed
                    .entry((
                        v["tool"].as_str().unwrap_or("").to_string(),
                        v["action"].as_str().unwrap_or("").to_string(),
                    ))
                    .or_insert(0) += 1;
            }
        }
    }
    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        let occ = counts.entry(line).or_insert(0);
        let idx = *occ;
        *occ += 1;
        let Ok(v) = serde_json::from_str::<serde_json::Value>(line) else {
            continue;
        };
        if v["verb"] != "did_without_asking" {
            continue;
        }
        let Some(ts) = v["ts"]
            .as_str()
            .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
            .map(|d| d.timestamp())
        else {
            continue;
        };
        let tool = v["tool"].as_str().unwrap_or("").to_string();
        let action = v["action"].as_str().unwrap_or("").to_string();
        out.push(ParsedAction {
            id: entry_id(line, idx),
            ts,
            tool,
            action,
            ok: v.get("ok").and_then(serde_json::Value::as_bool) != Some(false),
        });
    }
    // Newest first: each failure takes out the latest matching entry.
    let mut kept: Vec<ParsedAction> = Vec::new();
    for a in out.into_iter().rev() {
        match failed.get_mut(&(a.tool.clone(), a.action.clone())) {
            Some(n) if *n > 0 => *n -= 1,
            _ => kept.push(a),
        }
    }
    kept.truncate(limit);
    kept
}

fn file_undo_records(state_dir: &Path) -> Vec<UndoRecord> {
    let text = std::fs::read_to_string(state_dir.join("undo.jsonl")).unwrap_or_default();
    text.lines()
        .enumerate()
        .filter(|(_, l)| !l.trim().is_empty())
        .filter_map(|(line_idx, l)| {
            let v: serde_json::Value = serde_json::from_str(l).ok()?;
            if v.get("kind")?.as_str()? != "file" {
                return None;
            }
            let args = v.get("args")?.as_array()?;
            let path = args.first()?.as_str()?.to_string();
            let copy = args.get(1)?.as_str()?.to_string();
            let written = args.get(2)?.as_str()?.to_string();
            if path.is_empty() || written.is_empty() {
                return None;
            }
            Some(UndoRecord {
                line_idx,
                path,
                copy,
                written,
            })
        })
        .collect()
}

/// True when `record` can still be put back by `file_undo::undo`.
fn undo_ready(state_dir: &Path, record: &UndoRecord) -> bool {
    if !record.copy.is_empty() {
        let Ok(copies) = crate::file_undo::copies_dir(state_dir).canonicalize() else {
            return false;
        };
        let Ok(copy) = Path::new(&record.copy).canonicalize() else {
            return false;
        };
        if copy.parent() != Some(copies.as_path()) || !copy.is_file() {
            return false;
        }
    }
    let Ok(now) = std::fs::read(&record.path) else {
        return false;
    };
    sha256_hex(&now) == record.written
}

fn find_matching_undo<'a>(
    state_dir: &Path,
    records: &'a [UndoRecord],
    used: &HashSet<usize>,
    entry: &ParsedAction,
) -> Option<&'a UndoRecord> {
    if !entry.ok || is_hard_stop(&entry.tool, &entry.action) {
        return None;
    }
    let path = write_path_of(&entry.tool, &entry.action)?;
    records
        .iter()
        .rev()
        .find(|r| !used.contains(&r.line_idx) && r.path == path && undo_ready(state_dir, r))
}

/// Count completed `did_without_asking` entries since `since_unix` (seconds),
/// leaving out actions that did not complete. Returns 0 when `arrive-card` is off.
pub fn count_since(state_dir: &Path, since_unix: i64) -> usize {
    count_since_with(state_dir, since_unix, crate::features::on(ARRIVE_FEATURE))
}

pub(crate) fn count_since_with(state_dir: &Path, since_unix: i64, enabled: bool) -> usize {
    if !enabled || since_unix <= 0 {
        return 0;
    }
    recent_actions(state_dir, usize::MAX)
        .into_iter()
        .filter(|a| a.ok && a.ts >= since_unix)
        .count()
}

/// `(ts, tool, action)` for each `did_without_asking` entry since `since`
/// (unix seconds) that can still be undone, newest first.
pub(crate) fn undoable_entries_since(state_dir: &Path, since: i64) -> Vec<(i64, String, String)> {
    let records = file_undo_records(state_dir);
    let mut used = HashSet::new();
    let mut out = Vec::new();
    for a in recent_actions(state_dir, usize::MAX) {
        if let Some(rec) = find_matching_undo(state_dir, &records, &used, &a) {
            used.insert(rec.line_idx);
            if a.ts >= since {
                out.push((a.ts, a.tool, a.action));
            }
        }
    }
    out
}

/// How many entries since `since` (unix seconds) can still be undone.
pub fn undoable_since(state_dir: &Path, since: i64) -> usize {
    undoable_entries_since(state_dir, since).len()
}

/// Reads the last [`MAX_ENTRIES`] things FRIDAY did on its own from `state_dir`.
pub fn read(state_dir: &Path, now: i64) -> Feed {
    read_with(state_dir, now, crate::features::on(FEATURE))
}

pub(crate) fn read_with(state_dir: &Path, now: i64, enabled: bool) -> Feed {
    if !enabled {
        return Feed {
            entries: Vec::new(),
            off: true,
        };
    }
    let actions = recent_actions(state_dir, MAX_ENTRIES);
    let records = file_undo_records(state_dir);
    let mut used = HashSet::new();
    let entries = actions
        .into_iter()
        .map(|a| {
            let undoable = if let Some(rec) = find_matching_undo(state_dir, &records, &used, &a) {
                used.insert(rec.line_idx);
                true
            } else {
                false
            };
            let raw = if a.tool.is_empty() {
                a.action
            } else {
                format!("{}: {}", a.tool, a.action)
            };
            FeedEntry {
                id: a.id,
                what: clean_and_cap(&raw),
                when: format_when(a.ts, now),
                ts: a.ts,
                undoable,
            }
        })
        .collect();
    Feed {
        entries,
        off: false,
    }
}

/// Undoes one feed entry by `id`, reusing `file_undo::undo`.
pub fn undo(state_dir: &Path, id: &str) -> UndoReply {
    undo_with(state_dir, id, crate::features::on(FEATURE))
}

pub(crate) fn undo_with(state_dir: &Path, id: &str, enabled: bool) -> UndoReply {
    let fail = |msg: &str| UndoReply {
        id: id.to_string(),
        ok: false,
        message: None,
        error: Some(clean_and_cap(msg)),
    };
    if !enabled {
        return fail("the phone undo feed is turned off");
    }
    if !valid_id(id) {
        return fail("bad entry id");
    }
    let actions = recent_actions(state_dir, UNDO_LOOKBACK);
    let Some(entry) = actions.iter().find(|a| a.id == id) else {
        return fail("that action is no longer in the recent feed");
    };
    if is_hard_stop(&entry.tool, &entry.action) {
        return fail("hard-stop actions can't be undone from the phone");
    }
    if !entry.ok || entry.tool != "filesystem.write" {
        return fail("this action can't be undone from the phone");
    }
    let Some(path) = write_path_of(&entry.tool, &entry.action) else {
        return fail("this action can't be undone from the phone");
    };
    let records = file_undo_records(state_dir);
    let Some(rec) = records.iter().rev().find(|r| r.path == path) else {
        return fail("no kept undo record for that file");
    };
    match crate::file_undo::undo(state_dir, Path::new(&rec.path), &rec.copy, &rec.written) {
        Ok(msg) => {
            let target_path = rec.path.clone();
            let target_copy = rec.copy.clone();
            let target_written = rec.written.clone();
            crate::desktop_tool::with_undo_journal(state_dir, |lines| {
                let pos = lines.iter().rposition(|l| {
                    serde_json::from_str::<serde_json::Value>(l)
                        .ok()
                        .is_some_and(|v| {
                            v.get("kind").and_then(|x| x.as_str()) == Some("file")
                                && v.get("args")
                                    .and_then(|x| x.as_array())
                                    .is_some_and(|args| {
                                        args.first().and_then(|x| x.as_str())
                                            == Some(target_path.as_str())
                                            && args.get(1).and_then(|x| x.as_str())
                                                == Some(target_copy.as_str())
                                            && args.get(2).and_then(|x| x.as_str())
                                                == Some(target_written.as_str())
                                    })
                        })
                });
                let mut lines = lines;
                if let Some(i) = pos {
                    lines.remove(i);
                }
                lines
            });
            UndoReply {
                id: id.to_string(),
                ok: true,
                message: Some(clean_and_cap(&msg)),
                error: None,
            }
        }
        Err(e) => fail(&e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn dir() -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("friday-undo-feed-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn log_unasked(d: &Path, ts: &str, tool: &str, action: &str) {
        crate::action_log::append(
            d,
            &json!({
                "ts": ts,
                "verb": "did_without_asking",
                "tool": tool,
                "action": action,
                "ok": true,
            }),
        );
    }

    #[test]
    fn an_action_that_failed_is_left_out_of_the_feed() {
        let d = dir();
        log_unasked(
            &d,
            "2026-12-04T10:00:00+00:00",
            "filesystem.write",
            "write /tmp/a.txt",
        );
        log_unasked(
            &d,
            "2026-12-04T10:01:00+00:00",
            "filesystem.write",
            "write /tmp/a.txt",
        );
        crate::action_log::append(
            &d,
            &json!({"ts": "2026-12-04T10:01:01+00:00", "verb": "did_not_complete",
                    "tool": "filesystem.write", "action": "write /tmp/a.txt", "ok": false}),
        );
        let feed = read_with(&d, 1_800_000_000, true);
        // Two were allowed, one failed: one entry is left, not none.
        assert_eq!(feed.entries.len(), 1, "{feed:?}");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Built at run time so no secret-looking text sits in the source.
    fn fake_token() -> String {
        ["super", "secret", "value", "123"].concat()
    }

    #[test]
    fn reads_latest_ten_masks_secrets_and_caps_at_120_chars() {
        let d = dir();
        let ts = "2026-12-04T10:00:00+00:00";
        crate::action_log::append(&d, &json!({"ts": ts, "verb": "focus_window", "ok": true}));
        for i in 0..12 {
            log_unasked(
                &d,
                ts,
                "power-profile",
                &format!("step {i} --token={} {}", fake_token(), "x".repeat(130)),
            );
        }
        let feed = read_with(&d, 1_796_378_400, true);
        assert!(!feed.off);
        assert_eq!(feed.entries.len(), MAX_ENTRIES);
        assert!(feed.entries[0].what.contains("step 11"));
        assert!(feed.entries[9].what.contains("step 2"));
        for e in &feed.entries {
            assert!(e.what.chars().count() <= MAX_LINE_CHARS);
            assert!(!e.what.contains(&fake_token()));
            assert!(e.what.contains("[secret masked]"));
            assert!(!e.undoable);
            assert!(valid_id(&e.id));
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn kept_copy_offers_undo_and_restores_file_while_non_file_is_text_only() {
        let d = dir();
        let ts = "2026-12-04T10:00:00+00:00";
        let file = d.join("notes.txt");
        std::fs::write(&file, "before").unwrap();
        let before = crate::file_undo::before_write(&d, &file).unwrap();
        std::fs::write(&file, "after").unwrap();
        let undo_entry = crate::file_undo::entry(&file, &before).unwrap();
        crate::desktop_tool::append_undo(&d, &undo_entry);

        log_unasked(
            &d,
            ts,
            "filesystem.write",
            &format!("write {}", file.display()),
        );
        log_unasked(&d, ts, "power-profile", "set power-saver");

        let feed = read_with(&d, 1_796_378_400, true);
        assert_eq!(feed.entries.len(), 2);
        // Newest first.
        assert!(!feed.entries[0].undoable);
        assert!(feed.entries[1].undoable);

        let reply = undo_with(&d, &feed.entries[1].id, true);
        assert!(reply.ok, "{reply:?}");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "before");

        // Once undone, the entry no longer offers Undo and a repeat fails cleanly.
        let feed_after = read_with(&d, 1_796_378_400, true);
        assert!(!feed_after.entries[1].undoable);
        assert!(!undo_with(&d, &feed.entries[1].id, true).ok);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn new_file_write_is_removed_on_undo_and_edited_file_is_refused() {
        let d = dir();
        let ts = "2026-12-04T10:00:00+00:00";
        let file = d.join("fresh.txt");
        let before = crate::file_undo::before_write(&d, &file).unwrap();
        std::fs::write(&file, "created").unwrap();
        let undo_entry = crate::file_undo::entry(&file, &before).unwrap();
        crate::desktop_tool::append_undo(&d, &undo_entry);
        log_unasked(
            &d,
            ts,
            "filesystem.write",
            &format!("write {}", file.display()),
        );

        let feed = read_with(&d, 1_796_378_400, true);
        assert!(feed.entries[0].undoable);

        // Editing the file afterwards blocks undo.
        std::fs::write(&file, "user edit").unwrap();
        let feed_edited = read_with(&d, 1_796_378_400, true);
        assert!(!feed_edited.entries[0].undoable);
        let denied = undo_with(&d, &feed.entries[0].id, true);
        assert!(!denied.ok);
        assert!(denied.error.unwrap_or_default().contains("changed"));

        // Restoring original hash lets undo remove the newly created file.
        std::fs::write(&file, "created").unwrap();
        let ok = undo_with(&d, &feed.entries[0].id, true);
        assert!(ok.ok, "{ok:?}");
        assert!(!file.exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn hard_stop_actions_are_never_undoable_from_the_phone() {
        let d = dir();
        let ts = "2026-12-04T10:00:00+00:00";
        let login_file = d.join(".bashrc");
        std::fs::write(&login_file, "old").unwrap();
        let before = crate::file_undo::before_write(&d, &login_file).unwrap();
        std::fs::write(&login_file, "new").unwrap();
        let undo_entry = crate::file_undo::entry(&login_file, &before).unwrap();
        crate::desktop_tool::append_undo(&d, &undo_entry);
        log_unasked(
            &d,
            ts,
            "filesystem.write",
            &format!("write {}", login_file.display()),
        );

        let feed = read_with(&d, 1_796_378_400, true);
        assert_eq!(feed.entries.len(), 1);
        assert!(!feed.entries[0].undoable);
        let reply = undo_with(&d, &feed.entries[0].id, true);
        assert!(!reply.ok);
        assert_eq!(std::fs::read_to_string(&login_file).unwrap(), "new");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn feature_off_returns_empty_and_refuses_undo() {
        let d = dir();
        log_unasked(
            &d,
            "2026-12-04T10:00:00+00:00",
            "power-profile",
            "set power-saver",
        );
        let feed = read_with(&d, 1_796_378_400, false);
        assert!(feed.off);
        assert!(feed.entries.is_empty());
        assert!(!undo_with(&d, "0123456789abcdef", false).ok);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn arrive_count_filters_by_since_subtracts_incomplete_and_respects_switch() {
        let d = dir();
        // 2026-12-04T10:00:00Z = 1796378400
        log_unasked(
            &d,
            "2026-12-04T09:50:00+00:00",
            "power-profile",
            "before away",
        );
        log_unasked(
            &d,
            "2026-12-04T10:05:00+00:00",
            "power-profile",
            "set power-saver",
        );
        log_unasked(
            &d,
            "2026-12-04T10:06:00+00:00",
            "filesystem.write",
            "write /tmp/x.txt",
        );
        crate::action_log::append(
            &d,
            &json!({"ts": "2026-12-04T10:06:01+00:00", "verb": "did_not_complete",
                    "tool": "filesystem.write", "action": "write /tmp/x.txt", "ok": false}),
        );
        let since = 1_796_378_400;
        assert_eq!(count_since_with(&d, since, true), 1);
        assert_eq!(count_since_with(&d, since, false), 0);
        assert_eq!(count_since_with(&d, 0, true), 0);
        let _ = std::fs::remove_dir_all(&d);
    }
}
