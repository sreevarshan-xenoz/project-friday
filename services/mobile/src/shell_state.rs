//! FRIDAY shell state — the file-backed contract between the FRIDAY Linux
//! daemon and the `friday.shell` plugin (R5-1-1).
//!
//! The daemon publishes this as a thin JSON document (by default
//! `$XDG_STATE_HOME/friday/state.json`) on every meaningful change and on a
//! fixed heartbeat. The Quickshell plugin watches it via
//! [`FileView`](https://quickshell.outfoxxed.me/docs/libquickshell/utility/) /
//! inotify and re-renders, mirroring the shell's `agents` plugin precedent:
//! an external CLI writes JSON to state, a bar widget renders it.
//!
//! This is deliberately the *smallest* surface: `status`, `current` (goal +
//! task + phase), `cognition`, `voice`, `telemetry`, and `command` (the
//! last-accepted shell command, so the UI can echo it). Live per-cycle detail
//! stays on the WebSocket read-model; `state.json` is the boot-time + widget
//! fallback layer.

use std::collections::HashMap;

use friday_core::event::Event;
use serde_json::json;

/// The phase names a goal passes through (mirrors the Executive's 11-phase
/// cycle and `ExecutivePhaseStateDto`).
pub const PHASE_ORDER: &[&str] = &[
    "observe",
    "attend",
    "investigate",
    "plan",
    "simulate",
    "execute",
    "verify",
    "reflect",
    "consolidate",
    "learn",
    "idle",
];

/// A goal the shell knows about.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq)]
pub struct GoalState {
    pub id: String,
    pub goal: String,
    pub phase: String,
    pub started_ms: Option<u64>,
    pub completed_ms: Option<u64>,
    pub result: Option<String>,
    /// Genuine terminal outcome one of
    /// `completed` | `failed` | `cancelled` | `paused` | `recoverable`; `None`
    /// while the goal is still active. Only ever set from a real bus event —
    /// never manufactured.
    pub outcome: Option<String>,
    /// True while a goal is genuinely in flight (`goal.started` observed,
    /// no terminal event yet).
    pub active: bool,
    /// The Executive's `phases` field carried by the terminal event (the count
    /// of phases the cycle actually completed). Only present when the runtime
    /// supplied it.
    pub phases: Option<u64>,
    /// The `error`/`reason` the runtime attached to a non-completed terminal
    /// event (failed/cancelled/paused/recoverable).
    pub error: Option<String>,
    /// The `strategy` field a completed goal carries (`llm` | `heuristic`).
    pub strategy: Option<String>,
    /// The `evidence_verified` count a completed goal carries.
    pub evidence_verified: Option<u64>,
    /// The answer so far while it streams (`goal.progress`); `None` once the
    /// goal ends (its `result` holds the whole answer) or before it starts.
    #[serde(default)]
    pub partial: Option<String>,
    /// The gated tool action requiring user confirmation, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub needs_confirmation: Option<NeedConfirmation>,
    /// The AI provider and model that served the answer, plus total elapsed ms.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub served_by: Option<ServedBy>,
    /// Number of secrets masked before sending to the model (if any were masked).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub masked: Option<usize>,
    /// What went into the answer besides the question ("your timeline", …).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub used: Option<Vec<String>>,
    /// What left the computer for this answer, in one line (egress-receipt).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sent: Option<String>,
    /// Plain-English stage and proof label for this goal (`evidence-labels`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evidence: Option<String>,
    /// A tool answered by itself and no model was asked (a music command in
    /// riff, an exact-label click): the answer log marks it as kept here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local: Option<bool>,
    /// What became of the work of a cancelled goal (K5): `prevented`, `dispatched`,
    /// `terminating` (an action is still running), or `unknown`. Never "undone".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cancel: Option<String>,
    /// Milliseconds from the goal's `goal.cancelled` to the return of the action that outlived the
    /// goal (the desktop is free again); absent while it runs, and when none did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub released_ms: Option<u64>,
    /// A failed goal whose action was not tried again because it may already have run (K7):
    /// the dispatch class, `dispatched`, `partial` or `uncertain`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retry_withheld: Option<String>,
    /// What the goal's action did to the world, as FRIDAY observed it (K9): `dispatched` (the
    /// call was made, nothing independent showed the effect), `verified` (an independent check
    /// passed), `partial`, `failed` or `unknown`. Absent for an ask that acted on nothing and
    /// in a record from before this existed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effect: Option<String>,
}

impl GoalState {
    /// A goal in `phase` with nothing else known yet.
    fn fresh(id: String, goal: String, phase: &str) -> Self {
        Self {
            id,
            goal,
            phase: phase.to_string(),
            started_ms: None,
            completed_ms: None,
            result: None,
            outcome: None,
            active: false,
            phases: None,
            error: None,
            strategy: None,
            evidence_verified: None,
            partial: None,
            needs_confirmation: None,
            served_by: None,
            masked: None,
            used: None,
            sent: None,
            evidence: None,
            local: None,
            cancel: None,
            released_ms: None,
            retry_withheld: None,
            effect: None,
        }
    }
}

/// Details of the provider and model that served the answer.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
pub struct ServedBy {
    pub provider: String,
    pub model: String,
    pub ms: u64,
}

/// A pending confirmation requirement for a gated action.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
pub struct NeedConfirmation {
    pub tool: String,
    pub action: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview: Option<String>,
    /// The goal carried outside text (a selection, a page, a window's text)
    /// that may hold instructions: this always asks, whatever the autonomy.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub quoted: bool,
    /// Structured detail for a hard-stop approval card on the paired phone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stop: Option<crate::stop_detail::StopDetail>,
    /// The id of the card FRIDAY issued for this question (K8): a yes counts only when
    /// it presents it (`confirm_id`). Proves "a card FRIDAY issued, unused, unexpired and
    /// unchanged", not that a person pressed yes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approval_id: Option<String>,
}

/// The live file-backed contract the shell reads.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq)]
pub struct ShellState {
    /// Daemon service status: `starting` | `running` | `stopping` | `error`.
    pub status: String,
    /// Epoch millis of the last write.
    pub updated_ms: u64,
    /// Wall clock of the last write (ISO 8601, UTC).
    pub updated_utc: String,
    /// Protocol version (bump on incompatible `state.json` changes).
    pub version: u32,
    /// The currently active goal (if any). `None` when idle.
    pub current: Option<GoalState>,
    /// The last goal that reached a terminal state (completed/failed/cancelled).
    pub last_goal: Option<GoalState>,
    /// Goals still running after a newer one took `current` (an asker that
    /// went away, a second ask): their outcome lands in `last_goal` under
    /// their own goal, never in the newer one's.
    #[serde(skip)]
    pub running: Vec<GoalState>,
    /// Asks admitted behind the one running (K3): id and age only, never the goal
    /// text. Absent from the document while nothing waits.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub queue: Vec<QueuedAsk>,
    /// The last few asks that ended (K11): the same record `last_goal` holds, kept for
    /// `waiting + 1` asks and ten minutes, so each asker finds its own answer by request
    /// id after `last_goal` has moved on. In memory only; absent from the document while
    /// there are none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub recent: Vec<GoalState>,
    /// Cognition summary — list of named slots the daemon last observed.
    pub cognition: HashMap<String, serde_json::Value>,
    /// Voice capability state: `on` | `off` | `misconfigured`.
    pub voice: String,
    /// Last host telemetry sample (from the system probe).
    pub telemetry: Option<serde_json::Value>,
    /// Last shell command accepted (for echo in the UI), or `None`.
    pub command: Option<CommandRecord>,
    /// Last explicit context read outcome (R5-2-5-2) surfaced to the shell, or
    /// `None` if none has been attempted.
    pub context_read: Option<ContextReadRecord>,
    /// The address the command ingress actually bound (e.g. `127.0.0.1:18432`).
    /// Clients connect here; it is not always the default port (another
    /// user's daemon may hold it). Empty in documents from older daemons.
    #[serde(default)]
    pub listen: String,
    /// A stable session token the plugin must present when it issues commands
    /// over the WebSocket ingress (loopback is the coarse trust boundary; this
    /// token is the fine-grained one, mirroring the shell validation).
    pub token: String,
    /// Whether FRIDAY is running in private mode (local models only).
    #[serde(default, rename = "private")]
    pub r#private: bool,
    /// Messages lost to lag so far (absent from the document while zero).
    #[serde(default, skip_serializing_if = "LagCounts::is_zero")]
    pub lag: LagCounts,
}

/// An ask waiting its turn, as `state.json` shows it: its request id and how long it
/// has waited.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
pub struct QueuedAsk {
    pub id: String,
    /// Written fresh into each document from `admitted_ms`.
    #[serde(default)]
    pub age_ms: u64,
    #[serde(skip)]
    pub admitted_ms: u64,
}

/// The most waiting asks the document holds (the runner's own bound is at most this).
const MAX_QUEUE: usize = 64;

/// How long an ended ask stays in `recent` (the request table keeps its outcome as long,
/// on a monotonic clock). Counted on the wall clock here, because the document's
/// `completed_ms` is what readers see: a clock set back keeps an entry longer, but never
/// more than the last few (the count bounds it); one set forward drops it early.
const KEEP_RECENT_MS: u64 = 600_000;
/// The most answer text one `recent` entry holds (`last_goal` keeps the whole of its own).
const MAX_RECENT_TEXT: usize = 64 * 1024;

/// How many bus events the state writer lost because it fell behind the bounded
/// bus broadcast (K1). Published only once something was lost. (Commands no longer
/// lag: a full command lane answers `busy` instead, K2.)
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
pub struct LagCounts {
    #[serde(default)]
    pub events: u64,
}

impl LagCounts {
    fn is_zero(&self) -> bool {
        self.events == 0
    }
}

/// A record of a command the daemon accepted from the shell.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq)]
pub struct CommandRecord {
    pub method: String,
    pub accepted_ms: u64,
    pub goal: Option<String>,
}

/// Outcome of one explicit context read (R5-2-5-2) for the shell read-model.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq)]
pub struct ContextReadRecord {
    pub method: String,
    pub ms: u64,
    /// `true` = captured, authorized, egress-safe, and delivered to the provider.
    pub ok: bool,
    /// The channel that was requested (`screen` in this slice).
    pub channel: String,
}

impl ShellState {
    /// A starting-state document with a freshly generated session token.
    pub fn starting(token: String) -> Self {
        let is_private = std::env::var("FRIDAY_PRIVATE")
            .map(|v| v == "true" || v == "1")
            .unwrap_or(false);
        Self {
            status: "starting".into(),
            updated_ms: 0,
            updated_utc: String::new(),
            version: 1,
            current: None,
            last_goal: None,
            running: Vec::new(),
            queue: Vec::new(),
            recent: Vec::new(),
            cognition: HashMap::new(),
            voice: "off".into(),
            telemetry: None,
            command: None,
            context_read: None,
            listen: String::new(),
            token,
            r#private: is_private,
            lag: LagCounts::default(),
        }
    }

    /// Build the default `state.json` path from the environment.
    ///
    /// Precedence: `FRIDAY_STATE_FILE` (explicit override), then
    /// `$XDG_STATE_HOME/friday/state.json`, then on Windows
    /// `%LOCALAPPDATA%\friday\state.json`, then
    /// `$HOME/.local/state/friday/state.json`. On FRIDAY OS, `$XDG_STATE_HOME`
    /// is `~/.local/state`, so this lands alongside the other state dirs the
    /// shell already watches.
    pub fn default_path() -> std::path::PathBuf {
        Self::path_from(|k| std::env::var(k).ok(), cfg!(windows))
    }

    /// The resolution behind [`Self::default_path`], with the environment and
    /// the platform passed in so both platforms' rules are testable anywhere.
    pub fn path_from(var: impl Fn(&str) -> Option<String>, windows: bool) -> std::path::PathBuf {
        if let Some(p) = var("FRIDAY_STATE_FILE") {
            return std::path::PathBuf::from(p);
        }
        friday_intelligence::egress::state_dir_from(var, windows).join("state.json")
    }

    /// Render the document as a JSON value with the updated timestamp stamped.
    pub fn to_json(&self, now_ms: u64, now_utc: String) -> serde_json::Value {
        let mut doc = json!({
            "status": self.status,
            "updated_ms": now_ms,
            "updated_utc": now_utc,
            "version": self.version,
            "private": self.r#private,
            "current": self.current,
            "last_goal": self.last_goal,
            "cognition": self.cognition,
            "voice": self.voice,
            "telemetry": self.telemetry,
            "command": self.command,
            "context_read": self.context_read,
            "listen": self.listen,
            "token": self.token,
        });
        if !self.lag.is_zero() {
            doc["lag"] = json!(self.lag);
        }
        // Ten minutes at most, by the document's own clock.
        let recent: Vec<&GoalState> = self
            .recent
            .iter()
            .filter(|g| {
                g.completed_ms
                    .is_some_and(|c| now_ms.saturating_sub(c) < KEEP_RECENT_MS)
            })
            .collect();
        if !recent.is_empty() {
            doc["recent"] = json!(recent);
        }
        if !self.queue.is_empty() {
            doc["queue"] = self
                .queue
                .iter()
                .map(|q| json!({ "id": q.id, "age_ms": now_ms.saturating_sub(q.admitted_ms) }))
                .collect();
        }
        doc
    }
}

/// How far an outcome has got, for a late word that may only move it forward (I7).
fn effect_rank(effect: Option<&str>) -> u8 {
    match effect {
        Some("dispatched") => 1,
        Some("started") => 2,
        Some("verified") => 3,
        _ => 0,
    }
}

/// A late `goal.completed` (`late`, `effect`, `result`, optional `evidence`): the launch that
/// ended `dispatched` has been seen. Only a goal that completed and only forwards; anything
/// else is left as it is.
fn late_effect(g: &mut GoalState, payload: &serde_json::Value) {
    let effect = payload.get("effect").and_then(|v| v.as_str());
    if g.outcome.as_deref() != Some("completed")
        || !matches!(effect, Some("started" | "verified"))
        || effect_rank(effect) <= effect_rank(g.effect.as_deref())
        || effect_rank(g.effect.as_deref()) == 0
    {
        return;
    }
    g.effect = effect.map(str::to_string);
    if let Some(t) = payload.get("result").and_then(|v| v.as_str()) {
        g.result = Some(t.to_string());
    }
    if let Some(e) = payload.get("evidence").and_then(|v| v.as_str()) {
        g.evidence = Some(e.to_string());
    }
}

/// Apply a bus event to a shell-state document (pure; unit-testable). This is
/// the state-transition core the daemon drives from bus traffic. Recognised
/// lifecycle topics:
///
///   - `plan.goal`          → begin a `current` goal (command ingress)
///   - `goal.started`       → mark the `current` goal genuinely in flight
///   - `goal.progress`      → the answer so far for that goal (`partial`)
///   - `goal.completed|failed|cancelled|paused|recoverable` → close it into
///     `last_goal` with any genuine outcome detail the runtime attached
///     (phases, result, error, strategy, evidence_verified)
///   - `telemetry.system`   → store the latest host sample
///
/// Anything else leaves the state unchanged. This core only records what the
/// runtime genuinely publishes — it never invents a phase, a metric, or an
/// outcome.
pub fn apply_event(mut state: ShellState, ev: &Event) -> ShellState {
    let kind = ev.kind.as_str();
    match kind {
        "plan.goal" | "goal.started" => {
            let raw_goal = ev
                .payload
                .get("goal")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let (goal, _) = friday_goal_execution::mask_secrets(&raw_goal);
            // `goal.started` keys the id off `id`; `plan.goal` off the request id the
            // gateway gave it (K3), or `trace_id`.
            let id = ev
                .payload
                .get("id")
                .and_then(|v| v.as_str())
                .or_else(|| ev.payload.get("request_id").and_then(|v| v.as_str()))
                .or_else(|| ev.payload.get("trace_id").and_then(|v| v.as_str()))
                .unwrap_or("goal")
                .to_string();
            if kind == "goal.started" {
                state.queue.retain(|q| q.id != id);
            }
            // A `plan.goal` for a request id that is already current, running or over
            // came late (after its own `goal.started` or end): it changes nothing, so it
            // neither parks a ghost in `queue` nor sets a goal that began back to
            // `accepted`.
            if kind == "plan.goal"
                && ev.payload.get("request_id").is_some()
                && (state.current.as_ref().is_some_and(|c| c.id == id)
                    || state.running.iter().any(|g| g.id == id)
                    || state.last_goal.as_ref().is_some_and(|g| g.id == id))
            {
                return state;
            }
            // An ask that waits behind the one running does not take `current`.
            if kind == "plan.goal"
                && ev.payload.get("admission").and_then(|v| v.as_str()) == Some("queued")
            {
                if state.queue.iter().any(|q| q.id == id) {
                    return state;
                }
                state.queue.push(QueuedAsk {
                    id,
                    age_ms: 0,
                    admitted_ms: now_ms(),
                });
                if state.queue.len() > MAX_QUEUE {
                    state.queue.remove(0);
                }
                return state;
            }
            if !goal.is_empty() {
                // A goal already running keeps its own record; a merely
                // accepted one (plan.goal, no id yet) is the same ask starting.
                if let Some(cur) = state.current.take() {
                    if cur.active && cur.phase != "accepted" && cur.id != id {
                        state.running.push(cur);
                        if state.running.len() > 16 {
                            state.running.remove(0);
                        }
                    }
                }
                state.current = Some(GoalState {
                    // The command was accepted (`plan.goal`); the runner will fire
                    // `goal.started` when the Executive actually begins.
                    started_ms: Some(now_ms()),
                    active: true,
                    ..GoalState::fresh(
                        id,
                        goal,
                        if kind == "plan.goal" {
                            "accepted"
                        } else {
                            "active"
                        },
                    )
                });
            }
        }
        "goal.completed" | "goal.failed" | "goal.cancelled" | "goal.paused"
        | "goal.recoverable" => {
            // The goal this event is about: `current`, or one still running
            // behind it.
            let id = ev.payload.get("id").and_then(|v| v.as_str());
            // The late word that an action which outlived a cancelled goal has returned
            // (K5): it only completes `last_goal`, it ends nothing.
            if ev.payload.get("late").and_then(|v| v.as_bool()) == Some(true) {
                // The window watch of a launch (I7) has seen more than the call going out: the
                // goal of that id, in `last_goal` and `recent`, now says `started` or `verified`.
                if kind == "goal.completed" {
                    for g in state
                        .last_goal
                        .iter_mut()
                        .chain(state.recent.iter_mut())
                        .filter(|g| Some(g.id.as_str()) == id)
                    {
                        late_effect(g, &ev.payload);
                    }
                    return state;
                }
                if let (Some(last), Some(ms)) = (
                    state
                        .last_goal
                        .as_mut()
                        .filter(|l| Some(l.id.as_str()) == id),
                    ev.payload.get("released_ms").and_then(|v| v.as_u64()),
                ) {
                    last.released_ms = Some(ms);
                    last.cancel = Some("dispatched".to_string());
                }
                if let (Some(r), Some(ms)) = (
                    state.recent.iter_mut().find(|r| Some(r.id.as_str()) == id),
                    ev.payload.get("released_ms").and_then(|v| v.as_u64()),
                ) {
                    r.released_ms = Some(ms);
                    r.cancel = Some("dispatched".to_string());
                }
                return state;
            }
            // One that never started (cancelled while it waited, or turned away):
            // it leaves the queue and is the last goal, and the goal running is
            // not touched.
            let never_started = ev.payload.get("started").and_then(|v| v.as_bool()) == Some(false);
            // However it ended, it is not waiting any more.
            if let Some(id) = id {
                state.queue.retain(|q| q.id != id);
            }
            if let (true, Some(id)) = (never_started, id) {
                if state.current.as_ref().is_none_or(|c| c.id != id) {
                    let gone = never_started_goal(ev, id, kind);
                    note_recent(&mut state, &gone);
                    state.last_goal = Some(gone);
                    return state;
                }
                // It was `current` only as accepted: it never started.
                if let Some(cur) = state.current.as_mut() {
                    cur.started_ms = None;
                }
            }
            let behind = id
                .filter(|id| state.current.as_ref().is_none_or(|c| c.id != *id))
                .and_then(|id| state.running.iter().position(|g| g.id == id));
            if let Some(i) = behind {
                let mut goal = state.running.remove(i);
                let mut solo = ShellState {
                    current: Some(goal.clone()),
                    running: Vec::new(),
                    ..state.clone()
                };
                solo = apply_event(solo, ev);
                state.recent = std::mem::take(&mut solo.recent);
                if let Some(g) = solo.current.take() {
                    goal = g;
                    state.running.insert(i, goal);
                } else {
                    state.last_goal = solo.last_goal;
                }
                return state;
            }
            if let Some(cur) = &mut state.current {
                cur.completed_ms = Some(now_ms());
                cur.active = false;
                cur.partial = None;
                cur.phase = match kind {
                    "goal.recoverable" => "failed".to_string(),
                    other => other.trim_start_matches("goal.").to_string(),
                };
                cur.outcome = Some(kind.trim_start_matches("goal.").to_string());
                // `result` is a GoalResult object ({kind, text, ...}); older
                // events carried a plain string. Either way the text is what
                // friday-ctl --wait and `friday ask` show; an empty result
                // stays None.
                let text = match ev.payload.get("result") {
                    Some(serde_json::Value::String(t)) => Some(t.as_str()),
                    Some(v) => v.get("text").and_then(|t| t.as_str()),
                    None => None,
                };
                if let Some(t) = text.filter(|t| !t.trim().is_empty()) {
                    cur.result = Some(t.to_string());
                }
                // Genuine outcome detail — only when the runtime supplied it.
                if let Some(p) = ev.payload.get("phases") {
                    cur.phases = p.as_u64();
                }
                if let Some(e) = ev
                    .payload
                    .get("error")
                    .and_then(|v| v.as_str())
                    .or_else(|| ev.payload.get("reason").and_then(|v| v.as_str()))
                {
                    cur.error = Some(e.to_string());
                }
                if let Some(nc) = ev.payload.get("needs_confirmation") {
                    cur.needs_confirmation = serde_json::from_value(nc.clone()).ok();
                }
                if let Some(s) = ev.payload.get("strategy").and_then(|v| v.as_str()) {
                    cur.strategy = Some(s.to_string());
                }
                if let Some(v) = ev.payload.get("evidence_verified") {
                    cur.evidence_verified = v.as_u64();
                }
                if let Some(sb) = ev.payload.get("served_by") {
                    cur.served_by = serde_json::from_value(sb.clone()).ok();
                }
                if let Some(m) = ev.payload.get("masked").and_then(|v| v.as_u64()) {
                    cur.masked = Some(m as usize);
                }
                if let Some(u) = ev.payload.get("used") {
                    cur.used = serde_json::from_value(u.clone()).ok();
                }
                if let Some(s) = ev.payload.get("sent").and_then(|v| v.as_str()) {
                    cur.sent = Some(s.to_string());
                }
                if let Some(ev_lbl) = ev.payload.get("evidence").and_then(|v| v.as_str()) {
                    cur.evidence = Some(ev_lbl.to_string());
                }
                if ev.payload.get("local").and_then(|v| v.as_bool()) == Some(true) {
                    cur.local = Some(true);
                }
                if let Some(c) = ev.payload.get("cancel").and_then(|v| v.as_str()) {
                    cur.cancel = Some(c.to_string());
                }
                if let Some(c) = ev.payload.get("retry_withheld").and_then(|v| v.as_str()) {
                    cur.retry_withheld = Some(c.to_string());
                }
                if let Some(e) = ev.payload.get("effect").and_then(|v| v.as_str()) {
                    cur.effect = Some(e.to_string());
                }
            }
            // Whatever its end (a paused or recoverable one stays `current`), it ended:
            // its asker can still find it by id when `last_goal` moves on (K11).
            if let Some(done) = state.current.clone().filter(|c| !c.active) {
                note_recent(&mut state, &done);
            }
            if matches!(kind, "goal.completed" | "goal.failed" | "goal.cancelled") {
                state.last_goal = state.current.take();
            }
        }
        "goal.progress" => {
            // Only the goal in flight, and only while it is.
            let id = ev.payload.get("id").and_then(|v| v.as_str());
            if let (Some(cur), Some(partial)) = (
                state.current.as_mut(),
                ev.payload.get("partial").and_then(|v| v.as_str()),
            ) {
                if cur.active && id == Some(cur.id.as_str()) {
                    cur.partial = Some(partial.to_string());
                }
            }
        }
        "telemetry.system" => {
            state.telemetry = Some(ev.payload.clone());
        }
        _ => {}
    }
    state
}

/// Keep an ended ask for its asker (K11): the last `waiting + 1`, ten minutes, each with
/// at most 64 KiB of answer text. The same ask ending twice replaces its own entry.
fn note_recent(state: &mut ShellState, done: &GoalState) {
    fn capped(text: &mut Option<String>) {
        if let Some(t) = text.as_mut().filter(|t| t.len() > MAX_RECENT_TEXT) {
            let mut end = MAX_RECENT_TEXT;
            while !t.is_char_boundary(end) {
                end -= 1;
            }
            t.truncate(end);
        }
    }
    let mut kept = done.clone();
    kept.partial = None;
    capped(&mut kept.result);
    capped(&mut kept.error);
    state.recent.retain(|r| r.id != kept.id);
    state.recent.push(kept);
    let now = now_ms();
    state.recent.retain(|r| {
        r.completed_ms
            .is_some_and(|c| now.saturating_sub(c) < KEEP_RECENT_MS)
    });
    // Read once: the setting is the daemon's, fixed for its run.
    static KEEP: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    let keep = *KEEP.get_or_init(|| crate::request_table::waiting_from_env() + 1);
    while state.recent.len() > keep {
        state.recent.remove(0);
    }
}

/// The record of an ask that ended without ever starting.
fn never_started_goal(ev: &Event, id: &str, kind: &str) -> GoalState {
    let (goal, _) = friday_goal_execution::mask_secrets(
        ev.payload
            .get("goal")
            .and_then(|v| v.as_str())
            .unwrap_or(""),
    );
    let outcome = kind.trim_start_matches("goal.");
    GoalState {
        completed_ms: Some(now_ms()),
        outcome: Some(outcome.to_string()),
        error: ev
            .payload
            .get("error")
            .or_else(|| ev.payload.get("reason"))
            .and_then(|v| v.as_str())
            .map(str::to_string),
        cancel: ev
            .payload
            .get("cancel")
            .and_then(|v| v.as_str())
            .map(str::to_string),
        ..GoalState::fresh(id.to_string(), goal, outcome)
    }
}

/// After a lag: make `current` and `queue` what the runner's request table says
/// (K3), instead of trusting a document that missed events. A goal in `current` that
/// the table has since ended is closed with the table's outcome (its text is lost with
/// the event); one the table does not know at all is marked `unknown`.
pub fn rebuild_from_table(state: &mut ShellState, table: &crate::request_table::Snapshot) {
    state.queue = table
        .queue
        .iter()
        .take(MAX_QUEUE)
        .map(|q| QueuedAsk {
            id: q.id.clone(),
            age_ms: 0,
            admitted_ms: q.admitted_ms,
        })
        .collect();
    let same = match (&state.current, &table.current) {
        (Some(have), Some(want)) => have.id == want.id,
        _ => false,
    };
    if !same {
        if let Some(mut gone) = state.current.take() {
            let ended = table.recent.iter().find(|r| r.id == gone.id);
            if !gone.active {
                // Paused or recoverable: stays until the next goal replaces it.
                if table.current.is_none() {
                    state.current = Some(gone);
                }
            } else if let Some(r) = ended {
                gone.active = false;
                gone.partial = None;
                gone.completed_ms = Some(r.finished_ms);
                gone.phase = r.outcome.clone();
                gone.outcome = Some(r.outcome.clone());
                note_recent(state, &gone);
                state.last_goal = Some(gone);
            } else if table.current.is_none() {
                // The table has not heard of it (a goal from the bus, or one it no
                // longer remembers). Its own start event matches an `accepted` one;
                // any other is marked `unknown`, as before the table existed.
                if gone.phase != "accepted" {
                    gone.phase = "unknown".into();
                }
                state.current = Some(gone);
            }
        }
        if let Some(want) = &table.current {
            let (goal, _) = friday_goal_execution::mask_secrets(&want.goal);
            state.current = Some(GoalState {
                started_ms: want.started_ms,
                active: true,
                ..GoalState::fresh(
                    want.id.clone(),
                    goal,
                    if want.started_ms.is_some() {
                        "active"
                    } else {
                        "accepted"
                    },
                )
            });
        }
    } else if let (Some(have), Some(want)) = (state.current.as_mut(), &table.current) {
        // The start was lost: it is running now.
        if want.started_ms.is_some() && have.phase == "accepted" {
            have.phase = "active".into();
        }
    }
    // An ask that waited, started and ended inside the lag has no event left: the table
    // knows how it ended, so its asker is told that (no answer text), not "unknown".
    for r in &table.recent {
        if state.recent.iter().any(|k| k.id == r.id) {
            continue;
        }
        let mut gone = GoalState::fresh(r.id.clone(), String::new(), &r.outcome);
        gone.completed_ms = Some(r.finished_ms);
        gone.outcome = Some(r.outcome.clone());
        note_recent(state, &gone);
    }
}

/// Keep `state.json` in step with the bus until it closes or `stopping` is
/// set: one write per event, and one on every quiet `heartbeat`. When the
/// receiver lags, events were lost: count them and keep going. With the runner's
/// request table (`table`), `current` and `queue` are rebuilt from it (K3); without
/// one, the goal in `current` is marked `unknown` (its terminal event may be among
/// the lost; the next real event for it says what it is).
pub async fn run_state_writer(
    mut rx: tokio::sync::broadcast::Receiver<Event>,
    state: std::sync::Arc<tokio::sync::Mutex<ShellState>>,
    path: std::path::PathBuf,
    stopping: std::sync::Arc<std::sync::atomic::AtomicBool>,
    heartbeat: std::time::Duration,
    table: Option<std::sync::Arc<dyn Fn() -> crate::request_table::Snapshot + Send + Sync>>,
) {
    use tokio::sync::broadcast::error::RecvError;
    while !stopping.load(std::sync::atomic::Ordering::Relaxed) {
        match tokio::time::timeout(heartbeat, rx.recv()).await {
            Ok(Ok(ev)) => {
                let mut st = state.lock().await;
                *st = apply_event(st.clone(), &ev);
                let doc = render(&st);
                drop(st);
                write_state(&path, &doc);
            }
            Ok(Err(RecvError::Lagged(n))) => {
                tracing::warn!("state: the writer fell behind and missed {n} events");
                let mut st = state.lock().await;
                st.lag.events += n;
                if let Some(table) = &table {
                    rebuild_from_table(&mut st, &table());
                } else if let Some(cur) = st
                    .current
                    .as_mut()
                    .filter(|c| c.active && c.phase != "accepted")
                {
                    // A goal still only "accepted" has no id yet: leave it, so its start
                    // event matches it instead of parking a phantom entry.
                    cur.phase = "unknown".into();
                }
                let doc = render(&st);
                drop(st);
                write_state(&path, &doc);
            }
            Ok(Err(RecvError::Closed)) => break,
            Err(_) => {
                let doc = render(&*state.lock().await);
                write_state(&path, &doc);
            }
        }
    }
}

pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub fn now_utc() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

pub fn render(state: &ShellState) -> serde_json::Value {
    state.to_json(now_ms(), now_utc())
}

/// Atomically write the state document (tmp + rename) so any inotify watch
/// never observes a half-written file. Owner-only (0600): it carries the
/// session token that authorizes commands.
/// Where the daemon keeps its memory journal: `FRIDAY_MEMORY_DIR` when set;
/// otherwise `memory` beside `state.json`. An older install wrote `friday-data`
/// in whatever directory the daemon started in (the home folder, under
/// systemd): that one stays in use while it exists, so nothing is lost.
pub fn memory_dir(
    env_dir: Option<String>,
    state_file: &std::path::Path,
    legacy: &std::path::Path,
) -> std::path::PathBuf {
    if let Some(dir) = env_dir.filter(|d| !d.trim().is_empty()) {
        return dir.into();
    }
    if legacy.join("episodes.jsonl").exists() {
        return legacy.to_path_buf();
    }
    state_file
        .parent()
        .map(|d| d.join("memory"))
        .unwrap_or_else(|| legacy.to_path_buf())
}

/// Atomically write the state document (tmp + rename) so any inotify watch
/// never observes a half-written file. Owner-only (0600): it carries the
/// session token that authorizes commands.
pub fn try_write_state(path: &std::path::Path, value: &serde_json::Value) -> std::io::Result<()> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)?;
    }
    // One temp file per write: the writer task and a command's own write can run at
    // the same moment (K1 moved the writer's write out of the state lock), and a
    // shared name made one of them fail its rename and report an unwritable folder.
    static WRITES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = WRITES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tmp = path.with_extension(format!("json.tmp{n}"));
    let mut f = std::fs::File::create(&tmp)?;
    let write_res = (|| -> std::io::Result<()> {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            f.set_permissions(std::fs::Permissions::from_mode(0o600))?;
        }
        let bytes = serde_json::to_vec_pretty(value).map_err(std::io::Error::other)?;
        use std::io::Write;
        f.write_all(&bytes)?;
        if let Err(e) = f.sync_all() {
            tracing::warn!("state: sync failed: {e}");
        }
        Ok(())
    })();
    drop(f);
    if let Err(e) = write_res {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    if let Err(e) = std::fs::rename(&tmp, path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    Ok(())
}

/// Write the state document, logging any failure and continuing.
pub fn write_state(path: &std::path::Path, value: &serde_json::Value) {
    if let Err(e) = try_write_state(path, value) {
        tracing::warn!("state: cannot write {}: {e}", path.display());
    }
}

#[cfg(test)]
mod tests {

    #[test]
    fn listen_address_is_published() {
        let mut st = ShellState::starting("tok".into());
        st.listen = "127.0.0.1:42301".into();
        let json = st.to_json(1, "t".into());
        assert_eq!(json["listen"], "127.0.0.1:42301");
    }

    #[test]
    fn state_from_an_older_daemon_without_listen_still_parses() {
        let old = r#"{"status":"running","updated_ms":1,"updated_utc":"t","version":1,
            "current":null,"last_goal":null,"cognition":{},"voice":"off",
            "telemetry":null,"command":null,"token":"tok"}"#;
        let st: ShellState = serde_json::from_str(old).expect("older state.json parses");
        assert_eq!(st.listen, "");
        assert_eq!(st.token, "tok");
    }
    use super::*;

    fn state() -> ShellState {
        ShellState::starting("tok".to_string())
    }

    fn goal_event() -> Event {
        Event::new(
            "plan.goal",
            "shell",
            serde_json::json!({ "goal": "List the files", "trace_id": "g-1" }),
        )
    }

    #[test]
    fn plan_goal_opens_current_accepted() {
        let next = apply_event(state(), &goal_event());
        let cur = next.current.expect("current goal set");
        assert_eq!(cur.goal, "List the files");
        assert_eq!(cur.id, "g-1");
        assert_eq!(cur.phase, "accepted");
        assert!(cur.active, "an accepted goal is tracked as in flight");
    }

    #[test]
    fn goal_started_marks_current_active() {
        let started = apply_event(
            state(),
            &Event::new(
                "goal.started",
                "planner",
                serde_json::json!({ "goal": "Research Gemma", "id": "g-2" }),
            ),
        );
        let cur = started.current.expect("started goal set");
        assert_eq!(cur.phase, "active");
        assert!(cur.active);
        assert_eq!(cur.id, "g-2");
    }

    #[test]
    fn an_older_goal_finishing_never_takes_the_newer_ones_place() {
        let ev = |kind: &str, p: serde_json::Value| Event::new(kind, "planner", p);
        // A starts; its asker leaves; B is asked and starts while A still runs.
        let mut s = apply_event(
            state(),
            &ev(
                "goal.started",
                serde_json::json!({"goal": "A", "id": "g-a"}),
            ),
        );
        s = apply_event(
            s,
            &ev(
                "plan.goal",
                serde_json::json!({"goal": "B", "trace_id": "t-b"}),
            ),
        );
        s = apply_event(
            s,
            &ev(
                "goal.started",
                serde_json::json!({"goal": "B", "id": "g-b"}),
            ),
        );
        assert_eq!(s.running.len(), 1, "the accepted B is not a second goal");
        s = apply_event(
            s,
            &ev(
                "goal.completed",
                serde_json::json!({"id": "g-a", "result": "answer A"}),
            ),
        );
        let cur = s.current.as_ref().expect("B still in flight");
        assert_eq!(
            (cur.goal.as_str(), cur.active, cur.result.as_deref()),
            ("B", true, None)
        );
        let last = s.last_goal.as_ref().expect("A finished");
        assert_eq!(
            (last.goal.as_str(), last.result.as_deref()),
            ("A", Some("answer A"))
        );
        s = apply_event(
            s,
            &ev(
                "goal.completed",
                serde_json::json!({"id": "g-b", "result": "answer B"}),
            ),
        );
        let last = s.last_goal.as_ref().unwrap();
        assert_eq!(
            (last.goal.as_str(), last.result.as_deref()),
            ("B", Some("answer B"))
        );
        assert!(s.current.is_none() && s.running.is_empty());
    }

    #[test]
    fn completed_goal_moves_to_last_with_genuine_detail() {
        let s1 = apply_event(state(), &goal_event());
        let done = Event::new(
            "goal.completed",
            "planner",
            serde_json::json!({
                "result": "did it",
                "phases": 11,
                "strategy": "llm",
                "evidence_verified": 3,
            }),
        );
        let s2 = apply_event(s1, &done);
        assert!(s2.current.is_none());
        let last = s2.last_goal.expect("last goal preserved");
        assert_eq!(last.result.as_deref(), Some("did it"));
        assert_eq!(last.outcome.as_deref(), Some("completed"));
        assert_eq!(last.phases, Some(11));
        assert_eq!(last.strategy.as_deref(), Some("llm"));
        assert_eq!(last.evidence_verified, Some(3));
        assert!(!last.active, "terminal goal is no longer active");
    }

    #[test]
    fn failed_goal_records_error_and_phases() {
        let s1 = apply_event(state(), &goal_event());
        let s2 = apply_event(
            s1,
            &Event::new(
                "goal.failed",
                "planner",
                serde_json::json!({ "error": "action failed", "phases": 4 }),
            ),
        );
        let last = s2.last_goal.expect("failed goal preserved");
        assert_eq!(last.outcome.as_deref(), Some("failed"));
        assert_eq!(last.error.as_deref(), Some("action failed"));
        assert_eq!(last.phases, Some(4));
        // A failed goal carries no fabricated result.
        assert_eq!(last.result, None);
    }

    #[test]
    fn failed_goal_records_needs_confirmation() {
        let s1 = apply_event(state(), &goal_event());
        let failed = Event::new(
            "goal.failed",
            "planner",
            serde_json::json!({
                "error": "Confirm to run: git status",
                "needs_confirmation": {
                    "tool": "terminal",
                    "action": "git status"
                }
            }),
        );
        let s2 = apply_event(s1, &failed);
        let last = s2.last_goal.expect("failed goal preserved");
        assert_eq!(last.outcome.as_deref(), Some("failed"));
        let nc = last.needs_confirmation.expect("needs confirmation set");
        assert_eq!(nc.tool, "terminal");
        assert_eq!(nc.action, "git status");
        assert_eq!(nc.preview, None);
    }

    #[test]
    fn failed_goal_records_needs_confirmation_with_preview() {
        let s1 = apply_event(state(), &goal_event());
        let failed = Event::new(
            "goal.failed",
            "planner",
            serde_json::json!({
                "error": "Confirm to run: write notes.txt",
                "needs_confirmation": {
                    "tool": "filesystem.write",
                    "action": "write notes.txt",
                    "preview": "Creates notes.txt (12 bytes)."
                }
            }),
        );
        let s2 = apply_event(s1, &failed);
        let last = s2.last_goal.expect("failed goal preserved");
        let nc = last.needs_confirmation.expect("needs confirmation set");
        assert_eq!(nc.tool, "filesystem.write");
        assert_eq!(nc.action, "write notes.txt");
        assert_eq!(nc.preview.as_deref(), Some("Creates notes.txt (12 bytes)."));
        assert_eq!(nc.stop, None);
    }

    #[test]
    fn failed_goal_records_needs_confirmation_with_stop_detail() {
        let s1 = apply_event(state(), &goal_event());
        let failed = Event::new(
            "goal.failed",
            "planner",
            serde_json::json!({
                "error": "Confirm to run: rm notes.txt",
                "needs_confirmation": {
                    "tool": "terminal",
                    "action": "rm notes.txt",
                    "stop": {
                        "kind": "delete",
                        "details": ["Path: notes.txt", "Command: rm notes.txt"]
                    }
                }
            }),
        );
        let s2 = apply_event(s1, &failed);
        let last = s2.last_goal.expect("failed goal preserved");
        let nc = last.needs_confirmation.expect("needs confirmation set");
        let stop = nc.stop.expect("stop detail parsed");
        assert_eq!(stop.kind, crate::stop_detail::StopKind::Delete);
        assert_eq!(
            stop.details,
            vec![
                "Path: notes.txt".to_string(),
                "Command: rm notes.txt".to_string()
            ]
        );
    }

    #[test]
    fn older_state_with_goal_lacking_needs_confirmation_parses() {
        let old = r#"{
            "status": "running",
            "updated_ms": 1,
            "updated_utc": "t",
            "version": 1,
            "current": null,
            "last_goal": {
                "id": "g-1",
                "goal": "git status",
                "phase": "failed",
                "started_ms": 1,
                "completed_ms": 2,
                "result": null,
                "outcome": "failed",
                "active": false,
                "phases": 1,
                "error": "Confirm to run: git status",
                "strategy": null,
                "evidence_verified": null
            },
            "cognition": {},
            "voice": "off",
            "telemetry": null,
            "command": null,
            "token": "tok"
        }"#;
        let st: ShellState = serde_json::from_str(old).expect("older state.json parses");
        let last = st.last_goal.expect("last goal present");
        assert_eq!(last.needs_confirmation, None);
        // K9: a goal written before `effect` existed reads as no claim.
        assert_eq!(last.effect, None);
        let again = serde_json::to_value(&last).unwrap();
        assert!(again.get("effect").is_none(), "{again}");
    }

    /// K9: the goal's `effect` reaches `last_goal`, and a goal without one has none.
    #[test]
    fn the_effect_of_a_goal_reaches_last_goal() {
        for (payload_effect, expect) in [(Some("dispatched"), Some("dispatched")), (None, None)] {
            let s = apply_event(state(), &goal_event());
            let id = s.current.as_ref().unwrap().id.clone();
            let mut payload = serde_json::json!({ "id": id, "result": "Launch requested." });
            if let Some(e) = payload_effect {
                payload["effect"] = serde_json::json!(e);
            }
            let s = apply_event(s, &Event::new("goal.completed", "planner", payload));
            let last = s.last_goal.expect("finished");
            assert_eq!(last.effect.as_deref(), expect);
            let doc = serde_json::to_value(&last).unwrap();
            assert_eq!(doc.get("effect").and_then(|v| v.as_str()), expect);
        }
    }

    #[test]
    fn paused_recoverable_stay_current_without_manufactured_state() {
        let s1 = apply_event(state(), &goal_event());
        let paused = apply_event(
            s1,
            &Event::new("goal.paused", "planner", serde_json::json!({})),
        );
        assert!(paused.current.is_some(), "paused goal stays current");
        assert!(paused.last_goal.is_none());
        assert_eq!(
            paused.current.as_ref().unwrap().outcome.as_deref(),
            Some("paused")
        );

        // A recoverable failure stays current (retryable) and carries its reason.
        let s2 = apply_event(state(), &goal_event());
        let rec = apply_event(
            s2,
            &Event::new(
                "goal.recoverable",
                "planner",
                serde_json::json!({ "failed_reason": "retryable", "recovery_attempts": 3 }),
            ),
        );
        assert!(rec.current.is_some(), "recoverable goal stays current");
        assert_eq!(
            rec.current.as_ref().unwrap().outcome.as_deref(),
            Some("recoverable")
        );
    }

    #[test]
    fn terminal_outcome_is_only_from_a_real_event() {
        // A goal that never receives a terminal event must not show an outcome.
        let next = apply_event(state(), &goal_event());
        assert_eq!(next.current.as_ref().unwrap().outcome, None);
    }

    #[test]
    fn unknown_events_leave_state_untouched() {
        let s = state();
        let ev = Event::new("something.else", "x", serde_json::json!({}));
        let next = apply_event(s.clone(), &ev);
        assert_eq!(next.current, s.current);
        assert_eq!(next.last_goal, s.last_goal);
        assert_eq!(next.telemetry, s.telemetry);
    }

    #[test]
    fn telemetry_is_stored_and_serializable() {
        let s1 = apply_event(
            state(),
            &Event::new(
                "telemetry.system",
                "probe",
                serde_json::json!({ "cpu_percent": 12.0 }),
            ),
        );
        // The whole document must round-trip through the JSON shape the shell
        // reads, including the token (which the plugin must present).
        let json = s1.to_json(123, "ts".to_string());
        assert_eq!(json["version"], 1);
        assert_eq!(json["token"], "tok");
        assert_eq!(json["telemetry"]["cpu_percent"], 12.0);
    }

    #[test]
    fn memory_lives_beside_state_json_unless_told_or_already_elsewhere() {
        let tmp = std::env::temp_dir().join(format!("friday-mem-{}", std::process::id()));
        let legacy = tmp.join("friday-data");
        let state = tmp.join("state/friday/state.json");
        let _ = std::fs::remove_dir_all(&tmp);
        // Nothing yet: beside state.json.
        assert_eq!(
            memory_dir(None, &state, &legacy),
            tmp.join("state/friday/memory")
        );
        // An explicit directory always wins; a blank one is no setting.
        assert_eq!(
            memory_dir(Some("/data/mem".into()), &state, &legacy),
            std::path::PathBuf::from("/data/mem")
        );
        assert_eq!(
            memory_dir(Some("  ".into()), &state, &legacy),
            tmp.join("state/friday/memory")
        );
        // An older install's journal stays where it is.
        std::fs::create_dir_all(&legacy).unwrap();
        std::fs::write(legacy.join("episodes.jsonl"), "").unwrap();
        assert_eq!(memory_dir(None, &state, &legacy), legacy);
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn state_path_follows_platform_conventions() {
        use std::path::PathBuf;
        let env = |pairs: &'static [(&'static str, &'static str)]| {
            move |k: &str| {
                pairs
                    .iter()
                    .find(|(n, _)| *n == k)
                    .map(|(_, v)| v.to_string())
            }
        };
        // An explicit override wins everywhere.
        let p = ShellState::path_from(
            env(&[("FRIDAY_STATE_FILE", "/x/s.json"), ("LOCALAPPDATA", "C:/L")]),
            true,
        );
        assert_eq!(p, PathBuf::from("/x/s.json"));
        // Linux: XDG state home, then ~/.local/state; LOCALAPPDATA is ignored.
        let p = ShellState::path_from(env(&[("XDG_STATE_HOME", "/s"), ("HOME", "/h")]), false);
        assert_eq!(p, PathBuf::from("/s").join("friday").join("state.json"));
        let p = ShellState::path_from(env(&[("HOME", "/h"), ("LOCALAPPDATA", "C:/L")]), false);
        assert_eq!(
            p,
            PathBuf::from("/h")
                .join(".local")
                .join("state")
                .join("friday")
                .join("state.json")
        );
        // Windows: %LOCALAPPDATA%\friday\state.json, even with HOME set
        // (Git Bash and MSYS export one).
        let p = ShellState::path_from(env(&[("HOME", "/h"), ("LOCALAPPDATA", "C:/L")]), true);
        assert_eq!(p, PathBuf::from("C:/L").join("friday").join("state.json"));
    }

    /// The runner's real payload: `result` is a GoalResult object. Its text
    /// must reach state.json (friday-ctl --wait and `friday ask` read it); the
    /// test above only ever fed a plain string, which hid that it didn't.
    #[test]
    fn completed_goal_result_object_text_reaches_state() {
        let done = Event::new(
            "goal.completed",
            "planner",
            serde_json::json!({
                "result": { "kind": "text", "text": "the answer", "tool": "answer", "success": true },
            }),
        );
        let last = apply_event(apply_event(state(), &goal_event()), &done)
            .last_goal
            .expect("last goal preserved");
        assert_eq!(last.result.as_deref(), Some("the answer"));

        // An explicit empty result records no result, not an empty string.
        let empty = Event::new(
            "goal.completed",
            "planner",
            serde_json::json!({ "result": { "kind": "empty", "text": "" } }),
        );
        let last = apply_event(apply_event(state(), &goal_event()), &empty)
            .last_goal
            .expect("last goal preserved");
        assert_eq!(last.result, None);
    }

    #[test]
    fn progress_fills_partial_for_the_goal_in_flight_then_clears() {
        let st = apply_event(
            state(),
            &Event::new(
                "goal.started",
                "planner",
                serde_json::json!({"goal": "q", "id": "g1"}),
            ),
        );
        let progress = |id: &str, text: &str| {
            Event::new(
                "goal.progress",
                "planner",
                serde_json::json!({"id": id, "partial": text}),
            )
        };
        let st = apply_event(st, &progress("g1", "The answer"));
        assert_eq!(
            st.current.as_ref().unwrap().partial.as_deref(),
            Some("The answer")
        );
        // Another goal's progress is ignored.
        let st = apply_event(st, &progress("other", "nope"));
        assert_eq!(
            st.current.as_ref().unwrap().partial.as_deref(),
            Some("The answer")
        );
        let st = apply_event(
            st,
            &Event::new(
                "goal.completed",
                "planner",
                serde_json::json!({"result": {"text": "The answer is 42."}}),
            ),
        );
        let done = st.last_goal.as_ref().unwrap();
        assert_eq!(done.partial, None, "the result replaces the partial");
        assert_eq!(done.result.as_deref(), Some("The answer is 42."));
        // Progress after the end changes nothing.
        let st = apply_event(st, &progress("g1", "late"));
        assert!(st.current.is_none());
    }

    #[test]
    fn completed_goal_records_served_by_in_last_goal_and_state_json() {
        let s1 = apply_event(state(), &goal_event());
        let done = Event::new(
            "goal.completed",
            "planner",
            serde_json::json!({
                "result": "did it",
                "served_by": {
                    "provider": "opencode-zen",
                    "model": "inclusionai/ling-3.0-flash:free",
                    "ms": 2300,
                },
                "used": ["your timeline"],
            }),
        );
        let s2 = apply_event(s1, &done);
        let last = s2.last_goal.as_ref().expect("last goal preserved");
        let sb = last.served_by.as_ref().expect("served_by preserved");
        assert_eq!(sb.provider, "opencode-zen");
        assert_eq!(sb.model, "inclusionai/ling-3.0-flash:free");
        assert_eq!(sb.ms, 2300);

        // state.json output includes served_by
        let rendered = render(&s2);
        let last_rendered = &rendered["last_goal"];
        assert_eq!(last_rendered["served_by"]["provider"], "opencode-zen");
        assert_eq!(
            last_rendered["served_by"]["model"],
            "inclusionai/ling-3.0-flash:free"
        );
        assert_eq!(last_rendered["served_by"]["ms"], 2300);
        // and what the answer used (friday-ctl ask reads it from here)
        assert_eq!(last_rendered["used"], serde_json::json!(["your timeline"]));
    }

    #[test]
    fn completed_goal_omits_served_by_when_absent() {
        let s1 = apply_event(state(), &goal_event());
        let done = Event::new(
            "goal.completed",
            "planner",
            serde_json::json!({
                "result": "did it",
            }),
        );
        let s2 = apply_event(s1, &done);
        let last = s2.last_goal.as_ref().expect("last goal preserved");
        assert!(last.served_by.is_none());

        // state.json output omits served_by
        let rendered = render(&s2);
        let last_rendered = &rendered["last_goal"];
        assert!(last_rendered.get("served_by").is_none());
    }

    #[test]
    fn completed_goal_records_masked_in_last_goal_and_state_json() {
        let s1 = apply_event(state(), &goal_event());
        let done = Event::new(
            "goal.completed",
            "planner",
            serde_json::json!({
                "result": "did it",
                "masked": 2,
            }),
        );
        let s2 = apply_event(s1, &done);
        let last = s2.last_goal.as_ref().expect("last goal preserved");
        assert_eq!(last.masked, Some(2));

        // state.json output includes masked
        let rendered = render(&s2);
        let last_rendered = &rendered["last_goal"];
        assert_eq!(last_rendered["masked"], 2);
    }

    #[test]
    fn completed_goal_omits_masked_when_absent() {
        let s1 = apply_event(state(), &goal_event());
        let done = Event::new(
            "goal.completed",
            "planner",
            serde_json::json!({
                "result": "did it",
            }),
        );
        let s2 = apply_event(s1, &done);
        let last = s2.last_goal.as_ref().expect("last goal preserved");
        assert!(last.masked.is_none());

        // state.json output omits masked
        let rendered = render(&s2);
        let last_rendered = &rendered["last_goal"];
        assert!(last_rendered.get("masked").is_none());
    }

    #[test]
    fn state_json_private_field() {
        // Default starting state
        let mut st = ShellState::starting("token-123".into());
        assert!(!st.r#private);
        let rendered = render(&st);
        assert_eq!(rendered["private"], false);

        // Explicitly private
        st.r#private = true;
        let rendered_priv = render(&st);
        assert_eq!(rendered_priv["private"], true);

        // Deserializing JSON without "private" defaults to false
        let older = r#"{"status":"running","updated_ms":0,"updated_utc":"","version":1,"cognition":{},"voice":"off","listen":"","token":"abc"}"#;
        let parsed: ShellState = serde_json::from_str(older).expect("older state.json parses");
        assert!(!parsed.r#private);

        // Deserializing JSON with "private": true
        let priv_json = r#"{"status":"running","updated_ms":0,"updated_utc":"","version":1,"private":true,"cognition":{},"voice":"off","listen":"","token":"abc"}"#;
        let parsed_priv: ShellState =
            serde_json::from_str(priv_json).expect("private state.json parses");
        assert!(parsed_priv.r#private);
    }

    #[test]
    fn try_write_state_reports_errors_and_write_state_continues() {
        let dir = std::env::temp_dir().join(format!(
            "friday-state-write-{}-{}",
            std::process::id(),
            rand::random::<u32>()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let good = dir.join("state.json");
        try_write_state(&good, &serde_json::json!({ "status": "running" })).unwrap();
        assert!(good.exists());

        // Parent path is a regular file: write cannot succeed.
        let blocked = dir.join("blocked");
        std::fs::write(&blocked, "file").unwrap();
        let bad = blocked.join("state.json");
        assert!(try_write_state(&bad, &serde_json::json!({ "status": "running" })).is_err());
        // Non-essential write_state logs and returns without panicking.
        write_state(&bad, &serde_json::json!({ "status": "running" }));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// K1 (V2): a lag used to end the `state.json` writer, so the file stopped
    /// updating after a flood. A 4-slot channel and 5,000 events lag it for
    /// certain; it must count them, mark the goal `unknown`, and still write.
    #[tokio::test]
    async fn the_writer_survives_a_flood_and_counts_the_lag() {
        use std::sync::{atomic::AtomicBool, Arc};
        let dir = std::env::temp_dir().join(format!("writer-lag-{}", std::process::id()));
        let path = dir.join("state.json");
        let (tx, rx) = tokio::sync::broadcast::channel::<Event>(4);
        let mut st = state();
        st = apply_event(
            st,
            &Event::new(
                "goal.started",
                "planner",
                serde_json::json!({ "goal": "hold", "id": "g-held" }),
            ),
        );
        let st = Arc::new(tokio::sync::Mutex::new(st));
        // The flood lands before the writer runs: its first read is the lag.
        for i in 0..5000 {
            tx.send(Event::new("noise", "test", serde_json::json!({ "n": i })))
                .unwrap();
        }
        let stopping = Arc::new(AtomicBool::new(false));
        let writer = tokio::spawn(run_state_writer(
            rx,
            st.clone(),
            path.clone(),
            stopping,
            std::time::Duration::from_millis(20),
            None,
        ));
        let read = |p: &std::path::Path| -> Option<serde_json::Value> {
            serde_json::from_str(&std::fs::read_to_string(p).ok()?).ok()
        };
        // Wait (bounded) for the lag to be written.
        let mut doc = None;
        for _ in 0..500 {
            doc = read(&path).filter(|d| d["lag"]["events"].as_u64().unwrap_or(0) >= 4996);
            if doc.is_some() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        let doc = doc.expect("state.json carries the lag count");
        assert_eq!(doc["current"]["phase"], "unknown", "no stale phase on lag");
        // It is still alive: the heartbeat advances, and a real event is applied.
        let stamp = doc["updated_ms"].as_u64().unwrap();
        tx.send(Event::new(
            "goal.completed",
            "planner",
            serde_json::json!({ "id": "g-held", "result": { "text": "done" } }),
        ))
        .unwrap();
        let mut done = false;
        for _ in 0..500 {
            if let Some(d) = read(&path) {
                if d["last_goal"]["outcome"] == "completed"
                    && d["updated_ms"].as_u64().unwrap() > stamp
                {
                    done = true;
                    break;
                }
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        assert!(done, "the writer kept applying events after the lag");
        assert!(!writer.is_finished(), "a lag must not end the writer");
        drop(tx);
        writer.await.unwrap();
        std::fs::remove_dir_all(dir).ok();
    }

    /// Two writes to the same file at the same moment both succeed (they used to share
    /// one temp file, and the loser's rename failed).
    #[test]
    fn concurrent_writes_to_one_state_file_all_succeed() {
        struct Cleanup(std::path::PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                std::fs::remove_dir_all(&self.0).ok();
            }
        }
        let dir = std::env::temp_dir().join(format!("friday-state-race-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let _cleanup = Cleanup(dir.clone());
        let path = dir.join("state.json");
        let value = serde_json::json!({ "status": "running" });
        let threads: Vec<_> = (0..8)
            .map(|_| {
                let (path, value) = (path.clone(), value.clone());
                std::thread::spawn(move || (0..50).all(|_| try_write_state(&path, &value).is_ok()))
            })
            .collect();
        for t in threads {
            assert!(t.join().unwrap(), "a write failed");
        }
    }

    #[test]
    fn the_lag_counter_is_absent_until_something_is_lost() {
        let mut st = state();
        assert!(st.to_json(1, "t".into()).get("lag").is_none());
        st.lag.events = 3;
        assert_eq!(st.to_json(1, "t".into())["lag"]["events"], 3);
        // and a document without it still parses
        let old = r#"{"status":"running","updated_ms":1,"updated_utc":"t","version":1,
            "current":null,"last_goal":null,"cognition":{},"voice":"off",
            "telemetry":null,"command":null,"context_read":null,"token":"tok"}"#;
        assert_eq!(
            serde_json::from_str::<ShellState>(old).unwrap().lag,
            LagCounts::default()
        );
    }

    fn plan(id: &str, admission: &str, goal: &str) -> Event {
        Event::new(
            "plan.goal",
            "mobile",
            serde_json::json!({ "goal": goal, "request_id": id, "admission": admission }),
        )
    }

    fn started(id: &str, goal: &str) -> Event {
        Event::new(
            "goal.started",
            "planner",
            serde_json::json!({ "goal": goal, "id": id }),
        )
    }

    /// K3: an ask that waits behind the running one is in `queue` (id and age, never its
    /// text) and does not take `current`; it leaves the queue when it starts.
    #[test]
    fn a_waiting_ask_is_in_the_queue_not_in_current() {
        let mut st = apply_event(state(), &plan("r1", "running", "first goal"));
        assert_eq!(st.current.as_ref().unwrap().id, "r1");
        assert_eq!(st.current.as_ref().unwrap().phase, "accepted");
        st = apply_event(st, &started("r1", "first goal"));
        st = apply_event(st, &plan("r2", "queued", "my secret second goal"));
        st = apply_event(st, &plan("r3", "queued", "third"));
        let cur = st.current.as_ref().unwrap();
        assert_eq!((cur.id.as_str(), cur.phase.as_str()), ("r1", "active"));
        let ids: Vec<_> = st.queue.iter().map(|q| q.id.as_str()).collect();
        assert_eq!(ids, ["r2", "r3"]);

        let mut doc = st.to_json(st.queue[0].admitted_ms + 1500, "t".into());
        assert_eq!(doc["queue"][0]["id"], "r2");
        assert_eq!(doc["queue"][0]["age_ms"], 1500);
        assert!(
            !doc["queue"].to_string().contains("secret"),
            "no goal text in the queue"
        );
        // A reader that knows nothing of `queue` still gets everything else, and one
        // that does reads it back.
        doc.as_object_mut().unwrap().remove("queue");
        assert!(serde_json::from_value::<ShellState>(doc).is_ok());
        let round: ShellState =
            serde_json::from_value(st.to_json(st.queue[0].admitted_ms, "t".into())).unwrap();
        assert_eq!(round.queue[0].id, "r2");

        // r1 ends, r2 starts: it leaves the queue and becomes current.
        st = apply_event(
            st,
            &Event::new(
                "goal.completed",
                "planner",
                serde_json::json!({ "id": "r1", "result": { "text": "done" } }),
            ),
        );
        st = apply_event(st, &started("r2", "my secret second goal"));
        assert_eq!(st.current.as_ref().unwrap().id, "r2");
        assert_eq!(st.last_goal.as_ref().unwrap().id, "r1");
        assert_eq!(st.queue.len(), 1);
        assert_eq!(st.queue[0].id, "r3");
    }

    #[test]
    fn the_queue_is_absent_from_the_document_while_nothing_waits() {
        let st = apply_event(state(), &plan("r1", "running", "only"));
        assert!(st.to_json(1, "t".into()).get("queue").is_none());
    }

    /// K3: a waiting ask cancelled ends as `goal.cancelled` without `goal.started`: it
    /// leaves the queue, is the last goal, and the goal running is not touched.
    #[test]
    fn cancelling_a_waiting_ask_does_not_touch_the_running_goal() {
        let mut st = apply_event(state(), &plan("r1", "running", "first"));
        st = apply_event(st, &started("r1", "first"));
        st = apply_event(st, &plan("r2", "queued", "second"));
        st = apply_event(
            st,
            &Event::new(
                "goal.cancelled",
                "planner",
                serde_json::json!({ "id": "r2", "goal": "second",
                    "reason": "cancelled_by_human", "started": false }),
            ),
        );
        assert!(st.queue.is_empty());
        let cur = st.current.as_ref().unwrap();
        assert_eq!((cur.id.as_str(), cur.active), ("r1", true));
        let last = st.last_goal.as_ref().unwrap();
        assert_eq!(last.id, "r2");
        assert_eq!(last.outcome.as_deref(), Some("cancelled"));
        assert_eq!(last.started_ms, None, "it never started");
        assert_eq!(last.error.as_deref(), Some("cancelled_by_human"));
    }

    /// K5: a cancelled goal's `last_goal` carries what became of its work, and the late word
    /// that an action which outlived it has returned adds how long that took, to that goal
    /// only; a late word for another id changes nothing, and neither ends a goal.
    #[test]
    fn a_cancelled_goal_records_its_state_and_the_late_release_completes_it() {
        let mut st = apply_event(state(), &plan("r1", "running", "first"));
        st = apply_event(st, &started("r1", "first"));
        st = apply_event(
            st,
            &Event::new(
                "goal.cancelled",
                "planner",
                serde_json::json!({ "id": "r1", "goal": "first", "reason": "cancelled_by_human",
                    "cancel": "terminating", "terminating": true, "dispatched": true }),
            ),
        );
        let last = st.last_goal.as_ref().unwrap();
        assert_eq!(last.cancel.as_deref(), Some("terminating"));
        assert_eq!(last.released_ms, None, "still running");
        st = apply_event(st, &started("r2", "second"));
        let late = |id: &str| {
            Event::new(
                "goal.cancelled",
                "planner",
                serde_json::json!({ "id": id, "late": true, "cancel": "dispatched",
                    "released_ms": 1234 }),
            )
        };
        st = apply_event(st, &late("someone-else"));
        assert_eq!(st.last_goal.as_ref().unwrap().released_ms, None);
        st = apply_event(st, &late("r1"));
        let last = st.last_goal.as_ref().unwrap();
        assert_eq!(last.id, "r1");
        assert_eq!(last.released_ms, Some(1234));
        assert_eq!(last.cancel.as_deref(), Some("dispatched"));
        let cur = st.current.as_ref().unwrap();
        assert_eq!((cur.id.as_str(), cur.active), ("r2", true), "r2 untouched");
        let doc = st.to_json(1, "t".into());
        assert_eq!(doc["last_goal"]["cancel"], "dispatched");
        assert_eq!(doc["last_goal"]["released_ms"], 1234);
    }

    /// The gateway publishes `plan.goal` after the ask is admitted; if the runner's start
    /// event still came first, the late `plan.goal` leaves no ghost in `queue` and does
    /// not take an active goal back to `accepted`.
    #[test]
    fn a_plan_goal_that_comes_after_its_goal_started_changes_nothing() {
        // The ask started: its late `plan.goal` (queued, then running) is ignored.
        for admission in ["queued", "running"] {
            let mut st = apply_event(state(), &plan("r1", "running", "first"));
            st = apply_event(st, &started("r1", "first"));
            st = apply_event(st, &started("r2", "second"));
            st = apply_event(st, &plan("r2", admission, "second"));
            assert!(st.queue.is_empty(), "{admission}: no ghost: {:?}", st.queue);
            let cur = st.current.as_ref().unwrap();
            assert_eq!((cur.id.as_str(), cur.phase.as_str()), ("r2", "active"));
            assert_eq!(st.running.len(), 1, "r1 is still behind it, untouched");
        }
        // It started and ended before its `plan.goal` was seen.
        let mut st = apply_event(state(), &started("r2", "second"));
        st = apply_event(
            st,
            &Event::new(
                "goal.completed",
                "planner",
                serde_json::json!({ "id": "r2", "result": { "text": "done" } }),
            ),
        );
        st = apply_event(st, &plan("r2", "queued", "second"));
        assert!(st.queue.is_empty());
        assert!(st.current.is_none());
        assert_eq!(st.last_goal.as_ref().unwrap().id, "r2");
        // A repeated queued `plan.goal` is one entry.
        let mut st = apply_event(state(), &plan("r1", "running", "first"));
        st = apply_event(st, &plan("r2", "queued", "second"));
        st = apply_event(st, &plan("r2", "queued", "second"));
        assert_eq!(st.queue.len(), 1);
    }

    /// Any end for an id takes it out of the queue, and one cancelled while it was only
    /// `accepted` does not keep a start time.
    #[test]
    fn every_end_prunes_the_queue_and_an_accepted_cancel_never_started() {
        for kind in ["goal.completed", "goal.failed", "goal.cancelled"] {
            let mut st = apply_event(state(), &plan("r1", "running", "first"));
            st = apply_event(st, &started("r1", "first"));
            st = apply_event(st, &plan("r2", "queued", "second"));
            st = apply_event(
                st,
                &Event::new(
                    kind,
                    "planner",
                    serde_json::json!({ "id": "r2", "goal": "second" }),
                ),
            );
            assert!(st.queue.is_empty(), "{kind} leaves nothing queued");
        }
        let mut st = apply_event(state(), &plan("r1", "running", "first"));
        assert!(st.current.as_ref().unwrap().started_ms.is_some());
        st = apply_event(
            st,
            &Event::new(
                "goal.cancelled",
                "planner",
                serde_json::json!({ "id": "r1", "goal": "first", "started": false }),
            ),
        );
        assert_eq!(st.last_goal.as_ref().unwrap().started_ms, None);
        // The same in a rebuild: admitted to run next, not started.
        let mut t = crate::request_table::RequestTable::new(4);
        t.admit("r5".into(), serde_json::json!({ "goal": "x" }));
        let mut st = state();
        rebuild_from_table(&mut st, &t.snapshot());
        let cur = st.current.unwrap();
        assert_eq!((cur.phase.as_str(), cur.started_ms), ("accepted", None));
    }

    /// An ask turned away (not admitted: the bus path has no reply to say `busy` in) ends
    /// the same way and never closes the goal that is running.
    #[test]
    fn an_ask_turned_away_never_closes_the_running_goal() {
        let mut st = apply_event(state(), &plan("r1", "running", "first"));
        st = apply_event(st, &started("r1", "first"));
        st = apply_event(
            st,
            &Event::new(
                "goal.failed",
                "planner",
                serde_json::json!({ "id": "r9", "goal": "late", "error": "busy",
                    "started": false }),
            ),
        );
        assert!(st.current.as_ref().unwrap().active);
        assert_eq!(
            st.last_goal.as_ref().unwrap().outcome.as_deref(),
            Some("failed")
        );
    }

    /// An ask cancelled before it began, while it was the one admitted to run next
    /// (`current`, phase accepted), closes `current` as before.
    #[test]
    fn cancelling_the_ask_admitted_to_run_next_closes_current() {
        let mut st = apply_event(state(), &plan("r1", "running", "first"));
        st = apply_event(
            st,
            &Event::new(
                "goal.cancelled",
                "planner",
                serde_json::json!({ "id": "r1", "goal": "first", "started": false }),
            ),
        );
        assert!(st.current.is_none());
        assert_eq!(
            st.last_goal.as_ref().unwrap().outcome.as_deref(),
            Some("cancelled")
        );
    }

    /// K3 (V2): after a lag the writer rebuilds `current` and `queue` from the runner's
    /// request table, not from its own document that missed events.
    #[tokio::test]
    async fn after_a_lag_current_and_queue_match_the_request_table() {
        use crate::request_table::Requests;
        use std::sync::{atomic::AtomicBool, Arc};
        let dir = std::env::temp_dir().join(format!("writer-table-{}", std::process::id()));
        let path = dir.join("state.json");
        let requests = Requests::new(4);
        let ask = |g: &str| serde_json::json!({ "goal": g, "session_id": "s" });
        {
            let mut t = requests.lock();
            for (id, goal) in [("r1", "first"), ("r2", "second"), ("r3", "third")] {
                t.admit(id.into(), ask(goal));
                t.make_ready(id);
            }
            t.start_next();
        }
        // The document has seen only an older goal start; every event after it is lost.
        let mut doc = apply_event(state(), &started("r0", "older"));
        doc = apply_event(
            doc,
            &plan("rx", "queued", "a ghost the table no longer has"),
        );
        let st = Arc::new(tokio::sync::Mutex::new(doc));
        let (tx, rx) = tokio::sync::broadcast::channel::<Event>(4);
        for i in 0..5000 {
            tx.send(Event::new("noise", "test", serde_json::json!({ "n": i })))
                .unwrap();
        }
        // r0 ended and is remembered by the table.
        {
            let mut t = requests.lock();
            t.finish("r0", "completed");
        }
        let table = requests.clone();
        let writer = tokio::spawn(run_state_writer(
            rx,
            st.clone(),
            path.clone(),
            Arc::new(AtomicBool::new(false)),
            std::time::Duration::from_millis(20),
            Some(Arc::new(move || table.lock().snapshot())),
        ));
        let read = |p: &std::path::Path| -> Option<serde_json::Value> {
            serde_json::from_str(&std::fs::read_to_string(p).ok()?).ok()
        };
        let mut doc = None;
        for _ in 0..500 {
            doc = read(&path).filter(|d| d["lag"]["events"].as_u64().unwrap_or(0) >= 4996);
            if doc.is_some() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        let doc = doc.expect("state.json carries the lag count");
        let table = requests.lock().snapshot();
        assert_eq!(
            doc["current"]["id"],
            table.current.as_ref().unwrap().id.as_str()
        );
        assert_eq!(doc["current"]["id"], "r1");
        assert_eq!(doc["current"]["phase"], "active");
        let queued: Vec<_> = doc["queue"]
            .as_array()
            .unwrap()
            .iter()
            .map(|q| q["id"].as_str().unwrap().to_string())
            .collect();
        assert_eq!(
            queued,
            table.queue.iter().map(|q| q.id.clone()).collect::<Vec<_>>()
        );
        assert_eq!(queued, ["r2", "r3"], "the ghost entry is gone");
        // The goal whose end was lost is closed with the table's outcome.
        assert_eq!(doc["last_goal"]["id"], "r0");
        assert_eq!(doc["last_goal"]["outcome"], "completed");
        drop(tx);
        writer.await.unwrap();
        std::fs::remove_dir_all(dir).ok();
    }

    /// The same rebuild, when the table has nothing running or waiting any more.
    #[test]
    fn a_rebuild_with_an_empty_table_clears_current_and_queue() {
        use crate::request_table::RequestTable;
        let mut t = RequestTable::new(4);
        t.admit("r1".into(), serde_json::json!({ "goal": "a" }));
        t.make_ready("r1");
        t.start_next();
        t.finish("r1", "failed");
        let mut st = apply_event(state(), &started("r1", "a"));
        st = apply_event(st, &plan("r2", "queued", "b"));
        rebuild_from_table(&mut st, &t.snapshot());
        assert!(st.current.is_none());
        assert!(st.queue.is_empty());
        let last = st.last_goal.unwrap();
        assert_eq!(
            (last.id.as_str(), last.outcome.as_deref()),
            ("r1", Some("failed"))
        );
        // A goal the table never heard of is marked unknown, as before the table.
        let mut st = apply_event(state(), &started("r7", "x"));
        rebuild_from_table(&mut st, &RequestTable::new(4).snapshot());
        assert_eq!(st.current.unwrap().phase, "unknown");
    }

    fn ends(kind: &str, id: &str, goal: &str, text: &str) -> Event {
        Event::new(
            kind,
            "planner",
            serde_json::json!({ "id": id, "goal": goal, "result": { "text": text } }),
        )
    }

    /// Five asks (some with the same words) admitted at once, run one after another:
    /// `last_goal` holds only the newest, but each ask finds its own answer by id.
    fn five_asks_done() -> ShellState {
        let mut st = state();
        for n in 1..=5 {
            let admission = if n == 1 { "running" } else { "queued" };
            // Two asks share the same words.
            let goal = if n % 2 == 0 {
                "same words".to_string()
            } else {
                format!("ask {n}")
            };
            st = apply_event(st, &plan(&format!("r{n}"), admission, &goal));
        }
        for n in 1..=5 {
            let goal = if n % 2 == 0 {
                "same words".to_string()
            } else {
                format!("ask {n}")
            };
            st = apply_event(st, &started(&format!("r{n}"), &goal));
            st = apply_event(
                st,
                &ends(
                    "goal.completed",
                    &format!("r{n}"),
                    &goal,
                    &format!("answer {n}"),
                ),
            );
        }
        st
    }

    /// K11: the answer text of a queued ask survives `last_goal` moving on, and equal
    /// words never mix up two asks.
    #[test]
    fn each_of_five_asks_finds_its_own_answer_by_id_after_last_goal_moved_on() {
        let st = five_asks_done();
        assert_eq!(st.last_goal.as_ref().unwrap().id, "r5");
        let doc = st.to_json(now_ms(), "t".into());
        let recent = doc["recent"].as_array().expect("recent is rendered");
        assert_eq!(recent.len(), 5);
        for n in 1..=5 {
            let got = recent
                .iter()
                .find(|g| g["id"] == format!("r{n}"))
                .unwrap_or_else(|| panic!("r{n} is missing"));
            assert_eq!(got["result"], format!("answer {n}"));
            assert_eq!(got["outcome"], "completed");
            assert!(got["completed_ms"].is_u64());
        }
        // r2 and r4 asked the same words: each has its own.
        assert_eq!(recent[1]["goal"], recent[3]["goal"]);
        assert_ne!(recent[1]["result"], recent[3]["result"]);
    }

    /// K11: the last `waiting + 1` (5 by default) and no more; the oldest goes first.
    #[test]
    fn recent_keeps_the_last_five() {
        let mut st = five_asks_done();
        st = apply_event(st, &plan("r6", "running", "sixth"));
        st = apply_event(st, &started("r6", "sixth"));
        st = apply_event(st, &ends("goal.completed", "r6", "sixth", "answer 6"));
        let ids: Vec<_> = st.recent.iter().map(|g| g.id.as_str()).collect();
        assert_eq!(ids, ["r2", "r3", "r4", "r5", "r6"]);
    }

    /// K11: ten minutes, on the document's own clock; `recent` is absent once empty.
    #[test]
    fn recent_expires_after_ten_minutes() {
        let mut st = five_asks_done();
        for (n, g) in st.recent.iter_mut().enumerate() {
            g.completed_ms = Some(1_000 * (n as u64 + 1));
        }
        let count = |now: u64| {
            st.to_json(now, "t".into())["recent"]
                .as_array()
                .map_or(0, Vec::len)
        };
        assert_eq!(count(1_000 + 599_999), 5);
        // The oldest is out at ten minutes, the rest follow as theirs pass.
        assert_eq!(count(1_000 + 600_000), 4);
        assert_eq!(count(3_000 + 600_000), 2);
        assert_eq!(count(5_000 + 600_000), 0);
        assert!(st
            .to_json(5_000 + 600_000, "t".into())
            .get("recent")
            .is_none());
    }

    /// K11: a cancelled queued ask, a failed one and a paused one are each retrievable
    /// with how they ended; a paused ask stays `current` as it did.
    #[test]
    fn every_way_an_ask_ends_is_kept_by_id() {
        let mut st = apply_event(state(), &plan("r1", "running", "one"));
        st = apply_event(st, &plan("r2", "queued", "two"));
        st = apply_event(st, &plan("r3", "queued", "three"));
        st = apply_event(st, &started("r1", "one"));
        st = apply_event(
            st,
            &Event::new(
                "goal.cancelled",
                "planner",
                serde_json::json!({ "id": "r2", "goal": "two", "reason": "cancelled_by_human",
                    "started": false }),
            ),
        );
        st = apply_event(
            st,
            &Event::new(
                "goal.failed",
                "planner",
                serde_json::json!({ "id": "r1", "goal": "one", "error": "no model reachable",
                    "effect": "failed" }),
            ),
        );
        let by = |st: &ShellState, id: &str| st.recent.iter().find(|g| g.id == id).cloned();
        let two = by(&st, "r2").expect("the cancelled ask is kept");
        assert_eq!(two.outcome.as_deref(), Some("cancelled"));
        let one = by(&st, "r1").expect("the failed ask is kept");
        assert_eq!(one.outcome.as_deref(), Some("failed"));
        assert_eq!(one.error.as_deref(), Some("no model reachable"));
        assert_eq!(one.effect.as_deref(), Some("failed"));
        assert!(by(&st, "r3").is_none(), "a waiting ask has not ended");
        st = apply_event(st, &started("r3", "three"));
        st = apply_event(
            st,
            &Event::new(
                "goal.paused",
                "planner",
                serde_json::json!({ "id": "r3", "goal": "three" }),
            ),
        );
        assert_eq!(by(&st, "r3").unwrap().outcome.as_deref(), Some("paused"));
        assert_eq!(st.current.as_ref().unwrap().id, "r3");
    }

    /// K11: the same ask ending twice (the late word of a cancel) keeps one entry, and the
    /// late release lands in it too.
    #[test]
    fn the_late_release_reaches_the_kept_entry() {
        let mut st = apply_event(state(), &plan("r1", "running", "first"));
        st = apply_event(st, &started("r1", "first"));
        st = apply_event(
            st,
            &Event::new(
                "goal.cancelled",
                "planner",
                serde_json::json!({ "id": "r1", "goal": "first", "cancel": "terminating" }),
            ),
        );
        st = apply_event(st, &started("r2", "second"));
        st = apply_event(
            st,
            &Event::new(
                "goal.cancelled",
                "planner",
                serde_json::json!({ "id": "r1", "late": true, "cancel": "dispatched",
                    "released_ms": 77 }),
            ),
        );
        assert_eq!(st.recent.iter().filter(|g| g.id == "r1").count(), 1);
        let r1 = st.recent.iter().find(|g| g.id == "r1").unwrap();
        assert_eq!(
            (r1.released_ms, r1.cancel.as_deref()),
            (Some(77), Some("dispatched"))
        );
    }

    /// K11: an answer longer than 64 KiB is cut in `recent` (on a character boundary);
    /// `last_goal` keeps all of its own.
    #[test]
    fn a_long_answer_is_cut_in_recent_and_whole_in_last_goal() {
        let long = "é".repeat(MAX_RECENT_TEXT); // two bytes each
        let mut st = apply_event(state(), &plan("r1", "running", "first"));
        st = apply_event(st, &started("r1", "first"));
        st = apply_event(st, &ends("goal.completed", "r1", "first", &long));
        let kept = st.recent[0].result.as_ref().unwrap();
        assert!(kept.len() <= MAX_RECENT_TEXT && kept.len() > MAX_RECENT_TEXT - 4);
        assert_eq!(
            st.last_goal
                .as_ref()
                .unwrap()
                .result
                .as_ref()
                .unwrap()
                .len(),
            long.len()
        );
    }

    /// K11: after a lag the writer closes a goal from the table's word; it is kept by id
    /// (its text is lost with the event).
    #[test]
    fn a_goal_closed_from_the_table_is_kept_by_id() {
        let mut st = apply_event(state(), &plan("r1", "running", "first"));
        st = apply_event(st, &started("r1", "first"));
        let table = crate::request_table::Snapshot {
            current: None,
            queue: vec![],
            recent: vec![crate::request_table::FinishedRequest {
                id: "r1".into(),
                outcome: "completed".into(),
                finished_ms: now_ms(),
            }],
        };
        rebuild_from_table(&mut st, &table);
        assert_eq!(st.recent.len(), 1);
        assert_eq!(st.recent[0].id, "r1");
        assert_eq!(st.recent[0].outcome.as_deref(), Some("completed"));
        assert_eq!(st.recent[0].result, None);
    }

    /// K11: A runs, B waits; the writer lags while A ends and B starts and ends. Nothing of
    /// B is left in the events, but the table knows how it ended: B is in `recent` with that
    /// outcome (no answer text), not unknown.
    #[test]
    fn an_ask_that_started_and_ended_inside_a_lag_is_kept_by_id() {
        let mut st = apply_event(state(), &plan("r1", "running", "first"));
        st = apply_event(st, &started("r1", "first"));
        st = apply_event(st, &plan("r2", "queued", "second"));
        assert_eq!(st.queue.len(), 1);
        let fin = |id: &str, outcome: &str| crate::request_table::FinishedRequest {
            id: id.into(),
            outcome: outcome.into(),
            finished_ms: now_ms(),
        };
        let table = crate::request_table::Snapshot {
            current: None,
            queue: vec![],
            recent: vec![fin("r1", "completed"), fin("r2", "failed")],
        };
        rebuild_from_table(&mut st, &table);
        assert!(st.queue.is_empty() && st.current.is_none());
        let by = |id: &str| st.recent.iter().find(|g| g.id == id).cloned();
        assert_eq!(by("r1").unwrap().outcome.as_deref(), Some("completed"));
        let b = by("r2").expect("the ask that ran inside the lag is kept");
        assert_eq!(b.outcome.as_deref(), Some("failed"));
        assert_eq!(b.result, None);
    }

    /// An older reader without `recent` still parses the document, and one with it reads
    /// it back.
    #[test]
    fn recent_is_an_optional_field() {
        let st = five_asks_done();
        let doc = st.to_json(now_ms(), "t".into());
        let round: ShellState = serde_json::from_value(doc.clone()).unwrap();
        assert_eq!(round.recent.len(), 5);
        let mut old = doc;
        old.as_object_mut().unwrap().remove("recent");
        assert!(serde_json::from_value::<ShellState>(old)
            .unwrap()
            .recent
            .is_empty());
    }
}

/// The quiet contract's flag (`friday quiet`): while this file exists in the
/// state directory FRIDAY's extras stay silent: the pet is hidden, no bubbles,
/// no spoken answers. An empty file is quiet with no end; a unix time in it is
/// the end of a lease (`friday quiet for 2h`, see [`quiet_end_in`]); readers that
/// only look at whether the file exists keep working, and the daemon removes the
/// flag at the end time.
pub fn quiet_flag_in(state_dir: &std::path::Path) -> std::path::PathBuf {
    state_dir.join("quiet")
}

/// Whether the quiet contract is on for this user.
pub fn quiet_on() -> bool {
    let dir = friday_intelligence::egress::state_dir_from(|k| std::env::var(k).ok(), cfg!(windows));
    quiet_active_in(&dir, chrono::Local::now().timestamp())
}

/// When a quiet lease ends (`friday quiet for 2h`): the flag file's content is
/// a unix time. An empty flag, or any other content, is quiet with no end.
pub fn quiet_end_in(state_dir: &std::path::Path) -> Option<i64> {
    std::fs::read_to_string(quiet_flag_in(state_dir))
        .ok()?
        .trim()
        .parse::<i64>()
        .ok()
        .filter(|t| *t > 1_000_000_000)
}

/// Quiet is on at `now`. A lease that has ended is not quiet any more, and the
/// flag is taken away on the spot (so a reader that only checks the file, the
/// shell, sees it go the next time anything asks).
pub fn quiet_active_in(state_dir: &std::path::Path, now: i64) -> bool {
    if !quiet_flag_in(state_dir).exists() {
        return false;
    }
    match quiet_end_in(state_dir) {
        Some(end) if end <= now => {
            let _ = std::fs::remove_file(quiet_flag_in(state_dir));
            false
        }
        _ => true,
    }
}

/// `friday quiet for <duration>`: quiet that ends by itself at `now + secs`.
/// Refused while quiet is on with no end (the lease would cut it short).
pub fn quiet_for(state_dir: &std::path::Path, now: i64, secs: i64) -> Result<i64, String> {
    if quiet_active_in(state_dir, now) && quiet_end_in(state_dir).is_none() {
        return Err(
            "Quiet is already on with no end. friday quiet off first if you want it to end by itself."
                .into(),
        );
    }
    let end = now + secs;
    std::fs::create_dir_all(state_dir).map_err(|e| e.to_string())?;
    std::fs::write(quiet_flag_in(state_dir), end.to_string()).map_err(|e| e.to_string())?;
    Ok(end)
}

#[cfg(test)]
mod quiet_tests {
    use super::*;

    #[test]
    fn a_quiet_lease_ends_by_itself_and_an_empty_flag_never_does() {
        let dir = std::env::temp_dir().join(format!("quiet-lease-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let now = 1_800_000_000;
        assert!(!quiet_active_in(&dir, now));
        // a plain flag has no end
        std::fs::write(quiet_flag_in(&dir), "").unwrap();
        assert!(quiet_active_in(&dir, now + 10 * 86_400) && quiet_end_in(&dir).is_none());
        // quiet for is refused over it
        assert!(quiet_for(&dir, now, 3600).unwrap_err().contains("no end"));
        std::fs::remove_file(quiet_flag_in(&dir)).unwrap();
        // a lease: on until the end, gone at the end (the flag is removed)
        assert_eq!(quiet_for(&dir, now, 3600).unwrap(), now + 3600);
        assert_eq!(quiet_end_in(&dir), Some(now + 3600));
        assert!(quiet_active_in(&dir, now + 3599));
        assert!(!quiet_active_in(&dir, now + 3600));
        assert!(!quiet_flag_in(&dir).exists());
        // a second lease replaces the first
        quiet_for(&dir, now, 600).unwrap();
        quiet_for(&dir, now, 7200).unwrap();
        assert_eq!(quiet_end_in(&dir), Some(now + 7200));
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn the_flag_lives_in_the_state_directory() {
        let dir = std::env::temp_dir().join(format!("quiet-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let flag = quiet_flag_in(&dir);
        assert_eq!(flag.file_name().unwrap(), "quiet");
        assert!(!flag.exists());
        std::fs::write(&flag, "").unwrap();
        assert!(flag.exists());
        std::fs::remove_dir_all(dir).ok();
    }

    fn begin(id: &str) -> Event {
        Event::new(
            "goal.started",
            "planner",
            serde_json::json!({ "id": id, "goal": "open x" }),
        )
    }

    /// I7: a late `goal.completed` for a launch that ended `dispatched` moves that goal (in
    /// `last_goal` and `recent`) to `started` or `verified`, forwards only, touches no other id,
    /// and is no goal of its own.
    #[test]
    fn a_late_completed_moves_only_that_goal_forward() {
        let ends = |id: &str, effect: &str| {
            Event::new(
                "goal.completed",
                "planner",
                serde_json::json!({ "id": id, "goal": "open x", "result": "Requested the launch of X.",
                    "effect": effect }),
            )
        };
        let late = |id: &str, effect: &str| {
            Event::new(
                "goal.completed",
                "planner",
                serde_json::json!({ "id": id, "late": true, "effect": effect,
                    "result": format!("{effect} text"), "evidence": "checked: a new window of X opened" }),
            )
        };
        let mut st = ShellState::starting("tok".into());
        for id in ["r1", "r2"] {
            st = apply_event(st, &begin(id));
            st = apply_event(st, &ends(id, "dispatched"));
        }
        // r1 is in `recent` only now; r2 is `last_goal`.
        st = apply_event(st, &late("r1", "started"));
        let r1 = st.recent.iter().find(|r| r.id == "r1").unwrap();
        assert_eq!(r1.effect.as_deref(), Some("started"));
        assert_eq!(r1.result.as_deref(), Some("started text"));
        let last = st.last_goal.as_ref().unwrap();
        assert_eq!(
            (last.id.as_str(), last.effect.as_deref()),
            ("r2", Some("dispatched"))
        );
        // Forward only: verified takes over started, started never takes over verified.
        st = apply_event(st, &late("r1", "verified"));
        st = apply_event(st, &late("r1", "started"));
        let r1 = st.recent.iter().find(|r| r.id == "r1").unwrap();
        assert_eq!(r1.effect.as_deref(), Some("verified"));
        assert_eq!(
            r1.evidence.as_deref(),
            Some("checked: a new window of X opened")
        );
        // The goal in `last_goal` takes it too, and no goal is started or ended by it.
        st = apply_event(st, &late("r2", "verified"));
        assert_eq!(
            st.last_goal.as_ref().unwrap().effect.as_deref(),
            Some("verified")
        );
        assert!(st.current.is_none());
        // An id nobody knows (evicted, cancelled, older) changes nothing.
        let before = serde_json::to_string(&st).unwrap();
        st = apply_event(st, &late("r9", "verified"));
        assert_eq!(serde_json::to_string(&st).unwrap(), before);
    }

    /// I7: only a goal that completed and was `dispatched` can be moved; a failed or cancelled one,
    /// or one that acted on nothing, is never upgraded.
    #[test]
    fn a_late_completed_never_upgrades_what_was_not_a_dispatched_launch() {
        let late = Event::new(
            "goal.completed",
            "planner",
            serde_json::json!({ "id": "r1", "late": true, "effect": "verified", "result": "X is open." }),
        );
        for (kind, effect) in [
            ("goal.failed", Some("failed")),
            ("goal.cancelled", None),
            ("goal.completed", None),
            ("goal.completed", Some("partial")),
        ] {
            let mut payload =
                serde_json::json!({ "id": "r1", "goal": "g", "error": "e", "result": "r" });
            if let Some(e) = effect {
                payload["effect"] = serde_json::json!(e);
            }
            let mut st = apply_event(
                ShellState::starting("tok".into()),
                &Event::new(kind, "planner", payload),
            );
            let before = serde_json::to_string(&st).unwrap();
            st = apply_event(st, &late);
            assert_eq!(
                serde_json::to_string(&st).unwrap(),
                before,
                "{kind} {effect:?}"
            );
        }
    }
}
