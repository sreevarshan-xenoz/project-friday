//! Event-bus → mobile bridge (M6.2a).
//!
//! The mobile service **subscribes** to the FRIDAY [`EventBus`] and republishes
//! relevant events to connected phones. It never polls: it is a passive bus
//! subscriber, exactly like every other FRIDAY plugin. The phone thus sees the
//! *same* event stream the rest of the system produces — planner lifecycle, task
//! execution, recovery, telemetry, notifications — with no synthetic dashboard.

use friday_core::event::{Event, EventBus};
use tokio::sync::broadcast;

use crate::protocol::ServerMessage;

/// Translates a bus [`Event`] into a [`ServerMessage`] for the phone.
///
/// The default behaviour is a faithful, topic-tagged forward: the event `kind`
/// becomes the phone-side topic, and the payload is passed through unchanged. The
/// launcher renders by topic; it never inspects FRIDAY internals.
pub fn translate(ev: &Event) -> ServerMessage {
    // A few well-known kinds get friendlier topic names so the launcher's five
    // tabs (Tasks / Terminal / Files / Settings / Home) can filter cheaply.
    let topic = if ev.kind.starts_with("notification") {
        "notifications".to_string()
    } else if ev.kind.starts_with("plan.")
        || ev.kind.starts_with("task.")
        || ev.kind.starts_with("goal.")
        || ev.kind.starts_with("intent.")
    {
        "tasks".to_string()
    } else {
        ev.kind.clone()
    };
    let mut payload = ev.payload.clone();
    // Surface the original event kind/source so a thin client can derive status
    // (e.g. task.started vs task.completed) without knowing FRIDAY internals.
    if let Some(obj) = payload.as_object_mut() {
        obj.insert(
            "_kind".to_string(),
            serde_json::Value::String(ev.kind.clone()),
        );
        obj.insert(
            "_source".to_string(),
            serde_json::Value::String(ev.source.clone()),
        );
    }
    ServerMessage::Event { topic, payload }
}

/// How many asks' senders the bridge remembers (the runner holds 1 + 64 at most).
const ORIGINS: usize = 128;

/// Who sent each ask the bridge has seen go by (K11): request id to the transport session
/// that sent it, from the `reply_to` its `plan.goal` carries. In memory, newest last.
#[derive(Default)]
pub struct Origins(std::collections::VecDeque<(String, String)>);

impl Origins {
    fn note(&mut self, id: &str, to: &str) {
        if self.0.len() == ORIGINS {
            self.0.pop_front();
        }
        self.0.push_back((id.to_string(), to.to_string()));
    }

    fn get(&self, id: &str) -> Option<&str> {
        self.0
            .iter()
            .find(|(i, _)| i == id)
            .map(|(_, t)| t.as_str())
    }

    fn forget(&mut self, id: &str) {
        self.0.retain(|(i, _)| i != id);
    }
}

/// What a terminal goal event says besides how it ended: the answer, the error, why it
/// failed and what was last seen (`failed_reason`, `last_observed_state`), the action it asks
/// a yes for, what went into it, and the evidence label (it quotes up to 120 characters of the
/// reason or of the failed tool's text). Only the asker is sent these.
const ANSWER_FIELDS: [&str; 10] = [
    "result",
    "error",
    "reason",
    "failed_reason",
    "last_observed_state",
    "evidence",
    "needs_confirmation",
    "used",
    "sent",
    "memories",
];

/// The messages one bus event becomes (K11). The answer to an ask goes to the session that
/// sent it and to no other: its progress (the answer so far) only to that session; its end
/// whole to that session (`_to`) and, as status without the answer, to all the rest
/// (`_except`). An ask nobody on this socket sent (voice, a standing task) and every other
/// event go to all, as before.
pub fn route(origins: &mut Origins, ev: &Event) -> Vec<ServerMessage> {
    // `goal.observed` (what a launch was later seen to do) only updates `state.json`: no phone or
    // socket client is told it, so an old client never sees it and no other session sees its text.
    if ev.kind == "goal.observed" {
        return Vec::new();
    }
    let mut msg = translate(ev);
    let id = ev.payload.get("id").and_then(|v| v.as_str());
    if ev.kind == "plan.goal" {
        let from = ev.payload.get("request_id").and_then(|v| v.as_str());
        let to = ev.payload.get("reply_to").and_then(|v| v.as_str());
        if let (Some(id), Some(to)) = (from, to) {
            origins.note(id, to);
        }
        // Who sent it is for the bridge; the others are not told.
        if let ServerMessage::Event { payload, .. } = &mut msg {
            if let Some(o) = payload.as_object_mut() {
                o.remove("reply_to");
                // Nor a key or password in the question: it goes to every paired client.
                if let Some(goal) = o.get("goal").and_then(|g| g.as_str()) {
                    let masked = friday_goal_execution::mask_secrets(goal).0;
                    o.insert("goal".into(), masked.into());
                }
            }
        }
        return vec![msg];
    }
    let terminal = matches!(
        ev.kind.as_str(),
        "goal.completed" | "goal.failed" | "goal.cancelled" | "goal.paused" | "goal.recoverable"
    );
    if !terminal && ev.kind != "goal.progress" {
        return vec![msg];
    }
    let Some(to) = id.and_then(|id| origins.get(id)).map(str::to_string) else {
        return vec![msg];
    };
    let ServerMessage::Event { topic, payload } = msg else {
        return vec![msg];
    };
    let late = payload.get("late").and_then(|v| v.as_bool()) == Some(true);
    if terminal && !late {
        if let Some(id) = id {
            origins.forget(id);
        }
    }
    let with = |key: &str, session: &str, mut payload: serde_json::Value| {
        payload[key] = serde_json::Value::String(session.to_string());
        ServerMessage::Event {
            topic: topic.clone(),
            payload,
        }
    };
    if !terminal {
        return vec![with("_to", &to, payload)];
    }
    let mut status = payload.clone();
    if let Some(o) = status.as_object_mut() {
        for field in ANSWER_FIELDS {
            o.remove(field);
        }
    }
    vec![with("_to", &to, payload), with("_except", &to, status)]
}

/// Bridges the bus to the mobile outbound channel.
pub struct BusBridge {
    bus: EventBus,
    outbound: broadcast::Sender<ServerMessage>,
}

impl BusBridge {
    pub fn new(bus: EventBus, outbound: broadcast::Sender<ServerMessage>) -> Self {
        Self { bus, outbound }
    }

    /// Spawn the forwarding task. Runs until the bus and every sender are dropped.
    pub fn start(self) {
        tokio::spawn(async move {
            let mut rx = self.bus.subscribe();
            tracing::info!("mobile bus-bridge subscribed");
            let mut origins = Origins::default();
            while let Some(ev) = crate::next_event(&mut rx).await {
                for msg in route(&mut origins, &ev) {
                    // `broadcast::send` errors when zero clients are connected — a
                    // normal state between connections, NOT a bridge failure. The
                    // bridge must outlive every client: ignore the error and keep
                    // forwarding (a connected client's subscription picks up from
                    // here). Previously this `break` killed the bridge on the first
                    // send with no receivers (e.g. the probe's 2s telemetry tick
                    // before anyone connects), silently freezing the event stream.
                    let _ = self.outbound.send(msg);
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use friday_core::event::Event;

    #[test]
    fn translate_tags_known_kinds() {
        let planner = Event::new("plan.created", "planner", serde_json::json!({"x":1}));
        match translate(&planner) {
            ServerMessage::Event { topic, .. } => assert_eq!(topic, "tasks"),
            _ => panic!(),
        }
        let note = Event::new("notification.build", "recovery", serde_json::json!({}));
        match translate(&note) {
            ServerMessage::Event { topic, .. } => assert_eq!(topic, "notifications"),
            _ => panic!(),
        }
        let sys = Event::new("telemetry.system", "probe", serde_json::json!({}));
        match translate(&sys) {
            ServerMessage::Event { topic, .. } => assert_eq!(topic, "telemetry.system"),
            _ => panic!(),
        }
    }

    fn ev(kind: &str, payload: serde_json::Value) -> Event {
        Event::new(kind, "planner", payload)
    }

    fn payload_of(m: &ServerMessage) -> &serde_json::Value {
        match m {
            ServerMessage::Event { payload, .. } => payload,
            other => panic!("{other:?}"),
        }
    }

    fn asked_by(origins: &mut Origins, id: &str, session: &str) {
        let sent = route(
            origins,
            &ev(
                "plan.goal",
                serde_json::json!({ "goal": "g", "request_id": id, "reply_to": session }),
            ),
        );
        // Everyone is told an ask came in; who sent it stays with the bridge.
        assert_eq!(sent.len(), 1);
        assert!(payload_of(&sent[0]).get("reply_to").is_none());
    }

    #[test]
    fn a_question_reaches_the_clients_without_its_password() {
        let sent = route(
            &mut Origins::default(),
            &ev(
                "plan.goal",
                serde_json::json!({ "goal": "why does it fail, my password is zzHunter2pass",
                    "request_id": "r1", "reply_to": "sess-a" }),
            ),
        );
        let goal = payload_of(&sent[0])["goal"].to_string();
        assert!(!goal.contains("zzHunter2pass"), "{goal}");
        assert!(goal.contains("why does it fail"), "{goal}");
    }

    /// K11: an ask's answer goes whole to the session that sent it and, without the
    /// answer text, to the others; the sender is not sent the status copy as well.
    #[test]
    fn the_answer_goes_to_its_sender_and_the_others_get_status_only() {
        let mut origins = Origins::default();
        asked_by(&mut origins, "r1", "sess-a");
        let sent = route(
            &mut origins,
            &ev(
                "goal.completed",
                serde_json::json!({ "id": "r1", "goal": "g", "result": { "text": "the private answer" },
                    "needs_confirmation": { "tool": "t" }, "effect": "verified" }),
            ),
        );
        assert_eq!(sent.len(), 2);
        let (full, status) = (payload_of(&sent[0]), payload_of(&sent[1]));
        assert_eq!(full["_to"], "sess-a");
        assert_eq!(full["result"]["text"], "the private answer");
        assert_eq!(status["_except"], "sess-a");
        assert!(status.get("result").is_none(), "{status}");
        assert!(status.get("needs_confirmation").is_none());
        assert!(!status.to_string().contains("private answer"));
        // What it did stays visible to all.
        assert_eq!(status["effect"], "verified");
        assert_eq!(status["_kind"], "goal.completed");
    }

    /// K11: the answer so far is the sender's too; nothing is broadcast for it.
    #[test]
    fn progress_goes_to_the_asker_alone() {
        let mut origins = Origins::default();
        asked_by(&mut origins, "r1", "sess-a");
        let sent = route(
            &mut origins,
            &ev(
                "goal.progress",
                serde_json::json!({ "id": "r1", "partial": "so far" }),
            ),
        );
        assert_eq!(sent.len(), 1);
        assert_eq!(payload_of(&sent[0])["_to"], "sess-a");
    }

    /// An ask nobody on this socket sent (voice, a standing task), another session's
    /// ask and every other event are for all, as they were.
    #[test]
    fn what_has_no_sender_is_for_all() {
        let mut origins = Origins::default();
        let sent = route(
            &mut origins,
            &ev(
                "goal.completed",
                serde_json::json!({ "id": "voice-1", "result": "x" }),
            ),
        );
        assert_eq!(sent.len(), 1);
        assert!(payload_of(&sent[0]).get("_to").is_none());
        let sent = route(
            &mut origins,
            &ev("goal.started", serde_json::json!({ "id": "r1" })),
        );
        assert_eq!(sent.len(), 1);
        assert!(payload_of(&sent[0]).get("_to").is_none());
    }

    /// Two asks with the same words, from two sessions, are told apart by request id.
    #[test]
    fn equal_asks_from_two_sessions_each_answer_their_own() {
        let mut origins = Origins::default();
        asked_by(&mut origins, "r1", "sess-a");
        asked_by(&mut origins, "r2", "sess-b");
        let done = |id: &str, text: &str| {
            ev(
                "goal.completed",
                serde_json::json!({ "id": id, "goal": "same words", "result": text }),
            )
        };
        let b = route(&mut origins, &done("r2", "B's answer"));
        let a = route(&mut origins, &done("r1", "A's answer"));
        assert_eq!(payload_of(&b[0])["_to"], "sess-b");
        assert_eq!(payload_of(&a[0])["_to"], "sess-a");
        assert_eq!(payload_of(&a[0])["result"], "A's answer");
    }

    /// I7: what a launch was later seen to do (`goal.observed`) reaches `state.json` only. No
    /// session is sent it, neither the asker's nor another's, before or after the ask ended, so
    /// no client gets a second message and nobody else sees its text (K11).
    #[test]
    fn what_a_launch_was_seen_to_do_is_sent_to_no_session() {
        let mut origins = Origins::default();
        asked_by(&mut origins, "r1", "sess-a");
        asked_by(&mut origins, "r2", "sess-b");
        let observed = |id: &str| {
            ev(
                "goal.observed",
                serde_json::json!({ "id": id, "effect": "verified", "result": "Foot opened." }),
            )
        };
        // While the ask is running, and after its end forgot the sender.
        assert!(route(&mut origins, &observed("r1")).is_empty());
        let done = ev(
            "goal.completed",
            serde_json::json!({ "id": "r1", "goal": "open foot", "result": "Requested." }),
        );
        let sent = route(&mut origins, &done);
        assert_eq!(sent.len(), 2, "the end itself is told as ever");
        assert!(route(&mut origins, &observed("r1")).is_empty());
        assert!(route(&mut origins, &observed("r2")).is_empty());
        assert!(route(&mut origins, &observed("unknown")).is_empty());
    }

    /// The bridge keeps a bounded number of senders, and drops one when its ask ends.
    #[test]
    fn senders_are_kept_for_a_bounded_time() {
        let mut origins = Origins::default();
        for n in 0..ORIGINS + 3 {
            origins.note(&format!("r{n}"), "s");
        }
        assert_eq!(origins.0.len(), ORIGINS);
        assert!(origins.get("r0").is_none());
        asked_by(&mut origins, "x", "s");
        let _ = route(
            &mut origins,
            &ev(
                "goal.failed",
                serde_json::json!({ "id": "x", "error": "e" }),
            ),
        );
        assert!(origins.get("x").is_none());
    }

    /// A failed ask: why it failed, what was last seen and the evidence label (which quotes
    /// the reason) go whole to the sender and are stripped for everyone else.
    #[test]
    fn a_failed_asks_reasons_are_the_senders_alone() {
        let mut origins = Origins::default();
        asked_by(&mut origins, "r1", "sess-a");
        let sent = route(
            &mut origins,
            &ev(
                "goal.failed",
                serde_json::json!({ "id": "r1", "goal": "g", "error": "it broke",
                    "failed_reason": "could not open the private file",
                    "last_observed_state": { "window": "private notes" },
                    "evidence": "failed: could not open the private file", "phases": 2 }),
            ),
        );
        assert_eq!(sent.len(), 2);
        let (full, status) = (payload_of(&sent[0]), payload_of(&sent[1]));
        assert_eq!(full["failed_reason"], "could not open the private file");
        assert_eq!(full["evidence"], "failed: could not open the private file");
        assert!(full.get("last_observed_state").is_some());
        for field in ["failed_reason", "last_observed_state", "evidence", "error"] {
            assert!(
                status.get(field).is_none(),
                "{field} reached the others: {status}"
            );
        }
        assert!(!status.to_string().contains("private"), "{status}");
        assert_eq!(status["phases"], 2);
    }

    /// The late word of a cancelled ask (the desktop is free again) after its sender was
    /// forgotten is status only: it carries no answer text and goes to all.
    #[test]
    fn a_late_cancel_after_the_sender_was_forgotten_is_status_only() {
        let mut origins = Origins::default();
        asked_by(&mut origins, "r1", "sess-a");
        let _ = route(
            &mut origins,
            &ev(
                "goal.cancelled",
                serde_json::json!({ "id": "r1", "goal": "g", "reason": "cancelled_by_human" }),
            ),
        );
        assert!(origins.get("r1").is_none());
        let sent = route(
            &mut origins,
            &ev(
                "goal.cancelled",
                serde_json::json!({ "id": "r1", "late": true, "cancel": "dispatched", "released_ms": 9 }),
            ),
        );
        assert_eq!(sent.len(), 1);
        let late = payload_of(&sent[0]);
        assert!(late.get("_to").is_none() && late.get("_except").is_none());
        for field in ANSWER_FIELDS {
            assert!(late.get(field).is_none(), "{field}");
        }
        assert_eq!(late["released_ms"], 9);
    }
}
