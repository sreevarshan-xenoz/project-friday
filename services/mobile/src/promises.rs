//! What FRIDAY said it would do later (`promises`, switch: `promises`). A
//! background look-into says "I will look into it": that is written down with
//! a time it should be done by, struck out when the report is saved, and a
//! promise that went past its time without being kept is said once, in the
//! next brief ("I said I would … and it did not finish"). It only counts
//! what FRIDAY itself started; it never promises anything new.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

const KEEP: usize = 50;
/// A broken promise is brought up for this long after its time, then dropped.
const STALE: i64 = 3 * 86_400;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
struct Promise {
    id: String,
    what: String,
    due: i64,
    /// Already said in a brief.
    #[serde(default)]
    told: bool,
}

/// One file per promise, so two jobs at once never rewrite each other's.
fn folder(dir: &Path) -> PathBuf {
    dir.join("promises")
}

fn file_of(dir: &Path, id: &str) -> PathBuf {
    let safe: String = id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    folder(dir).join(format!("{safe}.json"))
}

fn load(dir: &Path) -> Vec<(PathBuf, Promise)> {
    let Ok(rd) = std::fs::read_dir(folder(dir)) else {
        return Vec::new();
    };
    rd.filter_map(Result::ok)
        .filter_map(|e| {
            let p =
                serde_json::from_str::<Promise>(&std::fs::read_to_string(e.path()).ok()?).ok()?;
            Some((e.path(), p))
        })
        .collect()
}

fn write(path: &Path, p: &Promise) -> bool {
    use std::io::Write;
    let Some(parent) = path.parent() else {
        return false;
    };
    if std::fs::create_dir_all(parent).is_err() {
        return false;
    }
    let tmp = path.with_extension("tmp");
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut opts, 0o600);
    opts.open(&tmp)
        .and_then(|mut f| f.write_all(serde_json::to_string(p).unwrap_or_default().as_bytes()))
        .is_ok()
        && std::fs::rename(&tmp, path).is_ok()
}

/// Writes down a promise to have `what` done by `due`. `what` is masked here.
/// `id` must be unique to the job (a time and the process number).
pub fn make(dir: &Path, id: &str, what: &str, due: i64) {
    if !crate::features::on("promises") {
        return;
    }
    let what: String = friday_goal_execution::mask_secrets(what)
        .0
        .chars()
        .take(120)
        .collect();
    write(
        &file_of(dir, id),
        &Promise {
            id: id.to_string(),
            what,
            due,
            told: false,
        },
    );
    // Old ones go, then only the newest KEEP stay.
    let mut all = load(dir);
    for (path, p) in &all {
        if p.due + STALE < due {
            let _ = std::fs::remove_file(path);
        }
    }
    all.retain(|(_, p)| p.due + STALE >= due);
    if all.len() > KEEP {
        all.sort_by_key(|(_, p)| p.due);
        for (path, _) in all.iter().take(all.len() - KEEP) {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// Unkept promises still within the report window (read-only).
pub fn open(dir: &Path, now: i64) -> Vec<String> {
    if !crate::features::on("promises") {
        return Vec::new();
    }
    load(dir)
        .into_iter()
        .filter(|(_, p)| now - p.due < STALE)
        .map(|(_, p)| p.what)
        .collect()
}

/// The promise was kept: nothing is left of it.
pub fn keep(dir: &Path, id: &str) {
    let _ = std::fs::remove_file(file_of(dir, id));
}

/// The brief's line for promises that went past their time unkept and were
/// not yet said; they count as said once this returns them.
pub fn brief_line(dir: &Path, now: i64) -> Option<String> {
    if !crate::features::on("promises") {
        return None;
    }
    let mut said = Vec::new();
    for (path, mut p) in load(dir) {
        if !p.told && p.due < now && now - p.due < STALE {
            p.told = true;
            if write(&path, &p) {
                said.push(p.what.clone());
            }
        }
    }
    if said.is_empty() {
        return None;
    }
    let more = said.len().saturating_sub(2);
    let mut line = said
        .iter()
        .take(2)
        .map(|w| format!("I said I would {w} and it did not finish."))
        .collect::<Vec<_>>()
        .join(" ");
    if more > 0 {
        line.push_str(&format!(" And {more} more."));
    }
    Some(line)
}

#[cfg(test)]
mod tests {
    use super::*;

    const T: i64 = 1_800_000_000;

    fn dir() -> PathBuf {
        let d = std::env::temp_dir().join(format!("friday-promise-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn a_kept_promise_is_never_mentioned_and_a_broken_one_once() {
        let d = dir();
        make(&d, "a", "look into \"rust async\"", T + 900);
        make(&d, "b", "look into \"nix\"", T + 900);
        keep(&d, "b");
        assert!(brief_line(&d, T + 100).is_none(), "not due yet");
        let line = brief_line(&d, T + 1000).expect("a broken promise");
        assert!(
            line.contains("rust async") && !line.contains("nix"),
            "{line}"
        );
        assert!(brief_line(&d, T + 2000).is_none(), "said once");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn an_old_broken_promise_is_dropped_and_secrets_never_reach_the_file() {
        let d = dir();
        make(&d, "old", "look into it", T);
        assert!(brief_line(&d, T + STALE + 1).is_none());
        make(
            &d,
            "k",
            "look into sk-abcdefghijklmnopqrstuvwxyz0123456789",
            T + 1,
        );
        let text = std::fs::read_dir(folder(&d))
            .unwrap()
            .map(|e| std::fs::read_to_string(e.unwrap().path()).unwrap())
            .collect::<String>();
        assert!(!text.contains("sk-abcdefghijklmnop"), "{text}");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn many_are_summarised() {
        let d = dir();
        for i in 0..4 {
            make(&d, &format!("p{i}"), &format!("look into {i}"), T + 1);
        }
        let line = brief_line(&d, T + 100).unwrap();
        assert!(line.ends_with("And 2 more."), "{line}");
        let _ = std::fs::remove_dir_all(&d);
    }
}
