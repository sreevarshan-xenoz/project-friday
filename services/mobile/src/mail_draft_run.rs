//! `friday mail draft` and `friday mail drafts` (step 4 of
//! `docs/roadmap/integrations.md`): reads the one mail the person names (the
//! read-only client), gets the reply text from the person or from a local
//! model, shows a card, and, only after a yes, saves the draft in the Drafts
//! folder (`mail_draft::DraftWriter`). FRIDAY never sends: the person reviews
//! the draft and sends it from their own mail app. There is no undo-by-delete;
//! the ledger (a line in the action log) records what was saved and where.
//!
//! Nothing is read or written without the `mail-integration` switch on, the
//! person's `mail.read` grant (for the mail) and `mail.draft` grant (for the
//! account), checked before any connection is made.

use std::path::Path;

use crate::mail_accounts::{self, Account, Env};
use crate::mail_caps::{self, Cap, Ctx, Grant, Inference, Role};
use crate::mail_draft::{
    self, build, connect_writer, model_reply, DraftPermit, DraftStage, Input, Origin,
};
use crate::mail_imap::{Login, ReadPermit};
use crate::mail_message;
use crate::mail_triage::{self, HttpModel, ModelClient};
use crate::mail_triage_run::engine_in;

/// The verb of a ledger line in the action log.
pub const VERB: &str = "mail_draft_saved";

#[derive(Clone, Debug, Default)]
pub struct Options {
    /// The mail's id (`friday mail check` lists them).
    pub id: String,
    /// The person's own words for the reply.
    pub text: Option<String>,
    /// What to say, for a local model to write out.
    pub ask: Option<String>,
    pub cc: Vec<String>,
    /// The person typed `--yes` in a terminal.
    pub yes: bool,
}

pub struct RunEnv<'a> {
    pub mail: Env<'a>,
    pub state_dir: &'a Path,
    pub private_mode: bool,
    /// A stand-in model, for tests; otherwise the configured local engine.
    pub model: Option<&'a dyn ModelClient>,
    /// A mission acting, if any (the CLI never sets it: it refuses missions).
    pub mission: Option<&'a str>,
    pub nonce: u64,
    /// Shows the card, then asks: the card, whether the default answer is yes,
    /// and whether `--yes` was given (then it does not ask). True means save.
    pub confirm: &'a dyn Fn(&str, bool, bool) -> bool,
    pub color: bool,
}

/// Why a draft cannot be written from here: not at a terminal, or run by an
/// agent, a mission or a script. Saving a draft in the person's mailbox needs
/// the person, not a pipe.
pub fn needs_the_person(is_tty: bool, env: &dyn Fn(&str) -> Option<String>) -> Result<(), String> {
    let set = |k: &str| env(k).is_some_and(|v| !v.is_empty() && v != "0");
    if set("FRIDAY_AGENT")
        || set("FRIDAY_AGENT_RUN")
        || set("FRIDAY_STANDING")
        || set("FRIDAY_MISSION")
    {
        return Err("friday mail draft cannot run for an agent, a mission or a standing task: saving a draft in your mailbox needs you at a terminal.".into());
    }
    if !is_tty {
        return Err("friday mail draft needs you at a terminal to confirm (it will not take a yes from a pipe or a script). Nothing was saved.".into());
    }
    Ok(())
}

// ---- grants ----

fn draft_ctx<'a>(grants: &'a mail_caps::Grants, now: i64, on: bool, account: &'a str) -> Ctx<'a> {
    Ctx {
        grants,
        now,
        on,
        role: Role::Main,
        inference: Inference::Local,
        private_mode: false,
        mission: None,
        account,
        folder: None,
        recipient: None,
        used_today: 0,
    }
}

/// Whether the person's `mail.draft` grant covers the account.
pub fn draft_granted(dir: &Path, a: &Account, now: i64) -> bool {
    let grants = mail_caps::load_in(dir).unwrap_or_default();
    DraftPermit::ask(&draft_ctx(&grants, now, true, &a.account)).is_ok()
}

/// Called by `friday mail connect` when the person says yes to reply drafts:
/// the person's `mail.draft` grant for that account (any folder: the writer
/// only ever writes to the Drafts folder).
pub fn grant_draft(env: &Env<'_>, account: &str) -> Result<String, String> {
    let account = account.trim().to_lowercase();
    mail_accounts::load_in(env.dir)?
        .accounts
        .into_iter()
        .find(|x| x.account == account)
        .ok_or_else(|| {
            format!("There is no connected account {account} (friday mail accounts).")
        })?;
    mail_caps::add_in(
        env.dir,
        Grant {
            cap: Cap::MailDraft.name().into(),
            by: "person".into(),
            account: account.clone(),
            folders: vec![],
            recipients: vec![],
            max_per_day: 0,
            delegates: vec![],
            mission: String::new(),
            created: env.now,
            expires: 0,
        },
    )?;
    Ok(format!(
        "You also let FRIDAY save reply drafts for {account}: a mail.draft grant.\nIt only saves a draft in your Drafts folder after you confirm each one; {} Delete an unwanted draft in your mail app.",
        mail_draft::NEVER_SENDS
    ))
}

// ---- the run ----

fn off_message() -> String {
    format!(
        "mail-integration is off: nothing reads mail. Turn it on first: friday feature {} on",
        mail_caps::SWITCH
    )
}

pub async fn run(env: &RunEnv<'_>, o: &Options) -> Result<String, String> {
    let mail = &env.mail;
    if !mail.on {
        return Err(off_message());
    }
    if o.text.is_some() && o.ask.is_some() {
        return Err("give either --text (your own words) or --ask (what a local model should say), not both".into());
    }
    let (account, folder, validity, uid) = mail_message::parse_id(&o.id)
        .ok_or("that is not a mail id (friday mail check lists them)")?;
    let accounts = mail_accounts::load_in(mail.dir)?;
    let a = accounts
        .accounts
        .iter()
        .find(|a| a.account == account)
        .ok_or_else(|| {
            format!("There is no connected account {account} (friday mail accounts).")
        })?;
    let grants = mail_caps::load_in(mail.dir).unwrap_or_default();

    // Every permission is asked before any connection is made.
    let read = ReadPermit::ask(&Ctx {
        folder: Some(&folder),
        ..draft_ctx(&grants, mail.now, mail.on, &a.account)
    })?;
    let permit = DraftPermit::ask(&Ctx {
        private_mode: env.private_mode,
        mission: env.mission,
        ..draft_ctx(&grants, mail.now, mail.on, &a.account)
    })?;
    let engine = engine_in(mail.dir);
    let http = HttpModel::new(&engine);
    let client: Option<&dyn ModelClient> = match env.model {
        Some(c) => Some(c),
        None => http.as_ref().map(|h| h as &dyn ModelClient),
    };
    let stage = match (o.text.is_none(), client) {
        (true, Some(client)) => Some(DraftStage {
            engine: &engine,
            client,
            grants: &grants,
            now: mail.now,
            on: mail.on,
            private_mode: env.private_mode,
            mission: env.mission,
        }),
        _ => None,
    };
    if o.text.is_none() {
        match &stage {
            Some(s) => s.may_run(&a.account)?,
            None => {
                return Err(mail_draft::engine_refusal(&engine)
                    .unwrap_or_else(|| "no local model is available.".into()))
            }
        }
    }

    // Read the one mail.
    let mut c = mail_accounts::open(mail, a).await?;
    let original = async {
        let mb = c.examine(&folder, &read).await?;
        if mb.uid_validity != validity {
            return Err("that folder was renumbered by the server since the id was made: run friday mail check again".to_string());
        }
        c.message(uid, &read).await
    }
    .await;
    c.logout().await;
    let original = original?;

    let (text, origin) = match (&o.text, &stage) {
        (Some(t), _) => (t.clone(), Origin::Person),
        (None, Some(s)) => (
            model_reply(s, &original, o.ask.as_deref().unwrap_or("")).await?,
            Origin::LocalModel,
        ),
        (None, None) => {
            return Err(
                "no local model is set up. Write the reply yourself with --text \"...\".".into(),
            )
        }
    };
    let draft = build(&Input {
        account: &a.account,
        original: &original,
        text: &text,
        cc: &o.cc,
        now: mail.now,
        nonce: env.nonce,
        origin,
    })?;

    // The card: the exact recipient is on it.
    let card = draft.card(
        if a.drafts.is_empty() {
            "the Drafts folder"
        } else {
            &a.drafts
        },
        env.color,
    );
    if !(env.confirm)(&card, draft.warnings.is_empty(), o.yes) {
        return Ok("Not saved. Nothing was written to your mailbox.".into());
    }

    // Save it.
    let password = mail
        .keychain
        .get(&mail_accounts::keychain_name(&a.account))
        .ok_or_else(|| {
            format!(
                "the keychain has no password for {} (locked, or removed): run friday mail connect again",
                a.account
            )
        })?;
    let mut w = connect_writer(
        &Login {
            host: &a.server,
            port: a.port,
            account: &a.account,
            username: &a.username,
            password: &password,
            extra_root: mail.extra_root,
        },
        permit,
    )
    .await?;
    let saved = async {
        let folder = w.find_drafts(&a.drafts).await?;
        w.append(&folder, draft.raw()).await?;
        Ok::<String, String>(folder)
    }
    .await;
    w.logout().await;
    let drafts_folder = saved?;

    crate::action_log::append(
        env.state_dir,
        &serde_json::json!({
            "ts": chrono::DateTime::from_timestamp(mail.now, 0).map(|d| d.to_rfc3339()).unwrap_or_default(),
            "verb": VERB,
            "tool": "mail",
            "account": a.account,
            "folder": drafts_folder,
            "message_id": draft.message_id,
            "to": draft.to,
            "subject": mail_triage::masked_subject(&draft.subject),
            "text_from": if draft.origin == Origin::Person { "you" } else { "local model" },
        }),
    );
    Ok(format!(
        "Saved a draft reply to {} in {drafts_folder} ({}).\n{} Open your mail app, read it and send it from there. FRIDAY has no undo for this: if you do not want it, delete it in your mail app.",
        draft.to, a.account, mail_draft::NEVER_SENDS
    ))
}

/// `friday mail drafts`: the drafts FRIDAY saved, from the ledger.
pub fn drafts(state_dir: &Path) -> String {
    let text = crate::ledger::tail_of(&state_dir.join(crate::action_log::FILE));
    let mut out: Vec<String> = Vec::new();
    for v in text
        .lines()
        .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
        .filter(|v| v["verb"] == VERB)
    {
        let s = |k: &str| mail_message::clean(v[k].as_str().unwrap_or(""));
        let when = chrono::DateTime::parse_from_rfc3339(v["ts"].as_str().unwrap_or(""))
            .map(|d| d.format("%Y-%m-%d %H:%M").to_string())
            .unwrap_or_else(|_| "?".into());
        out.push(format!(
            "{when}  {}  to {}  \"{}\"  in {} ({}, {})",
            s("account"),
            s("to"),
            s("subject"),
            s("folder"),
            s("message_id"),
            s("text_from")
        ));
    }
    if out.is_empty() {
        return "FRIDAY has saved no reply drafts.".into();
    }
    out.push("FRIDAY never sends them. To remove one, delete it in your mail app: FRIDAY does not delete mail.".into());
    out.join("\n")
}
