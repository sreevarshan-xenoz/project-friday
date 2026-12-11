//! Modes and attention (switch: `modes`, off until you turn it on;
//! `docs/roadmap/vnext.md` N3).
//!
//! A mode (`focus`, `create`, `learn`, `care`) is a saved workspace to open
//! (the existing `friday workspace`, optional) and an attention policy: for
//! each kind of notice FRIDAY already has, one of `now`, `brief` (a line in
//! the next morning digest) or `drop`. [`decide`] is the one place that says
//! which; the interruption budget's [`crate::interrupt_budget::allow_for`]
//! asks it for every proactive notice, and the calendar heads-up and a
//! finished mission ask it directly, so there is no second path.
//!
//! Never deferrable, whatever a mode says: approvals and hard stops, `friday
//! panic`, private-mode notices, agent holds, things you asked for and
//! anything a caller tags critical (these never reach [`decide`]: the budget
//! returns `true` for them first, and [`Kind::Approval`] is always `now`).
//! While a call, the quiet contract or a calendar event is on, every other
//! `now` becomes `brief` (the calendar heads-up itself is exempt from this
//! wait: late, it is useless). The morning digest card is the brief's own
//! delivery and is not gated here.
//!
//! What is kept is counts only: a line with the time, the mode and the kind
//! of notice, never its text. `friday mode status` says "held 4, dropped 2
//! today"; the digest gets one short section, "focus held 5: 3 reflex, 2
//! mail", once. With the switch off, or no mode on, nothing here changes
//! anything.

use std::collections::BTreeMap;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

pub const FEATURE: &str = "modes";
/// The four modes (creation, learning, focus, system care), as short words.
pub const MODES: [&str; 4] = ["focus", "create", "learn", "care"];

/// In the state folder: the active mode's name (absent: none).
const ACTIVE_FILE: &str = "mode-active";
/// In the config folder: the person's changes to the built-in modes.
const CONFIG_FILE: &str = "modes.json";
/// In the state folder: one line per held or dropped notice.
const LOG_FILE: &str = "attention-log.jsonl";
/// In the state folder: the time up to which the digest has said what was held.
const BRIEFED_FILE: &str = "attention-briefed";
const KEEP_SECS: i64 = 7 * 86_400;
const LOG_MAX: usize = 1000;
/// The digest says what was held over this long at most.
const BRIEF_SECS: i64 = 3 * 86_400;

static LOG_LOCK: Mutex<()> = Mutex::new(());

/// The kinds of notice FRIDAY already has.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    /// Approval cards and hard stops, panic, private mode: always now.
    Approval,
    /// Reflex cards and offers, decision cards, earned-trust offers.
    Reflex,
    /// Mail the triage called "needs you" (a reflex event from the mail source).
    Mail,
    /// The meeting heads-up and reflex events from the calendar.
    Calendar,
    /// A coding agent or standing task that stalled, a mission that finished,
    /// a spoken run summary.
    Agent,
    /// System and failure alerts (a failed unit, a crash).
    Alert,
    /// "FRIDAY did this" notices.
    Told,
    /// Companion chatter.
    Pet,
}

impl Kind {
    /// Every kind a mode can set (not `Approval`).
    pub const SETTABLE: [Kind; 7] = [
        Kind::Reflex,
        Kind::Mail,
        Kind::Calendar,
        Kind::Agent,
        Kind::Alert,
        Kind::Told,
        Kind::Pet,
    ];

    pub fn word(self) -> &'static str {
        match self {
            Kind::Approval => "approval",
            Kind::Reflex => "reflex",
            Kind::Mail => "mail",
            Kind::Calendar => "calendar",
            Kind::Agent => "agent",
            Kind::Alert => "alert",
            Kind::Told => "told",
            Kind::Pet => "pet",
        }
    }

    pub fn parse(s: &str) -> Option<Kind> {
        [Kind::Approval]
            .into_iter()
            .chain(Kind::SETTABLE)
            .find(|k| k.word() == s)
    }

    /// Whether a call or a meeting makes this kind wait. The calendar's own
    /// heads-up is for the meeting about to start: held until after it, it is
    /// useless.
    fn waits(self) -> bool {
        !matches!(self, Kind::Approval | Kind::Calendar)
    }
}

/// What to do with one notice.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Act {
    Now,
    Brief,
    Drop,
}

impl Act {
    pub fn word(self) -> &'static str {
        match self {
            Act::Now => "now",
            Act::Brief => "brief",
            Act::Drop => "drop",
        }
    }

    pub fn parse(s: &str) -> Option<Act> {
        [Act::Now, Act::Brief, Act::Drop]
            .into_iter()
            .find(|a| a.word() == s)
    }
}

/// Whether the person can be interrupted: free, or on a call or in a meeting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Presence {
    Free,
    Wait,
}

/// A mode: its name, the workspace it opens, and what it does with each kind.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mode {
    pub name: String,
    pub workspace: Option<String>,
    acts: BTreeMap<Kind, Act>,
}

impl Mode {
    pub fn act(&self, kind: Kind) -> Act {
        if kind == Kind::Approval {
            return Act::Now;
        }
        self.acts.get(&kind).copied().unwrap_or(Act::Now)
    }
}

/// The built-in policy, in the order of [`Kind::SETTABLE`]: reflex, mail,
/// calendar, agent, alert, told, pet.
fn builtin(name: &str) -> Option<[Act; 7]> {
    use Act::{Brief, Drop, Now};
    Some(match name {
        "focus" => [Brief, Brief, Now, Brief, Now, Brief, Drop],
        "create" => [Brief, Brief, Now, Now, Now, Brief, Drop],
        "learn" => [Brief, Brief, Now, Brief, Now, Brief, Now],
        "care" => [Now, Brief, Now, Now, Now, Now, Drop],
        _ => return None,
    })
}

/// What the person changed in a built-in mode (`modes.json`).
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
struct Changes {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    workspace: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    policy: BTreeMap<String, String>,
}

fn load_changes(config_dir: &Path) -> BTreeMap<String, Changes> {
    std::fs::read(config_dir.join(CONFIG_FILE))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

/// A mode by name: the built-in policy with the person's changes on top. A
/// change that names an unknown kind or act, or `approval`, is ignored.
pub fn load_mode(config_dir: &Path, name: &str) -> Option<Mode> {
    let base = builtin(name)?;
    let mut acts: BTreeMap<Kind, Act> = Kind::SETTABLE.into_iter().zip(base).collect();
    let mut workspace = None;
    if let Some(c) = load_changes(config_dir).remove(name) {
        workspace = c.workspace.filter(|w| !w.trim().is_empty());
        for (k, a) in &c.policy {
            if let (Some(k), Some(a)) = (Kind::parse(k), Act::parse(a)) {
                if k != Kind::Approval {
                    acts.insert(k, a);
                }
            }
        }
    }
    Some(Mode {
        name: name.to_string(),
        workspace,
        acts,
    })
}

/// The one decision. `Approval` is always `now`; a `now` becomes `brief`
/// while the person is on a call or in a meeting, except for the calendar's
/// own heads-up.
pub fn decide(kind: Kind, mode: &Mode, presence: Presence) -> Act {
    let act = mode.act(kind);
    if act == Act::Now && presence == Presence::Wait && kind.waits() {
        Act::Brief
    } else {
        act
    }
}

/// The attention kind of an interruption-budget kind; `None` for the digest
/// card (the brief's own delivery) and kinds this does not know.
pub fn kind_of(budget_kind: &str) -> Option<Kind> {
    match budget_kind {
        "reflex" | "routine-offer" | "decision-card" | "earned-trust" => Some(Kind::Reflex),
        "stall" | "voice-done" | "voice-progress" => Some(Kind::Agent),
        "unit-watch" | "crash-watch" => Some(Kind::Alert),
        "tell" => Some(Kind::Told),
        "pet" => Some(Kind::Pet),
        _ => None,
    }
}

// ---- the active mode ---------------------------------------------------------

/// The active mode's name, if one is on.
pub fn active(state_dir: &Path) -> Option<String> {
    let t = std::fs::read_to_string(state_dir.join(ACTIVE_FILE)).ok()?;
    let t = t.trim();
    MODES.contains(&t).then(|| t.to_string())
}

fn set_active(state_dir: &Path, name: Option<&str>) -> std::io::Result<()> {
    let path = state_dir.join(ACTIVE_FILE);
    match name {
        Some(n) => {
            std::fs::create_dir_all(state_dir)?;
            std::fs::write(path, format!("{n}\n"))
        }
        None => match std::fs::remove_file(path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        },
    }
}

// ---- the gate ----------------------------------------------------------------

/// Whether a call, the quiet contract or a calendar event is on right now.
fn waiting_now(state_dir: &Path, now: i64) -> bool {
    if crate::presence::hold_reason(state_dir, now).is_some() {
        return true;
    }
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_default();
    crate::features::on("calendar") && meeting_now(&crate::features::config_dir(), &home, now)
}

/// Whether a timed event on the person's calendar files is going on, or
/// starts within the minute. An all-day event is not a meeting.
fn meeting_now(config_dir: &Path, home: &Path, now: i64) -> bool {
    use chrono::TimeZone as _;
    let Some(t) = chrono::Local.timestamp_opt(now, 0).earliest() else {
        return false;
    };
    let from = t.naive_local();
    crate::calendar::load_in(config_dir, home, from, from + chrono::Duration::minutes(1))
        .iter()
        .any(|e| !e.all_day)
}

/// Whether a notice of `kind` may go ahead now. A `brief` or a `drop` is
/// counted (the kind only) and returns `false`. Always `true` while the
/// switch is off or no mode is on.
pub fn admit(state_dir: &Path, kind: Kind, now: i64) -> bool {
    gate(state_dir, kind, now, true)
}

/// [`admit`] without counting, for a check that may be asked again.
pub fn would_admit(state_dir: &Path, kind: Kind, now: i64) -> bool {
    gate(state_dir, kind, now, false)
}

fn gate(state_dir: &Path, kind: Kind, now: i64, record_it: bool) -> bool {
    gate_in(
        state_dir,
        &crate::features::config_dir(),
        crate::features::opt_in_on(FEATURE),
        kind,
        now,
        record_it,
        &|| waiting_now(state_dir, now),
    )
}

fn gate_in(
    state_dir: &Path,
    config_dir: &Path,
    on: bool,
    kind: Kind,
    now: i64,
    record_it: bool,
    wait: &dyn Fn() -> bool,
) -> bool {
    if !on || kind == Kind::Approval {
        return true;
    }
    let Some(name) = active(state_dir) else {
        return true;
    };
    let Some(mode) = load_mode(config_dir, &name) else {
        return true;
    };
    let presence = if wait() {
        Presence::Wait
    } else {
        Presence::Free
    };
    let act = decide(kind, &mode, presence);
    if act != Act::Now && record_it {
        record(state_dir, &name, kind, act, now);
    }
    act == Act::Now
}

// ---- the counts --------------------------------------------------------------

#[derive(Debug, Serialize, Deserialize)]
struct Line {
    ts: i64,
    mode: String,
    kind: String,
    act: String,
}

fn lines(state_dir: &Path) -> Vec<Line> {
    std::fs::read_to_string(state_dir.join(LOG_FILE))
        .unwrap_or_default()
        .lines()
        .filter_map(|l| serde_json::from_str(l).ok())
        .collect()
}

fn record(state_dir: &Path, mode: &str, kind: Kind, act: Act, now: i64) {
    let _g = LOG_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut all = lines(state_dir);
    all.retain(|l| now - l.ts < KEEP_SECS);
    all.push(Line {
        ts: now,
        mode: mode.to_string(),
        kind: kind.word().to_string(),
        act: act.word().to_string(),
    });
    let skip = all.len().saturating_sub(LOG_MAX);
    let text: String = all[skip..]
        .iter()
        .filter_map(|l| serde_json::to_string(l).ok())
        .map(|l| l + "\n")
        .collect();
    let _ = std::fs::create_dir_all(state_dir);
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut opts, 0o600);
    if let Ok(mut f) = opts.open(state_dir.join(LOG_FILE)) {
        let _ = f.write_all(text.as_bytes());
    }
}

/// `(held, dropped)` on the local day of `now`.
pub fn today(state_dir: &Path, now: i64) -> (usize, usize) {
    let day = crate::digest::day_of(now);
    let mine = |act: &str| {
        lines(state_dir)
            .iter()
            .filter(|l| l.act == act && crate::digest::day_of(l.ts) == day)
            .count()
    };
    (mine("brief"), mine("drop"))
}

fn briefed_until(state_dir: &Path) -> i64 {
    std::fs::read_to_string(state_dir.join(BRIEFED_FILE))
        .ok()
        .and_then(|t| t.trim().parse().ok())
        .unwrap_or(0)
}

/// The digest says what was held since it last did: `(how many, one line per
/// mode)`, kinds and counts only.
pub fn brief_lines(state_dir: &Path, now: i64) -> (usize, Vec<String>) {
    let since = briefed_until(state_dir).max(now - BRIEF_SECS);
    let mut by_mode: BTreeMap<String, BTreeMap<String, usize>> = BTreeMap::new();
    let mut total = 0;
    for l in lines(state_dir) {
        if l.act == "brief" && l.ts > since {
            *by_mode
                .entry(l.mode)
                .or_default()
                .entry(l.kind)
                .or_default() += 1;
            total += 1;
        }
    }
    let out = by_mode
        .into_iter()
        .map(|(mode, kinds)| {
            let n: usize = kinds.values().sum();
            let parts: Vec<String> = kinds.iter().map(|(k, c)| format!("{c} {k}")).collect();
            format!("{mode} held {n}: {}", parts.join(", "))
        })
        .collect();
    (total, out)
}

/// The digest was shown (or the day was empty): what it said is not said again.
pub fn mark_briefed(state_dir: &Path, now: i64) {
    // Nothing was ever held: no file is made (with modes off, nothing changes).
    if !state_dir.join(LOG_FILE).exists() {
        return;
    }
    let _ = std::fs::write(state_dir.join(BRIEFED_FILE), now.to_string());
}

// ---- friday mode -------------------------------------------------------------

const USAGE: &str = "usage: friday mode [status | list | off | focus | create | learn | care | set <mode> <kind> now|brief|drop | workspace <mode> <name>|none]";
const NEEDS_PERSON: &str =
    "Changing a mode is for you at a terminal, not an agent, a mission, a standing task or a pipe.";

fn policy_line(mode: &Mode) -> String {
    Kind::SETTABLE
        .iter()
        .map(|k| format!("{} {}", k.word(), mode.act(*k).word()))
        .collect::<Vec<_>>()
        .join(" · ")
}

fn status(state_dir: &Path, config_dir: &Path, now: i64) -> String {
    if !crate::features::opt_in_on_in_dir(config_dir, FEATURE) {
        return "Modes are off (friday feature modes on). Nothing changes while they are off."
            .into();
    }
    let Some(name) = active(state_dir) else {
        return "Mode: none. Pick one: friday mode focus | create | learn | care (friday mode list shows what each does).".into();
    };
    let (held, dropped) = today(state_dir, now);
    let mut out = format!("Mode: {name}. Held {held}, dropped {dropped} today.");
    if let Some(w) = load_mode(config_dir, &name).and_then(|m| m.workspace) {
        out.push_str(&format!(" Workspace: {w}."));
    }
    if held > 0 && !crate::features::opt_in_on_in_dir(config_dir, crate::digest::FEATURE) {
        out.push_str(" Held notices go in the morning digest: friday digest on.");
    }
    out
}

fn list(state_dir: &Path, config_dir: &Path) -> String {
    let on = active(state_dir);
    let mut out: Vec<String> = MODES
        .iter()
        .filter_map(|n| load_mode(config_dir, n))
        .map(|m| {
            let tag = if on.as_deref() == Some(m.name.as_str()) {
                " (on)"
            } else {
                ""
            };
            let ws = m
                .workspace
                .as_deref()
                .map_or(String::new(), |w| format!("  opens: {w}"));
            format!("{}{tag}{ws}\n  {}", m.name, policy_line(&m))
        })
        .collect();
    out.push(
        "Approvals, hard stops, friday panic and private mode always come through. A call or a meeting makes the rest wait (brief). Change one: friday mode set <mode> <kind> now|brief|drop".into(),
    );
    out.join("\n")
}

fn write_changes(config_dir: &Path, all: &BTreeMap<String, Changes>) -> Result<(), String> {
    std::fs::create_dir_all(config_dir).map_err(|e| e.to_string())?;
    let path = config_dir.join(CONFIG_FILE);
    let tmp = path.with_extension("json.tmp");
    let data = serde_json::to_vec_pretty(all).map_err(|e| e.to_string())?;
    std::fs::write(&tmp, data).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &path).map_err(|e| e.to_string())
}

/// The workspace a mode opens, if it has one.
pub fn workspace_of(config_dir: &Path, name: &str) -> Option<String> {
    load_mode(config_dir, name)?.workspace
}

/// Runs one `friday mode ...` command (`args` is what follows `mode`).
/// `person` says a change may go through (a person at a terminal).
pub fn cli(
    state_dir: &Path,
    config_dir: &Path,
    now: i64,
    args: &[String],
    person: bool,
) -> Result<String, String> {
    let a: Vec<&str> = args.iter().map(String::as_str).collect();
    match a.as_slice() {
        [] | ["status"] => Ok(status(state_dir, config_dir, now)),
        ["list"] => Ok(list(state_dir, config_dir)),
        ["off"] => {
            set_active(state_dir, None).map_err(|e| e.to_string())?;
            Ok("Mode off. Notices work as they did.".into())
        }
        [name] if MODES.contains(name) => {
            if !crate::features::opt_in_on_in_dir(config_dir, FEATURE) {
                return Err("Modes are off (friday feature modes on).".into());
            }
            set_active(state_dir, Some(name)).map_err(|e| e.to_string())?;
            let mode = load_mode(config_dir, name).ok_or("unknown mode")?;
            Ok(format!("Mode {name}: {}", policy_line(&mode)))
        }
        ["set", mode, kind, act] => {
            if !person {
                return Err(NEEDS_PERSON.into());
            }
            if !MODES.contains(mode) {
                return Err(USAGE.into());
            }
            let k = Kind::parse(kind).ok_or_else(|| USAGE.to_string())?;
            if k == Kind::Approval {
                return Err(
                    "Approvals and hard stops always come through now; they can't be changed."
                        .into(),
                );
            }
            let act = Act::parse(act).ok_or_else(|| USAGE.to_string())?;
            let mut all = load_changes(config_dir);
            all.entry(mode.to_string())
                .or_default()
                .policy
                .insert(k.word().to_string(), act.word().to_string());
            write_changes(config_dir, &all)?;
            Ok(format!("In {mode}, {} is now {}.", k.word(), act.word()))
        }
        ["workspace", mode, rest @ ..] if !rest.is_empty() => {
            if !person {
                return Err(NEEDS_PERSON.into());
            }
            if !MODES.contains(mode) {
                return Err(USAGE.into());
            }
            let name = rest.join(" ");
            let mut all = load_changes(config_dir);
            let c = all.entry(mode.to_string()).or_default();
            if name == "none" {
                c.workspace = None;
                write_changes(config_dir, &all)?;
                Ok(format!("{mode} opens no workspace."))
            } else {
                c.workspace = Some(name.clone());
                write_changes(config_dir, &all)?;
                Ok(format!(
                    "{mode} opens the workspace \"{name}\" (save it first: friday workspace save {name})."
                ))
            }
        }
        _ => Err(USAGE.into()),
    }
}

#[cfg(test)]
mod tests;
