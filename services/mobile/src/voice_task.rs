//! Talking to a task that is running, and hearing when it is done.
//!
//! Three small things on FRIDAY's own voice (no new model, nothing leaves the
//! computer), each behind its own switch:
//!
//! - `voice-steer`: "cancel that" stops the goal in flight (only that one, not
//!   `friday panic`), "no, I meant X" or "change that to X" leaves X as a note
//!   for the running agent run or mission (the same notes as `friday agents
//!   say` and `friday mission say`, applied at the next step), and "resume"
//!   within a minute of a cancel starts it again when the runner can.
//! - `voice-done-summary`: one plain sentence (at most 25 words) when an agent
//!   run FRIDAY supervised ends, spoken only when the person is at the
//!   computer.
//! - `voice-progress-notes` (off until turned on): during a run longer than 90
//!   seconds, at most one short line every 2 minutes, at a turn boundary (no
//!   timer).
//!
//! Spoken output needs spoken answers on (`friday voice speak on`) and never
//! happens in private mode. A reply to what the person just said is exempt from
//! the interrupt budget (they asked); the summary and the progress notes are
//! proactive and go through it.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI64, Ordering};

use serde::{Deserialize, Serialize};

/// A cancel can be taken back for this long.
pub const RESUME_WINDOW: i64 = 60;
/// The most words in a spoken summary.
pub const SUMMARY_WORDS: usize = 25;
/// A run must be this old before it is "long" (seconds).
pub const LONG_RUN: i64 = 90;
/// The least time between two progress notes (seconds).
pub const NOTE_EVERY: i64 = 120;

/// How plainly a cancel names the task.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Weight {
    /// "stop" or "cancel" alone.
    Bare,
    /// "cancel that", "stop it".
    That,
    /// "cancel the task", "stop that goal".
    Named,
}

/// What a spoken sentence asks of a running task.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Intent {
    Cancel(Weight),
    Resume,
    /// The instruction to leave for the task, in the person's words.
    Steer(String),
}

/// A word without punctuation or apostrophes, lower case ("I'm," is "im").
fn bare(token: &str) -> String {
    token
        .chars()
        .filter(|c| c.is_alphanumeric())
        .collect::<String>()
        .to_lowercase()
}

const CANCELS: &[(&str, Weight)] = &[
    ("stop", Weight::Bare),
    ("cancel", Weight::Bare),
    ("stop that", Weight::That),
    ("cancel that", Weight::That),
    ("stop it", Weight::That),
    ("cancel it", Weight::That),
    ("stop the task", Weight::Named),
    ("cancel the task", Weight::Named),
    ("stop that task", Weight::Named),
    ("cancel that task", Weight::Named),
    ("stop the goal", Weight::Named),
    ("cancel the goal", Weight::Named),
    ("stop that goal", Weight::Named),
    ("cancel that goal", Weight::Named),
];

const RESUMES: &[&str] = &[
    "resume",
    "resume that",
    "resume it",
    "resume the task",
    "resume the goal",
];

/// What follows these words is the new instruction. "No" comes first on the
/// "I meant" forms so "I meant to call her" is never one.
const STEERS: &[&str] = &[
    "no i meant",
    "no i mean",
    "no actually i meant",
    "no wait i meant",
    "change that to",
    "change it to",
    "change the task to",
    "change the goal to",
];

/// The most words in a steering note.
const STEER_WORDS: usize = 40;

/// What `text` asks of a running task, or `None`: only whole phrases from the
/// lists above count, never a command inside a longer sentence.
pub fn parse(text: &str) -> Option<Intent> {
    let mut tokens: Vec<(&str, String)> = text
        .split_whitespace()
        .map(|t| (t, bare(t)))
        .filter(|(_, b)| !b.is_empty())
        .collect();
    if tokens.first().is_some_and(|(_, b)| b == "please") {
        tokens.remove(0);
    }
    let norm: Vec<&str> = tokens.iter().map(|(_, b)| b.as_str()).collect();
    // "cancel that please", "stop now": a polite or hurried end is no change.
    let short = match norm.last() {
        Some(&"please") | Some(&"now") => &norm[..norm.len() - 1],
        _ => &norm[..],
    };
    let short = short.join(" ");
    if let Some((_, w)) = CANCELS.iter().find(|(p, _)| *p == short) {
        return Some(Intent::Cancel(*w));
    }
    if RESUMES.contains(&short.as_str()) {
        return Some(Intent::Resume);
    }
    let joined = norm.join(" ");
    for prefix in STEERS {
        let n = prefix.split(' ').count();
        if norm.len() > n && joined.starts_with(&format!("{prefix} ")) {
            // The person's own words, from the token after the prefix.
            let rest: Vec<&str> = tokens[n..].iter().map(|(t, _)| *t).collect();
            if rest.len() > STEER_WORDS {
                return None;
            }
            let said = rest
                .join(" ")
                .trim_matches(|c: char| !c.is_alphanumeric())
                .to_string();
            return (!said.is_empty()).then_some(Intent::Steer(said));
        }
    }
    None
}

/// Words that mean a token is code or a path, not something to say aloud.
fn spoken_unfriendly(token: &str) -> bool {
    if token.contains([
        '/', '\\', '~', '`', '{', '}', '(', ')', '[', ']', '<', '>', '=', '|', '$',
    ]) {
        return true;
    }
    let t = token.trim_end_matches(['.', ',', ';', ':']);
    match t.rsplit_once('.') {
        // A file name: "README.md", "main.rs".
        Some((stem, ext)) => {
            !stem.is_empty()
                && !ext.is_empty()
                && ext.len() <= 5
                && ext.chars().all(|c| c.is_ascii_alphanumeric())
        }
        None => false,
    }
}

const TRAILING: &[&str] = &[
    "and", "then", "to", "in", "of", "the", "a", "an", "for", "with", "on", "at", "into", "from",
    "by",
];

/// `text` for the ear: no paths or code, markdown marks gone, at most
/// `max_words` words, never ending on a dangling "to".
pub fn plain(text: &str, max_words: usize) -> String {
    let mut words: Vec<String> = text
        .split_whitespace()
        .map(|w| w.trim_matches(['*', '_', '#', '>', '-']).to_string())
        .filter(|w| !w.is_empty() && !spoken_unfriendly(w))
        .collect();
    words.truncate(max_words);
    while words
        .last()
        .is_some_and(|w| TRAILING.contains(&bare(w).as_str()))
    {
        words.pop();
    }
    let mut out = words.join(" ");
    out.truncate(out.trim_end_matches([',', ';', ':', '.']).len());
    out
}

/// The first sentence of an agent's last words.
fn first_sentence(summary: &str) -> String {
    let line = summary
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("");
    let mut end = line.len();
    for (i, _) in line.match_indices(['.', '!', '?']) {
        let after = line[i + 1..].chars().next();
        if after.is_none_or(char::is_whitespace) {
            end = i;
            break;
        }
    }
    line[..end].to_string()
}

/// Ends a sentence with one full stop, at most [`SUMMARY_WORDS`] words.
fn finish_sentence(text: &str) -> String {
    let mut words: Vec<&str> = text.split_whitespace().collect();
    words.truncate(SUMMARY_WORDS);
    let mut out = words.join(" ");
    out.truncate(out.trim_end_matches([',', ';', ':', '.', '!', '?']).len());
    if out.is_empty() {
        return out;
    }
    out.push('.');
    out
}

/// The one sentence for a run that ended, from what the agent said (else what
/// was asked), without a model: "opencode finished: Added a README to the
/// site." At most 25 words, no paths or code.
pub fn done_sentence(agent: &str, request: &str, summary: &str, failed: bool) -> String {
    let said = plain(&first_sentence(summary), 18);
    let said = if said.split_whitespace().count() >= 3 {
        said
    } else {
        plain(request, 14)
    };
    let verb = if failed {
        "stopped before it finished"
    } else {
        "finished"
    };
    let agent = plain(agent, 2);
    let head = if agent.is_empty() {
        "The agent"
    } else {
        &agent
    };
    if said.is_empty() {
        return finish_sentence(&format!("{head} {verb}"));
    }
    if failed {
        return finish_sentence(&format!("{head} stopped: {said}"));
    }
    finish_sentence(&format!("{head} {verb}: {said}"))
}

/// A short line for a run still going: "Still working on the downloads
/// folder, 40 files changed."
pub fn progress_sentence(request: &str, changed: usize) -> String {
    let topic = plain(request, 8);
    let topic = if topic.is_empty() { "it" } else { &topic };
    let files = match changed {
        0 => String::new(),
        1 => ", 1 file changed".to_string(),
        n => format!(", {n} files changed"),
    };
    finish_sentence(&format!("Still working on {topic}{files}"))
}

/// Whether a progress note is due: the run is long and the last note (any
/// run's) is old enough.
pub fn progress_due(started: i64, last_note: i64, now: i64) -> bool {
    now - started >= LONG_RUN && now - last_note >= NOTE_EVERY
}

/// What a line is, for the gate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Line {
    /// An answer to what the person just said.
    Reply,
    /// A run ended.
    Done,
    /// A run is still going.
    Progress,
}

/// The facts that decide whether FRIDAY may speak.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Gate {
    /// Spoken answers are on and a voice is installed.
    pub speak_ready: bool,
    pub private: bool,
    /// `active`, `in-call` or `away`; `None` when nothing recent says.
    pub presence: Option<String>,
    /// On a call, quiet is on, or it is quiet hours.
    pub held: bool,
    /// FRIDAY is already speaking.
    pub speaking: bool,
}

/// Whether `line` may be spoken. A reply only needs spoken answers on and no
/// private mode; the others also need the person at the computer (not away,
/// not on a call: an open microphone also means they may be talking) and no
/// other speech under way. Unknown presence waits, it is not guessed.
pub fn may_speak(g: &Gate, line: Line) -> bool {
    if !g.speak_ready || g.private {
        return false;
    }
    match line {
        Line::Reply => true,
        Line::Done | Line::Progress => {
            !g.held && !g.speaking && g.presence.as_deref() == Some("active")
        }
    }
}

/// Whether private mode is on: the environment, the daemon's state, or the
/// settings file.
pub fn private_on(state_dir: &Path) -> bool {
    let on = |v: &str| v == "1" || v.eq_ignore_ascii_case("true");
    if std::env::var("FRIDAY_PRIVATE").is_ok_and(|v| on(&v)) {
        return true;
    }
    let state = std::fs::read(state_dir.join("state.json"))
        .ok()
        .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok());
    if state.is_some_and(|s| s["private"] == true) {
        return true;
    }
    std::fs::read_to_string(crate::features::config_dir().join("friday.env"))
        .unwrap_or_default()
        .lines()
        .any(|l| {
            l.strip_prefix("FRIDAY_PRIVATE=")
                .is_some_and(|v| on(v.trim()))
        })
}

impl Gate {
    pub fn now(state_dir: &Path, now: i64) -> Gate {
        let ready = crate::features::config_dir().join("speak").is_file()
            && crate::speech::detect(&crate::speech::voice_dir()).is_some();
        Gate {
            speak_ready: ready,
            private: private_on(state_dir),
            presence: crate::presence::current(state_dir, now).map(|p| p.state),
            held: crate::presence::hold_reason(state_dir, now).is_some(),
            speaking: crate::speech::speaking(),
        }
    }
}

/// Speaks `text` with FRIDAY's voice in its own process, so a stop key or "hey
/// Friday, stop" ends it like any answer.
fn say_detached(text: &str) {
    let _ = std::process::Command::new("friday-ctl")
        .arg("say")
        .arg(text)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map(|mut c| std::thread::spawn(move || c.wait()));
}

/// Speaks a proactive line (`kind` is its interrupt-budget kind) when the
/// gate and the budget allow, with `speak` doing the speaking. True if it
/// was spoken. The budget is asked last: it counts what it allows.
fn announce_with(
    state_dir: &Path,
    now: i64,
    gate: &Gate,
    line: Line,
    text: &str,
    speak: impl FnOnce(&str),
) -> bool {
    if text.is_empty() || !may_speak(gate, line) {
        return false;
    }
    let kind = match line {
        Line::Progress => "voice-progress",
        _ => "voice-done",
    };
    if !crate::interrupt_budget::allow(state_dir, kind, now) {
        return false;
    }
    speak(text);
    true
}

/// Speaks the sentence for a run that ended (`voice-done-summary`). Otherwise
/// it waits in the card the run already left.
pub fn announce_done(state_dir: &Path, sentence: &str) {
    if !crate::features::on("voice-done-summary") {
        return;
    }
    let now = chrono::Local::now().timestamp();
    announce_with(
        state_dir,
        now,
        &Gate::now(state_dir, now),
        Line::Done,
        sentence,
        say_detached,
    );
}

static LAST_NOTE: AtomicI64 = AtomicI64::new(0);

/// At a turn boundary of a run that began at `started`: a short line when the
/// run is long and the last note is old enough (`voice-progress-notes`, off
/// until turned on). `changed` counts the files only when a note is due.
pub fn progress_note(
    state_dir: &Path,
    started: i64,
    request: &str,
    changed: impl FnOnce() -> usize,
) {
    if !crate::features::opt_in_on("voice-progress-notes") {
        return;
    }
    let now = chrono::Local::now().timestamp();
    if !progress_due(started, LAST_NOTE.load(Ordering::Relaxed), now) {
        return;
    }
    let text = progress_sentence(request, changed());
    if announce_with(
        state_dir,
        now,
        &Gate::now(state_dir, now),
        Line::Progress,
        &text,
        say_detached,
    ) {
        LAST_NOTE.store(now, Ordering::Relaxed);
    }
}

/// What kind of task is running.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    /// A goal in flight (an ask or a look).
    Goal,
    /// A goal that is a mission's look (the id is the mission's).
    Mission,
    /// A coding-agent run.
    Agent,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Task {
    pub kind: Kind,
    pub id: String,
    /// Words for the ear.
    pub title: String,
}

/// What runs and what can be done to it; a fake one stands in for tests.
pub trait Runner {
    /// The goal in flight (a mission's look when it is one).
    fn goal(&self) -> Option<Task>;
    /// The newest agent run still going.
    fn agent(&self) -> Option<Task>;
    fn cancel(&self, task: &Task) -> Result<(), String>;
    /// Leaves `text` for the task; says when it will reach it.
    fn steer(&self, task: &Task, text: &str, now: i64) -> Result<String, String>;
    fn can_resume(&self, task: &Task) -> bool;
    fn resume(&self, task: &Task) -> Result<(), String>;
}

#[derive(Debug, Serialize, Deserialize)]
struct Cancelled {
    task: Task,
    at: i64,
}

fn cancelled_file(state_dir: &Path) -> PathBuf {
    state_dir.join("voice-task.json")
}

fn load_cancelled(state_dir: &Path) -> Option<Cancelled> {
    serde_json::from_slice(&std::fs::read(cancelled_file(state_dir)).ok()?).ok()
}

fn save_cancelled(state_dir: &Path, c: Option<&Cancelled>) {
    let path = cancelled_file(state_dir);
    match c {
        Some(c) => {
            let _ = std::fs::create_dir_all(state_dir);
            let _ = std::fs::write(path, serde_json::to_vec(c).unwrap_or_default());
        }
        None => {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// What to say for `intent`, after doing it; `None` when it is not for any
/// running task (it then goes on as an ordinary ask). `speaking` is FRIDAY
/// talking just now: then only a cancel that names the task counts, so "hey
/// Friday, stop that" just ends the speech.
pub fn handle(
    state_dir: &Path,
    runner: &dyn Runner,
    intent: &Intent,
    speaking: bool,
    now: i64,
) -> Option<String> {
    match intent {
        Intent::Cancel(weight) => {
            if speaking && *weight != Weight::Named {
                return None;
            }
            let Some(goal) = runner.goal() else {
                // Only a cancel that names the task is answered when nothing
                // can be cancelled: "stop" alone may mean anything.
                return (*weight == Weight::Named && runner.agent().is_some()).then(|| {
                    "I can't stop a coding agent by voice yet. Say hey Friday, panic, or press the panic key to stop everything.".to_string()
                });
            };
            if runner.cancel(&goal).is_err() {
                return Some(format!("I couldn't cancel {}.", goal.title));
            }
            let resumable = runner.can_resume(&goal);
            save_cancelled(
                state_dir,
                Some(&Cancelled {
                    task: goal.clone(),
                    at: now,
                }),
            );
            Some(if resumable {
                format!("Cancelled {}. Say resume to continue.", goal.title)
            } else {
                format!("Cancelled {}.", goal.title)
            })
        }
        Intent::Resume => {
            let c = load_cancelled(state_dir)?;
            save_cancelled(state_dir, None);
            if now - c.at > RESUME_WINDOW {
                return Some(format!(
                    "That was over a minute ago. Ask again to start {} over.",
                    c.task.title
                ));
            }
            if !runner.can_resume(&c.task) {
                return Some(format!(
                    "I can't pick {} up where it stopped. Ask again to start it over.",
                    c.task.title
                ));
            }
            Some(match runner.resume(&c.task) {
                Ok(()) => format!("Resuming {}.", c.task.title),
                Err(_) => format!("I couldn't resume {}.", c.task.title),
            })
        }
        Intent::Steer(text) => {
            let goal = runner.goal();
            let target = goal
                .clone()
                .filter(|g| g.kind == Kind::Mission)
                .or_else(|| runner.agent());
            let Some(target) = target else {
                return goal.map(|g| {
                    format!(
                        "I can't change {} while it runs. Say cancel that to stop it.",
                        g.title
                    )
                });
            };
            Some(match runner.steer(&target, text, now) {
                Ok(how) => how,
                Err(_) => format!("I couldn't pass that to {}.", target.title),
            })
        }
    }
}

/// The real runner: the daemon's state file, the agent runs folder and the
/// standing tasks.
pub struct Real {
    pub state_dir: PathBuf,
    pub runs_dir: PathBuf,
    pub store: PathBuf,
    /// `friday-ctl`, which cancels the goal in flight.
    pub ctl: PathBuf,
}

fn title_of(text: &str) -> String {
    let t = plain(text, 8);
    if t.is_empty() {
        "the task".into()
    } else {
        t
    }
}

impl Real {
    pub fn new() -> Real {
        let state = crate::shell_state::ShellState::default_path();
        Real {
            state_dir: state.parent().map(Path::to_path_buf).unwrap_or_default(),
            runs_dir: crate::agent_runs::runs_dir(),
            store: crate::standing::store_path(),
            ctl: std::env::current_exe().unwrap_or_else(|_| "friday-ctl".into()),
        }
    }
}

impl Default for Real {
    fn default() -> Self {
        Self::new()
    }
}

impl Runner for Real {
    fn goal(&self) -> Option<Task> {
        let st: crate::shell_state::ShellState =
            serde_json::from_slice(&std::fs::read(self.state_dir.join("state.json")).ok()?).ok()?;
        let g = st.current.filter(|g| g.active && !g.id.is_empty())?;
        let missions: Vec<crate::standing::Task> = crate::standing::Store::load(&self.store)
            .tasks
            .into_iter()
            .filter(|t| t.mission.is_some() && !t.goal.is_empty() && g.goal.contains(&t.goal))
            .collect();
        // Exactly one match, or it is not guessed to be a mission's look.
        if let [m] = missions.as_slice() {
            return Some(Task {
                kind: Kind::Mission,
                id: m.id.clone(),
                title: title_of(&m.goal),
            });
        }
        Some(Task {
            kind: Kind::Goal,
            id: g.id,
            title: title_of(&g.goal),
        })
    }

    fn agent(&self) -> Option<Task> {
        use crate::agent_runs::Status;
        crate::agent_runs::list(&self.runs_dir)
            .into_iter()
            .find(|r| {
                matches!(
                    r.status,
                    Status::Running | Status::Queued | Status::WaitingForYou
                )
            })
            .map(|r| Task {
                kind: Kind::Agent,
                id: r.id,
                title: title_of(&r.request),
            })
    }

    fn cancel(&self, _task: &Task) -> Result<(), String> {
        // The daemon matches the goal it reports as in flight.
        let ok = std::process::Command::new(&self.ctl)
            .arg("cancel")
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .is_ok_and(|s| s.success());
        ok.then_some(()).ok_or_else(|| "not cancelled".into())
    }

    fn steer(&self, task: &Task, text: &str, now: i64) -> Result<String, String> {
        match task.kind {
            Kind::Agent => {
                if !crate::features::on("agent-steer") {
                    return Err("agent-steer is off".into());
                }
                crate::agent_steer::say(&self.runs_dir, &task.id, text, now)?;
                Ok(format!(
                    "Queued for {}. It reaches the agent when its current step ends.",
                    task.title
                ))
            }
            Kind::Mission => {
                let mut store = crate::standing::Store::load(&self.store);
                let m = store
                    .tasks
                    .iter_mut()
                    .find(|t| t.id == task.id)
                    .and_then(|t| t.mission.as_mut())
                    .ok_or("the mission is gone")?;
                if !m.steer_with(text) {
                    return Err("empty".into());
                }
                store.save(&self.store).map_err(|e| e.to_string())?;
                Ok(format!(
                    "Noted for {}. Its next look follows it.",
                    task.title
                ))
            }
            Kind::Goal => Err("a goal takes no notes".into()),
        }
    }

    fn can_resume(&self, _task: &Task) -> bool {
        // A cancelled goal has no saved step to go back to.
        false
    }

    fn resume(&self, _task: &Task) -> Result<(), String> {
        Err("a goal cannot be resumed".into())
    }
}

/// Runs a spoken sentence against the real tasks, shows and (when allowed)
/// speaks the reply, and gives it back. `None` when the sentence is not a
/// command for any running task, so the caller asks it as usual.
pub fn spoken(text: &str, speaking: bool) -> Option<String> {
    if !crate::features::on("voice-steer") {
        return None;
    }
    let intent = parse(text)?;
    let real = Real::new();
    let now = chrono::Local::now().timestamp();
    let reply = handle(&real.state_dir, &real, &intent, speaking, now)?;
    crate::notify::send(&["-a", "FRIDAY", "-t", "5000", "--"], "FRIDAY", &reply);
    if may_speak(&Gate::now(&real.state_dir, now), Line::Reply) {
        say_detached(&reply);
    }
    Some(reply)
}

#[cfg(test)]
mod tests;
