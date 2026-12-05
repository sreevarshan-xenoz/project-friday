//! Switch: egress-receipt. One plain line saying what left the computer for
//! an answer, built only from what `egress.jsonl` recorded for that ask
//! (bytes, provider, image or not, local or hosted). Never the content or the
//! question, and a field the log doesn't have is left out, not guessed.

use friday_intelligence::egress::EgressEntry;
use std::path::Path;

fn provider_name(p: &str) -> String {
    match p {
        "opencode" | "opencode-zen" => "OpenCode Zen",
        "kilo" => "Kilo",
        "ovh" => "OVHcloud",
        "claude-code" => "Claude Code",
        "codex" => "Codex",
        "antigravity" => "Antigravity",
        "cline" => "Cline",
        other => other,
    }
    .to_string()
}

fn size(bytes: usize) -> String {
    if bytes >= 1024 {
        format!("{} KB", (bytes + 512) / 1024)
    } else {
        format!("{bytes} B")
    }
}

/// "Sent 2 KB of text to Kilo, no image" and its variants.
pub fn receipt_line(e: &EgressEntry) -> String {
    if e.local == Some(true) {
        return "Nothing left this computer: answered locally".to_string();
    }
    let to = if e.provider.is_empty() {
        String::new()
    } else {
        format!(" to {}", provider_name(&e.provider))
    };
    let text = if e.text_chars > 0 {
        format!("{} of text", size(e.text_chars))
    } else {
        "text".to_string()
    };
    if e.image_bytes > 0 {
        format!(
            "Sent {text}{to} and a screenshot, {}, with your consent",
            size(e.image_bytes)
        )
    } else if e.kinds.is_empty() {
        format!("Sent {text}{to}")
    } else {
        format!("Sent {text}{to}, no image")
    }
}

/// The receipt for the last answered call of this goal in the egress log.
pub fn for_goal(log: &Path, goal_id: &str) -> Option<String> {
    std::fs::read_to_string(log)
        .ok()?
        .lines()
        .rev()
        .filter_map(|l| serde_json::from_str::<EgressEntry>(l).ok())
        .find(|e| e.goal_id.as_deref() == Some(goal_id) && e.outcome == "ok")
        .map(|e| receipt_line(&e))
}

/// "OpenCode Zen was tried first and failed; Kilo answered": said only when
/// the model that answered is not the one routing picked first, so a quiet
/// switch to another provider is never hidden. Names only, no error text.
pub fn fallback_note(d: &friday_intelligence::providers::RoutingDecision) -> Option<String> {
    let (first, served) = (d.chosen.as_ref()?, d.served.as_ref()?);
    if first == served {
        return None;
    }
    Some(if first.0 == served.0 {
        format!(
            "{} tried {} first and failed; {} answered",
            provider_name(&first.0),
            first.1,
            served.1
        )
    } else {
        format!(
            "{} was tried first and failed; {} answered",
            provider_name(&first.0),
            provider_name(&served.0)
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(provider: &str, chars: usize, image: usize) -> EgressEntry {
        EgressEntry {
            provider: provider.into(),
            text_chars: chars,
            image_bytes: image,
            kinds: vec!["text".into()],
            outcome: "ok".into(),
            ..Default::default()
        }
    }

    #[test]
    fn text_only() {
        assert_eq!(
            receipt_line(&entry("kilo", 2048, 0)),
            "Sent 2 KB of text to Kilo, no image"
        );
    }

    #[test]
    fn text_and_image() {
        assert_eq!(
            receipt_line(&entry("opencode-zen", 900, 143_360)),
            "Sent 900 B of text to OpenCode Zen and a screenshot, 140 KB, with your consent"
        );
    }

    #[test]
    fn local_model() {
        let mut e = entry("ollama", 5000, 0);
        e.local = Some(true);
        assert_eq!(
            receipt_line(&e),
            "Nothing left this computer: answered locally"
        );
    }

    #[test]
    fn unknown_fields_degrade() {
        let e = EgressEntry {
            provider: "kilo".into(),
            ..Default::default()
        };
        assert_eq!(receipt_line(&e), "Sent text to Kilo");
    }

    #[test]
    fn finds_last_ok_entry_of_the_goal() {
        let d = std::env::temp_dir().join(format!("friday-receipt-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let f = d.join("egress.jsonl");
        let mut a = entry("kilo", 100, 0);
        a.goal_id = Some("g1".into());
        let mut b = entry("kilo", 4096, 0);
        b.goal_id = Some("g1".into());
        let mut c = entry("kilo", 9999, 0);
        c.goal_id = Some("g2".into());
        let lines: Vec<String> = [a, b, c]
            .iter()
            .map(|e| serde_json::to_string(e).unwrap())
            .collect();
        std::fs::write(&f, lines.join("\n")).unwrap();
        assert_eq!(
            for_goal(&f, "g1").unwrap(),
            "Sent 4 KB of text to Kilo, no image"
        );
        assert!(for_goal(&f, "g3").is_none());
        let _ = std::fs::remove_dir_all(&d);
    }
    fn decision(
        first: (&str, &str),
        served: Option<(&str, &str)>,
    ) -> friday_intelligence::providers::RoutingDecision {
        friday_intelligence::providers::RoutingDecision {
            version: 1,
            timestamp: String::new(),
            requested_tier: None,
            routing_mode: "free".into(),
            candidates: vec![],
            chosen: Some((first.0.into(), first.1.into())),
            served: served.map(|(p, m)| (p.into(), m.into())),
            failures: vec![],
        }
    }

    #[test]
    fn a_fallback_is_named_and_the_first_choice_is_not() {
        assert_eq!(
            fallback_note(&decision(("opencode", "a"), Some(("kilo", "b")))).as_deref(),
            Some("OpenCode Zen was tried first and failed; Kilo answered")
        );
        assert_eq!(
            fallback_note(&decision(("kilo", "a"), Some(("kilo", "b")))).as_deref(),
            Some("Kilo tried a first and failed; b answered")
        );
        assert_eq!(
            fallback_note(&decision(("kilo", "a"), Some(("kilo", "a")))),
            None
        );
        assert_eq!(fallback_note(&decision(("kilo", "a"), None)), None);
    }
}
