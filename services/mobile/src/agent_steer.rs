//! Steering and taking over a coding-agent run (autonomy.md AW-13, AW-9).
//!
//! Beside a run's `agents/<id>.json` live a few small files:
//! - `<id>.notes.jsonl`: notes the person left (`friday agents say`), each
//!   queued until the next turn boundary, then applied with a timestamp.
//! - `<id>.hold`: the person asked to take the run over; the daemon pauses at
//!   its next step, writes `<id>.held` (the commit it paused at) and waits.
//! - `<id>.release`: the person handed the run back; the daemon sends the
//!   agent what changed in its folder since the pause.

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::agent_runs::{git, list, Run, Status};

/// One note for a run.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Note {
    pub text: String,
    pub queued: i64,
    #[serde(default)]
    pub applied: Option<i64>,
}

fn file(dir: &Path, id: &str, ext: &str) -> PathBuf {
    dir.join(format!("{id}.{ext}"))
}

fn run_of(dir: &Path, id: &str) -> Result<Run, String> {
    let ok = id.starts_with('r') && id.len() > 1 && id[1..].chars().all(|c| c.is_ascii_hexdigit());
    if !ok {
        return Err("usage: friday agents <say|notes|take|give-back> <id> ...".into());
    }
    list(dir)
        .into_iter()
        .find(|r| r.id == id)
        .ok_or_else(|| format!("No run {id} (ids are in: friday agents)"))
}

fn live(run: &Run) -> bool {
    matches!(
        run.status,
        Status::Running | Status::Queued | Status::WaitingForYou
    )
}

pub fn notes(dir: &Path, id: &str) -> Vec<Note> {
    std::fs::read_to_string(file(dir, id, "notes.jsonl"))
        .unwrap_or_default()
        .lines()
        .filter_map(|l| serde_json::from_str(l).ok())
        .collect()
}

fn save_notes(dir: &Path, id: &str, all: &[Note]) -> Result<(), String> {
    let body: String = all
        .iter()
        .filter_map(|n| serde_json::to_string(n).ok())
        .map(|l| l + "\n")
        .collect();
    let tmp = file(dir, id, "notes.tmp");
    std::fs::write(&tmp, body).map_err(|e| e.to_string())?;
    std::fs::rename(tmp, file(dir, id, "notes.jsonl")).map_err(|e| e.to_string())
}

/// Queues a note for a run that is still going.
pub fn say(dir: &Path, id: &str, text: &str, now: i64) -> Result<String, String> {
    let run = run_of(dir, id)?;
    let text = text.trim();
    if text.is_empty() {
        return Err("usage: friday agents say <id> \"your note\"".into());
    }
    if !live(&run) {
        return Err(format!(
            "Run {id} has ended; start a follow-up with friday ask instead."
        ));
    }
    let mut all = notes(dir, id);
    all.push(Note {
        text: text.chars().take(2000).collect(),
        queued: now,
        applied: None,
    });
    save_notes(dir, id, &all)?;
    let mut said = format!("Queued your note for run {id}: it reaches the agent when its current turn ends (friday agents notes {id}).");
    if run.agent == crate::agent_runs::Agent::Claude {
        said.push_str(
            "\nClaude Code runs can't take a note mid-run yet: it stays queued and is not applied.",
        );
    }
    Ok(said)
}

/// Each note as queued or applied.
pub fn show_notes(dir: &Path, id: &str) -> Result<String, String> {
    run_of(dir, id)?;
    let all = notes(dir, id);
    if all.is_empty() {
        return Ok(format!(
            "No notes for run {id}. Leave one: friday agents say {id} \"...\""
        ));
    }
    Ok(all
        .iter()
        .map(|n| match n.applied {
            Some(t) => format!("applied at {t}: {}", n.text),
            None => format!("queued: {}", n.text),
        })
        .collect::<Vec<_>>()
        .join("\n"))
}

/// Marks every queued note applied and gives their text, or `None` when
/// there are none.
pub fn apply_queued(dir: &Path, id: &str, now: i64) -> Option<String> {
    let mut all = notes(dir, id);
    let texts: Vec<String> = all
        .iter()
        .filter(|n| n.applied.is_none())
        .map(|n| n.text.clone())
        .collect();
    if texts.is_empty() {
        return None;
    }
    for n in all.iter_mut().filter(|n| n.applied.is_none()) {
        n.applied = Some(now);
    }
    save_notes(dir, id, &all).ok()?;
    Some(format!(
        "The person added a note while you worked. Take it into account and carry on:\n{}",
        texts.join("\n")
    ))
}

/// Where a run is in a take-over.
#[derive(Debug, Clone, PartialEq)]
pub enum Hold {
    None,
    /// Asked for; the run hasn't reached a step to pause at yet.
    Requested,
    /// Paused at this commit (empty outside git).
    Held(String),
}

pub fn hold_state(dir: &Path, id: &str) -> Hold {
    if let Ok(c) = std::fs::read_to_string(file(dir, id, "held")) {
        Hold::Held(c.trim().to_string())
    } else if file(dir, id, "hold").exists() {
        Hold::Requested
    } else {
        Hold::None
    }
}

/// Asks a run to pause at its next step; says where its folder is.
pub fn take(dir: &Path, id: &str) -> Result<String, String> {
    let run = run_of(dir, id)?;
    if !live(&run) {
        return Err(format!(
            "Run {id} has ended: nothing to take over (friday agents open {id} opens its folder)."
        ));
    }
    if hold_state(dir, id) != Hold::None {
        return Err(format!(
            "Run {id} is already held: friday agents give-back {id}"
        ));
    }
    std::fs::write(file(dir, id, "hold"), "").map_err(|e| e.to_string())?;
    let wd = run.workdir();
    let branch = git(wd, &["rev-parse", "--abbrev-ref", "HEAD"]).unwrap_or_default();
    Ok(format!(
        "Run {id} will pause at its next step, not mid-write (friday agents show {id}).\nFolder: {}\nBranch: {}\nWhen you are done: friday agents give-back {id}",
        wd.display(),
        if branch.is_empty() { "(not a git folder)" } else { &branch }
    ))
}

/// Hands a held run back. Refuses while the folder has uncommitted edits
/// unless `yes`: one writer at a time.
pub fn give_back(dir: &Path, id: &str, yes: bool) -> Result<String, String> {
    let run = run_of(dir, id)?;
    match hold_state(dir, id) {
        Hold::None => Err(format!("Run {id} isn't held.")),
        Hold::Requested => {
            let _ = std::fs::remove_file(file(dir, id, "hold"));
            Ok(format!("Run {id} hadn't paused yet; it carries on."))
        }
        Hold::Held(_) => {
            let dirty = git(run.workdir(), &["status", "--porcelain"]).unwrap_or_default();
            if !yes && !dirty.is_empty() {
                return Err(format!(
                    "{} has uncommitted edits. Commit them, then: friday agents give-back {id}  (or add --yes to hand them over as they are)",
                    run.workdir().display()
                ));
            }
            std::fs::write(file(dir, id, "release"), "").map_err(|e| e.to_string())?;
            Ok(format!(
                "Handed run {id} back: it gets told what changed since it paused."
            ))
        }
    }
}

/// The daemon, at a step: pauses if the person asked, until they give the
/// run back. Gives the agent's next prompt (what changed in its folder).
pub async fn pause_if_held(dir: &Path, id: &str, workdir: &Path, poll: Duration) -> Option<String> {
    if hold_state(dir, id) != Hold::Requested {
        return None;
    }
    let commit = git(workdir, &["rev-parse", "HEAD"]).unwrap_or_default();
    std::fs::write(file(dir, id, "held"), &commit).ok()?;
    let _ = std::fs::remove_file(file(dir, id, "hold"));
    while !file(dir, id, "release").exists() {
        tokio::time::sleep(poll).await;
    }
    let _ = std::fs::remove_file(file(dir, id, "release"));
    let _ = std::fs::remove_file(file(dir, id, "held"));
    let diff = if commit.is_empty() {
        String::new()
    } else {
        git(workdir, &["diff", &commit]).unwrap_or_default()
    };
    let diff: String = diff.chars().take(6000).collect();
    Some(if diff.is_empty() {
        "The person took over for a while and handed the work back. Nothing in the folder changed; carry on.".to_string()
    } else {
        format!("The person took over for a while and handed the work back. Since you paused, the folder changed like this; re-read those files before you carry on:\n{diff}")
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent_runs::{read_lines, Agent, Driver, Recorder};
    use tokio::io::{duplex, AsyncBufReadExt, AsyncWriteExt, BufReader};

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("friday-steer-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn run(dir: &Path, folder: &Path, status: Status, agent: Agent) -> Recorder {
        Recorder::new(
            dir,
            Run {
                id: "rabc1".into(),
                agent,
                folder: folder.to_path_buf(),
                request: "x".into(),
                task: "Do x.".into(),
                status,
                started: 1,
                ended: None,
                pending: None,
                summary: String::new(),
                approved_by_friday: 0,
                approved_by_you: 0,
                rejected: 0,
                session: None,
                follows: None,
                worktree: None,
                compared: None,
                verified_check: None,
            },
        )
        .unwrap()
    }

    #[test]
    fn a_note_is_queued_then_applied_once() {
        let d = tmp("notes");
        run(&d, &d, Status::Running, Agent::Opencode);
        assert!(say(&d, "rabc1", "  ", 5).is_err());
        say(&d, "rabc1", "use tabs", 5).unwrap();
        assert!(show_notes(&d, "rabc1")
            .unwrap()
            .contains("queued: use tabs"));
        let prompt = apply_queued(&d, "rabc1", 9).unwrap();
        assert!(prompt.contains("use tabs"));
        assert!(show_notes(&d, "rabc1")
            .unwrap()
            .contains("applied at 9: use tabs"));
        assert_eq!(apply_queued(&d, "rabc1", 10), None);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn notes_need_a_live_run_and_claude_says_it_cannot() {
        let d = tmp("ended");
        run(&d, &d, Status::Done, Agent::Opencode);
        assert!(say(&d, "rabc1", "hi", 1).unwrap_err().contains("ended"));
        assert!(say(&d, "nope", "hi", 1).is_err());
        let d2 = tmp("claude");
        run(&d2, &d2, Status::Running, Agent::Claude);
        assert!(say(&d2, "rabc1", "hi", 1).unwrap().contains("stays queued"));
        let _ = std::fs::remove_dir_all(&d);
        let _ = std::fs::remove_dir_all(&d2);
    }

    #[test]
    fn take_and_give_back_move_through_their_states() {
        let d = tmp("hold");
        run(&d, &d, Status::Running, Agent::Opencode);
        assert!(give_back(&d, "rabc1", false)
            .unwrap_err()
            .contains("isn't held"));
        assert!(take(&d, "rabc1").unwrap().contains("Folder:"));
        assert_eq!(hold_state(&d, "rabc1"), Hold::Requested);
        assert!(take(&d, "rabc1").unwrap_err().contains("already held"));
        // Not paused yet: giving back just cancels the request.
        give_back(&d, "rabc1", false).unwrap();
        assert_eq!(hold_state(&d, "rabc1"), Hold::None);
        let _ = std::fs::remove_dir_all(&d);
    }

    fn sh(dir: &Path, args: &[&str]) {
        let ok = std::process::Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(["-c", "user.name=t", "-c", "user.email=t@example.com"])
            .args(args)
            .status()
            .unwrap()
            .success();
        assert!(ok, "git {args:?}");
    }

    #[test]
    fn give_back_refuses_uncommitted_edits_without_yes() {
        let d = tmp("dirty");
        let repo = d.join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        sh(&repo, &["init", "-q"]);
        std::fs::write(repo.join("a.txt"), "1").unwrap();
        sh(&repo, &["add", "a.txt"]);
        sh(&repo, &["commit", "-qm", "a"]);
        run(&d, &repo, Status::Running, Agent::Opencode);
        std::fs::write(file(&d, "rabc1", "held"), "abc").unwrap();
        std::fs::write(repo.join("a.txt"), "2").unwrap();
        assert!(give_back(&d, "rabc1", false)
            .unwrap_err()
            .contains("uncommitted"));
        assert!(!file(&d, "rabc1", "release").exists());
        give_back(&d, "rabc1", true).unwrap();
        assert!(file(&d, "rabc1", "release").exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[tokio::test]
    async fn a_held_run_waits_then_hears_what_changed() {
        let d = tmp("pause");
        let repo = d.join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        sh(&repo, &["init", "-q"]);
        std::fs::write(repo.join("a.txt"), "one").unwrap();
        sh(&repo, &["add", "a.txt"]);
        sh(&repo, &["commit", "-qm", "a"]);
        run(&d, &repo, Status::Running, Agent::Opencode);
        take(&d, "rabc1").unwrap();
        let (dd, rr) = (d.clone(), repo.clone());
        let waiting = tokio::spawn(async move {
            pause_if_held(&dd, "rabc1", &rr, Duration::from_millis(10)).await
        });
        while !matches!(hold_state(&d, "rabc1"), Hold::Held(_)) {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert!(!waiting.is_finished());
        std::fs::write(repo.join("a.txt"), "two").unwrap();
        give_back(&d, "rabc1", true).unwrap();
        let prompt = waiting.await.unwrap().unwrap();
        assert!(prompt.contains("+two"), "{prompt}");
        assert_eq!(hold_state(&d, "rabc1"), Hold::None);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A fake agent that ends each turn and records the prompts it is sent.
    async fn fake(
        to_friday: tokio::io::DuplexStream,
        from_friday: tokio::io::DuplexStream,
    ) -> Vec<String> {
        let mut out = to_friday;
        let mut lines = BufReader::new(from_friday).lines();
        let mut prompts = Vec::new();
        while let Ok(Some(line)) = lines.next_line().await {
            let msg: serde_json::Value = serde_json::from_str(&line).unwrap();
            let result = match msg["method"].as_str() {
                Some("session/new") => serde_json::json!({"sessionId": "s1"}),
                Some("session/prompt") => {
                    prompts.push(
                        msg["params"]["prompt"][0]["text"]
                            .as_str()
                            .unwrap()
                            .to_string(),
                    );
                    serde_json::json!({"stopReason": "end_turn"})
                }
                _ => serde_json::json!({"protocolVersion": 1}),
            };
            let reply = serde_json::json!({"jsonrpc": "2.0", "id": msg["id"], "result": result});
            out.write_all(format!("{reply}\n").as_bytes())
                .await
                .unwrap();
            if prompts.len() == 2 {
                break;
            }
        }
        prompts
    }

    #[tokio::test]
    async fn a_queued_note_is_the_next_prompt_when_a_turn_ends() {
        let d = tmp("drive");
        let mut rec = run(&d, &d, Status::Running, Agent::Opencode);
        say(&d, "rabc1", "also add tests", 5).unwrap();
        let (friday_out, agent_in) = duplex(1 << 16);
        let (agent_out, friday_in) = duplex(1 << 16);
        let agent = tokio::spawn(fake(agent_out, agent_in));
        let mut lines = read_lines(friday_in);
        let mut acp = Driver::new(&mut rec, friday_out, None);
        let outcome = acp.drive(&mut lines).await;
        drop(acp);
        assert!(outcome.is_ok());
        let prompts = agent.await.unwrap();
        assert_eq!(prompts[0], "Do x.");
        assert!(prompts[1].contains("also add tests"), "{prompts:?}");
        assert!(show_notes(&d, "rabc1").unwrap().contains("applied at"));
        let _ = std::fs::remove_dir_all(&d);
    }
}
