//! The wish list (`friday wishes`, switch: `wish-list`): at most two things
//! FRIDAY could use to do better, each tied to a count from its own log, a
//! free way first, what it needs and what it costs. It never asks for money
//! and never pushes: the rules below are in code, not in a prompt.
//!
//! * Only in the brief ("what did I miss?", the morning one), at most one wish a week.
//! * Never within an hour of a failed ask, nor while on a call or in quiet.
//! * A "no" (`friday wishes no <id>`) is remembered for 30 days.
//! * `friday wishes` lists them any time; that never counts as shown.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

const WINDOW: i64 = 14 * 86_400;
const WEEK: i64 = 7 * 86_400;
const NO_FOR: i64 = 30 * 86_400;
const AFTER_FAILURE: i64 = 3600;
/// Failures it takes before a wish is worth saying.
const ENOUGH: usize = 3;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wish {
    pub id: &'static str,
    /// The line, with its count.
    pub text: String,
}

#[derive(Default, Serialize, Deserialize)]
struct State {
    #[serde(default)]
    last_shown: i64,
    #[serde(default)]
    no: BTreeMap<String, i64>,
}

fn file(dir: &Path) -> PathBuf {
    dir.join("wishes.json")
}

fn load(dir: &Path) -> State {
    std::fs::read_to_string(file(dir))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

fn save(dir: &Path, s: &State) {
    let tmp = file(dir).with_extension("tmp");
    if std::fs::write(&tmp, serde_json::to_string(s).unwrap_or_default()).is_ok() {
        let _ = std::fs::rename(&tmp, file(dir));
    }
}

/// What the log supports, most useful first. `last_failure` is the newest
/// failed ask's time, if any.
pub fn candidates(egress: &str, now: i64) -> (Vec<Wish>, Option<i64>) {
    let (mut failed, mut free_limit, mut local) = (0usize, 0usize, 0usize);
    let mut last_failure = None;
    for e in egress
        .lines()
        .filter_map(|l| serde_json::from_str::<friday_intelligence::EgressEntry>(l).ok())
        .filter(|e| e.is_model_call())
    {
        let Ok(ts) = chrono::DateTime::parse_from_rfc3339(&e.ts).map(|t| t.timestamp()) else {
            continue;
        };
        if now - ts > WINDOW || ts > now {
            continue;
        }
        if e.local == Some(true) {
            local += 1;
        }
        if e.outcome != "ok" {
            failed += 1;
            last_failure = last_failure.max(Some(ts));
            if e.error.as_deref() == Some("free_limit") {
                free_limit += 1;
            }
        }
    }
    let mut out = Vec::new();
    if free_limit >= ENOUGH {
        out.push(Wish {
            id: "own-key",
            text: format!(
                "The free models hit their limit {free_limit} times in two weeks. Free first: wait a while or add another free provider (friday setup-ai). Your own key would not hit it; it costs only what you use, and only if you choose it."
            ),
        });
    }
    if failed >= ENOUGH && local == 0 {
        out.push(Wish {
            id: "local-model",
            text: format!(
                "{failed} asks failed in two weeks and none of them had a model on this computer to fall back on. Free: friday local-ai sets one up (about 1 GB of disk, 2 GB of memory for the smallest)."
            ),
        });
    }
    (out, last_failure)
}

/// The list, for `friday wishes`: nothing is marked shown.
pub fn list(dir: &Path, now: i64) -> String {
    let egress = std::fs::read_to_string(dir.join("egress.jsonl")).unwrap_or_default();
    let st = load(dir);
    let wishes: Vec<String> = candidates(&egress, now)
        .0
        .into_iter()
        .filter(|w| st.no.get(w.id).is_none_or(|t| now - t >= NO_FOR))
        .map(|w| {
            format!(
                "- {}: {}\n  Not now: friday wishes no {}",
                w.id, w.text, w.id
            )
        })
        .collect();
    if wishes.is_empty() {
        "Nothing I wish for right now.".to_string()
    } else {
        wishes.join("\n")
    }
}

/// "No" to one wish, kept 30 days. False for a name that is not a wish.
pub fn say_no(dir: &Path, id: &str, now: i64) -> bool {
    if !["own-key", "local-model"].contains(&id) {
        return false;
    }
    let mut st = load(dir);
    st.no.insert(id.to_string(), now);
    save(dir, &st);
    true
}

/// The first wish not said no to, without marking it shown.
pub fn pending(dir: &Path, now: i64) -> Option<Wish> {
    if !crate::features::on("wish-list") {
        return None;
    }
    let st = load(dir);
    let egress = std::fs::read_to_string(dir.join("egress.jsonl")).unwrap_or_default();
    candidates(&egress, now)
        .0
        .into_iter()
        .find(|w| st.no.get(w.id).is_none_or(|t| now - t >= NO_FOR))
}

/// The brief's one line, or None. Counts as shown only when it is returned.
pub fn brief_line(dir: &Path, now: i64) -> Option<String> {
    if !crate::features::on("wish-list") {
        return None;
    }
    let mut st = load(dir);
    if now - st.last_shown < WEEK || crate::presence::hold_reason(dir, now).is_some() {
        return None;
    }
    let egress = std::fs::read_to_string(dir.join("egress.jsonl")).unwrap_or_default();
    let (wishes, last_failure) = candidates(&egress, now);
    if last_failure.is_some_and(|t| now - t < AFTER_FAILURE) {
        return None;
    }
    let w = wishes
        .into_iter()
        .find(|w| st.no.get(w.id).is_none_or(|t| now - t >= NO_FOR))?;
    st.last_shown = now;
    save(dir, &st);
    Some(format!("A wish: {} (friday wishes)", w.text))
}

#[cfg(test)]
mod tests {
    use super::*;

    const T: i64 = 1_800_000_000;

    fn entry(ago: i64, outcome: &str, error: Option<&str>, local: bool) -> String {
        let ts = chrono::DateTime::from_timestamp(T - ago, 0)
            .unwrap()
            .to_rfc3339();
        let mut v = serde_json::json!({"ts": ts, "provider": "p", "model": "m", "kinds": ["text"], "text_chars": 1, "outcome": outcome});
        if let Some(e) = error {
            v["error"] = e.into();
        }
        if local {
            v["local"] = true.into();
        }
        v.to_string()
    }

    fn log(lines: &[String]) -> String {
        lines.join("\n")
    }

    fn dir() -> PathBuf {
        let d = std::env::temp_dir().join(format!("friday-wish-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn a_wish_needs_a_count_and_names_the_free_way_first() {
        let few = log(&[entry(5 * 86_400, "error", Some("free_limit"), false)]);
        assert!(candidates(&few, T).0.is_empty());
        let many = log(&vec![
            entry(5 * 86_400, "error", Some("free_limit"), false);
            3
        ]);
        let (w, _) = candidates(&many, T);
        assert_eq!(
            w.iter().map(|w| w.id).collect::<Vec<_>>(),
            ["own-key", "local-model"]
        );
        let t = &w[0].text;
        assert!(t.contains("3 times"));
        assert!(t.find("Free first").unwrap() < t.find("own key").unwrap());
        assert!(!t.to_lowercase().contains("subscription") && !t.contains("plan"));
    }

    #[test]
    fn a_failed_mail_or_download_is_not_a_failed_ask() {
        let line = format!(
            r#"{{"ts":"{}","provider":"imap","model":"-","kinds":["session"],"text_chars":0,"outcome":"error","error":"free_limit","flow":"mail"}}"#,
            chrono::DateTime::from_timestamp(T - 86_400, 0)
                .unwrap()
                .to_rfc3339()
        );
        assert!(candidates(&vec![line; 5].join("\n"), T).0.is_empty());
    }

    #[test]
    fn a_local_model_in_use_means_no_local_wish_and_old_failures_do_not_count() {
        let used = log(&[
            entry(86_400, "error", None, false),
            entry(86_400, "error", None, false),
            entry(86_400, "error", None, false),
            entry(86_400, "ok", None, true),
        ]);
        assert!(candidates(&used, T).0.is_empty());
        let old = log(&vec![entry(40 * 86_400, "error", None, false); 5]);
        assert!(candidates(&old, T).0.is_empty());
    }

    #[test]
    fn once_a_week_not_after_a_failure_and_a_no_lasts_thirty_days() {
        let d = dir();
        let failures = log(&vec![
            entry(2 * 86_400, "error", Some("free_limit"), false);
            3
        ]);
        std::fs::write(d.join("egress.jsonl"), &failures).unwrap();
        let first = brief_line(&d, T).expect("a wish");
        assert!(first.starts_with("A wish: "));
        assert!(brief_line(&d, T + 86_400).is_none(), "once a week");
        // A week on, "no" to the first and the other one is said.
        assert!(say_no(&d, "own-key", T));
        let next = brief_line(&d, T + WEEK + 1).expect("the other wish");
        assert!(next.contains("on this computer"));
        // Both said no to: nothing, until thirty days pass.
        assert!(say_no(&d, "local-model", T + WEEK));
        assert!(brief_line(&d, T + 2 * WEEK + 2).is_none());
        assert!(!say_no(&d, "a-new-car", T));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn never_within_an_hour_of_a_failure_and_listing_counts_as_nothing() {
        let d = dir();
        let mut lines = vec![entry(2 * 86_400, "error", Some("free_limit"), false); 3];
        lines.push(entry(600, "error", None, false));
        std::fs::write(d.join("egress.jsonl"), log(&lines)).unwrap();
        assert!(brief_line(&d, T).is_none());
        assert!(list(&d, T).contains("friday wishes no own-key"));
        assert_eq!(load(&d).last_shown, 0, "listing is not showing");
        let _ = std::fs::remove_dir_all(&d);
    }
}
