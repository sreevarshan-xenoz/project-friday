//! `friday context` (switch: `context-card`): what FRIDAY currently believes
//! about your situation and where each belief comes from, with a way to say
//! "that is wrong" (kept 30 days), snooze one card key ("not now", 2 hours),
//! or pin the project or current task by hand. Only reads what FRIDAY already
//! keeps; nothing is inferred or sent anywhere.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

const KEEP: i64 = 30 * 86_400;
/// How long a `not-now` snooze hides one card key (2 hours).
pub const SNOOZE: i64 = 2 * 3600;
const MAX_TASK_CHARS: usize = 200;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct TimedKey {
    key: String,
    ts: i64,
}

fn corrections_file(dir: &Path) -> PathBuf {
    dir.join("context-corrections.json")
}

fn snoozes_file(dir: &Path) -> PathBuf {
    dir.join("context-snoozes.json")
}

fn pin_file(dir: &Path) -> PathBuf {
    dir.join("context-pin")
}

fn task_pin_file(dir: &Path) -> PathBuf {
    dir.join("context-task-pin")
}

fn load_keys(path: &Path, ttl: i64, now: i64) -> Vec<TimedKey> {
    let all: Vec<TimedKey> = std::fs::read(path)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    all.into_iter().filter(|c| now - c.ts < ttl).collect()
}

fn record_key(dir: &Path, path: &Path, ttl: i64, key: &str, now: i64) -> std::io::Result<()> {
    let key = key.trim().to_lowercase();
    if key.is_empty() {
        return Ok(());
    }
    let mut all = load_keys(path, ttl, now);
    all.retain(|c| c.key != key);
    all.push(TimedKey { key, ts: now });
    std::fs::create_dir_all(dir)?;
    std::fs::write(path, serde_json::to_vec(&all).unwrap_or_default())
}

fn has_key(path: &Path, ttl: i64, key: &str, now: i64) -> bool {
    let key = key.trim().to_lowercase();
    load_keys(path, ttl, now).iter().any(|c| c.key == key)
}

/// Record that a belief (`app:<class>`, `project:<name>`, or `task`) is wrong.
pub fn mark_wrong(dir: &Path, key: &str, now: i64) -> std::io::Result<()> {
    record_key(dir, &corrections_file(dir), KEEP, key, now)
}

/// Whether the person said this belief is wrong lately.
pub fn is_wrong(dir: &Path, key: &str, now: i64) -> bool {
    has_key(&corrections_file(dir), KEEP, key, now)
}

/// Snooze one card key (`app:<class>`, `project:<name>`, or `task`) for 2 hours.
pub fn snooze(dir: &Path, key: &str, now: i64) -> std::io::Result<()> {
    record_key(dir, &snoozes_file(dir), SNOOZE, key, now)
}

/// Whether a card key is currently snoozed via `not-now`.
pub fn is_snoozed(dir: &Path, key: &str, now: i64) -> bool {
    has_key(&snoozes_file(dir), SNOOZE, key, now)
}

fn write_pin(dir: &Path, path: &Path, value: Option<&str>) -> std::io::Result<()> {
    match value.map(str::trim).filter(|s| !s.is_empty()) {
        Some(v) => {
            std::fs::create_dir_all(dir)?;
            std::fs::write(path, v)
        }
        None => match std::fs::remove_file(path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        },
    }
}

fn read_pin(path: &Path) -> Option<String> {
    let t = std::fs::read_to_string(path).ok()?;
    let t = t.trim();
    (!t.is_empty()).then(|| t.to_string())
}

/// Pin the project folder by hand, or clear it with `None`.
pub fn pin(dir: &Path, folder: Option<&str>) -> std::io::Result<()> {
    write_pin(dir, &pin_file(dir), folder)
}

pub fn pinned(dir: &Path) -> Option<PathBuf> {
    read_pin(&pin_file(dir)).map(PathBuf::from)
}

fn clean_task(raw: &str) -> String {
    let one: String = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    let (masked, _) = friday_goal_execution::mask_secrets(&one);
    let trimmed = masked.trim();
    if trimmed.chars().count() <= MAX_TASK_CHARS {
        trimmed.to_string()
    } else {
        let mut out: String = trimmed.chars().take(MAX_TASK_CHARS).collect();
        out.push('…');
        out
    }
}

/// Pin the current task by hand, or clear it with `None`. Secrets are masked
/// before storing so nothing sensitive lands in state or card output.
pub fn pin_task(dir: &Path, task: Option<&str>) -> std::io::Result<()> {
    let cleaned = task.map(clean_task).filter(|s| !s.is_empty());
    write_pin(dir, &task_pin_file(dir), cleaned.as_deref())
}

/// The current task pinned by hand, if any (with secrets masked).
pub fn pinned_task(dir: &Path) -> Option<String> {
    read_pin(&task_pin_file(dir))
        .map(|s| clean_task(&s))
        .filter(|s| !s.is_empty())
}

/// Best guess at the current task from FRIDAY's active runs or missions.
fn guessed_task(dir: &Path, now: i64) -> Option<(String, &'static str)> {
    let runs = crate::agent_runs::list(&dir.join("agents"));
    if let Some(r) = runs.into_iter().find(|r| {
        matches!(
            r.status,
            crate::agent_runs::Status::Running
                | crate::agent_runs::Status::Queued
                | crate::agent_runs::Status::WaitingForYou
        )
    }) {
        let text = clean_task(&r.request);
        if !text.is_empty() {
            return Some((text, "active agent run"));
        }
    }
    let store = crate::standing::Store::load(&dir.join("standing.json"));
    let mission = store
        .tasks
        .into_iter()
        .filter(|t| {
            !t.paused
                && t.mission
                    .as_ref()
                    .is_some_and(|m| m.until.is_none_or(|u| now < u))
        })
        .max_by_key(|t| t.last_run.unwrap_or(t.created));
    if let Some(t) = mission {
        let text = clean_task(&t.goal);
        if !text.is_empty() {
            return Some((text, "active mission"));
        }
    }
    None
}

/// The card: one line per belief, each with its source.
pub fn render(dir: &Path, workspaces: &Path, now: i64) -> String {
    let mut out = Vec::new();
    if let Some(p) = crate::presence::current(dir, now).filter(|p| p.state != "away") {
        let key = format!("app:{}", p.app);
        if !is_snoozed(dir, &key, now) {
            if is_wrong(dir, &key, now) {
                out.push(format!(
                    "You are in {}: you said this is wrong, so I do not use it ({key}).",
                    p.app
                ));
            } else {
                out.push(format!(
                    "You are in {} ({}) (source: window focus, the app's class only; wrong? friday context wrong {key}; not now? friday context not-now {key})",
                    p.app, p.kind
                ));
            }
        }
    }
    if let Some(folder) = pinned(dir) {
        let name = crate::thoughts::project_name(&folder.to_string_lossy()).to_lowercase();
        let key = format!("project:{name}");
        if !is_snoozed(dir, &key, now) {
            out.push(format!(
                "Project: {} (source: you pinned it; friday context pin off)",
                folder.display()
            ));
        }
    } else if let Some(folder) = crate::project::latest(dir, workspaces, now) {
        let name = crate::thoughts::project_name(&folder);
        let key = format!("project:{}", name.to_lowercase());
        if !is_snoozed(dir, &key, now) {
            out.push(format!(
                "Project: {folder} (source: your saved workspaces, past answers and agent runs; wrong? friday context wrong {key}; not now? friday context not-now {key})"
            ));
        }
    }
    if !is_snoozed(dir, "task", now) {
        if let Some(task) = pinned_task(dir) {
            out.push(format!(
                "Task: {task} (source: you pinned it; friday context pin-task off)"
            ));
        } else if let Some((task, source)) = guessed_task(dir, now) {
            if is_wrong(dir, "task", now) {
                out.push(format!(
                    "Task: {task}: you said this is wrong, so I do not use it (task)."
                ));
            } else {
                out.push(format!(
                    "Task: {task} (source: {source}; wrong? friday context wrong task; not now? friday context not-now task)"
                ));
            }
        }
    }
    if out.is_empty() {
        return "I do not believe anything about your situation right now.".into();
    }
    out.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::standing::{Mission, Store, Task, Trigger};

    fn tmp(n: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("friday-ctx-{n}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn seed_mission(dir: &Path, goal: &str) {
        let store = Store {
            tasks: vec![Task {
                id: "m1".into(),
                goal: goal.into(),
                trigger: Trigger::Every { minutes: 180 },
                paused: false,
                created: 4000,
                last_run: None,
                runs: 0,
                armed: true,
                mark: None,
                mission: Some(Mission::default()),
                stall_noted_at: None,
                last_checked: None,
            }],
            ..Store::default()
        };
        store.save(&dir.join("standing.json")).unwrap();
    }

    #[test]
    fn a_correction_holds_for_thirty_days_then_lapses() {
        let d = tmp("corr");
        mark_wrong(&d, "App:Kitty", 1000).unwrap();
        assert!(is_wrong(&d, "app:kitty", 1000 + KEEP - 1));
        assert!(!is_wrong(&d, "app:kitty", 1000 + KEEP));
        assert!(!is_wrong(&d, "app:firefox", 1001));
    }

    #[test]
    fn pin_sets_and_clears() {
        let d = tmp("pin");
        assert_eq!(pinned(&d), None);
        pin(&d, Some("/work/site")).unwrap();
        assert_eq!(pinned(&d), Some(PathBuf::from("/work/site")));
        pin(&d, None).unwrap();
        pin(&d, None).unwrap();
        assert_eq!(pinned(&d), None);
    }

    #[test]
    fn card_names_sources_and_honours_corrections() {
        let d = tmp("card");
        let ws = d.join("ws");
        crate::presence::report(&d, "kitty", false, false, 5000).unwrap();
        pin(&d, Some("/work/site")).unwrap();
        let c = render(&d, &ws, 5001);
        assert!(c.contains("source: window focus"));
        assert!(c.contains("Project: /work/site (source: you pinned it"));
        mark_wrong(&d, "app:kitty", 5001).unwrap();
        assert!(render(&d, &ws, 5002).contains("you said this is wrong"));
    }

    #[test]
    fn snooze_hides_then_expires() {
        let d = tmp("snooze");
        let ws = d.join("ws");
        crate::presence::report(&d, "kitty", false, false, 5000).unwrap();
        pin(&d, Some("/work/site")).unwrap();
        pin_task(&d, Some("finish AW-16")).unwrap();

        snooze(&d, "App:Kitty", 5001).unwrap();
        assert!(is_snoozed(&d, "app:kitty", 5001 + SNOOZE - 1));
        let hidden = render(&d, &ws, 5001 + SNOOZE - 1);
        assert!(!hidden.contains("kitty"));
        assert!(hidden.contains("Project: /work/site"));
        assert!(hidden.contains("Task: finish AW-16"));

        assert!(!is_snoozed(&d, "app:kitty", 5001 + SNOOZE));
        crate::presence::report(&d, "kitty", false, false, 5001 + SNOOZE).unwrap();
        let restored = render(&d, &ws, 5001 + SNOOZE);
        assert!(restored.contains("You are in kitty"));

        snooze(&d, "project:site", 12_500).unwrap();
        snooze(&d, "task", 12_500).unwrap();
        let partial = render(&d, &ws, 12_501);
        assert!(!partial.contains("Project:"));
        assert!(!partial.contains("Task:"));
        assert!(render(&d, &ws, 12_500 + SNOOZE).contains("Task: finish AW-16"));
    }

    #[test]
    fn pin_task_overrides_guessed_and_off_clears() {
        let d = tmp("pintask");
        let ws = d.join("ws");
        seed_mission(&d, "monitor CI build");

        let guessed = render(&d, &ws, 5000);
        assert!(guessed.contains("Task: monitor CI build (source: active mission"));

        pin_task(&d, Some("  ship AW-16\ncontext card  ")).unwrap();
        assert_eq!(pinned_task(&d).as_deref(), Some("ship AW-16 context card"));
        let pinned_card = render(&d, &ws, 5001);
        assert!(pinned_card.contains("Task: ship AW-16 context card (source: you pinned it"));
        assert!(!pinned_card.contains("monitor CI build"));

        pin_task(&d, None).unwrap();
        pin_task(&d, None).unwrap();
        assert_eq!(pinned_task(&d), None);
        let cleared = render(&d, &ws, 5002);
        assert!(cleared.contains("Task: monitor CI build (source: active mission"));
    }

    #[test]
    fn pin_task_masks_secrets() {
        let d = tmp("tasksecret");
        let ws = d.join("ws");
        let secret = "sk-1234567890abcdefghijklmnop";
        pin_task(&d, Some(&format!("rotate {secret}"))).unwrap();
        let stored = std::fs::read_to_string(task_pin_file(&d)).unwrap();
        assert!(!stored.contains(secret));
        assert!(!pinned_task(&d).unwrap().contains(secret));
        assert!(!render(&d, &ws, 5000).contains(secret));
    }

    #[test]
    fn context_card_switch_is_on_by_default_and_can_be_disabled() {
        let cfg = tmp("switch");
        assert!(crate::features::on_in_dir(&cfg, "context-card"));
        crate::features::disable_in(&cfg, "context-card").unwrap();
        assert!(!crate::features::on_in_dir(&cfg, "context-card"));
    }
}
