//! Record why FRIDAY chose not to remember a candidate (or postponed it).
//!
//! Kept in `memory-refusals.jsonl` inside FRIDAY's state directory (owner-only
//! `0600`, capped at the newest 200 entries). Secret-like and private-mode
//! candidates never store any content snippet — only when, the kind, and the
//! plain-language reason.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

/// Maximum refusal records retained on disk (oldest dropped first).
pub const MAX_RECORDS: usize = 200;

/// Maximum characters kept in a non-sensitive snippet.
const SNIPPET_CAP: usize = 80;

static WRITE_LOCK: Mutex<()> = Mutex::new(());

/// What kind of candidate was refused or deferred.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RefusalKind {
    Fact,
    Preference,
    Note,
}

impl RefusalKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Fact => "fact",
            Self::Preference => "preference",
            Self::Note => "note",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "fact" => Some(Self::Fact),
            "preference" => Some(Self::Preference),
            "note" => Some(Self::Note),
            _ => None,
        }
    }
}

/// Category for why a candidate was refused or deferred.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RefusalReason {
    SwitchedOff,
    PrivateMode,
    Secret,
    UntrustedSource,
    Duplicate,
    DeferredOrExpired,
    LowConfidence,
}

impl RefusalReason {
    pub fn default_reason(self) -> &'static str {
        match self {
            Self::SwitchedOff => "memory is switched off",
            Self::PrivateMode => "private mode is on",
            Self::Secret => "looked like a secret",
            Self::UntrustedSource => "came from page or file text instead of the person",
            Self::Duplicate => "duplicate of an existing memory",
            Self::DeferredOrExpired => "deferred or expired",
            Self::LowConfidence => "low confidence",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "off" | "switched_off" => Some(Self::SwitchedOff),
            "private" | "private_mode" => Some(Self::PrivateMode),
            "secret" => Some(Self::Secret),
            "untrusted" | "untrusted_source" | "quoted" => Some(Self::UntrustedSource),
            "duplicate" => Some(Self::Duplicate),
            "deferred" | "expired" | "deferred_or_expired" => Some(Self::DeferredOrExpired),
            "low_confidence" | "low" => Some(Self::LowConfidence),
            _ => None,
        }
    }

    fn is_sensitive(self) -> bool {
        matches!(self, Self::PrivateMode | Self::Secret)
    }
}

/// One recorded refusal or deferral.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MemoryRefusal {
    /// Unix seconds.
    pub ts: i64,
    /// Kind of candidate ("fact", "preference", "note").
    pub kind: RefusalKind,
    /// Structured reason category.
    pub category: RefusalReason,
    /// Plain-language explanation of why it was not remembered.
    pub reason: String,
    /// Short snippet when safe to keep; always `None` for secret-like or private candidates.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snippet: Option<String>,
}

/// Default `memory-refusals.jsonl` in FRIDAY's private state folder.
pub fn default_path() -> PathBuf {
    if cfg!(test) {
        return std::env::temp_dir()
            .join(format!("friday-test-refusals-{}.jsonl", std::process::id()));
    }
    friday_intelligence::default_state_dir().join("memory-refusals.jsonl")
}

/// Normalizes and truncates `raw` for safe storage, returning `None` for
/// sensitive reasons or any text that contains a secret or masked placeholder.
fn sanitize_snippet(category: RefusalReason, raw: Option<&str>) -> Option<String> {
    if category.is_sensitive() {
        return None;
    }
    let text = raw?;
    let clean: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if clean.is_empty() {
        return None;
    }
    let (masked, count) = friday_goal_execution::mask_secrets(&clean);
    if count > 0 || masked != clean || clean.contains(friday_goal_execution::MASKED_PLACEHOLDER) {
        return None;
    }
    let mut out: String = clean.chars().take(SNIPPET_CAP).collect();
    if clean.chars().count() > SNIPPET_CAP {
        out.push('…');
    }
    Some(out)
}

fn build_record(
    now: i64,
    kind: RefusalKind,
    category: RefusalReason,
    reason: Option<&str>,
    snippet: Option<&str>,
) -> MemoryRefusal {
    let reason = reason
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| category.default_reason())
        .to_string();
    MemoryRefusal {
        ts: now,
        kind,
        category,
        reason,
        snippet: sanitize_snippet(category, snippet),
    }
}

/// Records a refusal to [`default_path`] when `memory-refusals` is on.
pub fn record(
    kind: RefusalKind,
    category: RefusalReason,
    reason: Option<&str>,
    snippet: Option<&str>,
) -> std::io::Result<()> {
    record_at(
        &default_path(),
        chrono::Utc::now().timestamp(),
        kind,
        category,
        reason,
        snippet,
    )
}

/// Records a refusal to `path` when `memory-refusals` is on.
pub fn record_at(
    path: &Path,
    now: i64,
    kind: RefusalKind,
    category: RefusalReason,
    reason: Option<&str>,
    snippet: Option<&str>,
) -> std::io::Result<()> {
    record_with_switch_at(
        path,
        crate::features::on("memory-refusals"),
        now,
        kind,
        category,
        reason,
        snippet,
    )
}

/// Records a refusal only if an identical `(kind, category, reason, snippet)`
/// entry is not already present in `path` (avoids repeats on read-time checks).
pub fn record_once_at(
    path: &Path,
    now: i64,
    kind: RefusalKind,
    category: RefusalReason,
    reason: Option<&str>,
    snippet: Option<&str>,
) -> std::io::Result<()> {
    if !crate::features::on("memory-refusals") {
        return Ok(());
    }
    let rec = build_record(now, kind, category, reason, snippet);
    let _guard = WRITE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let existing = load_unlocked(path);
    if existing.iter().any(|r| {
        r.kind == rec.kind
            && r.category == rec.category
            && r.reason == rec.reason
            && r.snippet == rec.snippet
    }) {
        return Ok(());
    }
    append_or_rotate_unlocked(path, existing, rec)
}

/// Records a refusal to `path` gated by `enabled` (testable without global env).
pub fn record_with_switch_at(
    path: &Path,
    enabled: bool,
    now: i64,
    kind: RefusalKind,
    category: RefusalReason,
    reason: Option<&str>,
    snippet: Option<&str>,
) -> std::io::Result<()> {
    if !enabled {
        return Ok(());
    }
    let rec = build_record(now, kind, category, reason, snippet);
    let _guard = WRITE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let existing = load_unlocked(path);
    append_or_rotate_unlocked(path, existing, rec)
}

fn append_or_rotate_unlocked(
    path: &Path,
    mut all: Vec<MemoryRefusal>,
    rec: MemoryRefusal,
) -> std::io::Result<()> {
    if let Some(dir) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir)?;
    }
    if all.len() < MAX_RECORDS {
        let line = serde_json::to_string(&rec).map_err(std::io::Error::other)?;
        return crate::jsonl::append(path, &line);
    }
    all.push(rec);
    save_capped_unlocked(path, &all)
}

fn save_capped_unlocked(path: &Path, all: &[MemoryRefusal]) -> std::io::Result<()> {
    use std::io::Write;
    if let Some(dir) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("jsonl.tmp");
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut opts, 0o600);
    let mut f = opts.open(&tmp)?;
    for r in all.iter().skip(all.len().saturating_sub(MAX_RECORDS)) {
        let line = serde_json::to_string(r).map_err(std::io::Error::other)?;
        writeln!(f, "{line}")?;
    }
    f.sync_all()?;
    drop(f);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600));
    }
    std::fs::rename(&tmp, path)
}

fn load_unlocked(path: &Path) -> Vec<MemoryRefusal> {
    std::fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .filter_map(|l| serde_json::from_str::<MemoryRefusal>(l).ok())
        .collect()
}

/// Loads all valid refusal records from `path` (oldest first).
pub fn load_at(path: &Path) -> Vec<MemoryRefusal> {
    load_unlocked(path)
}

/// Loads all valid refusal records from `path`, newest first.
pub fn list_newest_first_at(path: &Path) -> Vec<MemoryRefusal> {
    let mut all = load_unlocked(path);
    all.reverse();
    all.sort_by_key(|a| std::cmp::Reverse(a.ts));
    all
}

/// Renders refusal records for `friday memory refused` (newest first).
pub fn format_list(records: &[MemoryRefusal]) -> String {
    if records.is_empty() {
        return "No refused memories recorded yet.".to_string();
    }
    let mut out = vec!["Refused or deferred memories (newest first):".to_string()];
    for r in records {
        let when = chrono::DateTime::from_timestamp(r.ts, 0)
            .map(|d| {
                d.with_timezone(&chrono::Local)
                    .format("%Y-%m-%d %H:%M")
                    .to_string()
            })
            .unwrap_or_else(|| r.ts.to_string());
        let line = match &r.snippet {
            Some(s) => format!("  {when}  {:<10}  {}  \"{s}\"", r.kind.as_str(), r.reason),
            None => format!("  {when}  {:<10}  {}", r.kind.as_str(), r.reason),
        };
        out.push(line);
    }
    out.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(tag: &str) -> PathBuf {
        std::env::temp_dir()
            .join(format!("friday-refusals-{tag}-{}", uuid::Uuid::new_v4()))
            .join("memory-refusals.jsonl")
    }

    #[test]
    fn each_reason_is_recorded_and_secrets_never_stored() {
        let p = tmp("reasons");
        let reasons = [
            (
                RefusalKind::Fact,
                RefusalReason::SwitchedOff,
                Some("I use fish"),
                true,
            ),
            (
                RefusalKind::Fact,
                RefusalReason::PrivateMode,
                Some("I live in Pune"),
                false,
            ),
            (
                RefusalKind::Preference,
                RefusalReason::Secret,
                Some("sk-ant-api03-PLANTED0123456789abcdefghij"),
                false,
            ),
            (
                RefusalKind::Note,
                RefusalReason::UntrustedSource,
                Some("summarize example.com"),
                true,
            ),
            (
                RefusalKind::Fact,
                RefusalReason::Duplicate,
                Some("I use fish"),
                true,
            ),
            (
                RefusalKind::Fact,
                RefusalReason::DeferredOrExpired,
                Some("I live in Chennai"),
                true,
            ),
        ];

        for (i, (kind, cat, snip, _)) in reasons.iter().enumerate() {
            record_with_switch_at(&p, true, 1_796_000_000 + i as i64, *kind, *cat, None, *snip)
                .unwrap();
        }

        // Even under a non-sensitive category, a secret-looking snippet is stripped.
        record_with_switch_at(
            &p,
            true,
            1_796_000_100,
            RefusalKind::Fact,
            RefusalReason::Duplicate,
            None,
            Some("my key is ghp_PLANTED0123456789abcdefghijklmnopqrstu"),
        )
        .unwrap();

        let raw = std::fs::read_to_string(&p).unwrap();
        assert!(!raw.contains("PLANTED"), "secret leaked: {raw}");
        assert!(!raw.contains("sk-ant-"), "secret leaked: {raw}");
        assert!(!raw.contains("I live in Pune"), "private leaked: {raw}");

        let list = list_newest_first_at(&p);
        assert_eq!(list.len(), 7);
        assert_eq!(list[0].snippet, None, "secret in duplicate was stripped");

        for (i, (kind, cat, _, expect_snippet)) in reasons.iter().enumerate() {
            let ts = 1_796_000_000 + i as i64;
            let rec = list.iter().find(|r| r.ts == ts).unwrap();
            assert_eq!(rec.kind, *kind);
            assert_eq!(rec.category, *cat);
            assert_eq!(rec.reason, cat.default_reason());
            assert_eq!(rec.snippet.is_some(), *expect_snippet, "{rec:?}");
        }

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&p).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
        let _ = std::fs::remove_dir_all(p.parent().unwrap());
    }

    #[test]
    fn cap_drops_oldest_and_lists_newest_first() {
        let p = tmp("cap");
        for i in 0..(MAX_RECORDS + 15) {
            record_with_switch_at(
                &p,
                true,
                1_796_000_000 + i as i64,
                RefusalKind::Fact,
                RefusalReason::Duplicate,
                None,
                Some(&format!("fact number {i}")),
            )
            .unwrap();
        }

        let stored = load_at(&p);
        assert_eq!(stored.len(), MAX_RECORDS);
        assert_eq!(stored[0].snippet.as_deref(), Some("fact number 15"));
        assert_eq!(
            stored[MAX_RECORDS - 1].snippet.as_deref(),
            Some("fact number 214")
        );

        let newest_first = list_newest_first_at(&p);
        assert_eq!(newest_first.len(), MAX_RECORDS);
        assert_eq!(newest_first[0].snippet.as_deref(), Some("fact number 214"));
        assert_eq!(
            newest_first[MAX_RECORDS - 1].snippet.as_deref(),
            Some("fact number 15")
        );

        let formatted = format_list(&newest_first);
        let pos_new = formatted.find("fact number 214").unwrap();
        let pos_old = formatted.find("fact number 15").unwrap();
        assert!(pos_new < pos_old, "newest must render first:\n{formatted}");
        let _ = std::fs::remove_dir_all(p.parent().unwrap());
    }

    #[test]
    fn switch_off_records_nothing() {
        let p = tmp("switchoff");
        record_with_switch_at(
            &p,
            false,
            1_796_000_000,
            RefusalKind::Fact,
            RefusalReason::Duplicate,
            None,
            Some("I use fish"),
        )
        .unwrap();
        assert!(!p.exists(), "must write nothing when switched off");
        assert!(list_newest_first_at(&p).is_empty());
        assert_eq!(
            format_list(&list_newest_first_at(&p)),
            "No refused memories recorded yet."
        );
    }
}
