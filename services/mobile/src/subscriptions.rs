//! The subscription list (switch: `subscription-list`, off until you turn it
//! on; `docs/roadmap/proactive-ideas.md`, MON2, the cautious version).
//!
//! It lists only what one mail CLEARLY says, read from the mails the mail triage
//! already reads (`friday mail triage`: the `mail.read` and `mail.triage` grants,
//! the granted folders, the guarded text extraction). It never opens a mailbox,
//! a link or the network by itself.
//!
//! * a charge: one sentence with a charge statement ("you were charged", "payment
//!   received", "receipt for") and exactly one amount with its currency, in a mail
//!   about a subscription, a membership or a plan. The date is the one the
//!   sentence names, or else the mail's own date (and the list says which);
//! * a renewal: one sentence that says the subscription renews (or will be
//!   charged) on exactly one date that states its year. The amount is added only
//!   when the same sentence names one.
//!
//! Each item keeps the shop's domain (the sender's), the amount and currency, the
//! date, the date of the mail, and the sentence it came from (masked: secrets,
//! links and addresses taken out, cut short). Nothing else of the mail is kept.
//!
//! What it never does: add anything up (no monthly or yearly total, no
//! conversion between currencies), guess a renewal date from a pattern or from a
//! year that is not written, list a mail that is marketing (a discount, an
//! offer, a sale, a free trial anywhere in it), a sentence that is conditional
//! ("if you do not cancel", "may renew"), or a mail that carries a warning sign
//! (a different Reply-To, a look-alike sender, hidden text, text that reads like
//! instructions), and act: it cancels nothing and opens no link. Private mode
//! computes and shows nothing. `friday subscriptions forget <domain>` drops a
//! shop. The renewal inside the next week is one line of the morning digest.

use std::path::Path;
use std::sync::OnceLock;

use chrono::NaiveDate;
use fancy_regex::Regex;
use serde::{Deserialize, Serialize};

use crate::mail_message::MailMessage;
use crate::mail_triage::{find_amounts, find_dates_stated, show_amount, warnings};

pub const FEATURE: &str = "subscription-list";
pub const FILE: &str = "subscriptions.jsonl";
/// Items older than this are dropped.
const KEEP_DAYS: i64 = 400;
/// The most items kept.
const KEEP_MAX: usize = 400;
/// Most characters of the mail text read.
const SCAN: usize = 8_000;
/// Most characters of a kept sentence.
const LINE_MAX: usize = 140;
/// A renewal this many days ahead or fewer is a digest line.
pub const SOON_DAYS: i64 = 7;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// A charge the mail says was made.
    Charge,
    /// A renewal the mail says is coming on a date.
    Renewal,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Item {
    /// The mail's id: one mail gives at most one item of each kind.
    pub id: String,
    /// The sender's domain, as it is written in the mail.
    pub domain: String,
    pub kind: Kind,
    /// Minor units and an ISO currency code, as the mail wrote them.
    pub amount: Option<(i64, String)>,
    /// The day of the charge, or the day of the renewal.
    pub on: NaiveDate,
    /// For a charge: whether the sentence named the day (else it is the mail's date).
    pub stated: bool,
    /// The mail's own date (unix seconds).
    pub mail_date: Option<i64>,
    /// The sentence it came from, masked.
    pub line: String,
    /// When it was read (unix seconds).
    pub ts: i64,
}

macro_rules! rx {
    ($p:expr) => {{
        static R: OnceLock<Regex> = OnceLock::new();
        R.get_or_init(|| Regex::new($p).expect("a fixed pattern"))
    }};
}

fn is(re: &Regex, s: &str) -> bool {
    re.is_match(s).unwrap_or(false)
}

// ---- reading one mail --------------------------------------------------------

/// The sender's domain when it is a plain one, else `None`.
fn domain_of(addr: &str) -> Option<String> {
    let d = addr.rsplit_once('@')?.1.trim().to_lowercase();
    let ok = d.len() <= 80
        && d.contains('.')
        && !d.starts_with(['.', '-'])
        && !d.ends_with(['.', '-'])
        && d.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-');
    ok.then_some(d)
}

/// A sentence for the list: secrets, links and addresses taken out, one line,
/// cut to [`LINE_MAX`].
fn mask_line(s: &str) -> String {
    let (masked, _) = friday_goal_execution::mask_secrets(s);
    let no_links = rx!(r"(?i)(https?://|www\.)\S+").replace_all(&masked, "[link]");
    let no_addr = rx!(r"\S+@\S+").replace_all(&no_links, "[address]");
    let one: String = no_addr
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let words: Vec<&str> = one.split_whitespace().collect();
    words.join(" ").chars().take(LINE_MAX).collect()
}

/// The text as sentences, the subject first. A sentence ends at ". ", "! " or
/// "? " before a capital letter, or at a line break.
fn sentences(subject: &str, text: &str) -> Vec<String> {
    let mut out = vec![subject.trim().to_string()];
    for line in text.lines() {
        for s in rx!(r"(?<=[.!?])\s+(?=[A-Z])")
            .split(line)
            .flatten()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            out.push(s.to_string());
        }
    }
    out
}

/// Whether a sentence is conditional, promotional or about a trial or a failed
/// or future payment: not a clear statement.
fn doubtful(s: &str) -> bool {
    is(
        rx!(
            r"(?i)\b(if|unless|may|might|could|would|should|whether|offer|offers|sale|save|saving|discount|promo|coupon|trial|upgrade|limited time|when you|once you|after you|failed|declined|unsuccessful|overdue|unable|could not|couldn't)\b|%"
        ),
        s,
    )
}

/// Whether the mail as a whole is a promotion: then no sentence of it counts,
/// whatever it says next to the offer.
fn promotion(subject: &str, text: &str) -> bool {
    let all = format!("{subject}\n{text}");
    is(
        rx!(
            r"(?i)\b(discount|promo\w*|coupon|limited[- ]time|special offer|offer ends|free trial|sale|upgrade (now|today))\b|\bsave\s+(up to\s+)?[$\x{20ac}\x{a3}]?\d|\d\s*%\s*off"
        ),
        &all,
    )
}

/// The one amount a sentence names (the same amount twice counts once), if there
/// is exactly one.
fn one_amount(s: &str) -> Option<(i64, String)> {
    let mut all: Vec<(i64, String)> = find_amounts(s)
        .into_iter()
        .map(|(_, v, c)| (v, c))
        .collect();
    all.sort();
    all.dedup();
    (all.len() == 1).then(|| all.remove(0))
}

fn utc_day(ts: i64) -> Option<NaiveDate> {
    chrono::DateTime::from_timestamp(ts, 0).map(|d| d.date_naive())
}

/// What one mail clearly says, as items; nothing for anything doubtful. `now`
/// is when it was read.
pub fn extract(m: &MailMessage, now: i64) -> Vec<Item> {
    let Some(domain) = domain_of(&m.from.addr) else {
        return Vec::new();
    };
    // A warning sign, or a bulk or list mail, is never read for this.
    if !warnings(m, &m.inspection).is_empty() || m.hints.list_unsubscribe || m.hints.bulk {
        return Vec::new();
    }
    let text: String = m.inspection.text.chars().take(SCAN).collect();
    if promotion(&m.subject, &text) {
        return Vec::new();
    }
    let all = sentences(&m.subject, &text);
    let about_a_plan = all.iter().any(|s| {
        is(
            rx!(
                r"(?i)\b(subscription|subscriptions|membership|subscribed|recurring|monthly plan|annual plan|yearly plan|your plan|auto-?renew\w*)\b"
            ),
            s,
        )
    });
    let mut out: Vec<Item> = Vec::new();
    let mut push = |kind: Kind, amount, on, stated, line: &str| {
        if out.iter().any(|i| i.kind == kind) {
            return; // the first clear sentence of each kind
        }
        out.push(Item {
            id: m.id.clone(),
            domain: domain.clone(),
            kind,
            amount,
            on,
            stated,
            mail_date: m.date,
            line: mask_line(line),
            ts: now,
        });
    };
    for s in &all {
        if s.is_empty() || s.chars().count() > 400 || doubtful(s) {
            continue;
        }
        let dates = {
            let mut d: Vec<NaiveDate> = find_dates_stated(s).into_iter().map(|(_, d)| d).collect();
            d.sort();
            d.dedup();
            d
        };
        let renews = is(
            rx!(
                r"(?i)\b(renews|will renew|will automatically renew|auto-?renews|automatically renews|renewal date|next (billing|payment|charge) date|will be (charged|billed))\b"
            ),
            s,
        );
        if renews {
            if let [on] = dates[..] {
                push(Kind::Renewal, one_amount(s), on, true, s);
            }
            continue;
        }
        let charged = is(
            rx!(
                r"(?i)\b(you were charged|you've been charged|you have been charged|we charged|we've charged|was charged|has been charged|payment received|payment successful|payment processed|thanks? for your payment|receipt for|amount charged|charged to your|billed to your)\b"
            ),
            s,
        );
        if charged && about_a_plan {
            let Some(amount) = one_amount(s) else {
                continue;
            };
            match dates[..] {
                [on] => push(Kind::Charge, Some(amount), on, true, s),
                [] => {
                    if let Some(on) = m.date.and_then(utc_day) {
                        push(Kind::Charge, Some(amount), on, false, s);
                    }
                }
                _ => {}
            }
        }
    }
    out
}

// ---- the file -----------------------------------------------------------------

fn path_in(dir: &Path) -> std::path::PathBuf {
    dir.join(FILE)
}

/// The items, without those older than [`KEEP_DAYS`] or unreadable.
pub fn load(dir: &Path, now: i64) -> Vec<Item> {
    std::fs::read_to_string(path_in(dir))
        .unwrap_or_default()
        .lines()
        .filter_map(|l| serde_json::from_str::<Item>(l).ok())
        .filter(|i| now - i.ts <= KEEP_DAYS * 86_400)
        .collect()
}

fn save(dir: &Path, items: &[Item]) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let mut text = String::new();
    for i in items {
        text += &serde_json::to_string(i).map_err(|e| e.to_string())?;
        text.push('\n');
    }
    let tmp = dir.join(format!("{FILE}.tmp"));
    std::fs::write(&tmp, text).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600));
    }
    std::fs::rename(&tmp, path_in(dir)).map_err(|e| e.to_string())
}

/// Adds items read from mails (one per mail id and kind; a mail read again
/// replaces its own). Returns how many items there are now from these mails.
pub fn add(dir: &Path, found: Vec<Item>, now: i64) -> Result<usize, String> {
    if found.is_empty() {
        return Ok(0);
    }
    let n = found.len();
    let mut items = load(dir, now);
    items.retain(|o| !found.iter().any(|f| f.id == o.id && f.kind == o.kind));
    items.extend(found);
    items.sort_by(|a, b| a.ts.cmp(&b.ts).then(a.id.cmp(&b.id)));
    let skip = items.len().saturating_sub(KEEP_MAX);
    save(dir, &items[skip..])?;
    Ok(n)
}

/// `friday subscriptions forget <domain>`: the shop and its subdomains.
pub fn forget(dir: &Path, now: i64, domain: &str) -> Result<String, String> {
    let d = domain.trim().trim_start_matches('@').to_lowercase();
    if d.is_empty() || !d.contains('.') {
        return Err("Forget which shop? Give its domain, as friday subscriptions list shows it (for example shop.example.com).".into());
    }
    let items = load(dir, now);
    let before = items.len();
    let kept: Vec<Item> = items
        .into_iter()
        .filter(|i| !(i.domain == d || i.domain.ends_with(&format!(".{d}"))))
        .collect();
    let gone = before - kept.len();
    if gone == 0 {
        return Ok(format!("Nothing from {d} is on the list."));
    }
    save(dir, &kept)?;
    Ok(format!(
        "Forgot {gone} item(s) from {d}. They come back only if friday mail triage --refresh reads that mail again."
    ))
}

// ---- showing it ---------------------------------------------------------------

fn amount_text(a: &Option<(i64, String)>) -> String {
    a.as_ref()
        .map_or_else(String::new, |(v, c)| show_amount(*v, c))
}

fn mail_day(ts: Option<i64>) -> String {
    ts.and_then(utc_day)
        .map_or_else(|| "a mail".to_string(), |d| format!("the mail of {d}"))
}

/// The newest of each kind for a shop: by the mail's date, then when it was read.
fn newest<'a>(items: &[&'a Item], kind: Kind) -> Option<&'a Item> {
    items
        .iter()
        .filter(|i| i.kind == kind)
        .max_by_key(|i| (i.mail_date.unwrap_or(0), i.ts, i.on))
        .copied()
}

fn domains(items: &[Item]) -> Vec<String> {
    let mut d: Vec<String> = items.iter().map(|i| i.domain.clone()).collect();
    d.sort();
    d.dedup();
    d
}

/// `friday subscriptions list`: per shop, the newest charge and the newest
/// stated renewal, each with the mail it was read from. Nothing is added up.
pub fn list_text(items: &[Item]) -> String {
    if items.is_empty() {
        return "No subscription is listed. It lists only what a mail clearly says (a receipt, or a notice that it renews on a date), read when you run friday mail triage.".into();
    }
    let mut out = vec![
        "Subscriptions, as your mail clearly says (nothing is added up, guessed or acted on):"
            .to_string(),
    ];
    for d in domains(items) {
        let mine: Vec<&Item> = items.iter().filter(|i| i.domain == d).collect();
        out.push(d);
        if let Some(r) = newest(&mine, Kind::Renewal) {
            let amount = amount_text(&r.amount);
            let amount = if amount.is_empty() {
                String::new()
            } else {
                format!(", {amount}")
            };
            out.push(format!(
                "  renews on {}{amount} (as read from {})\n    \"{}\"",
                r.on,
                mail_day(r.mail_date),
                r.line
            ));
        }
        if let Some(c) = newest(&mine, Kind::Charge) {
            let by = if c.stated {
                "the mail names the day"
            } else {
                "the day is the mail's own date"
            };
            out.push(format!(
                "  charged {} on {} ({by}; as read from {})\n    \"{}\"",
                amount_text(&c.amount),
                c.on,
                mail_day(c.mail_date),
                c.line
            ));
        }
    }
    out.push("(Mail text is data from outside. Nothing was cancelled, opened or sent. friday subscriptions forget <domain> drops a shop.)".into());
    out.join("\n")
}

/// `friday subscriptions status`.
pub fn status_text(on: bool, items: &[Item], private: bool) -> String {
    if !on {
        return "Subscription list: off (friday feature subscription-list on). Nothing reads your mail for it.".into();
    }
    let shops = domains(items).len();
    let mut out = vec![format!(
        "Subscription list: on, {} item(s) from {shops} shop(s).",
        items.len()
    )];
    out.push("It is filled by friday mail triage (mails already sorted are read again with --refresh) and never reads mail, opens a link or uses the network by itself.".into());
    if private {
        out.push("Private mode is on: nothing is computed or shown.".into());
    }
    out.join("\n")
}

/// A renewal inside the next [`SOON_DAYS`] days, for the morning digest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Soon {
    pub domain: String,
    pub on: NaiveDate,
    pub days: i64,
    pub amount: Option<(i64, String)>,
    pub mail_date: Option<i64>,
}

/// Per shop, the newest stated renewal when it falls from `today` to
/// [`SOON_DAYS`] days ahead; soonest first.
pub fn soon(items: &[Item], today: NaiveDate) -> Vec<Soon> {
    let mut out: Vec<Soon> = domains(items)
        .into_iter()
        .filter_map(|d| {
            let mine: Vec<&Item> = items.iter().filter(|i| i.domain == d).collect();
            let r = newest(&mine, Kind::Renewal)?;
            let days = (r.on - today).num_days();
            (0..=SOON_DAYS).contains(&days).then(|| Soon {
                domain: d,
                on: r.on,
                days,
                amount: r.amount.clone(),
                mail_date: r.mail_date,
            })
        })
        .collect();
    out.sort_by(|a, b| (a.on, &a.domain).cmp(&(b.on, &b.domain)));
    out
}

impl Soon {
    /// "renews in 3 days: shop.example, 9.99 USD, as read from the mail of 2026-12-02".
    pub fn text(&self) -> String {
        let when = match self.days {
            0 => "renews today".to_string(),
            1 => "renews tomorrow".to_string(),
            n => format!("renews in {n} days"),
        };
        let amount = amount_text(&self.amount);
        let amount = if amount.is_empty() {
            String::new()
        } else {
            format!(", {amount}")
        };
        format!(
            "{when}: {}{amount}, as read from {}",
            self.domain,
            mail_day(self.mail_date)
        )
    }
}

/// Runs one `friday subscriptions ...` command (`args` is what follows), with the
/// real private-mode state.
pub fn cli(
    state_dir: &Path,
    config_dir: &Path,
    now: i64,
    args: &[String],
) -> Result<String, String> {
    let private = crate::reflex_run::private_now(state_dir, config_dir);
    cli_with(state_dir, config_dir, now, args, private)
}

/// [`cli`] with private mode given.
pub fn cli_with(
    state_dir: &Path,
    config_dir: &Path,
    now: i64,
    args: &[String],
    private: bool,
) -> Result<String, String> {
    let on = crate::features::opt_in_on_dir(config_dir, FEATURE);
    let a: Vec<&str> = args.iter().map(String::as_str).collect();
    match a.as_slice() {
        [] | ["list"] => {
            if !on {
                return Ok("The subscription list is off (friday feature subscription-list on). Nothing reads your mail for it.".into());
            }
            if private {
                return Ok("Private mode is on: nothing is computed or shown.".into());
            }
            Ok(list_text(&load(state_dir, now)))
        }
        ["status"] => Ok(status_text(on, &load(state_dir, now), private)),
        ["forget", domain] => forget(state_dir, now, domain),
        _ => Err("Usage: friday subscriptions [list | forget <domain> | status]".into()),
    }
}
