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

use crate::protocol::ServerMessage;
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
}

impl CommandGateway {
    pub fn new(bus: EventBus, sessions: Arc<SessionRegistry>) -> Self {
        Self { bus, sessions }
    }

    /// Handle one command and return the result to send back to the phone.
    pub async fn dispatch(&self, cmd: &Command) -> ServerMessage {
        let id = cmd.id.clone();
        let result = match cmd.method.as_str() {
            method::PLANNER_GOAL => {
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
                let _ = self
                    .bus
                    .publish(Event::new("plan.goal", "mobile", payload))
                    .await;
                json!({ "accepted": true })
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
                let _ = self
                    .bus
                    .publish(Event::new(
                        format!("task.{suffix}"),
                        "mobile",
                        json!({ "task_id": task_id }),
                    ))
                    .await;
                self.track_task(&cmd.session_id, &cmd.method, &task_id);
                json!({ "accepted": true })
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
