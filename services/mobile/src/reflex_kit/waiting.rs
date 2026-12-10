//! `waiting-on`: mail you sent that got no reply. The data is
//! `mail-sent.jsonl` (`mail_triage_run::record_sent`: headers only, from a Sent
//! folder you granted); the result is lines in the morning digest and nothing
//! else. No card, no notice, and no draft: a nudge is something you ask for.

use super::*;

pub(super) const DEFAULT_DAYS: i64 = 3;
/// A mail stops being listed this long after it first could be.
const LISTED_FOR: i64 = 14 * DAY;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Waiting {
    pub domain: String,
    pub subject: String,
    pub days: i64,
}

impl Waiting {
    pub fn line(&self) -> String {
        format!(
            "no reply in {} from {}: {}",
            days_text(self.days),
            self.domain,
            self.subject
        )
    }
}

/// The mails you sent that have had no reply for the number of days you set,
/// newest first, from the headers kept when the mail was last sorted.
pub fn items(state_dir: &Path, config_dir: &Path, now: i64) -> Vec<Waiting> {
    let limit = load_kit(config_dir).waiting_days.unwrap_or(DEFAULT_DAYS);
    let mut sent: Vec<_> = crate::mail_triage_run::load_sent(state_dir, now)
        .into_iter()
        .filter(|s| !s.replied)
        .filter(|s| {
            let age = now - s.date;
            age >= limit * DAY && age < limit * DAY + LISTED_FOR
        })
        .collect();
    sent.sort_by(|a, b| b.date.cmp(&a.date).then(a.id.cmp(&b.id)));
    sent.into_iter()
        .map(|s| Waiting {
            days: (now - s.date) / DAY,
            domain: s.domain,
            subject: plain_text(&s.subject, 80),
        })
        .collect()
}

/// The digest's lines: only with the rule on (the digest itself asks for mail).
pub fn digest_lines(state_dir: &Path, config_dir: &Path, now: i64) -> Vec<String> {
    if !kit_rule_on(config_dir, "waiting-on") {
        return Vec::new();
    }
    items(state_dir, config_dir, now)
        .iter()
        .map(Waiting::line)
        .collect()
}

pub(super) fn wants(env: &Env) -> bool {
    crate::features::opt_in_on_in_dir(env.config_dir, "mail-integration")
        && !items(env.state_dir, env.config_dir, env.now).is_empty()
}
