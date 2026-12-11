//! First-send preview, the person's side (switch `first-send-preview`, off
//! until turned on; the check itself is `friday_intelligence::first_send`).
//!
//! The first request FRIDAY would send to a provider host it has not sent to
//! before is held, and the ask ends with a card that shows the exact request
//! (method, URL, headers with keys masked to their last four, the body, the
//! attachments by kind and size). The card is the ask path's own approval
//! card: Run sends it (the ask is made again with the yes, and the host is
//! remembered), Cancel sends nothing. At a terminal `friday ask` shows the
//! same text and asks y/N. A goal an agent, a mission or a script runs has no
//! one to show it to: that provider is skipped.
//!
//! The text is built in memory for the card and is never written to a log,
//! the egress file or the remembered-hosts file (host and first-seen time
//! only); it stays in `state.json` only while the card waits.

use std::path::Path;
use std::sync::{Arc, Mutex};

use friday_intelligence::first_send::{self, Decision, Gate, RequestPreview};

use crate::goal_runner::ConfirmationGate;

/// The card's tool name.
pub const TOOL: &str = "first-send";

/// Most characters of the request a card shows; the rest is counted.
pub const MAX_CARD_CHARS: usize = 8000;

pub const USAGE: &str = "Usage: friday privacy providers [list] | forget <host>";

const NEED_PERSON: &str =
    "Only you can do this, typed at a terminal: an agent, a mission or a pipe cannot.";

/// What a card's yes is a yes to: this provider at this host.
pub fn action_for(req: &RequestPreview) -> String {
    format!("first request to {} ({})", req.host, req.provider)
}

fn mask_leaves(v: &mut serde_json::Value) -> usize {
    match v {
        serde_json::Value::String(s) => {
            let (masked, n) = friday_goal_execution::mask_secrets(s);
            if n > 0 {
                *s = masked;
            }
            n
        }
        serde_json::Value::Array(a) => a.iter_mut().map(mask_leaves).sum(),
        serde_json::Value::Object(o) => o.values_mut().map(mask_leaves).sum(),
        _ => 0,
    }
}

/// The text a card (or a terminal) shows: the request as the provider builds
/// it, keys already masked to their last four, anything else that looks like a
/// secret in the body masked once more, and cut at [`MAX_CARD_CHARS`].
pub fn card_text(req: &RequestPreview) -> String {
    let mut shown = req.clone();
    let hidden = mask_leaves(&mut shown.body);
    let mut text = shown.render();
    if hidden > 0 {
        text.push_str(&format!(
            "\n({hidden} secret(s) in the body are hidden here.)"
        ));
    }
    if text.chars().count() > MAX_CARD_CHARS {
        let more = text.chars().count() - MAX_CARD_CHARS;
        text = text.chars().take(MAX_CARD_CHARS).collect();
        text.push_str(&format!(
            "\n... {more} more characters are not shown here; they are sent too."
        ));
    }
    text
}

/// The gate for a goal the person gave: holds a first request as a card.
pub(crate) struct CardGate {
    pub(crate) gate: Arc<Mutex<ConfirmationGate>>,
}

impl Gate for CardGate {
    fn decide(&self, req: &RequestPreview) -> Decision {
        self.gate.lock().unwrap().first_send_decide(req)
    }
}

/// `friday privacy providers [list]` and `friday privacy providers forget
/// <host>` (`args` is what follows `privacy`). Forgetting needs `person`.
pub fn cli(state: &Path, args: &[String], person: bool) -> Result<String, String> {
    let a: Vec<&str> = args.iter().map(String::as_str).collect();
    match a.as_slice() {
        ["providers"] | ["providers", "list"] => Ok(list(state)),
        ["providers", "forget", host] => {
            if !person {
                return Err(NEED_PERSON.to_string());
            }
            match first_send::forget_in(state, host) {
                0 => Ok(format!("Nothing is remembered for {host}.")),
                n => Ok(format!(
                    "Forgot {host} ({n} {}). The next first request to it is shown to you again.",
                    if n == 1 { "entry" } else { "entries" }
                )),
            }
        }
        _ => Err(USAGE.to_string()),
    }
}

fn list(state: &Path) -> String {
    let on = if first_send::enabled() {
        "on"
    } else {
        "off (friday feature first-send-preview on)"
    };
    let seen = first_send::list_in(state);
    let mut out = format!("first-send-preview: {on}\n");
    if seen.is_empty() {
        out.push_str("No provider host has been allowed yet.");
        return out;
    }
    out.push_str("Provider hosts you have allowed a first request to:\n");
    for s in &seen {
        let day = s.first_seen.get(..10).unwrap_or(&s.first_seen);
        out.push_str(&format!("{}  {}  since {day}\n", s.host, s.provider));
    }
    out.trim_end().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn req(key: &str) -> RequestPreview {
        RequestPreview::new(
            "opencode",
            "api.example.com",
            "POST",
            "https://api.example.com/v1/chat/completions",
            &[("authorization".to_string(), format!("Bearer {key}"))],
            &serde_json::json!({"messages": [{"role": "user", "content": "hi"}]}),
        )
    }

    #[test]
    fn the_card_masks_the_key_and_shows_the_request() {
        let key = "sk-test-0123456789abcdefWXYZ";
        let t = card_text(&req(key));
        assert!(!t.contains(key) && !t.contains("0123456789"));
        assert!(t.contains("Bearer ****WXYZ"));
        assert!(t.contains("POST https://api.example.com/v1/chat/completions"));
        assert!(t.contains("\"content\": \"hi\""));
    }

    #[test]
    fn a_long_request_says_how_much_is_not_shown() {
        let r = RequestPreview::new(
            "p",
            "h.example.com",
            "POST",
            "https://h.example.com/x",
            &[],
            &serde_json::json!({"c": "x".repeat(MAX_CARD_CHARS)}),
        );
        let t = card_text(&r);
        assert!(t.contains("more characters are not shown here; they are sent too."));
    }

    #[test]
    fn the_gate_holds_as_a_card_and_sends_only_with_the_yes() {
        use friday_intelligence::first_send::Decision;
        let r = req("sk-test-0123456789abcdefWXYZ");
        let gate = Arc::new(Mutex::new(ConfirmationGate::default()));
        // Even at `act`, the level that does what can be taken back: this always asks.
        gate.lock().unwrap().level = Some(crate::autonomy::Level::Act);
        let held = CardGate { gate: gate.clone() }.decide(&r);
        assert!(matches!(held, Decision::Hold(ref m) if m.contains("api.example.com")));
        let pending = gate.lock().unwrap().first_send_pending.clone().unwrap();
        assert_eq!(pending.tool, TOOL);
        assert_eq!(pending.action, action_for(&r));
        assert!(pending.quoted, "a card that always asks");
        let preview = pending.preview.unwrap();
        assert!(preview.contains("Bearer ****WXYZ") && !preview.contains("0123456789"));
        // A second host while one card waits: held too, the card stays the first.
        let other = RequestPreview::new(
            "kilo",
            "other.example.com",
            "POST",
            "https://other.example.com/x",
            &[],
            &serde_json::json!({}),
        );
        assert!(matches!(
            CardGate { gate: gate.clone() }.decide(&other),
            Decision::Hold(_)
        ));
        assert_eq!(
            gate.lock()
                .unwrap()
                .first_send_pending
                .as_ref()
                .unwrap()
                .action,
            action_for(&r)
        );
        // The yes that came with the goal sends that request, and only that one.
        gate.lock().unwrap().first_send_confirm = Some(action_for(&r));
        assert_eq!(CardGate { gate: gate.clone() }.decide(&r), Decision::Send);
        assert!(matches!(
            CardGate { gate }.decide(&other),
            Decision::Hold(_)
        ));
    }

    #[test]
    fn the_commands() {
        let d = std::env::temp_dir().join(format!("friday-fsp-cli-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let args = |s: &str| s.split(' ').map(String::from).collect::<Vec<_>>();
        assert!(cli(&d, &args("providers"), false)
            .unwrap()
            .contains("No provider host has been allowed yet."));
        first_send::remember_in(&d, "opencode", "api.example.com");
        let out = cli(&d, &args("providers list"), false).unwrap();
        assert!(out.contains("api.example.com  opencode  since 20"));
        assert_eq!(
            cli(&d, &args("providers forget api.example.com"), false),
            Err(NEED_PERSON.to_string())
        );
        assert!(first_send::known_in(&d, "opencode", "api.example.com"));
        assert!(cli(&d, &args("providers forget api.example.com"), true)
            .unwrap()
            .starts_with("Forgot api.example.com (1 entry)"));
        assert!(cli(&d, &args("providers forget api.example.com"), true)
            .unwrap()
            .starts_with("Nothing is remembered"));
        assert_eq!(cli(&d, &args("nope"), true), Err(USAGE.to_string()));
        let _ = std::fs::remove_dir_all(&d);
    }
}
