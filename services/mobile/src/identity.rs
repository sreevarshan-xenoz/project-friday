//! Continuity across upgrades (switch: continuity-note): FRIDAY keeps
//! `identity.json` in the state directory with the model and voice it last
//! used, and the brief says once when either differs. Only values it really
//! recorded are compared; a missing one is never guessed.

use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Serialize, Deserialize, Default, Clone, PartialEq, Debug)]
pub struct Identity {
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub voice: Option<String>,
    #[serde(default)]
    pub temperament: Option<String>,
}

/// The model of the last answer sent (egress.jsonl), the voice chosen in the
/// voice folder's settings.json, and the temperament chosen.
pub fn current(state_dir: &Path, voice_dir: &Path) -> Identity {
    let model = std::fs::read_to_string(state_dir.join("egress.jsonl"))
        .unwrap_or_default()
        .lines()
        .rev()
        .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
        .find(|v| {
            v["outcome"] == "ok"
                && v["flow"].is_null()
                && v["model"].as_str().is_some_and(|m| !m.is_empty())
        })
        .and_then(|v| v["model"].as_str().map(String::from));
    let voice = std::fs::read_to_string(voice_dir.join("settings.json"))
        .ok()
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        .and_then(|s| {
            let kind = s["kind"].as_str()?;
            Some(match s["speaker"].as_u64() {
                Some(n) => format!("{kind} voice {n}"),
                None => kind.to_string(),
            })
        });
    Identity {
        model,
        voice,
        temperament: crate::character::chosen(state_dir),
    }
}

/// What changed from `old` to `now`, in a sentence; None when nothing did or
/// nothing was recorded before.
pub fn changes(old: &Identity, now: &Identity) -> Option<String> {
    let mut parts = Vec::new();
    if let (Some(a), Some(b)) = (&old.model, &now.model) {
        if a != b {
            parts.push(format!("I now answer with {b} (before: {a})"));
        }
    }
    if let (Some(a), Some(b)) = (&old.voice, &now.voice) {
        if a != b {
            parts.push(format!("I now speak with {b} (before: {a})"));
        }
    }
    (!parts.is_empty()).then(|| {
        format!(
            "I changed since last time: {}; your memory is intact.",
            parts.join("; ")
        )
    })
}

/// The note for the brief, said once: the stored identity is updated (values
/// not known now keep their old record).
pub fn note(state_dir: &Path, voice_dir: &Path) -> Option<String> {
    if !crate::features::on("continuity-note") {
        return None;
    }
    let file = state_dir.join("identity.json");
    let old: Option<Identity> = std::fs::read_to_string(&file)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok());
    let now = current(state_dir, voice_dir);
    let merged = match &old {
        Some(o) => Identity {
            model: now.model.clone().or_else(|| o.model.clone()),
            voice: now.voice.clone().or_else(|| o.voice.clone()),
            temperament: now.temperament.clone(),
        },
        None => now.clone(),
    };
    if old.as_ref() != Some(&merged) {
        if let Ok(t) = serde_json::to_string(&merged) {
            let _ = std::fs::write(&file, t);
        }
    }
    changes(&old?, &merged)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dirs() -> (std::path::PathBuf, std::path::PathBuf) {
        let d = std::env::temp_dir().join(format!("friday-ident-{}", uuid::Uuid::new_v4()));
        let v = d.join("voice");
        std::fs::create_dir_all(&v).unwrap();
        (d, v)
    }

    fn egress(d: &Path, model: &str) {
        let line = format!("{{\"provider\":\"p\",\"model\":\"{model}\",\"outcome\":\"ok\"}}\n");
        std::fs::write(d.join("egress.jsonl"), line).unwrap();
    }

    #[test]
    fn a_mail_or_download_line_is_not_the_model_of_the_last_answer() {
        let (d, v) = dirs();
        let lines = "{\"provider\":\"p\",\"model\":\"model-a\",\"outcome\":\"ok\"}\n\
            {\"provider\":\"imap\",\"model\":\"mail-model-fake\",\"outcome\":\"ok\",\"flow\":\"mail\"}\n";
        std::fs::write(d.join("egress.jsonl"), lines).unwrap();
        assert_eq!(current(&d, &v).model.as_deref(), Some("model-a"));
    }

    #[test]
    fn the_first_look_records_and_says_nothing() {
        let (d, v) = dirs();
        egress(&d, "model-a");
        assert_eq!(note(&d, &v), None);
        assert!(d.join("identity.json").is_file());
    }

    #[test]
    fn a_new_model_is_said_once() {
        let (d, v) = dirs();
        egress(&d, "model-a");
        note(&d, &v);
        assert_eq!(note(&d, &v), None);
        egress(&d, "model-b");
        let said = note(&d, &v).unwrap();
        assert!(said.contains("model-b") && said.contains("before: model-a"));
        assert!(said.contains("your memory is intact"));
        assert_eq!(note(&d, &v), None);
    }

    #[test]
    fn a_new_voice_is_said_and_nothing_is_invented() {
        let (d, v) = dirs();
        egress(&d, "model-a");
        std::fs::write(v.join("settings.json"), r#"{"kind":"kitten","speaker":1}"#).unwrap();
        note(&d, &v);
        std::fs::write(v.join("settings.json"), r#"{"kind":"kitten","speaker":2}"#).unwrap();
        assert!(note(&d, &v).unwrap().contains("voice 2"));
        // No answer on record now: no claim about the model.
        std::fs::remove_file(d.join("egress.jsonl")).unwrap();
        assert_eq!(note(&d, &v), None);
    }

    #[test]
    fn nothing_recorded_before_means_nothing_said() {
        let old = Identity::default();
        let now = Identity {
            model: Some("m".into()),
            ..Default::default()
        };
        assert_eq!(changes(&old, &now), None);
    }
}
