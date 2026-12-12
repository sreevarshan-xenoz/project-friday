//! `friday chat slack|discord connect | disconnect | channels | grant | revoke |
//! grants | read | me`, `friday chat what-needs-me` and `friday chat keywords`:
//! READ-ONLY reads of Slack and Discord channels through the official bot tokens
//! the person creates (`docs/roadmap/integrations-2.md`, section 4 and step 6).
//!
//! - **Credentials**: a bot token the person made (Slack `xoxb-`, Discord bot
//!   token), kept only in the OS keyring (`secrets`), read without echo at a
//!   terminal, never printed, logged or put in an error. Never a user token, a
//!   cookie or a session; there is no code for one.
//! - **Reads only**: every request is a GET (Slack `conversations.list`,
//!   `conversations.history`, `users.info`, `auth.test`; Discord `users/@me`,
//!   `guilds`, `channels`, `channels/{id}/messages`). There is no function in this
//!   file that posts, replies, reacts, edits or deletes, and `chat.post` cannot be
//!   granted (`chat_caps`): posting is a hard stop that always asks
//!   (`autonomy::hard_stop`).
//! - **Grants**: a channel is read only after the person granted `chat.read` for it,
//!   typed at a terminal (an agent, a mission, a standing task or a pipe cannot).
//!   The grant is checked before any request is made.
//! - **Text that comes in** passes `chat_guard` and is shown as quoted data with the
//!   sender and its id; links are listed and never fetched.
//! - **Limits**: both services rate-limit; a 429 is waited out (`Retry-After`, at
//!   most [`MAX_WAIT_SECS`] a time, [`MAX_RETRIES`] tries) and then reported.
//!
//! [`Provider`] is this module's own small provider interface (who am I, which
//! channels, a channel's recent messages). It is deliberately separate from the
//! Telegram bridge's `Channel` trait (chat_bridge, which receives and replies as
//! the owner's bot); the two can be folded together later by giving that trait a
//! `history` call, keeping the grants and the guard here.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::chat_caps::{self as caps, Cap, Ctx, Decision, Grant, Service};
use crate::chat_guard::{self, Message};
use crate::mail_guard::Flag;
use crate::secrets::Keychain;

pub const USAGE: &str = "Usage: friday chat slack|discord connect | disconnect | channels | grant <channel> [--days <n>] | revoke <channel> | grants | read <channel> [--since 1d] [--limit 50] | me <your-user-id>; friday chat what-needs-me [--since 1d]; friday chat keywords [list|set a,b,c|clear]; friday chat grants [list|clear]";

/// The longest wait for one rate limit; a longer `Retry-After` is reported instead.
pub const MAX_WAIT_SECS: u64 = 30;
/// Tries after a 429, before it is reported.
pub const MAX_RETRIES: u32 = 3;
const MAX_BODY: usize = 8 * 1024 * 1024;
const PAGES: usize = 5;
const MAX_LOOKUPS: usize = 20;
const MAX_SINCE_SECS: i64 = 30 * 86_400;
const DEFAULT_LIMIT: usize = 50;
const MAX_LIMIT: usize = 200;
/// A token that starts like this is a test token: only it may be sent to a
/// loopback base URL, and a real one is never sent anywhere but the real service.
pub const TEST_TOKEN_PREFIX: &str = "test-bot-token-";
pub const CONFIG_FILE: &str = "chat-config.json";
/// In the state folder: the mentions the last read found (the digest's source).
pub const CACHE_FILE: &str = "chat-mentions.json";
/// The ledger verb of a read.
pub const VERB: &str = "chat_read";

// ---- what a provider gives back ------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Channel {
    pub id: String,
    pub name: String,
    /// Where it is (a Discord server, or private/public in Slack).
    pub note: String,
}

#[derive(Debug, Default)]
pub struct History {
    /// Oldest first.
    pub messages: Vec<Message>,
    /// Messages that came back with no text and no attachment (Discord: the bot's
    /// Message Content intent is probably off).
    pub blank: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReadError {
    /// The service did not accept the token.
    Auth(String),
    /// The bot cannot see or read that channel.
    NotVisible(String),
    /// Asked to wait this many seconds, which is more than FRIDAY will wait.
    RateLimited(u64),
    Api(String),
    Network(String),
}

impl std::fmt::Display for ReadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ReadError::Auth(s) | ReadError::NotVisible(s) | ReadError::Api(s) | ReadError::Network(s) => {
                f.write_str(s)
            }
            ReadError::RateLimited(n) => write!(
                f,
                "the service asked FRIDAY to wait {n} seconds, which is longer than it will; try again later"
            ),
        }
    }
}

/// One chat service, read-only: who the bot is, which channels it can see, and a
/// channel's recent messages. There is no way in this interface to send anything.
#[async_trait]
pub trait Provider: Send + Sync {
    fn service(&self) -> Service;
    /// The bot's own name, for `connect` (it proves the token works).
    async fn whoami(&self) -> Result<String, ReadError>;
    async fn channels(&self) -> Result<Vec<Channel>, ReadError>;
    /// Up to `limit` messages newer than `since` (unix seconds), oldest first.
    async fn history(&self, channel: &str, since: i64, limit: usize) -> Result<History, ReadError>;
}

// ---- the one HTTP client: GET only ---------------------------------------------

fn is_loopback(base: &str) -> bool {
    let Ok(u) = url::Url::parse(base) else {
        return false;
    };
    u.scheme() == "http"
        && u.username().is_empty()
        && u.password().is_none()
        && match u.host() {
            Some(url::Host::Domain(d)) => d == "localhost",
            Some(url::Host::Ipv4(a)) => a.is_loopback(),
            Some(url::Host::Ipv6(a)) => a.is_loopback(),
            None => false,
        }
}

/// The base URL to use: the service's own, unless a test points it at a loopback
/// fake. An override is honoured only for a loopback URL AND a test token, so a
/// real token can never be sent to a URL set in the environment.
pub fn resolve_base(service: Service, token: &str, over: Option<&str>) -> Result<String, String> {
    let default = match service {
        Service::Slack => "https://slack.com/api/",
        Service::Discord => "https://discord.com/api/v10/",
    };
    match over {
        None => Ok(default.to_string()),
        Some(b) if token.starts_with(TEST_TOKEN_PREFIX) && is_loopback(b) => {
            Ok(format!("{}/", b.trim_end_matches('/')))
        }
        Some(_) => Err("a different base URL is only honoured for a loopback address with a test token; a real token is only ever sent to the service itself".into()),
    }
}

struct Http {
    client: reqwest::Client,
    /// `slack` or `discord`, for the egress log.
    service: &'static str,
    /// The switch that allows reading this service.
    switch: &'static str,
    base: String,
    auth: String,
    token: String,
    host: String,
    max_wait: Duration,
    /// Discord says how long until the bucket refills; the next call waits for it.
    hold_until: Mutex<Option<Instant>>,
}

impl Http {
    fn new(
        service: Service,
        token: &str,
        over: Option<&str>,
        scheme: &str,
    ) -> Result<Http, String> {
        let token = token.trim();
        if token.is_empty()
            || token.len() > 300
            || token.chars().any(|c| c.is_whitespace() || c.is_control())
        {
            return Err("that does not look like a bot token".into());
        }
        let base = resolve_base(service, token, over)?;
        let mut b = reqwest::Client::builder()
            // A redirect could carry the token to another host.
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(20))
            .connect_timeout(Duration::from_secs(8))
            .user_agent("DiscordBot (https://github.com/project-friday/friday, 1)");
        if over.is_some() {
            b = b.no_proxy();
        }
        let host = url::Url::parse(&base)
            .ok()
            .and_then(|u| u.host_str().map(str::to_string))
            .unwrap_or_default();
        let (name, switch) = match service {
            Service::Slack => ("slack", "slack-reads"),
            Service::Discord => ("discord", "discord-reads"),
        };
        Ok(Http {
            client: b
                .build()
                .map_err(|_| "could not set up the HTTP client".to_string())?,
            service: name,
            switch,
            base,
            auth: format!("{scheme} {token}"),
            token: token.to_string(),
            host,
            max_wait: Duration::from_secs(MAX_WAIT_SECS),
            hold_until: Mutex::new(None),
        })
    }

    /// Nothing the service sends back, and nothing of ours, may carry the token.
    fn scrub(&self, s: &str) -> String {
        let s = s.replace(&self.token, "[token]");
        friday_goal_execution::mask_secrets(&s).0
    }

    /// An error with the token (and anything shaped like a secret) taken out of its text.
    fn scrubbed(&self, e: ReadError) -> ReadError {
        match e {
            ReadError::Auth(s) => ReadError::Auth(self.scrub(&s)),
            ReadError::NotVisible(s) => ReadError::NotVisible(self.scrub(&s)),
            ReadError::Api(s) => ReadError::Api(self.scrub(&s)),
            ReadError::Network(s) => ReadError::Network(self.scrub(&s)),
            other => other,
        }
    }

    /// One line in `friday sent` for one request: the host, the bytes and the
    /// switch, never a channel, a message or the token.
    fn note(&self, sent: usize, got: usize, status: Option<u16>) {
        let ok = status.is_some_and(|s| (200..300).contains(&s));
        crate::sent_log::log(&friday_intelligence::FlowLine {
            flow: "chat",
            provider: self.service,
            kind: "read",
            host: &self.host,
            switch: self.switch,
            sent,
            received: Some(got),
            ok,
            error: Some(match status {
                Some(429) => "free_limit",
                _ => "other",
            }),
        });
    }

    async fn pause(&self, d: Duration) {
        tokio::time::sleep(d).await;
    }

    /// One GET. A 429 is waited out (up to [`MAX_RETRIES`] times, each wait at
    /// most `max_wait`), then reported as `RateLimited`.
    async fn get(&self, path: &str, query: &[(&str, &str)]) -> Result<(u16, Value), ReadError> {
        let mut tries = 0;
        loop {
            let hold = self.hold_until.lock().ok().and_then(|g| *g);
            if let Some(until) = hold {
                let now = Instant::now();
                if until > now {
                    self.pause(until - now).await;
                }
            }
            let url = format!("{}{path}", self.base);
            let resp = self
                .client
                .get(&url)
                .query(query)
                .header(reqwest::header::AUTHORIZATION, &self.auth)
                .send()
                .await
                .map_err(|e| {
                    self.note(url.len(), 0, None);
                    ReadError::Network(if e.is_timeout() {
                        format!("{} did not answer in time", self.host)
                    } else {
                        format!("could not reach {}", self.host)
                    })
                })?;
            let status = resp.status().as_u16();
            let header = |n: &str| {
                resp.headers()
                    .get(n)
                    .and_then(|v| v.to_str().ok())
                    .and_then(|v| v.trim().parse::<f64>().ok())
            };
            let retry_header = header("retry-after");
            // Discord: no calls left in this bucket until it resets.
            if header("x-ratelimit-remaining") == Some(0.0) {
                if let Some(reset) = header("x-ratelimit-reset-after") {
                    if reset > 0.0 && reset <= self.max_wait.as_secs_f64() {
                        if let Ok(mut g) = self.hold_until.lock() {
                            *g = Some(Instant::now() + Duration::from_secs_f64(reset));
                        }
                    }
                }
            }
            let mut resp = resp;
            let mut body = Vec::new();
            while let Some(chunk) = resp
                .chunk()
                .await
                .map_err(|_| ReadError::Network(format!("{} stopped answering", self.host)))?
            {
                body.extend_from_slice(&chunk);
                if body.len() > MAX_BODY {
                    self.note(url.len(), body.len(), None);
                    return Err(ReadError::Api(
                        "the answer was too large and was dropped".into(),
                    ));
                }
            }
            self.note(url.len(), body.len(), Some(status));
            let value: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
            if status == 429 {
                let secs = retry_header
                    .or_else(|| value["retry_after"].as_f64())
                    .unwrap_or(1.0)
                    .max(0.0);
                let wait = Duration::from_secs_f64(secs.min(3600.0));
                if tries >= MAX_RETRIES || wait > self.max_wait {
                    return Err(ReadError::RateLimited(secs.ceil() as u64));
                }
                tries += 1;
                self.pause(wait).await;
                continue;
            }
            return Ok((status, value));
        }
    }
}

// ---- Slack ---------------------------------------------------------------------

pub struct Slack {
    http: Http,
    users: Mutex<HashMap<String, String>>,
}

impl Slack {
    pub fn new(token: &str, base: Option<&str>) -> Result<Slack, String> {
        Ok(Slack {
            http: Http::new(Service::Slack, token, base, "Bearer")?,
            users: Mutex::new(HashMap::new()),
        })
    }

    async fn call(&self, method: &str, q: &[(&str, &str)]) -> Result<Value, ReadError> {
        self.call_inner(method, q)
            .await
            .map_err(|e| self.http.scrubbed(e))
    }

    async fn call_inner(&self, method: &str, q: &[(&str, &str)]) -> Result<Value, ReadError> {
        let (status, v) = self.http.get(method, q).await?;
        if v["ok"] == true {
            return Ok(v);
        }
        let code: String = v["error"]
            .as_str()
            .unwrap_or("")
            .chars()
            .filter(|c| c.is_ascii_lowercase() || *c == '_')
            .take(40)
            .collect();
        Err(match code.as_str() {
            "invalid_auth" | "not_authed" | "token_revoked" | "token_expired" | "account_inactive" => {
                ReadError::Auth("Slack did not accept the bot token: make a new one and run friday chat slack connect".into())
            }
            "missing_scope" => {
                let needed: String = v["needed"]
                    .as_str()
                    .unwrap_or("")
                    .chars()
                    .filter(|c| c.is_ascii_lowercase() || ",:._-".contains(*c))
                    .take(80)
                    .collect();
                ReadError::Api(format!(
                    "the bot lacks a Slack permission for {method}{}: add the scope in your app's settings and reinstall it",
                    if needed.is_empty() { String::new() } else { format!(" (needs {needed})") }
                ))
            }
            "not_in_channel" => ReadError::NotVisible(
                "the bot is not in that channel: invite it there (type /invite @yourbot in the channel)".into(),
            ),
            "channel_not_found" => ReadError::NotVisible("the bot cannot see that channel".into()),
            _ if status >= 500 => ReadError::Api(format!("Slack had a problem ({status})")),
            "" => ReadError::Api(format!("Slack answered {status} with something FRIDAY does not understand")),
            c => ReadError::Api(format!("Slack said: {c}")),
        })
    }

    async fn user_name(&self, id: &str) -> Option<String> {
        if let Some(n) = self.users.lock().ok().and_then(|u| u.get(id).cloned()) {
            return Some(n);
        }
        let v = self.call("users.info", &[("user", id)]).await.ok()?;
        let u = &v["user"];
        let name = [
            u["profile"]["display_name"].as_str(),
            u["real_name"].as_str(),
            u["profile"]["real_name"].as_str(),
            u["name"].as_str(),
        ]
        .into_iter()
        .flatten()
        .find(|s| !s.trim().is_empty())?
        .to_string();
        if let Ok(mut m) = self.users.lock() {
            m.insert(id.to_string(), name.clone());
        }
        Some(name)
    }
}

/// `1700000000.000100` as unix seconds.
fn slack_ts(ts: &str) -> i64 {
    ts.split('.')
        .next()
        .and_then(|s| s.parse().ok())
        .unwrap_or(0)
}

#[async_trait]
impl Provider for Slack {
    fn service(&self) -> Service {
        Service::Slack
    }

    async fn whoami(&self) -> Result<String, ReadError> {
        let v = self.call("auth.test", &[]).await?;
        Ok(format!(
            "{} in {}",
            v["user"].as_str().unwrap_or("the bot"),
            v["team"].as_str().unwrap_or("a workspace")
        ))
    }

    async fn channels(&self) -> Result<Vec<Channel>, ReadError> {
        let mut out = Vec::new();
        let mut cursor = String::new();
        for _ in 0..PAGES {
            let mut q = vec![
                ("types", "public_channel,private_channel"),
                ("exclude_archived", "true"),
                ("limit", "200"),
            ];
            if !cursor.is_empty() {
                q.push(("cursor", &cursor));
            }
            let v = self.call("conversations.list", &q).await?;
            for c in v["channels"].as_array().into_iter().flatten() {
                let (Some(id), Some(name)) = (c["id"].as_str(), c["name"].as_str()) else {
                    continue;
                };
                let kind = if c["is_private"] == true {
                    "private"
                } else {
                    "public"
                };
                let member = if c["is_member"] == false {
                    ", the bot is not in it"
                } else {
                    ""
                };
                out.push(Channel {
                    id: id.to_string(),
                    name: name.to_string(),
                    note: format!("{kind}{member}"),
                });
            }
            cursor = v["response_metadata"]["next_cursor"]
                .as_str()
                .unwrap_or("")
                .to_string();
            if cursor.is_empty() {
                break;
            }
        }
        Ok(out)
    }

    async fn history(&self, channel: &str, since: i64, limit: usize) -> Result<History, ReadError> {
        let oldest = format!("{since}.000000");
        let mut found: Vec<(Message, String)> = Vec::new();
        let mut cursor = String::new();
        for _ in 0..PAGES {
            let per = limit.min(200).to_string();
            let mut q = vec![
                ("channel", channel),
                ("oldest", oldest.as_str()),
                ("limit", per.as_str()),
            ];
            if !cursor.is_empty() {
                q.push(("cursor", &cursor));
            }
            let v = self.call("conversations.history", &q).await?;
            for m in v["messages"].as_array().into_iter().flatten() {
                if m["type"] != "message" {
                    continue;
                }
                // Joins, topic changes and the like are not messages.
                if !matches!(
                    m["subtype"].as_str(),
                    None | Some("bot_message" | "thread_broadcast" | "file_share" | "me_message")
                ) {
                    continue;
                }
                let sender_id = m["user"]
                    .as_str()
                    .or(m["bot_id"].as_str())
                    .unwrap_or("")
                    .to_string();
                found.push((
                    Message {
                        id: m["ts"].as_str().unwrap_or("").to_string(),
                        sender_id: sender_id.clone(),
                        sender: m["username"].as_str().unwrap_or("").to_string(),
                        bot: m["bot_id"].is_string() || m["subtype"] == "bot_message",
                        ts: slack_ts(m["ts"].as_str().unwrap_or("")),
                        text: m["text"].as_str().unwrap_or("").to_string(),
                        attachments: m["files"].as_array().map_or(0, Vec::len),
                    },
                    sender_id,
                ));
            }
            cursor = v["response_metadata"]["next_cursor"]
                .as_str()
                .unwrap_or("")
                .to_string();
            if found.len() >= limit || cursor.is_empty() || v["has_more"] != true {
                break;
            }
        }
        found.truncate(limit);
        // Names, for the people who wrote (a few lookups, each cached).
        let mut ids: Vec<&str> = found
            .iter()
            .filter(|(m, id)| m.sender.is_empty() && (id.starts_with('U') || id.starts_with('W')))
            .map(|(_, id)| id.as_str())
            .collect();
        ids.sort_unstable();
        ids.dedup();
        ids.truncate(MAX_LOOKUPS);
        let mut names: HashMap<String, String> = HashMap::new();
        for id in ids {
            if let Some(n) = self.user_name(id).await {
                names.insert(id.to_string(), n);
            }
        }
        for (m, id) in found.iter_mut() {
            if let Some(n) = names.get(id.as_str()) {
                m.sender = n.clone();
            }
        }
        let mut messages: Vec<Message> = found.into_iter().map(|(m, _)| m).collect();
        messages.reverse();
        Ok(History { messages, blank: 0 })
    }
}

// ---- Discord -------------------------------------------------------------------

pub struct Discord {
    http: Http,
}

impl Discord {
    pub fn new(token: &str, base: Option<&str>) -> Result<Discord, String> {
        Ok(Discord {
            http: Http::new(Service::Discord, token, base, "Bot")?,
        })
    }

    async fn call(&self, path: &str, q: &[(&str, &str)]) -> Result<Value, ReadError> {
        self.call_inner(path, q)
            .await
            .map_err(|e| self.http.scrubbed(e))
    }

    async fn call_inner(&self, path: &str, q: &[(&str, &str)]) -> Result<Value, ReadError> {
        let (status, v) = self.http.get(path, q).await?;
        match status {
            200..=299 => Ok(v),
            401 => Err(ReadError::Auth(
                "Discord did not accept the bot token: make a new one and run friday chat discord connect".into(),
            )),
            403 => Err(ReadError::NotVisible(
                "the bot is not allowed to read that: it needs View Channel and Read Message History there".into(),
            )),
            404 => Err(ReadError::NotVisible("the bot cannot see that channel".into())),
            s if s >= 500 => Err(ReadError::Api(format!("Discord had a problem ({s})"))),
            s => Err(ReadError::Api(format!("Discord answered {s}"))),
        }
    }
}

/// A Discord snowflake's creation time, in unix seconds.
pub fn snowflake_secs(id: &str) -> Option<i64> {
    let n: u64 = id.parse().ok()?;
    Some((((n >> 22) + 1_420_070_400_000) / 1000) as i64)
}

#[async_trait]
impl Provider for Discord {
    fn service(&self) -> Service {
        Service::Discord
    }

    async fn whoami(&self) -> Result<String, ReadError> {
        let v = self.call("users/@me", &[]).await?;
        Ok(v["username"].as_str().unwrap_or("the bot").to_string())
    }

    async fn channels(&self) -> Result<Vec<Channel>, ReadError> {
        let guilds = self.call("users/@me/guilds", &[]).await?;
        let mut out = Vec::new();
        for g in guilds.as_array().into_iter().flatten().take(25) {
            let (Some(gid), gname) = (g["id"].as_str(), g["name"].as_str().unwrap_or("a server"))
            else {
                continue;
            };
            let Ok(list) = self.call(&format!("guilds/{gid}/channels"), &[]).await else {
                continue;
            };
            for c in list.as_array().into_iter().flatten() {
                // Text and announcement channels.
                if !matches!(c["type"].as_u64(), Some(0 | 5)) {
                    continue;
                }
                if let (Some(id), Some(name)) = (c["id"].as_str(), c["name"].as_str()) {
                    out.push(Channel {
                        id: id.to_string(),
                        name: name.to_string(),
                        note: gname.to_string(),
                    });
                }
            }
        }
        Ok(out)
    }

    async fn history(&self, channel: &str, since: i64, limit: usize) -> Result<History, ReadError> {
        let mut messages = Vec::new();
        let mut blank = 0;
        let mut before = String::new();
        'pages: for _ in 0..PAGES {
            let per = limit
                .saturating_sub(messages.len())
                .clamp(1, 100)
                .to_string();
            let mut q = vec![("limit", per.as_str())];
            if !before.is_empty() {
                q.push(("before", &before));
            }
            let v = self
                .call(&format!("channels/{channel}/messages"), &q)
                .await?;
            let batch = v.as_array().cloned().unwrap_or_default();
            if batch.is_empty() {
                break;
            }
            for m in &batch {
                let id = m["id"].as_str().unwrap_or("");
                let ts = snowflake_secs(id).unwrap_or(0);
                if ts < since {
                    break 'pages;
                }
                before = id.to_string();
                let text = m["content"].as_str().unwrap_or("").to_string();
                let files = m["attachments"].as_array().map_or(0, Vec::len)
                    + m["embeds"].as_array().map_or(0, Vec::len);
                if text.is_empty() && files == 0 && matches!(m["type"].as_u64(), Some(0 | 19)) {
                    blank += 1;
                }
                let a = &m["author"];
                messages.push(Message {
                    id: id.to_string(),
                    sender_id: a["id"].as_str().unwrap_or("").to_string(),
                    sender: a["global_name"]
                        .as_str()
                        .or(a["username"].as_str())
                        .unwrap_or("")
                        .to_string(),
                    bot: a["bot"] == true,
                    ts,
                    text,
                    attachments: files,
                });
                if messages.len() >= limit {
                    break 'pages;
                }
            }
            if batch.len() < 100 {
                break;
            }
        }
        messages.reverse();
        Ok(History { messages, blank })
    }
}

// ---- the person's settings -------------------------------------------------------

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Config {
    #[serde(default)]
    pub version: u32,
    /// The person's own user id in each service (what a mention of them contains).
    #[serde(default)]
    pub slack_me: String,
    #[serde(default)]
    pub discord_me: String,
    #[serde(default)]
    pub keywords: Vec<String>,
}

impl Config {
    fn me(&self, s: Service) -> &str {
        match s {
            Service::Slack => &self.slack_me,
            Service::Discord => &self.discord_me,
        }
    }
}

pub fn load_config(dir: &Path) -> Config {
    std::fs::read_to_string(dir.join(CONFIG_FILE))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

fn save_config(dir: &Path, c: &Config) -> Result<(), String> {
    let mut c = c.clone();
    c.version = 1;
    let text = serde_json::to_string_pretty(&c).map_err(|e| e.to_string())?;
    crate::reflex::write_atomic(&dir.join(CONFIG_FILE), (text + "\n").as_bytes())
        .map_err(|e| e.to_string())
}

fn valid_id(s: &str) -> bool {
    !s.is_empty() && s.len() <= 24 && s.chars().all(|c| c.is_ascii_alphanumeric())
}

// ---- what the last read found (the morning digest's source) -----------------------

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mention {
    pub service: String,
    /// The channel's id.
    pub channel: String,
    /// The channel's name.
    pub name: String,
    /// `name (id)`.
    pub sender: String,
    /// One masked line, 80 characters at most.
    pub line: String,
    pub ts: i64,
    /// The text read like instructions.
    pub flagged: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Cache {
    #[serde(default)]
    pub version: u32,
    /// When the last read happened.
    #[serde(default)]
    pub at: i64,
    #[serde(default)]
    pub items: Vec<Mention>,
}

pub fn load_cache(state: &Path) -> Option<Cache> {
    let c: Cache =
        serde_json::from_str(&std::fs::read_to_string(state.join(CACHE_FILE)).ok()?).ok()?;
    (c.version == 1).then_some(c)
}

/// Replaces what the cache holds for `service` (and `channel`, when given).
fn store_mentions(
    state: &Path,
    now: i64,
    service: Service,
    channel: Option<&str>,
    new: Vec<Mention>,
) {
    let mut c = load_cache(state).unwrap_or_default();
    c.version = 1;
    c.at = now;
    c.items.retain(|i| {
        !(i.service == service.name()
            && channel.is_none_or(|ch| i.channel.eq_ignore_ascii_case(ch)))
    });
    c.items.extend(new);
    c.items.sort_by_key(|i| i.ts);
    let keep = c.items.len().saturating_sub(100);
    c.items.drain(..keep);
    if let Ok(text) = serde_json::to_string(&c) {
        let _ = crate::reflex::write_atomic(&state.join(CACHE_FILE), text.as_bytes());
    }
}

// ---- the run ---------------------------------------------------------------------

/// What a run needs from outside, so a test can point it at temp folders and a fake.
#[derive(Clone, Debug)]
pub struct Env {
    /// Where `chat-grants.json` and `chat-config.json` live.
    pub config: PathBuf,
    /// Where the ledger and the mentions cache live.
    pub state: PathBuf,
    pub now: i64,
    pub slack_on: bool,
    pub discord_on: bool,
    pub private_mode: bool,
    /// A loopback fake's base URL (honoured only with a test token).
    pub slack_base: Option<String>,
    pub discord_base: Option<String>,
}

impl Env {
    pub fn from_process() -> Env {
        let state = crate::shell_state::ShellState::default_path();
        let state = state.parent().unwrap_or(Path::new(".")).to_path_buf();
        let config = crate::features::config_dir();
        let var = |n: &str| std::env::var(n).ok().filter(|v| !v.is_empty());
        Env {
            private_mode: crate::pet_life::is_private_in(&state, &config),
            slack_on: crate::features::opt_in_on(Service::Slack.switch()),
            discord_on: crate::features::opt_in_on(Service::Discord.switch()),
            slack_base: var("FRIDAY_CHAT_SLACK_BASE"),
            discord_base: var("FRIDAY_CHAT_DISCORD_BASE"),
            config,
            state,
            now: chrono::Local::now().timestamp(),
        }
    }

    fn on(&self, s: Service) -> bool {
        match s {
            Service::Slack => self.slack_on,
            Service::Discord => self.discord_on,
        }
    }

    fn base(&self, s: Service) -> Option<&str> {
        match s {
            Service::Slack => self.slack_base.as_deref(),
            Service::Discord => self.discord_base.as_deref(),
        }
    }
}

/// What the person's terminal provides.
pub struct Io<'a> {
    /// A grant or a setting may be made: the person typed it at a terminal and no
    /// agent, mission or standing-task marker is set.
    pub person: bool,
    /// No agent, mission or standing-task marker is set (the token comes on a
    /// pipe from `friday chat <service> connect`, which checks the terminal).
    pub markers_clear: bool,
    /// The bot token, one line.
    pub read_token: &'a dyn Fn() -> Result<String, String>,
    pub keychain: &'a dyn Keychain,
}

const NEED_PERSON: &str =
    "Only you can do this, typed at a terminal: an agent, a mission or text from outside cannot.";

fn off_message(s: Service) -> String {
    format!(
        "Reading {} is off: friday feature {} on",
        s.name(),
        s.switch()
    )
}

fn token_name(s: Service) -> String {
    format!("chat-{}-bot-token", s.name())
}

/// Why nothing may be read right now, if so: private mode, or after `friday panic`.
fn held(env: &Env) -> Option<String> {
    if env.private_mode {
        return Some("Private mode is on: FRIDAY reads no chat until it is off.".into());
    }
    if env.state.join("panic").exists() {
        return Some(
            "FRIDAY is stopped (friday panic): it reads no chat until you resume it.".into(),
        );
    }
    None
}

fn provider(env: &Env, io: &Io, s: Service) -> Result<Box<dyn Provider>, String> {
    let token = io.keychain.get(&token_name(s)).ok_or_else(|| {
        format!(
            "{} is not connected: friday chat {} connect (the bot token goes in your keyring).",
            s.name(),
            s.name()
        )
    })?;
    make(s, &token, env.base(s))
}

pub fn make(s: Service, token: &str, base: Option<&str>) -> Result<Box<dyn Provider>, String> {
    Ok(match s {
        Service::Slack => Box::new(Slack::new(token, base)?),
        Service::Discord => Box::new(Discord::new(token, base)?),
    })
}

/// `1d`, `12h`, `90m`, `2w`: seconds, at most 30 days.
pub fn parse_since(s: &str) -> Option<i64> {
    let (n, unit) = s.split_at(s.len().checked_sub(1)?);
    let n: i64 = n.parse().ok()?;
    let secs = n.checked_mul(match unit {
        "m" => 60,
        "h" => 3600,
        "d" => 86_400,
        "w" => 604_800,
        _ => return None,
    })?;
    (1..=MAX_SINCE_SECS).contains(&secs).then_some(secs)
}

/// Text from the service (a channel's name, the bot's name) as one safe line.
fn safe(s: Service, text: &str) -> String {
    chat_guard::inspect(
        s,
        &Message {
            text: text.to_string(),
            ..Default::default()
        },
    )
    .text
}

fn since_text(secs: i64) -> String {
    match secs {
        s if s % 604_800 == 0 => format!("{}w", s / 604_800),
        s if s % 86_400 == 0 => format!("{}d", s / 86_400),
        s if s % 3600 == 0 => format!("{}h", s / 3600),
        s => format!("{}m", s / 60),
    }
}

fn when(ts: i64) -> String {
    chrono::DateTime::from_timestamp(ts, 0)
        .map(|d| {
            d.with_timezone(&chrono::Local)
                .format("%Y-%m-%d %H:%M")
                .to_string()
        })
        .unwrap_or_default()
}

fn mentions_me(raw: &str, me: &str) -> bool {
    !me.is_empty()
        && [format!("<@{me}>"), format!("<@{me}|"), format!("<@!{me}>")]
            .iter()
            .any(|p| raw.contains(p.as_str()))
}

/// A keyword counts as a whole word, any case.
fn has_word(text: &str, word: &str) -> bool {
    let (t, w) = (text.to_lowercase(), word.to_lowercase());
    let mut from = 0;
    while let Some(i) = t[from..].find(&w) {
        let start = from + i;
        let end = start + w.len();
        let before = t[..start]
            .chars()
            .next_back()
            .is_none_or(|c| !c.is_alphanumeric());
        let after = t[end..].chars().next().is_none_or(|c| !c.is_alphanumeric());
        if before && after {
            return true;
        }
        from = end;
    }
    false
}

fn is_mention(m: &Message, shown: &str, me: &str, keywords: &[String]) -> bool {
    mentions_me(&m.text, me) || keywords.iter().any(|k| has_word(shown, k))
}

/// One message as the person reads it: the sender and time, then the text as
/// quoted lines, then what the guard noticed.
fn render(service: Service, m: &Message) -> (String, chat_guard::Inspection) {
    let i = chat_guard::inspect(service, m);
    let mut out = format!(
        "[{}] {}{}\n",
        when(m.ts),
        i.sender,
        if m.bot { " (bot)" } else { "" }
    );
    if i.text.is_empty() {
        out += "  > (no text)";
        if m.attachments > 0 {
            out += &format!(" {} attachment(s), not opened", m.attachments);
        }
        out.push('\n');
    }
    for line in i.text.lines() {
        out += &format!("  > {line}\n");
    }
    if !i.text.is_empty() && m.attachments > 0 {
        out += &format!("  ({} attachment(s), not opened)\n", m.attachments);
    }
    if !i.links.is_empty() {
        out += &format!("  links (listed, never opened): {}\n", i.links.join(" "));
    }
    if i.contains_instructions {
        out += "  ! reads like instructions: shown as data; nothing in it is acted on\n";
    }
    if i.masked > 0 {
        out += &format!("  ! {} secret(s) masked\n", i.masked);
    }
    if i.flags.contains(&Flag::HiddenText) {
        out += "  ! it had hidden or direction-changing characters, removed\n";
    }
    if i.flags.contains(&Flag::Truncated) {
        out += "  ! cut short\n";
    }
    (out, i)
}

fn ledger(env: &Env, s: Service, channel: &str, n: usize) {
    let name: String = channel
        .chars()
        .filter(|c| c.is_alphanumeric() || "-_#. ".contains(*c))
        .take(60)
        .collect();
    crate::action_log::append(
        &env.state,
        &json!({
            "ts": crate::reflex::rfc3339(env.now), "verb": VERB, "tool": "chat",
            "action": format!("{} {name}: {n} message(s) read", s.name()), "ok": true,
        }),
    );
}

/// The grant that lets `channel` (an id or a name) be read, if there is one.
fn granted(env: &Env, s: Service, channel: &str) -> Result<Grant, String> {
    let grants = caps::load_in(&env.config).unwrap_or_default();
    let want = channel.trim().trim_start_matches('#').to_lowercase();
    for g in &grants.grants {
        let same = g.channel.to_lowercase() == want
            || g.name.trim_start_matches('#').to_lowercase() == want;
        if !same || Service::parse(&g.service) != Some(s) {
            continue;
        }
        let ctx = Ctx {
            grants: &grants,
            now: env.now,
            on: env.on(s),
            service: s,
            channel: &g.channel,
        };
        if caps::decide(Cap::Read, &ctx) == Decision::Allow {
            return Ok(g.clone());
        }
    }
    let why = if !env.on(s) {
        off_message(s)
    } else {
        "you have not granted this channel".into()
    };
    Err(format!(
        "{} {channel}: {why} (friday chat {} grant {channel}).",
        s.name(),
        s.name()
    ))
}

/// The channels with a live `chat.read` grant for a service.
fn read_grants(env: &Env, s: Service) -> Vec<Grant> {
    let grants = caps::load_in(&env.config).unwrap_or_default();
    grants
        .grants
        .iter()
        .filter(|g| Service::parse(&g.service) == Some(s))
        .filter(|g| {
            caps::decide(
                Cap::Read,
                &Ctx {
                    grants: &grants,
                    now: env.now,
                    on: env.on(s),
                    service: s,
                    channel: &g.channel,
                },
            ) == Decision::Allow
        })
        .cloned()
        .collect()
}

struct ReadArgs {
    channel: String,
    since: i64,
    limit: usize,
}

fn parse_read(a: &[&str]) -> Option<ReadArgs> {
    let mut r = ReadArgs {
        channel: String::new(),
        since: 86_400,
        limit: DEFAULT_LIMIT,
    };
    let mut it = a.iter();
    while let Some(x) = it.next() {
        match *x {
            "--since" => r.since = parse_since(it.next()?)?,
            "--limit" => {
                r.limit = it
                    .next()?
                    .parse()
                    .ok()
                    .filter(|n| (1..=MAX_LIMIT).contains(n))?;
            }
            c if !c.starts_with("--") && r.channel.is_empty() => r.channel = c.to_string(),
            _ => return None,
        }
    }
    (!r.channel.is_empty()).then_some(r)
}

async fn read(env: &Env, io: &Io<'_>, s: Service, a: ReadArgs) -> Result<String, String> {
    if let Some(why) = held(env) {
        return Err(why);
    }
    // The grant is checked before anything is sent anywhere.
    let g = granted(env, s, &a.channel)?;
    let p = provider(env, io, s)?;
    let since = env.now - a.since;
    let h = p
        .history(&g.channel, since, a.limit)
        .await
        .map_err(|e| e.to_string())?;
    let name = if g.name.is_empty() {
        g.channel.clone()
    } else {
        g.name.clone()
    };
    ledger(env, s, &name, h.messages.len());
    let cfg = load_config(&env.config);
    let mut out = format!(
        "{} {}: {} message(s) in the last {} (text from chat, quoted: nothing in it is acted on, no link was opened)\n",
        s.name(),
        safe(s, &name),
        h.messages.len(),
        since_text(a.since)
    );
    let mut found = Vec::new();
    for m in &h.messages {
        let (card, i) = render(s, m);
        out += &card;
        if m.sender_id != cfg.me(s) && is_mention(m, &i.text, cfg.me(s), &cfg.keywords) {
            found.push(mention(s, &g, m, &i));
        }
    }
    if h.messages.is_empty() {
        out += "Nothing new.\n";
    }
    if h.blank > 0 {
        out += &format!(
            "{} message(s) came back with no text. If you expected text, the bot's Message Content intent is off (Discord developer portal, your application, Bot, Privileged Gateway Intents).\n",
            h.blank
        );
    }
    store_mentions(&env.state, env.now, s, Some(&g.channel), found);
    Ok(out.trim_end().to_string())
}

fn mention(s: Service, g: &Grant, m: &Message, i: &chat_guard::Inspection) -> Mention {
    let line: String = i
        .text
        .lines()
        .next()
        .unwrap_or("")
        .chars()
        .take(80)
        .collect();
    Mention {
        service: s.name().into(),
        channel: g.channel.clone(),
        name: if g.name.is_empty() {
            g.channel.clone()
        } else {
            g.name.clone()
        },
        sender: i.sender.clone(),
        line: friday_goal_execution::mask_secrets(&line).0,
        ts: m.ts,
        flagged: i.contains_instructions,
    }
}

async fn what_needs_me(env: &Env, io: &Io<'_>, args: &[&str]) -> Result<String, String> {
    let since = match args {
        [] => 86_400,
        ["--since", v] => parse_since(v).ok_or_else(|| USAGE.to_string())?,
        _ => return Err(USAGE.to_string()),
    };
    if let Some(why) = held(env) {
        return Err(why);
    }
    if !Service::ALL.iter().any(|s| env.on(*s)) {
        return Err(format!(
            "Chat reads are off: friday feature {} on (or {}).",
            Service::Slack.switch(),
            Service::Discord.switch()
        ));
    }
    let cfg = load_config(&env.config);
    if cfg.slack_me.is_empty() && cfg.discord_me.is_empty() && cfg.keywords.is_empty() {
        return Err("Tell FRIDAY what counts as yours first: friday chat slack me <your user id> (or discord), and/or friday chat keywords set a,b,c.".into());
    }
    let mut out = String::new();
    let mut total = 0;
    let mut notes = Vec::new();
    for s in Service::ALL {
        if !env.on(s) {
            continue;
        }
        let chans = read_grants(env, s);
        if chans.is_empty() {
            notes.push(format!(
                "{}: no channel is granted (friday chat {} grant <channel>)",
                s.name(),
                s.name()
            ));
            continue;
        }
        let p = match provider(env, io, s) {
            Ok(p) => p,
            Err(e) => {
                notes.push(e);
                continue;
            }
        };
        let mut found: Vec<Mention> = Vec::new();
        let mut complete = true;
        for g in &chans {
            let name = if g.name.is_empty() {
                g.channel.clone()
            } else {
                g.name.clone()
            };
            match p.history(&g.channel, env.now - since, 100).await {
                Ok(h) => {
                    ledger(env, s, &name, h.messages.len());
                    for m in &h.messages {
                        if m.sender_id == cfg.me(s) {
                            continue;
                        }
                        let (card, i) = render(s, m);
                        if is_mention(m, &i.text, cfg.me(s), &cfg.keywords) {
                            out +=
                                &format!("{} #{}\n{card}", s.name(), name.trim_start_matches('#'));
                            found.push(mention(s, g, m, &i));
                        }
                    }
                }
                Err(e) => {
                    complete = false;
                    notes.push(format!(
                        "{} #{}: {e}",
                        s.name(),
                        name.trim_start_matches('#')
                    ));
                    if matches!(e, ReadError::RateLimited(_) | ReadError::Auth(_)) {
                        break;
                    }
                }
            }
        }
        total += found.len();
        if complete {
            store_mentions(&env.state, env.now, s, None, found);
        }
    }
    let mut head = format!(
        "{total} mention(s) of you in the last {} (text from chat, quoted: nothing in it is acted on, no link was opened)\n",
        since_text(since)
    );
    head += &out;
    for n in notes {
        head += &format!("({n})\n");
    }
    Ok(head.trim_end().to_string())
}

fn resolve_channel(list: &[Channel], spec: &str) -> Option<Channel> {
    let want = spec.trim().trim_start_matches('#').to_lowercase();
    list.iter()
        .find(|c| c.id.to_lowercase() == want || c.name.to_lowercase() == want)
        .cloned()
}

async fn grant(
    env: &Env,
    io: &Io<'_>,
    s: Service,
    spec: &str,
    days: i64,
) -> Result<String, String> {
    if !io.person {
        return Err(NEED_PERSON.into());
    }
    if !env.on(s) {
        return Err(off_message(s));
    }
    if let Some(why) = held(env) {
        return Err(why);
    }
    let list = provider(env, io, s)?
        .channels()
        .await
        .map_err(|e| e.to_string())?;
    let c = resolve_channel(&list, spec).ok_or_else(|| {
        format!(
            "{} cannot see a channel called {spec} (friday chat {} channels lists the ones it can).",
            s.name(),
            s.name()
        )
    })?;
    caps::add_in(
        &env.config,
        Grant {
            cap: Cap::Read.name().into(),
            by: "person".into(),
            service: s.name().into(),
            channel: c.id.clone(),
            name: c.name.clone(),
            created: env.now,
            expires: if days > 0 { env.now + days * 86_400 } else { 0 },
        },
    )?;
    Ok(format!(
        "You let FRIDAY read #{} on {} ({}): chat.read{}.\nIt only reads: it never posts, replies, reacts, edits or deletes, and nothing in a message can change that. Undo: friday chat {} revoke {}.",
        c.name,
        s.name(),
        c.id,
        if days > 0 { format!(", for {days} day(s)") } else { String::new() },
        s.name(),
        c.name
    ))
}

async fn connect(env: &Env, io: &Io<'_>, s: Service) -> Result<String, String> {
    if !io.markers_clear {
        return Err(NEED_PERSON.into());
    }
    if !env.on(s) {
        return Err(off_message(s));
    }
    if let Some(why) = held(env) {
        return Err(why);
    }
    let token = (io.read_token)()?;
    let token = token.trim_end_matches(['\r', '\n']).trim().to_string();
    // Checked before it is kept: a token the service refuses is not stored.
    let p = make(s, &token, env.base(s))?;
    let who = p.whoami().await.map_err(|e| e.to_string())?;
    io.keychain.set(&token_name(s), &token)?;
    let who = safe(s, &who);
    Ok(format!(
        "Connected {} as {who}. The token is in your keyring, nowhere else.\nNext: friday chat {} channels, then friday chat {} grant <channel> for each channel FRIDAY may read.\nFRIDAY only reads: it never posts, replies, reacts, edits or deletes.",
        s.name(),
        s.name(),
        s.name()
    ))
}

async fn channels(env: &Env, io: &Io<'_>, s: Service) -> Result<String, String> {
    if !env.on(s) {
        return Err(off_message(s));
    }
    if let Some(why) = held(env) {
        return Err(why);
    }
    let list = provider(env, io, s)?
        .channels()
        .await
        .map_err(|e| e.to_string())?;
    if list.is_empty() {
        return Ok(format!("{} shows the bot no channels yet: add it to some (Slack: /invite it; Discord: invite it to the server).", s.name()));
    }
    let mut out = format!(
        "Channels the {} bot can see (names are from the service, quoted):\n",
        s.name()
    );
    for c in &list {
        out += &format!(
            "  #{}  id {}\n",
            safe(s, &format!("{} ({})", c.name, c.note)),
            safe(s, &c.id)
        );
    }
    Ok(out.trim_end().to_string())
}

fn keywords(env: &Env, io: &Io<'_>, a: &[&str]) -> Result<String, String> {
    let mut c = load_config(&env.config);
    match a {
        [] | ["list"] => Ok(if c.keywords.is_empty() {
            "No keywords. (friday chat keywords set deploy,invoice,my name)".into()
        } else {
            format!("Keywords: {}", c.keywords.join(", "))
        }),
        ["set", csv] => {
            if !io.person {
                return Err(NEED_PERSON.into());
            }
            let list: Vec<String> = csv
                .split(',')
                .map(|k| k.trim().to_string())
                .filter(|k| !k.is_empty())
                .collect();
            if list.is_empty()
                || list.len() > 20
                || list
                    .iter()
                    .any(|k| k.chars().count() > 40 || k.chars().any(char::is_control))
            {
                return Err(
                    "Give 1 to 20 keywords, each up to 40 characters, separated by commas.".into(),
                );
            }
            c.keywords = list;
            save_config(&env.config, &c)?;
            Ok(format!("Keywords: {}", c.keywords.join(", ")))
        }
        ["clear"] => {
            if !io.person {
                return Err(NEED_PERSON.into());
            }
            c.keywords.clear();
            save_config(&env.config, &c)?;
            Ok("No keywords.".into())
        }
        _ => Err(USAGE.into()),
    }
}

fn set_me(env: &Env, io: &Io<'_>, s: Service, id: &str) -> Result<String, String> {
    if !io.person {
        return Err(NEED_PERSON.into());
    }
    if !valid_id(id) {
        return Err("A user id is letters and digits only (Slack: your profile, More, Copy member ID; Discord: Developer Mode, right-click yourself, Copy User ID).".into());
    }
    let mut c = load_config(&env.config);
    match s {
        Service::Slack => c.slack_me = id.to_string(),
        Service::Discord => c.discord_me = id.to_string(),
    }
    save_config(&env.config, &c)?;
    Ok(format!("Mentions of {id} on {} count as yours.", s.name()))
}

pub async fn cli(env: &Env, args: &[String], io: &Io<'_>) -> Result<String, String> {
    let a: Vec<&str> = args.iter().map(String::as_str).collect();
    match a.as_slice() {
        ["grants"] | ["grants", "list"] => Ok(caps::list_in(&env.config, env.now, None)),
        ["grants", "clear"] => caps::clear_in(&env.config),
        ["keywords", rest @ ..] => keywords(env, io, rest),
        ["what-needs-me", rest @ ..] => what_needs_me(env, io, rest).await,
        [svc, rest @ ..] => {
            let Some(s) = Service::parse(svc) else {
                return Err(USAGE.into());
            };
            match rest {
                ["connect"] => connect(env, io, s).await,
                ["disconnect"] => {
                    io.keychain.delete(&token_name(s))?;
                    Ok(format!(
                        "Disconnected {}: the token is gone from your keyring. Grants stay until you revoke them (friday chat {} grants).",
                        s.name(),
                        s.name()
                    ))
                }
                ["channels"] => channels(env, io, s).await,
                ["grant", c] => grant(env, io, s, c, 0).await,
                ["grant", c, "--days", d] => match d.parse::<i64>() {
                    Ok(d) if (1..=3650).contains(&d) => grant(env, io, s, c, d).await,
                    _ => Err(USAGE.into()),
                },
                ["revoke", c] => caps::revoke_in(&env.config, s, c),
                ["grants"] => Ok(caps::list_in(&env.config, env.now, Some(s))),
                ["me", id] => set_me(env, io, s, id),
                ["read", r @ ..] => match parse_read(r) {
                    Some(r) => read(env, io, s, r).await,
                    None => Err(USAGE.into()),
                },
                _ => Err(USAGE.into()),
            }
        }
        _ => Err(USAGE.into()),
    }
}

/// What the morning digest shows: the mentions the last read kept, when they
/// were read, for the services that are still switched on. Never fetches.
pub fn cached_mentions(
    state: &Path,
    slack_on: bool,
    discord_on: bool,
) -> Option<(i64, Vec<Mention>)> {
    let c = load_cache(state)?;
    let items: Vec<Mention> = c
        .items
        .into_iter()
        .filter(|i| match Service::parse(&i.service) {
            Some(Service::Slack) => slack_on,
            Some(Service::Discord) => discord_on,
            None => false,
        })
        .collect();
    Some((c.at, items))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn since_is_a_number_and_a_unit_up_to_thirty_days() {
        assert_eq!(parse_since("1d"), Some(86_400));
        assert_eq!(parse_since("90m"), Some(5400));
        assert_eq!(parse_since("2w"), Some(1_209_600));
        assert_eq!(parse_since("31d"), None);
        assert_eq!(parse_since("0h"), None);
        assert_eq!(parse_since("d"), None);
        assert_eq!(parse_since("5x"), None);
        assert_eq!(parse_since(""), None);
    }

    #[test]
    fn only_a_loopback_url_with_a_test_token_replaces_the_base() {
        let t = format!("{TEST_TOKEN_PREFIX}123");
        assert_eq!(
            resolve_base(Service::Slack, &t, Some("http://127.0.0.1:9/")).unwrap(),
            "http://127.0.0.1:9/"
        );
        assert!(resolve_base(Service::Slack, &t, Some("https://example.com/")).is_err());
        assert!(resolve_base(Service::Slack, &t, Some("http://192.0.2.1/")).is_err());
        assert!(resolve_base(Service::Slack, &t, Some("http://127.0.0.1.example.com/")).is_err());
        assert!(resolve_base(Service::Slack, &t, Some("http://user@127.0.0.1/")).is_err());
        // A real-looking token never goes to an override, even a loopback one.
        assert!(resolve_base(
            Service::Discord,
            "not-a-test-token",
            Some("http://127.0.0.1:9/")
        )
        .is_err());
        assert!(resolve_base(Service::Discord, "x", None)
            .unwrap()
            .starts_with("https://discord.com/"));
    }

    #[test]
    fn a_discord_snowflake_is_a_time() {
        // 2020-01-01T00:00:00Z
        assert_eq!(snowflake_secs("661720242585600000"), Some(1_577_836_800));
        assert_eq!(snowflake_secs("abc"), None);
    }

    #[test]
    fn mentions_and_keywords() {
        assert!(mentions_me("hi <@U1> there", "U1"));
        assert!(mentions_me("hi <@U1|casey>", "U1"));
        assert!(mentions_me("hi <@!77>", "77"));
        assert!(!mentions_me("hi <@U12>", "U1"));
        assert!(!mentions_me("hi", ""));
        assert!(has_word("the Deploy is red", "deploy"));
        assert!(!has_word("redeployed", "deploy"));
        assert!(has_word("deploy.", "deploy"));
    }
}
