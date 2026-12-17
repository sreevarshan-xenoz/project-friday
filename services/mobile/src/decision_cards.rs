//! Optional, rate-limited suggestions to remember a decision (switch:
//! `decision-cards`, also gated by `decisions`).
//!
//! Saving a decision stays explicit: this module never writes to the
//! decisions journal by itself. It only decides whether to offer a card from
//! the owner's own typed or spoken words, gates unsolicited offers (once per
//! session, 60-minute cooldown across sessions, unambiguous project only,
//! permanent per-candidate dismiss, never in private mode or quiet mode /
//! interruption budget), and hands accepted candidates to
//! [`crate::decisions::remember_if_enabled`] with `source_ask_id` provenance.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

/// Feature switch name (`friday feature decision-cards on|off`).
pub const FEATURE: &str = "decision-cards";

/// Shared interruption budget kind (`friday mute decision-card`).
pub const BUDGET_KIND: &str = "decision-card";

/// Minimum seconds between unsolicited decision cards across sessions (60 min).
pub const COOLDOWN_SECS: i64 = 60 * 60;

/// Maximum number of dismissed candidate strings retained in state.
pub const MAX_DISMISSED: usize = 100;

/// Maximum number of session IDs retained in state.
pub const MAX_SESSIONS: usize = 32;

/// Maximum number of staged candidates retained for accept/dismiss.
pub const MAX_PENDING: usize = 16;

const FILE_NAME: &str = "decision-cards.json";
const MAX_CANDIDATE_CHARS: usize = 240;

static FILE_LOCK: Mutex<()> = Mutex::new(());

/// Whether decision cards are enabled (requires both `decisions` and `decision-cards`).
pub fn enabled() -> bool {
    crate::features::on(crate::decisions::FEATURE) && crate::features::on(FEATURE)
}

/// Persisted state for decision card gating (`<state dir>/decision-cards.json`, `0600`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardState {
    #[serde(default)]
    pub next_id: u64,
    #[serde(default)]
    pub last_shown: Option<i64>,
    #[serde(default)]
    pub shown_sessions: Vec<String>,
    #[serde(default)]
    pub dismissed: Vec<String>,
    #[serde(default)]
    pub pending: Vec<PendingCandidate>,
}

/// One staged candidate awaiting explicit owner accept or dismiss.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingCandidate {
    pub id: String,
    pub text: String,
    pub project_id: String,
    pub project_name: String,
    #[serde(default)]
    pub source_ask_id: Option<String>,
    pub created_at: i64,
    #[serde(default)]
    pub accepted: bool,
    #[serde(default)]
    pub dismissed: bool,
}

/// Pure inputs to [`evaluate_gate`].
#[derive(Debug, Clone, Copy)]
pub struct GateInput<'a> {
    pub decisions_on: bool,
    pub cards_on: bool,
    pub private_mode: bool,
    pub quiet: bool,
    pub session_id: &'a str,
    pub project_resolved: bool,
    pub text: &'a str,
    pub now: i64,
}

/// Why an unsolicited decision card was not offered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlockReason {
    Disabled,
    PrivateMode,
    Quiet,
    NoCandidate,
    UnresolvedProject,
    SessionLimit,
    Cooldown,
    Dismissed,
}

/// Outcome of accepting a staged candidate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AcceptResult {
    pub candidate_id: String,
    pub project_name: String,
    pub remember: crate::decisions::RememberResult,
}

/// Outcome of dismissing a staged candidate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DismissResult {
    pub candidate_id: String,
    pub already_dismissed: bool,
}

pub fn file(state_dir: &Path) -> PathBuf {
    state_dir.join(FILE_NAME)
}

/// Whether private mode is active from env, `state.json`, or `friday.env`
/// (failing closed: a file that exists but can't be read counts as private).
pub fn is_private_mode(state_dir: &Path) -> bool {
    crate::find_launch::private_now(
        false,
        Some(&state_dir.join("state.json")),
        &crate::features::config_dir(),
    )
}

/// Whether quiet mode or the interruption budget says to stay quiet right now
/// (non-mutating check).
pub fn is_quiet(state_dir: &Path, now: i64) -> bool {
    crate::presence::hold_reason(state_dir, now).is_some()
        || !crate::interrupt_budget::can_allow(state_dir, BUDGET_KIND, now)
}

fn load_read_only(state_dir: &Path) -> CardState {
    match std::fs::read(file(state_dir)) {
        Ok(bytes) => serde_json::from_slice::<CardState>(&bytes).unwrap_or_default(),
        Err(_) => CardState::default(),
    }
}

fn save_state(state_dir: &Path, state: &CardState) -> std::io::Result<()> {
    std::fs::create_dir_all(state_dir)?;
    let path = file(state_dir);
    let tmp = path.with_extension("json.tmp");
    let data = serde_json::to_vec(state).unwrap_or_else(|_| b"{}".to_vec());
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut opts, 0o600);
    let mut f = opts.open(&tmp)?;
    f.write_all(&data)?;
    if let Err(e) = std::fs::rename(&tmp, &path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    Ok(())
}

/// Normalize candidate text for permanent per-candidate dismiss matching.
pub fn normalize_dismiss_key(text: &str) -> String {
    let collapsed: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    collapsed
        .trim()
        .trim_end_matches(['.', '!', ';', ':'])
        .trim()
        .to_lowercase()
}

fn push_capped(vec: &mut Vec<String>, value: String, cap: usize) {
    if vec.iter().any(|existing| existing == &value) {
        return;
    }
    vec.push(value);
    if vec.len() > cap {
        let excess = vec.len() - cap;
        vec.drain(0..excess);
    }
}

/// Pure gate deciding whether to offer a decision card, without I/O or mutation.
pub fn evaluate_gate(state: &CardState, input: &GateInput<'_>) -> Result<String, BlockReason> {
    if !input.decisions_on || !input.cards_on {
        return Err(BlockReason::Disabled);
    }
    if input.private_mode {
        return Err(BlockReason::PrivateMode);
    }
    if input.quiet {
        return Err(BlockReason::Quiet);
    }
    let candidate = decision_suggestion(input.text).ok_or(BlockReason::NoCandidate)?;
    if !input.project_resolved {
        return Err(BlockReason::UnresolvedProject);
    }
    if !input.session_id.is_empty() && state.shown_sessions.iter().any(|s| s == input.session_id) {
        return Err(BlockReason::SessionLimit);
    }
    if let Some(last) = state.last_shown {
        if last.abs_diff(input.now) < COOLDOWN_SECS as u64 {
            return Err(BlockReason::Cooldown);
        }
    }
    let key = normalize_dismiss_key(&candidate);
    if state.dismissed.iter().any(|d| d == &key) {
        return Err(BlockReason::Dismissed);
    }
    Ok(candidate)
}

/// Resolve the single unambiguous project folder and `(project_id, project_name)`
/// using the same rules as `friday decisions` / `project.rs`.
pub fn resolve_project(
    state_dir: &Path,
    workspaces_dir: &Path,
    text: &str,
    explicit_project: Option<&Path>,
    cwd: Option<&Path>,
) -> Option<(String, String)> {
    let folder = match explicit_project {
        Some(p) => p.to_path_buf(),
        None => crate::project::resolve(state_dir, workspaces_dir, text).or_else(|| {
            cwd.and_then(|c| crate::project::resolve_folder(state_dir, workspaces_dir, c))
        })?,
    };
    let pid = crate::decisions::project_id(&folder)?;
    let pname = crate::thoughts::project_name(&folder.to_string_lossy()).to_string();
    Some((pid, pname))
}

/// Dry-run gate check (`friday-ctl decisions suggest "<text>"`): prints/returns
/// the cleaned candidate if the gate allows it, without recording anything.
#[allow(clippy::too_many_arguments)]
pub fn suggest_dry_run_in(
    state_dir: &Path,
    workspaces_dir: &Path,
    text: &str,
    explicit_project: Option<&Path>,
    cwd: Option<&Path>,
    session_id: &str,
    private_mode: bool,
    now: i64,
    decisions_on: bool,
    cards_on: bool,
) -> Option<String> {
    if !decisions_on || !cards_on {
        return None;
    }
    let state = load_read_only(state_dir);
    let project_resolved =
        resolve_project(state_dir, workspaces_dir, text, explicit_project, cwd).is_some();
    let quiet = is_quiet(state_dir, now);
    evaluate_gate(
        &state,
        &GateInput {
            decisions_on,
            cards_on,
            private_mode,
            quiet,
            session_id,
            project_resolved,
            text,
            now,
        },
    )
    .ok()
}

/// Stage an unsolicited decision card if the gate and interruption budget allow it.
/// Writes nothing when switches are off or the gate blocks.
#[allow(clippy::too_many_arguments)]
pub fn offer_if_enabled(
    state_dir: &Path,
    workspaces_dir: &Path,
    explicit_project: Option<&Path>,
    cwd: Option<&Path>,
    text: &str,
    source_ask_id: Option<&str>,
    session_id: &str,
    private_mode: bool,
    now: i64,
    decisions_on: bool,
    cards_on: bool,
) -> Option<PendingCandidate> {
    if !decisions_on || !cards_on {
        return None;
    }
    let (project_id, project_name) =
        resolve_project(state_dir, workspaces_dir, text, explicit_project, cwd)?;
    let quiet = is_quiet(state_dir, now);

    let _guard = FILE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut state = load_read_only(state_dir);
    let Ok(candidate) = evaluate_gate(
        &state,
        &GateInput {
            decisions_on,
            cards_on,
            private_mode,
            quiet,
            session_id,
            project_resolved: true,
            text,
            now,
        },
    ) else {
        return None;
    };

    if !crate::interrupt_budget::allow(state_dir, BUDGET_KIND, now) {
        return None;
    }

    state.next_id = state.next_id.saturating_add(1).max(1);
    let id = format!("dc-{}", state.next_id);
    let ask_id = source_ask_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);
    let pending = PendingCandidate {
        id,
        text: candidate,
        project_id,
        project_name,
        source_ask_id: ask_id,
        created_at: now,
        accepted: false,
        dismissed: false,
    };

    state.last_shown = Some(now);
    if !session_id.is_empty() {
        push_capped(
            &mut state.shown_sessions,
            session_id.to_string(),
            MAX_SESSIONS,
        );
    }
    state.pending.push(pending.clone());
    if state.pending.len() > MAX_PENDING {
        let excess = state.pending.len() - MAX_PENDING;
        state.pending.drain(0..excess);
    }
    save_state(state_dir, &state).ok()?;
    Some(pending)
}

/// Accept a staged candidate by id, saving it through [`crate::decisions::remember_if_enabled`]
/// with its `source_ask_id` provenance. Idempotent on repeated calls for the same id.
pub fn accept(
    state_dir: &Path,
    candidate_id: &str,
    now: i64,
) -> Result<AcceptResult, crate::decisions::DecisionError> {
    accept_if_enabled(
        state_dir,
        candidate_id,
        now,
        crate::features::on(crate::decisions::FEATURE),
        crate::features::on(FEATURE),
    )
}

/// Testable entry point for [`accept`] with explicit switch flags.
pub fn accept_if_enabled(
    state_dir: &Path,
    candidate_id: &str,
    now: i64,
    decisions_on: bool,
    cards_on: bool,
) -> Result<AcceptResult, crate::decisions::DecisionError> {
    use crate::decisions::DecisionError;
    if !decisions_on {
        return Err(DecisionError::Disabled);
    }
    if !cards_on {
        return Err(DecisionError::InvalidState(
            "Decision cards are turned off (friday feature decision-cards on).".into(),
        ));
    }
    let clean_id = candidate_id.trim();
    if clean_id.is_empty() {
        return Err(DecisionError::InvalidInput(
            "Candidate id cannot be empty.".into(),
        ));
    }

    let _guard = FILE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut state = load_read_only(state_dir);
    let Some(idx) = state.pending.iter().position(|c| c.id == clean_id) else {
        return Err(DecisionError::NotFound(format!(
            "Decision suggestion {clean_id} not found."
        )));
    };
    if state.pending[idx].dismissed {
        return Err(DecisionError::InvalidState(format!(
            "Decision suggestion {clean_id} was already dismissed."
        )));
    }

    let cand = state.pending[idx].clone();
    let remember = crate::decisions::remember_if_enabled(
        state_dir,
        &cand.project_id,
        &cand.text,
        cand.source_ask_id.as_deref(),
        None,
        now,
        decisions_on,
    )?;

    if !state.pending[idx].accepted {
        state.pending[idx].accepted = true;
        save_state(state_dir, &state)?;
    }

    Ok(AcceptResult {
        candidate_id: cand.id,
        project_name: cand.project_name,
        remember,
    })
}

/// Dismiss a staged candidate by id, suppressing its normalized text for good.
/// Idempotent on repeated calls for the same id.
pub fn dismiss(
    state_dir: &Path,
    candidate_id: &str,
) -> Result<DismissResult, crate::decisions::DecisionError> {
    dismiss_if_enabled(
        state_dir,
        candidate_id,
        crate::features::on(crate::decisions::FEATURE),
        crate::features::on(FEATURE),
    )
}

/// Testable entry point for [`dismiss`] with explicit switch flags.
pub fn dismiss_if_enabled(
    state_dir: &Path,
    candidate_id: &str,
    decisions_on: bool,
    cards_on: bool,
) -> Result<DismissResult, crate::decisions::DecisionError> {
    use crate::decisions::DecisionError;
    if !decisions_on {
        return Err(DecisionError::Disabled);
    }
    if !cards_on {
        return Err(DecisionError::InvalidState(
            "Decision cards are turned off (friday feature decision-cards on).".into(),
        ));
    }
    let clean_id = candidate_id.trim();
    if clean_id.is_empty() {
        return Err(DecisionError::InvalidInput(
            "Candidate id cannot be empty.".into(),
        ));
    }

    let _guard = FILE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut state = load_read_only(state_dir);
    let Some(idx) = state.pending.iter().position(|c| c.id == clean_id) else {
        return Err(DecisionError::NotFound(format!(
            "Decision suggestion {clean_id} not found."
        )));
    };
    if state.pending[idx].dismissed {
        return Ok(DismissResult {
            candidate_id: clean_id.to_string(),
            already_dismissed: true,
        });
    }

    let key = normalize_dismiss_key(&state.pending[idx].text);
    if !key.is_empty() {
        push_capped(&mut state.dismissed, key, MAX_DISMISSED);
    }
    state.pending[idx].dismissed = true;
    save_state(state_dir, &state)?;

    Ok(DismissResult {
        candidate_id: clean_id.to_string(),
        already_dismissed: false,
    })
}

/// Evaluate an ask after completion in `GoalRunner` and, on Linux outside unit
/// tests, show it via the existing `notify-send --wait --action` card surface.
#[allow(clippy::too_many_arguments)]
pub fn maybe_deliver_for_goal(
    state_dir: &Path,
    workspaces_dir: &Path,
    resolved_project: Option<&Path>,
    cwd: Option<&Path>,
    ask_text: &str,
    ask_id: &str,
    session_id: &str,
    private_mode: bool,
    now: i64,
) {
    let private_now = private_mode || is_private_mode(state_dir);
    let Some(cand) = offer_if_enabled(
        state_dir,
        workspaces_dir,
        resolved_project,
        cwd,
        ask_text,
        Some(ask_id),
        session_id,
        private_now,
        now,
        crate::features::on(crate::decisions::FEATURE),
        crate::features::on(FEATURE),
    ) else {
        return;
    };
    deliver_notice(state_dir, &cand);
}

#[cfg(all(target_os = "linux", not(test)))]
fn deliver_notice(state_dir: &Path, cand: &PendingCandidate) {
    let Ok(handle) = tokio::runtime::Handle::try_current() else {
        return;
    };
    let dir = state_dir.to_path_buf();
    let id = cand.id.clone();
    let title = format!("Remember decision for {}?", cand.project_name);
    let body = cand.text.clone();
    handle.spawn(async move {
        let out = tokio::process::Command::new("notify-send")
            .args([
                "--app-name=FRIDAY",
                // Never held back by do-not-disturb or a fullscreen window, and stays until answered.
                "--urgency=critical",
                "--category=friday.decision",
                "--wait",
                "--expire-time=20000",
                "--action=accept=Remember",
                "--action=dismiss=Not now",
                "--",
            ])
            .arg(&title)
            .arg(&body)
            .stdin(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .kill_on_drop(true)
            .output()
            .await;
        if let Some(o) = out.ok().filter(|o| o.status.success()) {
            match String::from_utf8_lossy(&o.stdout).trim() {
                "accept" => {
                    let _ = accept(&dir, &id, chrono::Local::now().timestamp());
                }
                "dismiss" => {
                    let _ = dismiss(&dir, &id);
                }
                _ => {}
            }
        }
    });
}

#[cfg(not(all(target_os = "linux", not(test))))]
fn deliver_notice(_state_dir: &Path, _cand: &PendingCandidate) {}

// ---------------------------------------------------------------------------
// Classifier: `decision_suggestion(text) -> Option<String>`
// ---------------------------------------------------------------------------

const EXTERNAL_PREFIXES: &[&str] = &[
    "tool output:",
    "output:",
    "stdout:",
    "stderr:",
    "from web:",
    "web result:",
    "pasted:",
    "quote:",
    "from:",
    "re:",
    "said:",
    "wrote:",
    "quoted:",
];

const UNCERTAINTY_PHRASES: &[&str] = &[
    "should we",
    "what if",
    "i think",
    "not sure",
    "let's consider",
    "let us consider",
    "we could",
    "leaning toward",
    "lean toward",
    "thinking about",
    "wondering if",
    "wonder if",
];

const UNCERTAINTY_WORDS: &[&str] = &[
    "maybe",
    "perhaps",
    "possibly",
    "probably",
    "could",
    "might",
    "consider",
    "considering",
    "unsure",
    "tentative",
    "tentatively",
    "wondering",
    "whether",
    "unless",
];

const NEGATION_TOKENS: &[&str] = &[
    "not",
    "never",
    "neither",
    "nor",
    "cannot",
    "can't",
    "won't",
    "don't",
    "didn't",
    "haven't",
    "hasn't",
    "isn't",
    "aren't",
    "wasn't",
    "weren't",
    "wouldn't",
    "couldn't",
    "shouldn't",
    "cancel",
    "cancelled",
    "canceled",
    "undo",
    "revoke",
    "nevermind",
];

const NEGATION_PHRASES: &[&str] = &["no longer", "never mind", "scratch that", "forget that"];

/// Clear decision trigger phrases, ordered more-specific first.
const DECISION_PHRASES: &[&str] = &[
    "we'll go with",
    "let's go with",
    "we are going with",
    "we're going with",
    "from now on, we",
    "from now on we",
    "the decision is",
    "decided to",
    "we will",
];

const VAGUE_WORDS: &[&str] = &[
    "it",
    "this",
    "that",
    "these",
    "those",
    "them",
    "one",
    "something",
    "anything",
    "nothing",
    "everything",
    "made",
    "final",
    "pending",
    "tbd",
    "see",
    "check",
    "look",
    "try",
    "wait",
    "later",
    "soon",
    "here",
    "there",
    "now",
    "then",
    "so",
    "yes",
    "no",
    "ok",
    "okay",
    "do",
    "be",
    "have",
    "get",
    "go",
    "to",
    "a",
    "an",
    "the",
    "for",
    "of",
    "on",
    "in",
    "with",
];

const EPHEMERAL_WE_WILL_VERBS: &[&str] = &[
    "see",
    "check",
    "look",
    "talk",
    "discuss",
    "revisit",
    "ask",
    "wait",
    "try",
    "test",
    "meet",
    "call",
    "ping",
    "email",
    "reply",
    "send",
    "review",
    "decide",
    "think",
    "consider",
    "figure",
    "find",
    "know",
    "let",
    "fix",
    "investigate",
    "debug",
    "add",
    "tell",
    "show",
    "explain",
    "summarize",
    "list",
    "update",
];

const FUTURE_CHORE_TIMES: &[&str] = &[
    "tomorrow",
    "after lunch",
    "next week",
    "in a minute",
    "shortly",
    "tonight",
    "later",
];

fn normalize_apostrophes(s: &str) -> String {
    s.replace('’', "'")
}

/// Replace blockquotes (`>`), fenced code blocks, inline backticks, and quoted
/// spans with spaces, preserving 1:1 character indices with `chars`.
fn mask_quoted_and_fences(chars: &[char]) -> Vec<char> {
    let n = chars.len();
    let mut out = chars.to_vec();
    let mut i = 0;
    let mut line_start = true;

    while i < n {
        // Line starting with `>` (after optional horizontal spaces).
        if line_start {
            let mut j = i;
            while j < n && matches!(chars[j], ' ' | '\t') {
                j += 1;
            }
            if j < n && chars[j] == '>' {
                while i < n && chars[i] != '\n' {
                    out[i] = ' ';
                    i += 1;
                }
                line_start = true;
                continue;
            }
        }

        // Fenced code block ``` ... ```
        if i + 2 < n && chars[i] == '`' && chars[i + 1] == '`' && chars[i + 2] == '`' {
            out[i..i + 3].fill(' ');
            i += 3;
            while i < n {
                if i + 2 < n && chars[i] == '`' && chars[i + 1] == '`' && chars[i + 2] == '`' {
                    out[i..i + 3].fill(' ');
                    i += 3;
                    break;
                }
                if chars[i] != '\n' {
                    out[i] = ' ';
                }
                i += 1;
            }
            line_start = false;
            continue;
        }

        // Inline backtick `...`
        if chars[i] == '`' {
            out[i] = ' ';
            i += 1;
            while i < n && chars[i] != '`' && chars[i] != '\n' {
                out[i] = ' ';
                i += 1;
            }
            if i < n && chars[i] == '`' {
                out[i] = ' ';
                i += 1;
            }
            line_start = false;
            continue;
        }

        // Double quotes "..." or “...”
        if chars[i] == '"' || chars[i] == '“' {
            let close = if chars[i] == '“' { '”' } else { '"' };
            out[i] = ' ';
            i += 1;
            while i < n && chars[i] != close && chars[i] != '\n' {
                out[i] = ' ';
                i += 1;
            }
            if i < n && chars[i] == close {
                out[i] = ' ';
                i += 1;
            }
            line_start = false;
            continue;
        }

        // Single quotes '...' or ‘...’ (ignore apostrophes inside contractions).
        if chars[i] == '\'' || chars[i] == '‘' {
            let prev_is_boundary = i == 0
                || chars[i - 1].is_whitespace()
                || matches!(chars[i - 1], ':' | '(' | '[' | '-' | '\n');
            if prev_is_boundary {
                let close = if chars[i] == '‘' { '’' } else { '\'' };
                // Look ahead on the same line for a matching closing quote.
                let mut k = i + 1;
                let mut found_close = None;
                while k < n && chars[k] != '\n' {
                    if chars[k] == close {
                        let next_ok = k + 1 == n
                            || chars[k + 1].is_whitespace()
                            || matches!(chars[k + 1], '.' | ',' | ';' | '!' | '?' | ')' | ']');
                        if next_ok {
                            found_close = Some(k);
                            break;
                        }
                    }
                    k += 1;
                }
                if let Some(end_q) = found_close {
                    for slot in &mut out[i..=end_q] {
                        *slot = ' ';
                    }
                    i = end_q + 1;
                    line_start = false;
                    continue;
                }
            }
        }

        line_start = chars[i] == '\n';
        i += 1;
    }
    out
}

fn is_word_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '\'' || c == '_'
}

fn find_phrase_bounded(haystack: &str, phrase: &str) -> Option<usize> {
    let mut start = 0;
    while let Some(pos) = haystack[start..].find(phrase) {
        let abs = start + pos;
        let before_ok = haystack[..abs]
            .chars()
            .next_back()
            .is_none_or(|c| !is_word_char(c));
        let end = abs + phrase.len();
        let after_ok = haystack[end..]
            .chars()
            .next()
            .is_none_or(|c| !is_word_char(c));
        if before_ok && after_ok {
            return Some(abs);
        }
        start = abs + phrase.len();
    }
    None
}

fn has_any_phrase(haystack: &str, phrases: &[&str]) -> bool {
    phrases
        .iter()
        .any(|p| find_phrase_bounded(haystack, p).is_some())
}

fn has_any_token(haystack: &str, tokens: &[&str]) -> bool {
    haystack
        .split(|c: char| !is_word_char(c))
        .any(|w| !w.is_empty() && tokens.contains(&w))
}

fn sentence_ranges(chars: &[char]) -> Vec<(usize, usize)> {
    let n = chars.len();
    let mut out = Vec::new();
    let mut start = 0;
    let mut i = 0;
    while i < n {
        let split = match chars[i] {
            '\n' | '!' => true,
            '.' => {
                let next_ok = i + 1 == n || chars[i + 1].is_whitespace();
                // Avoid splitting on single-letter abbreviations or decimals like `e.g.` / `1.2`.
                let prev_alpha = i > 0 && chars[i - 1].is_ascii_alphabetic();
                let next_alpha = i + 1 < n && chars[i + 1].is_ascii_alphabetic();
                next_ok && !(prev_alpha && next_alpha)
            }
            _ => false,
        };
        if split {
            let end = if chars[i] == '\n' { i } else { i + 1 };
            if end > start {
                out.push((start, end));
            }
            i += 1;
            start = i;
        } else {
            i += 1;
        }
    }
    if start < n {
        out.push((start, n));
    }
    out
}

fn strip_filler_prefix(s: &str) -> String {
    for prefix in ["okay, ", "ok, ", "so, ", "well, ", "alright, "] {
        if s.len() >= prefix.len()
            && s.is_char_boundary(prefix.len())
            && s.as_bytes()[..prefix.len()].eq_ignore_ascii_case(prefix.as_bytes())
        {
            let rest = s[prefix.len()..].trim_start();
            let mut chars = rest.chars();
            return match chars.next() {
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                None => String::new(),
            };
        }
    }
    s.to_string()
}

/// Pure classifier deciding only whether to show a decision card, from the
/// owner's own typed or spoken text.
///
/// Precision over recall: skips quoted/fenced/tool/web text, questions,
/// uncertainty, commands/commitments, ambiguous statements, and negations
/// (unless trivially a positive reversal). Returns the cleaned candidate sentence.
pub fn decision_suggestion(text: &str) -> Option<String> {
    let trimmed = text.trim();
    if trimmed.is_empty() || trimmed.contains('?') {
        return None;
    }
    if trimmed.starts_with(['>', '"', '\'', '“', '‘', '`', '[']) {
        return None;
    }
    let trimmed_lower = trimmed.to_lowercase();
    if EXTERNAL_PREFIXES
        .iter()
        .any(|p| trimmed_lower.starts_with(p))
    {
        return None;
    }

    let orig_chars: Vec<char> = trimmed.chars().collect();
    let masked_chars = mask_quoted_and_fences(&orig_chars);
    let masked_full =
        normalize_apostrophes(&masked_chars.iter().collect::<String>()).to_lowercase();
    if has_any_phrase(&masked_full, UNCERTAINTY_PHRASES)
        || has_any_token(&masked_full, UNCERTAINTY_WORDS)
    {
        return None;
    }

    for (start, end) in sentence_ranges(&orig_chars) {
        let orig_raw: String = orig_chars[start..end].iter().collect();
        let orig_trimmed = orig_raw.trim();
        if orig_trimmed.is_empty() {
            continue;
        }
        let masked_raw: String = masked_chars[start..end].iter().collect();
        let masked_norm = normalize_apostrophes(
            &masked_raw
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .to_lowercase(),
        );
        if masked_norm.is_empty() {
            continue;
        }
        if masked_norm.starts_with(['>', '['])
            || EXTERNAL_PREFIXES.iter().any(|p| masked_norm.starts_with(p))
        {
            continue;
        }
        if has_any_phrase(&masked_norm, NEGATION_PHRASES)
            || has_any_token(&masked_norm, NEGATION_TOKENS)
        {
            continue;
        }

        let Some((phrase, _idx)) = DECISION_PHRASES
            .iter()
            .filter_map(|p| find_phrase_bounded(&masked_norm, p).map(|i| (*p, i)))
            .min_by_key(|(_, i)| *i)
        else {
            continue;
        };

        // Locate the remainder in the normalized sentence (matching the unmasked phrase).
        let orig_collapsed: String = orig_trimmed
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        let orig_lower = normalize_apostrophes(&orig_collapsed).to_lowercase();
        let Some(orig_idx) = find_phrase_bounded(&orig_lower, phrase) else {
            continue;
        };
        let after = orig_lower[orig_idx + phrase.len()..]
            .trim_start_matches([':', ',', '-', ' '])
            .trim();
        if after.is_empty() || after.chars().count() > MAX_CANDIDATE_CHARS {
            continue;
        }

        let words: Vec<&str> = after
            .split(|c: char| !is_word_char(c))
            .filter(|w| !w.is_empty())
            .collect();
        if words.is_empty() {
            continue;
        }
        let has_content = words
            .iter()
            .any(|w| w.len() >= 2 && !VAGUE_WORDS.contains(w));
        if !has_content {
            continue;
        }
        if words.len() <= 6 && words.contains(&"or") {
            continue;
        }
        if phrase == "we will" {
            let first = words[0];
            if EPHEMERAL_WE_WILL_VERBS.contains(&first) || has_any_phrase(after, FUTURE_CHORE_TIMES)
            {
                continue;
            }
        }

        let candidate = strip_filler_prefix(&orig_collapsed);
        if candidate.is_empty() || candidate.chars().count() > MAX_CANDIDATE_CHARS {
            continue;
        }
        let (masked_out, secret_count) = friday_goal_execution::mask_secrets(&candidate);
        if secret_count > 0 {
            continue;
        }
        return Some(masked_out);
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;

    const T: i64 = 1_800_000_000;

    fn tmp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!(
            "friday-decision-cards-{tag}-{}-{}",
            std::process::id(),
            uuid::Uuid::new_v4()
        ));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn classifier_forty_case_table() {
        let cases: &[(&str, &str, Option<&str>)] = &[
            // --- 10 explicit decisions (show) ---
            (
                "explicit-01",
                "We will use SQLite for local state.",
                Some("We will use SQLite for local state."),
            ),
            (
                "explicit-02",
                "We'll go with Postgres for sessions.",
                Some("We'll go with Postgres for sessions."),
            ),
            (
                "explicit-03",
                "Let's go with Quickshell for the Linux shell.",
                Some("Let's go with Quickshell for the Linux shell."),
            ),
            (
                "explicit-04",
                "We decided to keep the decisions journal append-only.",
                Some("We decided to keep the decisions journal append-only."),
            ),
            (
                "explicit-05",
                "Decided to use ed25519 for pairing tokens.",
                Some("Decided to use ed25519 for pairing tokens."),
            ),
            (
                "explicit-06",
                "The decision is to drop XML config support.",
                Some("The decision is to drop XML config support."),
            ),
            (
                "explicit-07",
                "We are going with Rust for the daemon.",
                Some("We are going with Rust for the daemon."),
            ),
            (
                "explicit-08",
                "We're going with Wayland only on Linux.",
                Some("We're going with Wayland only on Linux."),
            ),
            (
                "explicit-09",
                "From now on we use 0600 permissions for state files.",
                Some("From now on we use 0600 permissions for state files."),
            ),
            (
                "explicit-10",
                "Okay,   from now on, we store \"SQLite\" backups locally.",
                Some("From now on, we store \"SQLite\" backups locally."),
            ),
            // --- 8 possibilities / uncertainty (no) ---
            ("poss-01", "Maybe we will use SQLite for local state.", None),
            ("poss-02", "Should we go with Postgres for sessions?", None),
            (
                "poss-03",
                "We could go with Quickshell for the shell.",
                None,
            ),
            ("poss-04", "What if we go with Postgres instead?", None),
            ("poss-05", "We'll go with SQLite?", None),
            (
                "poss-06",
                "I think we'll go with Postgres for sessions.",
                None,
            ),
            ("poss-07", "We might use SQLite for local state.", None),
            (
                "poss-08",
                "Not sure if we decided to use Redis; let's consider Memcached.",
                None,
            ),
            // --- 6 commands / commitments (no) ---
            ("cmd-01", "Add Fedora to the milestone", None),
            ("cmd-02", "Fix the bug in login.rs", None),
            ("cmd-03", "Run cargo test and summarize the failures", None),
            ("cmd-04", "Remind me to check the release tomorrow", None),
            ("cmd-05", "We will check the CI logs after lunch", None),
            ("cmd-06", "We will review the PR tomorrow", None),
            // --- 6 quoted / external / pasted texts (no) ---
            ("quoted-01", "> We will use SQLite for local state.", None),
            (
                "quoted-02",
                "\"We'll go with Postgres for sessions.\"",
                None,
            ),
            (
                "quoted-03",
                "Alice said \"we decided to use Redis for caching.\"",
                None,
            ),
            (
                "quoted-04",
                "```\nWe are going with YAML for config.\n```",
                None,
            ),
            ("quoted-05", "From the docs: `let's go with sqlite`", None),
            (
                "quoted-06",
                "Tool output: we decided to retry with backoff",
                None,
            ),
            // --- 6 negations / reversals (no unless trivially a reversal) ---
            ("neg-01", "We will not use Redis for caching.", None),
            ("neg-02", "We didn't decide to switch databases yet.", None),
            ("neg-03", "We're not going with MongoDB.", None),
            ("neg-04", "Decided not to ship telemetry.", None),
            ("neg-05", "We haven't decided to drop v1.", None),
            (
                "rev-06",
                "Actually, let's go with SQLite instead.",
                Some("Actually, let's go with SQLite instead."),
            ),
            // --- 4 ambiguous (no) ---
            ("ambig-01", "Let's go with that.", None),
            ("ambig-02", "The decision is made.", None),
            ("ambig-03", "We'll go with Postgres or MySQL.", None),
            ("ambig-04", "We decided to do it.", None),
        ];

        assert_eq!(cases.len(), 40);
        for (label, input, expected) in cases {
            let actual = decision_suggestion(input);
            assert_eq!(
                actual.as_deref(),
                *expected,
                "case {label} failed for input: {input:?}"
            );
        }
    }

    #[test]
    fn gate_blocks_second_card_in_same_session() {
        let state = CardState {
            last_shown: Some(T - 10_000),
            shown_sessions: vec!["sess-1".into()],
            ..CardState::default()
        };
        let res = evaluate_gate(
            &state,
            &GateInput {
                decisions_on: true,
                cards_on: true,
                private_mode: false,
                quiet: false,
                session_id: "sess-1",
                project_resolved: true,
                text: "We'll go with SQLite.",
                now: T,
            },
        );
        assert_eq!(res, Err(BlockReason::SessionLimit));

        // Different session after cooldown passes.
        let ok = evaluate_gate(
            &state,
            &GateInput {
                decisions_on: true,
                cards_on: true,
                private_mode: false,
                quiet: false,
                session_id: "sess-2",
                project_resolved: true,
                text: "We'll go with SQLite.",
                now: T,
            },
        );
        assert_eq!(ok.as_deref(), Ok("We'll go with SQLite."));
    }

    #[test]
    fn gate_enforces_sixty_minute_cooldown_across_sessions() {
        let state = CardState {
            last_shown: Some(T),
            shown_sessions: vec!["sess-1".into()],
            ..CardState::default()
        };
        let blocked = evaluate_gate(
            &state,
            &GateInput {
                decisions_on: true,
                cards_on: true,
                private_mode: false,
                quiet: false,
                session_id: "sess-2",
                project_resolved: true,
                text: "We'll go with Postgres.",
                now: T + COOLDOWN_SECS - 1,
            },
        );
        assert_eq!(blocked, Err(BlockReason::Cooldown));

        let allowed = evaluate_gate(
            &state,
            &GateInput {
                decisions_on: true,
                cards_on: true,
                private_mode: false,
                quiet: false,
                session_id: "sess-2",
                project_resolved: true,
                text: "We'll go with Postgres.",
                now: T + COOLDOWN_SECS,
            },
        );
        assert_eq!(allowed.as_deref(), Ok("We'll go with Postgres."));
    }

    #[test]
    fn gate_blocks_unresolved_project_private_mode_quiet_and_switches_off() {
        let base = GateInput {
            decisions_on: true,
            cards_on: true,
            private_mode: false,
            quiet: false,
            session_id: "sess-1",
            project_resolved: true,
            text: "We'll go with SQLite.",
            now: T,
        };
        let state = CardState::default();

        assert_eq!(
            evaluate_gate(
                &state,
                &GateInput {
                    project_resolved: false,
                    ..base
                }
            ),
            Err(BlockReason::UnresolvedProject)
        );
        assert_eq!(
            evaluate_gate(
                &state,
                &GateInput {
                    private_mode: true,
                    ..base
                }
            ),
            Err(BlockReason::PrivateMode)
        );
        assert_eq!(
            evaluate_gate(
                &state,
                &GateInput {
                    quiet: true,
                    ..base
                }
            ),
            Err(BlockReason::Quiet)
        );
        assert_eq!(
            evaluate_gate(
                &state,
                &GateInput {
                    cards_on: false,
                    ..base
                }
            ),
            Err(BlockReason::Disabled)
        );
        assert_eq!(
            evaluate_gate(
                &state,
                &GateInput {
                    decisions_on: false,
                    ..base
                }
            ),
            Err(BlockReason::Disabled)
        );
    }

    #[test]
    fn dismissed_candidate_is_never_shown_again_and_list_is_capped() {
        let root = tmp("dismiss");
        let state = root.join("state");
        let ws = root.join("ws");
        let proj = root.join("project-atlas");
        std::fs::create_dir_all(&state).unwrap();
        std::fs::create_dir_all(&ws).unwrap();
        std::fs::create_dir_all(&proj).unwrap();

        let cand = offer_if_enabled(
            &state,
            &ws,
            Some(&proj),
            None,
            "We'll go with SQLite.",
            Some("goal-1"),
            "sess-1",
            false,
            T,
            true,
            true,
        )
        .expect("first offer succeeds");

        let d1 = dismiss_if_enabled(&state, &cand.id, true, true).unwrap();
        assert!(!d1.already_dismissed);
        let d2 = dismiss_if_enabled(&state, &cand.id, true, true).unwrap();
        assert!(d2.already_dismissed);

        // Even in a new session well after cooldown, the same candidate text stays suppressed.
        let again = offer_if_enabled(
            &state,
            &ws,
            Some(&proj),
            None,
            "  we'll go with sqlite  ",
            Some("goal-2"),
            "sess-2",
            false,
            T + COOLDOWN_SECS + 100,
            true,
            true,
        );
        assert_eq!(again, None);

        // Dismissed list cap works.
        let mut s = CardState::default();
        for i in 0..(MAX_DISMISSED + 20) {
            push_capped(&mut s.dismissed, format!("item-{i}"), MAX_DISMISSED);
        }
        assert_eq!(s.dismissed.len(), MAX_DISMISSED);
        assert_eq!(s.dismissed.first().map(String::as_str), Some("item-20"));

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn switches_off_write_nothing_and_accept_saves_idempotently_with_provenance() {
        let root = tmp("accept");
        let state = root.join("state");
        let ws = root.join("ws");
        let proj = root.join("project-atlas");
        std::fs::create_dir_all(&state).unwrap();
        std::fs::create_dir_all(&ws).unwrap();
        std::fs::create_dir_all(&proj).unwrap();

        // Off -> nothing suggested, nothing written.
        assert_eq!(
            offer_if_enabled(
                &state,
                &ws,
                Some(&proj),
                None,
                "We'll go with SQLite.",
                Some("goal-0"),
                "sess-0",
                false,
                T,
                true,
                false,
            ),
            None
        );
        assert!(!file(&state).exists());

        assert_eq!(
            offer_if_enabled(
                &state,
                &ws,
                Some(&proj),
                None,
                "We'll go with SQLite.",
                Some("goal-0"),
                "sess-0",
                false,
                T,
                false,
                true,
            ),
            None
        );
        assert!(!file(&state).exists());

        // Offer and accept.
        let cand = offer_if_enabled(
            &state,
            &ws,
            Some(&proj),
            None,
            "We'll go with SQLite for local state.",
            Some("goal-42"),
            "sess-1",
            false,
            T,
            true,
            true,
        )
        .expect("offer created");
        assert_eq!(cand.id, "dc-1");

        // Nothing in decisions journal before explicit accept!
        let pid = crate::decisions::project_id(&proj).unwrap();
        assert!(
            crate::decisions::list_if_enabled(&state, &pid, true, T, true)
                .unwrap()
                .is_empty()
        );

        let first = accept_if_enabled(&state, &cand.id, T + 5, true, true).unwrap();
        assert!(first.remember.created);
        assert_eq!(first.remember.decision.id, "d-1");
        assert_eq!(
            first.remember.decision.source_ask_id.as_deref(),
            Some("goal-42")
        );
        assert_eq!(first.remember.decision.provenance, "ask:goal-42");

        // Accepting the same candidate id again is idempotent.
        let second = accept_if_enabled(&state, &cand.id, T + 10, true, true).unwrap();
        assert!(!second.remember.created);
        assert_eq!(second.remember.decision.id, "d-1");

        let all = crate::decisions::list_if_enabled(&state, &pid, true, T + 20, true).unwrap();
        assert_eq!(all.len(), 1);

        // Explicit `decisions::remember_if_enabled` is never limited by card state.
        let manual = crate::decisions::remember_if_enabled(
            &state,
            &pid,
            "Use Postgres for sessions",
            None,
            None,
            T + 25,
            true,
        )
        .unwrap();
        assert!(manual.created);
        assert_eq!(manual.decision.id, "d-2");

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn quiet_flag_and_interruption_budget_mute_block_offer() {
        let root = tmp("quiet");
        let state = root.join("state");
        let ws = root.join("ws");
        let proj = root.join("project-atlas");
        std::fs::create_dir_all(&state).unwrap();
        std::fs::create_dir_all(&ws).unwrap();
        std::fs::create_dir_all(&proj).unwrap();

        // Dry run does not write decision-cards.json or interrupt-budget.json.
        let dry = suggest_dry_run_in(
            &state,
            &ws,
            "We'll go with SQLite.",
            Some(&proj),
            None,
            "sess-1",
            false,
            T,
            true,
            true,
        );
        assert_eq!(dry.as_deref(), Some("We'll go with SQLite."));
        assert!(!file(&state).exists());
        assert!(!crate::interrupt_budget::file(&state).exists());

        // Quiet flag blocks.
        std::fs::write(crate::shell_state::quiet_flag_in(&state), "").unwrap();
        assert!(is_quiet(&state, T));
        assert_eq!(
            suggest_dry_run_in(
                &state,
                &ws,
                "We'll go with SQLite.",
                Some(&proj),
                None,
                "sess-1",
                false,
                T,
                true,
                true,
            ),
            None
        );
        std::fs::remove_file(crate::shell_state::quiet_flag_in(&state)).unwrap();

        // Muting decision-card in interruption budget blocks.
        assert!(crate::interrupt_budget::mute_in(&state, BUDGET_KIND).unwrap());
        assert!(is_quiet(&state, T));
        assert_eq!(
            offer_if_enabled(
                &state,
                &ws,
                Some(&proj),
                None,
                "We'll go with SQLite.",
                Some("goal-9"),
                "sess-1",
                false,
                T,
                true,
                true,
            ),
            None
        );
        assert!(!file(&state).exists());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn private_mode_fails_closed_on_a_state_file_it_cannot_read() {
        let d = tmp("privclosed");
        assert!(!is_private_mode(&d), "no state file: not private");
        std::fs::write(d.join("state.json"), r#"{"private": false}"#).unwrap();
        assert!(!is_private_mode(&d));
        std::fs::write(d.join("state.json"), r#"{"private": true}"#).unwrap();
        assert!(is_private_mode(&d));
        std::fs::write(d.join("state.json"), "{not json").unwrap();
        assert!(is_private_mode(&d), "an unreadable state is private");
        let _ = std::fs::remove_dir_all(&d);
    }
}
