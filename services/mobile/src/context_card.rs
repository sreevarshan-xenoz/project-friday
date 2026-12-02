//! `friday context` (switch: `context-card`): what FRIDAY currently believes
//! about your situation and where each belief comes from, with a way to say
//! "that is wrong" (kept 30 days) or to pin the project by hand. Only reads
//! what FRIDAY already keeps; nothing is inferred or sent anywhere.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

const KEEP: i64 = 30 * 86_400;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Correction {
    key: String,
    ts: i64,
}

fn corrections_file(dir: &Path) -> PathBuf {
    dir.join("context-corrections.json")
}

fn pin_file(dir: &Path) -> PathBuf {
    dir.join("context-pin")
}

fn load(dir: &Path, now: i64) -> Vec<Correction> {
    let all: Vec<Correction> = std::fs::read(corrections_file(dir))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    all.into_iter().filter(|c| now - c.ts < KEEP).collect()
}

/// Record that a belief (`app:<class>` or `project:<name>`) is wrong.
pub fn mark_wrong(dir: &Path, key: &str, now: i64) -> std::io::Result<()> {
    let mut all = load(dir, now);
    all.retain(|c| c.key != key);
    all.push(Correction {
        key: key.trim().to_lowercase(),
        ts: now,
    });
    std::fs::create_dir_all(dir)?;
    std::fs::write(
        corrections_file(dir),
        serde_json::to_vec(&all).unwrap_or_default(),
    )
}

/// Whether the person said this belief is wrong lately.
pub fn is_wrong(dir: &Path, key: &str, now: i64) -> bool {
    let key = key.trim().to_lowercase();
    load(dir, now).iter().any(|c| c.key == key)
}

/// Pin the project folder by hand, or clear it with `None`.
pub fn pin(dir: &Path, folder: Option<&str>) -> std::io::Result<()> {
    match folder {
        Some(f) => {
            std::fs::create_dir_all(dir)?;
            std::fs::write(pin_file(dir), f.trim())
        }
        None => match std::fs::remove_file(pin_file(dir)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        },
    }
}

pub fn pinned(dir: &Path) -> Option<PathBuf> {
    let t = std::fs::read_to_string(pin_file(dir)).ok()?;
    let t = t.trim();
    (!t.is_empty()).then(|| PathBuf::from(t))
}

/// The card: one line per belief, each with its source.
pub fn render(dir: &Path, workspaces: &Path, now: i64) -> String {
    let mut out = Vec::new();
    if let Some(p) = crate::presence::current(dir, now).filter(|p| p.state != "away") {
        let key = format!("app:{}", p.app);
        if is_wrong(dir, &key, now) {
            out.push(format!(
                "You are in {}: you said this is wrong, so I do not use it ({key}).",
                p.app
            ));
        } else {
            out.push(format!(
                "You are in {} ({}) (source: window focus, the app's class only; wrong? friday context wrong {key})",
                p.app, p.kind
            ));
        }
    }
    if let Some(folder) = pinned(dir) {
        out.push(format!(
            "Project: {} (source: you pinned it; friday context pin off)",
            folder.display()
        ));
    } else if let Some(folder) = crate::project::latest(dir, workspaces, now) {
        let name = crate::thoughts::project_name(&folder);
        out.push(format!(
            "Project: {folder} (source: your saved workspaces, past answers and agent runs; wrong? friday context wrong project:{})",
            name.to_lowercase()
        ));
    }
    if out.is_empty() {
        return "I do not believe anything about your situation right now.".into();
    }
    out.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(n: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("friday-ctx-{n}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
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
}
