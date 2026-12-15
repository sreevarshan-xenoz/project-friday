//! riff adapter: native control of the owner's music player.
//!
//! riff serves a small local control API (newline-delimited JSON, one reply per
//! request) on a Unix socket: `$RIFF_SOCKET`, else
//! `$XDG_RUNTIME_DIR/riff/riff.sock`, else `/tmp/riff-<uid>.sock`; on Windows
//! on the named pipe `\\.\pipe\riff` (`$RIFF_PIPE` names another). This adapter
//! is its client: one connection per request, a short connect and reply
//! timeout, a cap on the size of a reply, and riff's error codes turned into
//! plain words. It never starts riff and talks to nothing but that endpoint.
//! Only the connecting differs by platform; the request line, the capped read
//! of one reply line and the reading of riff's answer are one platform-neutral
//! layer (`exchange`) that the Linux tests run against a fake stream.
//!
//! The adapter makes no permission decisions. Whether a search or an online
//! play may run (private mode, `friday panic`, the `riff-control` switch) is
//! decided by the callers in `friday-mobile` before they call it.
//!
//! Actions (`music.<action>` for goals): `play` {query | track_id, optional
//! source}, `pause`, `resume`, `stop`, `next`, `previous`, `volume` {delta |
//! level}, `now_playing`, `queue_add` {query | track_id}. Every success carries
//! a `say` sentence for the person.

use async_trait::async_trait;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::time::Duration;

use crate::adapters::desktop::Risk;
use crate::adapters::ActionAdapter;
use crate::request::{ActionRequest, ActionResult};

/// Every action this adapter has (the risk table is tested against it).
pub const VERBS: [&str; 9] = [
    "play",
    "pause",
    "resume",
    "stop",
    "next",
    "previous",
    "volume",
    "now_playing",
    "queue_add",
];

/// The risk class of a music action. Everything undoes by doing the opposite;
/// asking what is playing only looks.
pub fn risk_of(action: &str) -> Option<Risk> {
    match action {
        "now_playing" => Some(Risk::Read),
        a if VERBS.contains(&a) => Some(Risk::Reversible),
        _ => None,
    }
}

const CONNECT_TIMEOUT: Duration = Duration::from_secs(2);
const REPLY_TIMEOUT: Duration = Duration::from_secs(5);
const SEARCH_TIMEOUT: Duration = Duration::from_secs(8);
/// A reply longer than this is refused (a real one is a few hundred bytes).
const MAX_REPLY: usize = 256 * 1024;
/// riff refuses a request line over 64 KiB; so do we, before sending.
const MAX_REQUEST: usize = 64 * 1024;
/// Most results asked of `search`.
const SEARCH_LIMIT: u64 = 5;
/// Most choices read out when the match is not clear.
const MAX_CHOICES: usize = 3;
/// riff's pipe on Windows: `$RIFF_PIPE` is a pipe name (`riff-test`) or a whole
/// pipe path (`\\.\pipe\riff-test`); unset or empty is `\\.\pipe\riff`.
pub fn pipe_path(env_value: Option<&str>) -> String {
    const PREFIX: &str = "\\\\.\\pipe\\";
    match env_value.map(str::trim).filter(|v| !v.is_empty()) {
        Some(v) if v.starts_with(PREFIX) => v.to_string(),
        Some(v) => format!("{PREFIX}{v}"),
        None => format!("{PREFIX}riff"),
    }
}

/// Where riff listens, by riff's own rules: the Unix socket, or on Windows
/// the named pipe.
pub fn default_socket() -> Option<PathBuf> {
    #[cfg(unix)]
    {
        let env = |k: &str| std::env::var(k).ok().filter(|v| !v.trim().is_empty());
        if let Some(p) = env("RIFF_SOCKET") {
            return Some(PathBuf::from(p));
        }
        if let Some(dir) = env("XDG_RUNTIME_DIR") {
            return Some(PathBuf::from(dir).join("riff").join("riff.sock"));
        }
        // SAFETY: getuid has no preconditions.
        let uid = unsafe { libc::getuid() };
        Some(PathBuf::from(format!("/tmp/riff-{uid}.sock")))
    }
    #[cfg(windows)]
    {
        Some(PathBuf::from(pipe_path(
            std::env::var("RIFF_PIPE").ok().as_deref(),
        )))
    }
    #[cfg(not(any(unix, windows)))]
    {
        None
    }
}

/// Why a call to riff did not give an answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RiffError {
    /// No socket, or nothing listening on it.
    NotRunning,
    Timeout,
    /// The reply was longer than [`MAX_REPLY`].
    TooLarge,
    /// Not one JSON line, or the connection failed in another way.
    Bad(String),
    /// riff answered `ok: false`.
    Riff {
        code: String,
        message: String,
    },
}

fn clip(s: &str, n: usize) -> String {
    let clean: String = s.chars().filter(|c| !c.is_control()).collect();
    if clean.chars().count() <= n {
        clean
    } else {
        format!(
            "{}...",
            clean.chars().take(n).collect::<String>().trim_end()
        )
    }
}

impl RiffError {
    /// What to tell the person.
    pub fn plain(&self) -> String {
        match self {
            RiffError::NotRunning => {
                "riff isn't running. Start the riff app, then ask again.".to_string()
            }
            RiffError::Timeout => "riff didn't answer in time.".to_string(),
            RiffError::TooLarge => "riff sent an answer too big to read.".to_string(),
            RiffError::Bad(_) => "riff sent an answer FRIDAY couldn't read.".to_string(),
            RiffError::Riff { code, message } => match code.as_str() {
                "no_track" => "Nothing is playing.".to_string(),
                "queue_empty" => "There is nothing queued after this one.".to_string(),
                "not_found" => "riff couldn't find that.".to_string(),
                "invalid_request" => "riff didn't understand that request.".to_string(),
                "unknown_command" => "This version of riff can't do that.".to_string(),
                "unknown_source" => {
                    format!("riff has no source named that ({}).", clip(message, 80))
                }
                "source_disabled" => {
                    format!("riff has no source ready for that: {}", clip(message, 120))
                }
                "invalid_target" => {
                    "riff won't play that: it only plays files in the folders you added in riff."
                        .to_string()
                }
                "unseekable" => "That can't be skipped through.".to_string(),
                _ => format!("riff said: {}", clip(message, 120)),
            },
        }
    }
}

/// Windows' "all pipe instances are busy" (ERROR_PIPE_BUSY).
const ERROR_PIPE_BUSY: i32 = 231;

/// What a failed connect means: nothing there is "riff isn't running", a busy
/// pipe is a riff that is too slow to take the call.
fn connect_error(e: &std::io::Error) -> RiffError {
    if e.raw_os_error() == Some(ERROR_PIPE_BUSY) {
        return RiffError::Timeout;
    }
    match e.kind() {
        std::io::ErrorKind::NotFound | std::io::ErrorKind::ConnectionRefused => {
            RiffError::NotRunning
        }
        _ => RiffError::Bad(e.to_string()),
    }
}

/// One request as the line riff reads: the JSON, a newline, and no more than
/// riff accepts.
fn request_line(req: &Value) -> Result<Vec<u8>, RiffError> {
    let mut line = serde_json::to_vec(req).map_err(|e| RiffError::Bad(e.to_string()))?;
    line.push(b'\n');
    if line.len() > MAX_REQUEST {
        return Err(RiffError::Bad("request too long".into()));
    }
    Ok(line)
}

/// riff's answer: the value when `ok` is true, else its error code and message.
fn parse_reply(reply: Value) -> Result<Value, RiffError> {
    if reply.get("ok").and_then(Value::as_bool) == Some(true) {
        return Ok(reply);
    }
    let err = reply.get("error");
    let text = |k: &str| {
        err.and_then(|e| e.get(k))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string()
    };
    Err(RiffError::Riff {
        code: text("code"),
        message: text("message"),
    })
}

/// Writes the request line to any stream and reads the one reply line back,
/// capped at [`MAX_REPLY`]. The same on every platform: the Unix socket and the
/// Windows pipe differ only in how they are connected.
async fn exchange<S>(stream: &mut S, line: &[u8]) -> Result<Value, RiffError>
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
{
    use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
    stream
        .write_all(line)
        .await
        .map_err(|e| RiffError::Bad(e.to_string()))?;
    stream
        .flush()
        .await
        .map_err(|e| RiffError::Bad(e.to_string()))?;
    let mut reader = BufReader::new(stream.take(MAX_REPLY as u64 + 1));
    let mut buf = Vec::new();
    reader
        .read_until(b'\n', &mut buf)
        .await
        .map_err(|e| RiffError::Bad(e.to_string()))?;
    if buf.len() > MAX_REPLY {
        return Err(RiffError::TooLarge);
    }
    if buf.is_empty() {
        return Err(RiffError::Bad("riff closed the connection".into()));
    }
    serde_json::from_slice::<Value>(&buf).map_err(|e| RiffError::Bad(e.to_string()))
}

/// A connection-per-request client of riff's control endpoint: the Unix
/// socket, or on Windows the named pipe.
#[derive(Debug, Clone)]
pub struct RiffClient {
    path: Option<PathBuf>,
}

impl Default for RiffClient {
    fn default() -> Self {
        Self::new()
    }
}

impl RiffClient {
    pub fn new() -> Self {
        Self {
            path: default_socket(),
        }
    }

    /// A client of this socket or pipe (tests, and a riff started on another path).
    pub fn at(path: impl Into<PathBuf>) -> Self {
        Self {
            path: Some(path.into()),
        }
    }

    /// Whether riff's socket (or pipe) is there. Not proof it answers, but it is
    /// the signal "riff is running" for the instant path and `friday doctor`.
    pub fn socket_exists(&self) -> bool {
        self.path.as_ref().is_some_and(|p| p.exists())
    }

    #[cfg(unix)]
    async fn connect(path: &std::path::Path) -> std::io::Result<tokio::net::UnixStream> {
        tokio::net::UnixStream::connect(path).await
    }

    #[cfg(windows)]
    async fn connect(
        path: &std::path::Path,
    ) -> std::io::Result<tokio::net::windows::named_pipe::NamedPipeClient> {
        tokio::net::windows::named_pipe::ClientOptions::new().open(path)
    }

    /// Sends one request and reads its one reply.
    #[cfg(any(unix, windows))]
    pub async fn call(&self, req: &Value, reply_timeout: Duration) -> Result<Value, RiffError> {
        let path = self.path.as_ref().ok_or(RiffError::NotRunning)?;
        let line = request_line(req)?;
        let mut stream = tokio::time::timeout(CONNECT_TIMEOUT, Self::connect(path))
            .await
            .map_err(|_| RiffError::Timeout)?
            .map_err(|e| connect_error(&e))?;
        // The connection closes when `stream` is dropped, however this ends.
        let reply = tokio::time::timeout(reply_timeout, exchange(&mut stream, &line))
            .await
            .map_err(|_| RiffError::Timeout)??;
        parse_reply(reply)
    }

    /// Neither a Unix socket nor a named pipe here: riff can't be reached.
    #[cfg(not(any(unix, windows)))]
    pub async fn call(&self, _req: &Value, _reply_timeout: Duration) -> Result<Value, RiffError> {
        Err(RiffError::NotRunning)
    }

    /// Whether riff answers (a stale socket file does not count).
    pub async fn running(&self) -> bool {
        matches!(
            self.call(&json!({"cmd": "now-playing"}), CONNECT_TIMEOUT)
                .await,
            Ok(_) | Err(RiffError::Riff { .. })
        )
    }
}

/// One search result, as much of it as a choice needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Track {
    pub id: String,
    pub title: String,
    pub artist: String,
}

impl Track {
    fn from_value(v: &Value) -> Option<Track> {
        let text = |k: &str| clip(v.get(k).and_then(Value::as_str).unwrap_or(""), 120);
        let id = v.get("id")?.as_str()?.to_string();
        if id.is_empty() || id.len() > 600 {
            return None;
        }
        Some(Track {
            id,
            title: text("title"),
            artist: text("artist"),
        })
    }

    /// `"Title" by Artist`.
    pub fn label(&self) -> String {
        match (self.title.is_empty(), self.artist.is_empty()) {
            (false, false) => format!("\"{}\" by {}", self.title, self.artist),
            (false, true) => format!("\"{}\"", self.title),
            (true, false) => self.artist.clone(),
            (true, true) => "that track".to_string(),
        }
    }
}

/// What to do with a search's results.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decision {
    Play(Track),
    /// The top few, not played: the match is not clear.
    Choose(Vec<Track>),
    Nothing,
}

const VAGUE: [&str; 4] = ["something", "some", "anything", "any"];
const FILLER: [&str; 18] = [
    "a",
    "an",
    "the",
    "by",
    "of",
    "from",
    "and",
    "me",
    "to",
    "for",
    "song",
    "songs",
    "track",
    "tracks",
    "music",
    "tune",
    "tunes",
    "something",
];

fn words(s: &str) -> Vec<String> {
    s.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect()
}

/// The words riff is searched with: the asked words without a leading
/// "something" or "some" (the person doesn't care which, so those words are
/// not part of the title) and whether the ask was that open.
pub fn search_text(query: &str) -> (String, bool) {
    let all = words(query);
    let skip = all
        .iter()
        .take_while(|w| VAGUE.contains(&w.as_str()))
        .count();
    let rest = all[skip..].join(" ");
    (rest, skip > 0)
}

/// Plays the top result when it is the only one, when the ask was open
/// ("something calm"), or when every word asked for is in its title or artist;
/// otherwise offers the top three and plays nothing.
pub fn decide(query: &str, results: &[Track]) -> Decision {
    let Some(top) = results.first() else {
        return Decision::Nothing;
    };
    let (rest, open) = search_text(query);
    let asked: Vec<String> = words(&rest)
        .into_iter()
        .filter(|w| !FILLER.contains(&w.as_str()))
        .collect();
    let hay = words(&format!("{} {}", top.title, top.artist)).join(" ");
    if results.len() == 1 || open || asked.is_empty() || asked.iter().all(|w| hay.contains(w)) {
        Decision::Play(top.clone())
    } else {
        Decision::Choose(results.iter().take(MAX_CHOICES).cloned().collect())
    }
}

fn mmss(ms: u64) -> String {
    let s = ms / 1000;
    format!("{}:{:02}", s / 60, s % 60)
}

/// The one spoken line for a `now-playing` (or `play`/`previous`) reply.
fn now_line(r: &Value) -> String {
    let text = |k: &str| clip(r.get(k).and_then(Value::as_str).unwrap_or(""), 120);
    let (title, artist, source) = (text("title"), text("artist"), text("source"));
    if title.is_empty() {
        return "Nothing is playing.".to_string();
    }
    let state = r.get("state").and_then(Value::as_str).unwrap_or("playing");
    let what = if artist.is_empty() {
        format!("\"{title}\"")
    } else {
        format!("\"{title}\" by {artist}")
    };
    let head = match state {
        "playing" => format!("Playing {what}"),
        "paused" => format!("Paused on {what}"),
        "stopped" => format!("Stopped at the start of {what}"),
        other => format!("{} {what}", clip(other, 20)),
    };
    let src = if source.is_empty() {
        String::new()
    } else {
        format!(" from {source}")
    };
    let pos = r.get("position_ms").and_then(Value::as_u64);
    let dur = r
        .get("duration_ms")
        .and_then(Value::as_u64)
        .filter(|d| *d > 0);
    let at = match (pos, dur) {
        (Some(p), Some(d)) if state != "stopped" => format!(", {} of {}", mmss(p), mmss(d)),
        (Some(p), None) if state != "stopped" && p > 0 => format!(", at {}", mmss(p)),
        _ => String::new(),
    };
    format!("{head}{src}{at}.")
}

fn ok_say(say: impl Into<String>) -> ActionResult {
    ActionResult::success(json!({ "say": say.into() }))
}

pub struct RiffAdapter {
    client: RiffClient,
}

impl Default for RiffAdapter {
    fn default() -> Self {
        Self::new()
    }
}

impl RiffAdapter {
    pub fn new() -> Self {
        Self::with_client(RiffClient::new())
    }

    pub fn with_client(client: RiffClient) -> Self {
        Self { client }
    }

    async fn cmd(&self, req: Value) -> Result<Value, RiffError> {
        let t = if req.get("cmd").and_then(Value::as_str) == Some("search") {
            SEARCH_TIMEOUT
        } else {
            REPLY_TIMEOUT
        };
        self.client.call(&req, t).await
    }

    /// A first-use notice a source asks riff to pass on, as one sentence.
    fn notice(reply: &Value) -> String {
        let one = |v: &Value| v.as_str().map(|s| clip(s, 200));
        let found = reply
            .get("notice")
            .and_then(one)
            .or_else(|| reply.get("notices")?.as_array()?.first().and_then(one));
        found
            .map(|n| format!(" riff says: {n}"))
            .unwrap_or_default()
    }

    /// The searches to try, in order: everything asked, and, for "<title> by
    /// <artist>", the title alone and then the artist alone (riff matches the
    /// words it is given against one field at a time).
    fn search_texts(query: &str) -> Vec<String> {
        let (rest, _) = search_text(query);
        if rest.is_empty() {
            return vec!["music".to_string()];
        }
        let mut texts = vec![rest.clone()];
        if let Some((title, artist)) = rest.split_once(" by ") {
            texts.extend(
                [title.trim(), artist.trim()]
                    .into_iter()
                    .filter(|t| !t.is_empty())
                    .map(str::to_string),
            );
        }
        texts
    }

    async fn search(
        &self,
        query: &str,
        source: Option<&str>,
    ) -> Result<(Vec<Track>, String), RiffError> {
        let mut found = (Vec::new(), String::new());
        for text in Self::search_texts(query) {
            let mut req = json!({"cmd": "search", "query": text, "limit": SEARCH_LIMIT});
            if let Some(s) = source {
                req["source"] = json!(s);
            }
            let reply = self.cmd(req).await?;
            let tracks: Vec<Track> = reply
                .get("results")
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(Track::from_value).collect())
                .unwrap_or_default();
            found = (tracks, Self::notice(&reply));
            if !found.0.is_empty() {
                break;
            }
        }
        Ok(found)
    }

    /// Finds what the person asked for and either does `then` with the pick
    /// (`play` or queue it) or answers with the choices.
    async fn find_and(&self, req: &ActionRequest, queue: bool) -> Result<ActionResult, RiffError> {
        let source = req.parameters.get("source").and_then(Value::as_str);
        let track_id = req.parameters.get("track_id").and_then(Value::as_str);
        let query = req.parameters.get("query").and_then(Value::as_str);
        let (pick, notice) = match (track_id, query) {
            (Some(id), _) => (
                Track {
                    id: id.to_string(),
                    title: String::new(),
                    artist: String::new(),
                },
                String::new(),
            ),
            (None, Some(q)) if !q.trim().is_empty() => {
                let (found, notice) = self.search(q, source).await?;
                match decide(q, &found) {
                    Decision::Play(t) => (t, notice),
                    Decision::Nothing => {
                        return Ok(ok_say(format!(
                            "riff found nothing for \"{}\".{notice}",
                            clip(q, 80)
                        )))
                    }
                    Decision::Choose(list) => {
                        let lines: Vec<String> = list
                            .iter()
                            .enumerate()
                            .map(|(i, t)| format!("{}. {}", i + 1, t.label()))
                            .collect();
                        let choices: Vec<Value> = list
                            .iter()
                            .map(|t| json!({"id": t.id, "title": t.title, "artist": t.artist}))
                            .collect();
                        return Ok(ActionResult::success(json!({
                            "say": format!(
                                "I found a few matches for \"{}\" and didn't pick one:\n{}\nSay \"play 1\" (or 2, 3) to choose.{notice}",
                                clip(q, 80),
                                lines.join("\n")
                            ),
                            "choices": choices,
                        })));
                    }
                }
            }
            _ => return Ok(ActionResult::error("say what to play")),
        };
        if queue {
            self.cmd(json!({"cmd": "queue", "action": "add", "track_id": pick.id}))
                .await?;
            return Ok(ok_say(format!(
                "Added {} to the queue.{notice}",
                pick.label()
            )));
        }
        let reply = self
            .cmd(json!({"cmd": "play", "track_id": pick.id}))
            .await?;
        let notice = if notice.is_empty() {
            Self::notice(&reply)
        } else {
            notice
        };
        let line = now_line(&reply);
        let line = if line.starts_with("Nothing") {
            format!("Playing {}.", pick.label())
        } else {
            line
        };
        Ok(ok_say(format!("{line}{notice}")))
    }

    async fn volume(&self, params: &Value) -> Result<ActionResult, RiffError> {
        let level = params.get("level").and_then(Value::as_f64);
        let delta = params.get("delta").and_then(Value::as_f64);
        let target = match (level, delta) {
            (Some(l), _) => l,
            (None, Some(d)) => {
                let now = self.cmd(json!({"cmd": "volume"})).await?;
                now.get("volume").and_then(Value::as_f64).unwrap_or(0.5) + d
            }
            (None, None) => {
                let now = self.cmd(json!({"cmd": "volume"})).await?;
                let v = now.get("volume").and_then(Value::as_f64).unwrap_or(0.0);
                return Ok(ok_say(format!(
                    "riff's volume is {}%.",
                    (v * 100.0).round()
                )));
            }
        };
        let target = if target.is_finite() {
            // Whole percents: 0.5 - 0.1 is sent as 0.4, not 0.39999999999999997.
            (target.clamp(0.0, 1.0) * 100.0).round() / 100.0
        } else {
            return Ok(ActionResult::error("that isn't a volume"));
        };
        let reply = self.cmd(json!({"cmd": "volume", "volume": target})).await?;
        let v = reply
            .get("volume")
            .and_then(Value::as_f64)
            .unwrap_or(target)
            .clamp(0.0, 1.0);
        Ok(ok_say(format!(
            "riff's volume is now {}%.",
            (v * 100.0).round()
        )))
    }

    async fn run(&self, req: &ActionRequest) -> Result<ActionResult, RiffError> {
        let p = &req.parameters;
        match req.action.as_str() {
            "play" => {
                let targeted = p.get("query").is_some() || p.get("track_id").is_some();
                if !targeted {
                    // No target: resume.
                    let r = self.cmd(json!({"cmd": "play"})).await?;
                    return Ok(ok_say(now_line(&r)));
                }
                self.find_and(req, false).await
            }
            "queue_add" => self.find_and(req, true).await,
            "resume" => {
                let r = self.cmd(json!({"cmd": "play"})).await?;
                Ok(ok_say(now_line(&r)))
            }
            "pause" => {
                self.cmd(json!({"cmd": "pause"})).await?;
                Ok(ok_say("Paused."))
            }
            "stop" => {
                self.cmd(json!({"cmd": "stop"})).await?;
                Ok(ok_say("Stopped."))
            }
            "next" => {
                let r = self.cmd(json!({"cmd": "next"})).await?;
                let l = now_line(&r);
                Ok(ok_say(if l.starts_with("Nothing") {
                    "Skipped to the next track.".to_string()
                } else {
                    l
                }))
            }
            "previous" => {
                let r = self.cmd(json!({"cmd": "previous"})).await?;
                Ok(ok_say(now_line(&r)))
            }
            "now_playing" => {
                let r = self.cmd(json!({"cmd": "now-playing"})).await?;
                Ok(ok_say(now_line(&r)))
            }
            "volume" => self.volume(p).await,
            other => Ok(ActionResult::error(format!(
                "the music adapter has no \"{other}\""
            ))),
        }
    }
}

#[async_trait]
impl ActionAdapter for RiffAdapter {
    fn tool(&self) -> &str {
        "music"
    }

    fn actions(&self) -> Vec<&str> {
        VERBS.to_vec()
    }

    async fn execute(&self, req: ActionRequest) -> ActionResult {
        match self.run(&req).await {
            Ok(r) => r,
            Err(e) => ActionResult::error(e.plain()),
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

    static N: AtomicUsize = AtomicUsize::new(0);

    /// What the fake riff does with one request.
    enum Reply {
        Json(Value),
        Raw(Vec<u8>),
        Hang,
        Close,
    }

    /// A fake riff on a temp socket that answers each connection with the next
    /// scripted reply and records every request line.
    struct Fake {
        dir: PathBuf,
        seen: Arc<Mutex<Vec<Value>>>,
    }

    impl Fake {
        fn start(script: Vec<Reply>) -> Fake {
            let dir = std::env::temp_dir().join(format!(
                "friday-riff-test-{}-{}",
                std::process::id(),
                N.fetch_add(1, Ordering::SeqCst)
            ));
            std::fs::create_dir_all(&dir).unwrap();
            let listener = tokio::net::UnixListener::bind(dir.join("riff.sock")).unwrap();
            let seen = Arc::new(Mutex::new(Vec::new()));
            let seen2 = seen.clone();
            tokio::spawn(async move {
                let mut script = script.into_iter();
                while let Ok((stream, _)) = listener.accept().await {
                    let (r, mut w) = stream.into_split();
                    let mut line = String::new();
                    if BufReader::new(r).read_line(&mut line).await.unwrap_or(0) == 0 {
                        continue;
                    }
                    seen2
                        .lock()
                        .unwrap()
                        .push(serde_json::from_str(&line).unwrap_or(Value::Null));
                    match script.next() {
                        Some(Reply::Json(v)) => {
                            let _ = w.write_all(format!("{v}\n").as_bytes()).await;
                        }
                        Some(Reply::Raw(b)) => {
                            let _ = w.write_all(&b).await;
                        }
                        Some(Reply::Hang) => {
                            tokio::time::sleep(Duration::from_secs(30)).await;
                        }
                        Some(Reply::Close) | None => {}
                    }
                }
            });
            Fake { dir, seen }
        }

        fn adapter(&self) -> RiffAdapter {
            RiffAdapter::with_client(RiffClient::at(self.dir.join("riff.sock")))
        }

        fn requests(&self) -> Vec<Value> {
            self.seen.lock().unwrap().clone()
        }

        fn cmds(&self) -> Vec<String> {
            self.requests()
                .iter()
                .map(|r| r["cmd"].as_str().unwrap_or("?").to_string())
                .collect()
        }
    }

    impl Drop for Fake {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    async fn act(a: &RiffAdapter, action: &str, p: Value) -> ActionResult {
        a.execute(ActionRequest::new("music", action, p)).await
    }

    fn say(r: &ActionResult) -> String {
        assert!(r.success, "{:?}", r.error);
        r.output["say"].as_str().unwrap().to_string()
    }

    fn hit(id: &str, title: &str, artist: &str) -> Value {
        json!({"id": id, "title": title, "artist": artist, "source": "local"})
    }

    fn ok(v: Value) -> Reply {
        let mut v = v;
        v["ok"] = json!(true);
        Reply::Json(v)
    }

    fn err(code: &str, message: &str) -> Reply {
        Reply::Json(json!({"ok": false, "error": {"code": code, "message": message}}))
    }

    #[tokio::test]
    async fn a_search_then_the_clear_top_match_is_played() {
        let f = Fake::start(vec![
            ok(
                json!({"results": [hit("local:1", "Blue in Green", "Miles Davis"), hit("local:2", "So What", "Miles Davis")]}),
            ),
            ok(
                json!({"state": "playing", "title": "Blue in Green", "artist": "Miles Davis", "source": "local", "position_ms": 0, "duration_ms": 337000}),
            ),
        ]);
        let r = act(
            &f.adapter(),
            "play",
            json!({"query": "blue in green by miles davis"}),
        )
        .await;
        assert_eq!(
            say(&r),
            "Playing \"Blue in Green\" by Miles Davis from local, 0:00 of 5:37."
        );
        assert_eq!(f.cmds(), ["search", "play"]);
        assert_eq!(f.requests()[0]["limit"], 5);
        assert_eq!(f.requests()[1]["track_id"], "local:1");
    }

    #[tokio::test]
    async fn an_unclear_match_lists_three_and_plays_nothing() {
        let f = Fake::start(vec![ok(json!({"results": [
            hit("a:1", "Rain", "Somebody"),
            hit("a:2", "Rainy Day", "Another"),
            hit("a:3", "Rain Song", "Third"),
            hit("a:4", "Rain Four", "Fourth"),
        ]}))]);
        let r = act(&f.adapter(), "play", json!({"query": "jazz"})).await;
        let text = say(&r);
        assert!(text.contains("1. \"Rain\" by Somebody"), "{text}");
        assert!(text.contains("3. \"Rain Song\" by Third"), "{text}");
        assert!(!text.contains("Rain Four"), "{text}");
        assert!(text.contains("Say \"play 1\""), "{text}");
        assert_eq!(r.output["choices"].as_array().unwrap().len(), 3);
        // Only the search ran: nothing was played.
        assert_eq!(f.cmds(), ["search"]);
    }

    #[tokio::test]
    async fn an_open_ask_plays_the_top_result_and_searches_without_the_open_word() {
        let f = Fake::start(vec![
            ok(
                json!({"results": [hit("a:1", "Weightless", "Marconi Union"), hit("a:2", "Other", "X")]}),
            ),
            ok(json!({"state": "playing", "title": "Weightless", "artist": "Marconi Union"})),
        ]);
        let r = act(&f.adapter(), "play", json!({"query": "something calm"})).await;
        assert!(say(&r).starts_with("Playing \"Weightless\" by Marconi Union"));
        assert_eq!(f.requests()[0]["query"], "calm");
        assert_eq!(f.cmds(), ["search", "play"]);
    }

    #[tokio::test]
    async fn a_track_id_plays_without_a_search_and_no_target_resumes() {
        let f = Fake::start(vec![
            ok(json!({"state": "playing", "title": "T", "artist": "A"})),
            ok(
                json!({"state": "playing", "title": "T", "artist": "A", "position_ms": 65000, "duration_ms": 180000}),
            ),
        ]);
        let a = f.adapter();
        assert!(
            say(&act(&a, "play", json!({"track_id": "local:file:///m/t.wav"})).await)
                .starts_with("Playing \"T\" by A")
        );
        assert_eq!(
            say(&act(&a, "resume", json!({})).await),
            "Playing \"T\" by A, 1:05 of 3:00."
        );
        assert_eq!(f.cmds(), ["play", "play"]);
        assert_eq!(f.requests()[1].get("track_id"), None);
    }

    #[tokio::test]
    async fn a_title_by_an_artist_falls_back_to_the_title_then_the_artist() {
        let f = Fake::start(vec![
            ok(json!({"results": []})),
            ok(json!({"results": [hit("local:1", "Calm Water", "Test Artist")]})),
            ok(json!({"state": "playing", "title": "Calm Water", "artist": "Test Artist"})),
        ]);
        let r = act(
            &f.adapter(),
            "play",
            json!({"query": "calm water by test artist"}),
        )
        .await;
        assert!(say(&r).starts_with("Playing \"Calm Water\" by Test Artist"));
        assert_eq!(f.cmds(), ["search", "search", "play"]);
        assert_eq!(f.requests()[0]["query"], "calm water by test artist");
        assert_eq!(f.requests()[1]["query"], "calm water");
    }

    #[tokio::test]
    async fn nothing_for_any_wording_is_three_searches_at_most() {
        let f = Fake::start(vec![
            ok(json!({"results": []})),
            ok(json!({"results": []})),
            ok(json!({"results": []})),
        ]);
        let r = act(&f.adapter(), "play", json!({"query": "zed by alpha"})).await;
        assert_eq!(say(&r), "riff found nothing for \"zed by alpha\".");
        assert_eq!(f.cmds(), ["search", "search", "search"]);
        let reqs = f.requests();
        let q: Vec<&str> = reqs.iter().map(|r| r["query"].as_str().unwrap()).collect();
        assert_eq!(q, ["zed by alpha", "zed", "alpha"]);
    }

    #[tokio::test]
    async fn nothing_found_says_so() {
        let f = Fake::start(vec![ok(json!({"results": []}))]);
        let r = act(&f.adapter(), "play", json!({"query": "zzzz"})).await;
        assert_eq!(say(&r), "riff found nothing for \"zzzz\".");
    }

    #[tokio::test]
    async fn a_source_notice_is_passed_on() {
        let f = Fake::start(vec![
            ok(
                json!({"results": [hit("sc:1", "Song", "Band")], "notices": ["SoundCloud needs yt-dlp"]}),
            ),
            ok(json!({"state": "playing", "title": "Song", "artist": "Band"})),
        ]);
        let r = act(&f.adapter(), "play", json!({"query": "song"})).await;
        assert!(
            say(&r).ends_with("riff says: SoundCloud needs yt-dlp"),
            "{}",
            say(&r)
        );
    }

    #[tokio::test]
    async fn transport_actions_send_riffs_own_commands() {
        let f = Fake::start(vec![
            ok(json!({})),
            ok(json!({"state": "playing", "title": "Two", "artist": "B"})),
            ok(json!({"state": "playing", "title": "One", "artist": "A"})),
            ok(json!({})),
            ok(
                json!({"state": "paused", "title": "One", "artist": "A", "source": "local", "position_ms": 5000, "duration_ms": 61000}),
            ),
        ]);
        let a = f.adapter();
        assert_eq!(say(&act(&a, "pause", json!({})).await), "Paused.");
        assert_eq!(
            say(&act(&a, "next", json!({})).await),
            "Playing \"Two\" by B."
        );
        assert_eq!(
            say(&act(&a, "previous", json!({})).await),
            "Playing \"One\" by A."
        );
        assert_eq!(say(&act(&a, "stop", json!({})).await), "Stopped.");
        assert_eq!(
            say(&act(&a, "now_playing", json!({})).await),
            "Paused on \"One\" by A from local, 0:05 of 1:01."
        );
        assert_eq!(
            f.cmds(),
            ["pause", "next", "previous", "stop", "now-playing"]
        );
    }

    #[tokio::test]
    async fn queue_add_searches_then_queues_the_pick() {
        let f = Fake::start(vec![
            ok(json!({"results": [hit("a:9", "Song", "Band")]})),
            ok(json!({"queue": []})),
        ]);
        let r = act(&f.adapter(), "queue_add", json!({"query": "song by band"})).await;
        assert_eq!(say(&r), "Added \"Song\" by Band to the queue.");
        assert_eq!(f.cmds(), ["search", "queue"]);
        assert_eq!(f.requests()[1]["action"], "add");
        assert_eq!(f.requests()[1]["track_id"], "a:9");
    }

    #[tokio::test]
    async fn volume_steps_from_the_current_level_and_is_clamped() {
        let f = Fake::start(vec![
            ok(json!({"volume": 0.5})),
            ok(json!({"volume": 0.4})),
            ok(json!({"volume": 0.95})),
            ok(json!({"volume": 1.0})),
            ok(json!({"volume": 0.3})),
            ok(json!({"volume": 0.0})),
        ]);
        let a = f.adapter();
        assert_eq!(
            say(&act(&a, "volume", json!({"delta": -0.1})).await),
            "riff's volume is now 40%."
        );
        assert_eq!(f.requests()[1]["volume"], 0.4);
        assert_eq!(
            say(&act(&a, "volume", json!({"delta": 0.1})).await),
            "riff's volume is now 100%."
        );
        assert_eq!(f.requests()[3]["volume"], 1.0, "0.95 + 0.1 is clamped to 1");
        assert_eq!(
            say(&act(&a, "volume", json!({"level": 0.3})).await),
            "riff's volume is now 30%."
        );
        assert_eq!(
            say(&act(&a, "volume", json!({"level": -4.0})).await),
            "riff's volume is now 0%."
        );
        assert_eq!(f.requests()[5]["volume"], 0.0);
    }

    #[tokio::test]
    async fn riffs_errors_become_plain_words() {
        let cases = [
            ("no_track", "x", "Nothing is playing."),
            (
                "queue_empty",
                "no upcoming tracks",
                "There is nothing queued after this one.",
            ),
            ("not_found", "x", "riff couldn't find that."),
            (
                "unknown_command",
                "x",
                "This version of riff can't do that.",
            ),
            (
                "source_disabled",
                "no Jamendo client id",
                "riff has no source ready for that: no Jamendo client id",
            ),
            (
                "unknown_source",
                "nope",
                "riff has no source named that (nope).",
            ),
            ("surprise", "odd\u{7}thing", "riff said: oddthing"),
        ];
        for (code, msg, want) in cases {
            let f = Fake::start(vec![err(code, msg)]);
            let r = act(&f.adapter(), "pause", json!({})).await;
            assert!(!r.success);
            assert_eq!(r.error.as_deref(), Some(want), "{code}");
        }
    }

    #[tokio::test]
    async fn no_socket_means_riff_is_not_running() {
        let a = RiffAdapter::with_client(RiffClient::at("/nonexistent/riff.sock"));
        let r = act(&a, "pause", json!({})).await;
        assert_eq!(
            r.error.as_deref(),
            Some("riff isn't running. Start the riff app, then ask again.")
        );
        assert!(!RiffClient::at("/nonexistent/riff.sock").socket_exists());
    }

    #[tokio::test]
    async fn a_stale_socket_file_is_not_running_either() {
        let dir = std::env::temp_dir().join(format!("friday-riff-stale-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("riff.sock");
        // Bound and dropped: the file stays, nothing listens.
        drop(std::os::unix::net::UnixListener::bind(&path).unwrap());
        let a = RiffAdapter::with_client(RiffClient::at(&path));
        assert!(RiffClient::at(&path).socket_exists());
        let r = act(&a, "pause", json!({})).await;
        assert!(r.error.unwrap().starts_with("riff isn't running"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn a_silent_riff_times_out() {
        let f = Fake::start(vec![Reply::Hang]);
        let c = RiffClient::at(f.dir.join("riff.sock"));
        let started = std::time::Instant::now();
        let r = c
            .call(&json!({"cmd": "pause"}), Duration::from_millis(200))
            .await;
        assert_eq!(r, Err(RiffError::Timeout));
        assert!(started.elapsed() < Duration::from_secs(3));
        assert_eq!(RiffError::Timeout.plain(), "riff didn't answer in time.");
    }

    #[tokio::test]
    async fn an_oversize_or_garbled_reply_is_refused() {
        let mut big = vec![b'x'; MAX_REPLY + 10];
        big.push(b'\n');
        let f = Fake::start(vec![
            Reply::Raw(big),
            Reply::Raw(b"not json\n".to_vec()),
            Reply::Close,
        ]);
        let a = f.adapter();
        assert_eq!(
            act(&a, "pause", json!({})).await.error.as_deref(),
            Some("riff sent an answer too big to read.")
        );
        assert_eq!(
            act(&a, "pause", json!({})).await.error.as_deref(),
            Some("riff sent an answer FRIDAY couldn't read.")
        );
        assert_eq!(
            act(&a, "pause", json!({})).await.error.as_deref(),
            Some("riff sent an answer FRIDAY couldn't read.")
        );
    }

    #[tokio::test]
    async fn a_request_over_64_kib_is_never_sent() {
        let f = Fake::start(vec![]);
        let long = "a".repeat(70_000);
        let r = act(&f.adapter(), "play", json!({"track_id": long})).await;
        assert!(!r.success);
        assert!(f.requests().is_empty());
    }

    #[test]
    fn the_socket_path_follows_rifs_rules() {
        // Pure parts only: the environment is the process's, so this checks
        // the shape rather than setting variables other tests could see.
        let p = default_socket().unwrap();
        let s = p.to_string_lossy();
        assert!(
            s.ends_with("riff.sock") || s.contains("riff-") || std::env::var("RIFF_SOCKET").is_ok()
        );
    }

    #[test]
    fn decide_covers_the_clear_the_unclear_and_the_open() {
        let t = |id: &str, title: &str, artist: &str| Track {
            id: id.into(),
            title: title.into(),
            artist: artist.into(),
        };
        let two = [t("1", "Hello", "Adele"), t("2", "Hello Goodbye", "Beatles")];
        assert!(matches!(decide("hello by adele", &two), Decision::Play(x) if x.id == "1"));
        assert!(
            matches!(decide("something by someone else", &two), Decision::Play(_)),
            "open ask"
        );
        assert!(
            matches!(decide("goodbye yellow brick road", &two), Decision::Choose(c) if c.len() == 2)
        );
        assert!(matches!(decide("anything", &[]), Decision::Nothing));
        assert!(
            matches!(decide("whatever you like", &two[..1]), Decision::Play(_)),
            "one result"
        );
        assert_eq!(search_text("some jazz"), ("jazz".to_string(), true));
        assert_eq!(search_text("jazz"), ("jazz".to_string(), false));
    }

    #[test]
    fn every_verb_has_a_risk_and_an_unknown_one_has_none() {
        for v in VERBS {
            assert!(risk_of(v).is_some(), "{v}");
        }
        assert!(matches!(risk_of("now_playing"), Some(Risk::Read)));
        assert!(matches!(risk_of("volume"), Some(Risk::Reversible)));
        assert!(risk_of("rm").is_none());
    }
}

/// The platform-neutral layer, run on every platform against a fake stream:
/// what the Unix socket and the Windows pipe both go through.
#[cfg(test)]
mod tests_neutral {
    use super::*;
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

    /// A fake riff on the other end of an in-memory stream: reads one request
    /// line, hands it back through the join handle, and writes `reply` bytes.
    fn fake(reply: Vec<u8>) -> (tokio::io::DuplexStream, tokio::task::JoinHandle<String>) {
        let (client, server) = tokio::io::duplex(1 << 20);
        let task = tokio::spawn(async move {
            let (r, mut w) = tokio::io::split(server);
            let mut line = String::new();
            BufReader::new(r).read_line(&mut line).await.unwrap();
            let _ = w.write_all(&reply).await;
            line
        });
        (client, task)
    }

    #[test]
    fn the_pipe_path_follows_rifs_rules() {
        assert_eq!(pipe_path(None), r"\\.\pipe\riff");
        assert_eq!(pipe_path(Some("")), r"\\.\pipe\riff");
        assert_eq!(pipe_path(Some("  ")), r"\\.\pipe\riff");
        assert_eq!(pipe_path(Some("riff-test")), r"\\.\pipe\riff-test");
        assert_eq!(pipe_path(Some(r"\\.\pipe\other")), r"\\.\pipe\other");
    }

    #[test]
    fn a_request_is_one_json_line_within_riffs_limit() {
        let line = request_line(&json!({"cmd": "pause"})).unwrap();
        assert_eq!(line, b"{\"cmd\":\"pause\"}\n");
        let long = json!({"cmd": "play", "track_id": "a".repeat(70_000)});
        assert!(matches!(request_line(&long), Err(RiffError::Bad(_))));
    }

    #[test]
    fn riffs_answer_is_a_value_or_its_error() {
        let ok = json!({"ok": true, "state": "playing"});
        assert_eq!(parse_reply(ok.clone()), Ok(ok));
        let bad = json!({"ok": false, "error": {"code": "no_track", "message": "nothing loaded"}});
        assert_eq!(
            parse_reply(bad),
            Err(RiffError::Riff {
                code: "no_track".into(),
                message: "nothing loaded".into()
            })
        );
        // No ok field and no error object is still a refusal, with empty words.
        assert_eq!(
            parse_reply(json!({})),
            Err(RiffError::Riff {
                code: String::new(),
                message: String::new()
            })
        );
    }

    #[test]
    fn a_failed_connect_is_mapped_to_a_plain_reason() {
        use std::io::{Error, ErrorKind};
        assert_eq!(
            connect_error(&Error::from(ErrorKind::NotFound)),
            RiffError::NotRunning
        );
        assert_eq!(
            connect_error(&Error::from(ErrorKind::ConnectionRefused)),
            RiffError::NotRunning
        );
        assert_eq!(
            connect_error(&Error::from_raw_os_error(ERROR_PIPE_BUSY)),
            RiffError::Timeout
        );
        assert!(matches!(
            connect_error(&Error::from(ErrorKind::PermissionDenied)),
            RiffError::Bad(_)
        ));
    }

    #[tokio::test]
    async fn a_request_goes_out_and_one_reply_line_comes_back() {
        let (mut client, task) = fake(b"{\"ok\":true,\"state\":\"paused\"}\n".to_vec());
        let line = request_line(&json!({"cmd": "now-playing"})).unwrap();
        let reply = exchange(&mut client, &line).await.unwrap();
        assert_eq!(reply["state"], "paused");
        assert_eq!(task.await.unwrap(), "{\"cmd\":\"now-playing\"}\n");
    }

    #[tokio::test]
    async fn only_the_first_reply_line_is_read() {
        let (mut client, _task) = fake(b"{\"ok\":true,\"n\":1}\n{\"ok\":true,\"n\":2}\n".to_vec());
        let reply = exchange(&mut client, b"{\"cmd\":\"x\"}\n").await.unwrap();
        assert_eq!(reply["n"], 1);
    }

    #[tokio::test]
    async fn an_oversize_garbled_or_missing_reply_is_refused() {
        let mut big = vec![b'x'; MAX_REPLY + 10];
        big.push(b'\n');
        let (mut c, _t) = fake(big);
        assert_eq!(exchange(&mut c, b"{}\n").await, Err(RiffError::TooLarge));
        let (mut c, _t) = fake(b"not json\n".to_vec());
        assert!(matches!(
            exchange(&mut c, b"{}\n").await,
            Err(RiffError::Bad(_))
        ));
        let (mut c, _t) = fake(Vec::new());
        assert_eq!(
            exchange(&mut c, b"{}\n").await,
            Err(RiffError::Bad("riff closed the connection".into()))
        );
    }
}

/// The Windows named-pipe client, against a pipe server made in the test (run
/// by CI on Windows; the Linux build never compiles it).
#[cfg(all(test, windows))]
mod tests_windows {
    use super::*;
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    use tokio::net::windows::named_pipe::ServerOptions;

    fn pipe_name(tag: &str) -> String {
        format!(r"\\.\pipe\friday-riff-test-{}-{tag}", std::process::id())
    }

    #[tokio::test]
    async fn the_client_talks_to_a_named_pipe() {
        let name = pipe_name("talk");
        let server = ServerOptions::new()
            .first_pipe_instance(true)
            .create(&name)
            .unwrap();
        let task = tokio::spawn(async move {
            server.connect().await.unwrap();
            let (r, mut w) = tokio::io::split(server);
            let mut line = String::new();
            BufReader::new(r).read_line(&mut line).await.unwrap();
            w.write_all(b"{\"ok\":true,\"state\":\"playing\",\"title\":\"T\",\"artist\":\"A\"}\n")
                .await
                .unwrap();
            line
        });
        let adapter = RiffAdapter::with_client(RiffClient::at(&name));
        let r = adapter
            .execute(ActionRequest::new("music", "now_playing", json!({})))
            .await;
        assert!(r.success, "{:?}", r.error);
        assert_eq!(r.output["say"], "Playing \"T\" by A.");
        assert_eq!(task.await.unwrap(), "{\"cmd\":\"now-playing\"}\n");
    }

    #[tokio::test]
    async fn no_pipe_means_riff_is_not_running() {
        let a = RiffAdapter::with_client(RiffClient::at(pipe_name("absent")));
        let r = a
            .execute(ActionRequest::new("music", "pause", json!({})))
            .await;
        assert_eq!(
            r.error.as_deref(),
            Some("riff isn't running. Start the riff app, then ask again.")
        );
    }
}
