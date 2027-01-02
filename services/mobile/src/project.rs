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

/// The git project a folder is in. A home folder kept in git (dotfiles) is not the
/// project of everything below it.
fn git_project(folder: &Path) -> Option<PathBuf> {
    git_project_under(folder, crate::reflex_sources::home_dir().as_deref())
}

fn git_project_under(folder: &Path, home: Option<&Path>) -> Option<PathBuf> {
    crate::workspace::git_top(&folder.to_string_lossy())
        .map(PathBuf::from)
        .filter(|top| Some(top.as_path()) != home)
}

/// The one known project a folder belongs to (checked at its git top first
/// so a subdirectory still matches the repository, then by exact path and,
/// outside git, by exact folder name or [`resolve`]). Returns `None` when unknown or ambiguous.
pub fn resolve_folder(state_dir: &Path, workspaces: &Path, folder: &Path) -> Option<PathBuf> {
    let now = chrono::Local::now().timestamp();
    let candidate = git_project(folder).unwrap_or_else(|| folder.to_path_buf());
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

    // A git project is that project, never one that only has its name: known once a
    // decision was saved for it, unknown otherwise.
    if candidate.join(".git").exists() {
        return cand_canon.filter(|c| {
            !corrected(state_dir, &c.to_string_lossy(), now)
                && crate::decisions::project_id(c)
                    .is_some_and(|id| crate::decisions::file_for(state_dir, &id).exists())
        });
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

struct GitCommit {
    ts: i64,
    date: String,
    subject: String,
}

struct GitState {
    branch: String,
    changed: Option<Vec<String>>,
    commits: Vec<GitCommit>,
}

enum GitProbe {
    NotARepo,
    Unreadable,
    Ready(GitState),
}

fn inspect_git(dir: &Path) -> GitProbe {
    let in_repo =
        crate::workspace::git_top(&dir.to_string_lossy()).is_some() || dir.join(".git").exists();
    // All three at once: a slow repository costs three seconds, not nine.
    let (branch, status, log) = std::thread::scope(|s| {
        let branch = s.spawn(|| {
            git(dir, &["rev-parse", "--abbrev-ref", "HEAD"])
                .or_else(|| git(dir, &["symbolic-ref", "--short", "HEAD"]))
        });
        let status = s.spawn(|| git(dir, &["status", "--porcelain"]));
        let log = s.spawn(|| {
            git(
                dir,
                &[
                    "log",
                    "-5",
                    "--date=format:%Y-%m-%d %H:%M",
                    "--format=%ct\t%ad\t%s",
                ],
            )
        });
        (
            branch.join().ok().flatten(),
            status.join().ok().flatten(),
            log.join().ok().flatten().unwrap_or_default(),
        )
    });
    let Some(branch) = branch else {
        return if in_repo {
            GitProbe::Unreadable
        } else {
            GitProbe::NotARepo
        };
    };
    let changed = status.map(|s| {
        s.lines()
            .filter(|l| !l.trim().is_empty())
            .map(String::from)
            .collect()
    });
    let commits = log
        .lines()
        .filter_map(|line| {
            let mut parts = line.splitn(3, '\t');
            let ts = parts.next()?.trim().parse::<i64>().ok()?;
            let date = parts.next()?.to_string();
            let subject = parts.next()?.to_string();
            Some(GitCommit { ts, date, subject })
        })
        .collect();
    GitProbe::Ready(GitState {
        branch: branch.trim().to_string(),
        changed,
        commits,
    })
}

fn changed_preview(changed: &[String]) -> String {
    let names: Vec<&str> = changed
        .iter()
        .take(10)
        .map(|l| l.get(3..).unwrap_or(l).trim())
        .collect();
    names.join(", ")
}

/// Branch, uncommitted files and the last commits, as `[memory]` lines.
pub fn facts(dir: &Path) -> Option<String> {
    let GitProbe::Ready(g) = inspect_git(dir) else {
        return None;
    };
    let mut out = format!(
        "{} (git): on branch {}; {}",
        crate::thoughts::project_name(&dir.to_string_lossy()),
        g.branch,
        match &g.changed {
            Some(changed) => format!("{} file(s) not committed", changed.len()),
            None => "uncommitted files unknown (git status didn't answer)".to_string(),
        }
    );
    if let Some(changed) = g.changed.as_deref().filter(|c| !c.is_empty()) {
        out.push_str(&format!(" ({})", changed_preview(changed)));
    }
    out.push('\n');
    if !g.commits.is_empty() {
        out.push_str("last commits:\n");
        for c in &g.commits {
            out.push_str(&format!("{} {}\n", c.date, c.subject));
        }
    }
    Some(out)
}

/// Anything older than 14 days is marked `stale`.
pub const STALE_AFTER_SECS: i64 = 14 * 86_400;

/// One fact line with its owning source, age in seconds, and staleness flag.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ViewFact {
    pub text: String,
    pub source: String,
    pub age_secs: i64,
    pub stale: bool,
}

impl ViewFact {
    fn new(text: impl Into<String>, source: impl Into<String>, age_secs: i64) -> Self {
        let age_secs = age_secs.max(0);
        Self {
            text: text.into(),
            source: source.into(),
            age_secs,
            stale: age_secs > STALE_AFTER_SECS,
        }
    }

    pub fn format_line(&self) -> String {
        let age = crate::decisions::format_age(self.age_secs);
        if self.stale {
            format!("{} [{}, {}, stale]", self.text, self.source, age)
        } else {
            format!("{} [{}, {}]", self.text, self.source, age)
        }
    }
}

/// One section of [`ProjectView`], separating facts, missing sources, and unreadable files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ViewSection {
    pub label: &'static str,
    pub facts: Vec<ViewFact>,
    pub missing: Vec<String>,
    pub unreadable: Vec<String>,
}

impl ViewSection {
    fn new(label: &'static str) -> Self {
        Self {
            label,
            facts: Vec::new(),
            missing: Vec::new(),
            unreadable: Vec::new(),
        }
    }

    fn render(&self, lines: &mut Vec<String>) {
        lines.push(format!("{}:", self.label));
        for f in &self.facts {
            lines.push(format!("  {}", f.format_line()));
        }
        for src in &self.unreadable {
            lines.push(format!("  (unreadable: {src})"));
        }
        for src in &self.missing {
            lines.push(format!("  (none recorded in {src})"));
        }
    }
}

/// Read-only "where did we stop?" view for a single resolved project folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectView {
    pub project_name: String,
    pub folder: PathBuf,
    pub code_state: ViewSection,
    pub workspaces: ViewSection,
    pub decisions: ViewSection,
    pub open_work: ViewSection,
    pub last_ask: ViewSection,
}

impl ProjectView {
    /// Formats the project view with `[source, age]` (and `stale`) on every fact line.
    pub fn render(&self) -> String {
        let mut lines = vec![format!(
            "Project: {} ({})",
            self.project_name,
            self.folder.display()
        )];
        for sec in [
            &self.code_state,
            &self.workspaces,
            &self.decisions,
            &self.open_work,
            &self.last_ask,
        ] {
            lines.push(String::new());
            sec.render(&mut lines);
        }
        lines.join("\n")
    }
}

/// Resolves `--project <folder>` (or `cwd` when omitted) using the same rules
/// as `friday decisions`: path/name matching via `project.rs`, erroring when ambiguous.
pub fn resolve_arg(
    state_dir: &Path,
    workspaces: &Path,
    cwd: &Path,
    project_arg: Option<&str>,
) -> Result<PathBuf, String> {
    match project_arg.map(str::trim) {
        Some("") => Err("Project folder cannot be empty.".into()),
        Some(arg) => {
            let p = Path::new(arg);
            if arg.contains('/') || arg.contains('\\') || p.exists() {
                let abs = if p.is_absolute() {
                    p.to_path_buf()
                } else {
                    cwd.join(p)
                };
                let norm = std::fs::canonicalize(&abs).unwrap_or(abs);
                if crate::decisions::project_id(&norm).is_none() {
                    return Err(format!(
                        "Cannot derive a project id from '{}'.",
                        norm.display()
                    ));
                }
                Ok(norm)
            } else {
                resolve(state_dir, workspaces, arg).ok_or_else(|| {
                    format!(
                        "Could not resolve project '{arg}' unambiguously; pass a folder path with --project <folder>."
                    )
                })
            }
        }
        None => resolve_folder(state_dir, workspaces, cwd)
            .or_else(|| git_project(cwd).map(|p| std::fs::canonicalize(&p).unwrap_or(p)))
            .ok_or_else(|| {
                format!(
                    "Could not resolve a project unambiguously for '{}'; pass --project <folder>.",
                    cwd.display()
                )
            }),
    }
}

fn normalize_lexical(p: &Path) -> PathBuf {
    p.components().collect()
}

fn same_folder(a: &Path, b: &Path) -> bool {
    if normalize_lexical(a) == normalize_lexical(b) {
        return true;
    }
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(ca), Ok(cb)) => ca == cb,
        _ => false,
    }
}

fn expand_home(p: &str) -> PathBuf {
    match p.strip_prefix("~/") {
        Some(rest) => {
            let home = std::env::var("HOME")
                .or_else(|_| std::env::var("USERPROFILE"))
                .unwrap_or_default();
            Path::new(&home).join(rest)
        }
        None => PathBuf::from(p),
    }
}

fn path_inside(child: &Path, parent: &Path) -> bool {
    if normalize_lexical(child).starts_with(normalize_lexical(parent)) {
        return true;
    }
    match (std::fs::canonicalize(child), std::fs::canonicalize(parent)) {
        (Ok(cc), Ok(cp)) => cc.starts_with(cp),
        _ => false,
    }
}

fn clean_line(s: &str) -> String {
    let one: String = s.split_whitespace().collect::<Vec<_>>().join(" ");
    friday_goal_execution::mask_secrets(&one).0
}

struct AnswerAsk {
    ts: i64,
    goal: String,
    project: Option<String>,
}

fn parse_answer_blocks(raw: &str) -> (Vec<AnswerAsk>, bool) {
    use chrono::{Local, NaiveDateTime, TimeZone};
    let mut out = Vec::new();
    let mut valid_blocks = false;
    for block in raw.split("<!-- friday answer -->").skip(1) {
        let mut lines = block.lines().map(str::trim).filter(|l| !l.is_empty());
        let Some(goal) = lines.next().and_then(|l| l.strip_prefix("# ")) else {
            continue;
        };
        let Some(ts) = lines
            .next()
            .and_then(|l| l.strip_prefix('_')?.strip_suffix('_'))
            .and_then(|d| NaiveDateTime::parse_from_str(d, "%Y-%m-%d %H:%M").ok())
            .and_then(|d| Local.from_local_datetime(&d).earliest())
            .map(|d| d.timestamp())
        else {
            continue;
        };
        valid_blocks = true;
        let project = lines.find_map(|l| {
            l.strip_prefix("_project: ")
                .and_then(|p| p.strip_suffix('_'))
                .map(String::from)
        });
        out.push(AnswerAsk {
            ts,
            goal: goal.to_string(),
            project,
        });
    }
    (out, valid_blocks)
}

/// Pure read-only view of one project's state ("where did we stop?").
pub fn view(state_dir: &Path, workspaces: &Path, folder: &Path, now: i64) -> ProjectView {
    let project_name = crate::thoughts::project_name(&folder.to_string_lossy()).to_string();

    // 1. Code state (git)
    let mut code_state = ViewSection::new("Code state");
    match inspect_git(folder) {
        GitProbe::NotARepo => code_state.missing.push("git".into()),
        GitProbe::Unreadable => code_state.unreadable.push("git".into()),
        GitProbe::Ready(g) => {
            let last_commit_age = g.commits.first().map_or(0, |c| (now - c.ts).max(0));
            let (status_text, status_age) = match &g.changed {
                Some(changed) if !changed.is_empty() => (
                    format!(
                        "branch {}; {} file(s) not committed ({})",
                        g.branch,
                        changed.len(),
                        changed_preview(changed)
                    ),
                    0,
                ),
                Some(_) => (
                    format!("branch {}; working tree clean", g.branch),
                    last_commit_age,
                ),
                None => (
                    format!(
                        "branch {}; uncommitted files unknown (git status didn't answer)",
                        g.branch
                    ),
                    last_commit_age,
                ),
            };
            code_state
                .facts
                .push(ViewFact::new(status_text, "git", status_age));
            for c in g.commits {
                code_state.facts.push(ViewFact::new(
                    format!("commit {} {}", c.date, clean_line(&c.subject)),
                    "git",
                    (now - c.ts).max(0),
                ));
            }
        }
    }

    // 2. Saved workspaces (workspaces/<name>.json)
    let mut ws_section = ViewSection::new("Workspaces");
    for entry in crate::workspace::list_entries(workspaces) {
        let source = format!("workspaces/{}", entry.file_name);
        match entry.saved {
            Err(()) => ws_section.unreadable.push(source),
            Ok(saved) => {
                if saved
                    .project
                    .as_deref()
                    .is_some_and(|p| same_folder(Path::new(p), folder))
                {
                    let age = entry
                        .mtime
                        .map(|m| (now - m).max(0))
                        .unwrap_or_else(|| (now - saved.saved).max(0));
                    ws_section.facts.push(ViewFact::new(
                        format!(
                            "workspace \"{}\" ({} window(s))",
                            saved.name,
                            saved.windows.len()
                        ),
                        source,
                        age,
                    ));
                }
            }
        }
    }
    if ws_section.facts.is_empty() && ws_section.unreadable.is_empty() {
        ws_section.missing.push("workspaces".into());
    }

    // 3. Active decisions (decisions journal)
    let mut dec_section = ViewSection::new("Decisions");
    match crate::decisions::project_id(folder) {
        None => dec_section.missing.push("decisions journal".into()),
        Some(pid) => match crate::decisions::active_for_view(state_dir, &pid, now) {
            Ok(list) if list.is_empty() => dec_section.missing.push("decisions journal".into()),
            Ok(list) => {
                for d in list {
                    dec_section.facts.push(ViewFact::new(
                        format!("{}: {} ({})", d.id, d.text, d.provenance),
                        "decisions journal",
                        d.age_secs,
                    ));
                }
            }
            Err(_) => dec_section.unreadable.push("decisions journal".into()),
        },
    }

    // 4. Open work (agents/<id>.json + standing.json), excluding finished ones
    let mut open_work = ViewSection::new("Open work");
    let mut agent_facts: Vec<(i64, ViewFact)> = Vec::new();
    let mut had_unreadable_agent = false;
    for entry in crate::agent_runs::list_entries(&state_dir.join("agents")) {
        let source = format!("agents/{}", entry.file_name);
        match entry.run {
            Err(()) => {
                had_unreadable_agent = true;
                open_work.unreadable.push(source);
            }
            Ok(run) => {
                use crate::agent_runs::Status;
                if !same_folder(&run.folder, folder) {
                    continue;
                }
                let status = match run.status {
                    Status::Queued => "queued",
                    Status::Running => "running",
                    Status::WaitingForYou => "waiting for you",
                    Status::Failed
                        if run.summary.starts_with("FRIDAY restarted")
                            && !run.summary.contains("goes on in the same session as run ") =>
                    {
                        "interrupted by restart"
                    }
                    Status::Done | Status::Failed => continue,
                };
                let pending_note = run
                    .pending
                    .as_ref()
                    .map(|p| format!(" -> {}", clean_line(&p.step)))
                    .unwrap_or_default();
                let text = format!(
                    "{} {} ({status}) \"{}\"{pending_note}",
                    run.agent.name(),
                    run.id,
                    clean_line(&run.request)
                );
                agent_facts.push((
                    run.started,
                    ViewFact::new(text, source, (now - run.started).max(0)),
                ));
            }
        }
    }
    agent_facts.sort_by_key(|(started, _)| std::cmp::Reverse(*started));
    let has_agent_facts = !agent_facts.is_empty();
    for (_, f) in agent_facts {
        open_work.facts.push(f);
    }
    if !has_agent_facts && !had_unreadable_agent {
        open_work.missing.push("agents".into());
    }

    let standing_path = state_dir.join("standing.json");
    if !standing_path.exists() {
        open_work.missing.push("standing.json".into());
    } else {
        match std::fs::read(&standing_path)
            .ok()
            .and_then(|b| serde_json::from_slice::<crate::standing::Store>(&b).ok())
        {
            None => open_work.unreadable.push("standing.json".into()),
            Some(store) => {
                let mut matched_standing = false;
                for t in &store.tasks {
                    let expired = t
                        .mission
                        .as_ref()
                        .is_some_and(|m| m.until.is_some_and(|u| u <= now));
                    let once_done = matches!(
                        t.trigger,
                        crate::standing::Trigger::Once { at } if at <= now && t.last_run.is_some()
                    );
                    if t.paused || expired || once_done {
                        continue;
                    }
                    let folder_match = t.mission.as_ref().is_some_and(|m| {
                        m.folders
                            .iter()
                            .any(|f| same_folder(&expand_home(f), folder))
                    }) || matches!(
                        &t.trigger,
                        crate::standing::Trigger::FileChanged { path }
                            if path_inside(&expand_home(path), folder)
                    );
                    if !folder_match {
                        continue;
                    }
                    matched_standing = true;
                    let kind = if t.mission.is_some() {
                        "mission"
                    } else {
                        "task"
                    };
                    open_work.facts.push(ViewFact::new(
                        format!(
                            "{} ({kind}): \"{}\" ({})",
                            t.id,
                            clean_line(&t.goal),
                            t.trigger.describe()
                        ),
                        "standing.json",
                        (now - t.created).max(0),
                    ));
                }
                if !matched_standing {
                    open_work.missing.push("standing.json".into());
                }
            }
        }
    }

    // 5. Last ask made in this folder (answers.md)
    let mut last_ask = ViewSection::new("Last ask");
    let answers_path = state_dir.join("answers.md");
    if !answers_path.exists() {
        last_ask.missing.push("answers.md".into());
    } else {
        match std::fs::read_to_string(&answers_path) {
            Err(_) => last_ask.unreadable.push("answers.md".into()),
            Ok(raw) => {
                let (asks, valid_blocks) = parse_answer_blocks(&raw);
                if !raw.trim().is_empty() && !valid_blocks {
                    last_ask.unreadable.push("answers.md".into());
                } else if let Some(last) = asks.into_iter().rfind(|a| {
                    a.project
                        .as_deref()
                        .is_some_and(|p| same_folder(Path::new(p), folder))
                }) {
                    last_ask.facts.push(ViewFact::new(
                        format!("last ask: \"{}\"", clean_line(&last.goal)),
                        "answers.md",
                        (now - last.ts).max(0),
                    ));
                } else {
                    last_ask.missing.push("answers.md".into());
                }
            }
        }
    }

    ProjectView {
        project_name,
        folder: folder.to_path_buf(),
        code_state,
        workspaces: ws_section,
        decisions: dec_section,
        open_work,
        last_ask,
    }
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

    /// The project you are in is that one: known to FRIDAY or not, and never
    /// another project whose folder has the same name.
    #[test]
    fn inside_a_git_project_that_project_is_meant() {
        let root = std::env::temp_dir().join(format!("friday-in-{}", uuid::Uuid::new_v4()));
        let (state, ws) = (root.join("state"), root.join("ws"));
        let (a, b) = (root.join("a/site"), root.join("b/site"));
        for d in [&state, &ws, &a, &b.join("src")] {
            std::fs::create_dir_all(d).unwrap();
        }
        run(&a, &["init", "-q"]);
        run(&b, &["init", "-q"]);
        let b = std::fs::canonicalize(&b).unwrap();
        assert_eq!(resolve_arg(&state, &ws, &b.join("src"), None).unwrap(), b);

        // FRIDAY knows a/site only.
        let known = format!("# ask\n\n_project: {}_\n\nanswer\n", a.display());
        std::fs::write(state.join("answers.md"), known).unwrap();
        assert!(resolve_folder(&state, &ws, &a).is_some());
        assert_eq!(resolve_folder(&state, &ws, &b), None);
        assert_eq!(resolve_arg(&state, &ws, &b, None).unwrap(), b);

        // A saved decision makes it a known one, so asks from it use that.
        let id = crate::decisions::project_id(&b).unwrap();
        let journal = crate::decisions::file_for(&state, &id);
        std::fs::create_dir_all(journal.parent().unwrap()).unwrap();
        std::fs::write(&journal, "").unwrap();
        assert_eq!(resolve_folder(&state, &ws, &b.join("src")), Some(b.clone()));

        // Reached through a link, it is the same project.
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&b, root.join("link")).unwrap();
            assert_eq!(
                resolve_arg(&state, &ws, &root.join("link"), None).unwrap(),
                b
            );
        }
        // A home folder kept in git is not the project of what is in it.
        assert_eq!(git_project_under(&b.join("src"), Some(&b)), None);
        // Marked wrong by the person: a question no longer takes it.
        let now = chrono::Local::now().timestamp();
        crate::context_card::mark_wrong(&state, "project:site", now).unwrap();
        assert_eq!(resolve_folder(&state, &ws, &b), None);
        let _ = std::fs::remove_dir_all(&root);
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

    #[test]
    fn project_view_does_not_mix_similar_project_names() {
        let root = std::env::temp_dir().join(format!("friday-pview-mix-{}", uuid::Uuid::new_v4()));
        let state = root.join("state");
        let ws = root.join("workspaces");
        let agents = state.join("agents");
        let proj_a = root.join("project-friday");
        let proj_b = root.join("project-friday-docs");
        std::fs::create_dir_all(&agents).unwrap();
        std::fs::create_dir_all(&ws).unwrap();
        std::fs::create_dir_all(&proj_a).unwrap();
        std::fs::create_dir_all(&proj_b).unwrap();

        let now = chrono::Local::now().timestamp();
        let older = now - 3_600;
        let ts_str = chrono::DateTime::from_timestamp(older, 0)
            .unwrap()
            .with_timezone(&chrono::Local)
            .format("%Y-%m-%d %H:%M")
            .to_string();

        crate::workspace::save(
            &ws,
            &crate::workspace::Saved {
                name: "friday".into(),
                saved: older,
                project: Some(proj_a.to_string_lossy().into_owned()),
                windows: vec![],
            },
        )
        .unwrap();
        crate::workspace::save(
            &ws,
            &crate::workspace::Saved {
                name: "friday-docs".into(),
                saved: older,
                project: Some(proj_b.to_string_lossy().into_owned()),
                windows: vec![],
            },
        )
        .unwrap();

        let pid_a = crate::decisions::project_id(&proj_a).unwrap();
        let pid_b = crate::decisions::project_id(&proj_b).unwrap();
        crate::decisions::remember_if_enabled(
            &state,
            &pid_a,
            "Keep core Rust",
            None,
            None,
            older,
            true,
        )
        .unwrap();
        crate::decisions::remember_if_enabled(
            &state,
            &pid_b,
            "Keep docs Markdown",
            None,
            None,
            older,
            true,
        )
        .unwrap();

        std::fs::write(
            agents.join("r-a.json"),
            serde_json::json!({
                "id": "r-a",
                "agent": "opencode",
                "folder": proj_a,
                "request": "fix core tests",
                "task": "fix core tests",
                "status": "running",
                "started": older
            })
            .to_string(),
        )
        .unwrap();
        std::fs::write(
            agents.join("r-b.json"),
            serde_json::json!({
                "id": "r-b",
                "agent": "opencode",
                "folder": proj_b,
                "request": "rewrite docs readme",
                "task": "rewrite docs readme",
                "status": "running",
                "started": older
            })
            .to_string(),
        )
        .unwrap();

        std::fs::write(
            state.join("standing.json"),
            serde_json::json!({
                "tasks": [
                    {
                        "id": "m-a",
                        "goal": "watch core build",
                        "trigger": {"kind": "every", "minutes": 60},
                        "paused": false,
                        "created": older,
                        "mission": {"folders": [proj_a]}
                    },
                    {
                        "id": "m-b",
                        "goal": "watch docs links",
                        "trigger": {"kind": "every", "minutes": 60},
                        "paused": false,
                        "created": older,
                        "mission": {"folders": [proj_b]}
                    }
                ]
            })
            .to_string(),
        )
        .unwrap();

        std::fs::write(
            state.join("answers.md"),
            format!(
                "<!-- friday answer -->\n# core question\n\n_{ts_str}_\n\n_project: {}_\n\nA\n\n---\n\n\
                 <!-- friday answer -->\n# docs question\n\n_{ts_str}_\n\n_project: {}_\n\nB\n\n---\n\n",
                proj_a.display(),
                proj_b.display()
            ),
        )
        .unwrap();

        let pv = view(&state, &ws, &proj_a, now);
        let text = pv.render();
        assert!(text.contains("workspace \"friday\""), "{text}");
        assert!(!text.contains("friday-docs"), "{text}");
        assert!(text.contains("Keep core Rust"), "{text}");
        assert!(!text.contains("Keep docs Markdown"), "{text}");
        assert!(text.contains("fix core tests"), "{text}");
        assert!(!text.contains("rewrite docs readme"), "{text}");
        assert!(text.contains("watch core build"), "{text}");
        assert!(!text.contains("watch docs links"), "{text}");
        assert!(text.contains("core question"), "{text}");
        assert!(!text.contains("docs question"), "{text}");

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn project_view_excludes_finished_runs_and_missions() {
        let root = std::env::temp_dir().join(format!("friday-pview-fin-{}", uuid::Uuid::new_v4()));
        let state = root.join("state");
        let ws = root.join("workspaces");
        let agents = state.join("agents");
        let proj = root.join("atlas");
        std::fs::create_dir_all(&agents).unwrap();
        std::fs::create_dir_all(&ws).unwrap();
        std::fs::create_dir_all(&proj).unwrap();

        let now = 2_000_000;
        let write_run = |id: &str, status: &str, req: &str| {
            std::fs::write(
                agents.join(format!("{id}.json")),
                serde_json::json!({
                    "id": id,
                    "agent": "opencode",
                    "folder": proj,
                    "request": req,
                    "task": req,
                    "status": status,
                    "started": now - 120,
                    "ended": (status == "done" || status == "failed").then_some(now - 60)
                })
                .to_string(),
            )
            .unwrap();
        };
        write_run("r1", "running", "active run");
        write_run("r2", "waiting_for_you", "waiting run");
        write_run("r3", "done", "finished run");
        write_run("r4", "failed", "failed run");
        std::fs::write(
            agents.join("r5.json"),
            serde_json::json!({
                "id": "r5",
                "agent": "opencode",
                "folder": proj,
                "request": "interrupted run",
                "task": "interrupted run",
                "status": "failed",
                "started": now - 120,
                "ended": now - 60,
                "summary": "FRIDAY restarted while this ran, and it couldn't go on (no session to continue); ask again."
            })
            .to_string(),
        )
        .unwrap();

        std::fs::write(
            state.join("standing.json"),
            serde_json::json!({
                "tasks": [
                    {
                        "id": "t1",
                        "goal": "open mission",
                        "trigger": {"kind": "every", "minutes": 60},
                        "paused": false,
                        "created": now - 300,
                        "mission": {"folders": [proj], "until": now + 3600}
                    },
                    {
                        "id": "t2",
                        "goal": "paused mission",
                        "trigger": {"kind": "every", "minutes": 60},
                        "paused": true,
                        "created": now - 300,
                        "mission": {"folders": [proj]}
                    },
                    {
                        "id": "t3",
                        "goal": "expired mission",
                        "trigger": {"kind": "every", "minutes": 60},
                        "paused": false,
                        "created": now - 300,
                        "mission": {"folders": [proj], "until": now - 10}
                    }
                ]
            })
            .to_string(),
        )
        .unwrap();

        let pv = view(&state, &ws, &proj, now);
        let text = pv.render();
        assert!(text.contains("\"active run\" [agents/r1.json,"), "{text}");
        assert!(text.contains("\"waiting run\" [agents/r2.json,"), "{text}");
        assert!(
            text.contains("(interrupted by restart) \"interrupted run\" [agents/r5.json,"),
            "{text}"
        );
        assert!(!text.contains("finished run"), "{text}");
        assert!(!text.contains("failed run"), "{text}");
        assert!(text.contains("open mission"), "{text}");
        assert!(!text.contains("paused mission"), "{text}");
        assert!(!text.contains("expired mission"), "{text}");

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn project_view_reports_unreadable_workspace_and_other_files() {
        let root = std::env::temp_dir().join(format!("friday-pview-bad-{}", uuid::Uuid::new_v4()));
        let state = root.join("state");
        let ws = root.join("workspaces");
        let proj = root.join("atlas");
        std::fs::create_dir_all(&state).unwrap();
        std::fs::create_dir_all(&ws).unwrap();
        std::fs::create_dir_all(&proj).unwrap();

        std::fs::write(ws.join("broken.json"), "{not valid json").unwrap();
        std::fs::write(state.join("standing.json"), "not json").unwrap();

        let pv = view(&state, &ws, &proj, 1_000_000);
        assert_eq!(pv.workspaces.unreadable, vec!["workspaces/broken.json"]);
        assert_eq!(pv.open_work.unreadable, vec!["standing.json"]);
        let text = pv.render();
        assert!(
            text.contains("(unreadable: workspaces/broken.json)"),
            "{text}"
        );
        assert!(text.contains("(unreadable: standing.json)"), "{text}");

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn project_view_reports_missing_sources() {
        let root = std::env::temp_dir().join(format!("friday-pview-miss-{}", uuid::Uuid::new_v4()));
        let state = root.join("state");
        let ws = root.join("workspaces");
        let proj = root.join("plain-folder");
        std::fs::create_dir_all(&state).unwrap();
        std::fs::create_dir_all(&ws).unwrap();
        std::fs::create_dir_all(&proj).unwrap();

        let pv = view(&state, &ws, &proj, 1_000_000);
        let text = pv.render();
        assert!(text.contains("(none recorded in git)"), "{text}");
        assert!(text.contains("(none recorded in workspaces)"), "{text}");
        assert!(
            text.contains("(none recorded in decisions journal)"),
            "{text}"
        );
        assert!(text.contains("(none recorded in agents)"), "{text}");
        assert!(text.contains("(none recorded in standing.json)"), "{text}");
        assert!(text.contains("(none recorded in answers.md)"), "{text}");

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn project_view_marks_stale_facts_older_than_14_days() {
        let root =
            std::env::temp_dir().join(format!("friday-pview-stale-{}", uuid::Uuid::new_v4()));
        let state = root.join("state");
        let ws = root.join("workspaces");
        let proj = root.join("atlas");
        std::fs::create_dir_all(&state).unwrap();
        std::fs::create_dir_all(&ws).unwrap();
        std::fs::create_dir_all(&proj).unwrap();

        run(&proj, &["init", "-q", "-b", "main"]);
        std::fs::write(proj.join("lib.rs"), "pub fn ok() {}\n").unwrap();
        run(&proj, &["add", "lib.rs"]);
        run(&proj, &["commit", "-q", "-m", "initial commit"]);

        let now = chrono::Local::now().timestamp();
        let stale_ts = now - (15 * 86_400);
        let fresh_ts = now - 3_600;
        let pid = crate::decisions::project_id(&proj).unwrap();
        crate::decisions::remember_if_enabled(
            &state,
            &pid,
            "Old architecture choice",
            None,
            None,
            stale_ts,
            true,
        )
        .unwrap();
        crate::decisions::remember_if_enabled(
            &state,
            &pid,
            "Recent testing choice",
            None,
            None,
            fresh_ts,
            true,
        )
        .unwrap();

        let pv = view(&state, &ws, &proj, now);
        assert!(pv.code_state.facts.len() >= 2);
        assert!(!pv.code_state.facts[0].stale);
        assert_eq!(pv.decisions.facts.len(), 2);
        assert!(pv.decisions.facts[0].stale);
        assert!(!pv.decisions.facts[1].stale);
        let text = pv.render();
        assert!(
            text.contains("branch main; working tree clean [git, just now]"),
            "{text}"
        );
        assert!(text.contains("initial commit [git, just now]"), "{text}");
        assert!(
            text.contains("Old architecture choice (manual) [decisions journal, 15d ago, stale]"),
            "{text}"
        );
        assert!(
            text.contains("Recent testing choice (manual) [decisions journal, 1h ago]"),
            "{text}"
        );

        let _ = std::fs::remove_dir_all(&root);
    }
}
