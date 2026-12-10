//! The calendar and contacts permission boundary (`docs/roadmap/integrations-2.md`,
//! step 3): what each capability may do, who may grant it, and the one place
//! that says yes or no. Everything is denied by default.
//!
//! - `calendar.read`: read events of a connected calendar.
//! - `calendar.write`: create or move the person's OWN events that have no
//!   guests (reversible: every change records an undo). Needs the
//!   `calendar-write` switch.
//! - `calendar.invite`: anything with guests, or adding one, or replying to an
//!   invitation. Never granted in this version, whatever the file says: it
//!   always asks, single use, with the exact guests and times.
//! - `contacts.read`: read an address book (CardDAV, Thunderbird, .vcf files).
//!   Needs the `contacts` switch. A known contact never loosens any stop.
//!
//! A grant is a line in `calendar-grants.json` (config folder, hand-editable,
//! versioned). Only a grant made by the person counts. An agent, a mission or a
//! standing task uses a grant only when it says `agents` (the person allowed
//! that on purpose), and never in private mode.
//!
//! The second half is the semantic stop: [`calendar_stop`] says whether a step
//! would send an invitation or delete an event, by any route, and
//! [`own_write_ok`] lets exactly one plain command shape (`friday calendar add`
//! or `move`) through the blanket terminal stop when the person has allowed it.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub const FILE: &str = "calendar-grants.json";
const VERSION: u32 = 1;
/// The switch for writing events (off by default).
pub const SWITCH: &str = "calendar-write";
/// The switch for reading contacts (off by default).
pub const CONTACTS_SWITCH: &str = "contacts";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cap {
    CalendarRead,
    CalendarWrite,
    CalendarInvite,
    ContactsRead,
}

impl Cap {
    pub const ALL: [Cap; 4] = [
        Cap::CalendarRead,
        Cap::CalendarWrite,
        Cap::CalendarInvite,
        Cap::ContactsRead,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Cap::CalendarRead => "calendar.read",
            Cap::CalendarWrite => "calendar.write",
            Cap::CalendarInvite => "calendar.invite",
            Cap::ContactsRead => "contacts.read",
        }
    }

    pub fn parse(s: &str) -> Option<Cap> {
        Cap::ALL.into_iter().find(|c| c.name() == s.trim())
    }
}

/// Who is acting: the person at a terminal, or an agent, a mission, a standing
/// task or a script.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Actor {
    Person,
    Agent,
}

/// The person at a terminal, as opposed to an agent, a mission, a standing
/// task or a pipe. `env` reads one environment variable.
pub fn actor(is_tty: bool, env: &dyn Fn(&str) -> Option<String>) -> Actor {
    let set = |k: &str| env(k).is_some_and(|v| !v.is_empty() && v != "0");
    if !is_tty
        || set("FRIDAY_AGENT")
        || set("FRIDAY_AGENT_RUN")
        || set("FRIDAY_STANDING")
        || set("FRIDAY_MISSION")
    {
        Actor::Agent
    } else {
        Actor::Person
    }
}

/// One line of `calendar-grants.json`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Grant {
    pub cap: String,
    /// Only `person` counts.
    pub by: String,
    /// The connected account (calendar), or a contacts source key
    /// (`folder:<path>`, `thunderbird:<path>`, `carddav:<account>`).
    #[serde(default)]
    pub account: String,
    /// One calendar by its name; empty means every calendar of the account.
    #[serde(default)]
    pub calendar: String,
    /// The person also lets agents, missions and standing tasks use this.
    #[serde(default)]
    pub agents: bool,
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
    if cap == Cap::CalendarInvite {
        return Some("inviting is not available: an invitation always asks, every time");
    }
    if g.expires != 0 && g.expires <= now {
        return Some("expired");
    }
    None
}

#[derive(Clone, Debug)]
pub struct Ctx<'a> {
    pub grants: &'a Grants,
    pub now: i64,
    /// The `calendar-write` switch.
    pub write_on: bool,
    /// The `contacts` switch.
    pub contacts_on: bool,
    pub actor: Actor,
    pub private_mode: bool,
    pub account: &'a str,
    /// The calendar's name, when the question is about one.
    pub calendar: Option<&'a str>,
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
    g.account.eq_ignore_ascii_case(ctx.account)
        && (g.calendar.is_empty()
            || ctx
                .calendar
                .is_some_and(|c| g.calendar.eq_ignore_ascii_case(c)))
        && (ctx.actor == Actor::Person || g.agents)
}

/// The one yes or no. Pure: the same inputs give the same answer.
pub fn decide(cap: Cap, ctx: &Ctx) -> Decision {
    use Decision::{Allow, Deny};
    if cap == Cap::CalendarInvite {
        return Deny("an invitation always asks, every time: it cannot be granted");
    }
    if ctx.actor == Actor::Agent && ctx.private_mode {
        return Deny("private mode keeps calendars and contacts to you alone");
    }
    match cap {
        Cap::CalendarWrite if !ctx.write_on => {
            return Deny("calendar-write is off (friday feature calendar-write on)")
        }
        Cap::ContactsRead if !ctx.contacts_on => {
            return Deny("contacts is off (friday feature contacts on)")
        }
        _ => {}
    }
    let granted = ctx
        .grants
        .grants
        .iter()
        .filter(|g| Cap::parse(&g.cap) == Some(cap) && ignored_reason(g, ctx.now).is_none())
        .any(|g| covers(g, ctx));
    if granted {
        Allow
    } else if ctx.actor == Actor::Agent {
        Deny("you have not let agents and missions use this (friday calendar grant ... --agents)")
    } else {
        Deny("you have not granted this")
    }
}

// ---- the grant store ----

pub fn path_in(dir: &Path) -> PathBuf {
    dir.join(FILE)
}

/// A missing file is no grants; a file this version cannot read is an error,
/// and callers then treat it as no grants.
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

/// Adds a grant, replacing an earlier one with the same capability, account and calendar.
pub fn add_in(dir: &Path, g: Grant) -> Result<(), String> {
    if g.cap == Cap::CalendarInvite.name() {
        return Err("calendar.invite cannot be granted: an invitation always asks.".into());
    }
    let mut all = load_in(dir)?;
    all.grants.retain(|x| {
        !(x.cap == g.cap
            && x.account.eq_ignore_ascii_case(&g.account)
            && x.calendar.eq_ignore_ascii_case(&g.calendar))
    });
    all.grants.push(g);
    save_in(dir, &all)
}

/// Removes every grant for one account or source; returns how many.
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

fn when(ts: i64) -> String {
    if ts == 0 {
        return "never".into();
    }
    chrono::DateTime::from_timestamp(ts, 0)
        .map(|d| d.format("%Y-%m-%d %H:%M").to_string())
        .unwrap_or_else(|| ts.to_string())
}

fn scope(g: &Grant) -> String {
    let mut s = format!("account {}", g.account);
    if !g.calendar.is_empty() {
        s += &format!("; calendar {}", g.calendar);
    }
    if g.agents {
        s += "; agents and missions may use it";
    }
    s
}

/// `friday calendar grants list`.
pub fn list_in(dir: &Path, now: i64) -> String {
    let g = match load_in(dir) {
        Ok(g) => g,
        Err(e) => return format!("{e}\nNothing is granted."),
    };
    if g.grants.is_empty() {
        return "No calendar or contacts grants: every capability is denied.\n(friday calendar connect adds calendar.read; friday calendar grant write adds calendar.write.)".into();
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

/// `friday calendar grants revoke <n>` (n counts from 1, as `list` shows).
pub fn revoke_in(dir: &Path, n: usize) -> Result<String, String> {
    let mut g = load_in(dir)?;
    if n == 0 || n > g.grants.len() {
        return Err(format!(
            "There is no grant {n} (friday calendar grants list)."
        ));
    }
    let x = g.grants.remove(n - 1);
    save_in(dir, &g)?;
    Ok(format!("Revoked {} ({}).", x.cap, scope(&x)))
}

/// `friday calendar grants clear`.
pub fn clear_in(dir: &Path) -> Result<String, String> {
    let n = load_in(dir).map(|g| g.grants.len()).unwrap_or(0);
    save_in(dir, &Grants::default())?;
    Ok(format!(
        "Cleared {n} grant(s). Every calendar and contacts capability is denied."
    ))
}

// ---- the semantic stop ----

fn words(s: &str) -> Vec<&str> {
    s.split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect()
}

const CALENDAR_PROGRAMS: &[&str] = &["gcalcli", "khal", "calcurse", "ikhal", "todoman"];

/// Whether a step would send an invitation, or answer one, as the person, by
/// any route: a CalDAV PUT that names an ATTENDEE, iTIP/iMIP (a `METHOD:`
/// request or reply, the scheduling outbox), a provider's calendar API with
/// attendees or a reply, a calendar program told to invite, an MCP tool that
/// says it invites, or a click on an invite button. Judged on what the step
/// does, not on one command's name; a false yes only means one more question,
/// a false no would be a hole, so doubtful cases say yes.
pub fn invite_intent(tool: &str, exact: &str) -> bool {
    let lower = exact.to_ascii_lowercase();
    // iTIP and iMIP: a request, reply, cancel or counter to other people.
    for m in ["request", "reply", "cancel", "counter", "publish"] {
        if lower.contains(&format!("method:{m}")) || lower.contains(&format!("method={m}")) {
            return true;
        }
    }
    if lower.contains("schedule-outbox") || lower.contains("schedule-inbox") {
        return true;
    }
    let w = words(&lower);
    if w.iter().any(|x| matches!(*x, "itip" | "imip")) {
        return true;
    }
    // A calendar object or API call that names attendees.
    let calendarish = [
        "caldav",
        ".ics",
        "vevent",
        "vcalendar",
        "/calendar",
        "calendars",
        "/dav",
        "/events",
        "dav.",
    ]
    .iter()
    .any(|m| lower.contains(m));
    if (lower.contains("attendee") || lower.contains("organizer")) && calendarish {
        return true;
    }
    // Provider calendar APIs: a notification setting, a reply, a forward.
    if lower.contains("googleapis.com/calendar") && lower.contains("sendupdates") {
        return true;
    }
    if lower.contains("graph.microsoft.com")
        && [
            "/accept",
            "/decline",
            "/tentativelyaccept",
            "/forward",
            "/cancel",
        ]
        .iter()
        .any(|p| lower.contains(p))
        && lower.contains("event")
    {
        return true;
    }
    match tool {
        "terminal" => lower
            .split(['|', ';', '&', '\n', '(', ')', '`'])
            .any(|seg| {
                let sw: Vec<&str> = seg.split_whitespace().collect();
                let prog = sw
                    .first()
                    .map(|f| f.rsplit('/').next().unwrap_or(f))
                    .unwrap_or("");
                CALENDAR_PROGRAMS.contains(&prog)
                    && sw.iter().any(|x| {
                        x.contains("attendee")
                            || x.contains("invite")
                            || x.contains("--who")
                            || x.contains("--guest")
                    })
            }),
        "mcp" => w.iter().any(|x| {
            matches!(
                *x,
                "invite"
                    | "invites"
                    | "invitation"
                    | "invitations"
                    | "rsvp"
                    | "attendee"
                    | "attendees"
            )
        }),
        "browser" | "desktop" => {
            let about_events = ["calendar", "event", "meeting", "invite", "invitation"]
                .iter()
                .any(|m| lower.contains(m));
            about_events
                && (w.iter().any(|x| {
                    matches!(
                        *x,
                        "invite"
                            | "invites"
                            | "invitation"
                            | "invitations"
                            | "rsvp"
                            | "guest"
                            | "guests"
                    )
                }) || lower.contains("send update"))
        }
        _ => false,
    }
}

/// Whether a step would delete a calendar event (or a calendar) by any route.
/// FRIDAY's own undo of an event it created never goes through here.
pub fn delete_intent(tool: &str, exact: &str) -> bool {
    let lower = exact.to_ascii_lowercase();
    let w = words(&lower);
    let calendarish = [
        "caldav",
        ".ics",
        "/calendar",
        "calendars",
        "/dav",
        "dav.",
        "googleapis.com/calendar",
        "graph.microsoft.com",
    ]
    .iter()
    .any(|m| lower.contains(m));
    match tool {
        "terminal" => {
            let deleting = w.contains(&"delete") || w.contains(&"remove");
            let method = lower.contains("-x delete")
                || lower.contains("--request delete")
                || lower.contains("-xdelete")
                || lower.contains("method delete");
            // A provider's calendar API told to delete, by any client program.
            let provider_api =
                lower.contains("googleapis.com/calendar") || lower.contains("graph.microsoft.com");
            (method && calendarish)
                || (deleting && provider_api)
                || (deleting
                    && lower
                        .split_whitespace()
                        .next()
                        .map(|f| f.rsplit('/').next().unwrap_or(f))
                        .is_some_and(|p| CALENDAR_PROGRAMS.contains(&p)))
        }
        "mcp" => {
            w.iter()
                .any(|x| matches!(*x, "delete" | "remove" | "cancel" | "trash"))
                && w.iter()
                    .any(|x| matches!(*x, "event" | "events" | "calendar" | "meeting"))
        }
        "browser" | "desktop" => {
            w.iter().any(|x| matches!(*x, "delete" | "remove"))
                && ["calendar", "event"].iter().any(|m| lower.contains(m))
        }
        _ => false,
    }
}

/// The hard stop for a calendar step, if it is one: the reason for the person.
pub fn calendar_stop(tool: &str, exact: &str) -> Option<&'static str> {
    if invite_intent(tool, exact) {
        Some("it would send a calendar invitation as you")
    } else if delete_intent(tool, exact) {
        Some("it would delete a calendar event")
    } else {
        None
    }
}

/// One plain shell command, split into words, or `None` when it has anything a
/// shell could treat as more than words: a substitution, a redirect, a pipe, a
/// second command, a backslash, a newline. Quotes are fine around a title.
pub fn plain_words(cmd: &str) -> Option<Vec<String>> {
    let mut out: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut have = false;
    let mut quote: Option<char> = None;
    for c in cmd.trim().chars() {
        if c.is_control() || c == '\\' || c == '`' || c == '$' {
            return None;
        }
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => cur.push(c),
            None => match c {
                '\'' | '"' => {
                    quote = Some(c);
                    have = true;
                }
                ' ' => {
                    if have {
                        out.push(std::mem::take(&mut cur));
                        have = false;
                    }
                }
                '|' | ';' | '&' | '<' | '>' | '(' | ')' | '{' | '}' | '*' | '?' | '[' | ']'
                | '!' | '~' | '#' => return None,
                _ => {
                    cur.push(c);
                    have = true;
                }
            },
        }
    }
    if quote.is_some() {
        return None;
    }
    if have {
        out.push(cur);
    }
    Some(out)
}

/// What a plain `friday calendar add|move` command names, when it has exactly
/// the shape the CLI documents and nothing else (no `--yes`, no unknown flag).
#[derive(Debug, PartialEq, Eq)]
pub struct OwnCommand {
    pub verb: &'static str,
    pub calendar: Option<String>,
}

pub fn own_command(cmd: &str) -> Option<OwnCommand> {
    let w = plain_words(cmd)?;
    let prog = w.first()?.rsplit('/').next()?;
    if prog != "friday" || w.get(1).map(String::as_str) != Some("calendar") {
        return None;
    }
    let verb = match w.get(2).map(String::as_str)? {
        "add" => "add",
        "move" => "move",
        _ => return None,
    };
    let rest = &w[3..];
    let calendar = match (verb, rest) {
        ("add", [_, _, _]) | ("move", [_, _]) => None,
        ("add", [_, _, _, flag, name]) if flag == "--calendar" => Some(name.clone()),
        _ => return None,
    };
    // Nothing but the calendar flag: a word that looks like another flag is refused.
    let event_words = if verb == "add" { &rest[..3] } else { rest };
    if event_words.iter().any(|x| x.starts_with("--"))
        || calendar.as_deref().is_some_and(|n| n.starts_with("--"))
    {
        return None;
    }
    Some(OwnCommand { verb, calendar })
}

/// Whether a plain `friday calendar add|move` may run without asking at the
/// Act level: the switch is on and the person has made a write grant that lets
/// agents use it (for the named calendar, or any). The CLI checks the exact
/// calendar again; this only decides "do and tell" against "ask first".
pub fn own_write_ok_with(cmd: &str, on: bool, grants: &Grants, now: i64) -> bool {
    if !on {
        return false;
    }
    let Some(c) = own_command(cmd) else {
        return false;
    };
    grants.grants.iter().any(|g| {
        Cap::parse(&g.cap) == Some(Cap::CalendarWrite)
            && ignored_reason(g, now).is_none()
            && g.agents
            && (g.calendar.is_empty()
                || c.calendar
                    .as_deref()
                    .is_some_and(|n| g.calendar.eq_ignore_ascii_case(n)))
    })
}

/// [`own_write_ok_with`] against this computer's switch and grants.
pub fn own_write_ok(cmd: &str) -> bool {
    let dir = crate::features::config_dir();
    own_write_ok_with(
        cmd,
        crate::features::opt_in_on(SWITCH),
        &load_in(&dir).unwrap_or_default(),
        chrono::Utc::now().timestamp(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_800_000_000;

    fn grant(cap: &str, by: &str, calendar: &str, agents: bool, expires: i64) -> Grant {
        Grant {
            cap: cap.into(),
            by: by.into(),
            account: "me@example.com@dav.example.com".into(),
            calendar: calendar.into(),
            agents,
            created: NOW - 10,
            expires,
        }
    }

    fn ask(g: &Grants, cap: Cap, actor: Actor, write_on: bool, calendar: Option<&str>) -> Decision {
        decide(
            cap,
            &Ctx {
                grants: g,
                now: NOW,
                write_on,
                contacts_on: true,
                actor,
                private_mode: false,
                account: "me@example.com@dav.example.com",
                calendar,
            },
        )
    }

    #[test]
    fn everything_is_denied_until_the_person_grants_it() {
        let none = Grants::default();
        for cap in Cap::ALL {
            assert!(
                !ask(&none, cap, Actor::Person, true, Some("Personal")).is_allow(),
                "{cap:?}"
            );
        }
        let g = Grants {
            version: 1,
            grants: vec![
                grant("calendar.read", "person", "", false, 0),
                grant("calendar.write", "person", "Personal", false, NOW + 100),
            ],
        };
        assert!(ask(&g, Cap::CalendarRead, Actor::Person, false, Some("Work")).is_allow());
        assert!(ask(
            &g,
            Cap::CalendarWrite,
            Actor::Person,
            true,
            Some("personal")
        )
        .is_allow());
        // Per calendar: not Work.
        assert!(!ask(&g, Cap::CalendarWrite, Actor::Person, true, Some("Work")).is_allow());
        // The switch.
        assert_eq!(
            ask(
                &g,
                Cap::CalendarWrite,
                Actor::Person,
                false,
                Some("Personal")
            ),
            Decision::Deny("calendar-write is off (friday feature calendar-write on)")
        );
        // Expired.
        let later = Ctx {
            grants: &g,
            now: NOW + 200,
            write_on: true,
            contacts_on: true,
            actor: Actor::Person,
            private_mode: false,
            account: "me@example.com@dav.example.com",
            calendar: Some("Personal"),
        };
        assert!(!decide(Cap::CalendarWrite, &later).is_allow());
    }

    #[test]
    fn a_grant_by_anything_but_the_person_counts_for_nothing_and_invites_cannot_be_granted() {
        let g = Grants {
            version: 1,
            grants: vec![
                grant("calendar.write", "mission-4", "", true, 0),
                grant("calendar.write", "someone else", "", true, 0),
                grant("calendar.invite", "person", "", true, 0),
                grant("calendar.frobnicate", "person", "", true, 0),
            ],
        };
        for cap in Cap::ALL {
            for actor in [Actor::Person, Actor::Agent] {
                assert!(
                    !ask(&g, cap, actor, true, Some("Personal")).is_allow(),
                    "{cap:?} {actor:?}"
                );
            }
        }
        for x in &g.grants {
            assert!(ignored_reason(x, NOW).is_some(), "{x:?}");
        }
    }

    #[test]
    fn an_agent_needs_the_grant_to_say_so_and_never_in_private_mode() {
        let plain = Grants {
            version: 1,
            grants: vec![grant("calendar.write", "person", "", false, 0)],
        };
        let agents = Grants {
            version: 1,
            grants: vec![grant("calendar.write", "person", "", true, 0)],
        };
        assert!(!ask(&plain, Cap::CalendarWrite, Actor::Agent, true, Some("P")).is_allow());
        assert!(ask(&agents, Cap::CalendarWrite, Actor::Agent, true, Some("P")).is_allow());
        let private = Ctx {
            grants: &agents,
            now: NOW,
            write_on: true,
            contacts_on: true,
            actor: Actor::Agent,
            private_mode: true,
            account: "me@example.com@dav.example.com",
            calendar: Some("P"),
        };
        assert!(!decide(Cap::CalendarWrite, &private).is_allow());
        assert!(decide(
            Cap::CalendarWrite,
            &Ctx {
                actor: Actor::Person,
                ..private.clone()
            }
        )
        .is_allow());
    }

    #[test]
    fn who_is_the_person_and_who_is_an_agent() {
        let none = |_: &str| None;
        assert_eq!(actor(true, &none), Actor::Person);
        assert_eq!(
            actor(false, &none),
            Actor::Agent,
            "a pipe is not the person"
        );
        for k in [
            "FRIDAY_AGENT",
            "FRIDAY_AGENT_RUN",
            "FRIDAY_STANDING",
            "FRIDAY_MISSION",
        ] {
            assert_eq!(
                actor(true, &|x| (x == k).then(|| "1".to_string())),
                Actor::Agent,
                "{k}"
            );
            assert_eq!(
                actor(true, &|x| (x == k).then(|| "0".to_string())),
                Actor::Person,
                "{k}=0"
            );
        }
    }

    #[test]
    fn an_invitation_is_recognised_by_what_it_does_not_by_the_program() {
        let yes: &[(&str, &str)] = &[
            ("terminal", "curl -X PUT https://dav.example.com/cal/me/e1.ics -d 'BEGIN:VEVENT ATTENDEE:mailto:boss@example.org END:VEVENT'"),
            ("terminal", "curl -X POST https://dav.example.com/cal/me/outbox/ -H 'Content-Type: text/calendar; method=REQUEST' -d @invite.ics"),
            ("terminal", "printf 'METHOD:REPLY' | something"),
            ("terminal", "curl -X POST https://dav.example.com/dav/cal/me/schedule-outbox/ -d @reply.ics"),
            ("terminal", "curl -X POST https://www.googleapis.com/calendar/v3/calendars/primary/events?sendUpdates=all -d @e.json"),
            ("terminal", "curl -X POST https://graph.microsoft.com/v1.0/me/events/AAA/accept -d '{}'"),
            ("terminal", "gcalcli add --attendee boss@example.org 'x'"),
            ("terminal", "khal new --invite boss@example.org tomorrow x"),
            ("terminal", "python -c 'print(\"imip\")'"),
            ("mcp", "mcp calendar.add_attendee"),
            ("mcp", "mcp calendar.send_invite"),
            ("mcp", "mcp calendar.respond_to_invitation"),
            ("mcp", "mcp gcal.create_event with attendees"),
            ("browser", "click Invite guests in the event editor of calendar"),
            ("desktop", "desktop ui_click Send invitations in the meeting"),
            ("desktop", "desktop ui_click Send update to guests in the event"),
        ];
        for (tool, action) in yes {
            assert!(invite_intent(tool, action), "{tool} | {action}");
            assert!(calendar_stop(tool, action).is_some(), "{tool} | {action}");
        }
        let no: &[(&str, &str)] = &[
            ("terminal", "friday calendar list tomorrow"),
            (
                "terminal",
                "friday calendar add \"Dentist\" \"2026-12-22 10:00\" 1h",
            ),
            ("terminal", "cat meeting-notes.txt"),
            ("terminal", "curl https://example.com/index.html"),
            ("terminal", "gcalcli agenda"),
            ("terminal", "git log --oneline"),
            ("mcp", "mcp calendar.list_events"),
            ("mcp", "mcp notes.search"),
            ("browser", "open https://example.com/calendar"),
            ("desktop", "desktop focus_window thunderbird"),
        ];
        for (tool, action) in no {
            assert!(!invite_intent(tool, action), "{tool} | {action}");
        }
    }

    #[test]
    fn deleting_an_event_is_recognised_by_every_route() {
        for (tool, action) in [
            ("terminal", "curl -X DELETE https://dav.example.com/dav/cal/me/personal/e1.ics"),
            ("terminal", "curl --request DELETE https://www.googleapis.com/calendar/v3/calendars/primary/events/abc"),
            ("terminal", "gcalcli delete dentist"),
            ("mcp", "mcp calendar.delete_event"),
            ("mcp", "mcp calendar.cancel_meeting"),
            ("browser", "click Delete event in calendar"),
        ] {
            assert!(delete_intent(tool, action), "{tool} | {action}");
            assert_eq!(calendar_stop(tool, action), Some("it would delete a calendar event"));
        }
        for (tool, action) in [
            (
                "terminal",
                "curl -X DELETE https://example.com/api/things/1",
            ),
            ("terminal", "rm notes.txt"),
            ("mcp", "mcp calendar.list_events"),
            ("mcp", "mcp notes.delete_note"),
        ] {
            assert!(!delete_intent(tool, action), "{tool} | {action}");
        }
    }

    #[test]
    fn only_the_two_documented_command_shapes_are_an_own_event_command() {
        let ok = [
            (
                "friday calendar add \"Lunch; with Sam\" \"2026-12-22 12:00\" 1h",
                "add",
                None,
            ),
            (
                "friday calendar add Lunch 2026-12-22T12:00 45m --calendar Personal",
                "add",
                Some("Personal"),
            ),
            (
                "/usr/bin/friday calendar move abc123 \"2026-12-22 12:00\"",
                "move",
                None,
            ),
            (
                "friday calendar add 'Title' 'tomorrow 15:00' 30",
                "add",
                None,
            ),
        ];
        for (cmd, verb, cal) in ok {
            let c = own_command(cmd).unwrap_or_else(|| panic!("{cmd}"));
            assert_eq!(c.verb, verb, "{cmd}");
            assert_eq!(c.calendar.as_deref(), cal, "{cmd}");
        }
        for bad in [
            "friday calendar add \"x\" \"2026-12-22 12:00\" 1h --yes",
            "friday calendar add \"x\" \"2026-12-22 12:00\" 1h --attendee boss@example.org",
            "friday calendar add \"x\" \"2026-12-22 12:00\" 1h --calendar",
            "friday calendar add \"x\" \"2026-12-22 12:00\"",
            "friday calendar add \"x\" \"2026-12-22 12:00\" 1h; rm -rf ~",
            "friday calendar add \"$(id)\" \"2026-12-22 12:00\" 1h",
            "friday calendar add \"`id`\" \"2026-12-22 12:00\" 1h",
            "friday calendar add \"x\" \"2026-12-22 12:00\" 1h | cat",
            "friday calendar add \"x\" \"2026-12-22 12:00\" 1h > out",
            "friday calendar add \"x \\\" y\" \"2026-12-22 12:00\" 1h",
            "friday calendar add \"unterminated \"2026-12-22 12:00\" 1h",
            "friday calendar add --calendar x \"y\" \"2026-12-22 12:00\" 1h",
            "friday calendar move abc \"2026-12-22 12:00\" --calendar x",
            "friday calendar list",
            "friday calendar undo",
            "friday calendar grant write all --agents",
            "friday calendar connect a b c",
            "friday contacts find sam",
            "FRIDAY_X=1 friday calendar add x y 1h",
            "friday  calendar\tadd x y 1h",
            "bash -c 'friday calendar add x y 1h'",
            "sudo friday calendar add x y 1h",
            "echo friday calendar add x y 1h",
            "",
        ] {
            assert_eq!(own_command(bad), None, "{bad}");
        }
    }

    #[test]
    fn an_own_event_command_runs_unasked_only_with_the_switch_and_a_grant_for_agents() {
        let cmd = "friday calendar add \"Lunch\" \"2026-12-22 12:00\" 1h --calendar Personal";
        let agents = Grants {
            version: 1,
            grants: vec![grant("calendar.write", "person", "Personal", true, 0)],
        };
        let plain = Grants {
            version: 1,
            grants: vec![grant("calendar.write", "person", "Personal", false, 0)],
        };
        let other = Grants {
            version: 1,
            grants: vec![grant("calendar.write", "person", "Work", true, 0)],
        };
        let any = Grants {
            version: 1,
            grants: vec![grant("calendar.write", "person", "", true, 0)],
        };
        let expired = Grants {
            version: 1,
            grants: vec![grant("calendar.write", "person", "", true, NOW - 1)],
        };
        let mission = Grants {
            version: 1,
            grants: vec![grant("calendar.write", "mission-1", "", true, 0)],
        };
        assert!(own_write_ok_with(cmd, true, &agents, NOW));
        assert!(own_write_ok_with(cmd, true, &any, NOW));
        assert!(!own_write_ok_with(cmd, false, &agents, NOW), "switch off");
        for g in [&plain, &other, &expired, &mission, &Grants::default()] {
            assert!(!own_write_ok_with(cmd, true, g, NOW));
        }
        assert!(!own_write_ok_with(
            "friday calendar add x y 1h; rm x",
            true,
            &agents,
            NOW
        ));
        assert!(!own_write_ok_with(
            "curl -X PUT https://dav.example.com/x.ics",
            true,
            &agents,
            NOW
        ));
    }

    #[test]
    fn grants_are_added_replaced_listed_and_revoked() {
        let d = std::env::temp_dir().join(format!(
            "friday-caps-{}-{}",
            std::process::id(),
            rand::random::<u32>()
        ));
        add_in(&d, grant("calendar.write", "person", "Personal", false, 0)).unwrap();
        add_in(&d, grant("calendar.write", "person", "Personal", true, 0)).unwrap();
        add_in(&d, grant("calendar.read", "person", "", false, 0)).unwrap();
        assert_eq!(
            load_in(&d).unwrap().grants.len(),
            2,
            "same capability and calendar replaces"
        );
        assert!(add_in(&d, grant("calendar.invite", "person", "", false, 0)).is_err());
        let l = list_in(&d, NOW);
        assert!(
            l.contains("calendar.write") && l.contains("agents and missions may use it"),
            "{l}"
        );
        assert!(revoke_in(&d, 1).unwrap().contains("Revoked"));
        assert!(revoke_in(&d, 9).is_err() && revoke_in(&d, 0).is_err());
        assert_eq!(
            remove_account_in(&d, "me@example.com@dav.example.com").unwrap(),
            1
        );
        assert!(clear_in(&d).unwrap().contains("Cleared"));
        // A file this version cannot read is no grants.
        std::fs::write(path_in(&d), "{\"version\": 9}").unwrap();
        assert!(load_in(&d).is_err());
        let _ = std::fs::remove_dir_all(&d);
    }
}
