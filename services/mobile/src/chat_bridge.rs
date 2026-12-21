//! The chat bridge's core (step 4 of `docs/roadmap/integrations-2.md`): an
//! owner-only bot you reach from your phone's chat app. Everything that
//! decides anything lives here, never in a provider: who the owner is (the
//! one chat paired with a code shown on the desktop), what a message may do,
//! the hard stops, the ledger and the egress log. A provider (`chat_telegram`)
//! is only the five small calls of [`Channel`], so a new channel cannot loosen
//! anything.
//!
//! From the owner chat: a message is an ask (run as a goal at the person's
//! trust level, like a typed ask at the desktop), `/approve <id>` and `/deny
//! <id>` answer a held step, `/panic` runs `friday panic`, `/report` and
//! `/today` send the daily report and the brief, `/cancel` stops the running
//! ask. A message from any other chat is ignored: logged once per chat id,
//! never answered, never shown to a model. A forwarded message is someone
//! else's words, so it is never an ask. Replies go out as plain text, masked.
//!
//! The switch `telegram-bridge` is off until the person turns it on; private
//! mode, panic and the switch each stop it from receiving and from sending.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// The switch (default off).
pub const SWITCH: &str = "telegram-bridge";
/// How long a pairing code works.
pub const CODE_TTL_SECS: i64 = 600;
/// Wrong tries before a pairing code is thrown away.
const MAX_TRIES: u32 = 5;
/// A held step can be approved from the chat for this long.
pub const HELD_TTL_SECS: i64 = 15 * 60;
/// At most this many steps are held at once; the oldest is forgotten.
const MAX_HELD: usize = 5;
/// A message older than this when it is read is dropped (never replayed).
pub const MAX_MESSAGE_AGE_SECS: i64 = 600;
/// The longest ask taken from the chat.
pub const MAX_ASK_CHARS: usize = 4000;
/// The longest held action shown, and so the longest one that can be approved
/// from the chat: an action is approved only when all of it was shown.
const MAX_SHOWN_ACTION: usize = 800;
/// A reply is sent in at most this many messages.
const MAX_CHUNKS: usize = 3;

// ---- the provider side ----

/// One message from a chat, as a provider reports it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Inbound {
    pub chat_id: i64,
    pub sender_id: i64,
    pub text: String,
    /// Unix seconds, from the provider.
    pub date: i64,
    /// Forwarded from someone else, or sent through another bot.
    pub forwarded: bool,
    /// A one-to-one chat (never a group or a channel).
    pub private_chat: bool,
}

/// What a read of the channel brought.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Batch {
    pub messages: Vec<Inbound>,
    /// Where the next read starts (the provider's own cursor).
    pub next: i64,
}

#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// The most characters one message may carry.
    pub max_chars: usize,
}

/// Why a call failed, in words that never hold the bot token.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChannelError {
    /// The provider says the credentials are not accepted.
    Unauthorized,
    /// Slow down for this many seconds.
    RateLimited(u64),
    Other(String),
}

/// A chat provider: receive, send, show typing, report its limits.
#[async_trait]
pub trait Channel: Send + Sync + 'static {
    /// "telegram": names the files and the log lines.
    fn name(&self) -> &'static str;
    /// The host the calls go to (logged; never a URL).
    fn host(&self) -> String;
    fn limits(&self) -> Limits;
    /// Messages after `cursor`, waiting up to `wait_secs` for one to arrive.
    async fn receive(&self, cursor: i64, wait_secs: u64) -> Result<Batch, ChannelError>;
    /// Plain text only.
    async fn send(&self, chat_id: i64, text: &str) -> Result<(), ChannelError>;
    async fn typing(&self, chat_id: i64) -> Result<(), ChannelError>;
}

// ---- the daemon side ----

/// A step the goal runner stopped on and wants a yes for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeldStep {
    pub action: String,
    pub kind: Option<String>,
    pub details: Vec<String>,
    /// The id of the card the daemon issued for this step (K8): the yes presents it.
    pub approval_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GoalEnd {
    Answer(String),
    Held(HeldStep),
    Failed(String),
}

/// Runs a goal like a typed ask. With `confirm`, the held step with exactly
/// that action may run.
#[async_trait]
pub trait Goals: Send + Sync + 'static {
    async fn run(&self, request: &str, confirm: Option<&str>) -> GoalEnd;
    /// The yes to a held step, with the id of the card the daemon issued for it (K8).
    /// Without the id the daemon asks again, so a goal runner that takes no id (a test's)
    /// may ignore it.
    async fn run_approved(
        &self,
        request: &str,
        confirm: &str,
        _approval_id: Option<&str>,
    ) -> GoalEnd {
        self.run(request, Some(confirm)).await
    }
    async fn cancel(&self);
}

pub trait Controls: Send + Sync + 'static {
    /// `friday panic`, now.
    fn panic(&self) -> Result<(), String>;
    /// The daily report.
    fn report(&self) -> String;
    /// The brief.
    fn today(&self) -> String;
}

// ---- files ----

fn owner_path(cfg: &Path, ch: &str) -> PathBuf {
    cfg.join(format!("chat-{ch}.json"))
}
fn pair_path(state: &Path, ch: &str) -> PathBuf {
    state.join(format!("chat-{ch}-pair.json"))
}
fn cursor_path(state: &Path, ch: &str) -> PathBuf {
    state.join(format!("chat-{ch}-cursor"))
}
fn ignored_path(state: &Path, ch: &str) -> PathBuf {
    state.join(format!("chat-{ch}-ignored.jsonl"))
}
/// What the running bridge says it is doing (`friday chat telegram status`).
pub fn live_path(state: &Path, ch: &str) -> PathBuf {
    state.join(format!("chat-{ch}-live.json"))
}

fn write_private(path: &Path, text: &str) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let tmp = path.with_extension("tmp");
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    {
        use std::io::Write;
        let mut f = o.open(&tmp).map_err(|e| e.to_string())?;
        f.write_all(text.as_bytes()).map_err(|e| e.to_string())?;
    }
    std::fs::rename(&tmp, path).map_err(|e| e.to_string())
}

/// The one paired chat and the person's settings for it (config folder, 0600,
/// no token in it).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Owner {
    #[serde(default)]
    pub version: u32,
    /// The bot's public name, for the person's own reference.
    #[serde(default)]
    pub bot: String,
    #[serde(default)]
    pub chat: Option<i64>,
    #[serde(default)]
    pub user: Option<i64>,
    /// `friday chat telegram approvals on`: a held step may be approved from the chat.
    #[serde(default)]
    pub approvals: bool,
    #[serde(default)]
    pub paired: i64,
}

pub fn load_owner(cfg: &Path, ch: &str) -> Owner {
    std::fs::read_to_string(owner_path(cfg, ch))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

pub fn save_owner(cfg: &Path, ch: &str, o: &Owner) -> Result<(), String> {
    let mut o = o.clone();
    o.version = 1;
    let text = serde_json::to_string_pretty(&o).map_err(|e| e.to_string())?;
    write_private(&owner_path(cfg, ch), &(text + "\n"))
}

// ---- pairing ----

#[derive(Serialize, Deserialize)]
struct Pending {
    salt: String,
    hash: String,
    expires: i64,
    tries: u32,
}

fn code_hash(salt: &str, code: &str) -> String {
    let mut h = Sha256::new();
    h.update(salt.as_bytes());
    h.update(b":");
    h.update(code.as_bytes());
    hex(&h.finalize())
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// A new six-digit code, valid for [`CODE_TTL_SECS`] and good once. Only a
/// salted hash is kept on disk.
pub fn start_pairing(state: &Path, ch: &str, now: i64) -> Result<String, String> {
    use rand::Rng;
    let mut rng = rand::thread_rng();
    let code = format!("{:06}", rng.gen_range(0..1_000_000u32));
    let salt = format!("{:016x}", rng.gen::<u64>());
    let p = Pending {
        hash: code_hash(&salt, &code),
        salt,
        expires: now + CODE_TTL_SECS,
        tries: 0,
    };
    let text = serde_json::to_string(&p).map_err(|e| e.to_string())?;
    write_private(&pair_path(state, ch), &text)?;
    Ok(code)
}

fn load_pending(state: &Path, ch: &str) -> Option<Pending> {
    std::fs::read_to_string(pair_path(state, ch))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
}

/// Seconds a pending code has left, if there is one.
pub fn pairing_left(state: &Path, ch: &str, now: i64) -> Option<i64> {
    load_pending(state, ch)
        .map(|p| p.expires - now)
        .filter(|left| *left > 0)
}

pub fn cancel_pairing(state: &Path, ch: &str) {
    let _ = std::fs::remove_file(pair_path(state, ch));
}

#[derive(Debug, PartialEq, Eq)]
pub enum Pair {
    /// The code was right; it is used up.
    Ok,
    /// A code was pending and this was not it.
    Wrong,
    /// No code is pending (or it ran out).
    NoCode,
}

pub fn try_pair(state: &Path, ch: &str, code: &str, now: i64) -> Pair {
    let Some(mut p) = load_pending(state, ch) else {
        return Pair::NoCode;
    };
    if p.expires <= now || p.tries >= MAX_TRIES {
        cancel_pairing(state, ch);
        return Pair::NoCode;
    }
    let right = code.len() == 6
        && code.bytes().all(|b| b.is_ascii_digit())
        && code_hash(&p.salt, code) == p.hash;
    if right {
        cancel_pairing(state, ch);
        return Pair::Ok;
    }
    p.tries += 1;
    if p.tries >= MAX_TRIES {
        cancel_pairing(state, ch);
    } else if let Ok(text) = serde_json::to_string(&p) {
        let _ = write_private(&pair_path(state, ch), &text);
    }
    Pair::Wrong
}

// ---- holds ----

/// The first eight hex digits of the SHA-256 of an action's exact text.
pub fn action_hash(action: &str) -> String {
    let mut h = Sha256::new();
    h.update(action.as_bytes());
    hex(&h.finalize())[..8].to_string()
}

fn hold_id(n: u32, action: &str) -> String {
    format!("{n}-{}", action_hash(action))
}

struct HeldEntry {
    n: u32,
    request: String,
    action: String,
    approval_id: Option<String>,
    at: i64,
    /// All of the exact action was shown, unchanged.
    approvable: bool,
}

fn parse_id(arg: &str) -> Option<(u32, Option<String>)> {
    let arg = arg.trim();
    let (n, h) = match arg.split_once('-') {
        Some((n, h)) => (n, Some(h.to_string())),
        None => (arg, None),
    };
    Some((n.parse().ok()?, h))
}

// ---- text ----

/// Plain text for a chat: control, bidirectional and zero-width characters
/// removed, secrets masked.
pub fn plain(text: &str) -> String {
    let cleaned: String = text
        .chars()
        .filter(|c| {
            (*c == '\n' || *c == '\t' || !c.is_control())
                && !matches!(
                    c,
                    '\u{061C}'
                        | '\u{200B}'..='\u{200F}'
                        | '\u{202A}'..='\u{202E}'
                        | '\u{2060}'
                        | '\u{2066}'..='\u{2069}'
                        | '\u{FEFF}'
                )
        })
        .collect();
    crate::stop_detail::mask_stop_text(&cleaned)
}

fn chunks(text: &str, max: usize) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() && out.len() < MAX_CHUNKS {
        let mut end = (i + max).min(chars.len());
        if end < chars.len() {
            if let Some(nl) = chars[i..end].iter().rposition(|c| *c == '\n') {
                if nl > max / 2 {
                    end = i + nl + 1;
                }
            }
        }
        out.push(chars[i..end].iter().collect::<String>());
        i = end;
    }
    if i < chars.len() {
        if let Some(last) = out.last_mut() {
            last.push_str(&format!(
                "\n... ({} more characters were left out)",
                chars.len() - i
            ));
        }
    }
    out
}

/// The wait before retry number `failures` (1, 2, 3 ...): doubling, capped.
pub fn backoff(failures: u32, base: Duration, max: Duration) -> Duration {
    let shift = failures.saturating_sub(1).min(16);
    base.saturating_mul(1u32 << shift).min(max)
}

const HELP: &str = "FRIDAY here. Send a message to ask me something.\n\
/approve <id> and /deny <id> answer a step that is waiting for your yes\n\
/cancel stops the ask that is running\n\
/report the daily report, /today what needs you\n\
/panic stops everything FRIDAY does on its own, right away";

const FORWARDED: &str = "That message was forwarded, so it is someone else's words and I do not act on it. Write your own message to ask me something.";

const PAIRED: &str = "Paired. This is now the only chat FRIDAY answers. Send a message to ask me something; /help lists the rest. Approving held steps from here is off until you turn it on at the desktop (friday chat telegram approvals on).";

/// The code in `/pair 123456` (or `/pair@BotName 123456`).
fn pair_code(text: &str) -> Option<&str> {
    let rest = text.trim().strip_prefix("/pair")?;
    let rest = match rest.strip_prefix('@') {
        Some(r) => r.split_once(char::is_whitespace).map_or("", |(_, c)| c),
        None => rest,
    };
    if !rest.is_empty() && !rest.starts_with(char::is_whitespace) {
        return None;
    }
    Some(rest.trim())
}

// ---- the bridge ----

#[derive(Clone)]
pub struct Settings {
    /// Config folder (the owner file, the switch's flag file).
    pub cfg_dir: PathBuf,
    /// State folder (the pairing code, the cursor, the panic marker).
    pub state_dir: PathBuf,
    pub egress: PathBuf,
    /// Where the action log (the ledger) is kept.
    pub audit_dir: Option<PathBuf>,
    /// How often "typing" is shown while an ask runs.
    pub typing_every: Duration,
    /// How long one read waits for a message.
    pub poll_wait_secs: u64,
    /// How often a stopped bridge looks at its switch again (no network).
    pub idle_wait: Duration,
    pub backoff_base: Duration,
    pub backoff_max: Duration,
    /// Whether private mode is on.
    pub private: Arc<dyn Fn() -> bool + Send + Sync>,
    /// The time, in unix seconds (a test sets its own).
    pub now: Arc<dyn Fn() -> i64 + Send + Sync>,
}

impl Settings {
    pub fn new(cfg_dir: PathBuf, state_dir: PathBuf) -> Self {
        let s = state_dir.clone();
        Settings {
            cfg_dir,
            egress: state_dir.join("egress.jsonl"),
            audit_dir: Some(state_dir.clone()),
            state_dir,
            typing_every: Duration::from_secs(4),
            poll_wait_secs: 30,
            idle_wait: Duration::from_secs(15),
            backoff_base: Duration::from_secs(1),
            backoff_max: Duration::from_secs(300),
            private: Arc::new(move || crate::decision_cards::is_private_mode(&s)),
            now: Arc::new(now_secs),
        }
    }
}

/// Why the bridge is not receiving or sending.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stop {
    SwitchOff,
    Private,
    Panic,
    /// `/panic` came from the chat itself: stopped until the daemon restarts.
    Halted,
    /// No chat is paired and no pairing code is waiting.
    NotPaired,
}

impl Stop {
    pub fn why(&self) -> &'static str {
        match self {
            Stop::SwitchOff => "stopped: the telegram-bridge switch is off",
            Stop::Private => "stopped: private mode is on (nothing is received or sent)",
            Stop::Panic => "stopped: panic is on (friday panic off)",
            Stop::Halted => {
                "stopped: /panic came from the chat (it stays stopped until FRIDAY restarts)"
            }
            Stop::NotPaired => "waiting: no chat is paired (friday chat telegram pair)",
        }
    }
}

/// Whether the bridge may run now, without needing a token.
pub fn gate_for(s: &Settings, ch: &str, halted: bool, now: i64) -> Result<(), Stop> {
    let on = s.cfg_dir.join(SWITCH).is_file() && crate::features::on_in_dir(&s.cfg_dir, SWITCH);
    if !on {
        return Err(Stop::SwitchOff);
    }
    if halted {
        return Err(Stop::Halted);
    }
    if s.state_dir.join("panic").exists() {
        return Err(Stop::Panic);
    }
    if (s.private)() {
        return Err(Stop::Private);
    }
    if load_owner(&s.cfg_dir, ch).chat.is_none() && pairing_left(&s.state_dir, ch, now).is_none() {
        return Err(Stop::NotPaired);
    }
    Ok(())
}

/// Writes what the bridge is doing, when it changed.
pub fn write_live(state: &Path, ch: &str, text: &str) {
    let path = live_path(state, ch);
    let same = std::fs::read_to_string(&path)
        .ok()
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        .is_some_and(|v| v["state"] == text);
    if !same {
        let line = serde_json::json!({ "state": text, "since": chrono::Utc::now().timestamp() });
        let _ = write_private(&path, &line.to_string());
    }
}

#[derive(Default)]
struct Rt {
    held: Vec<HeldEntry>,
    next_n: u32,
    active: Option<tokio::task::JoinHandle<()>>,
    ignored: HashSet<i64>,
}

pub struct Bridge<C: Channel> {
    ch: Arc<C>,
    goals: Arc<dyn Goals>,
    controls: Arc<dyn Controls>,
    s: Settings,
    rt: Mutex<Rt>,
    halted: AtomicBool,
    /// Owner messages that came in while the bridge was not listening.
    missed: AtomicUsize,
}

/// Stops its task when dropped: the typing indicator never outlives its ask.
struct Typing(tokio::task::JoinHandle<()>);

impl Drop for Typing {
    fn drop(&mut self) {
        self.0.abort();
    }
}

fn now_secs() -> i64 {
    chrono::Utc::now().timestamp()
}

impl<C: Channel> Bridge<C> {
    pub fn new(
        ch: C,
        goals: Arc<dyn Goals>,
        controls: Arc<dyn Controls>,
        s: Settings,
    ) -> Arc<Self> {
        let ignored = std::fs::read_to_string(ignored_path(&s.state_dir, ch.name()))
            .unwrap_or_default()
            .lines()
            .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
            .filter_map(|v| v["chat_id"].as_i64())
            .collect();
        Arc::new(Bridge {
            ch: Arc::new(ch),
            goals,
            controls,
            s,
            rt: Mutex::new(Rt {
                ignored,
                ..Rt::default()
            }),
            halted: AtomicBool::new(false),
            missed: AtomicUsize::new(0),
        })
    }

    fn rt(&self) -> std::sync::MutexGuard<'_, Rt> {
        self.rt.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn now(&self) -> i64 {
        (self.s.now)()
    }

    pub fn gate(&self) -> Result<(), Stop> {
        gate_for(
            &self.s,
            self.ch.name(),
            self.halted.load(Ordering::SeqCst),
            self.now(),
        )
    }

    fn audit(&self, event: &str, id: &str) {
        if let Some(dir) = &self.s.audit_dir {
            crate::desktop_tool::append_audit(
                dir,
                &serde_json::json!({
                    "ts": chrono::Local::now().to_rfc3339(),
                    "verb": "chat_bridge",
                    "channel": self.ch.name(),
                    "event": event,
                    "id": id,
                    "ok": true,
                }),
            );
        }
    }

    /// One line in the egress log for a call out: where, how big, what kind.
    /// Never the text.
    fn log_out(&self, kind: &str, bytes: usize, result: &Result<(), ChannelError>) {
        crate::sent_log::log_at(
            &self.s.egress,
            &friday_intelligence::FlowLine {
                flow: "chat",
                provider: self.ch.name(),
                kind,
                host: &self.ch.host(),
                switch: "telegram-bridge",
                sent: bytes,
                received: None,
                ok: result.is_ok(),
                error: Some(match result {
                    Err(ChannelError::RateLimited(_)) => "free_limit",
                    Err(ChannelError::Other(m)) if m.contains("timed out") => "timeout",
                    _ => "other",
                }),
            },
        );
    }

    /// Sends `text` to the owner chat: cleaned, masked, in plain text, in at
    /// most a few messages. Nothing goes while the bridge is stopped, unless
    /// `force` (the answer to `/panic`).
    async fn say(&self, chat: i64, text: &str, kind: &str, force: bool) {
        if !force && self.gate().is_err() {
            return;
        }
        let text = plain(text);
        let text = if text.trim().is_empty() {
            "(nothing to say)".to_string()
        } else {
            text
        };
        for part in chunks(&text, self.ch.limits().max_chars) {
            let r = self.ch.send(chat, &part).await;
            self.log_out(kind, part.len(), &r);
        }
    }

    fn typing_task(self: &Arc<Self>, chat: i64) -> Typing {
        let me = self.clone();
        Typing(tokio::spawn(async move {
            loop {
                if me.gate().is_err() {
                    break;
                }
                let r = me.ch.typing(chat).await;
                me.log_out("chat.typing", 24, &r);
                tokio::time::sleep(me.s.typing_every).await;
            }
        }))
    }

    /// Reads and answers messages until the bridge has to stop; says why.
    pub async fn run(self: &Arc<Self>) -> Stop {
        let name = self.ch.name();
        let mut failures = 0u32;
        // What is waiting when the run starts was sent while nobody listened.
        let mut backlog = true;
        loop {
            if let Err(stop) = self.gate() {
                write_live(&self.s.state_dir, name, stop.why());
                return stop;
            }
            write_live(&self.s.state_dir, name, "polling");
            let cursor = read_cursor(&self.s.state_dir, name);
            let wait = if backlog { 0 } else { self.s.poll_wait_secs };
            match self.ch.receive(cursor, wait).await {
                Ok(batch) => {
                    failures = 0;
                    if let Err(stop) = self.gate() {
                        write_live(&self.s.state_dir, name, stop.why());
                        return stop;
                    }
                    // The cursor moves before the messages are handled: a crash
                    // loses a message, it never replays an ask or an approval.
                    if batch.next != cursor {
                        let _ = write_private(
                            &cursor_path(&self.s.state_dir, name),
                            &batch.next.to_string(),
                        );
                    }
                    for m in batch.messages {
                        self.handle_with(m, backlog).await;
                    }
                    backlog = false;
                    self.tell_missed().await;
                }
                Err(ChannelError::Unauthorized) => {
                    write_live(
                        &self.s.state_dir,
                        name,
                        "waiting: the bot token is not accepted (friday chat telegram connect)",
                    );
                    tokio::time::sleep(self.s.backoff_max).await;
                }
                Err(ChannelError::RateLimited(secs)) => {
                    write_live(&self.s.state_dir, name, "waiting: told to slow down");
                    tokio::time::sleep(Duration::from_secs(secs.clamp(1, 3600))).await;
                }
                Err(ChannelError::Other(why)) => {
                    failures += 1;
                    write_live(
                        &self.s.state_dir,
                        name,
                        &format!("retrying after an error ({why})"),
                    );
                    tokio::time::sleep(backoff(failures, self.s.backoff_base, self.s.backoff_max))
                        .await;
                }
            }
        }
    }

    /// A message sent while the bridge was stopped (off, private, panicked or
    /// FRIDAY not running) is not acted on later: it was never heard, and it
    /// may not mean now what it meant then. Say so once.
    async fn tell_missed(&self) {
        let n = self.missed.swap(0, Ordering::SeqCst);
        if n == 0 {
            return;
        }
        if let Some(chat) = load_owner(&self.s.cfg_dir, self.ch.name()).chat {
            let msg = format!("I was not listening when you sent {n} message(s) (FRIDAY was stopped or off), so I did not act on them. Send them again if you still want them.");
            self.say(chat, &msg, "chat.reply", false).await;
        }
    }

    /// Waits for the ask that is running, if any (for tests).
    pub async fn wait_idle(&self) {
        let h = self.rt().active.take();
        if let Some(h) = h {
            let _ = h.await;
        }
    }

    fn busy(&self) -> bool {
        self.rt().active.as_ref().is_some_and(|h| !h.is_finished())
    }

    fn note_ignored(&self, chat_id: i64) {
        if !self.rt().ignored.insert(chat_id) {
            return;
        }
        let line = serde_json::json!({
            "ts": chrono::Utc::now().timestamp(),
            "chat_id": chat_id,
            "note": "a message from a chat that is not the owner's was ignored",
        });
        let path = ignored_path(&self.s.state_dir, self.ch.name());
        let _ = std::fs::create_dir_all(&self.s.state_dir);
        let mut o = std::fs::OpenOptions::new();
        o.create(true).append(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
        if let Ok(mut f) = o.open(path) {
            use std::io::Write;
            let _ = writeln!(f, "{line}");
        }
        tracing::warn!(
            "[chat] ignored a message from a chat that is not the owner's (once per chat; see the ignored log)"
        );
    }

    /// One message. Strangers are ignored; the owner's is a command or an ask.
    pub async fn handle(self: &Arc<Self>, m: Inbound) {
        self.handle_with(m, false).await;
    }

    /// `backlog`: the message was already waiting when the bridge started.
    async fn handle_with(self: &Arc<Self>, m: Inbound, backlog: bool) {
        if self.gate().is_err() || self.now() - m.date > MAX_MESSAGE_AGE_SECS {
            return;
        }
        let name = self.ch.name();
        let owner = load_owner(&self.s.cfg_dir, name);
        let is_owner =
            m.private_chat && owner.chat == Some(m.chat_id) && owner.user == Some(m.sender_id);
        if is_owner && backlog {
            self.missed.fetch_add(1, Ordering::SeqCst);
            return;
        }
        if !is_owner {
            self.stranger(m, owner).await;
            return;
        }
        let text = m.text.trim();
        if m.forwarded {
            self.say(m.chat_id, FORWARDED, "chat.reply", false).await;
            return;
        }
        if text.is_empty() {
            return;
        }
        if let Some(rest) = text.strip_prefix('/') {
            let (cmd, arg) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
            let cmd = cmd.split('@').next().unwrap_or("").to_ascii_lowercase();
            self.command(m.chat_id, &cmd, arg.trim(), &owner).await;
            return;
        }
        if text.chars().count() > MAX_ASK_CHARS {
            let n = text.chars().count();
            let msg = format!("That message is too long to ask ({n} characters; at most {MAX_ASK_CHARS}). Nothing was done.");
            self.say(m.chat_id, &msg, "chat.reply", false).await;
            return;
        }
        if self.busy() {
            let msg = "Still working on your last message. /cancel stops it.";
            self.say(m.chat_id, msg, "chat.reply", false).await;
            return;
        }
        self.audit("ask", "");
        self.start_goal(m.chat_id, text.to_string(), None, None);
    }

    /// A message from a chat that is not the owner's. Only a right pairing
    /// code gets an answer; everything else is ignored without a word.
    async fn stranger(&self, m: Inbound, owner: Owner) {
        if owner.chat.is_none() && m.private_chat && !m.forwarded {
            if let Some(code) = pair_code(&m.text) {
                if try_pair(&self.s.state_dir, self.ch.name(), code, self.now()) == Pair::Ok {
                    let mut o = owner;
                    o.chat = Some(m.chat_id);
                    o.user = Some(m.sender_id);
                    o.paired = self.now();
                    let reply = match save_owner(&self.s.cfg_dir, self.ch.name(), &o) {
                        Ok(()) => {
                            self.audit("paired", "");
                            PAIRED
                        }
                        Err(_) => "The code was right but FRIDAY could not save the pairing. Nothing changed.",
                    };
                    self.say(m.chat_id, reply, "chat.reply", false).await;
                    return;
                }
            }
        }
        self.note_ignored(m.chat_id);
    }

    async fn command(self: &Arc<Self>, chat: i64, cmd: &str, arg: &str, owner: &Owner) {
        match cmd {
            "start" | "help" => self.say(chat, HELP, "chat.reply", false).await,
            "pair" => {
                self.say(chat, "This chat is already paired.", "chat.reply", false)
                    .await
            }
            "panic" => self.panic(chat).await,
            "approve" => self.approve(chat, arg, owner).await,
            "deny" => self.deny(chat, arg).await,
            "cancel" => self.cancel(chat).await,
            "report" => {
                let t = self.controls.report();
                self.say(chat, &t, "chat.report", false).await;
            }
            "today" => {
                let t = self.controls.today();
                self.say(chat, &t, "chat.report", false).await;
            }
            _ => {
                let msg = "I do not know that command. /help lists them.";
                self.say(chat, msg, "chat.reply", false).await;
            }
        }
    }

    /// `/panic`: always allowed, no questions. The bridge stops for good (until
    /// FRIDAY restarts) and the reply goes out last, since `friday panic`
    /// stops the daemon that sends it.
    async fn panic(&self, chat: i64) {
        let r = self.controls.panic();
        self.halted.store(true, Ordering::SeqCst);
        if let Some(h) = self.rt().active.take() {
            h.abort();
        }
        self.audit("panic", "");
        let msg = match r {
            Ok(()) => "FRIDAY is stopping everything it does on its own: agents, goals, standing tasks, voice, capture. It stays stopped, and this chat goes quiet, until you run friday panic off at the computer.".to_string(),
            Err(e) => format!("I could not run friday panic ({e}). Run it at the computer: friday panic on. This chat is stopped."),
        };
        self.say(chat, &msg, "chat.reply", true).await;
    }

    async fn cancel(&self, chat: i64) {
        let h = self.rt().active.take();
        let running = h.as_ref().is_some_and(|h| !h.is_finished());
        if let Some(h) = h {
            h.abort();
        }
        self.goals.cancel().await;
        self.audit("cancel", "");
        let msg = if running {
            "Cancelled."
        } else {
            "Nothing from this chat was running."
        };
        self.say(chat, msg, "chat.reply", false).await;
    }

    async fn deny(&self, chat: i64, arg: &str) {
        let Some((n, _)) = parse_id(arg) else {
            self.say(
                chat,
                "Usage: /deny <id> (the id comes with the held step).",
                "chat.reply",
                false,
            )
            .await;
            return;
        };
        let found = {
            let mut rt = self.rt();
            let before = rt.held.len();
            rt.held.retain(|h| h.n != n);
            rt.held.len() != before
        };
        let msg = if found {
            self.audit("denied", &n.to_string());
            "Dropped: that step will not run."
        } else {
            "No held step with that id (it may have run, been dropped or expired)."
        };
        self.say(chat, msg, "chat.reply", false).await;
    }

    /// `/approve <id>`: only with approvals turned on, only a step still held,
    /// only when the id's hash is the hash of the exact action held under it,
    /// and only when all of that action was shown. The step then runs by
    /// asking again with exactly that action confirmed; if the step has
    /// changed, the goal runner asks again instead (a new id).
    async fn approve(self: &Arc<Self>, chat: i64, arg: &str, owner: &Owner) {
        if !owner.approvals {
            self.audit("approve_refused_off", "");
            self.say(chat, "Approving from Telegram is off, so nothing was approved. Approve at the desktop or on your phone, or turn it on at the computer: friday chat telegram approvals on.", "chat.reply", false).await;
            return;
        }
        let Some((n, Some(hash))) = parse_id(arg) else {
            self.say(
                chat,
                "Usage: /approve <id> (the whole id, like 3-1a2b3c4d, comes with the held step).",
                "chat.reply",
                false,
            )
            .await;
            return;
        };
        if self.busy() {
            self.say(
                chat,
                "Still working on your last message. /cancel stops it; the held step stays held.",
                "chat.reply",
                false,
            )
            .await;
            return;
        }
        let now = self.now();
        let verdict: Result<HeldEntry, &str> = {
            let mut rt = self.rt();
            match rt.held.iter().position(|h| h.n == n) {
                None => Err("No held step with that id (it may have run, been dropped or expired). Ask again to get a fresh one."),
                Some(i) if now - rt.held[i].at > HELD_TTL_SECS => {
                    rt.held.remove(i);
                    Err("That step is stale (it has been waiting more than 15 minutes), so it was dropped. Ask again.")
                }
                Some(i) if action_hash(&rt.held[i].action) != hash => {
                    Err("That id does not match the action I am holding under it, so nothing ran. Use the id exactly as shown.")
                }
                Some(i) if !rt.held[i].approvable => {
                    Err("That action was too long or hid a secret, so it was not shown in full here. Approve it at the desktop or on your phone.")
                }
                Some(i) => Ok(rt.held.remove(i)),
            }
        };
        match verdict {
            Err(why) => {
                self.audit("approve_refused", &n.to_string());
                self.say(chat, why, "chat.reply", false).await;
            }
            Ok(h) => {
                self.audit("approved", &hold_id(h.n, &h.action));
                self.start_goal(chat, h.request, Some(h.action), h.approval_id);
            }
        }
    }

    fn start_goal(
        self: &Arc<Self>,
        chat: i64,
        request: String,
        confirm: Option<String>,
        approval_id: Option<String>,
    ) {
        let me = self.clone();
        let handle = tokio::spawn(async move {
            let typing = me.typing_task(chat);
            let end = match confirm.as_deref() {
                Some(c) => {
                    me.goals
                        .run_approved(&request, c, approval_id.as_deref())
                        .await
                }
                None => me.goals.run(&request, None).await,
            };
            // The indicator stops before the reply goes.
            drop(typing);
            me.finish(chat, request, end).await;
        });
        self.rt().active = Some(handle);
    }

    async fn finish(&self, chat: i64, request: String, end: GoalEnd) {
        match end {
            GoalEnd::Answer(t) => self.say(chat, &t, "chat.reply", false).await,
            GoalEnd::Failed(e) => {
                let msg = format!("That did not finish: {e}");
                self.say(chat, &msg, "chat.reply", false).await;
            }
            GoalEnd::Held(step) => {
                let (id, approvable) = {
                    let mut rt = self.rt();
                    rt.next_n += 1;
                    let n = rt.next_n;
                    let shown = plain(&step.action);
                    let approvable = shown == step.action
                        && step.action.chars().count() <= MAX_SHOWN_ACTION
                        && !step.action.is_empty();
                    rt.held.push(HeldEntry {
                        n,
                        request,
                        action: step.action.clone(),
                        approval_id: step.approval_id.clone(),
                        at: self.now(),
                        approvable,
                    });
                    if rt.held.len() > MAX_HELD {
                        rt.held.remove(0);
                    }
                    (hold_id(n, &step.action), approvable)
                };
                self.audit("held", &id);
                let on = load_owner(&self.s.cfg_dir, self.ch.name()).approvals;
                let mut msg = String::from("A step is waiting for your yes. Nothing has run.\n");
                if let Some(k) = &step.kind {
                    msg.push_str(&format!("Kind: {k}\n"));
                }
                let shown = plain(&step.action);
                let shown: String = shown.chars().take(MAX_SHOWN_ACTION).collect();
                msg.push_str(&format!("Exact action: {shown}\n"));
                for d in step.details.iter().take(4) {
                    msg.push_str(&format!("{d}\n"));
                }
                msg.push_str(&format!("Id: {id}\n"));
                if on && approvable {
                    msg.push_str(&format!(
                        "To allow exactly this: /approve {id}\nTo drop it: /deny {id}"
                    ));
                } else if on {
                    msg.push_str(&format!("It cannot be approved from here (too long or it hid a secret): approve it at the desktop or on your phone. /deny {id} drops it."));
                } else {
                    msg.push_str(&format!("Approving from Telegram is off: approve it at the desktop or on your phone. /deny {id} drops it."));
                }
                self.say(chat, &msg, "chat.held", false).await;
            }
        }
    }
}

fn read_cursor(state: &Path, ch: &str) -> i64 {
    std::fs::read_to_string(cursor_path(state, ch))
        .ok()
        .and_then(|t| t.trim().parse().ok())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!(
            "friday-chat-{name}-{}-{}",
            std::process::id(),
            rand::random::<u32>()
        ));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn a_code_expires_works_once_and_dies_after_five_wrong_tries() {
        let d = tmp("pair");
        let code = start_pairing(&d, "t", 1000).unwrap();
        assert_eq!(code.len(), 6);
        assert!(!std::fs::read_to_string(pair_path(&d, "t"))
            .unwrap()
            .contains(&code));
        assert_eq!(pairing_left(&d, "t", 1000), Some(CODE_TTL_SECS));
        // Too late.
        assert_eq!(try_pair(&d, "t", &code, 1000 + CODE_TTL_SECS), Pair::NoCode);
        assert!(!pair_path(&d, "t").exists());
        // In time, once.
        let code = start_pairing(&d, "t", 1000).unwrap();
        let wrong = if code == "000000" { "000001" } else { "000000" };
        assert_eq!(try_pair(&d, "t", wrong, 1001), Pair::Wrong);
        assert_eq!(try_pair(&d, "t", "12345", 1001), Pair::Wrong);
        assert_eq!(try_pair(&d, "t", &code, 1002), Pair::Ok);
        assert_eq!(try_pair(&d, "t", &code, 1003), Pair::NoCode);
        // Five wrong tries and even the right code is gone.
        let code = start_pairing(&d, "t", 1000).unwrap();
        for _ in 0..5 {
            assert_eq!(try_pair(&d, "t", wrong_for(&code), 1001), Pair::Wrong);
        }
        assert_eq!(try_pair(&d, "t", &code, 1001), Pair::NoCode);
        let _ = std::fs::remove_dir_all(&d);
    }

    fn wrong_for(code: &str) -> &'static str {
        if code == "000000" {
            "000001"
        } else {
            "000000"
        }
    }

    #[test]
    fn the_wait_doubles_to_a_cap() {
        let b = Duration::from_secs(1);
        let m = Duration::from_secs(300);
        let w: Vec<u64> = (1..=11).map(|n| backoff(n, b, m).as_secs()).collect();
        assert_eq!(w, [1, 2, 4, 8, 16, 32, 64, 128, 256, 300, 300]);
        assert_eq!(backoff(500, b, m), m);
    }

    #[test]
    fn plain_text_has_no_control_or_direction_characters_and_no_secrets() {
        let t = plain("a\u{202e}b\u{200b}c\u{7}d\ne OPENAI_API_KEY=abcdef0123456789abcdef");
        assert!(t.starts_with("abcd\ne "));
        assert!(!t.contains("abcdef0123456789abcdef"));
    }

    #[test]
    fn long_text_is_cut_into_a_few_messages_and_says_so() {
        let c = chunks(&"x".repeat(100), 30);
        assert_eq!(c.len(), 3);
        assert!(c[2].contains("more characters were left out"));
        assert_eq!(chunks("short", 30), ["short"]);
    }

    #[test]
    fn an_id_carries_the_hash_of_its_action() {
        let id = hold_id(4, "rm -rf ~/x");
        let (n, h) = parse_id(&id).unwrap();
        assert_eq!(n, 4);
        assert_eq!(h.as_deref(), Some(action_hash("rm -rf ~/x").as_str()));
        assert_ne!(action_hash("rm -rf ~/x"), action_hash("rm -rf ~/y"));
        assert!(parse_id("x-1").is_none());
    }
}
