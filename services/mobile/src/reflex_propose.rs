//! FRIDAY offers a reflex from your own repeated asks (switch:
//! `reflex-proposals`, off until you turn it on; `docs/roadmap/proactive.md`,
//! step 5).
//!
//! What it looks at is one small record of what you asked FRIDAY to do
//! (`reflex-asks.jsonl` in the state folder): a `friday ask`, a `friday goal`,
//! a routine you ran by hand, a notice you acted on. It is written at the
//! moment of the ask, from the ask alone, and never from the screen, the
//! keyboard, the clipboard or another app. An ask that carried a selection,
//! the screen or a follow-up is not written, an ask made in private mode is not
//! written, and nothing is written while `friday panic` is on or from an agent,
//! a mission, a standing task or a reflex.
//!
//! Each ask is boiled down on the spot to a fixed intent and nothing else: the
//! words are lowercased, numbers, dates, names, addresses and links are dropped,
//! and what is left has to be made only of the words of ONE of five intents
//! (your PR queue, triaging your mail, today's calendar, what you missed, a
//! saved routine you named). Any other word, any other instruction, any second
//! topic and the ask maps to nothing and is not kept. What is stored is the
//! intent, the part of the day (morning, afternoon or evening) and, when one
//! came in the 15 minutes before, the kind of reflex event that preceded it.
//! The ask's own text is never stored, so it can never reach a rule.
//!
//! The rule of three: the same intent three times in 10 days (asks within half
//! an hour of each other count once) in the same part of the day, or right after
//! the same kind of event, makes ONE offer. A habit that involves a hard stop
//! (sending as you, spending, deleting or overwriting, installing or sudo) is
//! never recorded, so it is never offered. At most one offer a day. A pattern
//! you said not now to is quiet for a week; one you said never to stays quiet,
//! across restarts and updates, until you `forget` it yourself.
//!
//! The offer shows the exact rule in full (when, then, level, caps) before
//! anything is saved. With the morning digest on it is a line in the digest;
//! otherwise one card through the interruption budget (kind `reflex`) that waits
//! for quiet mode and calls to end. A yes writes exactly that rule, as yours
//! (created by you, marked as coming from a proposal), IN SHADOW for 7 days:
//! it never acts until the shadow card at the end gets another yes. The rule is
//! always built from the fixed intent and part or event, never from anything
//! you typed. Only you can answer: the card's action or `friday reflex
//! proposals yes|later|never` typed at a terminal; an agent, a mission, a
//! standing task or a pipe is refused.
//!
//! Nothing polls. An offer is looked for when an ask is written, when the
//! daemon is told to look again (a command ran) and when the digest is built;
//! if quiet mode, a call or the budget holds it, it is looked for again at the
//! next ask. The clock is always passed in.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use crate::reflex::{self, Op, Rule, State, Test, Then, When};

pub const FEATURE: &str = "reflex-proposals";
pub const LEDGER: &str = "reflex-asks.jsonl";
pub const STATE: &str = "reflex-proposals.json";
/// The same pattern this many times (see [`MERGE_SECS`]) inside [`WINDOW_SECS`]
/// makes an offer.
pub const NEEDED: usize = 3;
pub const WINDOW_SECS: i64 = 10 * 86_400;
/// Asks of one pattern this close together count once.
pub const MERGE_SECS: i64 = 30 * 60;
/// "After an event": the event came this long or less before the ask.
pub const AFTER_SECS: i64 = 15 * 60;
/// Not now, and an offer nobody answered, are quiet for a week.
pub const SNOOZE_SECS: i64 = 7 * 86_400;
pub const PENDING_SECS: i64 = 7 * 86_400;
const KEEP_SECS: i64 = 30 * 86_400;
const LEDGER_MAX: usize = 500;
/// A longer ask is not a habit, it is something pasted.
const ASK_MAX: usize = 120;
const COOLDOWN_SECS: i64 = 3600;
const DAILY_CAP: u32 = 1;

static ONE: Mutex<()> = Mutex::new(());

// ---- what the person asked, as a fixed intent -----------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Ask,
    Goal,
    Routine,
    Notice,
}

impl Source {
    fn word(self) -> &'static str {
        match self {
            Source::Ask => "ask",
            Source::Goal => "goal",
            Source::Routine => "routine",
            Source::Notice => "notice",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Intent {
    PrQueue,
    TriageMail,
    CalendarToday,
    WhatDidIMiss,
    /// A saved routine, by its slug (lowercase, words joined by `-`).
    Routine(String),
}

fn slug_ok(s: &str) -> bool {
    (1..=40).contains(&s.chars().count())
        && s.chars()
            .all(|c| c.is_alphanumeric() || c == '-' || c == '_')
        && !s.starts_with('-')
}

/// A routine's name as its slug: lowercase, words joined by `-`.
fn slug_of(name: &str) -> Option<String> {
    if !crate::routine::valid_name(name) {
        return None;
    }
    let s = name
        .trim()
        .to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join("-");
    slug_ok(&s).then_some(s)
}

impl Intent {
    pub fn key(&self) -> String {
        match self {
            Intent::PrQueue => "pr-queue".into(),
            Intent::TriageMail => "triage-mail".into(),
            Intent::CalendarToday => "calendar-today".into(),
            Intent::WhatDidIMiss => "what-did-i-miss".into(),
            Intent::Routine(s) => format!("routine:{s}"),
        }
    }

    fn from_key(k: &str) -> Option<Intent> {
        Some(match k {
            "pr-queue" => Intent::PrQueue,
            "triage-mail" => Intent::TriageMail,
            "calendar-today" => Intent::CalendarToday,
            "what-did-i-miss" => Intent::WhatDidIMiss,
            _ => {
                let s = k.strip_prefix("routine:")?;
                slug_ok(s).then(|| Intent::Routine(s.to_string()))?
            }
        })
    }

    /// The goal a rule for this intent runs: a fixed sentence (the routine's
    /// slug is the only variable part, and it is the routine's own name).
    pub fn goal(&self) -> String {
        match self {
            Intent::PrQueue => "Show my open pull requests and review requests.".into(),
            Intent::TriageMail => "Triage my new mail and tell me what needs me.".into(),
            Intent::CalendarToday => "Tell me what is on my calendar today.".into(),
            Intent::WhatDidIMiss => "Tell me what I missed while I was away.".into(),
            Intent::Routine(s) => format!("Run my saved routine {s}."),
        }
    }

    fn phrase(&self) -> String {
        match self {
            Intent::PrQueue => "your PR queue".into(),
            Intent::TriageMail => "your mail to be triaged".into(),
            Intent::CalendarToday => "today's calendar".into(),
            Intent::WhatDidIMiss => "what you missed".into(),
            Intent::Routine(s) => format!("the routine {s}"),
        }
    }
}

/// Words that never change what an ask is about.
const FILLER: &[&str] = &[
    "please",
    "friday",
    "hey",
    "hi",
    "ok",
    "okay",
    "can",
    "could",
    "would",
    "you",
    "me",
    "my",
    "mine",
    "the",
    "a",
    "an",
    "our",
    "for",
    "to",
    "of",
    "in",
    "on",
    "at",
    "up",
    "is",
    "are",
    "do",
    "i",
    "im",
    "s",
    "just",
    "again",
    "now",
    "today",
    "todays",
    "tomorrow",
    "yesterday",
    "tonight",
    "morning",
    "afternoon",
    "evening",
    "night",
    "daily",
    "every",
    "each",
    "thanks",
    "thank",
    "quickly",
    "from",
    "time",
    "times",
    "monday",
    "tuesday",
    "wednesday",
    "thursday",
    "friday",
    "saturday",
    "sunday",
    "january",
    "february",
    "march",
    "april",
    "may",
    "june",
    "july",
    "august",
    "september",
    "october",
    "november",
    "december",
    "am",
    "pm",
    "what",
    "whats",
    "any",
    "there",
    "have",
    "got",
    "show",
    "list",
    "check",
    "give",
    "get",
    "see",
    "tell",
    "open",
    "view",
    "display",
    "read",
];
const PR_WORDS: &[&str] = &[
    "pr", "prs", "pull", "request", "requests", "review", "reviews", "queue", "waiting", "pending",
    "assigned", "status", "new", "github", "gitlab",
];
const MAIL_WORDS: &[&str] = &[
    "mail",
    "mails",
    "email",
    "emails",
    "inbox",
    "triage",
    "sort",
    "new",
    "unread",
    "important",
    "summary",
    "summarise",
    "summarize",
    "go",
    "through",
];
const CALENDAR_WORDS: &[&str] = &[
    "calendar", "schedule", "agenda", "meetings", "meeting", "events", "day", "ahead", "coming",
    "upcoming", "next",
];
const MISSED_WORDS: &[&str] = &[
    "did",
    "miss",
    "missed",
    "catch",
    "happened",
    "anything",
    "new",
    "while",
    "was",
    "been",
    "away",
    "gone",
    "overnight",
    "everything",
    "has",
];

fn has(tokens: &[String], any: &[&str]) -> bool {
    tokens.iter().any(|t| any.contains(&t.as_str()))
}

fn only(tokens: &[String], vocab: &[&str]) -> bool {
    tokens
        .iter()
        .all(|t| FILLER.contains(&t.as_str()) || vocab.contains(&t.as_str()))
}

/// The words of an ask, for matching, each with whether it was a Capitalised
/// word after the first (a name, unless it is one of the words below). Anything
/// that is an address, a link or a path, and anything with a digit in it (a
/// number, a date, a time), is dropped; the rest is lowercased, apostrophes
/// go and anything else separates words.
fn words_of(text: &str) -> Vec<(String, bool)> {
    let mut out = Vec::new();
    for (i, raw) in text.split_whitespace().enumerate() {
        if raw.contains(['@', '/', '\\'])
            || raw.contains("://")
            || raw.chars().any(|c| c.is_ascii_digit())
        {
            continue;
        }
        let trimmed = raw.trim_matches(|c: char| !c.is_alphanumeric());
        let mut cs = trimmed.chars();
        let capital =
            i > 0 && cs.next().is_some_and(char::is_uppercase) && cs.any(char::is_lowercase);
        let plain: String = trimmed
            .chars()
            .filter(|c| !matches!(c, '\'' | '\u{2019}'))
            .collect();
        out.extend(
            plain
                .to_lowercase()
                .split(|c: char| !c.is_alphanumeric())
                .filter(|w| !w.is_empty())
                .map(|w| (w.to_string(), capital)),
        );
    }
    out
}

fn known_word(w: &str) -> bool {
    [FILLER, PR_WORDS, MAIL_WORDS, CALENDAR_WORDS, MISSED_WORDS]
        .iter()
        .any(|l| l.contains(&w))
}

/// All the words of an ask.
fn all_words(text: &str) -> Vec<String> {
    words_of(text).into_iter().map(|(w, _)| w).collect()
}

/// The words of an ask without its names: a Capitalised word after the first is
/// dropped unless it is a word FRIDAY knows ("Show my Calendar").
fn plain_words(text: &str) -> Vec<String> {
    words_of(text)
        .into_iter()
        .filter(|(w, capital)| !*capital || known_word(w))
        .map(|(w, _)| w)
        .collect()
}

/// The four hard stops in an ask's words: (why, stems a word may start with,
/// words that must match whole because they are short).
const STOPS: [(&str, &[&str], &[&str]); 4] = [
    (
        "it would send something as you",
        &[
            "send",
            "reply",
            "respond",
            "forward",
            "publish",
            "tweet",
            "broadcast",
        ],
        &["post", "posts", "share", "submit", "dm"],
    ),
    (
        "it may spend money",
        &[
            "buy", "purchas", "checkout", "subscrib", "donat", "spend", "charge", "renew",
        ],
        &["pay", "pays", "order", "book"],
    ),
    (
        "it can delete or overwrite something",
        &[
            "delet", "remov", "eras", "wipe", "trash", "overwrit", "replac", "purg", "discard",
            "format", "reset", "destroy", "truncat", "shred",
        ],
        &["drop", "clear", "empty", "rm"],
    ),
    (
        "it installs software or needs admin",
        &[
            "install",
            "uninstall",
            "upgrad",
            "updat",
            "sudo",
            "doas",
            "pkexec",
        ],
        &[
            "apt", "yay", "pip", "npm", "brew", "pacman", "cargo", "flatpak", "snap", "root",
            "admin", "chmod", "chown",
        ],
    ),
];

/// Which of the four hard stops an ask is about, if one: its words, and the mail
/// module's own test for sending. A hard-stop ask is never recorded.
pub fn hard_stop(text: &str) -> Option<&'static str> {
    if crate::mail_caps::mail_send_intent("terminal", text) {
        return Some("it would send mail as you");
    }
    let words = all_words(text);
    STOPS.iter().find_map(|(why, stems, exact)| {
        words
            .iter()
            .any(|w| exact.contains(&w.as_str()) || stems.iter().any(|s| w.starts_with(s)))
            .then_some(*why)
    })
}

/// The routine an ask runs, if it is "run (my|the) routine X" or "run (my|the) X
/// routine" and X is one of `routines`. The result is the saved routine's own
/// slug, never a word of the ask.
fn routine_of(text: &str, routines: &[String]) -> Option<Intent> {
    let mut t = all_words(text);
    let polite = ["please", "friday", "hey", "can", "could", "would", "you"];
    let start = t.iter().position(|w| !polite.contains(&w.as_str()))?;
    t.drain(..start);
    while t
        .last()
        .is_some_and(|w| ["please", "now", "again", "today"].contains(&w.as_str()))
    {
        t.pop();
    }
    if !t
        .first()
        .is_some_and(|w| ["run", "start", "do", "play", "launch", "rerun"].contains(&w.as_str()))
    {
        return None;
    }
    t.remove(0);
    while t
        .first()
        .is_some_and(|w| ["my", "the", "saved"].contains(&w.as_str()))
    {
        t.remove(0);
    }
    let name: Vec<&str> = if t.first().map(String::as_str) == Some("routine") {
        t[1..].iter().map(String::as_str).collect()
    } else if t.last().map(String::as_str) == Some("routine") {
        t[..t.len() - 1].iter().map(String::as_str).collect()
    } else {
        return None;
    };
    let want = name.join("-");
    routines
        .iter()
        .filter_map(|r| slug_of(r))
        .find(|s| {
            // The slug in word form: `-` and `_` both separate words.
            s.split(['-', '_']).collect::<Vec<_>>().join("-") == want
        })
        .map(Intent::Routine)
}

/// What an ask is about, if it is one thing FRIDAY can already do as a reflex;
/// `None` for everything else (the ask is then not kept).
pub fn normalise(text: &str, routines: &[String]) -> Option<Intent> {
    if text.chars().count() > ASK_MAX || text.contains('\n') || hard_stop(text).is_some() {
        return None;
    }
    if let Some(r) = routine_of(text, routines) {
        return Some(r);
    }
    let t = plain_words(text);
    let mut found = Vec::new();
    if (has(&t, &["pr", "prs"])
        || (has(&t, &["pull"]) && has(&t, &["request", "requests"]))
        || (has(&t, &["queue"]) && has(&t, &["review", "reviews"]))
        || (has(&t, &["review", "reviews"]) && has(&t, &["request", "requests"])))
        && only(&t, PR_WORDS)
    {
        found.push(Intent::PrQueue);
    }
    if has(&t, &["mail", "mails", "email", "emails", "inbox"]) && only(&t, MAIL_WORDS) {
        found.push(Intent::TriageMail);
    }
    if has(
        &t,
        &[
            "calendar", "schedule", "agenda", "meetings", "meeting", "events",
        ],
    ) && only(&t, CALENDAR_WORDS)
    {
        found.push(Intent::CalendarToday);
    }
    if has(&t, &["miss", "missed", "catch", "happened", "overnight"]) && only(&t, MISSED_WORDS) {
        found.push(Intent::WhatDidIMiss);
    }
    match found.as_slice() {
        [one] => Some(one.clone()),
        _ => None,
    }
}

// ---- the patterns ----------------------------------------------------------------

/// What a habit hangs on: a part of the day, or the kind of event before it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Trigger {
    Part(String),
    /// `source.kind` of a reflex event.
    After(String),
}

impl Trigger {
    fn key(&self) -> String {
        match self {
            Trigger::Part(p) => p.clone(),
            Trigger::After(e) => format!("after:{e}"),
        }
    }
}

const PARTS: [&str; 3] = ["morning", "afternoon", "evening"];

fn after_ok(e: &str) -> bool {
    e.split_once('.')
        .is_some_and(|(s, k)| s != "clock" && reflex::known_kind(s, k))
}

pub fn pattern_of(intent: &Intent, trigger: &Trigger) -> String {
    format!("{}@{}", intent.key(), trigger.key())
}

pub fn parse_pattern(p: &str) -> Option<(Intent, Trigger)> {
    let (i, t) = p.rsplit_once('@')?;
    let intent = Intent::from_key(i)?;
    let trigger = if PARTS.contains(&t) {
        Trigger::Part(t.to_string())
    } else {
        let e = t.strip_prefix("after:")?;
        after_ok(e).then(|| Trigger::After(e.to_string()))?
    };
    Some((intent, trigger))
}

/// The part of the day a time is in: 05:00 to 11:59, 12:00 to 17:59, the rest.
pub fn part_of(ts: i64) -> &'static str {
    use chrono::{Local, TimeZone, Timelike};
    match Local.timestamp_opt(ts, 0).single().map(|d| d.hour()) {
        Some(5..=11) => "morning",
        Some(12..=17) => "afternoon",
        _ => "evening",
    }
}

/// The rule for a pattern. It is made only from the fixed intent and trigger:
/// no word of any ask is in it.
pub fn rule_for(pattern: &str, id: &str) -> Option<Rule> {
    let (intent, trigger) = parse_pattern(pattern)?;
    let when = match &trigger {
        Trigger::Part(p) => When {
            source: "clock".into(),
            kind: "day-part".into(),
            tests: vec![Test {
                field: "part".into(),
                op: Op::Equals,
                value: p.clone(),
            }],
        },
        Trigger::After(e) => {
            let (source, kind) = e.split_once('.')?;
            When {
                source: source.into(),
                kind: kind.into(),
                tests: vec![],
            }
        }
    };
    let mut r = Rule::new(
        id,
        when,
        Then::Goal {
            text: intent.goal(),
        },
        COOLDOWN_SECS,
        DAILY_CAP,
    );
    r.state = State::Shadow;
    r.origin = reflex::ORIGIN_HABIT.into();
    r.validate().ok()?;
    Some(r)
}

/// A rule id for a pattern: `habit-`, the intent and a short hash of the pattern.
fn id_for(pattern: &str) -> String {
    let (intent, _) =
        parse_pattern(pattern).unwrap_or((Intent::PrQueue, Trigger::Part("morning".into())));
    let name: String = intent
        .key()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .take(16)
        .collect();
    let hash = crate::reflex_run::short_hash(pattern);
    format!("habit-{}-{}", name.trim_end_matches('-'), &hash[..6])
}

// ---- the record of asks ----------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Entry {
    ts: i64,
    src: String,
    intent: String,
    part: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    after: Option<String>,
}

fn read_entries(state_dir: &Path) -> Vec<Entry> {
    std::fs::read_to_string(state_dir.join(LEDGER))
        .unwrap_or_default()
        .lines()
        .filter_map(|l| serde_json::from_str::<Entry>(l).ok())
        .filter(|e| {
            Intent::from_key(&e.intent).is_some()
                && PARTS.contains(&e.part.as_str())
                && e.after.as_deref().is_none_or(after_ok)
        })
        .collect()
}

/// The newest reflex event of the 15 minutes before `now`, as `source.kind`.
fn event_before(state_dir: &Path, now: i64) -> Option<String> {
    std::fs::read_to_string(state_dir.join(reflex::EVENTS_LOG))
        .unwrap_or_default()
        .lines()
        .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
        .filter_map(|v| {
            let ts = v["ts"].as_i64()?;
            let e = format!("{}.{}", v["source"].as_str()?, v["kind"].as_str()?);
            ((now - AFTER_SECS..=now).contains(&ts) && after_ok(&e)).then_some((ts, e))
        })
        .max_by_key(|(ts, _)| *ts)
        .map(|(_, e)| e)
}

fn append_entry(state_dir: &Path, e: &Entry, now: i64) {
    let _ = std::fs::create_dir_all(state_dir);
    let mut opts = std::fs::OpenOptions::new();
    opts.create(true).append(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut opts, 0o600);
    if let Ok(mut f) = opts.open(state_dir.join(LEDGER)) {
        let _ = std::io::Write::write_all(
            &mut f,
            format!("{}\n", serde_json::to_string(e).unwrap_or_default()).as_bytes(),
        );
    }
    // Old lines go once in a while: the file is rewritten only when it is long.
    let text = std::fs::read_to_string(state_dir.join(LEDGER)).unwrap_or_default();
    if text.lines().count() > LEDGER_MAX {
        let mut kept: Vec<String> = read_entries(state_dir)
            .into_iter()
            .filter(|x| now - x.ts < KEEP_SECS)
            .filter_map(|x| serde_json::to_string(&x).ok())
            .collect();
        let excess = kept.len().saturating_sub(LEDGER_MAX);
        kept.drain(..excess);
        let _ = reflex::write_atomic(&state_dir.join(LEDGER), (kept.join("\n") + "\n").as_bytes());
    }
}

// ---- what is remembered between runs ---------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Pending {
    pattern: String,
    id: String,
    count: usize,
    offered_at: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct Store {
    /// The day (local date) an offer was last made.
    #[serde(default)]
    offered_day: String,
    /// Not now: quiet until this time.
    #[serde(default)]
    snooze: BTreeMap<String, i64>,
    /// Never, until the person forgets the pattern.
    #[serde(default)]
    never: Vec<String>,
    /// Asks up to this time no longer count for the pattern.
    #[serde(default)]
    forgot: BTreeMap<String, i64>,
    #[serde(default)]
    pending: Option<Pending>,
}

fn load_store(state_dir: &Path) -> Store {
    std::fs::read(state_dir.join(STATE))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

fn save_store(state_dir: &Path, s: &Store) {
    let _ = reflex::write_atomic(
        &state_dir.join(STATE),
        &serde_json::to_vec_pretty(s).unwrap_or_default(),
    );
}

fn day_of(now: i64) -> String {
    crate::digest::day_of(now)
}

// ---- the environment -------------------------------------------------------------

fn real_routines() -> Vec<String> {
    crate::routine::list(&crate::routine::dir())
        .into_iter()
        .map(|r| r.name)
        .collect()
}

pub struct Env<'a> {
    pub state_dir: &'a Path,
    pub config_dir: &'a Path,
    pub now: i64,
    /// The `reflex-proposals` switch.
    pub on: bool,
    /// The `reflexes` switch: an offer waits for it.
    pub reflexes: bool,
    /// The `morning-digest` switch: the offer is a line in the digest.
    pub digest: bool,
    pub private: bool,
    /// `friday reflex goals on`.
    pub goals_on: bool,
    /// The saved routines' names.
    pub routines: &'a dyn Fn() -> Vec<String>,
}

impl<'a> Env<'a> {
    /// The real switches and the real routines.
    pub fn real(state_dir: &'a Path, config_dir: &'a Path, now: i64) -> Env<'a> {
        use crate::features::opt_in_on;
        Env {
            state_dir,
            config_dir,
            now,
            on: opt_in_on(FEATURE),
            reflexes: opt_in_on(reflex::FEATURE),
            digest: opt_in_on(crate::digest::FEATURE),
            private: crate::reflex_run::private_now(state_dir, config_dir),
            goals_on: config_dir.join(reflex::GOALS_FLAG).is_file(),
            routines: &real_routines,
        }
    }

    /// The same for the digest's own environment.
    pub fn for_digest(d: &'a crate::digest::Env<'_>) -> Env<'a> {
        Env {
            state_dir: d.state_dir,
            config_dir: d.config_dir,
            now: d.now,
            on: d.proposals,
            reflexes: d.reflexes,
            digest: true,
            private: d.private,
            goals_on: d.config_dir.join(reflex::GOALS_FLAG).is_file(),
            routines: &real_routines,
        }
    }

    /// Why nothing is recorded or offered, if so.
    fn blocked(&self) -> Option<&'static str> {
        if !self.on {
            Some("off")
        } else if self.private {
            Some("private")
        } else if reflex::stopped(self.state_dir) {
            Some("stopped")
        } else {
            None
        }
    }
}

// ---- writing an ask --------------------------------------------------------------

/// Whether this process may write to the record: not an agent, a mission, a
/// standing task or a reflex run. (No terminal is needed: a hotkey's ask has none.)
pub fn from_person_env(var: impl Fn(&str) -> Option<String>) -> bool {
    let set = |k: &str| var(k).is_some_and(|v| !v.is_empty() && v != "0");
    !set("FRIDAY_AGENT")
        && !set("FRIDAY_AGENT_RUN")
        && !set("FRIDAY_MISSION")
        && !set("FRIDAY_REFLEX")
        && var("FRIDAY_STANDING").as_deref() != Some("1")
}

fn store_entry(env: &Env, src: Source, intent: &Intent) -> bool {
    if env.blocked().is_some() {
        return false;
    }
    let goal = intent.goal();
    if hard_stop(&goal).is_some() || hard_stop(&intent.key().replace([':', '-'], " ")).is_some() {
        return false;
    }
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    append_entry(
        env.state_dir,
        &Entry {
            ts: env.now,
            src: src.word().into(),
            intent: intent.key(),
            part: part_of(env.now).into(),
            after: event_before(env.state_dir, env.now),
        },
        env.now,
    );
    true
}

/// Writes one ask to the record, if it is a habit-shaped one and nothing blocks
/// it. Returns whether it was kept.
pub fn note(env: &Env, src: Source, text: &str) -> bool {
    if env.blocked().is_some() {
        return false;
    }
    let routines = (env.routines)();
    match normalise(text, &routines) {
        Some(i) => store_entry(env, src, &i),
        None => false,
    }
}

/// A routine run by hand, by its name.
pub fn note_routine(env: &Env, name: &str) -> bool {
    match slug_of(name) {
        Some(s) => store_entry(env, Source::Routine, &Intent::Routine(s)),
        None => false,
    }
}

/// What the commands that write an ask do afterwards: with the digest on the
/// offer, if one is due, goes into the digest; otherwise the daemon is told to
/// look (its card needs a long-lived process).
pub fn after_note(env: &Env) {
    if env.digest {
        tick(env, &NoCard);
    } else {
        crate::reflex_run::nudge(env.state_dir);
    }
}

/// `friday-ctl reflex-note ask|goal|routine`, for the real environment: written
/// only by a person's own process, then `after_note`.
pub fn note_real(src: Source, text: &str) {
    if !from_person_env(|k| std::env::var(k).ok()) {
        return;
    }
    let config = crate::features::config_dir();
    let state = friday_intelligence::default_state_dir();
    let env = Env::real(&state, &config, chrono::Local::now().timestamp());
    let kept = match src {
        Source::Routine => note_routine(&env, text),
        _ => note(&env, src, text),
    };
    if kept {
        after_note(&env);
    }
}

// ---- counting and choosing -------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Count {
    pub pattern: String,
    pub n: usize,
    pub last: i64,
}

fn counts(entries: &[Entry], st: &Store, now: i64) -> Vec<Count> {
    let mut by: BTreeMap<String, Vec<i64>> = BTreeMap::new();
    for e in entries {
        if e.ts > now || now - e.ts > WINDOW_SECS {
            continue;
        }
        let mut keys = vec![format!("{}@{}", e.intent, e.part)];
        if let Some(a) = &e.after {
            keys.push(format!("{}@after:{a}", e.intent));
        }
        for k in keys {
            if st.forgot.get(&k).is_some_and(|f| e.ts <= *f) {
                continue;
            }
            by.entry(k).or_default().push(e.ts);
        }
    }
    by.into_iter()
        .map(|(pattern, mut ts)| {
            ts.sort_unstable();
            let mut n = 0;
            let mut last_counted: Option<i64> = None;
            for t in &ts {
                if last_counted.is_none_or(|l| *t - l >= MERGE_SECS) {
                    n += 1;
                    last_counted = Some(*t);
                }
            }
            Count {
                pattern,
                n,
                last: ts.last().copied().unwrap_or(0),
            }
        })
        .collect()
}

/// An offer made of a pattern: what the card or the digest line says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offer {
    pub pattern: String,
    pub id: String,
    pub count: usize,
    pub rule: Rule,
}

fn when_words(t: &Trigger) -> String {
    match t {
        Trigger::Part(p) => format!("most {p}s"),
        Trigger::After(e) => format!("right after a {} event", e.replace('.', " ")),
    }
}

/// The offer in words, with the exact rule. `via_card` picks how it is answered.
pub fn offer_text(o: &Offer, goals_on: bool, via_card: bool) -> String {
    let (intent, trigger) =
        parse_pattern(&o.pattern).unwrap_or((Intent::PrQueue, Trigger::Part("morning".into())));
    let at = match &trigger {
        Trigger::Part(p) => crate::reflex_sources::CLOCK_PARTS
            .iter()
            .find(|(n, _)| n == p)
            .map(|(_, h)| format!(" (at about {h:02}:00)"))
            .unwrap_or_default(),
        Trigger::After(_) => String::new(),
    };
    let goals = if goals_on {
        ""
    } else {
        " Goal reactions are off now (friday reflex goals on), so until you turn them on it only watches."
    };
    let how = if via_card {
        " Yes, not now, or never?".to_string()
    } else {
        format!(
            " To answer, at a terminal: friday reflex proposals yes {p} | later {p} | never {p}",
            p = o.pattern
        )
    };
    format!(
        "You asked for {} {} ({} times in 10 days). FRIDAY could do this for you. The rule, exactly: {}{at}. Level: it watches for {} days first and never acts until you say yes again, then it does this on its own and tells you. Caps: at most {} a day, {} apart.{goals}{how}",
        intent.phrase(),
        when_words(&trigger),
        o.count,
        o.rule.why_line(),
        crate::reflex_trust::SHADOW_DAYS,
        o.rule.daily_cap,
        reflex::age_text(o.rule.cooldown_secs),
    )
}

/// The best pattern to offer now, or none. Reads only; changes nothing.
fn best(env: &Env, st: &Store) -> Option<Offer> {
    let entries = read_entries(env.state_dir);
    let rules = reflex::load_rules(env.config_dir).rules;
    let mut cs: Vec<Count> = counts(&entries, st, env.now)
        .into_iter()
        .filter(|c| c.n >= NEEDED)
        .filter(|c| !st.never.contains(&c.pattern))
        .filter(|c| st.snooze.get(&c.pattern).is_none_or(|u| *u <= env.now))
        .collect();
    // The more specific habit (after an event) first, then the more often, then
    // the more recent.
    cs.sort_by(|a, b| {
        a.pattern
            .contains("@after:")
            .cmp(&b.pattern.contains("@after:"))
            .reverse()
            .then(b.n.cmp(&a.n))
            .then(b.last.cmp(&a.last))
            .then(a.pattern.cmp(&b.pattern))
    });
    cs.into_iter().find_map(|c| {
        let (intent, _) = parse_pattern(&c.pattern)?;
        if hard_stop(&intent.goal()).is_some() {
            return None;
        }
        let id = id_for(&c.pattern);
        let rule = rule_for(&c.pattern, &id)?;
        // A rule for exactly this is there already (whatever its state).
        if rules
            .iter()
            .any(|r| r.id == id || (r.when == rule.when && r.then == rule.then))
        {
            return None;
        }
        Some(Offer {
            pattern: c.pattern,
            id,
            count: c.n,
            rule,
        })
    })
}

// ---- making the offer ------------------------------------------------------------

/// What offering does to the world. The daemon's version shows the card; a test
/// records the calls.
pub trait Effects {
    fn card(&self, offer: &Offer, text: &str);
}

/// For the digest: the offer is a line there, so there is no card.
pub struct NoCard;
impl Effects for NoCard {
    fn card(&self, _: &Offer, _: &str) {}
}

fn ledger_note(env: &Env, id: &str, what: &str) {
    reflex::ledger_note(env.state_dir, env.now, id, what);
}

/// Makes the offer that is due, if one is: at most one a day, none while one is
/// waiting for an answer, none in private mode or while stopped, and a card only
/// when quiet mode, a call and the budget allow it. With the digest on it is
/// kept for the digest instead of a card. Returns the offer made.
pub fn tick(env: &Env, fx: &dyn Effects) -> Option<Offer> {
    if env.blocked().is_some() || !env.reflexes {
        return None;
    }
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let mut st = load_store(env.state_dir);
    if let Some(p) = st.pending.clone() {
        if env.now - p.offered_at < PENDING_SECS {
            return None;
        }
        // Nobody answered for a week: that is a not now.
        st.snooze.insert(p.pattern, env.now + SNOOZE_SECS);
        st.pending = None;
        save_store(env.state_dir, &st);
    }
    let today = day_of(env.now);
    if st.offered_day == today {
        return None;
    }
    let offer = best(env, &st)?;
    let text = offer_text(&offer, env.goals_on, true);
    if !env.digest
        && (crate::presence::hold_reason(env.state_dir, env.now).is_some()
            || crate::interrupt_budget::is_muted_in(env.state_dir, reflex::BUDGET_KIND)
            || !crate::interrupt_budget::allow(env.state_dir, reflex::BUDGET_KIND, env.now))
    {
        return None;
    }
    st.offered_day = today;
    st.pending = Some(Pending {
        pattern: offer.pattern.clone(),
        id: offer.id.clone(),
        count: offer.count,
        offered_at: env.now,
    });
    save_store(env.state_dir, &st);
    ledger_note(
        env,
        &offer.id,
        &format!(
            "offered a reflex from your repeated asks ({}) and saved nothing",
            offer.pattern
        ),
    );
    if !env.digest {
        fx.card(&offer, &text);
    }
    Some(offer)
}

/// The offer that is waiting for an answer, as the digest shows it.
pub fn pending_offer(state_dir: &Path, now: i64) -> Option<Offer> {
    let p = load_store(state_dir).pending?;
    if now - p.offered_at >= PENDING_SECS {
        return None;
    }
    let rule = rule_for(&p.pattern, &p.id)?;
    Some(Offer {
        pattern: p.pattern,
        id: p.id,
        count: p.count,
        rule,
    })
}

// ---- the answer ------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    Yes,
    NotNow,
    Never,
}

/// The person's answer to the offer for `pattern`. Yes writes exactly the rule
/// the offer showed (made again from the pattern, so it can only be that one),
/// as yours, in shadow for 7 days; not now is quiet for a week; never is
/// permanent. Only a waiting offer for this very pattern can be answered.
pub fn answer(
    state_dir: &Path,
    config_dir: &Path,
    pattern: &str,
    a: Answer,
    now: i64,
) -> Result<String, String> {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let mut st = load_store(state_dir);
    let p = st
        .pending
        .clone()
        .filter(|p| p.pattern == pattern && now - p.offered_at < PENDING_SECS)
        .ok_or_else(|| {
            format!("No offer is waiting for {pattern} (friday reflex proposals list).")
        })?;
    let out = match a {
        Answer::Yes => {
            let mut rule = rule_for(&p.pattern, &p.id)
                .ok_or_else(|| "That offer is not one FRIDAY can make any more.".to_string())?;
            rule.created_at = now;
            rule.shadow_until = now + crate::reflex_trust::SHADOW_DAYS * 86_400;
            reflex::add_rule(config_dir, rule)?;
            crate::reflex_trust::start_shadow_log(state_dir, &p.id, now);
            reflex::ledger_note(
                state_dir,
                now,
                &p.id,
                &format!(
                    "made the rule you said yes to, from your repeated asks ({}): it watches in shadow for {} days and acts on nothing until you say yes again",
                    p.pattern,
                    crate::reflex_trust::SHADOW_DAYS
                ),
            );
            // The count starts again: removing the rule later is not a reason to
            // offer it back the next day.
            st.forgot.insert(p.pattern.clone(), now);
            format!(
                "Rule {} is made, in shadow for {} days: it never acts and never shows a card until then (friday reflex shadow-report {}). Then one card asks whether to turn it on.",
                p.id,
                crate::reflex_trust::SHADOW_DAYS,
                p.id
            )
        }
        Answer::NotNow => {
            st.snooze.insert(p.pattern.clone(), now + SNOOZE_SECS);
            format!("Not now: {} stays quiet for a week.", p.pattern)
        }
        Answer::Never => {
            if !st.never.contains(&p.pattern) {
                st.never.push(p.pattern.clone());
            }
            format!(
                "Never: {} will not be offered again (friday reflex proposals forget {} undoes it).",
                p.pattern, p.pattern
            )
        }
    };
    st.pending = None;
    save_store(state_dir, &st);
    Ok(out)
}

// ---- the daemon's side -----------------------------------------------------------

static NUDGE: tokio::sync::Notify = tokio::sync::Notify::const_new();

/// Tells the daemon to look for an offer (a command ran).
pub fn wake() {
    NUDGE.notify_one();
    crate::reflex_sources::CLOCK_WAKE.notify_one();
}

struct RealFx;

/// Shows the card with yes, not now and never (Linux) and applies the answer.
#[cfg(all(target_os = "linux", not(test)))]
impl Effects for RealFx {
    fn card(&self, offer: &Offer, text: &str) {
        let Ok(handle) = tokio::runtime::Handle::try_current() else {
            return;
        };
        let (pattern, body) = (offer.pattern.clone(), text.to_string());
        handle.spawn(async move {
            let out = tokio::process::Command::new("notify-send")
                .args([
                    "--app-name=FRIDAY",
                    "--wait",
                    "--expire-time=60000",
                    "--action=yes=Yes",
                    "--action=later=Not now",
                    "--action=never=Never for this",
                    "--",
                    "FRIDAY",
                ])
                .arg(&body)
                .stdin(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .kill_on_drop(true)
                .output()
                .await;
            let Some(o) = out.ok().filter(|o| o.status.success()) else {
                return;
            };
            let a = match String::from_utf8_lossy(&o.stdout).trim() {
                "yes" => Answer::Yes,
                "later" => Answer::NotNow,
                "never" => Answer::Never,
                _ => return,
            };
            let state = friday_intelligence::default_state_dir();
            let config = crate::features::config_dir();
            let _ = answer(
                &state,
                &config,
                &pattern,
                a,
                chrono::Local::now().timestamp(),
            );
            crate::reflex_sources::CLOCK_WAKE.notify_one();
        });
    }
}

#[cfg(not(all(target_os = "linux", not(test))))]
impl Effects for RealFx {
    fn card(&self, _: &Offer, _: &str) {}
}

fn tick_now(state_dir: &Path) {
    let config = crate::features::config_dir();
    let env = Env::real(state_dir, &config, chrono::Local::now().timestamp());
    tick(&env, &RealFx);
}

/// Started by the daemon: looks once, then only when told to (`wake`, which the
/// reflex socket's `wake` word calls). No timer.
pub fn start(state_dir: PathBuf) {
    tokio::spawn(async move {
        loop {
            let sd = state_dir.clone();
            let _ = tokio::task::spawn_blocking(move || tick_now(&sd)).await;
            NUDGE.notified().await;
        }
    });
}

// ---- the CLI ---------------------------------------------------------------------

pub const USAGE: &str = "Usage: friday reflex proposals [list | on | off | forget <pattern> | yes <pattern> | later <pattern> | never <pattern>]";

const NEEDS_PERSON: &str = "That needs you at a terminal: reflex proposals can only be turned on, answered or forgotten by you typing it yourself (not an agent, a mission, a standing task or a pipe). Nothing was changed.";

fn switch_on(env: &Env) -> Result<String, String> {
    std::fs::create_dir_all(env.config_dir).map_err(|e| e.to_string())?;
    std::fs::write(env.config_dir.join(FEATURE), "").map_err(|e| e.to_string())?;
    let off = env.config_dir.join("features-off");
    if let Ok(text) = std::fs::read_to_string(&off) {
        let kept: Vec<&str> = text.lines().filter(|l| l.trim() != FEATURE).collect();
        let _ = std::fs::write(
            &off,
            kept.join("\n") + if kept.is_empty() { "" } else { "\n" },
        );
    }
    Ok(format!(
        "Reflex proposals are on: from now FRIDAY counts what you ask it (an ask, a goal, a routine you run) as a pattern, and after the same thing three times in 10 days offers once to make it a reflex, never without your yes. {}",
        if env.reflexes {
            "Reflexes are on."
        } else {
            "It offers only while reflexes are on too (friday reflex on)."
        }
    ))
}

fn list(env: &Env) -> String {
    let mut out = Vec::new();
    out.push(if env.on {
        if env.reflexes {
            "Reflex proposals are on.".to_string()
        } else {
            "Reflex proposals are on, but offers wait until reflexes are on too (friday reflex on)."
                .to_string()
        }
    } else {
        "Reflex proposals are off (friday reflex proposals on). Nothing is counted.".to_string()
    });
    let st = load_store(env.state_dir);
    let mut cs = counts(&read_entries(env.state_dir), &st, env.now);
    cs.sort_by(|a, b| b.n.cmp(&a.n).then(a.pattern.cmp(&b.pattern)));
    if cs.is_empty() {
        out.push("Nothing is being counted yet.".into());
    } else {
        out.push(format!(
            "Being counted ({NEEDED} times in 10 days makes an offer):"
        ));
        for c in &cs {
            let state = if st.never.contains(&c.pattern) {
                ", never".to_string()
            } else if let Some(u) = st.snooze.get(&c.pattern).filter(|u| **u > env.now) {
                format!(
                    ", not now for {} more",
                    crate::reflex_trust::left_text(*u - env.now)
                )
            } else {
                String::new()
            };
            out.push(format!("  {}  {} of {NEEDED}{state}", c.pattern, c.n));
        }
    }
    let never: Vec<&String> = st
        .never
        .iter()
        .filter(|p| !cs.iter().any(|c| &c.pattern == *p))
        .collect();
    if !never.is_empty() {
        out.push(format!(
            "Never offered: {}.",
            never
                .iter()
                .map(|p| p.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    if let Some(o) = pending_offer(env.state_dir, env.now) {
        out.push(format!(
            "Waiting for your answer:\n  {}",
            offer_text(&o, env.goals_on, false)
        ));
    }
    out.join("\n")
}

/// Runs one `friday reflex proposals ...` command (`args` is what follows
/// `proposals`). `person` says what needs you may go through.
pub fn cli(env: &Env, args: &[String], person: bool) -> Result<String, String> {
    let a: Vec<&str> = args.iter().map(String::as_str).collect();
    let need = |ok: bool| {
        if ok {
            Ok(())
        } else {
            Err(NEEDS_PERSON.to_string())
        }
    };
    let known = |p: &str| {
        parse_pattern(p).map(|_| ()).ok_or_else(|| {
            format!("{p} is not a pattern (friday reflex proposals list shows them).")
        })
    };
    match a.as_slice() {
        [] | ["list"] => Ok(list(env)),
        ["on"] => {
            need(person)?;
            let out = switch_on(env)?;
            crate::reflex_run::nudge(env.state_dir);
            Ok(out)
        }
        ["off"] => {
            let _ = std::fs::remove_file(env.config_dir.join(FEATURE));
            Ok("Reflex proposals are off. Nothing is counted; what was counted stays until you forget it.".into())
        }
        ["forget", p] => {
            need(person)?;
            known(p)?;
            let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
            let mut st = load_store(env.state_dir);
            st.forgot.insert(p.to_string(), env.now);
            st.snooze.remove(*p);
            st.never.retain(|x| x != p);
            if st.pending.as_ref().is_some_and(|x| x.pattern == *p) {
                st.pending = None;
            }
            save_store(env.state_dir, &st);
            Ok(format!(
                "Forgot {p}: its count starts again, and any not now or never for it is gone."
            ))
        }
        [word @ ("yes" | "later" | "never"), p] => {
            need(person)?;
            known(p)?;
            let ans = match *word {
                "yes" => Answer::Yes,
                "later" => Answer::NotNow,
                _ => Answer::Never,
            };
            let out = answer(env.state_dir, env.config_dir, p, ans, env.now)?;
            crate::reflex_run::nudge(env.state_dir);
            Ok(out)
        }
        _ => Err(USAGE.to_string()),
    }
}

#[cfg(test)]
mod tests;
