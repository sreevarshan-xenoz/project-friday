//! `friday self` (switch: `self-card`): one page, in the first person, built
//! only from what FRIDAY's own files say: which model answered last, how much
//! it may do on its own, what it did this week, what went wrong, what it
//! remembers, and what it cannot see. Nothing is invented: a line with no
//! fact behind it is left out, and there are no traits or moods.

use std::path::Path;

const WEEK: i64 = 7 * 86_400;

#[derive(Debug, Default, PartialEq)]
pub struct Facts {
    /// "Provider · model · when", from the last answer sent.
    pub last_answer: Option<String>,
    pub level: &'static str,
    pub did_unasked: usize,
    pub failed_units: usize,
    /// Lessons from this week: (kept, still unsolved).
    pub lessons: (usize, usize),
    pub remembered: usize,
    pub private: bool,
    /// Whether coding agents FRIDAY runs can read its state and config folders.
    pub agents_see_folder: bool,
}

fn level_words(l: crate::autonomy::Level) -> &'static str {
    match l {
        crate::autonomy::Level::AskAll => "I ask before every action",
        crate::autonomy::Level::AskRisky => "I ask before anything risky",
        crate::autonomy::Level::Act => "I do what can be taken back and tell you",
    }
}

#[cfg(target_os = "linux")]
fn agents_see_folder() -> bool {
    let bwrap = std::env::var_os("PATH")
        .is_some_and(|p| std::env::split_paths(&p).any(|d| d.join("bwrap").is_file()));
    crate::agent_sandbox::agents_can_read_friday(crate::agent_sandbox::on(), bwrap)
}

#[cfg(not(target_os = "linux"))]
fn agents_see_folder() -> bool {
    true
}

pub fn gather(dir: &Path, now: i64) -> Facts {
    let since = now - WEEK;
    let lines = |f: &str| std::fs::read_to_string(dir.join(f)).unwrap_or_default();
    let last_answer = crate::provider_status::report(
        dir,
        chrono::DateTime::from_timestamp(now, 0).unwrap_or_default(),
    )
    .lines()
    .find_map(|l| {
        l.strip_prefix("Last answer: ")
            .map(|a| a.replace(" · -", ""))
    });
    let failed_units = lines("incidents.jsonl")
        .lines()
        .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
        .filter(|v| v["kind"] != "pressure" && v["ts"].as_i64().unwrap_or(0) >= since)
        .count();
    let week: Vec<serde_json::Value> = lines("lessons.jsonl")
        .lines()
        .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
        .filter(|v| v["ts"].as_i64().unwrap_or(0) >= since)
        .collect();
    let unsolved = week.iter().filter(|v| v["fixed"].is_null()).count();
    Facts {
        last_answer,
        level: level_words(crate::autonomy::level()),
        did_unasked: crate::ledger::unasked(dir, since).len(),
        failed_units,
        lessons: (week.len(), unsolved),
        remembered: crate::about::facts(
            &std::fs::read_to_string(crate::about::path()).unwrap_or_default(),
        )
        .len(),
        private: std::env::var("FRIDAY_PRIVATE").is_ok_and(|v| v == "1" || v == "true"),
        agents_see_folder: agents_see_folder(),
    }
}

pub fn render(f: &Facts) -> String {
    let mut out =
        vec!["This is what I can tell you about myself, from my own records.".to_string()];
    match &f.last_answer {
        Some(a) => out.push(format!("My last answer came from {a}.")),
        None => out.push("I have not answered anything yet.".to_string()),
    }
    out.push(format!("How much I do on my own: {}.", f.level));
    out.push(
        "I always ask before spending money, sending as you, deleting or overwriting, or installing."
            .to_string(),
    );
    if f.private {
        out.push("Private mode is on: nothing leaves this computer.".to_string());
    }
    out.push(match f.did_unasked {
        0 => "This week I did nothing without asking.".to_string(),
        n => format!("This week I did {n} thing(s) without asking: friday ledger lists them."),
    });
    let (kept, unsolved) = f.lessons;
    if kept > 0 {
        out.push(format!(
            "This week I got {kept} thing(s) wrong or could not finish; {unsolved} still unsolved."
        ));
    }
    if f.failed_units > 0 {
        out.push(format!(
            "{} service failure(s) on your computer this week: friday incidents.",
            f.failed_units
        ));
    }
    out.push(format!(
        "Agents can read my folder: {}.",
        if f.agents_see_folder {
            "yes (friday agents sandbox on hides it)"
        } else {
            "no"
        }
    ));
    out.push(match f.remembered {
        0 => "I remember nothing about you that you did not put in a file.".to_string(),
        n => format!("I remember {n} thing(s) you asked me to: friday memory."),
    });
    out.push(
        "I cannot see your screen unless you press the key and agree each time, I never read private windows, and I only know what my records above say."
            .to_string(),
    );
    out.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_only_what_the_facts_hold() {
        let quiet = render(&Facts {
            level: "I ask before every action",
            ..Facts::default()
        });
        assert!(quiet.contains("I have not answered anything yet."));
        assert!(quiet.contains("did nothing without asking"));
        assert!(!quiet.contains("wrong or could not finish"));
        assert!(!quiet.contains("service failure"));
        assert!(!quiet.contains("Private mode"));
        assert!(quiet.contains("Agents can read my folder: no"));
    }

    #[test]
    fn counts_show_when_there_are_some() {
        let busy = render(&Facts {
            last_answer: Some("Zen · big-pickle · 2 min ago".into()),
            level: "I do what can be taken back and tell you",
            did_unasked: 3,
            failed_units: 2,
            lessons: (4, 1),
            remembered: 5,
            private: true,
            agents_see_folder: true,
        });
        for want in [
            "last answer came from Zen",
            "did 3 thing(s) without asking",
            "got 4 thing(s) wrong or could not finish; 1 still unsolved",
            "2 service failure(s)",
            "remember 5 thing(s)",
            "Private mode is on",
            "Agents can read my folder: yes",
        ] {
            assert!(busy.contains(want), "{want}");
        }
    }

    #[test]
    fn reads_a_week_of_files() {
        let d = std::env::temp_dir().join(format!("friday-self-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let now = 2_000_000_000;
        std::fs::write(
            d.join("incidents.jsonl"),
            format!(
                "{{\"ts\":{},\"kind\":\"failed\",\"unit\":\"a\"}}\n{{\"ts\":{},\"kind\":\"pressure\"}}\n{{\"ts\":{},\"kind\":\"failed\"}}\n",
                now - 100, now - 100, now - 30 * 86_400
            ),
        )
        .unwrap();
        std::fs::write(
            d.join("lessons.jsonl"),
            format!(
                "{{\"ts\":{},\"goal\":\"g\",\"failed\":\"x\",\"fixed\":null}}\n{{\"ts\":{},\"goal\":\"g\",\"failed\":\"x\",\"fixed\":\"y\"}}\n",
                now - 5, now - 6
            ),
        )
        .unwrap();
        let f = gather(&d, now);
        assert_eq!(f.failed_units, 1);
        assert_eq!(f.lessons, (2, 1));
        let _ = std::fs::remove_dir_all(&d);
    }
}
