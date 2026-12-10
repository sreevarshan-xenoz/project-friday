//! `bill-dates`: a bill the mail sorter read a due date from. From 3 days before
//! the date it is a line in the morning digest; on the day it is also one card.
//! Everything shown is as the sorter read it, and says so ("as read from the
//! mail from <domain>"). Nothing is paid, no link is opened, nothing is sent.

use super::*;
use chrono::{Local, NaiveDate, TimeZone};

/// Lines start this many days before the due date.
const LEAD_DAYS: i64 = 3;
const TOLD: &str = "bills-told";
const TOLD_KEEP: usize = 200;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bill {
    pub key: String,
    pub domain: String,
    pub subject: String,
    pub amount: Option<String>,
    pub due: NaiveDate,
    /// Days from today to the due date (0: today).
    pub left: i64,
}

impl Bill {
    pub fn line(&self) -> String {
        let when = match self.left {
            0 => "due today".to_string(),
            n => format!("due in {} ({})", days_text(n), self.due),
        };
        let amount = self
            .amount
            .as_deref()
            .map(|a| format!("{a} "))
            .unwrap_or_default();
        format!(
            "{when}: {amount}\"{}\", as read from the mail from {}",
            self.subject, self.domain
        )
    }
}

pub(super) fn today(now: i64) -> Option<NaiveDate> {
    Some(Local.timestamp_opt(now, 0).single()?.date_naive())
}

/// Bills from the sorter's cache that are due today or in the next 3 days,
/// soonest first.
pub fn upcoming(state_dir: &Path, now: i64) -> Vec<Bill> {
    use crate::mail_triage::Category;
    let Some(today) = today(now) else {
        return Vec::new();
    };
    let mut out: Vec<Bill> = crate::mail_triage_run::load(state_dir, now)
        .into_iter()
        .filter(|e| e.triage.category == Category::BillOrDate)
        .filter_map(|e| {
            let due = e.triage.due?;
            let left = (due - today).num_days();
            if !(0..=LEAD_DAYS).contains(&left) {
                return None;
            }
            let amount = e.triage.amount.as_ref().and_then(|(v, cur)| {
                (cur.len() == 3 && cur.chars().all(|c| c.is_ascii_uppercase()))
                    .then(|| crate::mail_triage::show_amount(*v, cur))
            });
            Some(Bill {
                key: format!("{}|{due}", e.id),
                domain: domain_only(&e.from).unwrap_or_else(|| "an unknown sender".into()),
                subject: plain_text(&e.subject, 60),
                amount,
                due,
                left,
            })
        })
        .collect();
    out.sort_by(|a, b| (a.left, &a.key).cmp(&(b.left, &b.key)));
    out
}

/// The digest's lines: only with the rule on (the digest itself asks for mail).
pub fn digest_lines(state_dir: &Path, config_dir: &Path, now: i64) -> Vec<String> {
    if !kit_rule_on(config_dir, "bill-dates") {
        return Vec::new();
    }
    upcoming(state_dir, now).iter().map(Bill::line).collect()
}

fn told_path(state_dir: &Path) -> PathBuf {
    state_dir.join("reflex-kit").join(TOLD)
}

fn read_told(state_dir: &Path) -> Vec<String> {
    std::fs::read_to_string(told_path(state_dir))
        .unwrap_or_default()
        .lines()
        .map(str::to_string)
        .collect()
}

/// The bills due today that were not on a card yet.
fn due_today(env: &Env) -> Vec<Bill> {
    let told = read_told(env.state_dir);
    upcoming(env.state_dir, env.now)
        .into_iter()
        .filter(|b| b.left == 0 && !told.contains(&b.key))
        .collect()
}

pub(super) fn wants(env: &Env) -> bool {
    crate::features::opt_in_on_in_dir(env.config_dir, "mail-integration")
        && !due_today(env).is_empty()
}

/// One card for the bills due today, each said once.
pub(super) fn hook(env: &Env) -> Result<HookOut, String> {
    let due = due_today(env);
    if due.is_empty() {
        return Ok(HookOut::default());
    }
    let mut told = read_told(env.state_dir);
    told.extend(due.iter().map(|b| b.key.clone()));
    let from = told.len().saturating_sub(TOLD_KEEP);
    reflex::write_atomic(
        &told_path(env.state_dir),
        told[from..].join("\n").as_bytes(),
    )
    .map_err(|e| e.to_string())?;
    let mut lines: Vec<String> = due
        .iter()
        .take(3)
        .map(|b| format!("Bill {}", b.line()))
        .collect();
    if due.len() > 3 {
        lines.push(format!("and {} more", due.len() - 3));
    }
    Ok(HookOut {
        line: Some(lines.join("\n")),
        plain: true,
        ..HookOut::default()
    })
}
