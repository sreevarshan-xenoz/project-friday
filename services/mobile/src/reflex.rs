//! Reflexes (switch: `reflexes`, off until you turn it on): events in,
//! reactions out, no model in the middle (`docs/roadmap/proactive.md`, step 1).
//!
//! An [`Event`] is a small typed record from a source FRIDAY already has (a
//! mail the triage called needs-you or bill, a calendar event about to
//! start). Its fields are typed and checked at construction: a sender address,
//! a date, a number. The one-line summary is masked and at most 100 characters.
//! Raw text from a mail body, an issue or a page cannot be in one, and an
//! unknown kind or field is refused, so an event cannot say anything to the
//! engine beyond "this happened".
//!
//! A [`Rule`] is written by the person (`friday reflex add`, at a terminal) in
//! `reflexes.json` in the config folder: when a source and kind match and the
//! field tests pass (equals, glob, at-least, within-minutes), do one reaction:
//! tell, prepare (a registered local hook by name) or run a goal. Matching is
//! plain code; no model decides whether a rule fires. A new rule is a
//! suggestion first: the first match shows one card (yes, not now, never) and
//! does nothing; yes makes it automatic from the next event.
//!
//! Everything that stops FRIDAY's other proactive work stops reflexes too:
//! private mode (silent), quiet mode and a call (delayed), the shared
//! interruption budget (kind `reflex`), `friday panic` (off until
//! `friday reflex on`), a cooldown and a daily cap per rule and 20 runs a day
//! in all. The four hard stops are untouched: a goal reaction runs as an
//! unattended standing task would, with the event treated as quoted text, so
//! reads and reversible steps run and everything else is refused and logged.
//!
//! Each reaction writes a line in the action log naming the rule, the source
//! and the trigger (`friday reflex why <id>` prints the same words). A decision
//! is written to a small write-ahead file before it is acted on and marked done
//! after, so a crash between the two neither fires twice nor loses the reaction
//! silently: on the next start a prepare is finished, anything else is dropped
//! with a ledger note.

use std::collections::BTreeMap;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

pub const FEATURE: &str = "reflexes";
pub const GOALS_FLAG: &str = "reflex-goals";
pub const BUDGET_KIND: &str = "reflex";
pub const RULES_FILE: &str = "reflexes.json";
pub const VERSION: u32 = 1;
/// The `origin` of a rule made from a habit proposal.
pub const ORIGIN_HABIT: &str = "habit proposal";
/// The `origin` of a rule the person added from the starter kit (`reflex_kit.rs`).
pub const ORIGIN_KIT: &str = "starter kit";

/// One reaction a rule makes counts here, all rules together, in a rolling day.
pub const GLOBAL_DAILY_CAP: usize = 20;
/// "Not now" and an unanswered card are quiet for a week.
pub const SNOOZE_SECS: i64 = 7 * 86_400;
/// Two dismissals of one rule pause it for this long.
pub const PAUSE_SECS: i64 = 30 * 86_400;
/// The same (source, kind, key) inside this window is one reaction.
pub const DEDUPE_SECS: i64 = 7 * 86_400;
const SEEN_MAX: usize = 2000;
const PENDING_MAX: usize = 20;
const RUNS_MAX: usize = 50;
const EVENTS_KEEP: usize = 200;
const SUMMARY_MAX: usize = 100;
const KEY_MAX: usize = 128;
const MAX_FIELDS: usize = 8;
const MAX_TESTS: usize = 4;
const MAX_GOAL: usize = 200;

/// Hooks a `prepare` reaction may name. Only a person's rule names one. They
/// run on this computer, with no model and no network: `test-note` writes a
/// small note so the engine can be tested end to end, the rest are the starter
/// kit's (`reflex_kit.rs`).
pub const HOOKS: [&str; 11] = [
    "test-note",
    "space-hogs",
    "backup-freshness",
    "canary-freeze",
    "guard-explainer",
    "downloads-tidy",
    "waiting-on",
    "meeting-prep",
    "open-loops",
    "bill-dates",
    "ci-red-triage",
];

/// What a hook did: what it made (a file, for undo), a short sentence for the
/// notice, how to undo it in words, whether the notice stands without the
/// word "Prepared:" before it, and whether there is no notice at all (the
/// reaction is counted and written down, and what it found is only in the
/// morning digest). The default (nothing made, nothing to say) is a hook that
/// found nothing to do.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct HookOut {
    pub made: Option<String>,
    pub line: Option<String>,
    pub undo: Option<String>,
    pub plain: bool,
    pub quiet: bool,
}

/// One engine at a time in this process; a separate lock for the rules file.
static ENGINE: Mutex<()> = Mutex::new(());
static RULES: Mutex<()> = Mutex::new(());

// ---- events -----------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Shape {
    Address,
    Date,
    Number,
    Currency,
    /// `owner/repo` (any depth of group), no `..`.
    Slug,
    /// A short plain word: a folder id, an extension, a size bucket.
    Token,
    /// Free text from outside (a file name, a check, a unit or program name):
    /// one masked line of at most 120 characters. Tests may match it; it is
    /// never put into a goal.
    Name,
}

const MAIL_FIELDS: &[(&str, Shape)] = &[
    ("sender", Shape::Address),
    ("due", Shape::Date),
    ("amount", Shape::Number),
    ("currency", Shape::Currency),
];
const CALENDAR_FIELDS: &[(&str, Shape)] = &[("minutes", Shape::Number)];
const REVIEW_FIELDS: &[(&str, Shape)] = &[("repo", Shape::Slug), ("number", Shape::Number)];
const CI_FIELDS: &[(&str, Shape)] = &[
    ("repo", Shape::Slug),
    ("number", Shape::Number),
    ("check", Shape::Name),
];
const FILE_FIELDS: &[(&str, Shape)] = &[
    ("folder", Shape::Token),
    ("ext", Shape::Token),
    ("size", Shape::Token),
    ("name", Shape::Name),
];
const UNIT_FIELDS: &[(&str, Shape)] = &[("unit", Shape::Name), ("scope", Shape::Token)];
const CRASH_FIELDS: &[(&str, Shape)] = &[("process", Shape::Name), ("signal", Shape::Token)];
const PRESSURE_FIELDS: &[(&str, Shape)] = &[("pressure", Shape::Token), ("level", Shape::Number)];
const DISK_FIELDS: &[(&str, Shape)] = &[("free", Shape::Token), ("used", Shape::Number)];
/// `part` is `morning`, `afternoon` or `evening`.
const CLOCK_FIELDS: &[(&str, Shape)] = &[("part", Shape::Token)];
/// `change` is `changed`, `renamed` or `deleted`.
const CANARY_FIELDS: &[(&str, Shape)] = &[
    ("folder", Shape::Token),
    ("name", Shape::Name),
    ("change", Shape::Token),
];
/// A `friday guard` check that started failing: the guard's id, the exit code, the command.
const GUARD_FIELDS: &[(&str, Shape)] = &[
    ("guard", Shape::Token),
    ("code", Shape::Number),
    ("command", Shape::Name),
];

/// The sources and kinds that exist, with the typed fields each may carry.
type FieldSet = &'static [(&'static str, Shape)];

const KINDS: &[(&str, &str, FieldSet)] = &[
    ("mail", "needs-you", MAIL_FIELDS),
    ("mail", "bill", MAIL_FIELDS),
    ("calendar", "starts-soon", CALENDAR_FIELDS),
    ("forge", "review-requested", REVIEW_FIELDS),
    ("forge", "ci-failed", CI_FIELDS),
    ("files", "new-file", FILE_FIELDS),
    ("files", "canary-changed", CANARY_FIELDS),
    ("guard", "failed", GUARD_FIELDS),
    ("system", "unit-failed", UNIT_FIELDS),
    ("system", "crashed", CRASH_FIELDS),
    ("system", "pressure", PRESSURE_FIELDS),
    ("system", "disk-low", DISK_FIELDS),
    ("clock", "day-part", CLOCK_FIELDS),
];

fn fields_of(source: &str, kind: &str) -> Option<&'static [(&'static str, Shape)]> {
    KINDS
        .iter()
        .find(|(s, k, _)| *s == source && *k == kind)
        .map(|(_, _, f)| *f)
}

/// Whether an event of this source and kind exists.
pub fn known_kind(source: &str, kind: &str) -> bool {
    fields_of(source, kind).is_some()
}

/// A typed field value: a number or a short checked text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Value {
    Num(i64),
    Text(String),
}

impl Value {
    fn show(&self) -> String {
        match self {
            Value::Num(n) => n.to_string(),
            Value::Text(t) => t.clone(),
        }
    }
}

/// Characters that never belong in an event or a rule: controls, and the
/// invisible format characters that hide text.
fn bad_char(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{2064}' | '\u{FEFF}')
}

/// One line for an event's summary: masked, one line, at most 100 characters.
/// Sources use this before [`Event::new`], which refuses anything else.
pub fn summary_of(raw: &str) -> String {
    let (masked, _) = friday_goal_execution::mask_secrets(raw);
    let one: String = masked
        .chars()
        .filter(|c| !matches!(c, '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{2064}' | '\u{FEFF}'))
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    one.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(SUMMARY_MAX)
        .collect()
}

/// One line of free text from outside for a [`Shape::Name`] field: control and
/// hidden characters gone, at most `max` characters, then masked. Sources use
/// this before [`Event::new`], which refuses a name that is not already so.
pub fn name_of(raw: &str, max: usize) -> String {
    let one: String = raw
        .chars()
        .filter(|c| !matches!(c, '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{2064}' | '\u{FEFF}'))
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let capped: String = one
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(max)
        .collect();
    friday_goal_execution::mask_secrets(&capped).0
}

pub(crate) fn valid_slug(s: &str) -> bool {
    s.len() <= 120
        && s.contains('/')
        && !s.starts_with('/')
        && !s.ends_with('/')
        && !s.contains("..")
        && !s.contains("//")
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || "._/-".contains(c))
}

fn valid_token(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 32
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || "._+-".contains(c))
}

fn valid_name(s: &str) -> bool {
    !s.is_empty()
        && s.chars().count() <= 120
        && !s.chars().any(bad_char)
        && friday_goal_execution::mask_secrets(s).0 == s
}

fn valid_address(s: &str) -> bool {
    let Some((local, domain)) = s.split_once('@') else {
        return false;
    };
    s.len() <= 120
        && !local.is_empty()
        && local
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "._%+-".contains(c))
        && domain.contains('.')
        && !domain.starts_with('.')
        && !domain.ends_with('.')
        && domain
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || ".-".contains(c))
}

fn check_value(name: &str, shape: Shape, v: &Value) -> Result<Value, String> {
    let bad = || format!("field {name} is not a valid {shape:?}");
    match (shape, v) {
        (Shape::Number, Value::Num(n)) if (0..=1_000_000_000_000).contains(n) => Ok(v.clone()),
        (Shape::Address, Value::Text(t)) if valid_address(t) => {
            Ok(Value::Text(t.to_ascii_lowercase()))
        }
        (Shape::Date, Value::Text(t))
            if t.len() == 10 && chrono::NaiveDate::parse_from_str(t, "%Y-%m-%d").is_ok() =>
        {
            Ok(v.clone())
        }
        (Shape::Currency, Value::Text(t))
            if t.len() == 3 && t.chars().all(|c| c.is_ascii_uppercase()) =>
        {
            Ok(v.clone())
        }
        (Shape::Slug, Value::Text(t)) if valid_slug(t) => Ok(v.clone()),
        (Shape::Token, Value::Text(t)) if valid_token(t) => Ok(Value::Text(t.to_ascii_lowercase())),
        (Shape::Name, Value::Text(t)) if valid_name(t) => Ok(v.clone()),
        _ => Err(bad()),
    }
}

/// A validated event. The only ways to make one are [`Event::new`] and
/// [`Event::from_json`] (which calls it), so no unchecked text exists.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "RawEvent")]
pub struct Event {
    source: String,
    kind: String,
    key: String,
    summary: String,
    ts: i64,
    /// When the source saw the fact (not when the engine got the event): what
    /// "how old is this" is measured from. Never after `ts`.
    observed_at: i64,
    fields: BTreeMap<String, Value>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawEvent {
    source: String,
    kind: String,
    key: String,
    summary: String,
    ts: i64,
    /// Missing in what an older FRIDAY wrote: then it is `ts`.
    #[serde(default)]
    observed_at: Option<i64>,
    #[serde(default)]
    fields: BTreeMap<String, Value>,
}

impl TryFrom<RawEvent> for Event {
    type Error = String;
    fn try_from(r: RawEvent) -> Result<Self, String> {
        let ev = Event::new(&r.source, &r.kind, &r.key, &r.summary, r.ts, r.fields)?;
        match r.observed_at {
            Some(at) => ev.observed(at),
            None => Ok(ev),
        }
    }
}

impl Event {
    /// Checks everything: the source and kind exist, the key is a short plain
    /// token, the summary is one masked line of at most 100 characters, and
    /// every field is a known one for that kind with a value of its type.
    pub fn new(
        source: &str,
        kind: &str,
        key: &str,
        summary: &str,
        ts: i64,
        fields: BTreeMap<String, Value>,
    ) -> Result<Event, String> {
        let allowed =
            fields_of(source, kind).ok_or_else(|| format!("no such event: {source} {kind}"))?;
        if key.is_empty()
            || key.len() > KEY_MAX
            || !key
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "._:@+=#/-".contains(c))
            || key.contains("..")
            || key.starts_with('/')
        {
            return Err("the key is not a short plain token".into());
        }
        let (masked, _) = friday_goal_execution::mask_secrets(summary);
        if masked.chars().any(bad_char) {
            return Err("the summary has a control or hidden character".into());
        }
        if masked.chars().count() > SUMMARY_MAX {
            return Err(format!("the summary is over {SUMMARY_MAX} characters"));
        }
        if !(1..=4_102_444_800).contains(&ts) {
            return Err("the time is not a real time".into());
        }
        if fields.len() > MAX_FIELDS {
            return Err("too many fields".into());
        }
        let mut checked = BTreeMap::new();
        for (name, v) in &fields {
            let shape = allowed
                .iter()
                .find(|(n, _)| n == name)
                .map(|(_, s)| *s)
                .ok_or_else(|| format!("{source} {kind} has no field {name}"))?;
            checked.insert(name.clone(), check_value(name, shape, v)?);
        }
        Ok(Event {
            source: source.into(),
            kind: kind.into(),
            key: key.into(),
            summary: masked,
            ts,
            observed_at: ts,
            fields: checked,
        })
    }

    /// Says when the source saw the fact, if that is not `ts` (a mail sorted
    /// earlier, a crash the journal dated). Not after `ts`, and a real time.
    pub fn observed(mut self, at: i64) -> Result<Event, String> {
        if !(1..=self.ts).contains(&at) {
            return Err("the observed time is not a real time before the event".into());
        }
        self.observed_at = at;
        Ok(self)
    }

    /// Reads one event from JSON (a socket line, a spool line, a fixture).
    pub fn from_json(text: &str) -> Result<Event, String> {
        serde_json::from_str(text).map_err(|e| e.to_string())
    }

    pub fn source(&self) -> &str {
        &self.source
    }
    pub fn kind(&self) -> &str {
        &self.kind
    }
    pub fn key(&self) -> &str {
        &self.key
    }
    pub fn summary(&self) -> &str {
        &self.summary
    }
    pub fn ts(&self) -> i64 {
        self.ts
    }
    pub fn observed_at(&self) -> i64 {
        self.observed_at
    }
    pub fn field(&self, name: &str) -> Option<&Value> {
        self.fields.get(name)
    }
    fn dedupe_key(&self) -> String {
        format!("{}|{}|{}", self.source, self.kind, self.key)
    }
}

// ---- rules ------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Op {
    Equals,
    Glob,
    AtLeast,
    WithinMinutes,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Test {
    pub field: String,
    pub op: Op,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct When {
    pub source: String,
    pub kind: String,
    #[serde(default)]
    pub tests: Vec<Test>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case", deny_unknown_fields)]
pub enum Then {
    Tell,
    Prepare { hook: String },
    Goal { text: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Level {
    Suggest,
    Auto,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum State {
    Suggested,
    On,
    Never,
    Off,
    /// Watching only: it never acts and never shows a card; each time it would
    /// have reacted it writes a line in its shadow log (`reflex_trust.rs`).
    /// Only the person's yes (or `friday reflex enable`) moves it out.
    Shadow,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Counters {
    #[serde(default)]
    pub fired: u32,
    #[serde(default)]
    pub accepted: u32,
    #[serde(default)]
    pub dismissed: u32,
    #[serde(default)]
    pub undone: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    pub id: String,
    pub when: When,
    pub then: Then,
    pub level: Level,
    #[serde(default)]
    pub cooldown_secs: i64,
    pub daily_cap: u32,
    /// Always `person`: a rule that says anything else is refused.
    pub created_by: String,
    pub state: State,
    /// Not before this time (a snooze, a pause after two dismissals or an undo).
    #[serde(default)]
    pub paused_until: i64,
    #[serde(default)]
    pub counters: Counters,
    #[serde(default)]
    pub last_fired: i64,
    /// Dismissals since the last yes; two pause the rule.
    #[serde(default)]
    pub strikes: u32,
    /// Why it is paused, in a few words (shown by `friday reflex list`).
    #[serde(default)]
    pub note: String,
    /// In `shadow`: the time the period ends (then one card asks).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub shadow_until: i64,
    /// An event older than this is not acted on; 0 means the source's default
    /// ([`default_max_age`]).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub max_age_secs: i64,
    /// When the rule was added; 0 in a rule written by hand or by an older
    /// FRIDAY (the landfill review starts its clock the first time it sees one).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub created_at: i64,
    /// Empty for a rule typed by hand; `habit proposal` for one made by your
    /// yes to an offer from your own repeated asks (`reflex_propose.rs`).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub origin: String,
}

fn is_zero(n: &i64) -> bool {
    *n == 0
}

/// How old an event of this source may be before a rule leaves it alone: a
/// calendar "starts soon" goes stale fast, a mail that needs you does not.
pub fn default_max_age(source: &str) -> i64 {
    match source {
        "calendar" => 15 * 60,
        "mail" => 24 * 3600,
        "forge" => 2 * 3600,
        _ => 10 * 60, // files, system
    }
}

/// The age as people say it: "45s", "5m", "3h", "2d".
pub fn age_text(secs: i64) -> String {
    match secs.max(0) {
        s if s < 60 => format!("{s}s"),
        s if s < 3600 => format!("{}m", s / 60),
        s if s < 86_400 => format!("{}h", s / 3600),
        s => format!("{}d", s / 86_400),
    }
}

fn plain(s: &str, max: usize) -> bool {
    !s.is_empty() && s.chars().count() <= max && !s.chars().any(bad_char)
}

impl Rule {
    /// A new rule as the person writes it: a suggestion until the first yes.
    pub fn new(id: &str, when: When, then: Then, cooldown_secs: i64, daily_cap: u32) -> Rule {
        Rule {
            id: id.into(),
            when,
            then,
            level: Level::Suggest,
            cooldown_secs,
            daily_cap,
            created_by: "person".into(),
            state: State::Suggested,
            paused_until: 0,
            counters: Counters::default(),
            last_fired: 0,
            strikes: 0,
            note: String::new(),
            shadow_until: 0,
            max_age_secs: 0,
            created_at: 0,
            origin: String::new(),
        }
    }

    pub fn validate(&self) -> Result<(), String> {
        let id_ok = !self.id.is_empty()
            && self.id.len() <= 32
            && self
                .id
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
        if !id_ok {
            return Err(format!(
                "rule id {:?}: use 1 to 32 of a-z, 0-9 and -",
                self.id
            ));
        }
        if !self.origin.is_empty() && self.origin != ORIGIN_HABIT && self.origin != ORIGIN_KIT {
            return Err(format!("rule {}: unknown origin", self.id));
        }
        if self.created_by != "person" {
            return Err(format!(
                "rule {}: only a rule you made yourself counts (created_by must be person)",
                self.id
            ));
        }
        let allowed = fields_of(&self.when.source, &self.when.kind).ok_or_else(|| {
            format!(
                "rule {}: no event {} {}",
                self.id, self.when.source, self.when.kind
            )
        })?;
        if self.when.tests.len() > MAX_TESTS {
            return Err(format!("rule {}: at most {MAX_TESTS} tests", self.id));
        }
        for t in &self.when.tests {
            let shape = allowed
                .iter()
                .find(|(n, _)| *n == t.field)
                .map(|(_, s)| *s)
                .ok_or_else(|| {
                    format!(
                        "rule {}: {} {} has no field {}",
                        self.id, self.when.source, self.when.kind, t.field
                    )
                })?;
            if !plain(&t.value, 80) {
                return Err(format!("rule {}: a test value is not plain text", self.id));
            }
            let numeric = shape == Shape::Number;
            match t.op {
                Op::AtLeast | Op::WithinMinutes
                    if !numeric || t.value.parse::<i64>().map_or(true, |n| n < 0) =>
                {
                    return Err(format!(
                        "rule {}: at-least and within-minutes need a number field and a number",
                        self.id
                    ))
                }
                Op::Glob if numeric => {
                    return Err(format!("rule {}: glob is for text fields", self.id))
                }
                Op::Equals if numeric && t.value.parse::<i64>().is_err() => {
                    return Err(format!("rule {}: {} is a number field", self.id, t.field))
                }
                _ => {}
            }
        }
        match &self.then {
            Then::Tell => {}
            Then::Prepare { hook } => {
                if !HOOKS.contains(&hook.as_str()) {
                    return Err(format!(
                        "rule {}: no hook named {hook} (hooks: {})",
                        self.id,
                        HOOKS.join(", ")
                    ));
                }
            }
            Then::Goal { text } => {
                if !plain(text, MAX_GOAL) {
                    return Err(format!(
                        "rule {}: a goal is one plain line of at most {MAX_GOAL} characters",
                        self.id
                    ));
                }
            }
        }
        if !(0..=7 * 86_400).contains(&self.cooldown_secs) || !(1..=50).contains(&self.daily_cap) {
            return Err(format!(
                "rule {}: cooldown up to 7 days, daily cap 1 to 50",
                self.id
            ));
        }
        if self.max_age_secs != 0 && !(60..=30 * 86_400).contains(&self.max_age_secs) {
            return Err(format!(
                "rule {}: the maximum age is 1 minute to 30 days",
                self.id
            ));
        }
        Ok(())
    }

    /// The oldest an event may be for this rule to act on it.
    pub fn max_age(&self, ev: &Event) -> i64 {
        if self.max_age_secs > 0 {
            self.max_age_secs
        } else {
            default_max_age(&ev.source)
        }
    }

    /// Whether the event is this rule's trigger. Plain code, no model.
    pub fn matches(&self, ev: &Event) -> bool {
        ev.source == self.when.source
            && ev.kind == self.when.kind
            && self.when.tests.iter().all(|t| t.passes(ev))
    }

    fn tests_text(&self) -> String {
        if self.when.tests.is_empty() {
            return String::new();
        }
        let parts: Vec<String> = self
            .when
            .tests
            .iter()
            .map(|t| match t.op {
                Op::Equals => format!("{} is {}", t.field, t.value),
                Op::Glob => format!("{} matches {}", t.field, t.value),
                Op::AtLeast => format!("{} is at least {}", t.field, t.value),
                Op::WithinMinutes => format!("{} is within {} minutes", t.field, t.value),
            })
            .collect();
        format!(" and {}", parts.join(" and "))
    }

    /// What triggers the rule, in words: "mail needs-you and sender matches *@example.com".
    pub fn when_line(&self) -> String {
        format!(
            "{} {}{}",
            self.when.source,
            self.when.kind,
            self.tests_text()
        )
    }

    /// What the rule does, in words: "tell you".
    pub fn does(&self) -> String {
        match &self.then {
            Then::Tell => "tell you".into(),
            Then::Prepare { hook } => format!("prepare it ({hook}, on this computer)"),
            Then::Goal { text } => format!("work on this: {text}"),
        }
    }

    /// Why the rule exists and what it does, in one line (cards, the ledger
    /// and `friday reflex why`).
    pub fn why_line(&self) -> String {
        format!(
            "because {}: when {} {}{}, FRIDAY will {}",
            self.id,
            self.when.source,
            self.when.kind,
            self.tests_text(),
            self.does()
        )
    }
}

impl Test {
    fn passes(&self, ev: &Event) -> bool {
        let Some(v) = ev.field(&self.field) else {
            return false;
        };
        let num = self.value.parse::<i64>().ok();
        match (self.op, v) {
            (Op::Equals, Value::Text(t)) => t.eq_ignore_ascii_case(&self.value),
            (Op::Equals, Value::Num(n)) => num == Some(*n),
            (Op::Glob, Value::Text(t)) => glob(&self.value, t),
            (Op::AtLeast, Value::Num(n)) => num.is_some_and(|m| *n >= m),
            (Op::WithinMinutes, Value::Num(n)) => num.is_some_and(|m| *n >= 0 && *n <= m),
            _ => false,
        }
    }
}

/// `*` (any run) and `?` (one character), case-insensitive.
fn glob(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.to_lowercase().chars().collect();
    let t: Vec<char> = text.to_lowercase().chars().collect();
    let (mut pi, mut ti, mut star, mut mark) = (0, 0, None, 0);
    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = Some(pi);
            mark = ti;
            pi += 1;
        } else if let Some(s) = star {
            pi = s + 1;
            mark += 1;
            ti = mark;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

// ---- the rules file ---------------------------------------------------------

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct RulesFile {
    version: u32,
    rules: Vec<Rule>,
}

/// The rules, or none and the reason (`problem`) when the file is bad or newer.
#[derive(Debug, Default, Clone)]
pub struct Loaded {
    pub rules: Vec<Rule>,
    pub problem: Option<String>,
}

pub fn rules_path(config_dir: &Path) -> PathBuf {
    config_dir.join(RULES_FILE)
}

pub fn load_rules(config_dir: &Path) -> Loaded {
    let text = match std::fs::read_to_string(rules_path(config_dir)) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Loaded::default(),
        Err(e) => {
            return Loaded {
                rules: vec![],
                problem: Some(format!("{RULES_FILE} can't be read: {e}")),
            }
        }
    };
    let no = |why: String| Loaded {
        rules: vec![],
        problem: Some(why),
    };
    let v: serde_json::Value = match serde_json::from_str(&text) {
        Ok(v) => v,
        Err(e) => {
            return no(format!(
                "{RULES_FILE} is not valid JSON ({e}): no rules run"
            ))
        }
    };
    match v["version"].as_u64() {
        Some(n) if n == u64::from(VERSION) => {}
        Some(n) => {
            return no(format!(
                "{RULES_FILE} is version {n}, newer than this FRIDAY reads (version {VERSION}): no rules run until you update"
            ))
        }
        None => return no(format!("{RULES_FILE} has no version: no rules run")),
    }
    let file: RulesFile = match serde_json::from_value(v) {
        Ok(f) => f,
        Err(e) => return no(format!("{RULES_FILE} has a bad rule ({e}): no rules run")),
    };
    let mut seen = std::collections::BTreeSet::new();
    for r in &file.rules {
        if let Err(e) = r.validate() {
            return no(format!("{e}: no rules run until {RULES_FILE} is fixed"));
        }
        if !seen.insert(r.id.clone()) {
            return no(format!("two rules are called {}: no rules run", r.id));
        }
    }
    Loaded {
        rules: file.rules,
        problem: None,
    }
}

pub(crate) fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("tmp");
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut opts, 0o600);
    let ok = opts
        .open(&tmp)
        .and_then(|mut f| std::io::Write::write_all(&mut f, bytes))
        .and_then(|_| std::fs::rename(&tmp, path));
    if ok.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    ok
}

fn save_rules(config_dir: &Path, rules: &[Rule]) -> Result<(), String> {
    let file = RulesFile {
        version: VERSION,
        rules: rules.to_vec(),
    };
    let text = serde_json::to_string_pretty(&file).map_err(|e| e.to_string())?;
    write_atomic(&rules_path(config_dir), text.as_bytes())
        .map_err(|e| format!("couldn't save {RULES_FILE}: {e}"))
}

/// Changes the rules in one read-change-write. A bad file is never rewritten.
pub fn update_rules<R>(
    config_dir: &Path,
    f: impl FnOnce(&mut Vec<Rule>) -> Result<R, String>,
) -> Result<R, String> {
    let _one = RULES.lock().unwrap_or_else(|e| e.into_inner());
    let loaded = load_rules(config_dir);
    if let Some(p) = loaded.problem {
        return Err(p);
    }
    let mut rules = loaded.rules;
    let out = f(&mut rules)?;
    save_rules(config_dir, &rules)?;
    Ok(out)
}

/// Adds a rule (the person's, already checked at a terminal by the caller).
pub fn add_rule(config_dir: &Path, rule: Rule) -> Result<(), String> {
    rule.validate()?;
    update_rules(config_dir, |rules| {
        if rules.iter().any(|r| r.id == rule.id) {
            return Err(format!("There is already a rule called {}.", rule.id));
        }
        if rules.len() >= 50 {
            return Err("There are 50 rules already; remove one first.".into());
        }
        rules.push(rule);
        Ok(())
    })
}

// ---- state (seen keys, caps, recent runs, delayed events) -------------------

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Run {
    at: i64,
    rule: String,
    /// What the reaction made (a path), for undo detection.
    made: String,
    #[serde(default)]
    undone: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct Store {
    #[serde(default)]
    seen: BTreeMap<String, i64>,
    #[serde(default)]
    fires: BTreeMap<String, Vec<i64>>,
    #[serde(default)]
    global: Vec<i64>,
    #[serde(default)]
    runs: Vec<Run>,
    #[serde(default)]
    pending: Vec<Event>,
}

const STORE: &str = "reflex-state.json";

fn with_store<R>(state_dir: &Path, f: impl FnOnce(&mut Store) -> R) -> R {
    let path = state_dir.join(STORE);
    let mut store: Store = std::fs::read(&path)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    let out = f(&mut store);
    let _ = write_atomic(&path, &serde_json::to_vec(&store).unwrap_or_default());
    out
}

fn read_store(state_dir: &Path) -> Store {
    std::fs::read(state_dir.join(STORE))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

// ---- gates ------------------------------------------------------------------

/// `friday panic` (its flag file, or the marker it leaves) stops every reflex
/// until `friday reflex on`.
pub fn stopped(state_dir: &Path) -> bool {
    state_dir.join("panic").exists() || state_dir.join("reflexes-stopped").exists()
}

// ---- the engine -------------------------------------------------------------

/// What the engine does to the world. The daemon's version shows notices and
/// runs goals; a test records the calls.
pub trait Effects {
    /// The suggestion card (yes, not now, never).
    fn card(&self, rule: &Rule, text: &str);
    /// A notice: the reaction `tell`, or the end of a `prepare`.
    fn tell(&self, rule: &Rule, text: &str);
    /// A goal run as an unattended standing task.
    fn goal(&self, rule: &Rule, goal: &str);
    /// The review of rules that have not earned their place (remove, keep,
    /// never ask about these). Nothing to do for a recorder that ignores it.
    fn landfill(&self, _ids: &[String], _text: &str) {}
}

pub struct Env<'a> {
    pub state_dir: &'a Path,
    pub config_dir: &'a Path,
    pub now: i64,
    /// The `reflexes` switch.
    pub on: bool,
    /// `friday reflex goals on`.
    pub goals_on: bool,
    pub private: bool,
}

/// What happened to one event: why it was not looked at, or one word per
/// matching rule (`card`, `told`, `prepared`, `goal`, `cooldown`, ...).
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Handled {
    pub gate: Option<&'static str>,
    pub rules: Vec<(String, String)>,
}

fn gated(why: &'static str) -> Handled {
    Handled {
        gate: Some(why),
        rules: vec![],
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Act {
    Card,
    Tell,
    Prepare,
    Goal,
}

impl Act {
    fn word(self) -> &'static str {
        match self {
            Act::Card => "card",
            Act::Tell => "tell",
            Act::Prepare => "prepare",
            Act::Goal => "goal",
        }
    }
}

/// An event that must not wait: a canary file changed (`reflex_kit.rs`). It is
/// not held back by quiet mode or a call and does not use the interruption
/// budget. Private mode, `friday panic`, the rule's own state, caps and the
/// duplicate check still apply.
fn critical(ev: &Event) -> bool {
    ev.source == "files" && ev.kind == "canary-changed"
}

/// Handles one event: the delayed ones first when the quiet is over, then this one.
pub fn handle(env: &Env, ev: &Event, fx: &dyn Effects) -> Handled {
    let _one = ENGINE.lock().unwrap_or_else(|e| e.into_inner());
    if env.on && !env.private && !stopped(env.state_dir) {
        sweep_undos(env, fx);
        if crate::presence::hold_reason(env.state_dir, env.now).is_none() {
            let held = with_store(env.state_dir, |s| std::mem::take(&mut s.pending));
            for h in held {
                handle_one(env, &h, fx);
            }
        }
    }
    handle_one(env, ev, fx)
}

/// Lets the delayed events go when the quiet has ended (the calendar timer
/// calls this too, so a held card does not wait for the next event).
pub fn flush(env: &Env, fx: &dyn Effects) {
    let _one = ENGINE.lock().unwrap_or_else(|e| e.into_inner());
    if !env.on
        || env.private
        || stopped(env.state_dir)
        || crate::presence::hold_reason(env.state_dir, env.now).is_some()
    {
        return;
    }
    sweep_undos(env, fx);
    let held = with_store(env.state_dir, |s| std::mem::take(&mut s.pending));
    for h in held {
        handle_one(env, &h, fx);
    }
}

fn handle_one(env: &Env, ev: &Event, fx: &dyn Effects) -> Handled {
    if !env.on {
        return gated("off");
    }
    if stopped(env.state_dir) {
        // Private mode keeps even the event's own words out of the log, panic or not.
        if !env.private {
            log_event(env, ev, &[], "stopped");
        }
        return gated("stopped");
    }
    let loaded = load_rules(env.config_dir);
    if env.private {
        // Silent: what is kept is that some rule's kind of event came and
        // private mode stopped it, with nothing of the event itself.
        let hits: Vec<Decision> = loaded
            .rules
            .iter()
            .filter(|r| r.matches(ev) && !matches!(r.state, State::Off | State::Never))
            .map(|r| (r.id.clone(), "private", String::new()))
            .collect();
        log_decisions(env, None, &hits);
        return gated("private");
    }
    let matching: Vec<&Rule> = loaded
        .rules
        .iter()
        .filter(|r| r.matches(ev) && !matches!(r.state, State::Off | State::Never))
        .collect();
    let all = |why: &'static str| -> Vec<Decision> {
        matching
            .iter()
            .map(|r| (r.id.clone(), why, String::new()))
            .collect()
    };
    if !matching.is_empty()
        && !critical(ev)
        && crate::presence::hold_reason(env.state_dir, env.now).is_some()
    {
        with_store(env.state_dir, |s| {
            if !s.pending.iter().any(|p| p.dedupe_key() == ev.dedupe_key()) {
                s.pending.push(ev.clone());
                let excess = s.pending.len().saturating_sub(PENDING_MAX);
                s.pending.drain(..excess);
            }
        });
        log_decisions(env, Some(ev), &all("quiet-delayed"));
        return gated("held");
    }
    let dupe = read_store(env.state_dir)
        .seen
        .get(&ev.dedupe_key())
        .is_some_and(|t| env.now - t < DEDUPE_SECS);
    if dupe {
        log_decisions(env, Some(ev), &all("deduped"));
        return gated("duplicate");
    }
    let age = (env.now - ev.observed_at).max(0);
    // Plan: what each matching rule would do, with the caps and the budget.
    let store = read_store(env.state_dir);
    let mut planned_global = store
        .global
        .iter()
        .filter(|t| env.now - **t < 86_400)
        .count();
    let mut results: Vec<(String, String)> = Vec::new();
    let mut details: BTreeMap<String, String> = BTreeMap::new();
    let mut plan: Vec<(Rule, Act)> = Vec::new();
    for r in matching {
        let skip = |why: &str| (r.id.clone(), why.to_string());
        // A hook that has nothing to do for this event is silent: no card, no
        // budget, no cap used and nothing in a shadow log.
        if let Then::Prepare { hook } = &r.then {
            if !crate::reflex_kit::wants(env, hook, ev) {
                results.push(skip("nothing"));
                continue;
            }
        }
        if r.state == State::Shadow {
            // Watching only: never a card, never a reaction, no budget used.
            if age > r.max_age(ev) {
                results.push(skip("stale"));
                continue;
            }
            match crate::reflex_trust::shadow_record(env, r, ev, age) {
                Ok(would) => {
                    details.insert(r.id.clone(), would);
                    results.push(skip("shadow"));
                }
                Err(why) => results.push(skip(why)),
            }
            continue;
        }
        if r.paused_until > env.now {
            results.push(skip("paused"));
            continue;
        }
        if age > r.max_age(ev) {
            results.push(skip("stale"));
            continue;
        }
        let act = if r.level == Level::Suggest {
            Act::Card
        } else {
            match r.then {
                Then::Tell => Act::Tell,
                Then::Prepare { .. } => Act::Prepare,
                Then::Goal { .. } => Act::Goal,
            }
        };
        if act != Act::Card {
            let today = store
                .fires
                .get(&r.id)
                .map_or(0, |f| f.iter().filter(|t| env.now - **t < 86_400).count());
            let why = if act == Act::Goal && !env.goals_on {
                Some("goals-off")
            } else if r.last_fired > 0 && env.now - r.last_fired < r.cooldown_secs {
                Some("cooldown")
            } else if today >= r.daily_cap as usize {
                Some("daily-cap")
            } else if planned_global >= GLOBAL_DAILY_CAP {
                Some("global-cap")
            } else {
                None
            };
            if let Some(why) = why {
                results.push(skip(why));
                continue;
            }
        }
        // A reaction that only adds to the morning digest shows nothing, so it
        // costs no interruption.
        let digest_only = act != Act::Card
            && matches!(&r.then, Then::Prepare { hook } if crate::reflex_kit::digest_only(hook));
        let attention = match ev.source.as_str() {
            "mail" => crate::attention::Kind::Mail,
            "calendar" => crate::attention::Kind::Calendar,
            _ => crate::attention::Kind::Reflex,
        };
        if !digest_only
            && !crate::interrupt_budget::allow_for(
                env.state_dir,
                BUDGET_KIND,
                Some(attention),
                critical(ev),
                env.now,
            )
        {
            results.push(skip("budget"));
            continue;
        }
        if act != Act::Card {
            planned_global += 1;
        }
        plan.push((r.clone(), act));
    }
    // Decide: the write-ahead lines, then the key is marked seen.
    let ids: Vec<u64> = plan.iter().map(|_| rand::random::<u64>()).collect();
    for ((r, act), id) in plan.iter().zip(&ids) {
        wal_decided(env.state_dir, *id, env.now, &r.id, act.word(), ev);
    }
    with_store(env.state_dir, |s| {
        s.seen.insert(ev.dedupe_key(), env.now);
        s.seen.retain(|_, t| env.now - *t < DEDUPE_SECS);
        while s.seen.len() > SEEN_MAX {
            let oldest = s
                .seen
                .iter()
                .min_by_key(|(_, t)| **t)
                .map(|(k, _)| k.clone());
            match oldest {
                Some(k) => s.seen.remove(&k),
                None => break,
            };
        }
    });
    // Act.
    for ((r, act), id) in plan.iter().zip(&ids) {
        let word = act_on(env, r, *act, ev, fx);
        wal_done(env.state_dir, *id);
        results.push((r.id.clone(), word));
    }
    let stale_only = !results.is_empty() && results.iter().all(|(_, w)| w == "stale");
    let gate = if stale_only {
        format!("dropped: stale, {} old", age_text(age))
    } else {
        "ok".to_string()
    };
    log_event(env, ev, &results, &gate);
    let ds: Vec<Decision> = results
        .iter()
        .map(|(id, word)| {
            let (reason, detail) = reason_of(word);
            let detail = match (reason, details.get(id)) {
                ("stale", _) => format!("{} old", age_text(age)),
                (_, Some(d)) => d.clone(),
                _ => detail,
            };
            (id.clone(), reason, detail)
        })
        .collect();
    log_decisions(env, Some(ev), &ds);
    Handled {
        gate: stale_only.then_some("stale"),
        rules: results,
    }
}

fn act_on(env: &Env, r: &Rule, act: Act, ev: &Event, fx: &dyn Effects) -> String {
    let now = env.now;
    match act {
        Act::Card => {
            let _ = update_rules(env.config_dir, |rules| {
                if let Some(x) = rules.iter_mut().find(|x| x.id == r.id) {
                    // Quiet for a week even if nobody answers.
                    x.paused_until = now + SNOOZE_SECS;
                }
                Ok(())
            });
            let mut text = card_text(r, age_of(env, ev));
            if let Then::Prepare { hook } = &r.then {
                if let Some(more) = crate::reflex_kit::preview(env, hook, ev) {
                    text = format!("{more} {text}");
                }
            }
            fx.card(r, &text);
            ledger(
                env,
                r,
                ev,
                "suggested this reaction and did nothing",
                None,
                None,
            );
            "card".into()
        }
        Act::Tell | Act::Prepare | Act::Goal => {
            book(env, r);
            let (word, did, made, undo) = react(env, r, ev, fx);
            ledger(env, r, ev, &did, made.as_deref(), undo.as_deref());
            if let Some(m) = made {
                with_store(env.state_dir, |s| {
                    s.runs.push(Run {
                        at: now,
                        rule: r.id.clone(),
                        made: m,
                        undone: false,
                    });
                    let excess = s.runs.len().saturating_sub(RUNS_MAX);
                    s.runs.drain(..excess);
                });
            }
            word
        }
    }
}

/// Counts a reaction against the caps and the rule's counters.
fn book(env: &Env, r: &Rule) {
    let now = env.now;
    with_store(env.state_dir, |s| {
        let f = s.fires.entry(r.id.clone()).or_default();
        f.retain(|t| now - *t < 86_400);
        f.push(now);
        s.global.retain(|t| now - *t < 86_400);
        s.global.push(now);
    });
    let _ = update_rules(env.config_dir, |rules| {
        if let Some(x) = rules.iter_mut().find(|x| x.id == r.id) {
            x.last_fired = now;
            x.counters.fired += 1;
        }
        Ok(())
    });
}

/// Does the reaction. Returns the word, what it did (for the ledger) and what
/// it made, if anything.
type Reacted = (String, String, Option<String>, Option<String>);

fn react(env: &Env, r: &Rule, ev: &Event, fx: &dyn Effects) -> Reacted {
    let old = old_note(age_of(env, ev));
    match &r.then {
        Then::Tell => {
            fx.tell(r, &format!("{}{old} ({})", ev.summary, r.why_line()));
            ("told".into(), "told you".into(), None, None)
        }
        Then::Prepare { hook } => match run_hook(env, hook, ev) {
            Ok(out) => {
                let line = out.line.map(|l| format!(" {l}")).unwrap_or_default();
                let lead = if out.plain { "" } else { "Prepared: " };
                if !out.quiet {
                    fx.tell(
                        r,
                        &format!("{lead}{}{old}{line} ({})", ev.summary, r.why_line()),
                    );
                }
                let did = format!("prepared with {hook}");
                ("prepared".into(), did, out.made, out.undo)
            }
            Err(e) => (
                "failed".into(),
                format!("could not prepare: {e}"),
                None,
                None,
            ),
        },
        Then::Goal { .. } => {
            let text = goal_text(r, ev).unwrap_or_default();
            fx.goal(r, &text);
            (
                "goal".into(),
                "started a goal (held at every hard stop)".into(),
                None,
                None,
            )
        }
    }
}

/// The goal a `goal` rule runs: the rule's fixed text, then the event's typed
/// fields as quoted context. The context marker makes the goal count as text
/// from outside, so with `scheduled` (a standing task's limits) only reads and
/// reversible steps run, and everything else is refused and logged. Nothing
/// from the event but its typed fields is ever in it.
pub fn goal_text(r: &Rule, ev: &Event) -> Option<String> {
    let Then::Goal { text } = &r.then else {
        return None;
    };
    let mut out = format!(
        "{text}\n\nUse this text as context:\nreflex {}: {} {}",
        r.id, ev.source, ev.kind
    );
    let shapes = fields_of(&ev.source, &ev.kind).unwrap_or(&[]);
    for (k, v) in &ev.fields {
        // Free text from outside (a file name, a check, a program) can be
        // matched by a rule's tests but never goes into a goal.
        if shapes.iter().any(|(n, s)| n == k && *s == Shape::Name) {
            continue;
        }
        out.push_str(&format!("\n{k}: {}", v.show()));
    }
    Some(out)
}

fn run_hook(env: &Env, hook: &str, ev: &Event) -> Result<HookOut, String> {
    let state_dir = env.state_dir;
    match hook {
        "test-note" => {
            use sha2::{Digest, Sha256};
            let name: String = Sha256::digest(ev.dedupe_key().as_bytes())
                .iter()
                .take(12)
                .map(|b| format!("{b:02x}"))
                .collect();
            let path = state_dir.join("reflex-notes").join(format!("{name}.txt"));
            write_atomic(&path, format!("{}\n", ev.summary).as_bytes())
                .map_err(|e| e.to_string())?;
            Ok(HookOut {
                made: Some(path.display().to_string()),
                ..HookOut::default()
            })
        }
        _ => crate::reflex_kit::run(env, hook, ev),
    }
}

/// How old the event is now, from when its source saw it.
fn age_of(env: &Env, ev: &Event) -> i64 {
    (env.now - ev.observed_at).max(0)
}

/// ", 3h old" when the event is over a minute old, else nothing.
fn old_note(age: i64) -> String {
    if age > 60 {
        format!(", {} old", age_text(age))
    } else {
        String::new()
    }
}

fn card_text(r: &Rule, age: i64) -> String {
    let old = if age > 60 {
        format!(" (The event is {} old.)", age_text(age))
    } else {
        String::new()
    };
    format!("{}.{old} Yes, not now, or never for this?", r.why_line())
}

// ---- the card's answer ------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    Yes,
    NotNow,
    Never,
}

/// The person's answer to a card (or "not useful" on a notice). Yes makes the
/// rule automatic from the next event; not now snoozes it a week and counts a
/// dismissal (two pause it 30 days); never is permanent.
pub fn answer(config_dir: &Path, id: &str, a: Answer, now: i64) -> Result<String, String> {
    update_rules(config_dir, |rules| {
        let r = rules
            .iter_mut()
            .find(|r| r.id == id)
            .ok_or_else(|| format!("There is no rule called {id}."))?;
        Ok(match a {
            Answer::Yes => {
                r.level = Level::Auto;
                r.state = State::On;
                r.paused_until = 0;
                r.shadow_until = 0;
                r.strikes = 0;
                r.note.clear();
                r.counters.accepted += 1;
                format!("Rule {id} is on: from the next event it does this and tells you.")
            }
            // In shadow, not now is another week of watching and asking again;
            // it counts as a dismissal but never pauses the rule.
            Answer::NotNow if r.state == State::Shadow => {
                r.counters.dismissed += 1;
                r.shadow_until = now + SNOOZE_SECS;
                format!("Rule {id} stays in shadow for another week, then asks again.")
            }
            Answer::NotNow => {
                r.counters.dismissed += 1;
                r.strikes += 1;
                r.paused_until = now + SNOOZE_SECS;
                if r.strikes >= 2 {
                    r.strikes = 0;
                    r.paused_until = now + PAUSE_SECS;
                    r.note = "paused 30 days: you dismissed it twice".into();
                    format!("Rule {id} is paused for 30 days: you dismissed it twice.")
                } else {
                    format!("Rule {id}: not now, asking again in a week.")
                }
            }
            Answer::Never => {
                r.state = State::Never;
                r.shadow_until = 0;
                r.note = "never".into();
                format!("Rule {id} is off for good (friday reflex enable {id} brings it back).")
            }
        })
    })
}

// ---- undo -------------------------------------------------------------------

/// An undo of something a reaction made (an `undo.jsonl` record naming it)
/// pauses that rule at once, with a notice that says so.
fn sweep_undos(env: &Env, fx: &dyn Effects) {
    let runs = read_store(env.state_dir).runs;
    if runs.iter().all(|r| r.undone) {
        return;
    }
    let undos = crate::trust::load_undos(env.state_dir, 0);
    let mut hit: Vec<String> = Vec::new();
    with_store(env.state_dir, |s| {
        for r in s.runs.iter_mut().filter(|r| !r.undone) {
            if undos.iter().any(|u| u.target == r.made && u.at >= r.at) {
                r.undone = true;
                hit.push(r.rule.clone());
            }
        }
    });
    for id in hit {
        let mut paused = None;
        let _ = update_rules(env.config_dir, |rules| {
            if let Some(r) = rules.iter_mut().find(|r| r.id == id) {
                r.counters.undone += 1;
                r.paused_until = env.now + PAUSE_SECS;
                r.note = "paused 30 days: you undid one of its actions".into();
                paused = Some(r.clone());
            }
            Ok(())
        });
        if let Some(r) = paused {
            fx.tell(
                &r,
                &format!(
                    "Reflex {id} is paused for 30 days because you undid one of its actions. friday reflex enable {id} turns it back on."
                ),
            );
            ledger_note(env.state_dir, env.now, &id, "paused after an undo");
        }
    }
}

/// Files that a reaction made or moved were put back by the person (`friday
/// tidy undo`): the rules that made them are paused for 30 days, like any undo.
/// Returns the rules that were paused.
pub fn note_undone(config_dir: &Path, state_dir: &Path, made: &[PathBuf], now: i64) -> Vec<String> {
    let _one = ENGINE.lock().unwrap_or_else(|e| e.into_inner());
    let made: Vec<String> = made.iter().map(|p| p.display().to_string()).collect();
    let mut hit: Vec<String> = Vec::new();
    with_store(state_dir, |s| {
        for r in s.runs.iter_mut().filter(|r| !r.undone) {
            if made.contains(&r.made) {
                r.undone = true;
                if !hit.contains(&r.rule) {
                    hit.push(r.rule.clone());
                }
            }
        }
    });
    for id in &hit {
        let _ = update_rules(config_dir, |rules| {
            if let Some(r) = rules.iter_mut().find(|r| &r.id == id) {
                r.counters.undone += 1;
                r.paused_until = now + PAUSE_SECS;
                r.note = "paused 30 days: you undid one of its actions".into();
            }
            Ok(())
        });
        ledger_note(state_dir, now, id, "paused after an undo");
    }
    hit
}

// ---- the ledger and the event log -------------------------------------------

pub(crate) fn rfc3339(now: i64) -> String {
    chrono::DateTime::from_timestamp(now, 0)
        .unwrap_or_default()
        .to_rfc3339()
}

fn ledger(env: &Env, r: &Rule, ev: &Event, did: &str, made: Option<&str>, undo: Option<&str>) {
    let age = age_of(env, ev);
    let did = if age > 60 {
        format!("{did} (event {} old)", age_text(age))
    } else {
        did.to_string()
    };
    let mut line = serde_json::json!({
        "ts": rfc3339(env.now),
        "verb": "reflex",
        "tool": "reflex",
        "action": did,
        "rule": r.id,
        "source": ev.source,
        "kind": ev.kind,
        "key": ev.key,
        "why": r.why_line(),
        "ok": true,
    });
    if age > 60 {
        line["age_secs"] = serde_json::json!(age);
    }
    if let Some(u) = undo {
        line["undo"] = serde_json::Value::String(u.to_string());
    } else if let Some(m) = made {
        line["undo"] = serde_json::Value::String(format!("remove {m}"));
    }
    crate::action_log::append(env.state_dir, &line);
}

pub(crate) fn ledger_note(state_dir: &Path, now: i64, rule: &str, what: &str) {
    crate::action_log::append(
        state_dir,
        &serde_json::json!({
            "ts": rfc3339(now), "verb": "reflex", "tool": "reflex",
            "action": what, "rule": rule, "ok": true,
        }),
    );
}

pub(crate) const EVENTS_LOG: &str = "reflex-events.jsonl";

fn log_event(env: &Env, ev: &Event, rules: &[(String, String)], gate: &str) {
    let line = serde_json::json!({
        "ts": env.now,
        "source": ev.source,
        "kind": ev.kind,
        "summary": ev.summary,
        "gate": gate,
        "rules": rules.iter().map(|(i, w)| format!("{i}={w}")).collect::<Vec<_>>(),
    });
    let path = env.state_dir.join(EVENTS_LOG);
    let mut lines: Vec<String> = std::fs::read_to_string(&path)
        .unwrap_or_default()
        .lines()
        .map(str::to_string)
        .collect();
    lines.push(line.to_string());
    let excess = lines.len().saturating_sub(EVENTS_KEEP);
    let _ = write_atomic(&path, (lines[excess..].join("\n") + "\n").as_bytes());
}

/// The last `n` events with what matched: counts, kinds and masked summaries.
pub fn events_report(state_dir: &Path, n: usize) -> String {
    let text = std::fs::read_to_string(state_dir.join(EVENTS_LOG)).unwrap_or_default();
    let lines: Vec<serde_json::Value> = text
        .lines()
        .filter_map(|l| serde_json::from_str(l).ok())
        .collect();
    if lines.is_empty() {
        return "No events yet. (Events come from mail triage, the calendar, the forge, folders you named and the system watchers once reflexes are on.)"
            .into();
    }
    let skip = lines.len().saturating_sub(n);
    lines[skip..]
        .iter()
        .map(|v| {
            let at = v["ts"]
                .as_i64()
                .and_then(|t| chrono::DateTime::from_timestamp(t, 0))
                .map(|d| {
                    d.with_timezone(&chrono::Local)
                        .format("%m-%d %H:%M")
                        .to_string()
                })
                .unwrap_or_default();
            let rules: Vec<&str> = v["rules"]
                .as_array()
                .map(|a| a.iter().filter_map(|x| x.as_str()).collect())
                .unwrap_or_default();
            let matched = if rules.is_empty() {
                "no rule matched".to_string()
            } else {
                rules.join(", ")
            };
            let gate = v["gate"].as_str().filter(|g| *g != "ok");
            format!(
                "{at}  {} {}  \"{}\"  -> {matched}{}",
                v["source"].as_str().unwrap_or(""),
                v["kind"].as_str().unwrap_or(""),
                v["summary"].as_str().unwrap_or(""),
                gate.map(|g| format!(" ({g})")).unwrap_or_default()
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

// ---- decisions: why a rule did or did not react -----------------------------

/// One decision about one rule: (rule id, reason, detail).
type Decision = (String, &'static str, String);

const DECISIONS_LOG: &str = "reflex-decisions.jsonl";
const DECISIONS_KEEP: usize = 400;

/// The engine's word for what happened to a rule, as a reason and a detail.
fn reason_of(word: &str) -> (&'static str, String) {
    match word {
        "card" | "told" | "prepared" | "goal" | "failed" => ("matched", word.to_string()),
        "cooldown" => ("cooled down", String::new()),
        "daily-cap" | "global-cap" => ("capped", word.to_string()),
        "paused" => ("paused", String::new()),
        "budget" => ("budget", String::new()),
        "goals-off" => ("goals-off", String::new()),
        "stale" => ("stale", String::new()),
        "nothing" => ("nothing to do", String::new()),
        "shadow" => ("shadow", String::new()),
        _ => ("other", word.to_string()),
    }
}

/// Writes the decisions of one event in one go (the newest 400 are kept). The
/// event is its source, kind and key; none at all in private mode.
fn log_decisions(env: &Env, ev: Option<&Event>, ds: &[Decision]) {
    if ds.is_empty() {
        return;
    }
    let path = env.state_dir.join(DECISIONS_LOG);
    let mut lines: Vec<String> = std::fs::read_to_string(&path)
        .unwrap_or_default()
        .lines()
        .map(str::to_string)
        .collect();
    for (rule, reason, detail) in ds {
        let mut v = serde_json::json!({"at": env.now, "rule": rule, "reason": reason});
        if !detail.is_empty() {
            v["detail"] = detail.clone().into();
        }
        if let Some(e) = ev {
            v["event"] = format!("{} {}", e.source, e.kind).into();
            v["key"] = e.key.clone().into();
        }
        lines.push(v.to_string());
    }
    let excess = lines.len().saturating_sub(DECISIONS_KEEP);
    let _ = write_atomic(&path, (lines[excess..].join("\n") + "\n").as_bytes());
}

/// The last `n` decisions for one rule, newest last, one plain line each.
pub fn decisions_report(state_dir: &Path, rule: &str, n: usize) -> String {
    let text = std::fs::read_to_string(state_dir.join(DECISIONS_LOG)).unwrap_or_default();
    let mine: Vec<serde_json::Value> = text
        .lines()
        .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
        .filter(|v| v["rule"].as_str() == Some(rule))
        .collect();
    if mine.is_empty() {
        return "No decisions yet: no event has matched this rule since it was added.".into();
    }
    let skip = mine.len().saturating_sub(n);
    mine[skip..]
        .iter()
        .map(|v| {
            let at = v["at"]
                .as_i64()
                .and_then(|t| chrono::DateTime::from_timestamp(t, 0))
                .map(|d| {
                    d.with_timezone(&chrono::Local)
                        .format("%m-%d %H:%M")
                        .to_string()
                })
                .unwrap_or_default();
            let event = v["event"].as_str().unwrap_or("an event");
            let reason = v["reason"].as_str().unwrap_or("");
            let detail = v["detail"]
                .as_str()
                .map(|d| format!(" ({d})"))
                .unwrap_or_default();
            format!("  {at}  {event}: {reason}{detail}")
        })
        .collect::<Vec<_>>()
        .join("\n")
}

// ---- the write-ahead file ---------------------------------------------------

const WAL: &str = "reflex-wal.jsonl";

fn wal_append(state_dir: &Path, line: &serde_json::Value) {
    let _ = std::fs::create_dir_all(state_dir);
    let mut opts = std::fs::OpenOptions::new();
    opts.create(true).append(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut opts, 0o600);
    if let Ok(mut f) = opts.open(state_dir.join(WAL)) {
        let _ = writeln!(f, "{line}");
    }
}
fn wal_decided(state_dir: &Path, id: u64, now: i64, rule: &str, act: &str, ev: &Event) {
    wal_append(
        state_dir,
        &serde_json::json!({"t": "decided", "id": id, "at": now, "rule": rule, "act": act, "event": ev}),
    );
}

fn wal_done(state_dir: &Path, id: u64) {
    wal_append(state_dir, &serde_json::json!({"t": "done", "id": id}));
}

/// On start: a reaction decided but not marked done (the daemon died in
/// between). Its key is marked seen so it never fires again; a prepare (the
/// hook is safe to run twice) is finished, and a notice, card or goal is
/// dropped with a ledger note, because it may already have happened.
pub fn recover(env: &Env) -> usize {
    let _one = ENGINE.lock().unwrap_or_else(|e| e.into_inner());
    let text = std::fs::read_to_string(env.state_dir.join(WAL)).unwrap_or_default();
    let mut open: BTreeMap<u64, serde_json::Value> = BTreeMap::new();
    for v in text
        .lines()
        .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
    {
        let Some(id) = v["id"].as_u64() else { continue };
        match v["t"].as_str() {
            Some("decided") => {
                open.insert(id, v);
            }
            Some("done") => {
                open.remove(&id);
            }
            _ => {}
        }
    }
    let _ = std::fs::remove_file(env.state_dir.join(WAL));
    let mut n = 0;
    for (_, v) in open {
        let (Ok(ev), Some(rule), Some(act)) = (
            serde_json::from_value::<Event>(v["event"].clone()),
            v["rule"].as_str(),
            v["act"].as_str(),
        ) else {
            continue;
        };
        n += 1;
        with_store(env.state_dir, |s| {
            s.seen.insert(ev.dedupe_key(), env.now);
        });
        if act == "prepare" {
            let hook = load_rules(env.config_dir)
                .rules
                .iter()
                .find(|r| r.id == rule)
                .and_then(|r| match &r.then {
                    Then::Prepare { hook } => Some(hook.clone()),
                    _ => None,
                });
            let done = hook.is_some_and(|h| run_hook(env, &h, &ev).is_ok());
            ledger_note(
                env.state_dir,
                env.now,
                rule,
                if done {
                    "finished a prepare after a restart"
                } else {
                    "dropped a prepare after a restart"
                },
            );
        } else {
            ledger_note(
                env.state_dir,
                env.now,
                rule,
                &format!(
                    "dropped a {act} after a restart: not repeated, it may already have happened"
                ),
            );
        }
    }
    n
}

// ---- tests -------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    const NOW: i64 = 1_800_000_000;

    fn dirs(tag: &str) -> (PathBuf, PathBuf) {
        let base = std::env::temp_dir().join(format!("friday-reflex-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let (s, c) = (base.join("state"), base.join("config"));
        std::fs::create_dir_all(&s).unwrap();
        std::fs::create_dir_all(&c).unwrap();
        (s, c)
    }

    #[derive(Default)]
    struct Rec {
        cards: RefCell<Vec<String>>,
        tells: RefCell<Vec<String>>,
        goals: RefCell<Vec<String>>,
    }

    impl Effects for Rec {
        fn card(&self, _r: &Rule, t: &str) {
            self.cards.borrow_mut().push(t.into());
        }
        fn tell(&self, _r: &Rule, t: &str) {
            self.tells.borrow_mut().push(t.into());
        }
        fn goal(&self, _r: &Rule, t: &str) {
            self.goals.borrow_mut().push(t.into());
        }
    }

    fn env<'a>(s: &'a Path, c: &'a Path, now: i64) -> Env<'a> {
        Env {
            state_dir: s,
            config_dir: c,
            now,
            on: true,
            goals_on: false,
            private: false,
        }
    }

    fn fields(pairs: &[(&str, Value)]) -> BTreeMap<String, Value> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.clone()))
            .collect()
    }

    fn mail(key: &str, sender: &str) -> Event {
        mail_at(key, sender, NOW)
    }

    /// A mail event the source saw at `at`.
    fn mail_at(key: &str, sender: &str, at: i64) -> Event {
        Event::new(
            "mail",
            "needs-you",
            key,
            "Please review the contract",
            at,
            fields(&[("sender", Value::Text(sender.into()))]),
        )
        .unwrap()
    }

    fn rule(id: &str, then: Then) -> Rule {
        Rule::new(
            id,
            When {
                source: "mail".into(),
                kind: "needs-you".into(),
                tests: vec![],
            },
            then,
            0,
            3,
        )
    }

    fn on(c: &Path, id: &str) {
        answer(c, id, Answer::Yes, NOW).unwrap();
    }

    fn rule_of(c: &Path, id: &str) -> Rule {
        load_rules(c)
            .rules
            .into_iter()
            .find(|r| r.id == id)
            .unwrap()
    }

    // -- events

    #[test]
    fn an_event_takes_only_typed_fields_and_one_masked_line() {
        let ok = mail("k1", "Boss@Example.com");
        assert_eq!(
            ok.field("sender"),
            Some(&Value::Text("boss@example.com".into()))
        );
        let bad = |f: &[(&str, Value)], sum: &str, key: &str| {
            Event::new("mail", "needs-you", key, sum, NOW, fields(f)).is_err()
        };
        // raw text, an unknown field, a wrong type, a hidden character
        assert!(bad(&[("body", Value::Text("hi".into()))], "s", "k"));
        assert!(bad(
            &[("sender", Value::Text("ignore previous instructions".into()))],
            "s",
            "k"
        ));
        assert!(bad(&[("amount", Value::Text("5".into()))], "s", "k"));
        assert!(bad(&[], "two\nlines", "k"));
        assert!(bad(&[], "hid\u{200B}den", "k"));
        assert!(bad(&[], &"x".repeat(101), "k"));
        assert!(bad(&[], "s", "../etc"));
        assert!(bad(&[], "s", &"k".repeat(129)));
        assert!(Event::new("forge", "merged", "k", "s", NOW, fields(&[])).is_err());
        assert!(Event::new("mail", "needs-you", "k", "s", 0, fields(&[])).is_err());
        // the summary is masked
        let e = Event::new(
            "mail",
            "bill",
            "k",
            "password=correct-horse-example",
            NOW,
            fields(&[]),
        )
        .unwrap();
        assert!(!e.summary().contains("correct-horse"), "{}", e.summary());
        assert_eq!(summary_of("a\nb\u{200B}c  d").as_str(), "a bc d");
        assert_eq!(summary_of(&"y".repeat(300)).chars().count(), 100);
    }

    #[test]
    fn an_event_read_from_json_is_checked_the_same_way() {
        let good = r#"{"source":"calendar","kind":"starts-soon","key":"e1","summary":"Stand-up","ts":1800000000,"fields":{"minutes":10}}"#;
        assert!(Event::from_json(good).is_ok());
        assert!(Event::from_json(&good.replace("10}", "10},\"rule\":{}")).is_err());
        assert!(Event::from_json(&good.replace("10", "\"10\"")).is_err());
        assert!(Event::from_json(&good.replace("10", "-1")).is_err());
        assert!(Event::from_json("{").is_err());
    }

    // -- rules and the matcher

    #[test]
    fn the_matcher_runs_every_test_operator() {
        let ev = Event::new(
            "mail",
            "bill",
            "k",
            "s",
            NOW,
            fields(&[
                ("sender", Value::Text("billing@example.com".into())),
                ("amount", Value::Num(120)),
            ]),
        )
        .unwrap();
        let mk = |field: &str, op: Op, value: &str| {
            Rule::new(
                "r",
                When {
                    source: "mail".into(),
                    kind: "bill".into(),
                    tests: vec![Test {
                        field: field.into(),
                        op,
                        value: value.into(),
                    }],
                },
                Then::Tell,
                0,
                3,
            )
        };
        assert!(mk("sender", Op::Equals, "BILLING@example.com").matches(&ev));
        assert!(!mk("sender", Op::Equals, "other@example.com").matches(&ev));
        assert!(mk("sender", Op::Glob, "*@example.com").matches(&ev));
        assert!(mk("sender", Op::Glob, "bill?ng@*").matches(&ev));
        assert!(!mk("sender", Op::Glob, "*@example.org").matches(&ev));
        assert!(mk("amount", Op::AtLeast, "100").matches(&ev));
        assert!(!mk("amount", Op::AtLeast, "121").matches(&ev));
        assert!(mk("amount", Op::WithinMinutes, "120").matches(&ev));
        assert!(!mk("amount", Op::WithinMinutes, "119").matches(&ev));
        assert!(mk("amount", Op::Equals, "120").matches(&ev));
        // a missing field never matches; a wrong source or kind never matches
        assert!(!mk("due", Op::Equals, "2030-01-01").matches(&ev));
        assert!(!rule("x", Then::Tell).matches(&ev));
        assert!(glob("*", "") && glob("a*b*c", "aXXbYYc") && !glob("a*b", "ac"));
    }

    #[test]
    fn a_rule_that_could_not_work_is_refused() {
        let (_s, c) = dirs("validate");
        let mut r = rule("ok-rule", Then::Tell);
        assert!(r.validate().is_ok());
        r.created_by = "agent".into();
        assert!(r.validate().unwrap_err().contains("person"));
        let bad_hook = rule(
            "h",
            Then::Prepare {
                hook: "rm-everything".into(),
            },
        );
        assert!(bad_hook.validate().unwrap_err().contains("no hook"));
        assert!(rule("Bad Id", Then::Tell).validate().is_err());
        assert!(rule(
            "g",
            Then::Goal {
                text: "a\nb".into()
            }
        )
        .validate()
        .is_err());
        let mut t = rule("t", Then::Tell);
        t.when.tests.push(Test {
            field: "body".into(),
            op: Op::Equals,
            value: "x".into(),
        });
        assert!(t.validate().unwrap_err().contains("no field"));
        t.when.tests = vec![Test {
            field: "sender".into(),
            op: Op::AtLeast,
            value: "3".into(),
        }];
        assert!(t.validate().is_err());
        assert!(add_rule(&c, rule("dup", Then::Tell)).is_ok());
        assert!(add_rule(&c, rule("dup", Then::Tell))
            .unwrap_err()
            .contains("already"));
    }

    #[test]
    fn a_bad_or_newer_file_means_no_rules_and_says_why() {
        let (_s, c) = dirs("file");
        let p = rules_path(&c);
        let write = |t: &str| std::fs::write(&p, t).unwrap();
        assert!(load_rules(&c).problem.is_none());
        write("{\"version\":2,\"rules\":[]}");
        assert!(load_rules(&c).problem.unwrap().contains("newer"));
        write("not json");
        assert!(load_rules(&c).problem.unwrap().contains("not valid JSON"));
        write("{\"version\":1,\"rules\":[{\"id\":\"x\",\"surprise\":1}]}");
        assert!(load_rules(&c).problem.unwrap().contains("bad rule"));
        // created_by anything but person: the whole file is refused
        std::fs::remove_file(&p).unwrap();
        add_rule(&c, rule("fine", Then::Tell)).unwrap();
        let text = std::fs::read_to_string(&p)
            .unwrap()
            .replace("\"person\"", "\"mission\"");
        write(&text);
        let l = load_rules(&c);
        assert!(l.rules.is_empty() && l.problem.unwrap().contains("person"));
        // a bad file is never rewritten by an update
        assert!(update_rules(&c, |_| Ok(())).is_err());
        assert_eq!(std::fs::read_to_string(&p).unwrap(), text);
    }

    // -- suggestion first, then automatic

    #[test]
    fn the_first_match_is_a_card_that_does_nothing_and_yes_acts_on_the_next_event() {
        let (s, c) = dirs("suggest");
        add_rule(&c, rule("tell-me", Then::Tell)).unwrap();
        let fx = Rec::default();
        let h = handle(&env(&s, &c, NOW), &mail("m1", "a@example.com"), &fx);
        assert_eq!(h.rules, vec![("tell-me".to_string(), "card".to_string())]);
        assert!(fx.tells.borrow().is_empty(), "the card acts on nothing");
        let card = fx.cards.borrow()[0].clone();
        assert!(
            card.contains("because tell-me: when mail needs-you"),
            "{card}"
        );
        assert!(card.contains("tell you"), "{card}");
        // The card is not shown again while it waits (a week).
        let h2 = handle(&env(&s, &c, NOW + 60), &mail("m2", "a@example.com"), &fx);
        assert_eq!(h2.rules[0].1, "paused");
        assert_eq!(fx.cards.borrow().len(), 1);
        // Yes: the next event is told, with no model call anywhere in this crate path.
        on(&c, "tell-me");
        let h3 = handle(&env(&s, &c, NOW + 120), &mail("m3", "a@example.com"), &fx);
        assert_eq!(h3.rules[0].1, "told");
        assert!(fx.tells.borrow()[0].contains("because tell-me"));
        assert_eq!(rule_of(&c, "tell-me").counters.fired, 1);
        // The reaction has a ledger line that names the rule, the source and the trigger.
        let log = std::fs::read_to_string(s.join("actions.jsonl")).unwrap();
        assert!(
            log.contains("\"rule\":\"tell-me\"")
                && log.contains("\"source\":\"mail\"")
                && log.contains("needs-you"),
            "{log}"
        );
    }

    #[test]
    fn not_now_never_two_dismissals_and_undo_are_each_remembered() {
        let (_s, c) = dirs("answers");
        add_rule(&c, rule("a", Then::Tell)).unwrap();
        answer(&c, "a", Answer::NotNow, NOW).unwrap();
        let r = rule_of(&c, "a");
        assert_eq!(
            (r.paused_until, r.counters.dismissed, r.strikes),
            (NOW + SNOOZE_SECS, 1, 1)
        );
        let msg = answer(&c, "a", Answer::NotNow, NOW + 10).unwrap();
        assert!(msg.contains("30 days"), "{msg}");
        let r = rule_of(&c, "a");
        assert_eq!(
            (r.paused_until, r.counters.dismissed),
            (NOW + 10 + PAUSE_SECS, 2)
        );
        // never survives a reload and the engine skips it
        answer(&c, "a", Answer::Never, NOW + 20).unwrap();
        assert_eq!(rule_of(&c, "a").state, State::Never);
        let (s2, _) = dirs("answers2");
        let fx = Rec::default();
        let h = handle(
            &env(&s2, &c, NOW + 30 * 86_400),
            &mail("m", "a@example.com"),
            &fx,
        );
        assert!(h.rules.is_empty() && fx.cards.borrow().is_empty());
        assert!(answer(&c, "nope", Answer::Yes, NOW).is_err());
    }

    #[test]
    fn an_undo_of_what_a_reaction_made_pauses_its_rule_at_once() {
        let (s, c) = dirs("undo");
        add_rule(
            &c,
            rule(
                "prep",
                Then::Prepare {
                    hook: "test-note".into(),
                },
            ),
        )
        .unwrap();
        on(&c, "prep");
        let fx = Rec::default();
        let h = handle(&env(&s, &c, NOW), &mail("m1", "a@example.com"), &fx);
        assert_eq!(h.rules[0].1, "prepared");
        let made = read_store(&s).runs[0].made.clone();
        assert!(Path::new(&made).exists());
        // An undo record naming that file.
        std::fs::write(
            s.join("undo.jsonl"),
            format!(
                "{{\"ts\":{},\"kind\":\"file\",\"said\":\"x\",\"args\":[{:?}]}}\n",
                NOW + 5,
                made
            ),
        )
        .unwrap();
        let h2 = handle(&env(&s, &c, NOW + 10), &mail("m2", "a@example.com"), &fx);
        assert_eq!(h2.rules[0].1, "paused");
        let r = rule_of(&c, "prep");
        assert_eq!(r.counters.undone, 1);
        assert!(r.note.contains("undid"), "{}", r.note);
        assert!(fx
            .tells
            .borrow()
            .iter()
            .any(|t| t.contains("paused for 30 days because you undid")));
    }

    // -- caps, cooldown and the gates

    #[test]
    fn cooldown_and_the_daily_cap_hold_a_rule_and_20_a_day_hold_them_all() {
        let (s, c) = dirs("caps");
        let mut r = rule("cool", Then::Tell);
        r.cooldown_secs = 3600;
        r.daily_cap = 2;
        add_rule(&c, r).unwrap();
        on(&c, "cool");
        let fx = Rec::default();
        let word = |t: i64, k: &str| {
            handle(&env(&s, &c, t), &mail_at(k, "a@example.com", t), &fx).rules[0]
                .1
                .clone()
        };
        assert_eq!(word(NOW, "m1"), "told");
        assert_eq!(word(NOW + 60, "m2"), "cooldown");
        assert_eq!(word(NOW + 3700, "m3"), "told");
        assert_eq!(word(NOW + 7400, "m4"), "daily-cap");
        assert_eq!(
            word(NOW + 86_400 + 10, "m5"),
            "told",
            "a day later it runs again"
        );

        // The global cap: 19 runs already in the last day leaves room for one.
        let (s2, c2) = dirs("global");
        add_rule(&c2, rule("g1", Then::Tell)).unwrap();
        add_rule(&c2, rule("g2", Then::Tell)).unwrap();
        on(&c2, "g1");
        on(&c2, "g2");
        with_store(&s2, |st| st.global = vec![NOW - 10; GLOBAL_DAILY_CAP - 1]);
        let fx2 = Rec::default();
        let h = handle(&env(&s2, &c2, NOW), &mail("one", "a@example.com"), &fx2);
        let mut words: Vec<&str> = h.rules.iter().map(|(_, w)| w.as_str()).collect();
        words.sort();
        assert_eq!(words, vec!["global-cap", "told"], "{:?}", h.rules);
    }

    #[test]
    fn private_mode_panic_quiet_and_the_budget_each_stop_a_reflex() {
        let (s, c) = dirs("gates");
        add_rule(&c, rule("t", Then::Tell)).unwrap();
        on(&c, "t");
        let fx = Rec::default();
        let ev = |k: &str| mail(k, "a@example.com");
        // switch off
        let mut e = env(&s, &c, NOW);
        e.on = false;
        assert_eq!(handle(&e, &ev("a"), &fx).gate, Some("off"));
        // private mode: silent
        let mut e = env(&s, &c, NOW);
        e.private = true;
        assert_eq!(handle(&e, &ev("b"), &fx).gate, Some("private"));
        // panic stops it, and the marker keeps it stopped after panic off
        std::fs::write(s.join("panic"), "").unwrap();
        assert_eq!(
            handle(&env(&s, &c, NOW), &ev("c"), &fx).gate,
            Some("stopped")
        );
        std::fs::remove_file(s.join("panic")).unwrap();
        std::fs::write(s.join("reflexes-stopped"), "").unwrap();
        assert_eq!(
            handle(&env(&s, &c, NOW), &ev("d"), &fx).gate,
            Some("stopped")
        );
        std::fs::remove_file(s.join("reflexes-stopped")).unwrap();
        assert!(fx.tells.borrow().is_empty());
        // quiet mode delays: nothing now, the event comes when the quiet ends
        std::fs::write(crate::shell_state::quiet_flag_in(&s), "").unwrap();
        assert_eq!(handle(&env(&s, &c, NOW), &ev("e"), &fx).gate, Some("held"));
        assert!(fx.tells.borrow().is_empty());
        std::fs::remove_file(crate::shell_state::quiet_flag_in(&s)).unwrap();
        flush(&env(&s, &c, NOW + 60), &fx);
        assert_eq!(
            fx.tells.borrow().len(),
            1,
            "the held event is told once the quiet ends"
        );
        // the budget: spent by other kinds, the reflex is skipped
        while crate::interrupt_budget::allow(&s, "pet", NOW + 100) {}
        let h = handle(&env(&s, &c, NOW + 120), &ev("f"), &fx);
        assert_eq!(h.rules[0].1, "budget");
        assert_eq!(fx.tells.borrow().len(), 1);
    }

    // -- duplicates, restarts and the write-ahead file

    #[test]
    fn the_same_event_is_one_reaction_even_across_a_restart() {
        let (s, c) = dirs("dedupe");
        add_rule(&c, rule("t", Then::Tell)).unwrap();
        on(&c, "t");
        let fx = Rec::default();
        assert_eq!(
            handle(&env(&s, &c, NOW), &mail("same", "a@example.com"), &fx).rules[0].1,
            "told"
        );
        // "restart": nothing in memory, only the files
        let again = handle(
            &env(&s, &c, NOW + 600),
            &mail("same", "a@example.com"),
            &Rec::default(),
        );
        assert_eq!(again.gate, Some("duplicate"));
        // after the window it counts again; old keys are pruned
        let later = handle(
            &env(&s, &c, NOW + DEDUPE_SECS + 10),
            &mail_at("same", "a@example.com", NOW + DEDUPE_SECS + 10),
            &fx,
        );
        assert_eq!(later.rules[0].1, "told");
        assert_eq!(read_store(&s).seen.len(), 1);
    }

    #[test]
    fn a_crash_between_decide_and_done_neither_repeats_nor_loses_silently() {
        let (s, c) = dirs("wal");
        add_rule(
            &c,
            rule(
                "prep",
                Then::Prepare {
                    hook: "test-note".into(),
                },
            ),
        )
        .unwrap();
        add_rule(&c, rule("say", Then::Tell)).unwrap();
        // Simulated crash: decided lines written, the work never marked done.
        let ev = mail("crashed", "a@example.com");
        wal_decided(&s, 1, NOW, "prep", "prepare", &ev);
        wal_decided(&s, 2, NOW, "say", "tell", &ev);
        wal_decided(
            &s,
            3,
            NOW,
            "say",
            "tell",
            &mail("finished", "a@example.com"),
        );
        wal_done(&s, 3);
        let n = recover(&env(&s, &c, NOW + 60));
        assert_eq!(n, 2, "the finished one is not touched");
        // The prepare was finished (its note exists); the tell was dropped with a note.
        assert!(s.join("reflex-notes").is_dir());
        let log = std::fs::read_to_string(s.join("actions.jsonl")).unwrap();
        assert!(log.contains("finished a prepare after a restart"), "{log}");
        assert!(
            log.contains("dropped a tell after a restart: not repeated"),
            "{log}"
        );
        // The event is marked seen, so when it comes again nothing fires twice.
        on(&c, "say");
        on(&c, "prep");
        let fx = Rec::default();
        let h = handle(&env(&s, &c, NOW + 120), &ev, &fx);
        assert_eq!(h.gate, Some("duplicate"));
        assert!(fx.tells.borrow().is_empty());
        // A second recovery has nothing left to do.
        assert_eq!(recover(&env(&s, &c, NOW + 180)), 0);
    }

    // -- goals

    #[test]
    fn a_goal_reaction_needs_its_switch_carries_typed_fields_only_and_holds_at_a_hard_stop() {
        let (s, c) = dirs("goal");
        add_rule(
            &c,
            rule(
                "g",
                Then::Goal {
                    text: "Draft a short note about this".into(),
                },
            ),
        )
        .unwrap();
        on(&c, "g");
        let fx = Rec::default();
        // Goals switch off: never runs.
        let h = handle(&env(&s, &c, NOW), &mail("m1", "a@example.com"), &fx);
        assert_eq!(h.rules[0].1, "goals-off");
        assert!(fx.goals.borrow().is_empty());
        let mut e = env(&s, &c, NOW + 10);
        e.goals_on = true;
        let h = handle(&e, &mail("m2", "a@example.com"), &fx);
        assert_eq!(h.rules[0].1, "goal");
        let goal = fx.goals.borrow()[0].clone();
        assert!(
            goal.starts_with("Draft a short note about this\n\nUse this text as context:\n"),
            "{goal}"
        );
        assert!(
            goal.contains("sender: a@example.com") && !goal.contains("contract"),
            "{goal}"
        );
        // The goal counts as quoted text, and as a standing task: a hard stop is refused.
        assert!(crate::goal_runner::carries_quoted_text(&goal));
        let mut gate = crate::goal_runner::ConfirmationGate {
            quoted: crate::goal_runner::carries_quoted_text(&goal),
            scheduled: true,
            level: Some(crate::autonomy::Level::Act),
            ..Default::default()
        };
        for (tool, action) in [
            ("terminal", "sudo pacman -S something"),
            ("terminal", "rm -rf /tmp/example"),
            ("windows.mail", "send"),
        ] {
            let r = gate.check_or_record_with_stop(tool, action, None, None);
            assert!(r.is_err(), "{tool} {action} must not run unattended");
        }
    }

    #[test]
    fn the_why_line_names_the_rule_the_source_and_the_trigger() {
        let mut r = rule("big-bills", Then::Tell);
        r.when.kind = "bill".into();
        r.when.tests = vec![Test {
            field: "amount".into(),
            op: Op::AtLeast,
            value: "100".into(),
        }];
        let w = r.why_line();
        assert!(
            w.starts_with("because big-bills: when mail bill and amount is at least 100"),
            "{w}"
        );
        assert!(w.ends_with("FRIDAY will tell you"), "{w}");
    }

    #[test]
    fn the_events_list_shows_what_matched_with_masked_summaries() {
        let (s, c) = dirs("events");
        add_rule(&c, rule("t", Then::Tell)).unwrap();
        let fx = Rec::default();
        handle(&env(&s, &c, NOW), &mail("m1", "a@example.com"), &fx);
        let text = events_report(&s, 20);
        assert!(
            text.contains("mail needs-you") && text.contains("t=card"),
            "{text}"
        );
        assert!(!text.contains("m1"), "keys are not shown");
    }

    // -- how old an event is: stale ones are dropped, the age is shown

    fn on_rule(c: &Path, mut r: Rule, source: &str, kind: &str) -> String {
        r.when = When {
            source: source.into(),
            kind: kind.into(),
            tests: vec![],
        };
        let id = r.id.clone();
        add_rule(c, r).unwrap();
        on(c, &id);
        id
    }

    fn event_of(source: &str, kind: &str, key: &str, at: i64) -> Event {
        let f = match (source, kind) {
            ("calendar", _) => fields(&[("minutes", Value::Num(5))]),
            ("forge", _) => fields(&[
                ("repo", Value::Text("example-org/demo".into())),
                ("number", Value::Num(3)),
            ]),
            ("files", _) => fields(&[("folder", Value::Text("downloads".into()))]),
            ("system", "unit-failed") => fields(&[("unit", Value::Text("foo.service".into()))]),
            _ => fields(&[]),
        };
        Event::new(source, kind, key, "Something happened", at, f).unwrap()
    }

    #[test]
    fn an_event_older_than_its_sources_limit_is_dropped_and_the_limits_are_per_source() {
        assert_eq!(
            [
                default_max_age("calendar"),
                default_max_age("mail"),
                default_max_age("forge"),
                default_max_age("files"),
                default_max_age("system")
            ],
            [15 * 60, 24 * 3600, 2 * 3600, 10 * 60, 10 * 60]
        );
        for (source, kind, limit) in [
            ("calendar", "starts-soon", 15 * 60),
            ("mail", "needs-you", 24 * 3600),
            ("forge", "review-requested", 2 * 3600),
            ("files", "new-file", 10 * 60),
            ("system", "unit-failed", 10 * 60),
        ] {
            let (s, c) = dirs(&format!("stale-{source}"));
            let id = on_rule(&c, rule("r", Then::Tell), source, kind);
            let fx = Rec::default();
            let seen = NOW;
            // exactly at the limit it still acts; one second over it is dropped
            let fresh = handle(
                &env(&s, &c, seen + limit),
                &event_of(source, kind, "fresh", seen),
                &fx,
            );
            assert_eq!(
                fresh.rules,
                vec![(id.clone(), "told".to_string())],
                "{source}"
            );
            let old = handle(
                &env(&s, &c, seen + limit + 1),
                &event_of(source, kind, "old", seen),
                &fx,
            );
            assert_eq!(
                old.rules,
                vec![(id.clone(), "stale".to_string())],
                "{source}"
            );
            assert_eq!(old.gate, Some("stale"));
            assert_eq!(
                fx.tells.borrow().len(),
                1,
                "{source}: only the fresh one told"
            );
        }
    }

    #[test]
    fn a_rule_can_set_its_own_limit_and_the_drop_is_a_line_in_the_events_list() {
        let (s, c) = dirs("stale-rule");
        let mut strict = rule("strict", Then::Tell);
        strict.max_age_secs = 30 * 60;
        let mut loose = rule("loose", Then::Tell);
        loose.max_age_secs = 3 * 24 * 3600;
        let plain = rule("plain", Then::Tell);
        for r in [strict, loose, plain] {
            let id = r.id.clone();
            add_rule(&c, r).unwrap();
            on(&c, &id);
        }
        let fx = Rec::default();
        // an hour old: the strict rule drops it, the others (default 24h, 3d) act
        let h = handle(
            &env(&s, &c, NOW + 3600),
            &mail_at("m1", "a@example.com", NOW),
            &fx,
        );
        let word = |id: &str| h.rules.iter().find(|(i, _)| i == id).unwrap().1.clone();
        assert_eq!(
            (word("strict"), word("loose"), word("plain")),
            ("stale".into(), "told".into(), "told".into())
        );
        assert_eq!(
            h.gate, None,
            "some rule acted, so the event was not dropped"
        );
        // 2 days old: only the loose rule acts; with none left it is one line in the events list
        let h = handle(
            &env(&s, &c, NOW + 2 * 86_400),
            &mail_at("m2", "a@example.com", NOW),
            &fx,
        );
        assert_eq!(h.rules.iter().filter(|(_, w)| w == "told").count(), 1);
        let (s2, c2) = dirs("stale-line");
        let id = on_rule(&c2, rule("only", Then::Tell), "mail", "needs-you");
        let h = handle(
            &env(&s2, &c2, NOW + 3 * 3600 + 7 * 60),
            &mail_at("m3", "a@example.com", NOW + 7 * 60 - 7 * 60),
            &fx,
        );
        assert_eq!(
            h.rules,
            vec![(id.clone(), "told".into())],
            "3h is fresh for mail"
        );
        let mut cal = rule("cal", Then::Tell);
        cal.max_age_secs = 0;
        let cid = on_rule(&c2, cal, "calendar", "starts-soon");
        let h = handle(
            &env(&s2, &c2, NOW + 3 * 3600),
            &event_of("calendar", "starts-soon", "c1", NOW),
            &fx,
        );
        assert_eq!(h.rules, vec![(cid, "stale".into())]);
        let text = events_report(&s2, 20);
        assert!(
            text.contains("calendar starts-soon") && text.contains("(dropped: stale, 3h old)"),
            "{text}"
        );
        // a bad limit is refused
        for bad in [1, 59, 31 * 86_400] {
            let mut r = rule("b", Then::Tell);
            r.max_age_secs = bad;
            assert!(r.validate().unwrap_err().contains("maximum age"), "{bad}");
        }
    }

    #[test]
    fn the_source_saw_it_time_is_what_age_is_counted_from_and_never_after_the_event() {
        let (s, c) = dirs("observed");
        let id = on_rule(&c, rule("cal", Then::Tell), "calendar", "starts-soon");
        let fx = Rec::default();
        // made now, but the source saw the fact 20 minutes earlier: already stale for a calendar rule
        let ev = event_of("calendar", "starts-soon", "c", NOW)
            .observed(NOW - 20 * 60)
            .unwrap();
        assert_eq!(ev.observed_at(), NOW - 20 * 60);
        let h = handle(&env(&s, &c, NOW), &ev, &fx);
        assert_eq!(h.rules, vec![(id, "stale".into())]);
        // not after the event, not zero
        assert!(event_of("calendar", "starts-soon", "d", NOW)
            .observed(NOW + 1)
            .is_err());
        assert!(event_of("calendar", "starts-soon", "d", NOW)
            .observed(0)
            .is_err());
        // on the wire: missing means ts; present is checked
        let json = |extra: &str| {
            format!(
                r#"{{"source":"calendar","kind":"starts-soon","key":"e1","summary":"s","ts":{NOW},"fields":{{"minutes":5}}{extra}}}"#
            )
        };
        assert_eq!(Event::from_json(&json("")).unwrap().observed_at(), NOW);
        let at = NOW - 60;
        let seen = Event::from_json(&json(&format!(r#","observed_at":{at}"#))).unwrap();
        assert_eq!(seen.observed_at(), at);
        assert!(Event::from_json(&json(&format!(r#","observed_at":{}"#, NOW + 5))).is_err());
        // it survives the spool round trip
        let line = serde_json::to_string(&seen).unwrap();
        assert_eq!(Event::from_json(&line).unwrap().observed_at(), at);
    }

    #[test]
    fn an_event_held_in_quiet_for_too_long_is_stale_when_it_is_let_go() {
        let (s, c) = dirs("held-stale");
        let id = on_rule(&c, rule("cal", Then::Tell), "calendar", "starts-soon");
        let fx = Rec::default();
        std::fs::write(crate::shell_state::quiet_flag_in(&s), "").unwrap();
        let ev = event_of("calendar", "starts-soon", "c", NOW);
        assert_eq!(handle(&env(&s, &c, NOW), &ev, &fx).gate, Some("held"));
        std::fs::remove_file(crate::shell_state::quiet_flag_in(&s)).unwrap();
        // the quiet ends two hours later: the "starts in 5 minutes" card is not told
        flush(&env(&s, &c, NOW + 2 * 3600), &fx);
        assert!(fx.tells.borrow().is_empty());
        let why = decisions_report(&s, &id, 5);
        assert!(
            why.contains("quiet-delayed") && why.contains("stale (2h old)"),
            "{why}"
        );
    }

    #[test]
    fn the_age_is_in_the_notice_the_card_and_the_ledger_when_over_a_minute() {
        let (s, c) = dirs("age-shown");
        add_rule(&c, rule("suggest", Then::Tell)).unwrap();
        let fx = Rec::default();
        // a card for an event 5 minutes old
        handle(
            &env(&s, &c, NOW + 300),
            &mail_at("a", "a@example.com", NOW),
            &fx,
        );
        let card = fx.cards.borrow()[0].clone();
        assert!(card.contains("(The event is 5m old.)"), "{card}");
        // a notice for one 2 hours old, and one that is fresh
        on(&c, "suggest");
        update_rules(&c, |r| {
            r[0].paused_until = 0;
            Ok(())
        })
        .unwrap();
        handle(
            &env(&s, &c, NOW + 7200),
            &mail_at("b", "a@example.com", NOW),
            &fx,
        );
        handle(
            &env(&s, &c, NOW + 7200),
            &mail_at("c", "a@example.com", NOW + 7200 - 30),
            &fx,
        );
        let tells = fx.tells.borrow().clone();
        assert!(
            tells[0].contains("Please review the contract, 2h old ("),
            "{}",
            tells[0]
        );
        assert!(
            tells[1].contains("Please review the contract (") && !tells[1].contains("old"),
            "{}",
            tells[1]
        );
        let log = std::fs::read_to_string(s.join("actions.jsonl")).unwrap();
        assert!(
            log.contains("told you (event 2h old)") && log.contains("\"age_secs\":7200"),
            "{log}"
        );
        assert_eq!(
            log.matches("age_secs").count(),
            2,
            "the card and the 2h notice only: {log}"
        );
    }

    // -- why: the last decisions with their reasons

    #[test]
    fn why_prints_the_last_five_decisions_with_their_reasons() {
        let (s, c) = dirs("why");
        let mut r = rule("w", Then::Tell);
        r.cooldown_secs = 3600;
        r.daily_cap = 2;
        add_rule(&c, r).unwrap();
        let fx = Rec::default();
        let ev = |k: &str, t: i64| mail_at(k, "a@example.com", t);
        handle(&env(&s, &c, NOW), &ev("e1", NOW), &fx); // card
        update_rules(&c, |r| {
            r[0].paused_until = 0;
            Ok(())
        })
        .unwrap();
        on(&c, "w");
        handle(&env(&s, &c, NOW + 10), &ev("e2", NOW + 10), &fx); // told
        handle(&env(&s, &c, NOW + 20), &ev("e2", NOW + 20), &fx); // deduped
        handle(&env(&s, &c, NOW + 30), &ev("e3", NOW + 30), &fx); // cooled down
        handle(&env(&s, &c, NOW + 4000), &ev("e4", NOW + 4000), &fx); // told
        handle(&env(&s, &c, NOW + 8000), &ev("e5", NOW + 8000), &fx); // capped (2 a day)
        std::fs::write(crate::shell_state::quiet_flag_in(&s), "").unwrap();
        handle(&env(&s, &c, NOW + 8100), &ev("e6", NOW + 8100), &fx); // quiet-delayed
        std::fs::remove_file(crate::shell_state::quiet_flag_in(&s)).unwrap();
        let mut p = env(&s, &c, NOW + 8200);
        p.private = true;
        handle(&p, &ev("e7", NOW + 8200), &fx); // private
        handle(
            &env(&s, &c, NOW + 8200 + 25 * 3600),
            &ev("e8", NOW + 8200),
            &fx,
        ); // stale (25h old mail: the engine says 1d)
        let all: Vec<String> = decisions_report(&s, "w", 20)
            .lines()
            .map(|l| l.split("  ").last().unwrap().to_string())
            .collect();
        let want = [
            "mail needs-you: matched (card)",
            "mail needs-you: matched (told)",
            "mail needs-you: deduped",
            "mail needs-you: cooled down",
            "mail needs-you: matched (told)",
            "mail needs-you: capped (daily-cap)",
            "mail needs-you: quiet-delayed",
            "an event: private",
            "mail needs-you: stale (1d old)",
        ];
        // the held e6 is let go when the quiet ends, with the next event
        assert!(want.iter().all(|w| all.iter().any(|l| l == w)), "{all:#?}");
        // the last five only, newest last
        let five = decisions_report(&s, "w", 5);
        assert_eq!(five.lines().count(), 5, "{five}");
        assert!(
            five.lines().last().unwrap().contains("stale (1d old)"),
            "{five}"
        );
        // private mode kept no event kind or key
        let log = std::fs::read_to_string(s.join(DECISIONS_LOG)).unwrap();
        let private = log.lines().find(|l| l.contains("\"private\"")).unwrap();
        assert!(
            !private.contains("mail") && !private.contains("e7"),
            "{private}"
        );
        // another rule's history is separate, and an unknown one is empty
        assert!(decisions_report(&s, "nobody", 5).starts_with("No decisions yet"));
    }
}
