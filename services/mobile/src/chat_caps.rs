//! The chat permission boundary for Slack and Discord reads (like `notes_caps`
//! and `mail_caps`): what each chat capability may do, who may grant it, and the
//! one place that says yes or no. Nothing here talks to a chat service.
//!
//! Everything is denied by default. A grant is a line in `chat-grants.json`
//! (config folder, hand-editable, versioned) for one channel of one service. Only
//! a grant made by the person counts: one made by a mission, an agent, or copied
//! from the text of a chat message is ignored. `chat.post` (posting, replying,
//! reacting, editing or deleting, as the person or as the bot) can never be
//! granted in this version, whatever the file says: it is a hard stop that
//! always asks (`autonomy.rs`), and no code path posts at all.
//!
//! [`chat_post_intent`] is the semantic side of that stop: whether a step would
//! post in a chat, by any route, judged by what it does and not by one
//! command's name.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub const FILE: &str = "chat-grants.json";
const VERSION: u32 = 1;

/// The two services. Each has its own switch (off by default).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Service {
    Slack,
    Discord,
}

impl Service {
    pub const ALL: [Service; 2] = [Service::Slack, Service::Discord];

    pub fn name(self) -> &'static str {
        match self {
            Service::Slack => "slack",
            Service::Discord => "discord",
        }
    }

    /// The switch that turns reading this service on.
    pub fn switch(self) -> &'static str {
        match self {
            Service::Slack => "slack-reads",
            Service::Discord => "discord-reads",
        }
    }

    pub fn parse(s: &str) -> Option<Service> {
        Service::ALL.into_iter().find(|v| v.name() == s.trim())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cap {
    Read,
    Post,
}

impl Cap {
    pub const ALL: [Cap; 2] = [Cap::Read, Cap::Post];

    pub fn name(self) -> &'static str {
        match self {
            Cap::Read => "chat.read",
            Cap::Post => "chat.post",
        }
    }

    pub fn parse(s: &str) -> Option<Cap> {
        Cap::ALL.into_iter().find(|c| c.name() == s.trim())
    }
}

/// One line of `chat-grants.json`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Grant {
    pub cap: String,
    /// `person` or a mission id. Only `person` counts.
    pub by: String,
    /// `slack` or `discord`.
    pub service: String,
    /// The channel's id (what the service calls it).
    pub channel: String,
    /// The channel's name when it was granted, for the person's eyes.
    #[serde(default)]
    pub name: String,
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
        return Some("not granted by you (a mission, an agent or text from outside cannot grant)");
    }
    if cap == Cap::Post {
        return Some("posting in a chat always asks and cannot be granted");
    }
    if Service::parse(&g.service).is_none() {
        return Some("it names no service this version knows");
    }
    if g.channel.trim().is_empty() {
        return Some("it names no channel");
    }
    if g.expires != 0 && g.expires <= now {
        return Some("expired");
    }
    None
}

/// What is being asked, and in which situation.
#[derive(Clone, Debug)]
pub struct Ctx<'a> {
    pub grants: &'a Grants,
    pub now: i64,
    /// The service's switch (`slack-reads` or `discord-reads`).
    pub on: bool,
    pub service: Service,
    /// The channel's id.
    pub channel: &'a str,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Decision {
    Allow,
    Deny(&'static str),
}

/// The one yes or no. Pure: the same inputs give the same answer.
pub fn decide(cap: Cap, ctx: &Ctx) -> Decision {
    use Decision::{Allow, Deny};
    if !ctx.on {
        return Deny("reading this chat service is off");
    }
    if cap == Cap::Post {
        return Deny("posting in a chat always asks, every time, and is not available");
    }
    let granted = ctx.grants.grants.iter().any(|g| {
        Cap::parse(&g.cap) == Some(cap)
            && ignored_reason(g, ctx.now).is_none()
            && Service::parse(&g.service) == Some(ctx.service)
            && g.channel.eq_ignore_ascii_case(ctx.channel)
    });
    if granted {
        Allow
    } else {
        Deny("you have not granted this channel")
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

/// Adds the person's grant, replacing an earlier one with the same capability,
/// service and channel. `chat.post` is refused here as well as in `decide`.
pub fn add_in(dir: &Path, g: Grant) -> Result<(), String> {
    if let Some(why) = ignored_reason(&g, 0) {
        if why != "expired" {
            return Err(format!("{}: {why}", g.cap));
        }
    }
    let mut all = load_in(dir)?;
    all.grants.retain(|x| {
        !(x.cap == g.cap && x.service == g.service && x.channel.eq_ignore_ascii_case(&g.channel))
    });
    all.grants.push(g);
    save_in(dir, &all)
}

/// `friday chat grants` (all services) or one service's.
pub fn list_in(dir: &Path, now: i64, only: Option<Service>) -> String {
    let g = match load_in(dir) {
        Ok(g) => g,
        Err(e) => return format!("{e}\nNothing is granted."),
    };
    let rows: Vec<&Grant> = g
        .grants
        .iter()
        .filter(|x| only.is_none_or(|s| Service::parse(&x.service) == Some(s)))
        .collect();
    if rows.is_empty() {
        return "No chat grants: every chat capability is denied.\n(friday chat slack grant <channel> or friday chat discord grant <channel> lets FRIDAY read one channel; posting is never allowed.)".into();
    }
    let mut out = String::new();
    for (i, x) in rows.iter().enumerate() {
        let name = if x.name.is_empty() {
            String::new()
        } else {
            format!(" ({})", clean(&x.name))
        };
        out += &format!(
            "{}. {}  {}  channel {}{}  granted by {}  expires {}",
            i + 1,
            x.cap,
            clean(&x.service),
            clean(&x.channel),
            name,
            clean(&x.by),
            when(x.expires)
        );
        if let Some(why) = ignored_reason(x, now) {
            out += &format!("  [ignored: {why}]");
        }
        out.push('\n');
    }
    out.trim_end().to_string()
}

fn clean(s: &str) -> String {
    s.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(80)
        .collect()
}

/// `friday chat <service> revoke <channel>`: by id or by the name it was granted under.
pub fn revoke_in(dir: &Path, service: Service, channel: &str) -> Result<String, String> {
    let want = channel.trim().trim_start_matches('#').to_lowercase();
    let mut g = load_in(dir)?;
    let before = g.grants.len();
    g.grants.retain(|x| {
        !(Service::parse(&x.service) == Some(service)
            && (x.channel.to_lowercase() == want
                || x.name.trim_start_matches('#').to_lowercase() == want))
    });
    let n = before - g.grants.len();
    if n == 0 {
        return Err(format!(
            "There is no {} grant for {channel} (friday chat {} grants).",
            service.name(),
            service.name()
        ));
    }
    save_in(dir, &g)?;
    Ok(format!(
        "Revoked {n} grant(s) for {channel} on {}.",
        service.name()
    ))
}

/// `friday chat grants clear`.
pub fn clear_in(dir: &Path) -> Result<String, String> {
    let n = load_in(dir).map(|g| g.grants.len()).unwrap_or(0);
    save_in(dir, &Grants::default())?;
    Ok(format!(
        "Cleared {n} grant(s). Every chat capability is denied."
    ))
}

// ---- posting, by any route ----

/// Slack Web API methods that post, change, react or delete (or join, invite or
/// create). Reading methods (`conversations.history`, `conversations.list`,
/// `users.info`, `auth.test`) are not here.
const SLACK_WRITE_METHODS: &[&str] = &[
    "chat.",
    "reactions.add",
    "reactions.remove",
    "files.upload",
    "files.getuploadurlexternal",
    "files.completeuploadexternal",
    "files.delete",
    "pins.add",
    "pins.remove",
    "conversations.join",
    "conversations.leave",
    "conversations.invite",
    "conversations.kick",
    "conversations.create",
    "conversations.archive",
    "conversations.rename",
    "conversations.settopic",
    "conversations.setpurpose",
];

/// Discord hosts (the API, its older name and the test channels).
const DISCORD_HOSTS: &[&str] = &["discord.com/api", "discordapp.com/api"];

/// Discord paths that post, react, edit, delete, create threads or call a webhook.
const DISCORD_WRITE_PATHS: &[&str] = &[
    "/webhooks/",
    "/messages",
    "/threads",
    "/typing",
    "/pins",
    "/invites",
    "/interactions/",
];

const CHAT_PROGRAMS: &[&str] = &[
    "slackcat",
    "slack-cli",
    "slack",
    "discord",
    "discord-cli",
    "discordcat",
    "discord-webhook",
    "discord.sh",
];

const CHAT_WORDS: &[&str] = &["slack", "discord", "chat", "channel", "teams", "telegram"];

const POST_VERBS: &[&str] = &[
    "post", "posts", "send", "sends", "reply", "replies", "react", "reaction", "edit", "update",
    "delete", "remove", "forward", "create", "write", "publish", "say", "pin",
];

fn words(s: &str) -> Vec<&str> {
    s.split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect()
}

/// Whether a step would post, reply, react, edit or delete in a chat channel, as
/// the person or as a bot, by any route: an HTTPS call to Slack's or Discord's
/// writing endpoints or a webhook (whatever program runs it), a chat program, an
/// MCP tool that says it posts, or a click on "Send" in a chat app. Judged on what
/// the step does, not on one command's name; a false yes only means one more
/// question, a false no would be a hole, so doubtful cases say yes. It always
/// asks, at every level. FRIDAY's own reads never go through here (they are GET
/// calls made by FRIDAY's code, not steps of a goal).
pub fn chat_post_intent(tool: &str, exact: &str) -> bool {
    let lower = exact.to_ascii_lowercase();
    // An HTTPS call to a writing endpoint, whatever runs it.
    if lower.contains("hooks.slack.com/") {
        return true;
    }
    if let Some(at) = lower.find("slack.com/api/") {
        let method = &lower[at + "slack.com/api/".len()..];
        if SLACK_WRITE_METHODS.iter().any(|m| method.starts_with(m)) {
            return true;
        }
    }
    if DISCORD_HOSTS.iter().any(|h| lower.contains(h))
        && DISCORD_WRITE_PATHS.iter().any(|p| lower.contains(p))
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
                if CHAT_PROGRAMS.contains(&prog) {
                    return true;
                }
                // `friday chat slack post ...` does not exist; if it ever does, it asks.
                if prog == "friday"
                    && w.contains(&"chat")
                    && words(seg).iter().any(|x| POST_VERBS.contains(x))
                {
                    return true;
                }
            }
            false
        }
        "mcp" => {
            let w = words(&lower);
            w.iter().any(|x| CHAT_WORDS.contains(x)) && w.iter().any(|x| POST_VERBS.contains(x))
        }
        "browser" | "desktop" => {
            let w = words(&lower);
            let chat = [
                "slack", "discord", "teams", "telegram", "element", "whatsapp", "signal",
            ]
            .iter()
            .any(|c| lower.contains(c));
            chat && w
                .iter()
                .any(|x| matches!(*x, "send" | "post" | "reply" | "react"))
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_800_000_000;

    fn grant(cap: &str, by: &str, service: &str, channel: &str) -> Grant {
        Grant {
            cap: cap.into(),
            by: by.into(),
            service: service.into(),
            channel: channel.into(),
            name: "general".into(),
            created: NOW - 1,
            expires: 0,
        }
    }

    fn ctx<'a>(g: &'a Grants, s: Service, channel: &'a str) -> Ctx<'a> {
        Ctx {
            grants: g,
            now: NOW,
            on: true,
            service: s,
            channel,
        }
    }

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!(
            "friday-chat-caps-{name}-{}-{}",
            std::process::id(),
            rand::random::<u32>()
        ));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn everything_is_denied_without_a_grant() {
        let g = Grants::default();
        for s in Service::ALL {
            for c in Cap::ALL {
                assert!(matches!(decide(c, &ctx(&g, s, "C1")), Decision::Deny(_)));
            }
        }
    }

    #[test]
    fn a_person_grant_covers_its_service_and_channel_only_and_only_while_on() {
        let g = Grants {
            version: 1,
            grants: vec![grant("chat.read", "person", "slack", "C1")],
        };
        assert_eq!(
            decide(Cap::Read, &ctx(&g, Service::Slack, "c1")),
            Decision::Allow
        );
        assert!(matches!(
            decide(Cap::Read, &ctx(&g, Service::Slack, "C2")),
            Decision::Deny(_)
        ));
        assert!(matches!(
            decide(Cap::Read, &ctx(&g, Service::Discord, "C1")),
            Decision::Deny(_)
        ));
        assert!(matches!(
            decide(Cap::Post, &ctx(&g, Service::Slack, "C1")),
            Decision::Deny(_)
        ));
        let mut c = ctx(&g, Service::Slack, "C1");
        c.on = false;
        assert!(matches!(decide(Cap::Read, &c), Decision::Deny(_)));
    }

    #[test]
    fn a_grant_by_anyone_else_or_expired_does_nothing_and_post_is_never_granted() {
        let mut old = grant("chat.read", "person", "slack", "C1");
        old.expires = NOW - 1;
        let g = Grants {
            version: 1,
            grants: vec![
                grant("chat.read", "mission-7", "slack", "C1"),
                grant("chat.read", "message-text", "slack", "C1"),
                grant("chat.post", "person", "slack", "C1"),
                grant("chat.read", "person", "irc", "C1"),
                old,
            ],
        };
        for c in Cap::ALL {
            assert!(matches!(
                decide(c, &ctx(&g, Service::Slack, "C1")),
                Decision::Deny(_)
            ));
        }
    }

    #[test]
    fn the_store_adds_lists_revokes_and_refuses_post() {
        let d = tmp("store");
        add_in(&d, grant("chat.read", "person", "slack", "C1")).unwrap();
        add_in(&d, grant("chat.read", "person", "discord", "C1")).unwrap();
        add_in(&d, grant("chat.read", "person", "slack", "c1")).unwrap();
        assert_eq!(load_in(&d).unwrap().grants.len(), 2);
        assert!(add_in(&d, grant("chat.post", "person", "slack", "C1")).is_err());
        assert!(add_in(&d, grant("chat.read", "mission-1", "slack", "C1")).is_err());
        assert!(list_in(&d, NOW, Some(Service::Discord)).contains("discord"));
        assert!(!list_in(&d, NOW, Some(Service::Discord)).contains("slack"));
        assert!(revoke_in(&d, Service::Slack, "nothing").is_err());
        revoke_in(&d, Service::Slack, "#General").unwrap();
        assert_eq!(load_in(&d).unwrap().grants.len(), 1);
        clear_in(&d).unwrap();
        assert!(load_in(&d).unwrap().grants.is_empty());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_file_of_another_version_grants_nothing() {
        let d = tmp("version");
        std::fs::write(path_in(&d), r#"{"version":9,"grants":[]}"#).unwrap();
        assert!(load_in(&d).is_err());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn posting_is_recognised_by_what_it_does() {
        for (tool, action) in [
            (
                "terminal",
                "curl -X POST https://slack.com/api/chat.postMessage -d channel=C1",
            ),
            ("terminal", "wget https://slack.com/api/chat.update"),
            ("terminal", "curl https://slack.com/api/reactions.add"),
            (
                "terminal",
                "curl -d x https://hooks.slack.com/services/T0/B0/x",
            ),
            (
                "terminal",
                "curl -X POST https://discord.com/api/v10/channels/1/messages -d @m.json",
            ),
            (
                "terminal",
                "curl -X PUT https://discord.com/api/v10/channels/1/messages/2/reactions/x/@me",
            ),
            (
                "terminal",
                "curl https://discord.com/api/webhooks/1/abc -d content=hi",
            ),
            ("terminal", "slackcat -c general file.txt"),
            ("terminal", "echo hi | discord-cli send"),
            ("terminal", "friday chat slack post general hello"),
            ("mcp", "mcp slack.post_message"),
            ("mcp", "mcp discord.send_message"),
            ("mcp", "mcp chat.reply_to_thread"),
            ("mcp", "mcp slack.add_reaction"),
            ("mcp", "mcp slack.delete_message"),
            ("browser", "open https://slack.com/api/chat.postMessage"),
            ("desktop", "desktop ui_click Send in Slack"),
            ("browser", "click Send discord"),
        ] {
            assert!(chat_post_intent(tool, action), "{tool} {action}");
        }
    }

    #[test]
    fn reads_are_not_taken_for_posts() {
        for (tool, action) in [
            ("terminal", "cat slack-notes.txt"),
            (
                "terminal",
                "curl https://slack.com/api/conversations.history?channel=C1",
            ),
            ("terminal", "curl https://slack.com/api/users.info?user=U1"),
            ("terminal", "curl https://slack.com/api/conversations.list"),
            ("mcp", "mcp slack.list_channels"),
            ("mcp", "mcp slack.search_messages"),
            ("mcp", "mcp notes.search"),
            ("browser", "open https://example.com"),
            ("desktop", "desktop focus_window discord"),
            ("terminal", "friday chat slack read general"),
        ] {
            assert!(!chat_post_intent(tool, action), "{tool} {action}");
        }
    }
}
