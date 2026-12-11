//! The break nudge (switch: `break-nudge`, off until you turn it on;
//! `docs/roadmap/proactive-ideas.md`, HF1, the opt-in timer only).
//!
//! When it is on, and you have worked 90 minutes (`friday breaks every <minutes>`
//! changes that) with input and no gap of five minutes, FRIDAY shows one line:
//! "You've been at it for 90 minutes. A short break?" with "Not now" and "Never".
//! At most two a day. It is a timer and nothing else: no camera, no microphone,
//! no posture, no look at what you do. It never locks, mutes, dims or blocks
//! anything; the only thing it ever runs is the desktop notice.
//!
//! The unbroken time comes from what the shell already reports for presence
//! (`presence.rs`): five minutes without input is the shell's "away", and that
//! is the gap. [`observe`] is called with each report and keeps one number, when
//! the current stretch began. A report that comes later than the shell's own
//! rhythm (a suspend, a shell that was not running) starts the stretch over: an
//! unknown time is not counted as work.
//!
//! It never shows during a call, a screen share or a camera, a full screen
//! window, do-not-disturb, the quiet contract, your quiet hours, private mode or
//! `friday panic`, and not within seconds of typing. A report that does not say
//! what is on screen holds it too. A held nudge waits for the next report (the
//! shell sends one at least every five minutes, and the daemon wakes on it).
//!
//! It shares the interruption budget (kind `break-nudge`, `friday mute
//! break-nudge`). Three dismissals ("Not now", or closing the notice) switch it
//! off by itself and say so once; "Never" switches it off at once; a notice that
//! simply runs out unanswered counts for nothing. `friday breaks on` starts the
//! count again.
//!
//! The daemon runs [`tick`] on one timer to the answer it gives (the moment the
//! next nudge could be due; nothing polls) and wakes on a presence report. The
//! clock is always passed in.

use std::path::{Path, PathBuf};

use chrono::{Local, TimeZone};
use serde::{Deserialize, Serialize};

use crate::presence::{self, Presence};

pub const FEATURE: &str = "break-nudge";
/// The interruption budget's kind for the notice (`friday mute break-nudge`).
pub const BUDGET_KIND: &str = "break-nudge";
/// In the config folder: the minutes of unbroken work before a nudge.
pub const EVERY_FILE: &str = "break-nudge-every";
pub const DEFAULT_EVERY_MIN: i64 = 90;
pub const MIN_EVERY_MIN: i64 = 30;
pub const MAX_EVERY_MIN: i64 = 480;
/// At most this many nudges in a local day.
pub const DAY_MAX: usize = 2;
/// This many dismissals switch it off.
pub const DISMISSALS_OFF: u32 = 3;
/// How long the notice stays up.
const SHOW_SECS: i64 = 20;
/// A report this much later than the one before starts the stretch over (the
/// shell reports at least every five minutes; this is the presence module's
/// own limit for "unknown").
const REPORT_GAP: i64 = 15 * 60;
/// A nudge held back by the budget is tried again this much later.
const RETRY_SECS: i64 = 30 * 60;
/// The daemon's timer never sleeps longer than this in one go, so a computer
/// that was suspended (a monotonic timer does not count that) catches up.
const LONGEST_SLEEP_SECS: i64 = 3600;
const STATE: &str = "break-nudge.json";

// ---- the person's setting -----------------------------------------------------

/// The minutes of unbroken work before a nudge.
pub fn every_minutes(config_dir: &Path) -> i64 {
    std::fs::read_to_string(config_dir.join(EVERY_FILE))
        .ok()
        .and_then(|t| t.trim().parse::<i64>().ok())
        .filter(|m| (MIN_EVERY_MIN..=MAX_EVERY_MIN).contains(m))
        .unwrap_or(DEFAULT_EVERY_MIN)
}

// ---- the state ----------------------------------------------------------------

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct State {
    /// When the current unbroken stretch of work began.
    #[serde(default)]
    pub streak_start: Option<i64>,
    /// When the shell last reported.
    #[serde(default)]
    pub last_seen: i64,
    /// The last nudge shown (a stretch is nudged again only that much later).
    #[serde(default)]
    pub last_nudge: Option<i64>,
    /// When nudges were shown, the last three days.
    #[serde(default)]
    pub shown: Vec<i64>,
    /// A nudge is on screen since this time.
    #[serde(default)]
    pub pending: Option<i64>,
    /// Dismissals since it was turned on.
    #[serde(default)]
    pub dismissals: u32,
}

pub fn load(state_dir: &Path) -> State {
    std::fs::read(state_dir.join(STATE))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

fn save(state_dir: &Path, s: &State) {
    let _ = crate::reflex::write_atomic(
        &state_dir.join(STATE),
        &serde_json::to_vec(s).unwrap_or_default(),
    );
}

fn day_of(ts: i64) -> String {
    Local
        .timestamp_opt(ts, 0)
        .earliest()
        .map_or_else(String::new, |d| d.format("%Y-%m-%d").to_string())
}

fn next_midnight(now: i64) -> i64 {
    Local
        .timestamp_opt(now, 0)
        .earliest()
        .and_then(|d| d.date_naive().succ_opt())
        .and_then(|d| d.and_hms_opt(0, 0, 0))
        .and_then(|t| Local.from_local_datetime(&t).earliest())
        .map_or(now + 86_400, |d| d.timestamp())
}

// ---- the stretch --------------------------------------------------------------

/// Called with every presence report (after it is saved). Does nothing when the
/// switch is off. Away (five minutes without input) ends the stretch; the first
/// report after that, or after a silence, starts a new one.
pub fn observe(state_dir: &Path, enabled: bool, p: &Presence, now: i64) {
    if !enabled {
        return;
    }
    let mut s = load(state_dir);
    let silent = s.last_seen > 0 && now - s.last_seen > REPORT_GAP;
    if p.state == "away" {
        s.streak_start = None;
    } else if s.streak_start.is_none() || silent {
        s.streak_start = Some(now);
    }
    s.last_seen = now;
    s.shown.retain(|t| now - t < 3 * 86_400);
    save(state_dir, &s);
}

/// The moment the next nudge could be due, when a stretch is being counted.
fn due_at(s: &State, every: i64) -> Option<i64> {
    let start = s.streak_start?;
    Some(start.max(s.last_nudge.unwrap_or(0)) + every)
}

/// Whether a presence report should wake the daemon: it is on and a nudge could
/// be due by now.
pub fn wants_nudge(state_dir: &Path, config_dir: &Path, enabled: bool, now: i64) -> bool {
    enabled && due_at(&load(state_dir), every_minutes(config_dir) * 60).is_some_and(|d| now >= d)
}

// ---- what it does to the world -------------------------------------------------

/// One program the nudge may run. There is exactly one kind of program: the
/// desktop notice.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Command {
    pub program: String,
    pub args: Vec<String>,
    /// Whether the answer (a button, a close) is waited for.
    pub wait: bool,
}

/// The one line with its two buttons.
pub fn nudge_command(text: &str) -> Command {
    Command {
        program: "notify-send".into(),
        args: [
            "--app-name=FRIDAY",
            "--wait",
            &format!("--expire-time={}", SHOW_SECS * 1000),
            "--action=later=Not now",
            "--action=never=Never",
            "--",
            "FRIDAY",
            text,
        ]
        .map(String::from)
        .to_vec(),
        wait: true,
    }
}

/// A plain notice with no buttons.
pub fn notice_command(text: &str) -> Command {
    Command {
        program: "notify-send".into(),
        args: [
            "--app-name=FRIDAY",
            "--expire-time=20000",
            "--",
            "FRIDAY",
            text,
        ]
        .map(String::from)
        .to_vec(),
        wait: false,
    }
}

/// What the daemon runs. A test records the commands.
pub trait Effects {
    fn run(&self, c: &Command);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    NotNow,
    Never,
    /// The notice was closed by hand before its time ran out.
    Closed,
    /// It ran out, or could not be shown.
    Ignored,
}

/// The answer from what `notify-send --wait` printed and how long it took.
pub fn classify(stdout: &str, shown_ms: u128, ok: bool) -> Answer {
    if !ok {
        return Answer::Ignored;
    }
    match stdout.trim() {
        "later" => Answer::NotNow,
        "never" => Answer::Never,
        _ if shown_ms + 2000 < (SHOW_SECS as u128) * 1000 => Answer::Closed,
        _ => Answer::Ignored,
    }
}

fn ledger_note(state_dir: &Path, now: i64, what: &str) {
    crate::action_log::append(
        state_dir,
        &serde_json::json!({
            "ts": crate::reflex::rfc3339(now), "verb": "break-nudge", "tool": "break-nudge",
            "action": what, "ok": true,
        }),
    );
}

/// The person's answer. A dismissal is counted; the third switches the nudge
/// off and returns the one notice that says so.
pub fn answer(state_dir: &Path, config_dir: &Path, a: Answer, now: i64) -> Option<Command> {
    let mut s = load(state_dir);
    s.pending = None;
    let mut notice = None;
    match a {
        Answer::NotNow | Answer::Closed => {
            s.dismissals += 1;
            if s.dismissals == DISMISSALS_OFF {
                let _ = crate::features::disable_in(config_dir, FEATURE);
                ledger_note(
                    state_dir,
                    now,
                    "switched break nudges off after three dismissals",
                );
                notice = Some(notice_command(
                    "Break nudges are off now: you dismissed three. friday breaks on turns them back on.",
                ));
            }
        }
        Answer::Never => {
            let _ = crate::features::disable_in(config_dir, FEATURE);
            ledger_note(state_dir, now, "switched break nudges off at your word");
        }
        Answer::Ignored => {}
    }
    save(state_dir, &s);
    notice
}

// ---- the tick -----------------------------------------------------------------

pub struct Env<'a> {
    pub state_dir: &'a Path,
    pub config_dir: &'a Path,
    pub now: i64,
    /// The `break-nudge` switch.
    pub on: bool,
    pub private: bool,
}

impl<'a> Env<'a> {
    /// The real switch and private-mode state.
    pub fn real(state_dir: &'a Path, config_dir: &'a Path, now: i64) -> Env<'a> {
        Env {
            state_dir,
            config_dir,
            now,
            on: crate::features::opt_in_on_dir(config_dir, FEATURE),
            private: crate::reflex_run::private_now(state_dir, config_dir),
        }
    }
}

/// Why a nudge must wait now, from the last report and the quiet settings.
fn hold(state_dir: &Path, now: i64, p: &Presence) -> Option<&'static str> {
    if let Some(r) = presence::hold_reason(state_dir, now) {
        return Some(r);
    }
    match &p.holds {
        None => Some("the shell has not said what is on screen"),
        Some(h) => h.first().map(|x| match x.as_str() {
            "video" => "a screen share or a camera is on",
            "full" => "a full screen window",
            "dnd" => "do not disturb is on",
            "busy" => "you are typing",
            _ => "the shell asked for quiet",
        }),
    }
}

/// Shows the nudge when it is due and nothing holds it, and returns when it next
/// needs to run (`None`: nothing is waiting on a date; a presence report wakes it).
pub fn tick(env: &Env, fx: &dyn Effects) -> Option<i64> {
    if !env.on {
        return None;
    }
    let now = env.now;
    let every = every_minutes(env.config_dir) * 60;
    let mut s = load(env.state_dir);
    let start = s.streak_start?;
    // No recent report, or away: nothing is being worked.
    let p = presence::current(env.state_dir, now)?;
    if p.state == "away" {
        return None;
    }
    let due = due_at(&s, every)?;
    if now < due {
        return Some(due);
    }
    let today = day_of(now);
    if s.shown.iter().filter(|t| day_of(**t) == today).count() >= DAY_MAX {
        return Some(next_midnight(now));
    }
    if let Some(at) = s.pending.filter(|t| now - t < 5 * 60) {
        return Some(at + 5 * 60);
    }
    if env.private || env.state_dir.join("panic").exists() {
        return None;
    }
    if hold(env.state_dir, now, &p).is_some() {
        // A quiet lease has a known end; the rest is ended by a later report.
        return crate::shell_state::quiet_end_in(env.state_dir).filter(|e| *e > now);
    }
    if crate::interrupt_budget::is_muted_in(env.state_dir, BUDGET_KIND) {
        return None;
    }
    if !crate::interrupt_budget::allow(env.state_dir, BUDGET_KIND, now) {
        return Some(now + RETRY_SECS);
    }
    // Never says more minutes than were worked.
    let minutes = (now - start) / 60 / 5 * 5;
    s.shown.push(now);
    s.last_nudge = Some(now);
    s.pending = Some(now);
    save(env.state_dir, &s);
    fx.run(&nudge_command(&format!(
        "You've been at it for {minutes} minutes. A short break?"
    )));
    ledger_note(
        env.state_dir,
        now,
        "showed a break nudge and did nothing else",
    );
    Some(now + every)
}

// ---- the daemon's side ----------------------------------------------------------

static NUDGE: tokio::sync::Notify = tokio::sync::Notify::const_new();

/// Wakes the daemon's break timer (a presence report, a setting that changed).
pub fn wake() {
    NUDGE.notify_one();
}

/// The fields are read by the Linux notice only.
#[cfg_attr(not(all(target_os = "linux", not(test))), allow(dead_code))]
struct RealFx {
    state_dir: PathBuf,
    config_dir: PathBuf,
}

/// Runs the notice (Linux). A nudge waits for the answer in the background and
/// hands it to [`answer`].
#[cfg(all(target_os = "linux", not(test)))]
impl Effects for RealFx {
    fn run(&self, c: &Command) {
        let Ok(handle) = tokio::runtime::Handle::try_current() else {
            return;
        };
        let (c, sd, cd) = (c.clone(), self.state_dir.clone(), self.config_dir.clone());
        handle.spawn(async move {
            let started = std::time::Instant::now();
            let out = tokio::process::Command::new(&c.program)
                .args(&c.args)
                .stdin(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .kill_on_drop(true)
                .output()
                .await;
            if !c.wait {
                return;
            }
            let (text, ok) = match &out {
                Ok(o) => (
                    String::from_utf8_lossy(&o.stdout).into_owned(),
                    o.status.success(),
                ),
                Err(_) => (String::new(), false),
            };
            let a = classify(&text, started.elapsed().as_millis(), ok);
            if let Some(notice) = answer(&sd, &cd, a, chrono::Local::now().timestamp()) {
                let _ = tokio::process::Command::new(&notice.program)
                    .args(&notice.args)
                    .stdin(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null())
                    .kill_on_drop(true)
                    .status()
                    .await;
            }
        });
    }
}

#[cfg(not(all(target_os = "linux", not(test))))]
impl Effects for RealFx {
    fn run(&self, _c: &Command) {}
}

fn tick_now(state_dir: &Path) -> Option<i64> {
    let config = crate::features::config_dir();
    let env = Env::real(state_dir, &config, chrono::Local::now().timestamp());
    tick(
        &env,
        &RealFx {
            state_dir: state_dir.to_path_buf(),
            config_dir: config.clone(),
        },
    )
}

/// Started by the daemon: one timer to the date [`tick`] gives (at most an hour
/// ahead, see [`LONGEST_SLEEP_SECS`]), or a wake from [`wake`]. With no date it
/// waits for a wake only.
pub fn start(state_dir: PathBuf) {
    tokio::spawn(async move {
        loop {
            let sd = state_dir.clone();
            let next = tokio::task::spawn_blocking(move || tick_now(&sd))
                .await
                .ok()
                .flatten();
            match next {
                Some(at) => {
                    let secs = (at - chrono::Local::now().timestamp()).clamp(60, LONGEST_SLEEP_SECS)
                        as u64;
                    tokio::select! {
                        _ = tokio::time::sleep(std::time::Duration::from_secs(secs)) => {}
                        _ = NUDGE.notified() => {}
                    }
                }
                None => NUDGE.notified().await,
            }
        }
    });
}

// ---- the CLI --------------------------------------------------------------------

const NEEDS_PERSON: &str = "That needs you at a terminal: break nudges can only be turned on by you typing it yourself (not an agent, a mission, a standing task or a pipe). Nothing was changed.";

pub const USAGE: &str = "Usage: friday breaks [on | off | status | every <minutes>]";

fn status(env: &Env) -> String {
    if !env.on {
        return "Break nudges: off (friday breaks on).".into();
    }
    let every = every_minutes(env.config_dir);
    let s = load(env.state_dir);
    let today = day_of(env.now);
    let shown = s.shown.iter().filter(|t| day_of(**t) == today).count();
    let mut out = vec![
        format!(
            "Break nudges: on, after {every} minutes of work with no gap of 5 minutes without input, at most {DAY_MAX} a day."
        ),
        format!(
            "Today: {shown} of {DAY_MAX} shown. Dismissed so far: {} of {DISMISSALS_OFF} (the third switches it off).",
            s.dismissals
        ),
    ];
    out.push(match s.streak_start {
        Some(t) if presence::current(env.state_dir, env.now).is_some() => {
            format!("Working for {} minutes.", (env.now - t).max(0) / 60)
        }
        _ => "Not counting yet: it starts when the shell next reports you at work.".into(),
    });
    if !crate::features::on_in_dir(env.config_dir, "presence") {
        out.push(
            "Presence is off, so nothing can be measured (friday feature presence on).".into(),
        );
    }
    out.push("It is a timer only: no camera, no microphone, no posture. It never locks, mutes, dims or blocks anything.".into());
    out.join("\n")
}

/// Runs one `friday breaks ...` command (`args` is what follows `breaks`).
/// `person` says turning it on may go through (a person at a terminal, not an
/// agent, a mission, a standing task or a pipe).
pub fn cli(
    state_dir: &Path,
    config_dir: &Path,
    now: i64,
    args: &[String],
    person: bool,
) -> Result<String, String> {
    let a: Vec<&str> = args.iter().map(String::as_str).collect();
    let env = Env::real(state_dir, config_dir, now);
    let out = match a.as_slice() {
        [] | ["status"] => return Ok(status(&env)),
        ["on"] => {
            if !person {
                return Err(NEEDS_PERSON.into());
            }
            crate::features::enable_in(config_dir, FEATURE).map_err(|e| e.to_string())?;
            // A fresh start: no old stretch, no old dismissals.
            save(state_dir, &State::default());
            format!(
                "Break nudges are on: after {} minutes of work with no gap of 5 minutes, one line with Not now and Never, at most {DAY_MAX} a day. Three dismissals switch it off again. It counts from the shell's next presence report, never uses a camera, a microphone or posture, and never locks, mutes or dims anything.",
                every_minutes(config_dir)
            )
        }
        ["off"] => {
            let _ = std::fs::remove_file(config_dir.join(FEATURE));
            "Break nudges are off.".into()
        }
        ["every", n] => {
            let m: i64 = n
                .parse()
                .ok()
                .filter(|m| (MIN_EVERY_MIN..=MAX_EVERY_MIN).contains(m))
                .ok_or_else(|| {
                    format!(
                        "{n} is not a number of minutes from {MIN_EVERY_MIN} to {MAX_EVERY_MIN}. {USAGE}"
                    )
                })?;
            std::fs::create_dir_all(config_dir).map_err(|e| e.to_string())?;
            std::fs::write(config_dir.join(EVERY_FILE), format!("{m}\n"))
                .map_err(|e| e.to_string())?;
            format!("Break nudges come after {m} minutes of work with no gap of 5 minutes.")
        }
        _ => return Err(USAGE.into()),
    };
    // The daemon looks at its dates again.
    crate::reflex_run::nudge(state_dir);
    Ok(out)
}

#[cfg(test)]
mod tests;
