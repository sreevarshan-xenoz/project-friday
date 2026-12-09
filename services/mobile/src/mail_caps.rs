//! The mail permission boundary (step 1 of `docs/roadmap/integrations.md`):
//! what each mail capability may do, who may grant it, and the one place that
//! says yes or no. Nothing here reads or sends mail, and nothing calls a
//! model: it is the rule book the later steps (IMAP, triage, drafts) must ask.
//!
//! Everything is denied by default. A grant is a line in `mail-grants.json`
//! (config folder, hand-editable, versioned). `mail.send` can never be granted
//! in this version, whatever the file says. Only a grant made by the person
//! counts: one made by a mission, or copied from text in a mail or page, is
//! ignored.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub const FILE: &str = "mail-grants.json";
const VERSION: u32 = 1;
/// The switch (off by default): while it is off every decision is a Deny.
pub const SWITCH: &str = "mail-integration";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cap {
    MailRead,
    MailTriage,
    MailDraft,
    MailSend,
    MailModify,
    ContactsRead,
    MailEgress,
    MissionDelegate,
}

impl Cap {
    pub const ALL: [Cap; 8] = [
        Cap::MailRead,
        Cap::MailTriage,
        Cap::MailDraft,
        Cap::MailSend,
        Cap::MailModify,
        Cap::ContactsRead,
        Cap::MailEgress,
        Cap::MissionDelegate,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Cap::MailRead => "mail.read",
            Cap::MailTriage => "mail.triage",
            Cap::MailDraft => "mail.draft",
            Cap::MailSend => "mail.send",
            Cap::MailModify => "mail.modify",
            Cap::ContactsRead => "contacts.read",
            Cap::MailEgress => "mail.egress",
            Cap::MissionDelegate => "mission.delegate",
        }
    }

    pub fn parse(s: &str) -> Option<Cap> {
        Cap::ALL.into_iter().find(|c| c.name() == s.trim())
    }
}

/// Who is acting: the main run, or a reader step (it reads mail text and has
/// no tools beyond reading and sorting: the ACL is here, outside the model).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Main,
    Reader,
}

/// Where the text of a mail would be read: on this computer or by a hosted model.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Inference {
    Local,
    Hosted,
}

/// One line of `mail-grants.json`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Grant {
    pub cap: String,
    /// `person` or a mission id. Only `person` counts.
    pub by: String,
    /// The mail account (an address), or empty for any.
    #[serde(default)]
    pub account: String,
    /// Folders it covers; empty means any.
    #[serde(default)]
    pub folders: Vec<String>,
    /// Missions: the only recipients a draft may name; empty means any.
    #[serde(default)]
    pub recipients: Vec<String>,
    /// Missions: most uses a day; 0 means no cap.
    #[serde(default)]
    pub max_per_day: u32,
    /// `mission.delegate`: the capabilities a mission may use, and which mission.
    #[serde(default)]
    pub delegates: Vec<String>,
    #[serde(default)]
    pub mission: String,
    /// Unix seconds.
    #[serde(default)]
    pub created: i64,
    /// Unix seconds; 0 means it does not expire.
    #[serde(default)]
    pub expires: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Grants {
    pub version: u32,
    #[serde(default)]
    pub grants: Vec<Grant>,
}

impl Default for Grants {
    fn default() -> Self {
        Grants {
            version: VERSION,
            grants: Vec::new(),
        }
    }
}

/// Why a grant line does nothing, if it does nothing.
pub fn ignored_reason(g: &Grant, now: i64) -> Option<&'static str> {
    let Some(cap) = Cap::parse(&g.cap) else {
        return Some("not a capability this version knows");
    };
    if g.by != "person" {
        return Some("not granted by you (a mission or text from outside cannot grant)");
    }
    if cap == Cap::MailSend {
        return Some("sending is not available yet");
    }
    if g.expires != 0 && g.expires <= now {
        return Some("expired");
    }
    if cap == Cap::MissionDelegate
        && (g.delegates.is_empty()
            || g.delegates.iter().any(|d| {
                matches!(
                    Cap::parse(d),
                    Some(Cap::MailSend | Cap::MailEgress | Cap::MissionDelegate) | None
                )
            }))
    {
        return Some("a mission can never be handed sending, egress or more delegation");
    }
    None
}

/// What is being asked, and in which situation.
#[derive(Clone, Debug)]
pub struct Ctx<'a> {
    pub grants: &'a Grants,
    pub now: i64,
    /// The `mail-integration` switch.
    pub on: bool,
    pub role: Role,
    pub inference: Inference,
    pub private_mode: bool,
    /// The mission acting, if one is.
    pub mission: Option<&'a str>,
    pub account: &'a str,
    pub folder: Option<&'a str>,
    pub recipient: Option<&'a str>,
    /// Uses so far today (for a grant's `max_per_day`).
    pub used_today: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Decision {
    Allow,
    Deny(&'static str),
}

impl Decision {
    pub fn is_allow(&self) -> bool {
        *self == Decision::Allow
    }
}

fn covers(g: &Grant, ctx: &Ctx) -> bool {
    (g.account.is_empty() || g.account.eq_ignore_ascii_case(ctx.account))
        && (g.folders.is_empty() || ctx.folder.is_some_and(|f| g.folders.iter().any(|x| x == f)))
        && (g.recipients.is_empty()
            || ctx
                .recipient
                .is_some_and(|r| g.recipients.iter().any(|x| x.eq_ignore_ascii_case(r))))
        && (g.max_per_day == 0 || ctx.used_today < g.max_per_day)
}

fn has_grant(cap: Cap, ctx: &Ctx) -> bool {
    ctx.grants
        .grants
        .iter()
        .filter(|g| Cap::parse(&g.cap) == Some(cap) && ignored_reason(g, ctx.now).is_none())
        .any(|g| covers(g, ctx))
}

/// A mission may use `cap` only through a `mission.delegate` grant from the
/// person that lists it (for this mission, or any) and covers the case.
fn delegated(cap: Cap, ctx: &Ctx, mission: &str) -> bool {
    ctx.grants
        .grants
        .iter()
        .filter(|g| {
            Cap::parse(&g.cap) == Some(Cap::MissionDelegate)
                && ignored_reason(g, ctx.now).is_none()
                && (g.mission.is_empty() || g.mission == mission)
                && g.delegates.iter().any(|d| Cap::parse(d) == Some(cap))
        })
        .any(|g| covers(g, ctx))
}

/// The one yes or no. Pure: the same inputs give the same answer.
pub fn decide(cap: Cap, ctx: &Ctx) -> Decision {
    use Decision::{Allow, Deny};
    if !ctx.on {
        return Deny("mail integration is off");
    }
    if cap == Cap::MailSend {
        return Deny("sending is not available yet");
    }
    if ctx.role == Role::Reader {
        if !matches!(cap, Cap::MailRead | Cap::MailTriage) {
            return Deny("a reader step has no tool for that");
        }
        if ctx.inference == Inference::Hosted {
            if ctx.private_mode {
                return Deny("private mode keeps mail text on this computer");
            }
            if !has_grant(Cap::MailEgress, ctx) {
                return Deny("mail text stays on this computer unless you allow mail.egress");
            }
        }
    }
    if cap == Cap::MailEgress && ctx.private_mode {
        return Deny("private mode keeps mail text on this computer");
    }
    if let Some(m) = ctx.mission {
        if matches!(cap, Cap::MissionDelegate | Cap::MailEgress) {
            return Deny("a mission cannot widen its own permissions");
        }
        return if delegated(cap, ctx, m) {
            Allow
        } else {
            Deny("you have not handed this to the mission")
        };
    }
    if has_grant(cap, ctx) {
        Allow
    } else {
        Deny("you have not granted this")
    }
}

// ---- the grant store ----

pub fn path_in(dir: &Path) -> PathBuf {
    dir.join(FILE)
}

/// Reads the file; a missing file is no grants. A file this version cannot
/// read is an error, and callers then treat it as no grants.
pub fn load_in(dir: &Path) -> Result<Grants, String> {
    let text = match std::fs::read_to_string(path_in(dir)) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Grants::default()),
        Err(e) => return Err(format!("{FILE}: {e}")),
    };
    let g: Grants = serde_json::from_str(&text).map_err(|e| format!("{FILE}: {e}"))?;
    if g.version != VERSION {
        return Err(format!(
            "{FILE}: version {} is not one this FRIDAY knows (it knows {VERSION}); no grants count",
            g.version
        ));
    }
    Ok(g)
}

fn save_in(dir: &Path, g: &Grants) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let tmp = dir.join(format!("{FILE}.tmp"));
    let text = serde_json::to_string_pretty(g).map_err(|e| e.to_string())?;
    std::fs::write(&tmp, text + "\n").map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600));
    }
    std::fs::rename(&tmp, path_in(dir)).map_err(|e| e.to_string())
}

fn when(ts: i64) -> String {
    if ts == 0 {
        return "never".into();
    }
    chrono::DateTime::from_timestamp(ts, 0)
        .map(|d| d.format("%Y-%m-%d %H:%M").to_string())
        .unwrap_or_else(|| ts.to_string())
}

fn scope(g: &Grant) -> String {
    let mut parts = Vec::new();
    let any = |s: &str| {
        if s.is_empty() {
            "any".to_string()
        } else {
            s.to_string()
        }
    };
    parts.push(format!("account {}", any(&g.account)));
    if !g.folders.is_empty() {
        parts.push(format!("folders {}", g.folders.join(",")));
    }
    if !g.recipients.is_empty() {
        parts.push(format!("recipients {}", g.recipients.join(",")));
    }
    if g.max_per_day != 0 {
        parts.push(format!("{} a day", g.max_per_day));
    }
    if !g.delegates.is_empty() {
        parts.push(format!("lets a mission use {}", g.delegates.join(",")));
    }
    parts.join("; ")
}

/// Adds a grant, replacing an earlier one with the same capability and account.
pub fn add_in(dir: &Path, g: Grant) -> Result<(), String> {
    let mut all = load_in(dir)?;
    all.grants
        .retain(|x| !(x.cap == g.cap && x.account.eq_ignore_ascii_case(&g.account)));
    all.grants.push(g);
    save_in(dir, &all)
}

/// Removes every grant for one account (`friday mail disconnect`); returns how many.
pub fn remove_account_in(dir: &Path, account: &str) -> Result<usize, String> {
    let mut all = load_in(dir)?;
    let before = all.grants.len();
    all.grants
        .retain(|x| !x.account.eq_ignore_ascii_case(account));
    let n = before - all.grants.len();
    if n > 0 {
        save_in(dir, &all)?;
    }
    Ok(n)
}

/// `friday mail grants list`.
pub fn list_in(dir: &Path, now: i64) -> String {
    let g = match load_in(dir) {
        Ok(g) => g,
        Err(e) => return format!("{e}\nNothing is granted."),
    };
    if g.grants.is_empty() {
        return "No mail grants: every mail capability is denied.\n(friday mail connect adds the read grant for an account.)".into();
    }
    let mut out = String::new();
    for (i, x) in g.grants.iter().enumerate() {
        out += &format!(
            "{}. {}  {}  granted by {}  expires {}",
            i + 1,
            x.cap,
            scope(x),
            x.by,
            when(x.expires)
        );
        if let Some(why) = ignored_reason(x, now) {
            out += &format!("  [ignored: {why}]");
        }
        out.push('\n');
    }
    out.trim_end().to_string()
}

/// `friday mail grants revoke <n>` (n counts from 1, as `list` shows).
pub fn revoke_in(dir: &Path, n: usize) -> Result<String, String> {
    let mut g = load_in(dir)?;
    if n == 0 || n > g.grants.len() {
        return Err(format!("There is no grant {n} (friday mail grants list)."));
    }
    let x = g.grants.remove(n - 1);
    save_in(dir, &g)?;
    Ok(format!("Revoked {} ({}).", x.cap, scope(&x)))
}

/// `friday mail grants clear`.
pub fn clear_in(dir: &Path) -> Result<String, String> {
    let n = load_in(dir).map(|g| g.grants.len()).unwrap_or(0);
    save_in(dir, &Grants::default())?;
    Ok(format!(
        "Cleared {n} grant(s). Every mail capability is denied."
    ))
}

// ---- sending by any route ----

const MAIL_PROGRAMS: &[&str] = &[
    "sendmail", "msmtp", "ssmtp", "mail", "mailx", "s-nail", "mutt", "neomutt", "swaks", "mpack",
    "mimesend", "exim", "mailsend", "himalaya",
];

const SEND_API_PATHS: &[&str] = &[
    "/messages/send",
    "/drafts/send",
    "/sendmail",
    "/v3/mail/send",
    "/email",
    "/emails",
];

const SEND_API_HOSTS: &[&str] = &[
    "gmail.googleapis.com",
    "www.googleapis.com/gmail",
    "graph.microsoft.com",
    "outlook.office.com",
    "outlook.office365.com",
    "api.sendgrid.com",
    "api.mailgun.net",
    "api.postmarkapp.com",
    "api.resend.com",
];

fn words(s: &str) -> Vec<&str> {
    s.split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect()
}

/// Whether a step would send mail as the person, by any route: a mail
/// program, an SMTP URL, an HTTPS call to a mail provider's send endpoint, an
/// MCP tool that says it sends, replies or forwards mail, or a click on a
/// "Send" button. Judged on what the step does, not on one command's name; a
/// false yes only means one more question, a false no would be a hole, so
/// doubtful cases say yes. It always asks, at every level.
pub fn mail_send_intent(tool: &str, exact: &str) -> bool {
    let lower = exact.to_ascii_lowercase();
    // An SMTP URL or an HTTPS call to a provider's send endpoint, whatever runs it.
    if lower.contains("smtp://") || lower.contains("smtps://") {
        return true;
    }
    if SEND_API_HOSTS.iter().any(|h| lower.contains(h))
        && SEND_API_PATHS.iter().any(|p| lower.contains(p))
    {
        return true;
    }
    match tool {
        "terminal" => {
            for seg in lower.split(['|', ';', '&', '\n', '(', ')', '`']) {
                let w: Vec<&str> = seg.split_whitespace().collect();
                let prog = w
                    .first()
                    .map(|f| f.rsplit('/').next().unwrap_or(f))
                    .unwrap_or("");
                if MAIL_PROGRAMS.contains(&prog) {
                    return true;
                }
                if prog == "git" && w.contains(&"send-email") {
                    return true;
                }
                // A raw connection to a mail port.
                if matches!(prog, "nc" | "ncat" | "telnet" | "openssl" | "socat")
                    && w.iter().any(|x| {
                        ["25", "465", "587"].contains(x)
                            || [":25", ":465", ":587"].iter().any(|p| x.ends_with(p))
                    })
                {
                    return true;
                }
                // `aws ses send-email`, `gam ... sendemail`, and the like.
                if matches!(prog, "aws" | "gam" | "gcloud" | "az" | "mgc")
                    && w.iter().any(|x| {
                        matches!(
                            *x,
                            "send-email"
                                | "send-raw-email"
                                | "sendemail"
                                | "send-mail"
                                | "sendmail"
                        )
                    })
                {
                    return true;
                }
            }
            false
        }
        "mcp" => {
            let w = words(&lower);
            let mailish = lower.contains("mail")
                || lower.contains("smtp")
                || lower.contains("outlook")
                || lower.contains("inbox");
            let sends = w
                .iter()
                .any(|x| matches!(*x, "send" | "sends" | "forward" | "sendmail"));
            let replies = w.iter().any(|x| matches!(*x, "reply" | "replies"));
            mailish && (sends || (replies && !w.contains(&"draft")))
        }
        "browser" | "desktop" => {
            let w = words(&lower);
            let click_send = w.contains(&"send");
            let chord = lower.contains("ctrl+return")
                || lower.contains("ctrl+enter")
                || lower.contains("control+return")
                || lower.contains("super+return");
            let mailish = ["mail", "outlook", "compose", "inbox", "thunderbird"]
                .iter()
                .any(|m| lower.contains(m));
            click_send || (chord && mailish)
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_800_000_000;

    fn grant(cap: &str, by: &str) -> Grant {
        Grant {
            cap: cap.into(),
            by: by.into(),
            account: "me@example.com".into(),
            folders: vec![],
            recipients: vec![],
            max_per_day: 0,
            delegates: vec![],
            mission: String::new(),
            created: NOW - 10,
            expires: 0,
        }
    }

    fn grants(v: Vec<Grant>) -> Grants {
        Grants {
            version: 1,
            grants: v,
        }
    }

    fn ctx(g: &Grants) -> Ctx<'_> {
        Ctx {
            grants: g,
            now: NOW,
            on: true,
            role: Role::Main,
            inference: Inference::Local,
            private_mode: false,
            mission: None,
            account: "me@example.com",
            folder: Some("INBOX"),
            recipient: None,
            used_today: 0,
        }
    }

    fn denied(d: Decision) -> bool {
        matches!(d, Decision::Deny(_))
    }

    #[test]
    fn everything_is_denied_with_no_grant() {
        let g = Grants::default();
        for cap in Cap::ALL {
            assert!(denied(decide(cap, &ctx(&g))), "{cap:?}");
        }
    }

    #[test]
    fn a_grant_from_the_person_allows_only_its_capability() {
        let g = grants(vec![grant("mail.read", "person")]);
        assert!(decide(Cap::MailRead, &ctx(&g)).is_allow());
        assert!(denied(decide(Cap::MailDraft, &ctx(&g))));
        assert!(denied(decide(Cap::MailTriage, &ctx(&g))));
    }

    #[test]
    fn the_switch_off_denies_even_a_grant() {
        let g = grants(vec![grant("mail.read", "person")]);
        let mut c = ctx(&g);
        c.on = false;
        assert_eq!(
            decide(Cap::MailRead, &c),
            Decision::Deny("mail integration is off")
        );
    }

    #[test]
    fn sending_is_never_allowed_even_with_a_grant_line() {
        let mut g = grants(vec![grant("mail.send", "person")]);
        assert_eq!(
            decide(Cap::MailSend, &ctx(&g)),
            Decision::Deny("sending is not available yet")
        );
        g.grants.push(grant("mission.delegate", "person"));
        g.grants[1].delegates = vec!["mail.send".into()];
        let mut c = ctx(&g);
        c.mission = Some("m1");
        assert!(denied(decide(Cap::MailSend, &c)));
        assert_eq!(
            ignored_reason(&g.grants[0], NOW),
            Some("sending is not available yet")
        );
    }

    #[test]
    fn a_grant_made_by_a_mission_or_by_a_quoted_source_is_ignored() {
        for by in ["mission-42", "mail", "quoted", "Person", ""] {
            let g = grants(vec![grant("mail.read", by)]);
            assert!(denied(decide(Cap::MailRead, &ctx(&g))), "by {by:?}");
            assert!(ignored_reason(&g.grants[0], NOW).is_some());
        }
    }

    #[test]
    fn an_expired_grant_denies_and_a_live_one_allows() {
        let mut x = grant("mail.read", "person");
        x.expires = NOW - 1;
        assert!(denied(decide(
            Cap::MailRead,
            &ctx(&grants(vec![x.clone()]))
        )));
        x.expires = NOW;
        assert!(denied(decide(
            Cap::MailRead,
            &ctx(&grants(vec![x.clone()]))
        )));
        x.expires = NOW + 60;
        assert!(decide(Cap::MailRead, &ctx(&grants(vec![x]))).is_allow());
    }

    #[test]
    fn scope_is_account_and_folders() {
        let mut x = grant("mail.read", "person");
        x.folders = vec!["INBOX".into()];
        let g = grants(vec![x]);
        let mut c = ctx(&g);
        assert!(decide(Cap::MailRead, &c).is_allow());
        c.folder = Some("Archive");
        assert!(denied(decide(Cap::MailRead, &c)));
        c.folder = None;
        assert!(denied(decide(Cap::MailRead, &c)));
        c.folder = Some("INBOX");
        c.account = "other@example.com";
        assert!(denied(decide(Cap::MailRead, &c)));
    }

    #[test]
    fn private_mode_denies_egress_and_hosted_reading() {
        let g = grants(vec![
            grant("mail.egress", "person"),
            grant("mail.read", "person"),
        ]);
        let mut c = ctx(&g);
        assert!(decide(Cap::MailEgress, &c).is_allow());
        c.private_mode = true;
        assert!(denied(decide(Cap::MailEgress, &c)));
        c.role = Role::Reader;
        c.inference = Inference::Hosted;
        assert!(denied(decide(Cap::MailRead, &c)));
        c.inference = Inference::Local;
        assert!(decide(Cap::MailRead, &c).is_allow());
    }

    #[test]
    fn a_hosted_reader_needs_egress_and_not_private() {
        let mut g = grants(vec![grant("mail.read", "person")]);
        let mut c = ctx(&g);
        c.role = Role::Reader;
        c.inference = Inference::Hosted;
        assert!(denied(decide(Cap::MailRead, &c)));
        assert!(denied(decide(Cap::MailTriage, &c)));
        g.grants.push(grant("mail.egress", "person"));
        g.grants.push(grant("mail.triage", "person"));
        let mut c = ctx(&g);
        c.role = Role::Reader;
        c.inference = Inference::Hosted;
        assert!(decide(Cap::MailRead, &c).is_allow());
        assert!(decide(Cap::MailTriage, &c).is_allow());
        // An egress grant by a mission does not open it.
        g.grants[1].by = "mission-1".into();
        let mut c = ctx(&g);
        c.role = Role::Reader;
        c.inference = Inference::Hosted;
        assert!(denied(decide(Cap::MailRead, &c)));
    }

    #[test]
    fn a_reader_is_never_allowed_to_draft_modify_or_send() {
        let mut all: Vec<Grant> = Cap::ALL.iter().map(|c| grant(c.name(), "person")).collect();
        all[7].delegates = vec!["mail.read".into()];
        let g = grants(all);
        let mut c = ctx(&g);
        c.role = Role::Reader;
        for cap in [
            Cap::MailDraft,
            Cap::MailModify,
            Cap::MailSend,
            Cap::ContactsRead,
            Cap::MailEgress,
            Cap::MissionDelegate,
        ] {
            assert!(denied(decide(cap, &c)), "{cap:?}");
        }
        assert!(decide(Cap::MailRead, &c).is_allow());
        assert!(decide(Cap::MailTriage, &c).is_allow());
    }

    #[test]
    fn a_delegate_grant_can_not_carry_send_egress_or_itself() {
        for bad in ["mail.send", "mail.egress", "mission.delegate", "nonsense"] {
            let mut d = grant("mission.delegate", "person");
            d.delegates = vec!["mail.draft".into(), bad.into()];
            assert!(ignored_reason(&d, NOW).is_some(), "{bad}");
            let g = grants(vec![d]);
            let mut c = ctx(&g);
            c.mission = Some("m1");
            assert!(denied(decide(Cap::MailDraft, &c)), "{bad}");
        }
        let mut d = grant("mission.delegate", "person");
        assert!(
            ignored_reason(&d, NOW).is_some(),
            "an empty list hands nothing"
        );
        d.delegates = vec!["mail.draft".into()];
        assert!(ignored_reason(&d, NOW).is_none());
    }

    #[test]
    fn a_mission_uses_only_what_the_person_handed_it() {
        let mut d = grant("mission.delegate", "person");
        d.delegates = vec!["mail.draft".into(), "mail.triage".into()];
        d.mission = "m1".into();
        d.max_per_day = 2;
        d.recipients = vec!["bob@example.com".into()];
        let g = grants(vec![d]);
        let mut c = ctx(&g);
        c.mission = Some("m1");
        c.recipient = Some("bob@example.com");
        assert!(decide(Cap::MailDraft, &c).is_allow());
        assert!(denied(decide(Cap::MailModify, &c)), "not handed over");
        c.recipient = Some("eve@example.org");
        assert!(denied(decide(Cap::MailDraft, &c)), "other recipient");
        c.recipient = Some("bob@example.com");
        c.used_today = 2;
        assert!(denied(decide(Cap::MailDraft, &c)), "over its daily cap");
        c.used_today = 0;
        c.mission = Some("m2");
        assert!(denied(decide(Cap::MailDraft, &c)), "another mission");
    }

    #[test]
    fn a_mission_can_not_widen_itself_or_use_egress() {
        let mut d = grant("mission.delegate", "person");
        d.delegates = vec!["mail.draft".into()];
        let g = grants(vec![
            d,
            grant("mission.delegate", "person"),
            grant("mail.egress", "person"),
        ]);
        let mut c = ctx(&g);
        c.mission = Some("m1");
        assert!(denied(decide(Cap::MissionDelegate, &c)));
        assert!(denied(decide(Cap::MailEgress, &c)));
    }

    #[test]
    fn decide_is_pure() {
        let g = grants(vec![grant("mail.read", "person")]);
        let c = ctx(&g);
        assert_eq!(decide(Cap::MailRead, &c), decide(Cap::MailRead, &c));
    }

    #[test]
    fn the_names_round_trip() {
        for c in Cap::ALL {
            assert_eq!(Cap::parse(c.name()), Some(c));
        }
        assert_eq!(Cap::parse("mail.delete"), None);
    }

    fn temp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("friday-mailcaps-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn the_store_lists_revokes_and_clears() {
        let d = temp("store");
        assert!(list_in(&d, NOW).starts_with("No mail grants"));
        let mut x = grant("mail.read", "person");
        x.folders = vec!["INBOX".into()];
        x.expires = NOW + 3600;
        save_in(&d, &grants(vec![x, grant("mail.send", "person")])).unwrap();
        let l = list_in(&d, NOW);
        assert!(l.contains("1. mail.read"), "{l}");
        assert!(l.contains("folders INBOX"), "{l}");
        assert!(l.contains("granted by person"), "{l}");
        assert!(
            l.contains("2. mail.send") && l.contains("[ignored: sending is not available yet]")
        );
        assert!(revoke_in(&d, 0).is_err());
        assert!(revoke_in(&d, 3).is_err());
        assert!(revoke_in(&d, 1).unwrap().starts_with("Revoked mail.read"));
        assert_eq!(load_in(&d).unwrap().grants.len(), 1);
        assert!(clear_in(&d).unwrap().starts_with("Cleared 1"));
        assert!(load_in(&d).unwrap().grants.is_empty());
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn a_missing_file_is_empty_and_a_bad_or_newer_one_grants_nothing() {
        let d = temp("bad");
        assert!(load_in(&d).unwrap().grants.is_empty());
        std::fs::write(path_in(&d), "{ not json").unwrap();
        assert!(load_in(&d).is_err());
        assert!(list_in(&d, NOW).contains("Nothing is granted"));
        std::fs::write(path_in(&d), r#"{"version":2,"grants":[]}"#).unwrap();
        assert!(load_in(&d).unwrap_err().contains("version 2"));
        // Hand-edited: missing optional fields are fine.
        std::fs::write(
            path_in(&d),
            r#"{"version":1,"grants":[{"cap":"mail.read","by":"person"}]}"#,
        )
        .unwrap();
        let g = load_in(&d).unwrap();
        assert!(decide(Cap::MailRead, &ctx(&g)).is_allow());
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn a_send_is_recognised_by_every_route() {
        let yes: &[(&str, &str)] = &[
            ("terminal", "sendmail bob@example.com"),
            ("terminal", "/usr/sbin/sendmail -t"),
            ("terminal", "msmtp bob@example.com"),
            ("terminal", "mail -s hi bob@example.com"),
            ("terminal", "mutt -s hi bob@example.com"),
            ("terminal", "swaks --to bob@example.com --server mx.example.com"),
            ("terminal", "cat note.txt | mail bob@example.com"),
            ("terminal", "ls; mutt -a x bob@example.com"),
            ("terminal", "git send-email --to bob@example.com 0001.patch"),
            ("terminal", "curl --url smtps://mx.example.com --mail-rcpt bob@example.com -T m.txt"),
            ("terminal", "curl smtp://mx.example.com -T m.txt"),
            ("terminal", "python3 -c 'smtplib' smtp://mx.example.com"),
            ("terminal", "nc mx.example.com 25"),
            ("terminal", "openssl s_client -connect mx.example.com:465"),
            ("terminal", "aws ses send-email --to bob@example.com"),
            (
                "terminal",
                "curl -X POST https://gmail.googleapis.com/gmail/v1/users/me/messages/send -d @m.json",
            ),
            (
                "terminal",
                "curl -X POST https://graph.microsoft.com/v1.0/me/sendMail -d @m.json",
            ),
            ("terminal", "curl https://api.sendgrid.com/v3/mail/send -d @m.json"),
            ("browser", "open https://gmail.googleapis.com/gmail/v1/users/me/messages/send"),
            ("mcp", "mcp mail.send_message"),
            ("mcp", "mcp gmail.reply_to_thread"),
            ("mcp", "mcp outlook.forward"),
            ("mcp", "mcp inbox tool: sends an email for you"),
            ("browser", "click Send"),
            ("browser", "click Send and archive"),
            ("desktop", "desktop ui_click Send"),
            ("desktop", "desktop key ctrl+Return in Thunderbird compose"),
        ];
        for (t, e) in yes {
            assert!(mail_send_intent(t, e), "{t} | {e}");
        }
        let no: &[(&str, &str)] = &[
            ("terminal", "ls -la"),
            ("terminal", "cat mail.txt"),
            ("terminal", "grep sendmail /var/log/syslog"),
            ("terminal", "git status"),
            (
                "terminal",
                "curl https://gmail.googleapis.com/gmail/v1/users/me/messages",
            ),
            ("terminal", "curl https://example.com/index.html"),
            ("mcp", "mcp mail.search"),
            ("mcp", "mcp mail.draft_reply"),
            ("mcp", "mcp calendar.add_event"),
            ("browser", "open https://example.com"),
            ("browser", "click Sending options"),
            ("desktop", "desktop focus_window thunderbird"),
            ("filesystem.read", "read notes.txt"),
        ];
        for (t, e) in no {
            assert!(!mail_send_intent(t, e), "{t} | {e}");
        }
    }
}
