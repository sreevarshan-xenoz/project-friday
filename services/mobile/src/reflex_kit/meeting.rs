//! `meeting-prep`: half an hour before a meeting from the calendar files, a short
//! pack is written (no model, no network); ten minutes before, the calendar's
//! "starts soon" event brings it as one card. The pack has the title and time,
//! the attendees' company domains (never an address or a name), the last three
//! mail subjects from those domains (the sorter's cache) and the open GitHub or
//! GitLab items that mention a word of the title (the forge source's own record:
//! repo, number and check name). It never joins, accepts, declines or replies.
//!
//! Notes from a notes vault are not in it: FRIDAY has no notes integration on
//! this branch to ask, so the pack never reads a vault.

use super::*;
use chrono::{Duration, NaiveDateTime, TimeZone};

/// Domains everyone has: a mail from one says nothing about the meeting.
const WEBMAIL: [&str; 10] = [
    "gmail.com",
    "googlemail.com",
    "outlook.com",
    "hotmail.com",
    "live.com",
    "yahoo.com",
    "icloud.com",
    "me.com",
    "proton.me",
    "protonmail.com",
];
const MAIL_SHOWN: usize = 3;
const ITEMS_SHOWN: usize = 3;
const FORGE_MAX_AGE: i64 = 24 * 3600;
const CARD_MAX: usize = 700;
/// Words that appear in many titles and say nothing.
const STOP: [&str; 9] = [
    "meeting", "call", "sync", "weekly", "daily", "check", "catch", "with", "from",
];

pub struct Pack {
    pub title: String,
    pub start: NaiveDateTime,
    pub domains: Vec<String>,
    pub mail: Vec<String>,
    pub items: Vec<String>,
}

impl Pack {
    /// Whether there is anything beyond the title and the time.
    pub fn has_more(&self) -> bool {
        !(self.domains.is_empty() && self.mail.is_empty() && self.items.is_empty())
    }

    /// What follows the title and the time: one line each, none when empty.
    pub fn body(&self) -> String {
        let mut out: Vec<String> = Vec::new();
        if !self.domains.is_empty() {
            out.push(format!("With people from: {}", self.domains.join(", ")));
        }
        if !self.mail.is_empty() {
            out.push(format!("Recent mail from them: {}", self.mail.join("; ")));
        }
        if !self.items.is_empty() {
            out.push(format!(
                "Open on GitHub or GitLab: {}",
                self.items.join("; ")
            ));
        }
        out.join("\n")
    }

    pub fn text(&self) -> String {
        format!(
            "{} at {}\n{}",
            self.title,
            self.start.format("%H:%M"),
            self.body()
        )
    }
}

/// The words of a title that a mail or an item could mention.
fn words(title: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for w in title
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.chars().count() >= 4 && !STOP.contains(w))
    {
        if !out.iter().any(|o| o == w) {
            out.push(w.to_string());
        }
    }
    out
}

/// The pack for one event, from what is already kept on this computer.
pub fn pack(state_dir: &Path, config_dir: &Path, e: &crate::calendar::Event, now: i64) -> Pack {
    let domains: Vec<String> = e.domains.iter().take(6).cloned().collect();
    let mut mail: Vec<String> = Vec::new();
    if crate::features::opt_in_on_in_dir(config_dir, "mail-integration") {
        let mut entries: Vec<_> = crate::mail_triage_run::load(state_dir, now)
            .into_iter()
            .filter_map(|m| {
                let d = domain_only(&m.from)?;
                (e.domains.contains(&d) && !WEBMAIL.contains(&d.as_str())).then_some((m, d))
            })
            .collect();
        entries.sort_by(|a, b| {
            b.0.date
                .unwrap_or(b.0.ts)
                .cmp(&a.0.date.unwrap_or(a.0.ts))
                .then(a.0.id.cmp(&b.0.id))
        });
        mail = entries
            .iter()
            .take(MAIL_SHOWN)
            .map(|(m, d)| format!("\"{}\" ({d})", plain_text(&m.subject, 60)))
            .collect();
    }
    let mut items: Vec<String> = Vec::new();
    let w = words(&e.title);
    if !w.is_empty() && crate::features::opt_in_on_in_dir(config_dir, "forge-integration") {
        if let Some(seen) = crate::reflex_sources::load_seen(state_dir)
            .filter(|s| now - s.at <= FORGE_MAX_AGE && s.at <= now + 60)
        {
            for i in seen.items.iter().filter(|i| reflex::valid_slug(&i.repo)) {
                let hay = format!(
                    "{} {}",
                    i.repo.to_lowercase(),
                    i.check.as_deref().unwrap_or("").to_lowercase()
                );
                if !w.iter().any(|x| hay.contains(x.as_str())) {
                    continue;
                }
                let what = match &i.check {
                    None => "review requested".to_string(),
                    Some(c) => format!("check \"{}\" failing", plain_text(c, 40)),
                };
                items.push(format!("{}#{} ({what})", i.repo, i.number));
                if items.len() == ITEMS_SHOWN {
                    break;
                }
            }
        }
    }
    Pack {
        title: plain_text(&e.title, 80),
        start: e.start,
        domains,
        mail,
        items,
    }
}

fn note_name(e: &crate::calendar::Event) -> String {
    format!("meeting-{}.txt", crate::reflex_run::calendar_key(e))
}

/// The calendar event an engine event is about, found again in the next hour.
fn event_of(env: &Env, ev: &Event) -> Option<crate::calendar::Event> {
    if !crate::features::on_in_dir(env.config_dir, "calendar") {
        return None;
    }
    let now = chrono::Local
        .timestamp_opt(env.now, 0)
        .single()?
        .naive_local();
    crate::calendar::load_in(
        env.config_dir,
        &roots(env.config_dir).home,
        now - Duration::minutes(1),
        now + Duration::hours(1),
    )
    .into_iter()
    .find(|e| crate::reflex_run::calendar_key(e) == ev.key())
}

pub(super) fn wants(env: &Env, ev: &Event) -> bool {
    event_of(env, ev).is_some_and(|e| pack(env.state_dir, env.config_dir, &e, env.now).has_more())
}

/// The card: the pack made half an hour ahead, or made now when there was none.
pub(super) fn hook(env: &Env, ev: &Event) -> Result<HookOut, String> {
    let Some(e) = event_of(env, ev) else {
        return Ok(HookOut::default());
    };
    let name = note_name(&e);
    let path = new_note_path(env.state_dir, &name);
    let made = if path.exists() {
        path.display().to_string()
    } else {
        write_note(
            env.state_dir,
            &name,
            &(pack(env.state_dir, env.config_dir, &e, env.now).text() + "\n"),
        )?
    };
    // The card says the pack as it was written, whenever that was.
    let text = std::fs::read_to_string(&made).map_err(|e| e.to_string())?;
    let body: Vec<&str> = text.lines().skip(1).collect();
    Ok(HookOut {
        made: Some(made),
        line: Some(clip(&body.join("\n"), CARD_MAX)),
        plain: true,
        ..HookOut::default()
    })
}

/// Whether the rule is there to act: reflexes on and the rule on (a rule in
/// shadow never acts, so it prepares nothing).
pub fn prep_wanted(config_dir: &Path) -> bool {
    crate::features::opt_in_on_in_dir(config_dir, reflex::FEATURE)
        && kit_rule_on(config_dir, "meeting-prep")
}

/// Writes the pack of every timed event that starts within the next
/// [`PREP_MINUTES`] and has none yet. Returns how many it wrote.
pub fn prepare_meetings(
    state_dir: &Path,
    config_dir: &Path,
    events: &[crate::calendar::Event],
    now: i64,
) -> usize {
    if !prep_wanted(config_dir)
        || reflex::stopped(state_dir)
        || crate::reflex_run::private_now(state_dir, config_dir)
    {
        return 0;
    }
    let Some(at) = chrono::Local
        .timestamp_opt(now, 0)
        .single()
        .map(|t| t.naive_local())
    else {
        return 0;
    };
    let mut n = 0;
    for e in events
        .iter()
        .filter(|e| !e.all_day && e.start > at && e.start <= at + Duration::minutes(PREP_MINUTES))
    {
        let name = note_name(e);
        if new_note_path(state_dir, &name).exists() {
            continue;
        }
        let p = pack(state_dir, config_dir, e, now);
        if p.has_more() && write_note(state_dir, &name, &(p.text() + "\n")).is_ok() {
            n += 1;
        }
    }
    n
}
