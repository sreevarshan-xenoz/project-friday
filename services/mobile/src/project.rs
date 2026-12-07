//! What a project's own repository says (vNext N2): when an ask names a
//! project ("continue building FRIDAY", "what's left on the site"), its
//! folder is found from what FRIDAY already knows (saved workspaces, the
//! projects answers were asked in, coding-agent runs) and git is asked,
//! read-only, for the branch, the files not yet committed and the last
//! commits. Every line is a fact from git; nothing is guessed.

use std::path::{Path, PathBuf};
use std::time::Duration;

/// Folders FRIDAY has seen projects in, newest knowledge last.
fn known_folders(state_dir: &Path, workspaces: &Path) -> Vec<String> {
    let mut out: Vec<String> = crate::workspace::list(workspaces)
        .into_iter()
        .filter_map(|s| s.project)
        .collect();
    let answers = std::fs::read_to_string(state_dir.join("answers.md")).unwrap_or_default();
    out.extend(answers.lines().filter_map(|l| {
        l.trim()
            .strip_prefix("_project: ")
            .and_then(|p| p.strip_suffix('_'))
            .map(String::from)
    }));
    out.extend(
        crate::thoughts::load(state_dir)
            .into_iter()
            .filter_map(|t| t.project),
    );
    if let Ok(dir) = std::fs::read_dir(state_dir.join("agents")) {
        for f in dir.flatten() {
            let v: serde_json::Value = std::fs::read_to_string(f.path())
                .ok()
                .and_then(|t| serde_json::from_str(&t).ok())
                .unwrap_or_default();
            if let Some(folder) = v["folder"].as_str() {
                out.push(folder.to_string());
            }
        }
    }
    out
}

/// The one project an ask names, as its folder, resolved once and carried
/// through the timeline, thoughts, lessons and git facts (so "FRIDAY" never
/// mixes `project-friday` with `friday-mobile`). Of the known folders the ask
/// names, the best match wins: the folder's whole name in the ask, then all
/// of its distinctive words, then any; the newest knowledge breaks a tie.
/// Only the ask's first line counts (`friday ask` adds what it restored
/// below, which may name other folders).
pub fn resolve(state_dir: &Path, workspaces: &Path, goal: &str) -> Option<PathBuf> {
    resolve_named(state_dir, workspaces, goal).or_else(|| pinned(state_dir))
}

/// The one known project a folder belongs to (checked at its git top first
/// so a subdirectory still matches the repository, then by exact path, exact
/// folder name, or [`resolve`]). Returns `None` when unknown or ambiguous.
pub fn resolve_folder(state_dir: &Path, workspaces: &Path, folder: &Path) -> Option<PathBuf> {
    let now = chrono::Local::now().timestamp();
    let candidate = crate::workspace::git_top(&folder.to_string_lossy())
        .map(PathBuf::from)
        .unwrap_or_else(|| folder.to_path_buf());
    let cand_canon = std::fs::canonicalize(&candidate).ok();
    let cand_name = crate::thoughts::project_name(&candidate.to_string_lossy()).to_lowercase();

    let known: Vec<String> = known_folders(state_dir, workspaces)
        .into_iter()
        .filter(|f| !corrected(state_dir, f, now))
        .collect();

    if let Some(exact) = known.iter().rev().find(|f| {
        let p = Path::new(f.as_str());
        p == candidate
            || cand_canon
                .as_ref()
                .is_some_and(|c| std::fs::canonicalize(p).ok().as_ref() == Some(c))
    }) {
        return Some(PathBuf::from(exact));
    }

    if !cand_name.is_empty() && cand_name != "." && cand_name != ".." {
        if let Some(newest) = known
            .iter()
            .rev()
            .find(|f| crate::thoughts::project_name(f).to_lowercase() == cand_name)
        {
            return Some(PathBuf::from(newest));
        }
    }

    let cand_str = candidate.to_string_lossy();
    let name = crate::thoughts::project_name(&cand_str);
    resolve(state_dir, workspaces, name)
}

/// The folder the person pinned by hand (`friday context pin`), used when
/// an ask names no project (switch: context-card).
fn pinned(state_dir: &Path) -> Option<PathBuf> {
    crate::features::on("context-card")
        .then(|| crate::context_card::pinned(state_dir))
        .flatten()
}

/// The newest known project folder that was not marked wrong, for the
/// `friday context` card.
pub fn latest(state_dir: &Path, workspaces: &Path, now: i64) -> Option<String> {
    known_folders(state_dir, workspaces)
        .into_iter()
        .rev()
        .find(|f| !corrected(state_dir, f, now))
}

fn corrected(state_dir: &Path, folder: &str, now: i64) -> bool {
    let key = format!(
        "project:{}",
        crate::thoughts::project_name(folder).to_lowercase()
    );
    crate::features::on("context-card") && crate::context_card::is_wrong(state_dir, &key, now)
}

fn resolve_named(state_dir: &Path, workspaces: &Path, goal: &str) -> Option<PathBuf> {
    let now = chrono::Local::now().timestamp();
    use friday_goal_execution::significant_tokens;
    let goal = goal.lines().next().unwrap_or_default().to_lowercase();
    // "on Friday" / "last Friday" is a day, not the FRIDAY project.
    let mut goal = goal;
    for when in ["on ", "last ", "this ", "next "] {
        for day in [
            "monday",
            "tuesday",
            "wednesday",
            "thursday",
            "friday",
            "saturday",
            "sunday",
        ] {
            goal = goal.replace(&format!("{when}{day}"), " ");
        }
    }
    let words = significant_tokens(&goal);
    // (how well, how many of its words): the whole name, then all its
    // distinctive words (more of them is more specific), then any.
    let score = |folder: &str| {
        let name = crate::thoughts::project_name(folder).to_lowercase();
        if words.contains(&name) {
            return (3, 0);
        }
        let own: Vec<String> = significant_tokens(&name)
            .into_iter()
            .filter(|w| w != "project" && w != "code")
            .collect();
        if !own.is_empty() && own.iter().all(|w| words.contains(w)) {
            (2, own.len())
        } else {
            (usize::from(crate::thoughts::named(&goal, folder)), 0)
        }
    };
    let mut best: Option<((usize, usize), String)> = None;
    // Another project matched as well as the best one: "FRIDAY" with
    // friday-mobile and friday-desktop names neither.
    let mut tied = false;
    for folder in known_folders(state_dir, workspaces) {
        if corrected(state_dir, &folder, now) {
            continue;
        }
        let s = score(&folder);
        if s.0 == 0 {
            continue;
        }
        match &best {
            Some((b, f)) if s == *b => {
                tied |= crate::thoughts::project_name(f) != crate::thoughts::project_name(&folder);
                best = Some((s, folder));
            }
            Some((b, _)) if s < *b => {}
            _ => {
                tied = false;
                best = Some((s, folder));
            }
        }
    }
    best.filter(|_| !tied).map(|(_, f)| PathBuf::from(f))
}

fn git(dir: &Path, args: &[&str]) -> Option<String> {
    let mut child = friday_actions::safe_git::safe_git(dir, args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .ok()?;
    // Read while it runs (a full pipe would stall it), and give up after
    // three seconds: a huge repository mustn't hold an answer up.
    let mut stdout = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut out = String::new();
        std::io::Read::read_to_string(&mut stdout, &mut out).ok();
        out
    });
    let deadline = std::time::Instant::now() + Duration::from_secs(3);
    let ok = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status.success(),
            Ok(None) if std::time::Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(20))
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                break false;
            }
        }
    };
    let out = reader.join().ok()?;
    ok.then_some(out)
}

/// Branch, uncommitted files and the last commits, as `[memory]` lines.
pub fn facts(dir: &Path) -> Option<String> {
    // All three at once: a slow repository costs three seconds, not nine.
    let (branch, status, log) = std::thread::scope(|s| {
        let branch = s.spawn(|| git(dir, &["rev-parse", "--abbrev-ref", "HEAD"]));
        let status = s.spawn(|| git(dir, &["status", "--porcelain"]));
        let log = s.spawn(|| {
            git(
                dir,
                &[
                    "log",
                    "-5",
                    "--date=format:%Y-%m-%d %H:%M",
                    "--format=%ad %s",
                ],
            )
        });
        (
            branch.join().ok().flatten(),
            status.join().ok().flatten(),
            log.join().ok().flatten().unwrap_or_default(),
        )
    });
    let branch = branch?;
    let changed: Vec<&str> = status
        .as_deref()
        .unwrap_or_default()
        .lines()
        .filter(|l| !l.trim().is_empty())
        .collect();
    let mut out = format!(
        "{} (git): on branch {}; {}",
        crate::thoughts::project_name(&dir.to_string_lossy()),
        branch.trim(),
        match status {
            Some(_) => format!("{} file(s) not committed", changed.len()),
            None => "uncommitted files unknown (git status didn't answer)".to_string(),
        }
    );
    if !changed.is_empty() {
        let names: Vec<&str> = changed
            .iter()
            .take(10)
            .map(|l| l.get(3..).unwrap_or(l).trim())
            .collect();
        out.push_str(&format!(" ({})", names.join(", ")));
    }
    out.push('\n');
    if !log.trim().is_empty() {
        out.push_str("last commits:\n");
        out.push_str(log.trim_end());
        out.push('\n');
    }
    Some(out)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::process::Command;

    fn run(dir: &Path, args: &[&str]) {
        let ok = Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(args)
            .env("GIT_AUTHOR_NAME", "t")
            .env("GIT_AUTHOR_EMAIL", "t@example.com")
            .env("GIT_COMMITTER_NAME", "t")
            .env("GIT_COMMITTER_EMAIL", "t@example.com")
            .status()
            .unwrap()
            .success();
        assert!(ok, "git {args:?}");
    }

    #[test]
    fn a_named_project_is_found_and_git_says_where_it_stands() {
        let root = std::env::temp_dir().join(format!("friday-project-{}", uuid::Uuid::new_v4()));
        let repo = root.join("project-friday");
        std::fs::create_dir_all(&repo).unwrap();
        run(&repo, &["init", "-q", "-b", "main"]);
        std::fs::write(repo.join("a.rs"), "fn main() {}\n").unwrap();
        run(&repo, &["add", "a.rs"]);
        run(&repo, &["commit", "-q", "-m", "add the workspace module"]);
        std::fs::write(repo.join("b.rs"), "// wip\n").unwrap();

        let state = root.join("state");
        std::fs::create_dir_all(&state).unwrap();
        std::fs::write(
            state.join("answers.md"),
            format!(
                "<!-- friday answer -->\n# q\n\n_2026-11-20 10:05_\n\n_project: {}_\n\nA\n",
                repo.display()
            ),
        )
        .unwrap();
        let ws = root.join("workspaces");
        let found = resolve(&state, &ws, "let's continue building FRIDAY").unwrap();
        assert_eq!(found, repo);
        assert!(resolve(&state, &ws, "what's the weather").is_none());

        let text = facts(&found).unwrap();
        assert!(
            text.starts_with(
                "project-friday (git): on branch main; 1 file(s) not committed (b.rs)"
            ),
            "{text}"
        );
        assert!(text.contains("add the workspace module"), "{text}");
        assert!(facts(&root).is_none(), "not a repository");
    }

    #[test]
    fn a_wrong_guess_is_skipped_and_a_pin_fills_in() {
        let root = std::env::temp_dir().join(format!("friday-ctxpin-{}", uuid::Uuid::new_v4()));
        let state = root.join("state");
        std::fs::create_dir_all(&state).unwrap();
        std::fs::write(
            state.join("answers.md"),
            "<!-- friday answer -->\n# a\n\n_2026-11-20 10:00_\n\n_project: /c/project-friday_\n\nA\n",
        )
        .unwrap();
        let ws = root.join("ws");
        let now = chrono::Local::now().timestamp();
        assert!(resolve(&state, &ws, "continue FRIDAY").is_some());
        crate::context_card::mark_wrong(&state, "project:project-friday", now).unwrap();
        assert!(resolve(&state, &ws, "continue FRIDAY").is_none());
        assert_eq!(latest(&state, &ws, now), None);
        crate::context_card::pin(&state, Some("/c/site")).unwrap();
        assert_eq!(
            resolve(&state, &ws, "continue FRIDAY"),
            Some(PathBuf::from("/c/site"))
        );
    }

    #[test]
    fn friday_means_project_friday_not_friday_mobile() {
        let root = std::env::temp_dir().join(format!("friday-resolve-{}", uuid::Uuid::new_v4()));
        let state = root.join("state");
        std::fs::create_dir_all(&state).unwrap();
        std::fs::write(
            state.join("answers.md"),
            "<!-- friday answer -->\n# a\n\n_2026-11-20 10:00_\n\n_project: /c/project-friday_\n\nA\n\n---\n\n\
             <!-- friday answer -->\n# b\n\n_2026-11-20 11:00_\n\n_project: /c/friday-mobile_\n\nB\n\n---\n\n",
        )
        .unwrap();
        let ws = root.join("workspaces");
        let r = |goal: &str| resolve(&state, &ws, goal).map(|p| p.display().to_string());
        // friday-mobile is newer, but FRIDAY alone is all of project-friday's
        // distinctive words and only half of friday-mobile's.
        assert_eq!(
            r("let's continue building FRIDAY").as_deref(),
            Some("/c/project-friday")
        );
        assert_eq!(
            r("what's left on friday mobile").as_deref(),
            Some("/c/friday-mobile")
        );
        assert_eq!(r("open friday-mobile").as_deref(), Some("/c/friday-mobile"));
        assert_eq!(r("what's the weather"), None);
        assert_eq!(
            r("what did I do on Friday?"),
            None,
            "a day, not the project"
        );
        // Only the first line: what `friday ask` restored below doesn't count.
        assert_eq!(
            r("continue building FRIDAY\n\nFRIDAY just put back: foot in friday-mobile").as_deref(),
            Some("/c/project-friday")
        );
    }

    #[test]
    fn a_word_two_projects_share_names_neither() {
        let root = std::env::temp_dir().join(format!("friday-resolve-{}", uuid::Uuid::new_v4()));
        let state = root.join("state");
        std::fs::create_dir_all(&state).unwrap();
        let answer = |p: &str| {
            format!("<!-- friday answer -->\n# a\n\n_2026-11-20 10:00_\n\n_project: {p}_\n\nA\n\n---\n\n")
        };
        std::fs::write(
            state.join("answers.md"),
            [
                answer("/c/friday-mobile"),
                answer("/c/friday-desktop"),
                answer("/old/garden"),
                answer("/c/garden"),
            ]
            .concat(),
        )
        .unwrap();
        let ws = root.join("workspaces");
        let r = |goal: &str| resolve(&state, &ws, goal).map(|p| p.display().to_string());
        assert_eq!(r("where are we on FRIDAY"), None);
        assert_eq!(
            r("where are we on friday desktop").as_deref(),
            Some("/c/friday-desktop")
        );
        // One project seen in two places isn't two projects: the newest.
        assert_eq!(r("continue the garden").as_deref(), Some("/c/garden"));
        let _ = std::fs::remove_dir_all(&root);
    }
}
