//! The first-hour card (`friday-check`): once, the brief suggests three
//! things to try, but only to someone who has asked fewer than three times
//! (counted from the command-use.log names) and has not said
//! `friday first-hour done`. Showing it marks it done, so it is shown once.

use std::path::Path;

const CARD: &str = "Try three things: select text and press Super+Y; ask about the screen (Super+Ctrl+Y); say remind me in 10 minutes. Skip this: friday first-hour done.";

/// Lines of the command-use.log ("date name") whose command is an ask.
fn asks(log: &str) -> usize {
    log.lines()
        .filter(|l| l.split_whitespace().nth(1) == Some("ask"))
        .count()
}

/// The card, or None once there were three asks.
pub fn card_for(log: &str) -> Option<&'static str> {
    (asks(log) < 3).then_some(CARD)
}

pub fn brief_line(state_dir: &Path) -> Option<String> {
    if !crate::features::on("friday-check") {
        return None;
    }
    let done = state_dir.join("first-hour-done");
    if done.exists() {
        return None;
    }
    let log = std::fs::read_to_string(state_dir.join("command-use.log")).unwrap_or_default();
    let card = card_for(&log)?;
    let _ = std::fs::create_dir_all(state_dir);
    let _ = std::fs::write(done, "");
    Some(card.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_before_three_asks() {
        assert!(card_for("").is_some());
        assert!(card_for("2026-12-01 ask\n2026-12-01 ask\n2026-12-01 brief\n").is_some());
        assert!(card_for("2026-12-01 ask\n2026-12-02 ask\n2026-12-02 ask\n").is_none());
    }

    #[test]
    fn shown_once_and_skippable() {
        let d = std::env::temp_dir().join(format!("friday-first-hour-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let line = brief_line(&d).unwrap();
        assert!(line.contains("Super+Y") && line.contains("friday first-hour done"));
        assert!(brief_line(&d).is_none());
        let _ = std::fs::remove_dir_all(&d);
    }
}
