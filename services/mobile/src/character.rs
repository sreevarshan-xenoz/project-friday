//! A steady character (`friday character`): one of three fixed temperaments
//! changes how an answer is worded, never what is true, what FRIDAY may do or
//! what it asks about. The choice is a one-word file `character` in the state
//! directory; none (no file) leaves the answer prompt as it was.

use std::path::Path;

pub const NAMES: [&str; 3] = ["dry", "warm", "terse"];

/// The one style sentence for a temperament, `None` for anything else.
pub fn sentence(name: &str) -> Option<&'static str> {
    match name {
        "dry" => {
            Some("Word the answer shortly and a little wryly, never at the cost of being clear.")
        }
        "warm" => Some("Word the answer kindly and in plain, friendly language."),
        "terse" => Some("Word the answer in the fewest words that still answer it."),
        _ => None,
    }
}

/// The temperament chosen, if any (and the switch is on).
pub fn chosen(state_dir: &Path) -> Option<String> {
    if !crate::features::on("character") {
        return None;
    }
    let name = std::fs::read_to_string(state_dir.join("character")).ok()?;
    let name = name.trim();
    sentence(name).map(|_| name.to_string())
}

/// The sentence to add to an answer prompt, if a temperament is chosen.
pub fn line(state_dir: &Path) -> Option<&'static str> {
    sentence(&chosen(state_dir)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_sentence_touches_permission_safety_or_hard_stops() {
        for n in NAMES {
            let s = sentence(n).unwrap().to_lowercase();
            for w in [
                "permission",
                "allow",
                "safe",
                "secur",
                "delet",
                "overwrit",
                "send",
                "spend",
                "money",
                "install",
                "sudo",
                "refus",
                "ask",
                "private",
                "fact",
                "true",
            ] {
                assert!(!s.contains(w), "{n} mentions {w}");
            }
            assert!(s.len() < 100, "{n} is not one short sentence");
        }
    }

    #[test]
    fn an_unknown_name_has_no_sentence() {
        assert!(sentence("none").is_none());
        assert!(sentence("rude").is_none());
    }

    #[test]
    fn the_file_picks_the_temperament() {
        let d = std::env::temp_dir().join(format!("friday-char-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&d).unwrap();
        assert_eq!(line(&d), None);
        std::fs::write(d.join("character"), "terse\n").unwrap();
        assert_eq!(line(&d), sentence("terse"));
        std::fs::write(d.join("character"), "rude").unwrap();
        assert_eq!(line(&d), None);
    }
}
