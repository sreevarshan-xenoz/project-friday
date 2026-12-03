//! Getting to know you (`friday know`, switch: `getting-to-know`): up to
//! five optional questions asked at most once a day in the morning brief or
//! by `friday know`, never on the first run day. Answers write directly to
//! FRIDAY's existing files (`memory.md`, voice `settings.json`,
//! `standing.json`, `private-windows`) and preferences come only from these
//! explicit answers.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use chrono::{Local, TimeZone};
use serde::{Deserialize, Serialize};

/// One of the five optional questions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Question {
    pub id: &'static str,
    pub text: &'static str,
    pub applies: &'static str,
}

/// Fixed table of the five getting-to-know-you questions, in order.
pub const QUESTIONS: [Question; 5] = [
    Question {
        id: "name",
        text: "What should I call you?",
        applies: "Writes \"My name is <name>\" to memory.md.",
    },
    Question {
        id: "length",
        text: "Do you prefer brief, normal, or detailed answers?",
        applies: "Sets length in voice settings.json.",
    },
    Question {
        id: "quiet",
        text: "What are your quiet hours, if any (like 22-7)?",
        applies: "Sets quiet hours in standing.json.",
    },
    Question {
        id: "private",
        text: "Are there folders or apps FRIDAY must never touch?",
        applies: "Adds never-touch lines to private-windows.",
    },
    Question {
        id: "language",
        text: "Which language should I answer in?",
        applies: "Writes \"My preferred language is <language>\" to memory.md.",
    },
];

/// Persisted getting-to-know state in `know.json` inside FRIDAY's state dir.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct State {
    /// Local date (`YYYY-MM-DD`) when FRIDAY first ran; no question on this day.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first_day: Option<String>,
    /// Question id -> local date (`YYYY-MM-DD`) when it was asked or answered.
    #[serde(default)]
    pub asked: BTreeMap<String, String>,
    /// Question id -> normalized answer provided by the person.
    #[serde(default)]
    pub answers: BTreeMap<String, String>,
    /// Question ids explicitly skipped; never asked again.
    #[serde(default)]
    pub skipped: Vec<String>,
}

/// Existing files that answers are applied to.
#[derive(Debug, Clone)]
pub struct Targets {
    pub memory: PathBuf,
    pub voice_settings: PathBuf,
    pub standing: PathBuf,
    pub private_windows: PathBuf,
    pub refusals: Option<PathBuf>,
}

impl Targets {
    /// The real user config/data files for this platform.
    pub fn system() -> Self {
        let cfg = config_dir();
        Self {
            memory: crate::about::path(),
            voice_settings: crate::speech::voice_dir().join("settings.json"),
            standing: crate::standing::store_path(),
            private_windows: cfg.join("private-windows"),
            refusals: Some(crate::memory_refusals::default_path()),
        }
    }

    /// Targets rooted inside given directories (used by tests).
    pub fn in_dir(config_dir: &Path, data_dir: &Path, state_dir: &Path) -> Self {
        Self {
            memory: config_dir.join("memory.md"),
            voice_settings: data_dir.join("voice").join("settings.json"),
            standing: state_dir.join("standing.json"),
            private_windows: config_dir.join("private-windows"),
            refusals: Some(state_dir.join("memory-refusals.jsonl")),
        }
    }
}

fn config_dir() -> PathBuf {
    #[cfg(windows)]
    let base = std::env::var_os("APPDATA").map(PathBuf::from);
    #[cfg(not(windows))]
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")));
    base.unwrap_or_default().join("friday")
}

fn file(state_dir: &Path) -> PathBuf {
    state_dir.join("know.json")
}

fn day_of(ts: i64) -> Option<String> {
    Local
        .timestamp_opt(ts, 0)
        .earliest()
        .map(|d| d.format("%Y-%m-%d").to_string())
}

/// Looks up one of the 5 questions by id.
pub fn find(id: &str) -> Option<&'static Question> {
    QUESTIONS.iter().find(|q| q.id == id)
}

/// Loads `know.json`, or creates it with `first_day` set to today so the
/// first run day never asks a question.
pub fn load_or_init(state_dir: &Path, now: i64) -> State {
    let p = file(state_dir);
    if let Ok(bytes) = std::fs::read(&p) {
        if let Ok(mut s) = serde_json::from_slice::<State>(&bytes) {
            if s.first_day.is_none() {
                s.first_day = day_of(now);
                let _ = save(state_dir, &s);
            }
            return s;
        }
    }
    let s = State {
        first_day: day_of(now),
        ..Default::default()
    };
    let _ = save(state_dir, &s);
    s
}

/// Writes `know.json` atomically, owner-only on Unix.
pub fn save(state_dir: &Path, state: &State) -> std::io::Result<()> {
    write_atomic(
        &file(state_dir),
        serde_json::to_string_pretty(state)?.as_bytes(),
    )
}

fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("tmp");
    let mut opts = std::fs::OpenOptions::new();
    opts.create(true).write(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut f = opts.open(&tmp)?;
    f.write_all(bytes)?;
    drop(f);
    std::fs::rename(tmp, path)
}

/// The next unanswered, unskipped question, at most once per local day and
/// never on the first run day.
pub fn next_question(state: &State, now: i64) -> Option<&'static Question> {
    let today = day_of(now)?;
    if state.first_day.as_deref() == Some(today.as_str()) {
        return None;
    }
    if state.asked.values().any(|d| d == &today) {
        return None;
    }
    QUESTIONS
        .iter()
        .find(|q| !state.answers.contains_key(q.id) && !state.skipped.iter().any(|s| s == q.id))
}

fn clean_prefixed<'a>(raw: &'a str, prefixes: &[&str]) -> &'a str {
    let trimmed = raw.trim();
    let lower = trimmed.to_lowercase();
    for p in prefixes {
        if lower.starts_with(p) {
            return trimmed[p.len()..].trim();
        }
    }
    trimmed
}

fn check_plain(
    text: &str,
    max_len: usize,
    refusals: Option<&Path>,
    now: i64,
) -> Result<(), String> {
    if text.is_empty() {
        return Err("Please provide a non-empty answer.".into());
    }
    if text.contains('\n') || text.contains('\r') || text.chars().count() > max_len {
        return Err(format!(
            "Keep your answer to one line under {max_len} characters."
        ));
    }
    if friday_goal_execution::mask_secrets(text).0 != text {
        if let Some(rp) = refusals {
            let _ = crate::memory_refusals::record_at(
                rp,
                now,
                crate::memory_refusals::RefusalKind::Preference,
                crate::memory_refusals::RefusalReason::Secret,
                Some("looked like a secret"),
                None,
            );
        }
        return Err("Please don't put a secret or key here.".into());
    }
    Ok(())
}

fn parse_length(raw: &str) -> Result<&'static str, String> {
    match raw.trim().to_lowercase().as_str() {
        "brief" | "short" | "short answers" => Ok("brief"),
        "normal" | "medium" => Ok("normal"),
        "detailed" | "long" | "longer" | "longer ones" => Ok("detailed"),
        _ => Err("Please answer brief (short), normal, or detailed (long).".into()),
    }
}

fn parse_hour(s: &str) -> Option<u32> {
    let s = s.trim().strip_suffix(":00").unwrap_or(s.trim());
    let h: u32 = s.parse().ok()?;
    (h < 24).then_some(h)
}

fn parse_quiet(raw: &str) -> Result<Option<[u32; 2]>, String> {
    let t = raw.trim().to_lowercase();
    if matches!(t.as_str(), "off" | "none" | "no") {
        return Ok(None);
    }
    let parts = t.split_once('-').or_else(|| t.split_once(" to "));
    if let Some((a, b)) = parts {
        if let (Some(from), Some(to)) = (parse_hour(a), parse_hour(b)) {
            return Ok(Some([from, to]));
        }
    }
    Err("Please answer like 22-7 (hours, 0-23) or off.".into())
}

fn parse_private(raw: &str, refusals: Option<&Path>, now: i64) -> Result<Vec<String>, String> {
    let t = raw.trim();
    if matches!(t.to_lowercase().as_str(), "none" | "no" | "nothing") {
        return Ok(Vec::new());
    }
    let mut items = Vec::new();
    for part in t.split([',', '\n']) {
        let item = clean_prefixed(part, &["never "]);
        if item.is_empty() {
            continue;
        }
        check_plain(item, 120, refusals, now)?;
        if !items.iter().any(|x: &String| x.eq_ignore_ascii_case(item)) {
            items.push(item.to_string());
        }
    }
    if items.is_empty() {
        return Err("Please name folders or apps separated by commas, or \"none\".".into());
    }
    Ok(items)
}

fn apply_length(path: &Path, length: &str) -> Result<(), String> {
    let mut root = std::fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
        .filter(|v| v.is_object())
        .unwrap_or_else(|| serde_json::json!({}));
    if let Some(obj) = root.as_object_mut() {
        obj.insert("length".into(), serde_json::Value::String(length.into()));
    }
    let bytes = serde_json::to_vec_pretty(&root).map_err(|e| e.to_string())?;
    write_atomic(path, &bytes).map_err(|e| format!("Couldn't save {}: {e}", path.display()))
}

fn apply_private(path: &Path, items: &[String]) -> Result<(), String> {
    if items.is_empty() {
        return Ok(());
    }
    let existing = std::fs::read_to_string(path).unwrap_or_default();
    let mut lines: Vec<String> = existing.lines().map(str::to_string).collect();
    for item in items {
        let rule = format!("never {item}");
        let already = lines.iter().any(|l| {
            let trimmed = l.trim();
            trimmed.eq_ignore_ascii_case(&rule) || trimmed.eq_ignore_ascii_case(item)
        });
        if !already {
            lines.push(rule);
        }
    }
    let out = if lines.is_empty() {
        String::new()
    } else {
        lines.join("\n") + "\n"
    };
    write_atomic(path, out.as_bytes()).map_err(|e| format!("Couldn't save {}: {e}", path.display()))
}

fn apply_answer(
    targets: &Targets,
    id: &str,
    text: &str,
    today: &str,
    now: i64,
) -> Result<String, String> {
    let refusals = targets.refusals.as_deref();
    match id {
        "name" => {
            let name = clean_prefixed(text, &["my name is ", "call me ", "i'm ", "i am "]);
            check_plain(name, 80, refusals, now)?;
            crate::about::remember_at(
                &targets.memory,
                &[format!("My name is {name}")],
                today,
                "you said",
            )
            .map_err(|e| format!("Couldn't save memory.md: {e}"))?;
            Ok(name.to_string())
        }
        "length" => {
            let len = parse_length(text)?;
            apply_length(&targets.voice_settings, len)?;
            Ok(len.to_string())
        }
        "quiet" => {
            let range = parse_quiet(text)?;
            let mut store = crate::standing::Store::load(&targets.standing);
            store.quiet = range;
            store
                .save(&targets.standing)
                .map_err(|e| format!("Couldn't save standing.json: {e}"))?;
            Ok(match range {
                Some([a, b]) => format!("{a}-{b}"),
                None => "off".to_string(),
            })
        }
        "private" => {
            let items = parse_private(text, refusals, now)?;
            apply_private(&targets.private_windows, &items)?;
            if items.is_empty() {
                Ok("none".to_string())
            } else {
                Ok(items.join(", "))
            }
        }
        "language" => {
            let lang = clean_prefixed(text, &["my preferred language is ", "answer in "]);
            check_plain(lang, 60, refusals, now)?;
            crate::about::remember_at(
                &targets.memory,
                &[format!("My preferred language is {lang}")],
                today,
                "you said",
            )
            .map_err(|e| format!("Couldn't save memory.md: {e}"))?;
            Ok(lang.to_string())
        }
        _ => Err(unknown_id(id)),
    }
}

fn unknown_id(id: &str) -> String {
    let ids: Vec<&str> = QUESTIONS.iter().map(|q| q.id).collect();
    format!(
        "Unknown question \"{id}\". Choose one of: {}.",
        ids.join(", ")
    )
}

/// Formats one answered preference as a plain rule.
fn rule_for(id: &str, value: &str) -> String {
    match id {
        "name" => format!("Call you: {value}"),
        "length" => format!("Answer length: {value}"),
        "quiet" => match parse_quiet(value) {
            Ok(Some([a, b])) => format!("Quiet hours: {a}:00 to {b}:00"),
            _ => "Quiet hours: off".to_string(),
        },
        "private" => format!("Never touch: {value}"),
        "language" => format!("Answer language: {value}"),
        _ => format!("{id}: {value}"),
    }
}

/// Answers question `id` with `text`, persisting to `know.json` and the real
/// FRIDAY config/memory files.
pub fn answer(state_dir: &Path, id: &str, text: &str, now: i64) -> Result<String, String> {
    answer_to(state_dir, &Targets::system(), id, text, now)
}

/// Answers question `id` with `text`, applying the change to `targets`.
pub fn answer_to(
    state_dir: &Path,
    targets: &Targets,
    id: &str,
    text: &str,
    now: i64,
) -> Result<String, String> {
    if find(id).is_none() {
        return Err(unknown_id(id));
    }
    let today = day_of(now).ok_or_else(|| "Invalid timestamp.".to_string())?;
    let stored = apply_answer(targets, id, text, &today, now)?;
    let mut state = load_or_init(state_dir, now);
    state.answers.insert(id.to_string(), stored.clone());
    state.skipped.retain(|s| s != id);
    state.asked.entry(id.to_string()).or_insert(today);
    save(state_dir, &state).map_err(|e| format!("Couldn't save know.json: {e}"))?;
    Ok(format!("Saved: {}", rule_for(id, &stored)))
}

/// Marks question `id` as skipped so it is never asked again.
pub fn skip(state_dir: &Path, id: &str, now: i64) -> Result<String, String> {
    if find(id).is_none() {
        return Err(unknown_id(id));
    }
    let mut state = load_or_init(state_dir, now);
    if !state.skipped.iter().any(|s| s == id) {
        state.skipped.push(id.to_string());
    }
    save(state_dir, &state).map_err(|e| format!("Couldn't save know.json: {e}"))?;
    Ok(format!("Skipped {id}. I won't ask it again."))
}

/// Clears asked, answers, and skipped lists in `know.json` (preserving
/// `first_day`), leaving existing `memory.md` and settings files untouched.
pub fn reset(state_dir: &Path, now: i64) -> Result<String, String> {
    let mut state = load_or_init(state_dir, now);
    state.asked.clear();
    state.answers.clear();
    state.skipped.clear();
    save(state_dir, &state).map_err(|e| format!("Couldn't save know.json: {e}"))?;
    Ok("Reset getting-to-know questions and answers.".into())
}

/// Human-readable status for `friday know`: plain rules from explicit answers
/// only, plus the next question (if any).
pub fn status(state_dir: &Path, now: i64) -> String {
    let state = load_or_init(state_dir, now);
    let mut out = Vec::new();
    let rules: Vec<String> = QUESTIONS
        .iter()
        .filter_map(|q| {
            state
                .answers
                .get(q.id)
                .map(|v| format!("- {}", rule_for(q.id, v)))
        })
        .collect();
    if rules.is_empty() {
        out.push("What I know about you: nothing set yet.".to_string());
    } else {
        out.push("What I know about you:".to_string());
        out.extend(rules);
    }

    let today = day_of(now).unwrap_or_default();
    if let Some(q) = next_question(&state, now) {
        out.push(format!(
            "\nNext question: {}\n  friday know answer {} <text>\n  friday know skip {}",
            q.text, q.id, q.id
        ));
    } else if let Some(q) = QUESTIONS.iter().find(|q| {
        state.asked.get(q.id).is_some_and(|d| d == &today)
            && !state.answers.contains_key(q.id)
            && !state.skipped.iter().any(|s| s == q.id)
    }) {
        out.push(format!(
            "\nAsked today: {}\n  friday know answer {} <text>\n  friday know skip {}",
            q.text, q.id, q.id
        ));
    } else if QUESTIONS
        .iter()
        .all(|q| state.answers.contains_key(q.id) || state.skipped.iter().any(|s| s == q.id))
    {
        out.push("\nAll 5 questions are settled. (friday know reset to start over)".to_string());
    } else {
        out.push("\nNo new question today (at most one a day).".to_string());
    }
    out.join("\n")
}

/// One optional line for the morning brief (`brief.rs`), at most once a day
/// and never on the first run day. Marks the question as asked today.
pub fn brief_line(state_dir: &Path, now: i64) -> Option<String> {
    if !crate::features::on("getting-to-know") {
        return None;
    }
    let mut state = load_or_init(state_dir, now);
    let q = next_question(&state, now)?;
    let today = day_of(now)?;
    state.asked.insert(q.id.to_string(), today);
    let _ = save(state_dir, &state);
    Some(format!(
        "A question, only if you want: {} (friday know answer {} ...)",
        q.text, q.id
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ts(year: i32, month: u32, day: u32, hour: u32) -> i64 {
        Local
            .with_ymd_and_hms(year, month, day, hour, 0, 0)
            .single()
            .unwrap()
            .timestamp()
    }

    fn temp_dirs(tag: &str) -> (PathBuf, PathBuf, PathBuf, PathBuf) {
        let root = std::env::temp_dir().join(format!(
            "friday-know-{tag}-{}-{}",
            std::process::id(),
            rand::random::<u32>()
        ));
        let state = root.join("state");
        let cfg = root.join("config");
        let data = root.join("data");
        std::fs::create_dir_all(&state).unwrap();
        std::fs::create_dir_all(&cfg).unwrap();
        std::fs::create_dir_all(&data).unwrap();
        (root, state, cfg, data)
    }

    #[test]
    fn table_has_the_five_questions() {
        let ids: Vec<&str> = QUESTIONS.iter().map(|q| q.id).collect();
        assert_eq!(ids, ["name", "length", "quiet", "private", "language"]);
        for q in QUESTIONS {
            assert!(!q.text.is_empty());
            assert!(!q.applies.is_empty());
        }
    }

    #[test]
    fn never_on_first_run_day_and_at_most_once_per_day() {
        let (root, state_dir, _, _) = temp_dirs("once");
        let day1 = ts(2026, 12, 1, 9);
        let day1_later = ts(2026, 12, 1, 20);
        let day2 = ts(2026, 12, 2, 9);
        let day2_later = ts(2026, 12, 2, 15);
        let day3 = ts(2026, 12, 3, 9);

        // First run day: brief_line initializes know.json and asks nothing.
        assert_eq!(brief_line(&state_dir, day1), None);
        assert_eq!(brief_line(&state_dir, day1_later), None);

        // Day 2: asks question 1 once, then nothing else on day 2.
        let line = brief_line(&state_dir, day2).expect("question on day 2");
        assert!(line.starts_with("A question, only if you want: "), "{line}");
        assert!(line.contains("(friday know answer name ...)"), "{line}");
        assert_eq!(brief_line(&state_dir, day2_later), None);

        // Still unanswered on day 3: asks question 1 again once.
        let line3 = brief_line(&state_dir, day3).expect("still unanswered on day 3");
        assert!(line3.contains("(friday know answer name ...)"), "{line3}");

        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn skipped_question_is_never_asked_again() {
        let (root, state_dir, cfg, data) = temp_dirs("skip");
        let day1 = ts(2026, 12, 1, 9);
        let day2 = ts(2026, 12, 2, 9);
        let day3 = ts(2026, 12, 3, 9);

        let _ = load_or_init(&state_dir, day1);
        skip(&state_dir, "name", day2).unwrap();

        let state = load_or_init(&state_dir, day2);
        assert_eq!(next_question(&state, day2).map(|q| q.id), Some("length"));

        let targets = Targets::in_dir(&cfg, &data, &state_dir);
        answer_to(&state_dir, &targets, "length", "brief", day2).unwrap();

        // Day 3 should move to quiet, never back to skipped "name".
        let state = load_or_init(&state_dir, day3);
        assert_eq!(next_question(&state, day3).map(|q| q.id), Some("quiet"));

        // Reset clears skipped and answers so "name" returns.
        reset(&state_dir, day3).unwrap();
        let state = load_or_init(&state_dir, day3);
        assert_eq!(next_question(&state, day3).map(|q| q.id), Some("name"));

        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn each_answer_applies_to_existing_config_and_shows_as_a_rule() {
        let (root, state_dir, cfg, data) = temp_dirs("apply");
        let targets = Targets::in_dir(&cfg, &data, &state_dir);
        let day1 = ts(2026, 12, 1, 9);
        let day2 = ts(2026, 12, 2, 9);
        let _ = load_or_init(&state_dir, day1);

        // Pre-seed voice settings with a speaker to verify other fields survive.
        std::fs::create_dir_all(targets.voice_settings.parent().unwrap()).unwrap();
        std::fs::write(&targets.voice_settings, r#"{"kind":"kitten","speaker":2}"#).unwrap();

        // 1. Name -> memory.md
        answer_to(&state_dir, &targets, "name", "Ada", day2).unwrap();
        let mem = std::fs::read_to_string(&targets.memory).unwrap();
        assert!(
            crate::about::facts(&mem).contains(&"My name is Ada".to_string()),
            "{mem}"
        );

        // Changing name replaces the old one cleanly via about.rs subject().
        answer_to(&state_dir, &targets, "name", "Grace", day2).unwrap();
        let mem = std::fs::read_to_string(&targets.memory).unwrap();
        let facts = crate::about::facts(&mem);
        assert!(!facts.contains(&"My name is Ada".to_string()), "{mem}");
        assert!(facts.contains(&"My name is Grace".to_string()), "{mem}");

        // 2. Length -> voice settings.json
        answer_to(&state_dir, &targets, "length", "short", day2).unwrap();
        let vs: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&targets.voice_settings).unwrap())
                .unwrap();
        assert_eq!(vs["length"], "brief");
        assert_eq!(vs["speaker"], 2);

        // 3. Quiet hours -> standing.json
        answer_to(&state_dir, &targets, "quiet", "22-7", day2).unwrap();
        let store = crate::standing::Store::load(&targets.standing);
        assert_eq!(store.quiet, Some([22, 7]));

        // 4. Never-touch folders/apps -> private-windows
        answer_to(
            &state_dir,
            &targets,
            "private",
            "~/Secrets, KeepassXC",
            day2,
        )
        .unwrap();
        let pw = std::fs::read_to_string(&targets.private_windows).unwrap();
        assert!(pw.contains("never ~/Secrets"), "{pw}");
        assert!(pw.contains("never KeepassXC"), "{pw}");

        // 5. Language -> memory.md
        answer_to(&state_dir, &targets, "language", "Spanish", day2).unwrap();
        let mem = std::fs::read_to_string(&targets.memory).unwrap();
        assert!(
            crate::about::facts(&mem).contains(&"My preferred language is Spanish".to_string()),
            "{mem}"
        );

        // Status shows all 5 rules plainly and reports all settled.
        let s = status(&state_dir, day2);
        assert!(s.contains("- Call you: Grace"), "{s}");
        assert!(s.contains("- Answer length: brief"), "{s}");
        assert!(s.contains("- Quiet hours: 22:00 to 7:00"), "{s}");
        assert!(s.contains("- Never touch: ~/Secrets, KeepassXC"), "{s}");
        assert!(s.contains("- Answer language: Spanish"), "{s}");
        assert!(s.contains("All 5 questions are settled"), "{s}");

        // Reject invalid inputs and secrets.
        assert!(answer_to(&state_dir, &targets, "length", "huge", day2).is_err());
        assert!(answer_to(&state_dir, &targets, "quiet", "25-7", day2).is_err());
        assert!(answer_to(
            &state_dir,
            &targets,
            "name",
            "sk-ant-api03-0123456789abcdefghijklmnopqrstuvwxyz",
            day2
        )
        .is_err());

        let refusals =
            crate::memory_refusals::list_newest_first_at(targets.refusals.as_ref().unwrap());
        assert_eq!(refusals.len(), 1);
        assert_eq!(
            refusals[0].kind,
            crate::memory_refusals::RefusalKind::Preference
        );
        assert_eq!(
            refusals[0].category,
            crate::memory_refusals::RefusalReason::Secret
        );
        assert_eq!(refusals[0].snippet, None);

        let _ = std::fs::remove_dir_all(root);
    }
}
