//! The evening wrap-up's one question (switch: `wrap-up-question`): at most
//! one, chosen from what is really pending (a wish, a kept-open promise, an
//! unread research report, a getting-to-know question) in that order, never
//! invented, and not the same thing twice within a week. What it asked is
//! kept in `wrapup-asked.json` in the state dir.

use std::collections::BTreeMap;
use std::path::Path;

const REPEAT: i64 = 7 * 86_400;

fn file(dir: &Path) -> std::path::PathBuf {
    dir.join("wrapup-asked.json")
}

fn load(dir: &Path) -> BTreeMap<String, i64> {
    std::fs::read_to_string(file(dir))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

/// The question to end the wrap-up with, or None. Records that it asked.
pub fn one_question(dir: &Path, now: i64) -> Option<String> {
    if !crate::features::on("wrap-up-question") {
        return None;
    }
    let mut asked = load(dir);
    let fresh = |key: &str| asked.get(key).is_none_or(|t| now - t >= REPEAT);
    let mut options: Vec<(String, String)> = Vec::new();
    if let Some(w) = crate::wishes::pending(dir, now) {
        options.push((
            format!("wish:{}", w.id),
            format!("A wish: {} Not now? friday wishes no {}", w.text, w.id),
        ));
    }
    for what in crate::promises::open(dir, now) {
        options.push((
            format!("promise:{what}"),
            format!("Still open: {what}. Should I carry on with it?"),
        ));
    }
    if let Some((_, r)) = crate::research_inbox::load(dir, now)
        .into_iter()
        .find(|(_, r)| !r.seen)
    {
        options.push((
            format!("research:{}", r.topic),
            format!(
                "Your research on \"{}\" is unread: friday research inbox",
                r.topic
            ),
        ));
    }
    let know = crate::know::load_or_init(dir, now);
    if let Some(q) = crate::know::next_question(&know, now) {
        options.push((
            format!("know:{}", q.id),
            format!("{} (friday know answer {} <text>)", q.text, q.id),
        ));
    }
    let (key, text) = options.into_iter().find(|(k, _)| fresh(k))?;
    asked.insert(key, now);
    asked.retain(|_, t| now - *t < REPEAT);
    if let Ok(s) = serde_json::to_string(&asked) {
        let _ = std::fs::write(file(dir), s);
    }
    Some(format!("One question: {text}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const T: i64 = 1_800_000_000;

    fn tmp() -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!(
            "friday-wrapup-{}-{}",
            std::process::id(),
            uuid::Uuid::new_v4()
        ));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    // The first run day asks no getting-to-know question, so a new dir has nothing pending.
    #[test]
    fn nothing_pending_asks_nothing() {
        let d = tmp();
        assert_eq!(one_question(&d, T), None);
        assert!(!file(&d).exists());
    }

    #[test]
    fn a_know_question_is_asked_once_then_not_for_a_week() {
        let d = tmp();
        crate::know::load_or_init(&d, T);
        let t = T + 2 * 86_400;
        let q = one_question(&d, t).unwrap();
        assert!(q.starts_with("One question: What should I call you?"));
        // The same thing is not asked again within 7 days.
        assert_eq!(one_question(&d, t + 3600), None);
        // Eight days on, the first is fresh again.
        let q3 = one_question(&d, t + 8 * 86_400).unwrap();
        assert!(q3.contains("What should I call you?"));
    }

    #[test]
    fn a_report_comes_before_a_know_question_and_only_one_is_returned() {
        let d = tmp();
        crate::know::load_or_init(&d, T);
        let r = crate::research_inbox::build("rust async", T + 86_400, Some("Tokio."), vec![]);
        crate::research_inbox::add(&d, &r).unwrap();
        let t = T + 2 * 86_400;
        let q = one_question(&d, t).unwrap();
        assert!(q.contains("rust async"));
        assert_eq!(q.lines().count(), 1);
        // Asked once: the next call moves on to the next pending thing.
        assert!(one_question(&d, t + 60).unwrap().contains("call you"));
        assert_eq!(one_question(&d, t + 120), None);
    }
}
