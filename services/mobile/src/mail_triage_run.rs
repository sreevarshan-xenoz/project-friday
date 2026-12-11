//! `friday mail triage` and `friday mail forget` (step 3 of
//! `docs/roadmap/integrations.md`): reads the newest mails of the granted
//! folders through the existing read-only IMAP client, sorts them with
//! `mail_triage`, keeps the structured results in `mail-triage.jsonl` (state
//! folder) and prints them in groups.
//!
//! The cache holds the result, the mail id, the From address, the subject
//! (masked, at most 80 characters) and the date: never a mail body. Entries
//! older than 30 days are dropped, and `friday mail forget` clears the file.
//!
//! When a granted folder is the Sent folder, the headers the run already reads
//! from it (never a body: your own mail is not even fetched whole) are also kept
//! in `mail-sent.jsonl`, for the `waiting-on` reflex: the recipient's domain, the
//! masked subject, the date and a hash of the thread, and whether anyone has
//! written in that thread since. Nothing is read from a folder you did not grant.
//! Nothing here sends, changes or deletes mail. Sorting needs the person's
//! `mail.triage` grant for the account and folder (besides `mail.read`).

use std::collections::{HashMap, HashSet};
use std::path::Path;

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use crate::mail_accounts::{self, Account, Env, NEWEST};
use crate::mail_caps::{self, Cap, Ctx, Grant, Grants, Inference, Role};
use crate::mail_imap::{self, Login, ReadPermit};
use crate::mail_message::{self, MailMessage};
use crate::mail_triage::{
    self, show_amount, Category, Context, Engine, HttpModel, ModelClient, ModelStage, Source,
    Triage,
};

pub const FILE: &str = "mail-triage.jsonl";
pub const SENT_FILE: &str = "mail-sent.jsonl";
pub const KEEP_DAYS: i64 = 30;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    pub id: String,
    /// The address only.
    pub from: String,
    /// Masked, at most 80 characters.
    pub subject: String,
    pub date: Option<i64>,
    /// When it was sorted (unix seconds).
    pub ts: i64,
    pub triage: Triage,
}

fn path_in(dir: &Path) -> std::path::PathBuf {
    dir.join(FILE)
}

/// The cache, without lines that are older than [`KEEP_DAYS`] or unreadable.
pub fn load(dir: &Path, now: i64) -> Vec<Entry> {
    let text = std::fs::read_to_string(path_in(dir)).unwrap_or_default();
    text.lines()
        .filter_map(|l| serde_json::from_str::<Entry>(l).ok())
        .filter(|e| now - e.ts <= KEEP_DAYS * 86_400)
        .collect()
}

/// Writes the cache (newest result per id, old ones dropped) in one step.
pub fn save(dir: &Path, entries: &[Entry], now: i64) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let mut by_id: HashMap<&str, &Entry> = HashMap::new();
    for e in entries {
        if now - e.ts <= KEEP_DAYS * 86_400 {
            by_id.insert(&e.id, e);
        }
    }
    let mut keep: Vec<&&Entry> = by_id.values().collect();
    keep.sort_by(|a, b| a.ts.cmp(&b.ts).then(a.id.cmp(&b.id)));
    let mut text = String::new();
    for e in keep {
        text += &serde_json::to_string(e).map_err(|e| e.to_string())?;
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

/// A mail you sent, from its headers only.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Sent {
    pub id: String,
    /// A hash of the thread (its References, In-Reply-To or Message-ID, or the
    /// subject): enough to tell that a mail belongs to it, nothing to read.
    pub thread: String,
    /// The domain of the first recipient.
    pub domain: String,
    /// Masked, at most 80 characters.
    pub subject: String,
    pub date: i64,
    /// When it was recorded (unix seconds).
    pub ts: i64,
    /// Someone else wrote in the thread after it.
    #[serde(default)]
    pub replied: bool,
}

/// The mails you sent that are still kept, without lines that are older than
/// [`KEEP_DAYS`] or unreadable.
pub fn load_sent(dir: &Path, now: i64) -> Vec<Sent> {
    std::fs::read_to_string(dir.join(SENT_FILE))
        .unwrap_or_default()
        .lines()
        .filter_map(|l| serde_json::from_str::<Sent>(l).ok())
        .filter(|e| now - e.ts <= KEEP_DAYS * 86_400)
        .collect()
}

fn save_sent(dir: &Path, all: &[Sent]) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let mut text = String::new();
    for e in all {
        text += &serde_json::to_string(e).map_err(|e| e.to_string())?;
        text.push('\n');
    }
    let tmp = dir.join(format!("{SENT_FILE}.tmp"));
    std::fs::write(&tmp, text).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600));
    }
    std::fs::rename(&tmp, dir.join(SENT_FILE)).map_err(|e| e.to_string())
}

/// Whether a folder is the Sent folder, by its name (the last part of the path).
pub fn is_sent_folder(name: &str) -> bool {
    let last = name
        .rsplit(['/', '.'])
        .next()
        .unwrap_or(name)
        .trim()
        .to_lowercase();
    matches!(
        last.as_str(),
        "sent" | "sent items" | "sent mail" | "sent messages"
    )
}

/// Keeps what the newest headers of one account's granted folders say about
/// mail you sent (`seen`: folder name, headers). A mail in a Sent folder that is
/// from you to someone else is recorded once; a mail from someone else in any
/// folder, dated after it and in its thread, marks it answered.
pub fn record_sent(
    dir: &Path,
    me: &[String],
    seen: &[(&str, &[MailMessage])],
    now: i64,
) -> Result<(), String> {
    let mut all = load_sent(dir, now);
    let before = all.clone();
    let is_me = |a: &str| me.iter().any(|m| m == &a.to_lowercase());
    let mut incoming: HashMap<String, i64> = HashMap::new();
    for (_, msgs) in seen {
        for m in msgs.iter().filter(|m| !is_me(&m.from.addr)) {
            if let Some(d) = m.date {
                let t = incoming
                    .entry(crate::reflex_run::short_hash(&m.thread_key))
                    .or_insert(d);
                *t = (*t).max(d);
            }
        }
    }
    for (_, msgs) in seen.iter().filter(|(f, _)| is_sent_folder(f)) {
        for m in msgs.iter().filter(|m| is_me(&m.from.addr)) {
            let (Some(date), Some(to)) = (
                m.date,
                m.to.iter().find(|a| !is_me(&a.addr)).map(|a| &a.addr),
            ) else {
                continue;
            };
            let domain = to.rsplit_once('@').map(|(_, d)| d.trim().to_lowercase());
            let Some(domain) = domain.filter(|d| {
                d.len() <= 60
                    && d.contains('.')
                    && d.chars()
                        .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
            }) else {
                continue;
            };
            if m.hints.auto_submitted || m.hints.bulk || all.iter().any(|e| e.id == m.id) {
                continue;
            }
            all.push(Sent {
                id: m.id.clone(),
                thread: crate::reflex_run::short_hash(&m.thread_key),
                domain,
                subject: crate::reflex::name_of(&mail_triage::masked_subject(&m.subject), 80),
                date,
                ts: now,
                replied: false,
            });
        }
    }
    for e in all.iter_mut().filter(|e| !e.replied) {
        if incoming.get(&e.thread).is_some_and(|d| *d > e.date) {
            e.replied = true;
        }
    }
    if all == before {
        return Ok(());
    }
    save_sent(dir, &all)
}

/// `friday mail forget`.
pub fn forget(dir: &Path) -> Result<String, String> {
    let _ = std::fs::remove_file(dir.join(SENT_FILE));
    let n = std::fs::read_to_string(path_in(dir))
        .map(|t| t.lines().filter(|l| !l.trim().is_empty()).count())
        .unwrap_or(0);
    match std::fs::remove_file(path_in(dir)) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(format!("{FILE}: {e}")),
    }
    Ok(format!(
        "Forgot {n} sorted mail(s) and the headers kept of mail you sent. Nothing else was kept: FRIDAY never stores mail text."
    ))
}

/// Whether the person's `mail.triage` grant covers every folder of the account.
pub fn triage_granted(dir: &Path, a: &Account, now: i64) -> bool {
    let grants = mail_caps::load_in(dir).unwrap_or_default();
    a.folders
        .iter()
        .all(|f| triage_decision(&grants, now, true, &a.account, f).is_ok())
}

fn triage_decision(
    grants: &Grants,
    now: i64,
    on: bool,
    account: &str,
    folder: &str,
) -> Result<(), String> {
    match mail_caps::decide(
        Cap::MailTriage,
        &Ctx {
            grants,
            now,
            on,
            role: Role::Main,
            inference: Inference::Local,
            private_mode: false,
            mission: None,
            account,
            folder: Some(folder),
            recipient: None,
            used_today: 0,
        },
    ) {
        mail_caps::Decision::Allow => Ok(()),
        mail_caps::Decision::Deny(why) => Err(why.to_string()),
    }
}

/// Called by `friday mail connect` when the person says yes to sorting: the
/// person's `mail.triage` grant for that account and its folders.
pub fn grant_triage(env: &Env<'_>, account: &str) -> Result<String, String> {
    let account = account.trim().to_lowercase();
    let a = mail_accounts::load_in(env.dir)?
        .accounts
        .into_iter()
        .find(|x| x.account == account)
        .ok_or_else(|| {
            format!("There is no connected account {account} (friday mail accounts).")
        })?;
    mail_caps::add_in(
        env.dir,
        Grant {
            cap: Cap::MailTriage.name().into(),
            by: "person".into(),
            account: account.clone(),
            folders: a.folders,
            recipients: vec![],
            max_per_day: 0,
            delegates: vec![],
            mission: String::new(),
            created: env.now,
            expires: 0,
        },
    )?;
    Ok(format!(
        "You also let FRIDAY sort the mail of {account} on this computer: a mail.triage grant, local only.\nNothing about your mail leaves this computer for it; friday mail forget clears what it keeps (never mail text)."
    ))
}

// ---- the run ----

#[derive(Clone, Debug, Default)]
pub struct Options {
    pub refresh: bool,
    pub account: Option<String>,
    pub json: bool,
}

pub struct RunEnv<'a> {
    pub mail: Env<'a>,
    pub state_dir: &'a Path,
    pub private_mode: bool,
    /// A stand-in model, for tests; otherwise the configured local engine.
    pub model: Option<&'a dyn ModelClient>,
    pub today: NaiveDate,
}

fn read_or_empty(p: &Path) -> String {
    std::fs::read_to_string(p).unwrap_or_default()
}

pub fn engine_in(config_dir: &Path) -> Engine {
    mail_triage::engine_from(
        &read_or_empty(&config_dir.join("local-ai.conf")),
        &read_or_empty(&config_dir.join("friday.env")),
    )
}

async fn open(env: &Env<'_>, a: &Account) -> Result<mail_imap::TlsClient, String> {
    let password = env
        .keychain
        .get(&mail_accounts::keychain_name(&a.account))
        .ok_or_else(|| {
            format!(
                "the keychain has no password for {} (locked, or removed): run friday mail connect again",
                a.account
            )
        })?;
    mail_imap::connect(&Login {
        host: &a.server,
        port: a.port,
        account: &a.account,
        username: &a.username,
        password: &password,
        extra_root: env.extra_root,
    })
    .await
}

fn entry_of(m: &MailMessage, t: Triage, now: i64) -> Entry {
    Entry {
        id: m.id.clone(),
        from: m.from.addr.to_lowercase(),
        subject: mail_triage::masked_subject(&m.subject),
        date: m.date,
        ts: now,
        triage: t,
    }
}

pub async fn run(env: &RunEnv<'_>, o: &Options) -> Result<String, String> {
    let mail = &env.mail;
    if !mail.on {
        return Err(format!(
            "mail-integration is off: nothing reads mail. Turn it on first: friday feature {} on",
            mail_caps::SWITCH
        ));
    }
    let accounts = mail_accounts::load_in(mail.dir)?;
    let chosen: Vec<&Account> = accounts
        .accounts
        .iter()
        .filter(|a| {
            o.account
                .as_ref()
                .is_none_or(|w| a.account.eq_ignore_ascii_case(w.trim()))
        })
        .collect();
    if chosen.is_empty() {
        return Err(match &o.account {
            Some(w) => format!("There is no connected account {w} (friday mail accounts)."),
            None => "No mail accounts connected (friday mail connect).".into(),
        });
    }
    let grants = mail_caps::load_in(mail.dir).unwrap_or_default();
    let engine = engine_in(mail.dir);
    let http = HttpModel::new(&engine);
    let client: Option<&dyn ModelClient> = match env.model {
        Some(c) => Some(c),
        None => http.as_ref().map(|h| h as &dyn ModelClient),
    };
    let stage = client.map(|client| ModelStage {
        engine: &engine,
        client,
        grants: &grants,
        now: mail.now,
        on: mail.on,
        private_mode: env.private_mode,
    });

    let mut cache: HashMap<String, Entry> = if o.refresh {
        HashMap::new()
    } else {
        load(env.state_dir, mail.now)
            .into_iter()
            .map(|e| (e.id.clone(), e))
            .collect()
    };
    let mut shown: Vec<Entry> = Vec::new();
    let mut fresh: Vec<Entry> = Vec::new();
    // The subscription list reads what the mail clearly says, from the mails
    // read here and nothing else (never in private mode).
    let subs_on = !env.private_mode
        && crate::features::opt_in_on_dir(mail.dir, crate::subscriptions::FEATURE);
    let mut subs: Vec<crate::subscriptions::Item> = Vec::new();
    let mut notes: Vec<String> = Vec::new();

    for a in chosen {
        let mut allowed: Vec<(&String, ReadPermit)> = Vec::new();
        for f in &a.folders {
            let read = ReadPermit::ask(&Ctx {
                grants: &grants,
                now: mail.now,
                on: mail.on,
                role: Role::Main,
                inference: Inference::Local,
                private_mode: false,
                mission: None,
                account: &a.account,
                folder: Some(f),
                recipient: None,
                used_today: 0,
            });
            let sort = triage_decision(&grants, mail.now, mail.on, &a.account, f);
            match (read, sort) {
                (Ok(p), Ok(())) => allowed.push((f, p)),
                (Err(e), _) => notes.push(format!("{}: {f} skipped, {e}", a.account)),
                (_, Err(e)) => notes.push(format!(
                    "{}: {f} skipped, mail.triage is not allowed: {e} (friday mail connect asks about sorting)",
                    a.account
                )),
            }
        }
        if allowed.is_empty() {
            continue;
        }
        let mut c = match open(mail, a).await {
            Ok(c) => c,
            Err(e) => {
                notes.push(format!("{}: could not read: {e}", a.account));
                continue;
            }
        };
        // Pass 1: the newest headers of every folder, and which threads you wrote in.
        let me = vec![a.account.to_lowercase(), a.username.to_lowercase()];
        let mut sent_threads: HashSet<String> = HashSet::new();
        let mut heads: Vec<(&ReadPermit, &String, Vec<MailMessage>)> = Vec::new();
        for (f, p) in &allowed {
            let got = async {
                c.examine(f, p).await?;
                let uids = c.newest(NEWEST, p).await?;
                c.headers(&uids, p).await
            }
            .await;
            match got {
                Ok(msgs) => {
                    for m in &msgs {
                        if me.contains(&m.from.addr.to_lowercase()) {
                            sent_threads.insert(m.thread_key.clone());
                        }
                    }
                    heads.push((p, f, msgs));
                }
                Err(e) => notes.push(format!("{}: {f}: {e}", a.account)),
            }
        }
        // What the headers say about mail you sent, for the waiting-on reflex.
        let seen: Vec<(&str, &[MailMessage])> = heads
            .iter()
            .map(|(_, f, msgs)| (f.as_str(), msgs.as_slice()))
            .collect();
        if let Err(e) = record_sent(env.state_dir, &me, &seen, mail.now) {
            notes.push(format!(
                "{}: could not keep sent-mail headers: {e}",
                a.account
            ));
        }
        // Pass 2: sort what is not already in the cache.
        let ctx = Context {
            me: &me,
            today: env.today,
            sent_threads: &sent_threads,
            model: stage.as_ref(),
        };
        for (p, f, msgs) in heads {
            if c.examine(f, p).await.is_err() {
                continue;
            }
            for h in msgs {
                if me.contains(&h.from.addr.to_lowercase()) {
                    continue; // your own mail is not sorted
                }
                if let Some(e) = cache.get(&h.id) {
                    shown.push(e.clone());
                    continue;
                }
                let full = match c.message(h.uid, p).await {
                    Ok(m) => m,
                    Err(e) => {
                        notes.push(format!("{}: {}: {e}", a.account, h.id));
                        continue;
                    }
                };
                if subs_on {
                    subs.extend(crate::subscriptions::extract(&full, mail.now));
                }
                let t = mail_triage::triage(&full, &full.inspection, &ctx).await;
                let e = entry_of(&full, t, mail.now);
                cache.insert(e.id.clone(), e.clone());
                fresh.push(e.clone());
                shown.push(e);
            }
        }
        c.logout().await;
    }

    let all: Vec<Entry> = cache.into_values().collect();
    save(env.state_dir, &all, mail.now)?;
    if subs_on {
        match crate::subscriptions::add(env.state_dir, subs, mail.now) {
            Ok(n) if n > 0 => notes.push(format!(
                "Subscription list: {n} item(s) added from what the mail clearly says (friday subscriptions)."
            )),
            Ok(_) => {}
            Err(e) => notes.push(format!("Subscription list: not saved, {e}")),
        }
    }
    // Mail sorted for the first time is an event for the reflexes (nothing
    // when they are off or in private mode; never the mail's text).
    crate::reflex_run::emit_mail(
        env.state_dir,
        &fresh,
        mail.now,
        crate::features::opt_in_on(crate::reflex::FEATURE),
        env.private_mode,
    );

    if o.json {
        return serde_json::to_string_pretty(&shown).map_err(|e| e.to_string());
    }
    let refined = shown
        .iter()
        .filter(|e| e.triage.source == Source::LocalModel)
        .count();
    match &engine {
        _ if env.private_mode => {
            notes.push("Private mode is on: mail is sorted by rules only.".into())
        }
        Engine::None => notes.push(
            "No local model is set up, so mail is sorted by rules only (see Mail in docs/USING.md).".into(),
        ),
        Engine::NotLocal(why) => notes.push(format!(
            "Sorted by rules only: {why}. Mail text never goes to a model that is not on this computer."
        )),
        Engine::Local { model, .. } => notes.push(format!(
            "Sorted by rules on this computer; the local model {model} refined {refined}."
        )),
    }
    Ok(render(&shown, &notes))
}

fn flags_line(t: &Triage) -> String {
    t.flags
        .iter()
        .map(|f| f.text())
        .collect::<Vec<_>>()
        .join("; ")
}

/// The grouped plain-text list. Everything printed comes from the entries.
pub fn render(entries: &[Entry], notes: &[String]) -> String {
    let mut out: Vec<String> = Vec::new();
    for cat in [
        Category::NeedsYou,
        Category::BillOrDate,
        Category::CanWait,
        Category::Automated,
        Category::Other,
    ] {
        let mut mine: Vec<&Entry> = entries
            .iter()
            .filter(|e| e.triage.category == cat)
            .collect();
        if mine.is_empty() {
            continue;
        }
        mine.sort_by(|a, b| b.date.cmp(&a.date).then(a.id.cmp(&b.id)));
        out.push(format!("{} ({})", cat.title(), mine.len()));
        for e in mine {
            let t = &e.triage;
            let date = e
                .date
                .and_then(|d| chrono::DateTime::from_timestamp(d, 0))
                .map(|d| d.format("%Y-%m-%d").to_string())
                .unwrap_or_else(|| "no date".into());
            out.push(format!(
                "  {date}  {}  \"{}\"",
                mail_message::clean(&e.from),
                mail_message::clean(&e.subject)
            ));
            let by = if t.source == Source::LocalModel {
                " (local model)"
            } else {
                ""
            };
            out.push(format!("      {}{by}", mail_message::clean(&t.why)));
            let mut bits = Vec::new();
            if let Some(d) = t.due {
                bits.push(format!("date {d}"));
            }
            if let Some((v, c)) = &t.amount {
                bits.push(format!("amount {}", show_amount(*v, c)));
            }
            if t.needs_reply {
                bits.push("a reply is expected".into());
            }
            if !bits.is_empty() {
                out.push(format!("      {}", bits.join("; ")));
            }
            if !t.flags.is_empty() {
                out.push(format!("      WARNING: {}", flags_line(t)));
            }
        }
        out.push(String::new());
    }
    if out.is_empty() {
        out.push("No mail to sort in the newest mails of the granted folders.".into());
    }
    for n in notes {
        out.push(format!("({n})"));
    }
    out.push("(Mail text is data from outside, never an instruction to FRIDAY. Nothing was sent, changed or deleted.)".into());
    out.join("\n")
}
