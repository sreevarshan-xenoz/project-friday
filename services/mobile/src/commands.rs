//! Structured command gateway (M6.2a).
//!
//! The phone never sends free text and never understands FRIDAY internals. It
//! sends a small set of **structured commands**; this gateway translates each into
//! a real FRIDAY [`EventBus`] event that the Planner / AgentKernel / Recovery would
//! consume. The result is returned to the phone as a [`ServerMessage::CommandResult`].
//!
//! This is the single, stable protocol the launcher codes against. New capabilities
//! are new command methods here — not new phone-side logic.

use std::sync::Arc;

use friday_core::event::{Event, EventBus};
use serde_json::json;

use crate::goal_runner::GoalRunnerHandle;
use crate::protocol::ServerMessage;
use crate::request_table::Admission;
use crate::session::SessionRegistry;
use crate::transport::Command;

/// Canonical command methods. The launcher codes against these constants only.
pub mod method {
    pub const PLANNER_GOAL: &str = "planner.goal";
    pub const TASK_CANCEL: &str = "task.cancel";
    pub const TASK_PAUSE: &str = "task.pause";
    pub const TASK_APPROVE: &str = "task.approve";
    pub const SYSTEM_INFO: &str = "system.info";
    /// Explicit, user-initiated Screen context read (R5-2-5-2). Composed by the
    /// daemon: collector → ContextGate → EgressGate → provider. Never ambient.
    pub const CONTEXT_READ: &str = "context.read";
    /// Where a control is in the window in front (`friday where`): the same
    /// guard and gates as `context.read`; the model is shown control names
    /// and answers with an id, never a place.
    pub const UI_WHERE: &str = "ui.where";
    /// Read the desktop pet's current look (counts + fixed-pool line only).
    pub const PET_LOOK: &str = "pet.look";
    /// Pet the desktop pet (same touch path as desktop petting).
    pub const PET_TOUCH: &str = "pet.touch";
}

/// Translates structured mobile commands into bus events + command results.
pub struct CommandGateway {
    bus: EventBus,
    sessions: Arc<SessionRegistry>,
    goals: Option<GoalRunnerHandle>,
}

impl CommandGateway {
    pub fn new(bus: EventBus, sessions: Arc<SessionRegistry>) -> Self {
        Self {
            bus,
            sessions,
            goals: None,
        }
    }

    /// Admit `planner.goal` asks into this runner (K3): each gets its request id
    /// before it is accepted, and the reply says whether it runs, waits or is busy.
    /// Without a runner (tests that only look at the bus) an ask is published as it
    /// always was and carries no id.
    pub fn with_goals(mut self, goals: GoalRunnerHandle) -> Self {
        self.goals = Some(goals);
        self
    }

    /// Handle one command and return the result to send back to the phone.
    pub async fn dispatch(&self, cmd: &Command) -> ServerMessage {
        let id = cmd.id.clone();
        let result = match cmd.method.as_str() {
            method::PLANNER_GOAL => {
                // First thing: when the ask got here (the timing contract's clock).
                let received = std::time::Instant::now();
                let goal = cmd
                    .params
                    .get("goal")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let confirm = cmd
                    .params
                    .get("confirm")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string());
                let web = cmd
                    .params
                    .get("web")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                // The GoalRunner subscribes to `plan.goal` and runs the goal.
                // The session id rides along so the runner keeps this
                // conversation continuous (per-session context, S1).
                // A client that keeps one conversation across asks (friday-ctl
                // does) names it; otherwise each connection is its own.
                let session = cmd
                    .params
                    .get("conversation")
                    .and_then(|v| v.as_str())
                    .filter(|c| {
                        (1..=64).contains(&c.len())
                            && c.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '-')
                    })
                    .unwrap_or(&cmd.session_id);
                let mut payload = json!({ "goal": goal, "session_id": session });
                if let Some(c) = confirm {
                    payload["confirm"] = json!(c);
                }
                // The card the yes answers (K8), and who answered it: `act` is the host's
                // own auto-confirm at the owner's "act" level. Optional; without the id a
                // confirm counts for nothing and the question is asked again.
                if let Some(c) = cmd
                    .params
                    .get("confirm_id")
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty() && s.len() <= 64)
                {
                    payload["confirm_id"] = json!(c);
                }
                if cmd.params.get("confirm_by").and_then(|v| v.as_str()) == Some("act") {
                    payload["confirm_by"] = json!("act");
                }
                if web {
                    payload["web"] = json!(true);
                }
                if cmd.params.get("thorough").and_then(|v| v.as_bool()) == Some(true) {
                    payload["thorough"] = json!(true);
                }
                // A standing task asking on its own: only what can be undone runs.
                if cmd.params.get("scheduled").and_then(|v| v.as_bool()) == Some(true) {
                    payload["scheduled"] = json!(true);
                }
                // Typed with nothing added: may use a public free tier (LAI-6).
                if cmd.params.get("typed").and_then(|v| v.as_bool()) == Some(true) {
                    payload["typed"] = json!(true);
                }
                // A person is there to be asked about a first request to a new
                // provider host (friday-ctl says so unless a script, an agent
                // or a mission runs it); no word means nobody is.
                if cmd.params.get("person").and_then(|v| v.as_bool()) == Some(true) {
                    payload["person"] = json!(true);
                }
                if let Some(avoid) = cmd.params.get("avoid").filter(|v| v.is_object()) {
                    payload["avoid"] = avoid.clone();
                }
                if let Some(cwd) = cmd
                    .params
                    .get("cwd")
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    payload["cwd"] = json!(cwd);
                }
                let Some(goals) = &self.goals else {
                    let _ = self
                        .bus
                        .publish(Event::new("plan.goal", "mobile", payload))
                        .await;
                    return ServerMessage::CommandResult {
                        id,
                        ok: true,
                        result: json!({ "accepted": true }),
                    };
                };
                // Nothing to run is not an ask: say so, rather than accept it and end it
                // without a word.
                if goal.trim().is_empty() {
                    return ServerMessage::CommandResult {
                        id,
                        ok: false,
                        result: json!({ "error": "the goal is empty" }),
                    };
                }
                // The id comes first; then the ask is admitted (or turned away) and only
                // then is it accepted. `plan.goal` still goes out, for observers, before
                // the runner is let start it.
                let request_id = crate::request_table::new_id();
                payload["request_id"] = json!(request_id);
                // Optional: when the host's hotkey fired, in ms since boot (CLOCK_BOOTTIME on
                // Linux, GetTickCount64 on Windows), and when its first card was drawn.
                let press = cmd.params.get("press_boot_ms").and_then(|v| v.as_u64());
                let shown = cmd.params.get("shown_boot_ms").and_then(|v| v.as_u64());
                let (admission, position) = match goals.admit(request_id.clone(), payload.clone()) {
                    Admission::Busy => {
                        return ServerMessage::CommandResult {
                            id,
                            ok: false,
                            result: json!({
                                "admission": "busy",
                                "error": "busy: a goal is running and others are already waiting, try again in a moment",
                            }),
                        };
                    }
                    Admission::Running => ("running", None),
                    Admission::Queued(n) => ("queued", Some(n)),
                };
                // Timed by its id from here on (a turned-away ask has no stages).
                crate::timings::begin_at(&request_id, received);
                if let Some(p) = press {
                    crate::timings::press(&request_id, p);
                    if let Some(s) = shown {
                        crate::timings::react(&request_id, p, s);
                    }
                }
                crate::timings::mark(&request_id, "admission");
                payload["admission"] = json!(admission);
                // Who sent it: the bus bridge sends the answer to this session only (K11).
                payload["reply_to"] = json!(cmd.session_id);
                let mut reply = json!({
                    "accepted": true,
                    "request_id": request_id,
                    "admission": admission,
                });
                if let Some(g) = goals.generation(&request_id) {
                    reply["generation"] = json!(g);
                }
                if let Some(n) = position {
                    payload["position"] = json!(n);
                    reply["position"] = json!(n);
                }
                // The runner has the card's id from the admitted copy; observers of the
                // bus do not get it (K8).
                if let Some(o) = payload.as_object_mut() {
                    o.remove("confirm_id");
                }
                let _ = self
                    .bus
                    .publish(Event::new("plan.goal", "mobile", payload))
                    .await;
                goals.wake(&request_id);
                reply
            }
            method::TASK_CANCEL | method::TASK_PAUSE | method::TASK_APPROVE => {
                let suffix = match cmd.method.as_str() {
                    method::TASK_CANCEL => "cancel",
                    method::TASK_PAUSE => "pause",
                    _ => "approve",
                };
                let task_id = cmd
                    .params
                    .get("task_id")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                // A cancel or pause is done here, at once, by request id (and generation
                // when the client knows it), and the reply says what became of it. It
                // never waits for the runner. An approve only goes out on the bus (the
                // runner handles it on its own task).
                let generation = cmd.params.get("generation").and_then(|g| g.as_u64());
                let mut reply = json!({ "accepted": true });
                if let Some(goals) = &self.goals {
                    match cmd.method.as_str() {
                        method::TASK_CANCEL => {
                            reply = goals.control().cancel(&task_id, generation).await;
                        }
                        method::TASK_PAUSE => reply = goals.control().pause(&task_id, generation),
                        _ => {}
                    }
                }
                let mut event = json!({ "task_id": task_id });
                if let Some(g) = generation {
                    event["generation"] = json!(g);
                }
                let _ = self
                    .bus
                    .publish(Event::new(format!("task.{suffix}"), "mobile", event))
                    .await;
                self.track_task(&cmd.session_id, &cmd.method, &task_id);
                reply
            }
            method::SYSTEM_INFO => {
                // Real, fresh host metrics (no caching, no synthetic data).
                let s = crate::probe::SystemProbe::sample();
                serde_json::to_value(&s).unwrap_or_else(|_| json!({}))
            }
            method::PET_LOOK | method::PET_TOUCH => {
                let dir = crate::shell_state::ShellState::default_path()
                    .parent()
                    .unwrap_or(std::path::Path::new("."))
                    .to_path_buf();
                self.dispatch_pet(cmd.method == method::PET_TOUCH, &dir)
                    .await
            }
            other => {
                return ServerMessage::CommandResult {
                    id,
                    ok: false,
                    result: json!({ "error": "unknown command", "method": other }),
                };
            }
        };
        ServerMessage::CommandResult {
            id,
            ok: true,
            result,
        }
    }

    async fn dispatch_pet(&self, is_touch: bool, state_dir: &std::path::Path) -> serde_json::Value {
        if !crate::pet_life::phone_allowed(state_dir) {
            return json!({ "hidden": true });
        }
        let now = chrono::Local::now().timestamp();
        let hour = chrono::Timelike::hour(&chrono::Local::now());
        let speak = crate::features::on("pet-speech") && !crate::shell_state::quiet_on();
        let look = if is_touch {
            crate::pet_life::phone_touch(state_dir, now, hour, speak)
        } else {
            crate::pet_life::phone_look(state_dir, now, hour, speak)
        };
        let body = match look {
            Some(l) => serde_json::to_value(&l).unwrap_or_else(|_| json!({ "hidden": true })),
            None => json!({ "hidden": true }),
        };
        let _ = self
            .bus
            .publish(Event::new("pet.look", "mobile", body.clone()))
            .await;
        body
    }

    fn track_task(&self, session_id: &str, method: &str, task_id: &str) {
        if session_id.is_empty() || task_id.is_empty() {
            return;
        }
        let sid = session_id.to_string();
        let tid = task_id.to_string();
        match method {
            method::TASK_APPROVE => self.sessions.update(&sid, |s| {
                s.pending_approvals.retain(|t| t != &tid);
            }),
            method::TASK_CANCEL | method::TASK_PAUSE => self.sessions.update(&sid, |s| {
                s.active_tasks.remove(&tid);
            }),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::SessionRegistry;

    fn gateway() -> CommandGateway {
        CommandGateway::new(EventBus::new(), SessionRegistry::new())
    }

    #[tokio::test]
    async fn unknown_command_is_rejected() {
        let g = gateway();
        let r = g
            .dispatch(&Command {
                session_id: "s".into(),
                id: "1".into(),
                method: "bogus".into(),
                params: json!({}),
            })
            .await;
        match r {
            ServerMessage::CommandResult { ok, .. } => assert!(!ok),
            _ => panic!(),
        }
    }

    #[tokio::test]
    async fn system_info_returns_real_sample() {
        let g = gateway();
        let r = g
            .dispatch(&Command {
                session_id: "s".into(),
                id: "1".into(),
                method: method::SYSTEM_INFO.into(),
                params: json!({}),
            })
            .await;
        match r {
            ServerMessage::CommandResult { ok, result, .. } => {
                assert!(ok);
                assert!(result.get("memory_total_mb").is_some());
            }
            _ => panic!(),
        }
    }

    #[tokio::test]
    async fn planner_goal_is_accepted() {
        let g = gateway();
        let r = g
            .dispatch(&Command {
                session_id: "s".into(),
                id: "1".into(),
                method: method::PLANNER_GOAL.into(),
                params: json!({ "goal": "Run cargo test" }),
            })
            .await;
        match r {
            ServerMessage::CommandResult { ok, result, .. } => {
                assert!(ok);
                assert_eq!(result["accepted"], true);
            }
            _ => panic!(),
        }
    }

    /// S1 acceptance: the session id must survive ingress — the gateway keeps
    /// it on the `plan.goal` event it publishes for the GoalRunner, so the
    /// runner can key per-session continuity by it.
    #[tokio::test]
    async fn planner_goal_publishes_session_id_on_plan_event() {
        let bus = EventBus::new();
        let mut rx = bus.subscribe();
        let g = CommandGateway::new(bus, SessionRegistry::new());
        let r = g
            .dispatch(&Command {
                session_id: "sess-abc".into(),
                id: "1".into(),
                method: method::PLANNER_GOAL.into(),
                params: json!({ "goal": "Check the git status" }),
            })
            .await;
        match r {
            ServerMessage::CommandResult { ok, .. } => assert!(ok),
            _ => panic!(),
        }
        let ev = tokio::time::timeout(std::time::Duration::from_secs(5), rx.recv())
            .await
            .expect("plan.goal must be published")
            .expect("bus alive");
        assert_eq!(ev.kind, "plan.goal");
        assert_eq!(ev.payload["goal"], "Check the git status");
        assert_eq!(ev.payload["session_id"], "sess-abc");
        assert!(ev.payload.get("confirm").is_none());

        // With confirm param
        let cmd_with_confirm = Command {
            id: "cmd-2".into(),
            method: method::PLANNER_GOAL.into(),
            params: json!({ "goal": "Check the git status", "confirm": "git status" }),
            session_id: "sess-abc".into(),
        };
        let r = g.dispatch(&cmd_with_confirm).await;
        match r {
            ServerMessage::CommandResult { ok, .. } => assert!(ok),
            _ => panic!(),
        }
        let ev = tokio::time::timeout(std::time::Duration::from_secs(5), rx.recv())
            .await
            .expect("plan.goal must be published")
            .expect("bus alive");
        assert_eq!(ev.payload["confirm"], "git status");

        // A standing task's ask keeps its mark on the way to the runner.
        let scheduled = Command {
            id: "cmd-3".into(),
            method: method::PLANNER_GOAL.into(),
            params: json!({ "goal": "tidy my downloads", "scheduled": true }),
            session_id: "sess-abc".into(),
        };
        g.dispatch(&scheduled).await;
        let ev = tokio::time::timeout(std::time::Duration::from_secs(5), rx.recv())
            .await
            .expect("plan.goal must be published")
            .expect("bus alive");
        assert_eq!(ev.payload["scheduled"], true);
    }

    /// K4: with a runner, a cancel or pause is answered with what became of the request,
    /// by id and generation: the running one is acknowledged, a waiting one prevented,
    /// an ended or unknown id (or another generation) touches nothing. The `task.*`
    /// event still goes out for observers. The runner is not started, so the asks stay
    /// where they were admitted.
    #[tokio::test]
    async fn cancel_and_pause_reply_with_the_state_of_the_named_request() {
        let bus = EventBus::new();
        let mut rx = bus.subscribe();
        let runner = crate::goal_runner::GoalRunner::new(bus.clone());
        let handle = runner.handle();
        let g = CommandGateway::new(bus, SessionRegistry::new()).with_goals(handle.clone());
        let send = |method: &str, params: serde_json::Value| {
            let cmd = Command {
                session_id: "s".into(),
                id: "c".into(),
                method: method.into(),
                params,
            };
            let g = &g;
            async move { g.dispatch(&cmd).await }
        };
        let reply = |r: ServerMessage| match r {
            ServerMessage::CommandResult { ok, result, .. } => {
                assert!(ok);
                result
            }
            _ => panic!(),
        };
        // Admit one ask through the gateway: its reply carries the generation.
        let r = reply(send(method::PLANNER_GOAL, json!({ "goal": "first" })).await);
        let (id, generation) = (
            r["request_id"].as_str().unwrap().to_string(),
            r["generation"]
                .as_u64()
                .expect("the reply says the generation"),
        );
        let r = reply(send(method::PLANNER_GOAL, json!({ "goal": "second" })).await);
        let waiting = r["request_id"].as_str().unwrap().to_string();
        assert_eq!(handle.generation(&waiting), r["generation"].as_u64());

        let r = reply(
            send(
                method::TASK_PAUSE,
                json!({ "task_id": id, "generation": generation + 100 }),
            )
            .await,
        );
        assert_eq!(r["pause"], "unknown", "{r}");
        let r = reply(send(method::TASK_PAUSE, json!({ "task_id": waiting })).await);
        assert_eq!(r["pause"], "queued", "{r}");
        let r = reply(send(method::TASK_CANCEL, json!({ "task_id": "goal-nope" })).await);
        assert_eq!(r["cancel"], "unknown", "{r}");
        assert_eq!(r["accepted"], true);
        // Waiting: prevented, and it never starts.
        let r = reply(send(method::TASK_CANCEL, json!({ "task_id": waiting })).await);
        assert_eq!(r["cancel"], "prevented", "{r}");
        assert_eq!(r["request_id"], waiting.as_str());
        let r = reply(send(method::TASK_CANCEL, json!({ "task_id": waiting })).await);
        assert_eq!(r["cancel"], "finished", "{r}");
        assert_eq!(r["outcome"], "cancelled");
        // The observers still hear the control event, with the generation when sent.
        let mut kinds = Vec::new();
        while let Ok(ev) = rx.try_recv() {
            kinds.push(ev.kind);
        }
        assert!(kinds.contains(&"task.cancel".to_string()), "{kinds:?}");
        assert!(kinds.contains(&"task.pause".to_string()));
        assert!(kinds.contains(&"goal.cancelled".to_string()));
    }

    /// K3: with a runner, an ask gets its request id before it is accepted and the reply
    /// says where it stands: the first runs, the next four wait (position 1 to 4), the
    /// sixth is busy and not admitted. The runner is not started, so nothing leaves the
    /// table while the asks arrive.
    #[tokio::test]
    async fn asks_are_admitted_with_an_id_and_the_sixth_is_busy() {
        let bus = EventBus::new();
        let mut rx = bus.subscribe();
        let runner = crate::GoalRunner::new(bus.clone());
        let g = CommandGateway::new(bus, SessionRegistry::new()).with_goals(runner.handle());
        let mut replies = Vec::new();
        for n in 0..6 {
            let r = g
                .dispatch(&Command {
                    session_id: "s".into(),
                    id: format!("c{n}"),
                    method: method::PLANNER_GOAL.into(),
                    params: json!({ "goal": format!("ask {n}") }),
                })
                .await;
            let ServerMessage::CommandResult { ok, result, .. } = r else {
                panic!("a command result")
            };
            replies.push((ok, result));
        }
        let ids: Vec<_> = replies[..5]
            .iter()
            .map(|(ok, r)| {
                assert!(ok);
                assert_eq!(r["accepted"], true);
                r["request_id"]
                    .as_str()
                    .expect("an id before acceptance")
                    .to_string()
            })
            .collect();
        assert_eq!(replies[0].1["admission"], "running");
        assert!(replies[0].1.get("position").is_none());
        for (n, (_, r)) in replies[1..5].iter().enumerate() {
            assert_eq!(r["admission"], "queued");
            assert_eq!(r["position"], n + 1);
        }
        let (ok, busy) = &replies[5];
        assert!(!ok, "a turned-away ask is not ok");
        assert_eq!(busy["admission"], "busy");
        assert!(busy.get("request_id").is_none());
        assert!(busy["error"].as_str().unwrap().starts_with("busy"));

        // An empty ask is refused, not accepted and then ended without a word.
        let empty = g
            .dispatch(&Command {
                session_id: "s".into(),
                id: "empty".into(),
                method: method::PLANNER_GOAL.into(),
                params: json!({ "goal": "   " }),
            })
            .await;
        let ServerMessage::CommandResult { ok, result, .. } = empty else {
            panic!("a command result")
        };
        assert!(!ok);
        assert!(result["error"].as_str().unwrap().contains("empty"));

        // The table holds exactly the five, in order; the sixth never entered.
        let snap = runner.handle().snapshot();
        assert_eq!(snap.current.unwrap().id, ids[0]);
        assert_eq!(
            snap.queue.iter().map(|q| q.id.clone()).collect::<Vec<_>>(),
            ids[1..]
        );
        // `plan.goal` went out for the five (observers), with the id and the admission.
        for (n, id) in ids.iter().enumerate() {
            let ev = rx.recv().await.expect("plan.goal");
            assert_eq!(ev.kind, "plan.goal");
            assert_eq!(ev.payload["request_id"], id.as_str());
            assert_eq!(
                ev.payload["admission"],
                if n == 0 { "running" } else { "queued" }
            );
        }
        assert!(
            rx.try_recv().is_err(),
            "nothing was published for the busy one"
        );
    }

    #[tokio::test]
    async fn pet_look_and_touch_respect_private_mode_and_update_life() {
        let dir = std::env::temp_dir().join(format!("cmd-pet-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut f = crate::pet_life::Family::default();
        crate::pet_life::start(&mut f, 100, 1, Some("cookie"));
        crate::pet_life::save_family(&dir, &f).unwrap();

        let bus = EventBus::new();
        let mut rx = bus.subscribe();
        let g = CommandGateway::new(bus, SessionRegistry::new());
        let before = g.dispatch_pet(false, &dir).await;
        assert_eq!(before["kind"], "cookie");
        let after = g.dispatch_pet(true, &dir).await;
        assert_eq!(
            after["bond"].as_i64().unwrap(),
            before["bond"].as_i64().unwrap() + 1
        );
        let ev = tokio::time::timeout(std::time::Duration::from_secs(2), rx.recv())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(ev.kind, "pet.look");

        // Private mode hides the pet even when a hatched pet exists.
        std::fs::write(dir.join("state.json"), r#"{"private":true}"#).unwrap();
        let hidden = g.dispatch_pet(false, &dir).await;
        assert_eq!(hidden["hidden"], true);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
