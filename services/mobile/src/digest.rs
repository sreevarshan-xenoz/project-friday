//! The morning "what needs me today" digest (switch: `morning-digest`, off until
//! you turn it on; `docs/roadmap/proactive.md` section 3, the mail plan's step 5).
//!
//! One short text, built on this computer from what FRIDAY already keeps: no
//! network, no model, the sentences are templates. Sections, in this order, each
//! only when its source is on and has something:
//!
//! 1. waiting for you (a coding agent that stopped for you, a reflex rule that
//!    still asks for its first yes);
//! 2. mail the triage called "needs you" (sender domain and the masked subject);
//! 3. bills and dates (amount and date as the sorter read them from the mail),
//!    and subscription renewals the mail clearly said, inside a week (the
//!    `subscription-list` switch, `subscriptions.rs`);
//! 4. today's calendar, with what a reflex prepared;
//! 5. review requests and failing checks (repo#number and check name, from the
//!    forge source's own record, `forge-seen.json`; the digest never calls
//!    `gh` or `glab`);
//! 6. reply drafts FRIDAY saved (from its own record, the folder is not asked);
//! 7. reflex shadow reports and the landfill review that are due;
//! 8. chat mentions (Slack and Discord, from the mentions the last
//!    `friday chat what-needs-me` or `friday chat <service> read` kept in
//!    `chat-mentions.json`: a count and one masked line each; the digest never
//!    calls Slack or Discord).
//!
//! The starter kit adds four lines of its own, each only when you added that
//! reflex and it is on: mail you sent with no reply (`waiting-on`, from the headers
//! the mail check kept from a Sent folder you granted), bills due in the next
//! three days (`bill-dates`), a backup older than your limit (`backup-freshness`)
//! and the open loops, "finish or drop" (`open-loops`).
//!
//! Only masked subjects, repo names, check names, titles and typed fields get in:
//! the caches hold no mail, issue or note body, and every line is passed through
//! the secret masker again. Each section names its source, and how old the data is
//! when over an hour ("mail checked 3h ago"); mail older than a week and a forge
//! record older than a day are left out.
//!
//! Delivery: ONE card a day, at the first activity after 05:00 (the presence
//! report, `friday digest at first-activity`) or at the time you set (`friday
//! digest at 08:30`). The card says it in counts and offers "show me" and "not
//! today". It goes through the interruption budget (kind `digest`, mutable),
//! quiet mode and quiet hours or a call delay it, private mode shows and computes
//! nothing, `friday panic` stops it, and an empty day sends no card. The day is
//! written down (`digest-day`) when the card is shown or the day was empty, so a
//! restart never sends it twice. The same text is at the top of `friday brief` and
//! of the daily report, so it is not lost when the card is dismissed.
//!
//! The daemon runs [`tick`] on one timer to the answer it gives (the next time
//! the card can be due; nothing polls), and wakes on the presence report. The
//! clock is always passed in.

use std::path::{Path, PathBuf};

use chrono::{Datelike, Local, NaiveDate, NaiveDateTime, NaiveTime, TimeZone};

use crate::calendar;
use crate::mail_triage::{self, Category};
use crate::mail_triage_run::{self, Entry};
use crate::reflex::{self, age_text};
use crate::reflex_sources;
use crate::reflex_trust;

pub const FEATURE: &str = "morning-digest";
/// The interruption budget's kind for the card (`friday mute digest`).
pub const BUDGET_KIND: &str = "digest";
/// In the config folder: "HH:MM" when the person set a time; absent means the
/// first activity of the day.
pub const AT_FILE: &str = "morning-digest-at";
/// In the state folder: the day (`YYYY-MM-DD`) the card was shown or skipped.
pub const DAY_FILE: &str = "digest-day";
/// The first activity counts from this hour.
pub const FIRST_HOUR: u32 = 5;
/// A card held back (quiet, a call, the budget, private mode, panic) is tried
/// again this much later.
pub const RETRY_SECS: i64 = 30 * 60;
/// The daemon's timer never sleeps longer than this in one go, so a computer
/// that was suspended (a monotonic timer does not count that) catches up.
const LONGEST_SLEEP_SECS: i64 = 3600;

/// Lines shown per section; the rest is "and N more".
const SHOWN: usize = 5;
/// Data older than this gets its age in the section's source line.
const STALE_AFTER: i64 = 3600;
const MAIL_DAYS: i64 = 7;
const BILL_PAST_DAYS: i64 = 14;
const FORGE_MAX_AGE: i64 = 24 * 3600;
const DRAFT_DAYS: i64 = 7;
/// The last chat read counts for this long; a mention in it for two days.
const CHAT_MAX_AGE: i64 = 24 * 3600;
const CHAT_ITEM_AGE: i64 = 2 * 86_400;
const SUBJECT_MAX: usize = 80;
const LINE_MAX: usize = 220;

// ---- the person's settings ----------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// The first activity (a presence report) after 05:00.
    FirstActivity,
    /// A time of day.
    At { hour: u32, minute: u32 },
}

pub fn mode(config_dir: &Path) -> Mode {
    std::fs::read_to_string(config_dir.join(AT_FILE))
        .ok()
        .and_then(|t| parse_hm(t.trim()))
        .map_or(Mode::FirstActivity, |(hour, minute)| Mode::At {
            hour,
            minute,
        })
}

fn parse_hm(s: &str) -> Option<(u32, u32)> {
    let (h, m) = s.split_once(':')?;
    if h.len() != 2 || m.len() != 2 {
        return None;
    }
    let (h, m): (u32, u32) = (h.parse().ok()?, m.parse().ok()?);
    (h < 24 && m < 60).then_some((h, m))
}

// ---- time ---------------------------------------------------------------------

fn local(ts: i64) -> Option<chrono::DateTime<Local>> {
    Local.timestamp_opt(ts, 0).earliest()
}

/// The local day of a time, as `YYYY-MM-DD`.
pub fn day_of(ts: i64) -> String {
    local(ts).map_or_else(String::new, |d| d.format("%Y-%m-%d").to_string())
}

fn at_on(date: NaiveDate, h: u32, m: u32) -> Option<i64> {
    let t = date.and_hms_opt(h, m, 0)?;
    Local
        .from_local_datetime(&t)
        .earliest()
        .map(|d| d.timestamp())
}

/// When the card can be due on `date`.
fn start_on(date: NaiveDate, mode: Mode) -> Option<i64> {
    match mode {
        Mode::FirstActivity => at_on(date, FIRST_HOUR, 0),
        Mode::At { hour, minute } => at_on(date, hour, minute),
    }
}

fn start_today(now: i64, mode: Mode) -> i64 {
    local(now)
        .and_then(|d| start_on(d.date_naive(), mode))
        .unwrap_or(now)
}

fn start_tomorrow(now: i64, mode: Mode) -> i64 {
    local(now)
        .and_then(|d| d.date_naive().succ_opt())
        .and_then(|d| start_on(d, mode))
        .unwrap_or(now + 86_400)
}

// ---- the day ------------------------------------------------------------------

fn done_day(state_dir: &Path) -> Option<String> {
    std::fs::read_to_string(state_dir.join(DAY_FILE))
        .ok()
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())
}

fn mark_day(state_dir: &Path, now: i64) {
    let _ = reflex::write_atomic(&state_dir.join(DAY_FILE), day_of(now).as_bytes());
    // What a mode held back is said once.
    crate::attention::mark_briefed(state_dir, now);
}

// ---- what it is built from ----------------------------------------------------

pub struct Env<'a> {
    pub state_dir: &'a Path,
    pub config_dir: &'a Path,
    pub now: i64,
    /// The `morning-digest` switch.
    pub on: bool,
    pub private: bool,
    /// Which sources are switched on.
    pub mail: bool,
    pub calendar: bool,
    pub forge: bool,
    pub reflexes: bool,
    /// The `slack-reads` and `discord-reads` switches.
    pub slack: bool,
    pub discord: bool,
    /// The `reflex-proposals` switch: a waiting offer is a line.
    pub proposals: bool,
    /// The `subscription-list` switch: a renewal inside a week is a line.
    pub subscriptions: bool,
    /// Today's calendar events between two local times.
    pub load_calendar: &'a dyn Fn(NaiveDateTime, NaiveDateTime) -> Vec<calendar::Event>,
}

impl<'a> Env<'a> {
    /// The real switches and the real calendar files.
    pub fn real(state_dir: &'a Path, config_dir: &'a Path, now: i64) -> Env<'a> {
        use crate::features::{on, opt_in_on};
        Env {
            state_dir,
            config_dir,
            now,
            on: opt_in_on(FEATURE),
            private: crate::reflex_run::private_now(state_dir, config_dir),
            mail: opt_in_on("mail-integration"),
            calendar: on("calendar"),
            forge: opt_in_on("forge-integration"),
            reflexes: opt_in_on(reflex::FEATURE),
            slack: opt_in_on(crate::chat_caps::Service::Slack.switch()),
            discord: opt_in_on(crate::chat_caps::Service::Discord.switch()),
            proposals: opt_in_on(crate::reflex_propose::FEATURE),
            subscriptions: opt_in_on(crate::subscriptions::FEATURE),
            load_calendar: &calendar::load,
        }
    }
}

// ---- the digest ---------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Section {
    pub key: &'static str,
    pub title: &'static str,
    /// Where it comes from, and how old that is when over an hour.
    pub source: String,
    pub count: usize,
    pub lines: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Digest {
    pub heading: String,
    pub sections: Vec<Section>,
}

impl Digest {
    /// The full text.
    pub fn text(&self) -> String {
        let mut out = vec![self.heading.clone()];
        for s in &self.sections {
            let mut block = format!("{} ({}) - {}", s.title, s.count, s.source);
            for l in &s.lines {
                block.push_str("\n  ");
                block.push_str(l);
            }
            out.push(block);
        }
        let chat = if self.sections.iter().any(|s| s.key == "chat") {
            " The chat lines are the masked mentions kept from your last chat read."
        } else {
            ""
        };
        out.push(format!(
            "Built on this computer from FRIDAY's own records: nothing was fetched or sent, and no mail, issue or note text is read.{chat}"
        ));
        mask(&out.join("\n\n"))
    }

    /// The card: counts in one sentence.
    pub fn card(&self) -> String {
        let plural =
            |n: usize, one: &str, many: &str| format!("{n} {}", if n == 1 { one } else { many });
        let parts: Vec<String> = self
            .sections
            .iter()
            .map(|s| match s.key {
                "waiting" => format!("{} waiting for your yes", s.count),
                "mail" => plural(s.count, "mail needs you", "mails need you"),
                "bills" => plural(s.count, "bill or date", "bills or dates"),
                "subscriptions" => plural(s.count, "renewal this week", "renewals this week"),
                "calendar" => plural(s.count, "event today", "events today"),
                "forge" => plural(
                    s.count,
                    "review or failing check",
                    "reviews or failing checks",
                ),
                "drafts" => plural(s.count, "draft waiting", "drafts waiting"),
                "chat" => plural(s.count, "chat mention", "chat mentions"),
                "offer" => "1 reflex FRIDAY could make for you".to_string(),
                "backup" => "1 backup older than your limit".to_string(),
                "sent" => plural(s.count, "mail with no reply", "mails with no reply"),
                "due" => plural(s.count, "bill due soon", "bills due soon"),
                "loops" => plural(s.count, "open loop", "open loops"),
                "held" => format!("{} held back by your mode", s.count),
                _ => plural(s.count, "reflex item", "reflex items"),
            })
            .collect();
        mask(&format!("What needs you today: {}.", parts.join(", ")))
    }
}

fn mask(s: &str) -> String {
    friday_goal_execution::mask_secrets(s).0
}

/// One line of outside text for a sentence: masked, one line, no hidden
/// characters, at most `max` characters.
fn tidy(raw: &str, max: usize) -> String {
    reflex::name_of(&mask(raw), max)
}

/// "mail checked 3h ago" when the data is over an hour old, else "from the mail check".
fn source_of(name: &str, checked: i64, now: i64) -> String {
    let age = now - checked;
    if age > STALE_AFTER {
        format!("{name} checked {} ago", age_text(age))
    } else {
        format!("from the {name} check")
    }
}

fn section(
    key: &'static str,
    title: &'static str,
    source: String,
    mut lines: Vec<String>,
) -> Option<Section> {
    let count = lines.len();
    if count == 0 {
        return None;
    }
    if count > SHOWN {
        let more = count - SHOWN;
        lines.truncate(SHOWN);
        lines.push(format!("and {more} more"));
    }
    Some(Section {
        key,
        title,
        source,
        count,
        lines: lines.into_iter().map(|l| tidy(&l, LINE_MAX)).collect(),
    })
}

/// The sender as a domain only (a person's address is not repeated).
fn who(from: &str) -> String {
    let domain = from
        .rsplit_once('@')
        .map(|(_, d)| d.trim().to_lowercase())
        .unwrap_or_default();
    let ok = !domain.is_empty()
        && domain.len() <= 60
        && domain.contains('.')
        && domain
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-');
    if ok {
        domain
    } else {
        "an unknown sender".into()
    }
}

fn waiting(env: &Env) -> Option<Section> {
    let mut lines = Vec::new();
    let mut runs = crate::agent_runs::list(&env.state_dir.join("agents"));
    runs.sort_by_key(|r| r.started);
    for r in runs
        .iter()
        .filter(|r| r.status == crate::agent_runs::Status::WaitingForYou)
    {
        lines.push(format!(
            "{} is waiting for you on \"{}\"",
            r.agent.name(),
            tidy(&r.request, 70)
        ));
    }
    if env.reflexes {
        for id in reflex_trust::waiting(env.config_dir, env.state_dir, env.now).suggested {
            lines.push(format!(
                "reflex rule \"{}\" waits for your first yes (friday reflex list)",
                tidy(&id, 40)
            ));
        }
    }
    section(
        "waiting",
        "Waiting for you",
        "agents and reflex rules".into(),
        lines,
    )
}

fn mail_sections(env: &Env) -> (Option<Section>, Option<Section>, Option<Section>) {
    if !env.mail {
        return (None, None, None);
    }
    let all = mail_triage_run::load(env.state_dir, env.now);
    let Some(checked) = all.iter().map(|e| e.ts).max() else {
        return (None, None, None);
    };
    let src = source_of("mail", checked, env.now);
    let today = local(env.now).map(|d| d.date_naive());

    let mut needs: Vec<&Entry> = all
        .iter()
        .filter(|e| e.triage.category == Category::NeedsYou)
        .filter(|e| env.now - e.date.unwrap_or(e.ts) <= MAIL_DAYS * 86_400)
        .collect();
    needs.sort_by(|a, b| {
        b.date
            .unwrap_or(b.ts)
            .cmp(&a.date.unwrap_or(a.ts))
            .then(a.id.cmp(&b.id))
    });
    let needs_lines = needs
        .iter()
        .map(|e| {
            let warn = if e.triage.flags.is_empty() {
                String::new()
            } else {
                format!(
                    " (warning: {})",
                    e.triage
                        .flags
                        .iter()
                        .map(|f| f.text())
                        .collect::<Vec<_>>()
                        .join("; ")
                )
            };
            format!(
                "{}: \"{}\"{warn}",
                who(&e.from),
                tidy(&mail_triage::masked_subject(&e.subject), SUBJECT_MAX)
            )
        })
        .collect();

    let mut bills: Vec<&Entry> = all
        .iter()
        .filter(|e| e.triage.category == Category::BillOrDate)
        .filter(|e| e.triage.due.is_some() || e.triage.amount.is_some())
        .filter(|e| match (e.triage.due, today) {
            (Some(d), Some(t)) => (t - d).num_days() <= BILL_PAST_DAYS,
            _ => env.now - e.ts <= MAIL_DAYS * 86_400,
        })
        .collect();
    bills.sort_by(|a, b| {
        (a.triage.due.is_none(), a.triage.due, &a.id).cmp(&(
            b.triage.due.is_none(),
            b.triage.due,
            &b.id,
        ))
    });
    let bill_lines = bills
        .iter()
        .map(|e| {
            let mut bits = Vec::new();
            if let Some((v, cur)) = &e.triage.amount {
                if cur.len() == 3 && cur.chars().all(|c| c.is_ascii_uppercase()) {
                    bits.push(mail_triage::show_amount(*v, cur));
                }
            }
            if let Some(d) = e.triage.due {
                let overdue = today.is_some_and(|t| d < t);
                bits.push(format!("{} {d}", if overdue { "was due" } else { "due" }));
            }
            format!(
                "{}: \"{}\" {}",
                who(&e.from),
                tidy(&mail_triage::masked_subject(&e.subject), 50),
                bits.join(", ")
            )
        })
        .collect();

    let drafts = drafts_saved(env);
    (
        section("mail", "Mail that needs you", src.clone(), needs_lines),
        section(
            "bills",
            "Bills and dates",
            format!("amounts and dates as read from the mail, {src}"),
            bill_lines,
        ),
        section(
            "drafts",
            "Drafts waiting",
            "FRIDAY's own record of the drafts it saved, the Drafts folder itself was not asked"
                .into(),
            if drafts == 0 {
                Vec::new()
            } else {
                vec![format!(
                    "{drafts} reply draft{} FRIDAY saved in the last {DRAFT_DAYS} days may still be waiting in your Drafts folder",
                    if drafts == 1 { "" } else { "s" }
                )]
            },
        )
        .map(|mut s| {
            s.count = drafts;
            s
        }),
    )
}

/// Renewals the mail clearly said, inside the next week (`subscriptions.rs`).
fn subscription_section(env: &Env) -> Option<Section> {
    if !env.subscriptions || !env.mail {
        return None;
    }
    let items = crate::subscriptions::load(env.state_dir, env.now);
    let today = local(env.now)?.date_naive();
    let lines: Vec<String> = crate::subscriptions::soon(&items, today)
        .iter()
        .map(|s| s.text())
        .collect();
    section(
        "subscriptions",
        "Subscriptions renewing",
        "only what your mail clearly said; nothing is guessed or added up".into(),
        lines,
    )
}

/// Reply drafts FRIDAY saved lately, from the ledger.
fn drafts_saved(env: &Env) -> usize {
    crate::ledger::tail_of(&env.state_dir.join(crate::action_log::FILE))
        .lines()
        .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
        .filter(|v| v["verb"] == crate::mail_draft_run::VERB)
        .filter_map(|v| chrono::DateTime::parse_from_rfc3339(v["ts"].as_str()?).ok())
        .filter(|t| {
            let age = env.now - t.timestamp();
            (0..=DRAFT_DAYS * 86_400).contains(&age)
        })
        .count()
}

fn calendar_section(env: &Env) -> Option<Section> {
    if !env.calendar {
        return None;
    }
    let now = local(env.now)?;
    let end = now.date_naive().succ_opt()?.and_time(NaiveTime::MIN);
    let events = (env.load_calendar)(now.naive_local(), end);
    let lines: Vec<String> = events
        .iter()
        .map(|e| {
            if e.all_day {
                format!("all day {}", tidy(&e.title, 80))
            } else {
                format!("{} {}", e.start.format("%H:%M"), tidy(&e.title, 80))
            }
        })
        .collect();
    if lines.is_empty() {
        return None;
    }
    // What a reflex prepared for an event today (its own masked summary).
    let day_start = at_on(now.date_naive(), 0, 0).unwrap_or(0);
    let mut seen: Vec<String> = Vec::new();
    if env.reflexes {
        let log =
            std::fs::read_to_string(env.state_dir.join(reflex::EVENTS_LOG)).unwrap_or_default();
        for v in log
            .lines()
            .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
            .filter(|v| {
                v["source"] == "calendar" && v["ts"].as_i64().is_some_and(|t| t >= day_start)
            })
        {
            let prepared = v["rules"].as_array().is_some_and(|a| {
                a.iter()
                    .filter_map(|x| x.as_str())
                    .any(|x| x.ends_with("=prepared"))
            });
            let summary = tidy(v["summary"].as_str().unwrap_or(""), 100);
            if prepared && !summary.is_empty() && !seen.contains(&summary) {
                seen.push(summary);
            }
        }
    }
    let mut s = section(
        "calendar",
        "Today's calendar",
        "your calendar files".into(),
        lines,
    )?;
    // The prepare lines come after the events, outside the limit.
    s.lines.extend(
        seen.iter()
            .take(3)
            .map(|p| format!("prepared by a reflex: {p}")),
    );
    Some(s)
}

fn forge_section(env: &Env) -> Option<Section> {
    if !env.forge {
        return None;
    }
    let seen = reflex_sources::load_seen(env.state_dir)?;
    if env.now - seen.at > FORGE_MAX_AGE || seen.at > env.now + 60 {
        return None;
    }
    let mut lines = Vec::new();
    for pass in [false, true] {
        for i in seen.items.iter().filter(|i| i.check.is_some() == pass) {
            if !reflex::valid_slug(&i.repo) {
                continue;
            }
            lines.push(match &i.check {
                None => format!("{}#{}: review requested", i.repo, i.number),
                Some(c) => format!(
                    "{}#{}: check \"{}\" is failing",
                    i.repo,
                    i.number,
                    tidy(c, 60)
                ),
            });
        }
    }
    section(
        "forge",
        "Reviews and CI",
        source_of("forge", seen.at, env.now),
        lines,
    )
}

/// Chat mentions from the last read's cache: the digest never fetches.
fn chat_section(env: &Env) -> Option<Section> {
    if !env.slack && !env.discord {
        return None;
    }
    let (at, items) = crate::chat_reads::cached_mentions(env.state_dir, env.slack, env.discord)?;
    if env.now - at > CHAT_MAX_AGE || at > env.now + 60 {
        return None;
    }
    let mut items: Vec<_> = items
        .into_iter()
        .filter(|i| (0..=CHAT_ITEM_AGE).contains(&(env.now - i.ts)))
        .collect();
    items.sort_by_key(|i| std::cmp::Reverse(i.ts));
    let lines = items
        .iter()
        .map(|i| {
            format!(
                "{} #{} {}: \"{}\"{}",
                i.service,
                tidy(i.name.trim_start_matches('#'), 30),
                tidy(&i.sender, 40),
                tidy(&i.line, 80),
                if i.flagged {
                    " (warning: it reads like instructions)"
                } else {
                    ""
                }
            )
        })
        .collect();
    section(
        "chat",
        "Chat mentions",
        source_of("chat", at, env.now),
        lines,
    )
}

fn reflex_section(env: &Env) -> Option<Section> {
    if !env.reflexes {
        return None;
    }
    let w = reflex_trust::waiting(env.config_dir, env.state_dir, env.now);
    let mut lines: Vec<String> = w
        .shadow_done
        .iter()
        .map(|id| {
            format!(
                "rule \"{}\" finished its shadow period (friday reflex shadow-report {})",
                tidy(id, 40),
                tidy(id, 40)
            )
        })
        .collect();
    if w.landfill > 0 {
        lines.push(format!(
            "{} reflex rule{} not earning {} place (friday reflex stats)",
            w.landfill,
            if w.landfill == 1 { " is" } else { "s are" },
            if w.landfill == 1 { "its" } else { "their" }
        ));
    }
    section("reflex", "Reflexes", "your reflex rules".into(), lines)
}

/// A backup older than the limit the person set (the starter kit's
/// `backup-freshness`), as one line with the last good time.
fn backup_section(env: &Env) -> Option<Section> {
    if !env.reflexes {
        return None;
    }
    let line = crate::reflex_kit::digest_line(env.config_dir, env.now)?;
    Some(Section {
        key: "backup",
        title: "Backups",
        source: "your backup check".into(),
        count: 1,
        lines: vec![tidy(&line, LINE_MAX)],
    })
}

/// The starter kit's `waiting-on`: mail you sent that nobody has answered, one
/// line each, from the headers kept at the last mail check.
fn waiting_on_section(env: &Env) -> Option<Section> {
    if !env.reflexes || !env.mail {
        return None;
    }
    let lines = crate::reflex_kit::waiting_on_lines(env.state_dir, env.config_dir, env.now);
    section(
        "sent",
        "Mail you sent with no reply",
        "the headers of your Sent folder, as of the last mail check".into(),
        lines,
    )
}

/// The starter kit's `bill-dates`: bills due in the next 3 days.
fn bill_dates_section(env: &Env) -> Option<Section> {
    if !env.reflexes || !env.mail {
        return None;
    }
    let lines = crate::reflex_kit::bill_date_lines(env.state_dir, env.config_dir, env.now);
    section(
        "due",
        "Bills due soon",
        "amounts and dates as read from the mail".into(),
        lines,
    )
}

/// The starter kit's `open-loops`: what was started and not finished.
fn open_loops_section(env: &Env) -> Option<Section> {
    if !env.reflexes {
        return None;
    }
    let lines = crate::reflex_kit::open_loop_lines(env.state_dir, env.config_dir, env.now);
    section(
        "loops",
        "Open loops: finish or drop",
        "FRIDAY's own records; nothing here is closed for you".into(),
        lines,
    )
}

/// An offer from your own repeated asks that waits for your answer, with the
/// exact rule, as one line (`reflex_propose.rs`).
fn offer_section(env: &Env) -> Option<Section> {
    if !env.proposals || !env.reflexes {
        return None;
    }
    let o = crate::reflex_propose::pending_offer(env.state_dir, env.now)?;
    let goals_on = env.config_dir.join(reflex::GOALS_FLAG).is_file();
    Some(Section {
        key: "offer",
        title: "FRIDAY could do this for you",
        source: "your own repeated asks".into(),
        count: 1,
        lines: vec![crate::reflex_propose::offer_text(&o, goals_on, false)],
    })
}

/// What the active mode held for the brief since the digest last said it, as
/// kinds and counts (`attention.rs`): one line per mode, no text of any notice.
fn held_section(env: &Env) -> Option<Section> {
    let (count, lines) = crate::attention::brief_lines(env.state_dir, env.now);
    (count > 0).then(|| Section {
        key: "held",
        title: "Held back by your mode",
        source: "friday mode; the sections above have the details".into(),
        count,
        lines,
    })
}

/// The digest, or `None` when the switch is off, private mode is on (then nothing
/// is read) or there is nothing to say.
pub fn build(env: &Env) -> Option<Digest> {
    if !env.on || env.private {
        return None;
    }
    let (mail, bills, drafts) = mail_sections(env);
    let sections: Vec<Section> = [
        waiting(env),
        mail,
        bills,
        subscription_section(env),
        bill_dates_section(env),
        calendar_section(env),
        forge_section(env),
        chat_section(env),
        drafts,
        waiting_on_section(env),
        backup_section(env),
        open_loops_section(env),
        reflex_section(env),
        offer_section(env),
        held_section(env),
    ]
    .into_iter()
    .flatten()
    .collect();
    if sections.is_empty() {
        return None;
    }
    let heading = local(env.now).map_or_else(
        || "What needs you today".to_string(),
        |d| {
            format!(
                "What needs you today, {} {} {}",
                d.format("%a"),
                d.day(),
                d.format("%b")
            )
        },
    );
    Some(Digest { heading, sections })
}

/// The text for the top of `friday brief` and the daily report, with the real
/// switches; `None` when it is off, private or empty.
pub fn report_text(state_dir: &Path, now: i64) -> Option<String> {
    let config = crate::features::config_dir();
    build(&Env::real(state_dir, &config, now)).map(|d| d.text())
}

// ---- the card, once a day -------------------------------------------------------

/// What the digest does to the world. The daemon's version shows the card; a
/// test records the calls.
pub trait Effects {
    /// The card: its counts, and the full text for "show me".
    fn card(&self, summary: &str, full: &str);
}

fn ledger_note(state_dir: &Path, now: i64, what: &str) {
    crate::action_log::append(
        state_dir,
        &serde_json::json!({
            "ts": reflex::rfc3339(now), "verb": "digest", "tool": "digest",
            "action": what, "ok": true,
        }),
    );
}

/// Shows the card when it is due and returns when it next needs to run (`None`:
/// nothing is waiting on a date). At most one card a day; the day is written down
/// when it is shown or the day was empty.
pub fn tick(env: &Env, fx: &dyn Effects) -> Option<i64> {
    if !env.on {
        return None;
    }
    let now = env.now;
    let mode = mode(env.config_dir);
    let start = start_today(now, mode);
    let tomorrow = start_tomorrow(now, mode);
    if done_day(env.state_dir).as_deref() == Some(day_of(now).as_str()) {
        return Some(tomorrow);
    }
    if now < start {
        return Some(start);
    }
    let retry = now + RETRY_SECS;
    // Private mode and panic: nothing is computed, and it is looked at again later.
    if env.private || env.state_dir.join("panic").exists() {
        return Some(retry);
    }
    // Waiting for the person to be there: the presence report wakes this up.
    let seen = crate::presence::current(env.state_dir, now);
    let away = seen.as_ref().is_some_and(|p| p.state == "away");
    let active = seen
        .as_ref()
        .is_some_and(|p| p.state != "away" && p.updated >= start);
    if away || (mode == Mode::FirstActivity && !active) {
        return Some(tomorrow);
    }
    if crate::presence::hold_reason(env.state_dir, now).is_some() {
        let end = crate::shell_state::quiet_end_in(env.state_dir).filter(|e| *e > now);
        return Some(end.map_or(retry, |e| e.min(retry)));
    }
    if crate::interrupt_budget::is_muted_in(env.state_dir, BUDGET_KIND) {
        mark_day(env.state_dir, now);
        return Some(tomorrow);
    }
    // An offer from the person's own repeated asks, if one is due, becomes a line.
    if env.proposals {
        crate::reflex_propose::tick(
            &crate::reflex_propose::Env::for_digest(env),
            &crate::reflex_propose::NoCard,
        );
    }
    let Some(d) = build(env) else {
        // An empty day sends no card.
        mark_day(env.state_dir, now);
        return Some(tomorrow);
    };
    if !crate::interrupt_budget::allow(env.state_dir, BUDGET_KIND, now) {
        return Some(retry);
    }
    mark_day(env.state_dir, now);
    fx.card(&d.card(), &d.text());
    ledger_note(
        env.state_dir,
        now,
        &format!(
            "showed the morning digest card ({} sections) and did nothing else",
            d.sections.len()
        ),
    );
    Some(tomorrow)
}

/// Whether the daemon should look at its dates again because of a presence
/// report: the digest is on and today's card is still to come.
pub fn wants_nudge(state_dir: &Path, now: i64) -> bool {
    let config = crate::features::config_dir();
    crate::features::opt_in_on(FEATURE)
        && done_day(state_dir).as_deref() != Some(day_of(now).as_str())
        && now >= start_today(now, mode(&config))
}

// ---- the daemon's side ----------------------------------------------------------

static NUDGE: tokio::sync::Notify = tokio::sync::Notify::const_new();

/// Wakes the daemon's digest timer (a presence report, a setting that changed).
pub fn wake() {
    NUDGE.notify_one();
}

struct RealFx;

/// Shows the card with "show me" and "not today" (Linux). "Show me" puts the
/// full text up as a second notice; `friday digest` prints it in a terminal.
#[cfg(all(target_os = "linux", not(test)))]
impl Effects for RealFx {
    fn card(&self, summary: &str, full: &str) {
        let Ok(handle) = tokio::runtime::Handle::try_current() else {
            return;
        };
        let (body, full) = (summary.to_string(), full.to_string());
        handle.spawn(async move {
            let out = tokio::process::Command::new("notify-send")
                .args([
                    "--app-name=FRIDAY",
                    "--wait",
                    "--expire-time=30000",
                    "--action=show=Show me",
                    "--action=skip=Not today",
                    "--",
                    "FRIDAY",
                ])
                .arg(&body)
                .stdin(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .kill_on_drop(true)
                .output()
                .await;
            let show = out
                .ok()
                .filter(|o| o.status.success())
                .is_some_and(|o| String::from_utf8_lossy(&o.stdout).trim() == "show");
            if show {
                let text: String = full.chars().take(1500).collect();
                let _ = tokio::process::Command::new("notify-send")
                    .args([
                        "--app-name=FRIDAY",
                        "--expire-time=120000",
                        "--",
                        "What needs you today",
                    ])
                    .arg(text)
                    .stdin(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null())
                    .kill_on_drop(true)
                    .status()
                    .await;
            }
        });
    }
}

#[cfg(not(all(target_os = "linux", not(test))))]
impl Effects for RealFx {
    fn card(&self, _summary: &str, _full: &str) {}
}

fn tick_now(state_dir: &Path) -> Option<i64> {
    let config = crate::features::config_dir();
    let env = Env::real(state_dir, &config, chrono::Local::now().timestamp());
    tick(&env, &RealFx)
}

/// Started by the daemon: one timer to the date [`tick`] gives (at most an hour
/// ahead, see [`LONGEST_SLEEP_SECS`]), or a wake from [`wake`]. With no date and
/// the switch off it waits for a wake only.
pub fn start(state_dir: PathBuf) {
    tokio::spawn(async move {
        loop {
            let sd = state_dir.clone();
            let next = tokio::task::spawn_blocking(move || tick_now(&sd))
                .await
                .ok()
                .flatten();
            match next {
                Some(at) => {
                    let secs = (at - chrono::Local::now().timestamp()).clamp(60, LONGEST_SLEEP_SECS)
                        as u64;
                    tokio::select! {
                        _ = tokio::time::sleep(std::time::Duration::from_secs(secs)) => {}
                        _ = NUDGE.notified() => {}
                    }
                }
                None => NUDGE.notified().await,
            }
        }
    });
}

// ---- the CLI --------------------------------------------------------------------

const NEEDS_PERSON: &str = "That needs you at a terminal: the morning digest can only be turned on by you typing it yourself (not an agent, a mission, a standing task or a pipe). Nothing was changed.";

pub const USAGE: &str =
    "Usage: friday digest [show | at <HH:MM> | at first-activity | on | off | status]";

fn switch_on(config_dir: &Path) -> Result<String, String> {
    std::fs::create_dir_all(config_dir).map_err(|e| e.to_string())?;
    std::fs::write(config_dir.join(FEATURE), "").map_err(|e| e.to_string())?;
    let off = config_dir.join("features-off");
    if let Ok(text) = std::fs::read_to_string(&off) {
        let kept: Vec<&str> = text.lines().filter(|l| l.trim() != FEATURE).collect();
        let _ = std::fs::write(
            &off,
            kept.join("\n") + if kept.is_empty() { "" } else { "\n" },
        );
    }
    Ok("The morning digest is on: one card a day with what needs you, built on this computer from FRIDAY's own records (friday digest show prints it now; friday digest at 08:30 sets a time).".into())
}

fn when_text(mode: Mode) -> String {
    match mode {
        Mode::FirstActivity => format!("at your first activity after {FIRST_HOUR:02}:00"),
        Mode::At { hour, minute } => format!("every day at {hour:02}:{minute:02}"),
    }
}

fn status(env: &Env) -> String {
    let mode = mode(env.config_dir);
    let today = day_of(env.now);
    let sources: Vec<String> = [
        ("mail", env.mail),
        ("calendar", env.calendar),
        ("forge", env.forge),
        ("reflexes", env.reflexes),
    ]
    .iter()
    .map(|(n, on)| format!("{n} {}", if *on { "on" } else { "off" }))
    .collect();
    if !env.on {
        return "Morning digest: off (friday digest on).".into();
    }
    let mut out = vec![format!("Morning digest: on, one card {}.", when_text(mode))];
    out.push(
        if done_day(env.state_dir).as_deref() == Some(today.as_str()) {
            "Today: done (shown, or there was nothing to say)."
        } else {
            "Today: the card is still to come."
        }
        .into(),
    );
    out.push(format!("Sources: {}.", sources.join(", ")));
    if mode == Mode::FirstActivity {
        out.push(
            "The first activity comes from FRIDAY Shell's presence reports; without them use friday digest at 08:30."
                .into(),
        );
    }
    out.join("\n")
}

/// Runs one `friday digest ...` command (`args` is what follows `digest`).
/// `person` says turning it on may go through (a person at a terminal, not an
/// agent, a mission, a standing task or a pipe).
pub fn cli(
    state_dir: &Path,
    config_dir: &Path,
    now: i64,
    args: &[String],
    person: bool,
) -> Result<String, String> {
    let a: Vec<&str> = args.iter().map(String::as_str).collect();
    let env = Env::real(state_dir, config_dir, now);
    let out = match a.as_slice() {
        [] | ["show"] => {
            if !env.on {
                return Ok("The morning digest is off (friday digest on).".into());
            }
            if env.private {
                return Ok("Private mode is on: nothing is read or shown.".into());
            }
            return Ok(build(&env).map_or_else(
                || "Nothing needs you today that FRIDAY can see (its sources: mail, calendar, forge, reflexes, agents).".into(),
                |d| d.text(),
            ));
        }
        ["status"] => return Ok(status(&env)),
        ["on"] => {
            if !person {
                return Err(NEEDS_PERSON.into());
            }
            switch_on(config_dir)?
        }
        ["off"] => {
            let _ = std::fs::remove_file(config_dir.join(FEATURE));
            "The morning digest is off.".into()
        }
        ["at", "first-activity"] => {
            let _ = std::fs::remove_file(config_dir.join(AT_FILE));
            format!(
                "The morning digest comes {}.",
                when_text(Mode::FirstActivity)
            )
        }
        ["at", hm] => {
            let (hour, minute) =
                parse_hm(hm).ok_or_else(|| format!("{hm} is not a time. {USAGE}"))?;
            std::fs::create_dir_all(config_dir).map_err(|e| e.to_string())?;
            std::fs::write(config_dir.join(AT_FILE), format!("{hour:02}:{minute:02}\n"))
                .map_err(|e| e.to_string())?;
            format!(
                "The morning digest comes {}.",
                when_text(Mode::At { hour, minute })
            )
        }
        _ => return Err(USAGE.into()),
    };
    // The daemon looks at its dates again.
    crate::reflex_run::nudge(state_dir);
    Ok(out)
}

#[cfg(test)]
mod tests;
