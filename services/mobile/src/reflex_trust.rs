//! Trust for reflexes (switch: `reflexes`; `docs/roadmap/proactive.md`): how a
//! reflex earns its place, and how it is cut back, with evidence and without
//! the person having to remember anything.
//!
//! - **Shadow mode.** A rule in state `shadow` never acts and never shows a
//!   card. Each time it would have reacted it writes one line in its own log
//!   (`reflex-shadow/<id>.jsonl` in the state folder): what it would have done,
//!   and because of which kind of event (and its key). When the period ends
//!   ONE card says "In 7 days <rule> would have told you 4 times. Turn it on?"
//!   and only the person's yes (or `friday reflex enable`) moves it out;
//!   not now is another week of watching. What the person did on their own is
//!   noted only where it can be seen from what is already on the computer:
//!   for a files rule, that the file is no longer in its folder. Mail replies
//!   and archives, the calendar, the forge and the system watchers leave
//!   nothing cheap to look at, so those lines say nothing about what you did.
//! - **Stats and the landfill review.** `friday reflex stats` is the counters
//!   as a table. Once every 30 days one card lists the rules that have not
//!   earned their place (no reaction in 60 days, accepted under 30% of the
//!   answers over at least 5 reactions, or undone twice) and asks: remove,
//!   keep, or never ask about these. Nothing is removed without the yes.
//! - **Leases.** Every temporary state has an end that is written down: a rule
//!   paused for a while (`paused_until`), a shadow period (`shadow_until`), a
//!   quiet that lasts a while (`friday quiet for 2h`, the end is the flag
//!   file's content). [`tick`] restores what has ended and says so in the action
//!   log; `friday reflex pauses` lists what is running with the time left.
//!
//! The daemon runs [`tick`] on one timer to the nearest date in [`tick`]'s
//! answer (nothing polls; a card that is held back by quiet, private mode,
//! the budget or a call is tried again half an hour later). The clock is
//! always passed in.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::reflex::{
    self, age_text, ledger_note, load_rules, update_rules, Effects, Env, Event, Rule, State, Then,
};

/// A shadow period lasts this long unless the person says otherwise.
pub const SHADOW_DAYS: i64 = 7;
pub const SHADOW_MAX_DAYS: i64 = 90;
/// The longest `friday reflex pause` and `friday quiet for`.
pub const LEASE_MAX_SECS: i64 = 90 * 86_400;
/// The landfill review comes this often.
pub const LANDFILL_EVERY: i64 = 30 * 86_400;
/// A rule that has not reacted for this long (and is at least this old) is listed.
pub const LANDFILL_IDLE: i64 = 60 * 86_400;
/// The accept rate counts from this many reactions.
pub const LANDFILL_MIN_FIRES: u32 = 5;
pub const LANDFILL_MAX_ACCEPT_PCT: u32 = 30;
pub const LANDFILL_UNDONE: u32 = 2;
/// "Keep" leaves a rule off the next reviews for this long.
pub const LANDFILL_KEEP_SECS: i64 = 90 * 86_400;
/// A card that could not be shown (quiet, private mode, the budget) is tried again after this.
pub const BLOCKED_RETRY_SECS: i64 = 30 * 60;
const SHADOW_LOG_MAX: usize = 500;

// ---- shadow mode ------------------------------------------------------------

fn shadow_path(state_dir: &Path, id: &str) -> PathBuf {
    state_dir.join("reflex-shadow").join(format!("{id}.jsonl"))
}

/// One "would have" line of a shadow log.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Would {
    at: i64,
    /// `source kind`, like `mail needs-you`.
    event: String,
    key: String,
    /// What it would have done: "told you", "prepared it (hook)", "started a goal".
    would: String,
    #[serde(default)]
    age: i64,
    /// For a files rule: the folder's id and the file's name, when the file was
    /// there at the time, so a later look can see that you moved it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    watch: Option<(String, String)>,
}

/// The log: when the period began, and the lines.
fn read_shadow(state_dir: &Path, id: &str) -> (Option<i64>, Vec<Would>) {
    let text = std::fs::read_to_string(shadow_path(state_dir, id)).unwrap_or_default();
    let mut began = None;
    let mut out = Vec::new();
    for v in text
        .lines()
        .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
    {
        if v["t"] == "start" {
            began = v["at"].as_i64();
        } else if let Ok(w) = serde_json::from_value::<Would>(v) {
            out.push(w);
        }
    }
    (began, out)
}

fn write_shadow(state_dir: &Path, id: &str, began: i64, lines: &[Would]) {
    let mut text = serde_json::json!({"t": "start", "at": began}).to_string() + "\n";
    for w in lines {
        text.push_str(&serde_json::to_string(w).unwrap_or_default());
        text.push('\n');
    }
    let _ = reflex::write_atomic(&shadow_path(state_dir, id), text.as_bytes());
}

fn what_it_does(r: &Rule) -> String {
    match &r.then {
        Then::Tell => "told you".into(),
        Then::Prepare { hook } => format!("prepared it ({hook})"),
        Then::Goal { .. } => "started a goal".into(),
    }
}

/// Puts a rule into shadow for `days` (1 to 90). Narrowing, so anyone may. A
/// rule already in shadow keeps its log and gets the new end; a rule that is
/// off or set to never is refused.
pub fn set_shadow(
    config_dir: &Path,
    state_dir: &Path,
    id: &str,
    now: i64,
    days: i64,
) -> Result<String, String> {
    if !(1..=SHADOW_MAX_DAYS).contains(&days) {
        return Err(format!("Shadow lasts 1 to {SHADOW_MAX_DAYS} days."));
    }
    let was_shadow = update_rules(config_dir, |rules| {
        let r = rules
            .iter_mut()
            .find(|r| r.id == id)
            .ok_or_else(|| format!("There is no rule called {id}."))?;
        if matches!(r.state, State::Off | State::Never) {
            return Err(format!(
                "Rule {id} is off (or set to never): friday reflex enable {id} first."
            ));
        }
        let was = r.state == State::Shadow;
        r.state = State::Shadow;
        r.shadow_until = now + days * 86_400;
        r.paused_until = 0;
        r.note.clear();
        Ok(was)
    })?;
    if !was_shadow || read_shadow(state_dir, id).0.is_none() {
        write_shadow(state_dir, id, now, &[]);
    }
    Ok(format!(
        "Rule {id} is in shadow for {days} days: it never acts and never shows a card; each time it would have, it writes a line (friday reflex shadow-report {id}). When the time is up one card asks whether to turn it on."
    ))
}

/// A removed rule's shadow log goes with it.
pub fn forget_shadow(state_dir: &Path, id: &str) {
    let _ = std::fs::remove_file(shadow_path(state_dir, id));
}

/// Starts the shadow log of a rule that was added in shadow.
pub fn start_shadow_log(state_dir: &Path, id: &str, now: i64) {
    write_shadow(state_dir, id, now, &[]);
}

/// What a shadow rule would have done with this event, written down. The same
/// cooldown and daily cap the rule has count here, so the number is the one it
/// would really have had. Returns what it would have done, or the reason it
/// would not have (`cooldown`, `daily-cap`).
pub fn shadow_record(env: &Env, r: &Rule, ev: &Event, age: i64) -> Result<String, &'static str> {
    let (began, mut lines) = read_shadow(env.state_dir, &r.id);
    if let Some(last) = lines.last() {
        if env.now - last.at < r.cooldown_secs {
            return Err("cooldown");
        }
    }
    if lines.iter().filter(|w| env.now - w.at < 86_400).count() >= r.daily_cap as usize {
        return Err("daily-cap");
    }
    let would = what_it_does(r);
    let watch = (ev.source() == "files")
        .then(|| watched_file(env.config_dir, ev))
        .flatten();
    lines.push(Would {
        at: env.now,
        event: format!("{} {}", ev.source(), ev.kind()),
        key: ev.key().to_string(),
        would: would.clone(),
        age,
        watch,
    });
    let excess = lines.len().saturating_sub(SHADOW_LOG_MAX);
    write_shadow(
        env.state_dir,
        &r.id,
        began.unwrap_or(env.now),
        &lines[excess..],
    );
    Ok(would)
}

fn plain_name(n: &str) -> bool {
    !n.is_empty() && n != "." && n != ".." && !n.contains(['/', '\\', '\0'])
}

/// Where a new file is (folder id and name), if it is there now.
fn watched_file(config_dir: &Path, ev: &Event) -> Option<(String, String)> {
    let (Some(reflex::Value::Text(folder)), Some(reflex::Value::Text(name))) =
        (ev.field("folder"), ev.field("name"))
    else {
        return None;
    };
    folder_file(config_dir, folder, name)
        .filter(|p| p.exists())
        .map(|_| (folder.clone(), name.clone()))
}

fn folder_file(config_dir: &Path, folder: &str, name: &str) -> Option<PathBuf> {
    if !plain_name(name) {
        return None;
    }
    crate::reflex_sources::load(config_dir)
        .sources
        .folders
        .iter()
        .find(|f| f.id == folder)
        .map(|f| Path::new(&f.path).join(name))
}

/// What the person did on their own that FRIDAY can see: only that a file the
/// rule would have acted on is no longer in its folder.
fn you_did(config_dir: &Path, w: &Would) -> Option<&'static str> {
    let (folder, name) = w.watch.as_ref()?;
    let path = folder_file(config_dir, folder, name)?;
    (!path.exists()).then_some("you moved or removed the file yourself")
}

fn when_text(t: i64) -> String {
    chrono::DateTime::from_timestamp(t, 0)
        .map(|d| {
            d.with_timezone(&chrono::Local)
                .format("%m-%d %H:%M")
                .to_string()
        })
        .unwrap_or_default()
}

/// `friday reflex shadow-report <id>`: the whole log.
pub fn shadow_report(config_dir: &Path, state_dir: &Path, id: &str) -> Result<String, String> {
    let r = rule_named(config_dir, id)?;
    let (began, lines) = read_shadow(state_dir, id);
    let mut out = Vec::new();
    if r.state == State::Shadow {
        out.push(format!(
            "Rule {id} is in shadow until {}: it never acts and never shows a card.",
            when_text(r.shadow_until)
        ));
    } else if lines.is_empty() && began.is_none() {
        return Err(format!(
            "Rule {id} has no shadow log (friday reflex shadow {id})."
        ));
    } else {
        out.push(format!(
            "Rule {id} is not in shadow now; this is its last shadow log."
        ));
    }
    let did = lines
        .iter()
        .filter(|w| you_did(config_dir, w).is_some())
        .count();
    out.push(format!(
        "It would have done this {} time{}{}.",
        lines.len(),
        if lines.len() == 1 { "" } else { "s" },
        if did > 0 {
            format!(", and for {did} of them you did the same yourself")
        } else {
            String::new()
        }
    ));
    for w in &lines {
        let old = if w.age > 60 {
            format!(", event {} old", age_text(w.age))
        } else {
            String::new()
        };
        let you = you_did(config_dir, w).map_or(String::new(), |y| format!(" -- {y}"));
        out.push(format!(
            "  {}  would have {} because {}, key {}{old}{you}",
            when_text(w.at),
            w.would,
            w.event,
            w.key
        ));
    }
    out.push("What FRIDAY can see of your own actions: for a files rule, that the file is gone from its folder. For mail (a reply, an archive), the calendar, the forge and the system watchers it sees nothing, so those lines say nothing about what you did.".into());
    out.push(format!(
        "Leave shadow: answer its card, or friday reflex enable {id}."
    ));
    Ok(out.join("\n"))
}

fn rule_named(config_dir: &Path, id: &str) -> Result<Rule, String> {
    let l = load_rules(config_dir);
    if let Some(p) = l.problem {
        return Err(p);
    }
    l.rules
        .into_iter()
        .find(|r| r.id == id)
        .ok_or_else(|| format!("There is no rule called {id} (friday reflex list)."))
}

/// The one card at the end of a shadow period.
fn shadow_card(config_dir: &Path, state_dir: &Path, r: &Rule, now: i64) -> String {
    let (began, lines) = read_shadow(state_dir, &r.id);
    let days = ((now - began.unwrap_or(now)) as f64 / 86_400.0)
        .round()
        .max(1.0) as i64;
    let n = lines.len();
    let did = lines
        .iter()
        .filter(|w| you_did(config_dir, w).is_some())
        .count();
    let you = if did > 0 {
        format!(
            " (you did the same yourself {did} time{})",
            if did == 1 { "" } else { "s" }
        )
    } else {
        String::new()
    };
    format!(
        "In {days} days {} would have {} {n} time{}{you}. Turn it on? yes / not now / never (friday reflex shadow-report {} shows each one)",
        r.id,
        what_it_does(r),
        if n == 1 { "" } else { "s" },
        r.id
    )
}

// ---- stats and the landfill review ------------------------------------------

/// The share of the person's answers that were yes: yes over yes, not now (or
/// not useful) and undone. `None` before any answer.
pub fn accept_pct(c: &reflex::Counters) -> Option<u32> {
    let answers = c.accepted + c.dismissed + c.undone;
    (answers > 0).then(|| c.accepted * 100 / answers)
}

fn state_word(r: &Rule, now: i64) -> &'static str {
    match r.state {
        State::Shadow => "shadow",
        _ if r.paused_until > now => "paused",
        State::On => "on",
        State::Suggested => "suggested",
        State::Never => "never",
        State::Off => "off",
    }
}

fn ago(t: i64, now: i64) -> String {
    if t <= 0 {
        "never".into()
    } else {
        format!("{} ago", age_text(now - t))
    }
}

/// `friday reflex stats`: one row per rule, and the rules up for review.
pub fn stats_table(config_dir: &Path, state_dir: &Path, now: i64) -> Result<String, String> {
    let l = load_rules(config_dir);
    if let Some(p) = l.problem {
        return Err(p);
    }
    if l.rules.is_empty() {
        return Ok("No rules yet, so no numbers.".into());
    }
    let width = l.rules.iter().map(|r| r.id.len()).max().unwrap_or(4).max(4);
    let mut out = vec![format!(
        "{:<width$}  {:<9}  {:>5}  {:>8}  {:>6}  last fired",
        "rule", "state", "fired", "accepted", "undone"
    )];
    for r in &l.rules {
        out.push(format!(
            "{:<width$}  {:<9}  {:>5}  {:>8}  {:>6}  {}",
            r.id,
            state_word(r, now),
            r.counters.fired,
            accept_pct(&r.counters).map_or("-".to_string(), |p| format!("{p}%")),
            r.counters.undone,
            ago(r.last_fired, now)
        ));
    }
    out.push("accepted = yes answers among yes, not now / not useful, and undone; - until you have answered once.".into());
    let review = landfill_candidates(&l.rules, &load_tstate(state_dir), now);
    if !review.is_empty() {
        out.push(format!("Up for review: {}", review_list(&review)));
    }
    Ok(out.join("\n"))
}

/// A rule as the Settings pages list it: the same words and numbers as
/// `friday reflex stats`, with the state spelled out (time left in shadow, the
/// time a pause ends).
pub fn rule_json(r: &Rule, now: i64) -> serde_json::Value {
    let state_text = match state_word(r, now) {
        "shadow" if r.shadow_until > now => {
            format!("shadow, {} left", left_text(r.shadow_until - now))
        }
        "shadow" => "shadow, its review is due".to_string(),
        "paused" => format!("paused until {}", when_text(r.paused_until)),
        other => other.to_string(),
    };
    serde_json::json!({
        "id": r.id,
        "when": r.when_line(),
        "then": r.does(),
        "level": match r.level {
            reflex::Level::Auto => "auto",
            reflex::Level::Suggest => "suggest",
        },
        "state": state_word(r, now),
        "state_text": state_text,
        "fired": r.counters.fired,
        "accepted": r.counters.accepted,
        "dismissed": r.counters.dismissed,
        "undone": r.counters.undone,
        "accept_pct": accept_pct(&r.counters),
        "last_fired": r.last_fired,
        "last_fired_text": ago(r.last_fired, now),
    })
}

/// `friday reflex stats --json`: one object per rule and the ids up for review.
pub fn stats_json(config_dir: &Path, state_dir: &Path, now: i64) -> Result<String, String> {
    let l = load_rules(config_dir);
    if let Some(p) = l.problem {
        return Err(p);
    }
    let review: Vec<String> = landfill_candidates(&l.rules, &load_tstate(state_dir), now)
        .into_iter()
        .map(|(id, _)| id)
        .collect();
    Ok(serde_json::json!({
        "rules": l.rules.iter().map(|r| rule_json(r, now)).collect::<Vec<_>>(),
        "review": review,
    })
    .to_string())
}

/// The state of the trust side that is not a rule: when the next review is,
/// which rules were kept for a while, which are never asked about.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct TState {
    #[serde(default)]
    next_landfill: i64,
    #[serde(default)]
    kept: BTreeMap<String, i64>,
    #[serde(default)]
    exempt: Vec<String>,
}

const TSTATE: &str = "reflex-trust.json";

fn load_tstate(state_dir: &Path) -> TState {
    std::fs::read(state_dir.join(TSTATE))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

fn save_tstate(state_dir: &Path, t: &TState) {
    let _ = reflex::write_atomic(
        &state_dir.join(TSTATE),
        &serde_json::to_vec(t).unwrap_or_default(),
    );
}

/// The rules that have not earned their place, each with the reason. Only rules
/// that are on or suggest (not off, never or in shadow), not kept or exempted.
fn landfill_candidates(rules: &[Rule], t: &TState, now: i64) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for r in rules {
        if !matches!(r.state, State::On | State::Suggested)
            || t.exempt.contains(&r.id)
            || t.kept.get(&r.id).is_some_and(|until| *until > now)
        {
            continue;
        }
        let mut why = Vec::new();
        let idle = r.last_fired == 0 || now - r.last_fired >= LANDFILL_IDLE;
        if idle && r.created_at > 0 && now - r.created_at >= LANDFILL_IDLE {
            why.push("has not fired in 60 days".to_string());
        }
        if r.counters.fired >= LANDFILL_MIN_FIRES
            && accept_pct(&r.counters).is_some_and(|p| p < LANDFILL_MAX_ACCEPT_PCT)
        {
            why.push(format!(
                "accepted {}% of its answers",
                accept_pct(&r.counters).unwrap_or(0)
            ));
        }
        if r.counters.undone >= LANDFILL_UNDONE {
            why.push(format!("undone {} times", r.counters.undone));
        }
        if !why.is_empty() {
            out.push((r.id.clone(), why.join(", ")));
        }
    }
    out
}

fn review_list(c: &[(String, String)]) -> String {
    c.iter()
        .map(|(id, why)| format!("{id} ({why})"))
        .collect::<Vec<_>>()
        .join("; ")
}

/// The answer to the landfill card.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Review {
    Remove,
    Keep,
    Never,
}

/// The person's answer to the review: yes removes the listed rules, keep leaves
/// them off the reviews for 90 days, never asks about them again. This is the
/// only place a review removes anything.
pub fn landfill_answer(
    config_dir: &Path,
    state_dir: &Path,
    ids: &[String],
    a: Review,
    now: i64,
) -> Result<String, String> {
    match a {
        Review::Remove => {
            let n = update_rules(config_dir, |rules| {
                let before = rules.len();
                rules.retain(|r| !ids.contains(&r.id));
                Ok(before - rules.len())
            })?;
            for id in ids {
                forget_shadow(state_dir, id);
                ledger_note(
                    state_dir,
                    now,
                    id,
                    "removed after the landfill review (you said yes)",
                );
            }
            Ok(format!(
                "Removed {n} rule{}.",
                if n == 1 { "" } else { "s" }
            ))
        }
        Review::Keep => {
            let mut t = load_tstate(state_dir);
            for id in ids {
                t.kept.insert(id.clone(), now + LANDFILL_KEEP_SECS);
            }
            save_tstate(state_dir, &t);
            Ok("Kept: they are not listed again for 90 days.".into())
        }
        Review::Never => {
            let mut t = load_tstate(state_dir);
            for id in ids {
                if !t.exempt.contains(id) {
                    t.exempt.push(id.clone());
                }
            }
            save_tstate(state_dir, &t);
            Ok("These rules are never listed in a review again.".into())
        }
    }
}

// ---- leases -----------------------------------------------------------------

/// "5d 3h", "2h 10m", "9m": the time left.
pub fn left_text(secs: i64) -> String {
    let s = secs.max(0);
    let (d, h, m) = (s / 86_400, s % 86_400 / 3600, s % 3600 / 60);
    match (d, h, m) {
        (0, 0, m) => format!("{}m", m.max(1)),
        (0, h, m) => format!("{h}h {m}m"),
        (d, h, _) => format!("{d}d {h}h"),
    }
}

/// `friday reflex pause <id> <span>`: a rule that turns itself back on. Narrowing,
/// so anyone may.
pub fn pause(config_dir: &Path, id: &str, now: i64, secs: i64) -> Result<String, String> {
    if !(60..=LEASE_MAX_SECS).contains(&secs) {
        return Err("A pause lasts 1 minute to 90 days (friday reflex disable for longer).".into());
    }
    update_rules(config_dir, |rules| {
        let r = rules
            .iter_mut()
            .find(|r| r.id == id)
            .ok_or_else(|| format!("There is no rule called {id}."))?;
        match r.state {
            State::Off | State::Never => {
                return Err(format!("Rule {id} is already off."));
            }
            State::Shadow => {
                return Err(format!(
                    "Rule {id} is in shadow: it is not acting, so there is nothing to pause."
                ));
            }
            _ => {}
        }
        r.paused_until = now + secs;
        r.note = "paused by you".into();
        Ok(format!(
            "Rule {id} is paused for {} (until {}) and turns itself back on.",
            left_text(secs),
            when_text(now + secs)
        ))
    })
}

/// `friday reflex pauses`: what is running that ends by itself.
pub fn leases_report(config_dir: &Path, state_dir: &Path, now: i64) -> String {
    let mut out = Vec::new();
    if let Some(end) = crate::shell_state::quiet_end_in(state_dir).filter(|e| *e > now) {
        out.push(format!(
            "quiet  {} left (until {})",
            left_text(end - now),
            when_text(end)
        ));
    }
    for r in &load_rules(config_dir).rules {
        if r.state == State::Shadow && r.shadow_until > now {
            out.push(format!(
                "{}  in shadow, {} left (until {})",
                r.id,
                left_text(r.shadow_until - now),
                when_text(r.shadow_until)
            ));
        } else if r.state != State::Shadow && r.paused_until > now {
            let why = if r.note.is_empty() {
                "waiting for its next card".to_string()
            } else {
                r.note.clone()
            };
            out.push(format!(
                "{}  paused, {} left (until {}): {why}",
                r.id,
                left_text(r.paused_until - now),
                when_text(r.paused_until)
            ));
        }
    }
    if out.is_empty() {
        "Nothing temporary is running: no paused rule, no shadow, no timed quiet.".into()
    } else {
        format!("Ends by itself:\n  {}", out.join("\n  "))
    }
}

// ---- what is waiting for the person ------------------------------------------

/// What the reflexes have waiting for the person, for the morning digest: rules
/// still asking for a first yes, shadow periods that are over and whether the
/// landfill review is due. Nothing is changed.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Waiting {
    pub suggested: Vec<String>,
    pub shadow_done: Vec<String>,
    pub landfill: usize,
}

pub fn waiting(config_dir: &Path, state_dir: &Path, now: i64) -> Waiting {
    let l = load_rules(config_dir);
    if l.problem.is_some() {
        return Waiting::default();
    }
    let mut w = Waiting::default();
    for r in &l.rules {
        match r.state {
            State::Suggested => w.suggested.push(r.id.clone()),
            State::Shadow if r.shadow_until <= now => w.shadow_done.push(r.id.clone()),
            _ => {}
        }
    }
    let t = load_tstate(state_dir);
    if t.next_landfill != 0 && t.next_landfill <= now {
        w.landfill = landfill_candidates(&l.rules, &t, now).len();
    }
    w
}

// ---- the tick ---------------------------------------------------------------

/// Whether a card may be shown now (the same gates as every reflex card).
fn can_show(env: &Env) -> bool {
    !env.private
        && !reflex::stopped(env.state_dir)
        && crate::presence::hold_reason(env.state_dir, env.now).is_none()
        && crate::interrupt_budget::can_allow(env.state_dir, reflex::BUDGET_KIND, env.now)
}

/// Restores what has ended, shows the cards that are due and returns when it
/// next needs to run (`None`: nothing is waiting on a date). One card at most per
/// call: a shadow report first, then the review.
pub fn tick(env: &Env, fx: &dyn Effects) -> Option<i64> {
    let now = env.now;
    // A quiet that was for a while is over: the flag goes, and it is written down.
    if crate::shell_state::quiet_end_in(env.state_dir).is_some_and(|e| e <= now)
        && !crate::shell_state::quiet_active_in(env.state_dir, now)
    {
        crate::action_log::append(
            env.state_dir,
            &serde_json::json!({
                "ts": reflex::rfc3339(now), "verb": "quiet", "tool": "quiet",
                "action": "quiet for a while ended: quiet is off again", "ok": true,
            }),
        );
    }
    if !env.on {
        return next_wake(env);
    }
    restore_and_stamp(env);
    if can_show(env) && !show_shadow_card(env, fx) {
        show_landfill_card(env, fx);
    }
    next_wake(env)
}

/// Pauses that have ended are cleared (and said, when the person set them or
/// two dismissals did); a rule with no start date gets today's.
fn restore_and_stamp(env: &Env) {
    let now = env.now;
    let l = load_rules(env.config_dir);
    if l.problem.is_some()
        || !l
            .rules
            .iter()
            .any(|r| r.created_at == 0 || (r.paused_until != 0 && r.paused_until <= now))
    {
        return;
    }
    let mut ended = Vec::new();
    let _ = update_rules(env.config_dir, |rules| {
        for r in rules.iter_mut() {
            if r.created_at == 0 {
                r.created_at = now;
            }
            if r.paused_until != 0 && r.paused_until <= now {
                r.paused_until = 0;
                if !r.note.is_empty() {
                    ended.push(r.id.clone());
                }
                r.note.clear();
            }
        }
        Ok(())
    });
    for id in ended {
        ledger_note(env.state_dir, now, &id, "the pause ended: it reacts again");
    }
}

/// The card for the first shadow period that is over. Returns whether one was shown.
fn show_shadow_card(env: &Env, fx: &dyn Effects) -> bool {
    let now = env.now;
    let mut due: Vec<Rule> = load_rules(env.config_dir)
        .rules
        .into_iter()
        .filter(|r| r.state == State::Shadow && r.shadow_until <= now)
        .collect();
    due.sort_by_key(|r| r.shadow_until);
    let Some(r) = due.into_iter().next() else {
        return false;
    };
    if !crate::interrupt_budget::allow(env.state_dir, reflex::BUDGET_KIND, now) {
        return false;
    }
    let text = shadow_card(env.config_dir, env.state_dir, &r, now);
    // Unanswered, it asks again in a week (and keeps watching until then).
    let _ = update_rules(env.config_dir, |rules| {
        if let Some(x) = rules.iter_mut().find(|x| x.id == r.id) {
            x.shadow_until = now + reflex::SNOOZE_SECS;
        }
        Ok(())
    });
    fx.card(&r, &text);
    ledger_note(
        env.state_dir,
        now,
        &r.id,
        "showed the end-of-shadow card and did nothing",
    );
    true
}

fn show_landfill_card(env: &Env, fx: &dyn Effects) {
    let now = env.now;
    let mut t = load_tstate(env.state_dir);
    if t.next_landfill == 0 {
        t.next_landfill = now + LANDFILL_EVERY;
        save_tstate(env.state_dir, &t);
        return;
    }
    if t.next_landfill > now {
        return;
    }
    let rules = load_rules(env.config_dir).rules;
    t.kept
        .retain(|id, until| *until > now && rules.iter().any(|r| &r.id == id));
    t.exempt.retain(|id| rules.iter().any(|r| &r.id == id));
    let cands = landfill_candidates(&rules, &t, now);
    if !cands.is_empty() && !crate::interrupt_budget::allow(env.state_dir, reflex::BUDGET_KIND, now)
    {
        return;
    }
    t.next_landfill = now + LANDFILL_EVERY;
    save_tstate(env.state_dir, &t);
    if cands.is_empty() {
        return;
    }
    let ids: Vec<String> = cands.iter().map(|(id, _)| id.clone()).collect();
    fx.landfill(
        &ids,
        &format!(
            "These rules have not earned their place: {}. Remove? yes / keep / never ask about these",
            review_list(&cands)
        ),
    );
    ledger_note(
        env.state_dir,
        now,
        "",
        "showed the landfill review and removed nothing",
    );
}

/// The next time [`tick`] has something to do, from the dates written down.
pub fn next_wake(env: &Env) -> Option<i64> {
    let now = env.now;
    let retry = now + BLOCKED_RETRY_SECS;
    let mut at: Vec<i64> = Vec::new();
    if let Some(e) = crate::shell_state::quiet_end_in(env.state_dir) {
        at.push(e.max(now + 1));
    }
    if env.on {
        let l = load_rules(env.config_dir);
        for r in &l.rules {
            if r.state == State::Shadow {
                at.push(if r.shadow_until <= now {
                    retry
                } else {
                    r.shadow_until
                });
            } else if r.paused_until > now && !r.note.is_empty() {
                at.push(r.paused_until);
            }
        }
        if l.problem.is_none() {
            let t = load_tstate(env.state_dir);
            if t.next_landfill != 0 {
                at.push(if t.next_landfill <= now {
                    retry
                } else {
                    t.next_landfill
                });
            }
        }
    }
    at.into_iter().min()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reflex::{add_rule, answer, handle, Answer, Level, Value, When};
    use std::cell::RefCell;
    use std::collections::BTreeMap;

    const NOW: i64 = 1_800_000_000;
    const DAY: i64 = 86_400;

    fn dirs(tag: &str) -> (PathBuf, PathBuf) {
        let base =
            std::env::temp_dir().join(format!("friday-reflex-trust-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let (s, c) = (base.join("state"), base.join("config"));
        std::fs::create_dir_all(&s).unwrap();
        std::fs::create_dir_all(&c).unwrap();
        (s, c)
    }

    #[derive(Default)]
    struct Rec {
        cards: RefCell<Vec<(String, String)>>,
        tells: RefCell<Vec<String>>,
        goals: RefCell<Vec<String>>,
        reviews: RefCell<Vec<(Vec<String>, String)>>,
    }

    impl Effects for Rec {
        fn card(&self, r: &Rule, t: &str) {
            self.cards.borrow_mut().push((r.id.clone(), t.into()));
        }
        fn tell(&self, _r: &Rule, t: &str) {
            self.tells.borrow_mut().push(t.into());
        }
        fn goal(&self, _r: &Rule, t: &str) {
            self.goals.borrow_mut().push(t.into());
        }
        fn landfill(&self, ids: &[String], t: &str) {
            self.reviews.borrow_mut().push((ids.to_vec(), t.into()));
        }
    }

    fn env<'a>(s: &'a Path, c: &'a Path, now: i64) -> Env<'a> {
        Env {
            state_dir: s,
            config_dir: c,
            now,
            on: true,
            goals_on: true,
            private: false,
        }
    }

    fn mail(key: &str, at: i64) -> Event {
        Event::new(
            "mail",
            "needs-you",
            key,
            "Please review the contract",
            at,
            BTreeMap::from([("sender".to_string(), Value::Text("a@example.com".into()))]),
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

    fn rule_of(c: &Path, id: &str) -> Rule {
        load_rules(c)
            .rules
            .into_iter()
            .find(|r| r.id == id)
            .unwrap()
    }

    fn shadowed(tag: &str, then: Then) -> (PathBuf, PathBuf) {
        let (s, c) = dirs(tag);
        let mut r = rule("w", then);
        r.daily_cap = 50;
        add_rule(&c, r).unwrap();
        set_shadow(&c, &s, "w", NOW, 7).unwrap();
        (s, c)
    }

    // -- shadow

    #[test]
    fn a_shadow_rule_never_acts_never_shows_a_card_and_logs_what_it_would_have_done() {
        for then in [
            Then::Tell,
            Then::Prepare {
                hook: "test-note".into(),
            },
            Then::Goal {
                text: "Write a short plan".into(),
            },
        ] {
            let (s, c) = shadowed("acts", then.clone());
            let fx = Rec::default();
            for i in 0..3 {
                let h = handle(
                    &env(&s, &c, NOW + i * 60),
                    &mail(&format!("k{i}"), NOW + i * 60),
                    &fx,
                );
                assert_eq!(h.rules, vec![("w".to_string(), "shadow".to_string())]);
            }
            assert!(
                fx.cards.borrow().is_empty()
                    && fx.tells.borrow().is_empty()
                    && fx.goals.borrow().is_empty(),
                "{then:?}"
            );
            // nothing was made, nothing was counted as a reaction, no ledger line
            assert!(!s.join("reflex-notes").exists());
            let r = rule_of(&c, "w");
            assert_eq!(
                (r.counters.fired, r.last_fired, r.state),
                (0, 0, State::Shadow)
            );
            assert!(!std::fs::read_to_string(s.join("actions.jsonl"))
                .unwrap_or_default()
                .contains("\"rule\":\"w\""),);
            // the log says what it would have done and why
            let report = shadow_report(&c, &s, "w").unwrap();
            assert!(
                report.contains("would do this 3 times")
                    || report.contains("would have done this 3 times")
                    || report.contains("this 3 times"),
                "{report}"
            );
            assert!(
                report.contains(&format!(
                    "would have {} because mail needs-you, key k1",
                    what_it_does(&r)
                )),
                "{report}"
            );
            // the interrupt budget was not used
            assert!(crate::interrupt_budget::can_allow(
                &s,
                reflex::BUDGET_KIND,
                NOW + 300
            ));
        }
    }

    #[test]
    fn a_shadow_rule_keeps_its_cooldown_and_daily_cap_so_the_number_is_real() {
        let (s, c) = dirs("caps");
        let mut r = rule("w", Then::Tell);
        r.cooldown_secs = 3600;
        r.daily_cap = 2;
        add_rule(&c, r).unwrap();
        set_shadow(&c, &s, "w", NOW, 7).unwrap();
        let fx = Rec::default();
        let word = |t: i64, k: &str| handle(&env(&s, &c, t), &mail(k, t), &fx).rules[0].1.clone();
        assert_eq!(word(NOW, "a"), "shadow");
        assert_eq!(word(NOW + 60, "b"), "cooldown");
        assert_eq!(word(NOW + 3700, "c"), "shadow");
        assert_eq!(word(NOW + 7400, "d"), "daily-cap");
        assert_eq!(read_shadow(&s, "w").1.len(), 2);
    }

    #[test]
    fn shadow_ends_with_one_card_through_the_gates_and_only_a_yes_turns_it_on() {
        let (s, c) = shadowed("card", Then::Tell);
        let fx = Rec::default();
        for i in 0..4 {
            handle(
                &env(&s, &c, NOW + i * 600),
                &mail(&format!("k{i}"), NOW + i * 600),
                &fx,
            );
        }
        let end = NOW + 7 * DAY;
        // before the end: no card
        assert!(tick(&env(&s, &c, end - 10), &fx).is_some());
        assert!(fx.cards.borrow().is_empty());
        // private mode, quiet, a call and the panic stop each hold it back; it is tried again later
        let mut p = env(&s, &c, end + 1);
        p.private = true;
        assert_eq!(tick(&p, &fx), Some(end + 1 + BLOCKED_RETRY_SECS));
        std::fs::write(crate::shell_state::quiet_flag_in(&s), "").unwrap();
        tick(&env(&s, &c, end + 2), &fx);
        std::fs::remove_file(crate::shell_state::quiet_flag_in(&s)).unwrap();
        std::fs::write(s.join("panic"), "").unwrap();
        tick(&env(&s, &c, end + 3), &fx);
        std::fs::remove_file(s.join("panic")).unwrap();
        assert!(fx.cards.borrow().is_empty());
        // clear: exactly one card, with the number, and the rule is still in shadow
        tick(&env(&s, &c, end + 4), &fx);
        assert_eq!(fx.cards.borrow().len(), 1);
        let (id, text) = fx.cards.borrow()[0].clone();
        assert_eq!(id, "w");
        assert!(
            text.contains("In 7 days w would have told you 4 times")
                && text.contains("yes / not now / never"),
            "{text}"
        );
        assert_eq!(rule_of(&c, "w").state, State::Shadow);
        // a second tick does not ask again (it asks again in a week)
        tick(&env(&s, &c, end + 100), &fx);
        assert_eq!(fx.cards.borrow().len(), 1);
        assert_eq!(rule_of(&c, "w").shadow_until, end + 4 + reflex::SNOOZE_SECS);
        // an event still only logs
        handle(&env(&s, &c, end + 200), &mail("later", end + 200), &fx);
        assert!(fx.tells.borrow().is_empty());
        // not now: more watching, a dismissal counted, still shadow
        answer(&c, "w", Answer::NotNow, end + 300).unwrap();
        let r = rule_of(&c, "w");
        assert_eq!(
            (r.state, r.counters.dismissed, r.shadow_until),
            (State::Shadow, 1, end + 300 + reflex::SNOOZE_SECS)
        );
        // yes: on, with its reaction level (automatic), and the next event tells
        answer(&c, "w", Answer::Yes, end + 400).unwrap();
        let r = rule_of(&c, "w");
        assert_eq!(
            (r.state, r.level, r.shadow_until),
            (State::On, Level::Auto, 0)
        );
        handle(&env(&s, &c, end + 500), &mail("real", end + 500), &fx);
        assert_eq!(fx.tells.borrow().len(), 1);
    }

    #[test]
    fn never_and_not_now_and_yes_survive_a_restart_and_a_shadow_period_is_never_cut_short() {
        for (a, state) in [(Answer::Never, State::Never), (Answer::Yes, State::On)] {
            let (s, c) = shadowed("answers", Then::Tell);
            let fx = Rec::default();
            handle(&env(&s, &c, NOW), &mail("k", NOW), &fx);
            // a restart is only the files: the rule is still in shadow, the log is there
            assert_eq!(rule_of(&c, "w").state, State::Shadow);
            assert_eq!(read_shadow(&s, "w").1.len(), 1);
            // the engine never moves a rule out of shadow, whatever arrives
            for i in 0..20 {
                handle(
                    &env(&s, &c, NOW + 10 + i),
                    &mail(&format!("e{i}"), NOW + 10 + i),
                    &fx,
                );
            }
            assert_eq!(rule_of(&c, "w").state, State::Shadow);
            answer(&c, "w", a, NOW + 100).unwrap();
            assert_eq!(rule_of(&c, "w").state, state);
            assert_eq!(load_rules(&c).rules[0].state, state, "persisted");
        }
    }

    #[test]
    fn shadow_has_limits_and_a_rule_that_is_off_cannot_be_put_in_it() {
        let (s, c) = dirs("limits");
        add_rule(&c, rule("a", Then::Tell)).unwrap();
        assert!(set_shadow(&c, &s, "a", NOW, 0).is_err());
        assert!(set_shadow(&c, &s, "a", NOW, 91).is_err());
        assert!(set_shadow(&c, &s, "nope", NOW, 7).is_err());
        answer(&c, "a", Answer::Never, NOW).unwrap();
        assert!(set_shadow(&c, &s, "a", NOW, 7)
            .unwrap_err()
            .contains("enable"));
        // setting it again keeps the log and moves the end
        let (s2, c2) = shadowed("again", Then::Tell);
        handle(&env(&s2, &c2, NOW), &mail("k", NOW), &Rec::default());
        set_shadow(&c2, &s2, "w", NOW + 100, 14).unwrap();
        assert_eq!(read_shadow(&s2, "w").1.len(), 1);
        assert_eq!(rule_of(&c2, "w").shadow_until, NOW + 100 + 14 * DAY);
    }

    #[test]
    fn a_files_rule_notes_that_you_moved_the_file_and_other_kinds_say_so() {
        let base =
            std::env::temp_dir().join(format!("friday-reflex-trust-files-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let (s, c) = (base.join("state"), base.join("config"));
        let folder = base.join("Downloads");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::create_dir_all(&s).unwrap();
        crate::reflex_sources::add_folder(
            &c,
            &folder.display().to_string(),
            Some(&base.join("nohome")),
        )
        .unwrap();
        let mut r = rule("w", Then::Tell);
        r.when = When {
            source: "files".into(),
            kind: "new-file".into(),
            tests: vec![],
        };
        add_rule(&c, r).unwrap();
        set_shadow(&c, &s, "w", NOW, 7).unwrap();
        let fx = Rec::default();
        for name in ["moved.pdf", "stayed.pdf"] {
            let p = folder.join(name);
            std::fs::write(&p, "x").unwrap();
            let ev = crate::reflex_sources::file_event("downloads", &p, 1, NOW, NOW).unwrap();
            assert_eq!(handle(&env(&s, &c, NOW), &ev, &fx).rules[0].1, "shadow");
        }
        std::fs::remove_file(folder.join("moved.pdf")).unwrap();
        let report = shadow_report(&c, &s, "w").unwrap();
        assert!(
            report.contains("for 1 of them you did the same yourself"),
            "{report}"
        );
        // one line has the note, one does not
        assert_eq!(
            report
                .matches("you moved or removed the file yourself")
                .count(),
            1,
            "{report}"
        );
        assert!(report.contains("mail (a reply, an archive), the calendar, the forge and the system watchers it sees nothing"));
        // a hand-edited log cannot point out of the folder
        let w = Would {
            at: NOW,
            event: "files new-file".into(),
            key: "k".into(),
            would: "told you".into(),
            age: 0,
            watch: Some(("downloads".into(), "../../etc/passwd".into())),
        };
        assert!(you_did(&c, &w).is_none());
        // and a mail rule never has a "you did"
        let (s2, c2) = shadowed("mailnote", Then::Tell);
        handle(&env(&s2, &c2, NOW), &mail("k", NOW), &fx);
        assert!(!shadow_report(&c2, &s2, "w").unwrap().contains("yourself\n"));
        assert!(read_shadow(&s2, "w").1[0].watch.is_none());
    }

    // -- stats and the landfill

    fn counters(fired: u32, accepted: u32, dismissed: u32, undone: u32) -> reflex::Counters {
        reflex::Counters {
            fired,
            accepted,
            dismissed,
            undone,
        }
    }

    #[test]
    fn stats_show_the_counters_and_the_accept_rate() {
        let (s, c) = dirs("stats");
        add_rule(&c, rule("busy", Then::Tell)).unwrap();
        add_rule(&c, rule("quiet-one", Then::Tell)).unwrap();
        update_rules(&c, |rules| {
            rules[0].counters = counters(10, 1, 3, 0);
            rules[0].last_fired = NOW - 2 * DAY;
            rules[0].state = State::On;
            Ok(())
        })
        .unwrap();
        let t = stats_table(&c, &s, NOW).unwrap();
        let busy = t.lines().find(|l| l.starts_with("busy")).unwrap();
        assert!(
            busy.contains(" on ")
                && busy.contains("10")
                && busy.contains("25%")
                && busy.contains("2d ago"),
            "{t}"
        );
        let q = t.lines().find(|l| l.starts_with("quiet-one")).unwrap();
        assert!(
            q.contains("suggested") && q.contains(" - ") && q.contains("never"),
            "{t}"
        );
        assert!(t.lines().next().unwrap().contains("last fired"));
        assert_eq!(accept_pct(&counters(0, 0, 0, 0)), None);
        assert_eq!(accept_pct(&counters(9, 2, 0, 0)), Some(100));
        let (s2, c2) = dirs("stats-empty");
        assert!(stats_table(&c2, &s2, NOW).unwrap().contains("No rules yet"));
    }

    fn landfill_rule(id: &str, state: State, c: reflex::Counters, last: i64, created: i64) -> Rule {
        let mut r = rule(id, Then::Tell);
        r.state = state;
        r.counters = c;
        r.last_fired = last;
        r.created_at = created;
        r
    }

    #[test]
    fn the_landfill_picks_by_each_threshold_and_only_the_rules_that_could_be_judged() {
        let t = TState::default();
        let old = NOW - 100 * DAY;
        let rules = vec![
            // never fired, old enough: listed
            landfill_rule("idle", State::On, counters(0, 1, 0, 0), 0, old),
            // fired 61 days ago, old enough: listed; 59 days ago: not
            landfill_rule(
                "stale-fire",
                State::On,
                counters(3, 1, 0, 0),
                NOW - 61 * DAY,
                old,
            ),
            landfill_rule(
                "recent-fire",
                State::On,
                counters(3, 1, 0, 0),
                NOW - 59 * DAY,
                old,
            ),
            // never fired but only 10 days old: not judged yet; unknown age: not judged
            landfill_rule("new", State::On, counters(0, 1, 0, 0), 0, NOW - 10 * DAY),
            landfill_rule("unknown", State::On, counters(0, 1, 0, 0), 0, 0),
            // accept rate: 5 fires and 28% is listed, 30% is not, 4 fires is not
            landfill_rule("low", State::On, counters(5, 2, 5, 0), NOW - DAY, old),
            landfill_rule("edge", State::On, counters(5, 3, 7, 0), NOW - DAY, old),
            landfill_rule("few", State::On, counters(4, 0, 4, 0), NOW - DAY, old),
            // undone twice listed, once not
            landfill_rule("undone2", State::On, counters(3, 1, 0, 2), NOW - DAY, old),
            landfill_rule("undone1", State::On, counters(3, 1, 0, 1), NOW - DAY, old),
            // off, never, shadow and paused-for-now rules are not judged as idle clutter
            landfill_rule("off", State::Off, counters(0, 0, 0, 0), 0, old),
            landfill_rule("never", State::Never, counters(0, 0, 0, 0), 0, old),
            landfill_rule("shadow", State::Shadow, counters(0, 0, 0, 0), 0, old),
        ];
        let got: Vec<String> = landfill_candidates(&rules, &t, NOW)
            .into_iter()
            .map(|(i, _)| i)
            .collect();
        assert_eq!(got, vec!["idle", "stale-fire", "low", "undone2"]);
        let why = landfill_candidates(&rules, &t, NOW);
        assert!(
            why[0].1.contains("60 days")
                && why[2].1.contains("28%")
                && why[3].1.contains("undone 2")
        );
        // kept for a while and exempt are left out
        let mut t2 = TState::default();
        t2.kept.insert("idle".into(), NOW + DAY);
        t2.exempt.push("low".into());
        let got: Vec<String> = landfill_candidates(&rules, &t2, NOW)
            .into_iter()
            .map(|(i, _)| i)
            .collect();
        assert_eq!(got, vec!["stale-fire", "undone2"]);
        t2.kept.insert("idle".into(), NOW - 1);
        assert!(landfill_candidates(&rules, &t2, NOW)
            .iter()
            .any(|(i, _)| i == "idle"));
    }

    #[test]
    fn the_review_is_one_card_every_30_days_and_removal_needs_the_yes() {
        let (s, c) = dirs("review");
        add_rule(&c, rule("dead", Then::Tell)).unwrap();
        add_rule(&c, rule("fine", Then::Tell)).unwrap();
        let fx = Rec::default();
        // first sight: the rules get a start date, the first review is 30 days away
        let next = tick(&env(&s, &c, NOW), &fx).unwrap();
        assert_eq!(next, NOW + LANDFILL_EVERY);
        assert_eq!(rule_of(&c, "dead").created_at, NOW);
        update_rules(&c, |rules| {
            rules[1].last_fired = NOW + 50 * DAY;
            rules[1].counters.fired = 1;
            Ok(())
        })
        .unwrap();
        // day 31: a review is due but no rule is 60 days old yet: nothing is listed
        tick(&env(&s, &c, NOW + 31 * DAY), &fx);
        assert!(fx.reviews.borrow().is_empty());
        // 30 days later (day 61) the one that never fired is listed, as one card
        let day = NOW + 31 * DAY + LANDFILL_EVERY;
        tick(&env(&s, &c, day), &fx);
        assert_eq!(fx.reviews.borrow().len(), 1);
        let (ids, text) = fx.reviews.borrow()[0].clone();
        assert_eq!(ids, vec!["dead".to_string()]);
        assert!(
            text.starts_with(
                "These rules have not earned their place: dead (has not fired in 60 days)"
            ),
            "{text}"
        );
        assert!(
            text.ends_with("Remove? yes / keep / never ask about these"),
            "{text}"
        );
        // the tick removed nothing, and a second tick does not list again
        assert_eq!(load_rules(&c).rules.len(), 2);
        tick(&env(&s, &c, day + 60), &fx);
        assert_eq!(fx.reviews.borrow().len(), 1);
        // keep and never ask touch nothing; only the yes removes
        landfill_answer(&c, &s, &ids, Review::Keep, day).unwrap();
        landfill_answer(&c, &s, &ids, Review::Never, day).unwrap();
        assert_eq!(load_rules(&c).rules.len(), 2);
        assert!(
            landfill_candidates(&load_rules(&c).rules, &load_tstate(&s), day + 5 * DAY).is_empty()
        );
        let out = landfill_answer(&c, &s, &ids, Review::Remove, day).unwrap();
        assert_eq!(out, "Removed 1 rule.");
        assert_eq!(
            load_rules(&c)
                .rules
                .iter()
                .map(|r| r.id.as_str())
                .collect::<Vec<_>>(),
            vec!["fine"]
        );
        assert!(std::fs::read_to_string(s.join("actions.jsonl"))
            .unwrap()
            .contains("removed after the landfill review"));
    }

    // -- leases

    #[test]
    fn a_pause_records_its_end_lists_with_the_time_left_and_restores_itself() {
        let (s, c) = dirs("pause");
        add_rule(&c, rule("p", Then::Tell)).unwrap();
        answer(&c, "p", Answer::Yes, NOW).unwrap();
        for bad in [0, 59, LEASE_MAX_SECS + 1] {
            assert!(pause(&c, "p", NOW, bad).is_err(), "{bad}");
        }
        assert!(pause(&c, "nope", NOW, 3600).is_err());
        let out = pause(&c, "p", NOW, 2 * 3600).unwrap();
        assert!(
            out.contains("2h 0m") && out.contains("turns itself back on"),
            "{out}"
        );
        assert_eq!(rule_of(&c, "p").paused_until, NOW + 7200);
        let list = leases_report(&c, &s, NOW + 600);
        assert!(list.contains("p  paused, 1h 50m left"), "{list}");
        // while paused the engine skips it; after the end it reacts again, with no help
        let fx = Rec::default();
        assert_eq!(
            handle(&env(&s, &c, NOW + 60), &mail("a", NOW + 60), &fx).rules[0].1,
            "paused"
        );
        // the tick restores it at the end and says so
        let end = NOW + 7200;
        assert_eq!(next_wake(&env(&s, &c, NOW)), Some(end));
        tick(&env(&s, &c, end), &fx);
        let r = rule_of(&c, "p");
        assert_eq!((r.paused_until, r.note.as_str()), (0, ""));
        assert!(std::fs::read_to_string(s.join("actions.jsonl"))
            .unwrap()
            .contains("the pause ended"));
        assert_eq!(
            handle(&env(&s, &c, end + 5), &mail("b", end + 5), &fx).rules[0].1,
            "told"
        );
        assert!(leases_report(&c, &s, end + 5).contains("Nothing temporary"));
        // a rule that is off or in shadow is not paused
        answer(&c, "p", Answer::Never, end).unwrap();
        assert!(pause(&c, "p", end, 3600).is_err());
    }

    #[test]
    fn a_pause_that_ends_is_restored_by_the_clock_even_before_the_tick_runs() {
        let (s, c) = dirs("pause-lazy");
        add_rule(&c, rule("p", Then::Tell)).unwrap();
        answer(&c, "p", Answer::Yes, NOW).unwrap();
        pause(&c, "p", NOW, 600).unwrap();
        let fx = Rec::default();
        // no tick ran, the daemon was down: the time alone brings it back
        assert_eq!(
            handle(&env(&s, &c, NOW + 601), &mail("a", NOW + 601), &fx).rules[0].1,
            "told"
        );
    }

    #[test]
    fn a_quiet_lease_is_listed_ends_by_itself_and_is_written_down() {
        let (s, c) = dirs("quiet");
        let fx = Rec::default();
        crate::shell_state::quiet_for(&s, NOW, 1800).unwrap();
        assert!(
            leases_report(&c, &s, NOW + 60).contains("quiet  29m left"),
            "{}",
            leases_report(&c, &s, NOW + 60)
        );
        // with reflexes off the timer still knows the date
        let mut off = env(&s, &c, NOW + 60);
        off.on = false;
        assert_eq!(tick(&off, &fx), Some(NOW + 1800));
        assert!(crate::shell_state::quiet_flag_in(&s).exists());
        // at the end the flag goes and the ledger says so; no further wake
        let mut end = env(&s, &c, NOW + 1800);
        end.on = false;
        assert_eq!(tick(&end, &fx), None);
        assert!(!crate::shell_state::quiet_flag_in(&s).exists());
        assert!(std::fs::read_to_string(s.join("actions.jsonl"))
            .unwrap()
            .contains("quiet is off again"));
        // a quiet with no end is left alone and has no date
        std::fs::write(crate::shell_state::quiet_flag_in(&s), "").unwrap();
        assert_eq!(tick(&end, &fx), None);
        assert!(crate::shell_state::quiet_flag_in(&s).exists());
    }

    #[test]
    fn an_old_style_rule_still_loads_and_a_new_one_is_not_readable_as_garbage() {
        let (_s, c) = dirs("compat");
        add_rule(&c, rule("plain", Then::Tell)).unwrap();
        let text = std::fs::read_to_string(reflex::rules_path(&c)).unwrap();
        assert!(
            !text.contains("shadow_until")
                && !text.contains("max_age")
                && !text.contains("created_at"),
            "{text}"
        );
        assert_eq!(left_text(30), "1m");
        assert_eq!(left_text(3 * 86_400 + 5 * 3600), "3d 5h");
    }

    #[test]
    fn a_shadow_rule_says_so_in_why_and_ignores_a_stale_event_like_any_rule() {
        let (s, c) = shadowed("why", Then::Tell);
        let fx = Rec::default();
        handle(&env(&s, &c, NOW), &mail("k1", NOW), &fx);
        // a two-day-old mail: stale for the default 24 hours, so not counted as "would have"
        let h = handle(&env(&s, &c, NOW + 2 * DAY), &mail("k2", NOW), &fx);
        assert_eq!(h.rules[0].1, "stale");
        let why = reflex::decisions_report(&s, "w", 5);
        assert!(
            why.contains("mail needs-you: shadow (told you)") && why.contains("stale (2d old)"),
            "{why}"
        );
        assert_eq!(read_shadow(&s, "w").1.len(), 1);
    }
}
