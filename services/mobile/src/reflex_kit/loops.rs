//! `open-loops`: what was started and not finished, as a "finish or drop" list
//! in the morning digest. It reads only FRIDAY's own records (the ledger, the
//! standing tasks and missions, the agent runs) and writes nothing in them:
//! nothing is closed, answered, sent or deleted. Each line names the command
//! that finishes the thing and the one that drops it; for what only the ledger
//! remembers (a held step, a step that did not complete, a saved draft) the
//! drop is `friday reflex kit drop <key>`, which only stops listing it.

use super::*;

/// Held steps and failed steps are listed for this long after they were logged.
const LOG_DAYS: i64 = 14;
/// A saved draft is a loop from this many days, until it is a month old.
const DRAFT_FROM_DAYS: i64 = 3;
const DRAFT_UNTIL_DAYS: i64 = 30;
const DROPPED: &str = "loops-dropped";
const DROPPED_KEEP: usize = 200;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Loop {
    /// `held-…`, `failed-…` and `draft-…` can be dropped with `friday reflex kit
    /// drop`; `agent-…` and `mission-…` have their own commands.
    pub key: String,
    pub what: String,
    pub finish: String,
    pub drop: String,
    /// When it started (unix seconds).
    pub since: i64,
}

impl Loop {
    pub fn line(&self, now: i64) -> String {
        format!(
            "{} ({}). Finish: {}. Drop: {}.",
            self.what,
            reflex::age_text(now - self.since),
            self.finish,
            self.drop
        )
    }
}

fn dropped_path(state_dir: &Path) -> PathBuf {
    state_dir.join("reflex-kit").join(DROPPED)
}

fn dropped(state_dir: &Path) -> Vec<String> {
    std::fs::read_to_string(dropped_path(state_dir))
        .unwrap_or_default()
        .lines()
        .filter_map(|l| l.split('\t').next())
        .map(str::to_string)
        .collect()
}

fn plain_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

fn ledger_lines(state_dir: &Path) -> Vec<serde_json::Value> {
    crate::ledger::tail_of(&state_dir.join(crate::action_log::FILE))
        .lines()
        .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
        .collect()
}

fn logged_at(v: &serde_json::Value) -> Option<i64> {
    chrono::DateTime::parse_from_rfc3339(v["ts"].as_str()?)
        .ok()
        .map(|t| t.timestamp())
}

/// Every open loop, oldest first, minus the ones you dropped.
pub fn open_loops(state_dir: &Path, now: i64) -> Vec<Loop> {
    let mut out: Vec<Loop> = Vec::new();

    // Coding agents that stopped for you.
    for r in crate::agent_runs::list(&state_dir.join("agents")) {
        if r.status == crate::agent_runs::Status::WaitingForYou && plain_id(&r.id) {
            out.push(Loop {
                key: format!("agent-{}", r.id),
                what: format!(
                    "{} is waiting for you on \"{}\"",
                    r.agent.name(),
                    plain_text(&r.request, 60)
                ),
                finish: format!("friday agents show {}", r.id),
                drop: format!("friday agents deny {}", r.id),
                since: r.started,
            });
        }
    }

    // Missions with a step parked until something is there.
    for t in crate::standing::Store::load(&state_dir.join("standing.json")).tasks {
        let Some(w) = t
            .mission
            .as_ref()
            .and_then(|m| m.waits.first().cloned())
            .filter(|_| plain_id(&t.id))
        else {
            continue;
        };
        out.push(Loop {
            key: format!("mission-{}", t.id),
            what: format!(
                "mission \"{}\" waits for {}",
                plain_text(&t.goal, 50),
                plain_text(&w.on.describe(), 50)
            ),
            finish: format!("friday mission say {} <what to do>", t.id),
            drop: format!("friday mission done {}", t.id),
            since: w.since,
        });
    }

    // What only the ledger remembers.
    let mut seen: Vec<String> = Vec::new();
    for v in ledger_lines(state_dir) {
        let Some(at) = logged_at(&v) else { continue };
        let age = now - at;
        if age < 0 {
            continue;
        }
        let text = |k: &str| plain_text(v[k].as_str().unwrap_or(""), 60);
        let (kind, what, finish, since) = match v["verb"].as_str() {
            Some("blocked") if age <= LOG_DAYS * DAY => (
                "held",
                format!(
                    "a step was held at a stop: {} {}",
                    text("tool"),
                    text("action")
                ),
                "ask for it yourself".to_string(),
                at,
            ),
            Some("did_not_complete") if age <= LOG_DAYS * DAY => (
                "failed",
                format!(
                    "a step did not complete: {} {}",
                    text("tool"),
                    text("action")
                ),
                "ask for it again".to_string(),
                at,
            ),
            Some(crate::mail_draft_run::VERB)
                if (DRAFT_FROM_DAYS * DAY..=DRAFT_UNTIL_DAYS * DAY).contains(&age) =>
            {
                let to = v["to"]
                    .as_str()
                    .and_then(domain_only)
                    .unwrap_or_else(|| "someone".into());
                (
                    "draft",
                    format!(
                        "a reply draft to {to} is saved, and FRIDAY cannot tell if you sent it: \"{}\"",
                        text("subject")
                    ),
                    "open it in your Drafts folder and send it".to_string(),
                    at,
                )
            }
            _ => continue,
        };
        let key = format!(
            "{kind}-{}",
            crate::reflex_run::short_hash(&format!(
                "{kind}|{}|{}|{}",
                v["tool"].as_str().unwrap_or(""),
                v["action"].as_str().unwrap_or(""),
                v["message_id"].as_str().unwrap_or("")
            ))
        );
        if seen.contains(&key) {
            continue;
        }
        seen.push(key.clone());
        out.push(Loop {
            drop: format!("friday reflex kit drop {key}"),
            key,
            what,
            finish,
            since,
        });
    }

    let gone = dropped(state_dir);
    out.retain(|l| !gone.contains(&l.key));
    out.sort_by(|a, b| a.since.cmp(&b.since).then(a.key.cmp(&b.key)));
    out
}

/// The digest's lines: only with the rule on.
pub fn digest_lines(state_dir: &Path, config_dir: &Path, now: i64) -> Vec<String> {
    if !kit_rule_on(config_dir, "open-loops") {
        return Vec::new();
    }
    open_loops(state_dir, now)
        .iter()
        .map(|l| l.line(now))
        .collect()
}

pub(super) fn wants(env: &Env) -> bool {
    !open_loops(env.state_dir, env.now).is_empty()
}

/// `friday reflex kit drop <key>`: stops listing one loop the ledger holds.
/// It closes nothing and changes nothing else.
pub(super) fn drop_loop(env: &CliEnv, key: &str) -> Result<String, String> {
    let known = open_loops(env.state_dir, env.now);
    let Some(l) = known.iter().find(|l| l.key == key) else {
        return Err(format!(
            "There is no open loop {key} (friday digest show lists them, with their keys in the Drop command)."
        ));
    };
    if !l.drop.starts_with("friday reflex kit drop") {
        return Err(format!(
            "{key} has its own command: {}. Nothing was changed.",
            l.drop
        ));
    }
    let mut lines: Vec<String> = std::fs::read_to_string(dropped_path(env.state_dir))
        .unwrap_or_default()
        .lines()
        .map(str::to_string)
        .collect();
    lines.push(format!("{key}\t{}", env.now));
    let from = lines.len().saturating_sub(DROPPED_KEEP);
    reflex::write_atomic(
        &dropped_path(env.state_dir),
        lines[from..].join("\n").as_bytes(),
    )
    .map_err(|e| e.to_string())?;
    Ok(format!(
        "Dropped {key}: it is no longer listed. Nothing was closed, sent or deleted."
    ))
}
