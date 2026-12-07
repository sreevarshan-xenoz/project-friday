//! Append-only per-project decisions journal (switch: `decisions`).
//!
//! Each project's decisions live in `<state dir>/decisions/<project-id>.jsonl`
//! (owner-only `0600`). Older records are never rewritten: `superseded_by` is
//! derived on read from later `supersedes` records, and revocation appends a
//! separate `revoked: true` event record. Saving a decision creates no task and
//! authorizes nothing.

use std::collections::HashMap;
use std::fmt;
use std::path::{Path, PathBuf};

use friday_goal_execution::shared_tokens;
use serde::{Deserialize, Serialize};

/// Feature switch name (`friday feature decisions on|off`).
pub const FEATURE: &str = "decisions";

/// One line in `<state dir>/decisions/<project-id>.jsonl`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Record {
    pub id: String,
    #[serde(default)]
    pub text: String,
    pub timestamp: i64,
    #[serde(default)]
    pub source_ask_id: Option<String>,
    #[serde(default)]
    pub supersedes: Option<String>,
    #[serde(default)]
    pub revoked: bool,
}

/// Kind of journal record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecordKind {
    Decision,
    Revoked,
}

impl Record {
    pub fn kind(&self) -> RecordKind {
        if self.revoked {
            RecordKind::Revoked
        } else {
            RecordKind::Decision
        }
    }
}

/// Derived decision view returned when reading the journal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Decision {
    pub id: String,
    pub text: String,
    pub timestamp: i64,
    pub age_secs: i64,
    pub source_ask_id: Option<String>,
    pub provenance: String,
    pub supersedes: Option<String>,
    pub superseded_by: Option<String>,
    pub revoked: bool,
}

impl Decision {
    pub fn is_active(&self) -> bool {
        !self.revoked && self.superseded_by.is_none()
    }
}

/// Outcome of remembering a decision.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RememberResult {
    pub decision: Decision,
    pub created: bool,
    pub related: Vec<Decision>,
}

/// Outcome of revoking a decision.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RevokeResult {
    pub id: String,
    pub already_revoked: bool,
}

#[derive(Debug)]
pub enum DecisionError {
    Disabled,
    InvalidInput(String),
    NotFound(String),
    InvalidState(String),
    Io(std::io::Error),
}

impl fmt::Display for DecisionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Disabled => {
                write!(
                    f,
                    "The decisions journal is turned off (friday feature decisions on)."
                )
            }
            Self::InvalidInput(msg) | Self::NotFound(msg) | Self::InvalidState(msg) => {
                write!(f, "{msg}")
            }
            Self::Io(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for DecisionError {}

impl From<std::io::Error> for DecisionError {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e)
    }
}

/// Derive the `<project-id>` file key from a project folder path, reusing the
/// folder identity from `project.rs` / `thoughts::project_name`.
pub fn project_id(folder: &Path) -> Option<String> {
    let raw = folder.to_string_lossy();
    let name = crate::thoughts::project_name(&raw);
    if name.is_empty() || name == "." || name == ".." || name == "/" || name == "\\" {
        return None;
    }
    let clean: String = name
        .to_lowercase()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.' {
                c
            } else {
                '-'
            }
        })
        .collect();
    let clean = clean.trim_matches('.');
    if clean.is_empty() {
        return None;
    }
    // Two folders can share a name (~/a/site, ~/b/site): the path's FNV-1a
    // hash keeps their journals apart.
    let path = std::fs::canonicalize(folder).unwrap_or_else(|_| folder.to_path_buf());
    let mut h: u64 = 0xcbf29ce484222325;
    for b in path.to_string_lossy().bytes() {
        h = (h ^ u64::from(b)).wrapping_mul(0x100000001b3);
    }
    Some(format!("{clean}-{:08x}", h as u32))
}

pub fn dir(state_dir: &Path) -> PathBuf {
    state_dir.join("decisions")
}

pub fn file_for(state_dir: &Path, project_id: &str) -> PathBuf {
    dir(state_dir).join(format!("{project_id}.jsonl"))
}

fn valid_project_id(project_id: &str) -> bool {
    !project_id.is_empty()
        && project_id != "."
        && project_id != ".."
        && !project_id.contains('/')
        && !project_id.contains('\\')
        && !project_id.contains('\0')
        && !project_id.contains(':')
}

fn ensure_dir(path: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(path)
    }
    #[cfg(not(unix))]
    {
        std::fs::create_dir_all(path)
    }
}

fn parse_records(raw: &str) -> Vec<Record> {
    raw.lines()
        .filter_map(|line| {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                return None;
            }
            serde_json::from_str::<Record>(trimmed).ok()
        })
        .collect()
}

fn read_records(path: &Path) -> Vec<Record> {
    let Ok(raw) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    parse_records(&raw)
}

fn derive(records: Vec<Record>, now: i64) -> Vec<Decision> {
    let mut out: Vec<Decision> = Vec::new();
    let mut index_by_id: HashMap<String, usize> = HashMap::new();

    for r in records {
        if r.kind() == RecordKind::Revoked {
            if let Some(&idx) = index_by_id.get(&r.id) {
                out[idx].revoked = true;
            }
            continue;
        }
        if index_by_id.contains_key(&r.id) {
            continue;
        }
        let target = r.supersedes.clone();
        let provenance = match r
            .source_ask_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            Some(ask) => format!("ask:{ask}"),
            None => "manual".to_string(),
        };
        let decision = Decision {
            id: r.id.clone(),
            text: r.text,
            timestamp: r.timestamp,
            age_secs: (now - r.timestamp).max(0),
            source_ask_id: r.source_ask_id,
            provenance,
            supersedes: r.supersedes,
            superseded_by: None,
            revoked: false,
        };
        let idx = out.len();
        index_by_id.insert(r.id, idx);
        out.push(decision);

        if let Some(target_id) = target {
            if let Some(&target_idx) = index_by_id.get(&target_id) {
                out[target_idx].superseded_by = Some(out[idx].id.clone());
            }
        }
    }

    out
}

/// Human-readable age label from elapsed seconds.
pub fn format_age(age_secs: i64) -> String {
    let s = age_secs.max(0);
    match s {
        0..=59 => "just now".to_string(),
        60..=3599 => format!("{}m ago", s / 60),
        3600..=86_399 => format!("{}h ago", s / 3600),
        _ => format!("{}d ago", s / 86_400),
    }
}

/// Active decisions in the same list sharing at least one significant word with `text`.
pub fn related_active(decisions: &[Decision], self_id: &str, text: &str) -> Vec<Decision> {
    decisions
        .iter()
        .filter(|d| d.is_active() && d.id != self_id && shared_tokens(text, &d.text) > 0)
        .cloned()
        .collect()
}

/// Save a decision to `<state_dir>/decisions/<project_id>.jsonl`.
pub fn remember(
    state_dir: &Path,
    project_id: &str,
    text: &str,
    source_ask_id: Option<&str>,
    supersedes: Option<&str>,
    now: i64,
) -> Result<RememberResult, DecisionError> {
    remember_if_enabled(
        state_dir,
        project_id,
        text,
        source_ask_id,
        supersedes,
        now,
        crate::features::on(FEATURE),
    )
}

/// Testable entry point for [`remember`] with an explicit switch state.
pub fn remember_if_enabled(
    state_dir: &Path,
    project_id: &str,
    text: &str,
    source_ask_id: Option<&str>,
    supersedes: Option<&str>,
    now: i64,
    enabled: bool,
) -> Result<RememberResult, DecisionError> {
    if !enabled {
        return Err(DecisionError::Disabled);
    }
    if !valid_project_id(project_id) {
        return Err(DecisionError::InvalidInput(format!(
            "Invalid project id: '{project_id}'."
        )));
    }
    let normalized: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let (masked, _) = friday_goal_execution::mask_secrets(&normalized);
    let clean_text = masked.trim().to_string();
    if clean_text.is_empty() {
        return Err(DecisionError::InvalidInput(
            "Decision text cannot be empty.".to_string(),
        ));
    }
    let clean_ask = source_ask_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);
    let clean_supersedes = supersedes
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);

    let path = file_for(state_dir, project_id);
    let mut records = read_records(&path);
    let current = derive(records.clone(), now);

    // Idempotent on (source_ask_id, text): same ask id + text never duplicates,
    // and identical active manual text is not duplicated either.
    if let Some(existing) = current.iter().find(|d| {
        d.source_ask_id == clean_ask
            && d.text == clean_text
            && (clean_ask.is_some() || d.is_active())
    }) {
        let related = related_active(&current, &existing.id, &existing.text);
        return Ok(RememberResult {
            decision: existing.clone(),
            created: false,
            related,
        });
    }

    if let Some(ref target) = clean_supersedes {
        let Some(found) = current.iter().find(|d| d.id == *target) else {
            return Err(DecisionError::NotFound(format!(
                "Decision {target} not found in project {project_id}."
            )));
        };
        if found.revoked {
            return Err(DecisionError::InvalidState(format!(
                "Decision {target} is already revoked."
            )));
        }
    }

    let max_n = records
        .iter()
        .filter_map(|r| r.id.strip_prefix("d-")?.parse::<u64>().ok())
        .max()
        .unwrap_or(0);
    let next_id = format!("d-{}", max_n + 1);

    let rec = Record {
        id: next_id.clone(),
        text: clean_text.clone(),
        timestamp: now,
        source_ask_id: clean_ask,
        supersedes: clean_supersedes,
        revoked: false,
    };

    ensure_dir(&dir(state_dir))?;
    let line = serde_json::to_string(&rec).unwrap_or_default();
    crate::jsonl::append(&path, &line)?;

    records.push(rec);
    let updated = derive(records, now);
    let saved = updated
        .iter()
        .find(|d| d.id == next_id)
        .cloned()
        .ok_or_else(|| DecisionError::InvalidState("Saved decision missing on readback.".into()))?;
    let related = related_active(&updated, &saved.id, &saved.text);

    Ok(RememberResult {
        decision: saved,
        created: true,
        related,
    })
}

/// Read active decisions (or all with `include_all = true`) for a project.
pub fn list(
    state_dir: &Path,
    project_id: &str,
    include_all: bool,
    now: i64,
) -> Result<Vec<Decision>, DecisionError> {
    list_if_enabled(
        state_dir,
        project_id,
        include_all,
        now,
        crate::features::on(FEATURE),
    )
}

/// Testable entry point for [`list`] with an explicit switch state.
pub fn list_if_enabled(
    state_dir: &Path,
    project_id: &str,
    include_all: bool,
    now: i64,
    enabled: bool,
) -> Result<Vec<Decision>, DecisionError> {
    if !enabled {
        return Err(DecisionError::Disabled);
    }
    if !valid_project_id(project_id) {
        return Err(DecisionError::InvalidInput(format!(
            "Invalid project id: '{project_id}'."
        )));
    }
    let path = file_for(state_dir, project_id);
    let mut decisions = derive(read_records(&path), now);
    if !include_all {
        decisions.retain(Decision::is_active);
    }
    Ok(decisions)
}

/// Read active decisions for a read-only view, distinguishing a missing or empty
/// journal from one that exists on disk and cannot be parsed at all.
pub fn active_for_view(
    state_dir: &Path,
    project_id: &str,
    now: i64,
) -> Result<Vec<Decision>, DecisionError> {
    if !valid_project_id(project_id) {
        return Err(DecisionError::InvalidInput(format!(
            "Invalid project id: '{project_id}'."
        )));
    }
    let path = file_for(state_dir, project_id);
    if !path.exists() {
        return Ok(Vec::new());
    }
    let raw = std::fs::read_to_string(&path)?;
    let has_content = raw.lines().any(|l| !l.trim().is_empty());
    let records = parse_records(&raw);
    if has_content && records.is_empty() {
        return Err(DecisionError::InvalidState(
            "decisions journal is unreadable".to_string(),
        ));
    }
    let mut decisions = derive(records, now);
    decisions.retain(Decision::is_active);
    Ok(decisions)
}

/// Append a revocation record for `id` in `<state_dir>/decisions/<project_id>.jsonl`.
pub fn revoke(
    state_dir: &Path,
    project_id: &str,
    id: &str,
    now: i64,
) -> Result<RevokeResult, DecisionError> {
    revoke_if_enabled(state_dir, project_id, id, now, crate::features::on(FEATURE))
}

/// Testable entry point for [`revoke`] with an explicit switch state.
pub fn revoke_if_enabled(
    state_dir: &Path,
    project_id: &str,
    id: &str,
    now: i64,
    enabled: bool,
) -> Result<RevokeResult, DecisionError> {
    if !enabled {
        return Err(DecisionError::Disabled);
    }
    if !valid_project_id(project_id) {
        return Err(DecisionError::InvalidInput(format!(
            "Invalid project id: '{project_id}'."
        )));
    }
    let clean_id = id.trim();
    if clean_id.is_empty() {
        return Err(DecisionError::InvalidInput(
            "Decision id cannot be empty.".to_string(),
        ));
    }

    let path = file_for(state_dir, project_id);
    let current = derive(read_records(&path), now);
    let Some(found) = current.iter().find(|d| d.id == clean_id) else {
        return Err(DecisionError::NotFound(format!(
            "Decision {clean_id} not found in project {project_id}."
        )));
    };
    if found.revoked {
        return Ok(RevokeResult {
            id: clean_id.to_string(),
            already_revoked: true,
        });
    }

    let rec = Record {
        id: clean_id.to_string(),
        text: String::new(),
        timestamp: now,
        source_ask_id: None,
        supersedes: None,
        revoked: true,
    };
    ensure_dir(&dir(state_dir))?;
    let line = serde_json::to_string(&rec).unwrap_or_default();
    crate::jsonl::append(&path, &line)?;

    Ok(RevokeResult {
        id: clean_id.to_string(),
        already_revoked: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn tmp_state() -> PathBuf {
        let p = std::env::temp_dir().join(format!("friday-decisions-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn save_and_list_returns_active_with_age_and_provenance() {
        let state = tmp_state();
        let pid = project_id(Path::new("/home/me/code/project-friday")).unwrap();
        assert!(pid.starts_with("project-friday-"));

        let r1 = remember_if_enabled(
            &state,
            &pid,
            "Use SQLite for local state",
            Some("ask-42"),
            None,
            1_000,
            true,
        )
        .unwrap();
        assert!(r1.created);
        assert_eq!(r1.decision.id, "d-1");
        assert!(r1.related.is_empty());

        let r2 = remember_if_enabled(
            &state,
            &pid,
            "Keep CLI output concise",
            None,
            None,
            1_120,
            true,
        )
        .unwrap();
        assert!(r2.created);
        assert_eq!(r2.decision.id, "d-2");

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let path = file_for(&state, &pid);
            let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
            let dir_mode = std::fs::metadata(dir(&state)).unwrap().permissions().mode() & 0o777;
            assert_eq!(dir_mode, 0o700);
        }

        let active = list_if_enabled(&state, &pid, false, 4_720, true).unwrap();
        assert_eq!(active.len(), 2);
        assert_eq!(active[0].id, "d-1");
        assert_eq!(active[0].age_secs, 3_720);
        assert_eq!(active[0].provenance, "ask:ask-42");
        assert_eq!(active[0].source_ask_id.as_deref(), Some("ask-42"));
        assert_eq!(active[1].id, "d-2");
        assert_eq!(active[1].age_secs, 3_600);
        assert_eq!(active[1].provenance, "manual");
        assert_eq!(active[1].source_ask_id, None);

        let _ = std::fs::remove_dir_all(&state);
    }

    #[test]
    fn supersede_derives_without_rewriting_older_records() {
        let state = tmp_state();
        let pid = "project-friday";

        let r1 = remember_if_enabled(
            &state,
            pid,
            "Use SQLite for sessions",
            None,
            None,
            1_000,
            true,
        )
        .unwrap();
        assert_eq!(r1.decision.id, "d-1");

        let path = file_for(&state, pid);
        let first_line_before = std::fs::read_to_string(&path).unwrap();

        let r2 = remember_if_enabled(
            &state,
            pid,
            "Use Postgres for sessions",
            Some("ask-99"),
            Some("d-1"),
            2_000,
            true,
        )
        .unwrap();
        assert_eq!(r2.decision.id, "d-2");
        assert_eq!(r2.decision.supersedes.as_deref(), Some("d-1"));
        // d-1 was superseded, so it is no longer returned as an active related decision.
        assert!(r2.related.is_empty());

        let raw_after = std::fs::read_to_string(&path).unwrap();
        let lines: Vec<&str> = raw_after.lines().collect();
        assert_eq!(lines.len(), 2);
        assert_eq!(format!("{}\n", lines[0]), first_line_before);
        assert!(!lines[0].contains("superseded_by"));

        let active = list_if_enabled(&state, pid, false, 2_500, true).unwrap();
        assert_eq!(active.len(), 1);
        assert_eq!(active[0].id, "d-2");

        let all = list_if_enabled(&state, pid, true, 2_500, true).unwrap();
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].id, "d-1");
        assert_eq!(all[0].superseded_by.as_deref(), Some("d-2"));
        assert!(!all[0].is_active());
        assert_eq!(all[1].id, "d-2");
        assert_eq!(all[1].superseded_by, None);
        assert!(all[1].is_active());

        let _ = std::fs::remove_dir_all(&state);
    }

    #[test]
    fn revoke_appends_record_and_hides_from_active_list() {
        let state = tmp_state();
        let pid = "project-friday";

        remember_if_enabled(&state, pid, "Use SQLite", None, None, 1_000, true).unwrap();
        remember_if_enabled(&state, pid, "Use WAL mode", None, None, 1_100, true).unwrap();

        let rev = revoke_if_enabled(&state, pid, "d-1", 1_500, true).unwrap();
        assert!(!rev.already_revoked);

        let path = file_for(&state, pid);
        let raw = std::fs::read_to_string(&path).unwrap();
        let lines: Vec<&str> = raw.lines().collect();
        assert_eq!(lines.len(), 3);
        let rev_rec: Record = serde_json::from_str(lines[2]).unwrap();
        assert_eq!(rev_rec.id, "d-1");
        assert!(rev_rec.revoked);
        assert_eq!(rev_rec.kind(), RecordKind::Revoked);

        let active = list_if_enabled(&state, pid, false, 2_000, true).unwrap();
        assert_eq!(active.len(), 1);
        assert_eq!(active[0].id, "d-2");

        let all = list_if_enabled(&state, pid, true, 2_000, true).unwrap();
        assert_eq!(all.len(), 2);
        assert!(all[0].revoked);
        assert!(!all[0].is_active());

        let rev_again = revoke_if_enabled(&state, pid, "d-1", 2_100, true).unwrap();
        assert!(rev_again.already_revoked);
        assert_eq!(std::fs::read_to_string(&path).unwrap().lines().count(), 3);

        let _ = std::fs::remove_dir_all(&state);
    }

    #[test]
    fn idempotent_save_on_source_ask_id_and_text() {
        let state = tmp_state();
        let pid = "project-friday";

        let first = remember_if_enabled(
            &state,
            pid,
            "Keep API stateless",
            Some("ask-7"),
            None,
            1_000,
            true,
        )
        .unwrap();
        assert!(first.created);
        assert_eq!(first.decision.id, "d-1");

        let dup = remember_if_enabled(
            &state,
            pid,
            "Keep   API\nstateless",
            Some("ask-7"),
            None,
            1_200,
            true,
        )
        .unwrap();
        assert!(!dup.created);
        assert_eq!(dup.decision.id, "d-1");

        // Different source_ask_id with same text creates a distinct decision record.
        let other = remember_if_enabled(
            &state,
            pid,
            "Keep API stateless",
            Some("ask-8"),
            None,
            1_300,
            true,
        )
        .unwrap();
        assert!(other.created);
        assert_eq!(other.decision.id, "d-2");

        // Manual (None) is also idempotent while active.
        let m1 = remember_if_enabled(&state, pid, "Use JSONL", None, None, 1_400, true).unwrap();
        assert!(m1.created);
        assert_eq!(m1.decision.id, "d-3");
        let m2 = remember_if_enabled(&state, pid, "Use JSONL", None, None, 1_500, true).unwrap();
        assert!(!m2.created);
        assert_eq!(m2.decision.id, "d-3");

        let path = file_for(&state, pid);
        assert_eq!(std::fs::read_to_string(&path).unwrap().lines().count(), 3);

        let _ = std::fs::remove_dir_all(&state);
    }

    #[test]
    fn truncated_trailing_line_is_skipped_and_does_not_break_later_appends() {
        let state = tmp_state();
        let pid = "project-friday";

        remember_if_enabled(&state, pid, "Use SQLite", None, None, 1_000, true).unwrap();

        let path = file_for(&state, pid);
        // Simulate a crash mid-write leaving a truncated trailing line with no newline.
        std::fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .unwrap()
            .write_all(br#"{"id":"d-2","text":"partial"#)
            .unwrap();

        let active_before = list_if_enabled(&state, pid, false, 1_500, true).unwrap();
        assert_eq!(active_before.len(), 1);
        assert_eq!(active_before[0].id, "d-1");

        let r2 = remember_if_enabled(&state, pid, "Use WAL mode", None, None, 2_000, true).unwrap();
        assert!(r2.created);
        assert_eq!(r2.decision.id, "d-2");

        let active_after = list_if_enabled(&state, pid, false, 2_500, true).unwrap();
        assert_eq!(active_after.len(), 2);
        assert_eq!(active_after[0].id, "d-1");
        assert_eq!(active_after[1].id, "d-2");
        assert_eq!(active_after[1].text, "Use WAL mode");

        let _ = std::fs::remove_dir_all(&state);
    }

    #[test]
    fn same_folder_name_in_different_places_gets_different_journals() {
        let a = project_id(Path::new("/work/a/site")).unwrap();
        let b = project_id(Path::new("/work/b/site")).unwrap();
        assert_ne!(a, b);
        assert!(a.starts_with("site-") && b.starts_with("site-"));
        assert_eq!(a, project_id(Path::new("/work/a/site")).unwrap());
    }

    #[test]
    fn cross_project_isolation_two_projects_same_text() {
        let state = tmp_state();
        let p_alpha = project_id(Path::new("/work/alpha")).unwrap();
        let p_beta = project_id(Path::new("/work/beta")).unwrap();

        let a1 =
            remember_if_enabled(&state, &p_alpha, "Use SQLite", None, None, 1_000, true).unwrap();
        let b1 =
            remember_if_enabled(&state, &p_beta, "Use SQLite", None, None, 1_000, true).unwrap();
        assert_eq!(a1.decision.id, "d-1");
        assert_eq!(b1.decision.id, "d-1");
        assert_ne!(file_for(&state, &p_alpha), file_for(&state, &p_beta));

        revoke_if_enabled(&state, &p_alpha, "d-1", 1_100, true).unwrap();

        assert!(list_if_enabled(&state, &p_alpha, false, 1_200, true)
            .unwrap()
            .is_empty());
        let beta_active = list_if_enabled(&state, &p_beta, false, 1_200, true).unwrap();
        assert_eq!(beta_active.len(), 1);
        assert_eq!(beta_active[0].text, "Use SQLite");

        let _ = std::fs::remove_dir_all(&state);
    }

    #[test]
    fn switch_off_writes_nothing() {
        let state = tmp_state();
        let pid = "project-friday";

        let err =
            remember_if_enabled(&state, pid, "Use SQLite", None, None, 1_000, false).unwrap_err();
        assert!(matches!(err, DecisionError::Disabled));
        assert!(!dir(&state).exists());
        assert!(!file_for(&state, pid).exists());

        let list_err = list_if_enabled(&state, pid, false, 1_000, false).unwrap_err();
        assert!(matches!(list_err, DecisionError::Disabled));

        // Even with an existing journal, switch off writes nothing on remember or revoke.
        remember_if_enabled(&state, pid, "Use SQLite", None, None, 1_000, true).unwrap();
        let before = std::fs::read_to_string(file_for(&state, pid)).unwrap();

        assert!(matches!(
            remember_if_enabled(&state, pid, "Use Postgres", None, None, 1_100, false),
            Err(DecisionError::Disabled)
        ));
        assert!(matches!(
            revoke_if_enabled(&state, pid, "d-1", 1_200, false),
            Err(DecisionError::Disabled)
        ));
        assert_eq!(
            std::fs::read_to_string(file_for(&state, pid)).unwrap(),
            before
        );

        let _ = std::fs::remove_dir_all(&state);
    }

    #[test]
    fn related_active_decisions_do_not_auto_supersede() {
        let state = tmp_state();
        let pid = "project-friday";

        remember_if_enabled(
            &state,
            pid,
            "Use SQLite for local caching",
            None,
            None,
            1_000,
            true,
        )
        .unwrap();
        let r2 = remember_if_enabled(
            &state,
            pid,
            "Enable SQLite write-ahead logging",
            None,
            None,
            1_100,
            true,
        )
        .unwrap();
        assert_eq!(r2.related.len(), 1);
        assert_eq!(r2.related[0].id, "d-1");

        // Neither was auto-superseded.
        let active = list_if_enabled(&state, pid, false, 1_200, true).unwrap();
        assert_eq!(active.len(), 2);

        let _ = std::fs::remove_dir_all(&state);
    }

    #[test]
    fn invalid_project_ids_including_drive_colons_are_rejected() {
        for bad in [
            "", ".", "..", "a/b", "a\\b", "a\0b", "C:", "C:evil", "foo:bar",
        ] {
            assert!(!valid_project_id(bad), "expected rejection for {bad:?}");
        }
        assert!(valid_project_id("project-friday-1234abcd"));

        let state = tmp_state();
        assert!(matches!(
            remember_if_enabled(&state, "C:evil", "Use SQLite", None, None, 1_000, true),
            Err(DecisionError::InvalidInput(_))
        ));
        let _ = std::fs::remove_dir_all(&state);
    }
}
