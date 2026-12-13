//! A read-only IMAP client (step 2 of `docs/roadmap/integrations.md`).
//!
//! It connects over TLS only (implicit TLS, port 993 by default; a server that
//! does not speak TLS, or whose certificate is not valid for the host name, is
//! refused and there is no way to switch the check off), signs in with an app
//! password, and can only send the commands in [`Cmd`]: CAPABILITY, LOGIN or
//! AUTHENTICATE PLAIN, LIST, EXAMINE (never SELECT), UID SEARCH, UID FETCH with
//! BODY.PEEK (never a fetch that sets `\Seen`), LOGOUT. There is no way to
//! build STORE, EXPUNGE, COPY, APPEND, DELETE, CREATE or RENAME, and no SMTP.
//!
//! Sizes are capped: headers 64 KB, the text body 256 KB, a line 8 MB.
//! Attachments are only listed from the server's BODYSTRUCTURE (name, type,
//! size); their bytes are never requested.
//!
//! Every call that reads needs a [`ReadPermit`], which only `mail_caps::decide`
//! can give. The password is never put in an error, a log line or `Debug`
//! output: every error string passes through [`Client::scrub`].

use std::time::Duration;

use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader};

use crate::mail_caps::{decide, Cap, Ctx};
use crate::mail_message::{self, Attachment, BodyPart, MailMessage, Source};

pub const DEFAULT_PORT: u16 = 993;
pub const HEADER_CAP: usize = 64 * 1024;
pub const BODY_CAP: usize = 256 * 1024;
pub(crate) const LINE_CAP: usize = 8 * 1024 * 1024;
/// A literal bigger than the biggest thing we ask for (plus slack) is refused.
pub(crate) const LITERAL_CAP: usize = BODY_CAP + 64 * 1024;
pub(crate) const COMMAND_TIMEOUT: Duration = Duration::from_secs(30);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
const FETCH_BATCH: usize = 50;

// ---- the permission ----

/// Proof that `mail_caps::decide(mail.read)` said yes for this account and
/// folder. There is no other way to make one.
#[derive(Clone, Debug)]
pub struct ReadPermit {
    account: String,
    folder: Option<String>,
}

impl ReadPermit {
    pub fn ask(ctx: &Ctx) -> Result<ReadPermit, String> {
        match decide(Cap::MailRead, ctx) {
            crate::mail_caps::Decision::Allow => Ok(ReadPermit {
                account: ctx.account.to_string(),
                folder: ctx.folder.map(str::to_string),
            }),
            crate::mail_caps::Decision::Deny(why) => {
                Err(format!("mail.read is not allowed: {why}"))
            }
        }
    }
}

// ---- the commands ----

/// What to look for.
#[derive(Clone, Copy, Debug)]
pub enum Search {
    All,
    /// Received on or after this day.
    Since(chrono::NaiveDate),
    /// A UID range; `None` for the end means to the last.
    Uids(u32, Option<u32>),
}

#[derive(Clone, Debug)]
enum Fetch {
    Headers,
    Structure,
    /// A numbered part of the message, text only.
    Part(String),
}

/// The only commands this client can send.
#[derive(Debug)]
enum Cmd<'a> {
    Capability,
    Login(&'a str, &'a str),
    AuthPlain,
    List,
    Examine(&'a str),
    UidSearch(Search),
    UidFetch(Vec<u32>, Fetch),
    Logout,
}

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// A string as an IMAP quoted string; anything that is not plain printable
/// ASCII is refused (non-ASCII folder names need modified UTF-7, not built yet).
pub(crate) fn quote(s: &str) -> Result<String, String> {
    if s.bytes().any(|b| !(0x20..0x7f).contains(&b)) {
        return Err("only plain ASCII names are supported here".into());
    }
    Ok(format!(
        "\"{}\"",
        s.replace('\\', "\\\\").replace('"', "\\\"")
    ))
}

impl Cmd<'_> {
    fn render(&self) -> Result<String, String> {
        use chrono::Datelike;
        Ok(match self {
            Cmd::Capability => "CAPABILITY".into(),
            Cmd::Login(u, p) => format!("LOGIN {} {}", quote(u)?, quote(p)?),
            Cmd::AuthPlain => "AUTHENTICATE PLAIN".into(),
            Cmd::List => "LIST \"\" \"*\"".into(),
            Cmd::Examine(f) => format!("EXAMINE {}", quote(f)?),
            Cmd::UidSearch(Search::All) => "UID SEARCH ALL".into(),
            Cmd::UidSearch(Search::Since(d)) => format!(
                "UID SEARCH SINCE {:02}-{}-{}",
                d.day(),
                MONTHS[d.month0() as usize],
                d.year()
            ),
            Cmd::UidSearch(Search::Uids(a, b)) => format!(
                "UID SEARCH UID {a}:{}",
                b.map(|b| b.to_string()).unwrap_or_else(|| "*".into())
            ),
            Cmd::UidFetch(uids, what) => {
                let set = uids
                    .iter()
                    .map(u32::to_string)
                    .collect::<Vec<_>>()
                    .join(",");
                let items = match what {
                    Fetch::Headers => {
                        format!("(UID FLAGS RFC822.SIZE BODY.PEEK[HEADER]<0.{HEADER_CAP}>)")
                    }
                    Fetch::Structure => "(UID BODYSTRUCTURE)".to_string(),
                    Fetch::Part(p) => {
                        if p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit() || b == b'.') {
                            return Err("not a part number".into());
                        }
                        format!("(UID BODY.PEEK[{p}]<0.{BODY_CAP}>)")
                    }
                };
                format!("UID FETCH {set} {items}")
            }
            Cmd::Logout => "LOGOUT".into(),
        })
    }
}

// ---- the response parser ----

#[derive(Clone, Debug, PartialEq)]
pub enum Tok {
    Nil,
    Atom(String),
    Str(Vec<u8>),
    List(Vec<Tok>),
}

impl Tok {
    pub(crate) fn text(&self) -> Option<String> {
        match self {
            Tok::Atom(a) => Some(a.clone()),
            Tok::Str(s) => Some(String::from_utf8_lossy(s).into_owned()),
            _ => None,
        }
    }
}

struct Parser<'a> {
    b: &'a [u8],
    i: usize,
}

impl Parser<'_> {
    fn ws(&mut self) {
        while self.b.get(self.i).is_some_and(|c| c.is_ascii_whitespace()) {
            self.i += 1;
        }
    }

    /// The next token, or `None` at the end or at a `)`.
    fn next(&mut self, depth: usize) -> Result<Option<Tok>, String> {
        if depth > 32 {
            return Err("the server's answer is nested too deeply".into());
        }
        self.ws();
        let Some(&c) = self.b.get(self.i) else {
            return Ok(None);
        };
        match c {
            b')' => Ok(None),
            b'(' => {
                self.i += 1;
                let mut items = Vec::new();
                loop {
                    self.ws();
                    match self.b.get(self.i) {
                        None => return Err("the server's answer ended inside a list".into()),
                        Some(b')') => {
                            self.i += 1;
                            return Ok(Some(Tok::List(items)));
                        }
                        _ => match self.next(depth + 1)? {
                            Some(t) => items.push(t),
                            None => return Err("the server's answer is malformed".into()),
                        },
                    }
                }
            }
            b'"' => {
                self.i += 1;
                let mut out = Vec::new();
                loop {
                    match self.b.get(self.i) {
                        None => return Err("the server's answer ended inside a string".into()),
                        Some(b'\\') => {
                            out.push(*self.b.get(self.i + 1).unwrap_or(&b'\\'));
                            self.i += 2;
                        }
                        Some(b'"') => {
                            self.i += 1;
                            return Ok(Some(Tok::Str(out)));
                        }
                        Some(&c) => {
                            out.push(c);
                            self.i += 1;
                        }
                    }
                }
            }
            b'{' => {
                let end = self.b[self.i..]
                    .iter()
                    .position(|&c| c == b'}')
                    .ok_or("the server's answer has a bad literal")?;
                let n: usize = String::from_utf8_lossy(&self.b[self.i + 1..self.i + end])
                    .trim_end_matches('+')
                    .parse()
                    .map_err(|_| "the server's answer has a bad literal")?;
                let mut start = self.i + end + 1;
                if self.b.get(start) == Some(&b'\r') {
                    start += 1;
                }
                if self.b.get(start) == Some(&b'\n') {
                    start += 1;
                }
                let data = self
                    .b
                    .get(start..start + n)
                    .ok_or("the server's answer is shorter than its literal")?;
                self.i = start + n;
                Ok(Some(Tok::Str(data.to_vec())))
            }
            _ => {
                let start = self.i;
                while self
                    .b
                    .get(self.i)
                    .is_some_and(|c| !c.is_ascii_whitespace() && !matches!(c, b'(' | b')'))
                {
                    self.i += 1;
                }
                let a = String::from_utf8_lossy(&self.b[start..self.i]).into_owned();
                Ok(Some(if a.eq_ignore_ascii_case("NIL") {
                    Tok::Nil
                } else {
                    Tok::Atom(a)
                }))
            }
        }
    }
}

/// All the tokens of an untagged response after its `* `.
pub(crate) fn tokens(resp: &[u8]) -> Result<Vec<Tok>, String> {
    let body = resp.strip_prefix(b"* ").unwrap_or(resp);
    let mut p = Parser { b: body, i: 0 };
    let mut out = Vec::new();
    while let Some(t) = p.next(0)? {
        out.push(t);
    }
    Ok(out)
}

pub(crate) fn literal_len(line: &[u8]) -> Option<usize> {
    let line = line.strip_suffix(b"\r\n").or(line.strip_suffix(b"\n"))?;
    let line = line.strip_suffix(b"}")?;
    let open = line.iter().rposition(|&c| c == b'{')?;
    String::from_utf8_lossy(&line[open + 1..])
        .trim_end_matches('+')
        .parse()
        .ok()
}

// ---- the body structure ----

/// One leaf part from BODYSTRUCTURE.
#[derive(Clone, Debug, PartialEq)]
pub struct PartInfo {
    /// The IMAP part number (`1`, `1.2`).
    pub path: String,
    /// Lower case `type/subtype`.
    pub mime: String,
    pub charset: String,
    pub encoding: String,
    pub size: u64,
    pub disposition: Option<String>,
    pub filename: Option<String>,
}

impl PartInfo {
    fn is_attachment(&self) -> bool {
        self.disposition.as_deref() == Some("attachment")
            || self.filename.is_some()
            || !self.mime.starts_with("text/")
            // An invitation is listed (never opened), not read as the text.
            || self.mime == "text/calendar"
    }
}

fn params(t: Option<&Tok>) -> Vec<(String, String)> {
    let Some(Tok::List(items)) = t else {
        return vec![];
    };
    items
        .chunks(2)
        .filter_map(|c| Some((c.first()?.text()?.to_lowercase(), c.get(1)?.text()?)))
        .collect()
}

/// `filename*=utf-8''%E2%82%AC` (RFC 2231) or an RFC 2047 word, as text.
fn param_value(params: &[(String, String)], name: &str) -> Option<String> {
    if let Some((_, v)) = params.iter().find(|(k, _)| k == &format!("{name}*")) {
        let mut it = v.splitn(3, '\'');
        let (charset, _lang, enc) = (it.next()?, it.next()?, it.next()?);
        let bytes = mail_message::qp(&enc.replace('%', "="), true);
        let e = encoding_rs::Encoding::for_label(charset.as_bytes()).unwrap_or(encoding_rs::UTF_8);
        return Some(e.decode(&bytes).0.into_owned());
    }
    params
        .iter()
        .find(|(k, _)| k == name)
        .map(|(_, v)| mail_message::decode_words(v))
}

fn leaf(items: &[Tok], path: &str) -> Option<PartInfo> {
    let ty = items.first()?.text()?.to_lowercase();
    let sub = items.get(1)?.text()?.to_lowercase();
    let mime = format!("{ty}/{sub}");
    let ct = params(items.get(2));
    let ext = if ty == "text" {
        8
    } else if mime == "message/rfc822" {
        10
    } else {
        7
    };
    let (disposition, dparams) = match items.get(ext + 1) {
        Some(Tok::List(d)) => (
            d.first().and_then(Tok::text).map(|s| s.to_lowercase()),
            params(d.get(1)),
        ),
        _ => (None, vec![]),
    };
    Some(PartInfo {
        path: path.to_string(),
        charset: param_value(&ct, "charset").unwrap_or_default(),
        encoding: items.get(5).and_then(Tok::text).unwrap_or_default(),
        size: items
            .get(6)
            .and_then(Tok::text)
            .and_then(|s| s.parse().ok())
            .unwrap_or(0),
        filename: param_value(&dparams, "filename").or_else(|| param_value(&ct, "name")),
        disposition,
        mime,
    })
}

fn walk(t: &Tok, path: &str, out: &mut Vec<PartInfo>, depth: usize) {
    let Tok::List(items) = t else { return };
    if depth > 16 {
        return;
    }
    if matches!(items.first(), Some(Tok::List(_))) {
        let mut n = 0;
        for child in items.iter().take_while(|c| matches!(c, Tok::List(_))) {
            n += 1;
            let p = if path.is_empty() {
                n.to_string()
            } else {
                format!("{path}.{n}")
            };
            walk(child, &p, out, depth + 1);
        }
    } else if let Some(p) = leaf(items, if path.is_empty() { "1" } else { path }) {
        out.push(p);
    }
}

/// The leaf parts of a BODYSTRUCTURE.
pub fn parts_of(structure: &Tok) -> Vec<PartInfo> {
    let mut out = Vec::new();
    walk(structure, "", &mut out, 0);
    out
}

/// The part to read as the body (plain text first, else HTML) and the
/// attachments to list.
fn split_parts(parts: Vec<PartInfo>) -> (Option<PartInfo>, Vec<Attachment>) {
    let body = ["text/plain", "text/html"].iter().find_map(|m| {
        parts
            .iter()
            .find(|p| !p.is_attachment() && p.mime == *m)
            .cloned()
    });
    let attachments = parts
        .iter()
        .filter(|p| p.is_attachment())
        .map(|p| Attachment {
            name: p
                .filename
                .as_deref()
                .map(mail_message::clean)
                .filter(|n| !n.is_empty())
                .unwrap_or_else(|| "(unnamed)".into()),
            content_type: p.mime.clone(),
            size: p.size,
        })
        .collect();
    (body, attachments)
}

// ---- the client ----

/// What EXAMINE told us about the open folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mailbox {
    pub folder: String,
    pub uid_validity: u32,
    pub uid_next: u32,
    pub exists: u32,
}

/// What to connect to and as whom.
pub struct Login<'a> {
    pub host: &'a str,
    pub port: u16,
    /// The name grants and ids use for this account.
    pub account: &'a str,
    pub username: &'a str,
    pub password: &'a str,
    /// An extra trusted certificate (PEM), for tests with a self-signed server.
    /// Never set by the CLI; a bad certificate is otherwise always refused.
    pub extra_root: Option<&'a [u8]>,
}

impl std::fmt::Debug for Login<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "Login {{ {}:{} as {}, password hidden }}",
            self.host, self.port, self.username
        )
    }
}

pub struct Client<S> {
    io: BufReader<S>,
    tag: u32,
    account: String,
    /// What must never appear in an error: the password in each form it is sent.
    secrets: Vec<String>,
    mailbox: Option<Mailbox>,
    caps: Vec<String>,
}

impl<S> std::fmt::Debug for Client<S> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Client {{ account {}, password hidden }}", self.account)
    }
}

pub type TlsClient = Client<Tally<tokio_native_tls::TlsStream<tokio::net::TcpStream>>>;

/// The connection with a tally of its bytes. When the session ends (the
/// client or the draft writer is dropped) it is one line in `friday sent`: the
/// server's host, the bytes each way, the time and the switch. Never a word
/// of what was said (the tally sees only counts).
pub struct Tally<S> {
    inner: S,
    host: String,
    sent: usize,
    got: usize,
    ok: bool,
}

impl<S> Tally<S> {
    fn new(inner: S, host: &str) -> Self {
        Tally {
            inner,
            host: host.to_string(),
            sent: 0,
            got: 0,
            ok: false,
        }
    }
}

/// One session, or one try at one, in the egress log.
fn log_session(host: &str, sent: usize, got: usize, ok: bool, error: Option<&str>) {
    crate::sent_log::log(&friday_intelligence::FlowLine {
        flow: "mail",
        provider: "imap",
        kind: "session",
        host,
        switch: "mail-integration",
        sent,
        received: Some(got),
        ok,
        error,
    });
}

impl<S> Drop for Tally<S> {
    fn drop(&mut self) {
        log_session(&self.host, self.sent, self.got, self.ok, Some("other"));
    }
}

impl<S: AsyncRead + Unpin> AsyncRead for Tally<S> {
    fn poll_read(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &mut tokio::io::ReadBuf<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        let me = self.get_mut();
        let before = buf.filled().len();
        let r = std::pin::Pin::new(&mut me.inner).poll_read(cx, buf);
        if matches!(r, std::task::Poll::Ready(Ok(()))) {
            me.got += buf.filled().len() - before;
        }
        r
    }
}

impl<S: AsyncWrite + Unpin> AsyncWrite for Tally<S> {
    fn poll_write(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        data: &[u8],
    ) -> std::task::Poll<std::io::Result<usize>> {
        let me = self.get_mut();
        let r = std::pin::Pin::new(&mut me.inner).poll_write(cx, data);
        if let std::task::Poll::Ready(Ok(n)) = r {
            me.sent += n;
        }
        r
    }
    fn poll_flush(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        std::pin::Pin::new(&mut self.get_mut().inner).poll_flush(cx)
    }
    fn poll_shutdown(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        std::pin::Pin::new(&mut self.get_mut().inner).poll_shutdown(cx)
    }
}

/// Connects over TLS, checks the certificate against the platform's roots and
/// the host name, signs in. A server without TLS, an invalid or mismatched
/// certificate, and a wrong password are all errors; the password is masked.
pub async fn connect(l: &Login<'_>) -> Result<TlsClient, String> {
    let secrets = secret_forms(l.username, l.password);
    let scrub = |e: String| scrub_with(&secrets, e);
    if l.host.is_empty() || l.host.contains(|c: char| c.is_whitespace() || c == '/') {
        return Err("that is not a server name".into());
    }
    let mut b = native_tls::TlsConnector::builder();
    b.min_protocol_version(Some(native_tls::Protocol::Tlsv12));
    if let Some(pem) = l.extra_root {
        b.add_root_certificate(
            native_tls::Certificate::from_pem(pem).map_err(|_| "that certificate is not valid")?,
        );
    }
    let tls = tokio_native_tls::TlsConnector::from(b.build().map_err(|e| scrub(e.to_string()))?);
    // A try that never got a connection is a line too (the host was asked).
    let tried = |error: &str| log_session(l.host, 0, 0, false, Some(error));
    let tcp = tokio::time::timeout(
        CONNECT_TIMEOUT,
        tokio::net::TcpStream::connect((l.host, l.port)),
    )
    .await
    .map_err(|_| {
        tried("timeout");
        format!("{}:{} did not answer in time", l.host, l.port)
    })?
    .map_err(|e| {
        tried("other");
        scrub(format!("could not connect to {}:{}: {e}", l.host, l.port))
    })?;
    let stream = tokio::time::timeout(CONNECT_TIMEOUT, tls.connect(l.host, tcp))
        .await
        .map_err(|_| {
            tried("timeout");
            "the TLS handshake took too long".to_string()
        })?
        .map_err(|e| {
            tried("other");
            scrub(format!(
                "{}:{} did not give a valid TLS connection, so FRIDAY will not talk to it (a mail server must offer TLS with a certificate valid for its name): {e}",
                l.host, l.port
            ))
        })?;
    // From here the tally writes the line when the session is dropped.
    let mut c = Client::start(Tally::new(stream, l.host), l).await?;
    c.io.get_mut().ok = true;
    Ok(c)
}

fn secret_forms(username: &str, password: &str) -> Vec<String> {
    use base64::Engine;
    if password.is_empty() {
        return vec![];
    }
    let blob = format!("\0{username}\0{password}");
    vec![
        password.to_string(),
        base64::engine::general_purpose::STANDARD.encode(blob.as_bytes()),
        base64::engine::general_purpose::STANDARD_NO_PAD.encode(blob.as_bytes()),
        password.replace('\\', "\\\\").replace('"', "\\\""),
    ]
}

pub(crate) fn scrub_with(secrets: &[String], s: String) -> String {
    let mut s = s;
    for x in secrets {
        if !x.is_empty() {
            s = s.replace(x.as_str(), "***");
        }
    }
    mail_message::clean(&s)
}

impl<S: AsyncRead + AsyncWrite + Unpin> Client<S> {
    async fn start(io: S, l: &Login<'_>) -> Result<Self, String> {
        let mut c = Client {
            io: BufReader::new(io),
            tag: 0,
            account: l.account.to_string(),
            secrets: secret_forms(l.username, l.password),
            mailbox: None,
            caps: vec![],
        };
        let greeting = c.read_response().await.map_err(|e| c.scrub(e))?;
        let g = String::from_utf8_lossy(&greeting).to_uppercase();
        if !g.starts_with("* OK") {
            return Err("the server did not greet like an IMAP server (or is not ready)".into());
        }
        let out = c.exec(&Cmd::Capability).await?;
        c.caps = capabilities(&out.untagged);
        let has = |x: &str| c.caps.iter().any(|c| c == x);
        let plain_ok = l
            .username
            .bytes()
            .chain(l.password.bytes())
            .all(|b| (0x20..0x7f).contains(&b));
        if has("LOGINDISABLED") || !plain_ok {
            if !has("AUTH=PLAIN") {
                return Err("the server offers no password sign-in FRIDAY can use".into());
            }
            c.authenticate(l.username, l.password).await?;
        } else {
            c.exec(&Cmd::Login(l.username, l.password))
                .await
                .map_err(|e| format!("{e} (check the username and the app password)"))?;
        }
        Ok(c)
    }

    fn scrub(&self, s: String) -> String {
        scrub_with(&self.secrets, s)
    }

    async fn read_line(&mut self) -> Result<Vec<u8>, String> {
        let mut buf = Vec::new();
        let n = (&mut self.io)
            .take(LINE_CAP as u64)
            .read_until(b'\n', &mut buf)
            .await
            .map_err(|e| format!("connection error: {e}"))?;
        if n == 0 || buf.last() != Some(&b'\n') {
            return Err("the server closed the connection or sent an over-long line".into());
        }
        Ok(buf)
    }

    /// One whole response: a line, plus each literal it announces and the line after it.
    async fn read_response(&mut self) -> Result<Vec<u8>, String> {
        let mut out = Vec::new();
        loop {
            let line = self.read_line().await?;
            let lit = literal_len(&line);
            out.extend_from_slice(&line);
            let Some(n) = lit else { return Ok(out) };
            if n > LITERAL_CAP {
                return Err(format!(
                    "the server sent {n} bytes where at most {LITERAL_CAP} were asked for; stopping"
                ));
            }
            let start = out.len();
            out.resize(start + n, 0);
            self.io
                .read_exact(&mut out[start..])
                .await
                .map_err(|e| format!("connection error: {e}"))?;
        }
    }

    async fn write(&mut self, text: &str) -> Result<(), String> {
        let w = self.io.get_mut();
        w.write_all(text.as_bytes())
            .await
            .and(w.write_all(b"\r\n").await)
            .and(w.flush().await)
            .map_err(|e| format!("connection error: {e}"))
    }

    async fn authenticate(&mut self, user: &str, pass: &str) -> Result<(), String> {
        use base64::Engine;
        self.tag += 1;
        let tag = format!("F{:04}", self.tag);
        let line = format!("{tag} {}", Cmd::AuthPlain.render()?);
        self.write(&line).await?;
        let r = self.read_response().await.map_err(|e| self.scrub(e))?;
        if !r.starts_with(b"+") {
            return Err(self.scrub(format!(
                "the server would not start PLAIN sign-in: {}",
                String::from_utf8_lossy(&r)
            )));
        }
        let blob = format!("\0{user}\0{pass}");
        self.write(&base64::engine::general_purpose::STANDARD.encode(blob))
            .await?;
        self.finish(&tag)
            .await
            .map(|_| ())
            .map_err(|e| format!("{e} (check the username and the app password)"))
    }

    /// Reads until the tagged answer for `tag`.
    async fn finish(&mut self, tag: &str) -> Result<Exec, String> {
        let mut untagged = Vec::new();
        loop {
            let r = self.read_response().await.map_err(|e| self.scrub(e))?;
            let prefix = format!("{tag} ");
            if let Some(rest) = r.strip_prefix(prefix.as_bytes()) {
                let text = String::from_utf8_lossy(rest).trim().to_string();
                let status = text.split(' ').next().unwrap_or("").to_uppercase();
                return if status == "OK" {
                    Ok(Exec { untagged, text })
                } else {
                    Err(self.scrub(format!("the server said {text}")))
                };
            }
            if r.starts_with(b"* BYE") {
                return Err("the server ended the session".into());
            }
            untagged.push(r);
        }
    }

    async fn exec(&mut self, cmd: &Cmd<'_>) -> Result<Exec, String> {
        let text = cmd.render().map_err(|e| self.scrub(e))?;
        // The closed list again, as a last check on what goes on the wire.
        let verb = text.split(' ').next().unwrap_or("");
        const VERBS: [&str; 8] = [
            "CAPABILITY",
            "LOGIN",
            "AUTHENTICATE",
            "LIST",
            "EXAMINE",
            "UID",
            "LOGOUT",
            "NOOP",
        ];
        if !VERBS.contains(&verb)
            || (verb == "UID"
                && !(text.starts_with("UID SEARCH ") || text.starts_with("UID FETCH ")))
        {
            return Err("refused to send a command that is not read-only".into());
        }
        self.tag += 1;
        let tag = format!("F{:04}", self.tag);
        let result = tokio::time::timeout(COMMAND_TIMEOUT, async {
            self.write(&format!("{tag} {text}")).await?;
            self.finish(&tag).await
        })
        .await;
        match result {
            Ok(r) => r.map_err(|e| self.scrub(e)),
            Err(_) => Err("the server did not answer in time".into()),
        }
    }

    fn check(&self, p: &ReadPermit) -> Result<(), String> {
        if !p.account.eq_ignore_ascii_case(&self.account) {
            return Err("that permission is for a different account".into());
        }
        Ok(())
    }

    fn check_open(&self, p: &ReadPermit) -> Result<&Mailbox, String> {
        self.check(p)?;
        let m = self.mailbox.as_ref().ok_or("no folder is open")?;
        if p.folder.as_deref() != Some(m.folder.as_str()) {
            return Err("that permission is for a different folder".into());
        }
        Ok(m)
    }

    /// The folders on the server.
    pub async fn list_folders(&mut self, p: &ReadPermit) -> Result<Vec<String>, String> {
        self.check(p)?;
        let out = self.exec(&Cmd::List).await?;
        let mut names = Vec::new();
        for r in &out.untagged {
            let t = tokens(r)?;
            if let [Tok::Atom(l), Tok::List(flags), _, name] = t.as_slice() {
                let noselect = flags
                    .iter()
                    .filter_map(Tok::text)
                    .any(|f| f.eq_ignore_ascii_case("\\Noselect"));
                if l.eq_ignore_ascii_case("LIST") && !noselect {
                    names.extend(name.text());
                }
            }
        }
        Ok(names)
    }

    /// Opens a folder read-only (EXAMINE).
    pub async fn examine(&mut self, folder: &str, p: &ReadPermit) -> Result<Mailbox, String> {
        self.check(p)?;
        if p.folder.as_deref() != Some(folder) {
            return Err("that permission is for a different folder".into());
        }
        self.mailbox = None;
        let out = self.exec(&Cmd::Examine(folder)).await?;
        let (mut validity, mut next, mut exists) = (None, 0, 0);
        for r in &out.untagged {
            let line = String::from_utf8_lossy(r).to_string();
            let num = |key: &str| {
                line.find(key).and_then(|i| {
                    line[i + key.len()..]
                        .split(|c: char| !c.is_ascii_digit())
                        .next()?
                        .parse::<u32>()
                        .ok()
                })
            };
            validity = validity.or(num("[UIDVALIDITY "));
            if let Some(n) = num("[UIDNEXT ") {
                next = n;
            }
            if line.trim_end().to_uppercase().ends_with(" EXISTS") {
                exists = line
                    .trim_start_matches("* ")
                    .split(' ')
                    .next()
                    .and_then(|n| n.parse().ok())
                    .unwrap_or(0);
            }
        }
        let m = Mailbox {
            folder: folder.to_string(),
            uid_validity: validity.ok_or("the server did not say the folder's UIDVALIDITY")?,
            uid_next: next,
            exists,
        };
        self.mailbox = Some(m.clone());
        Ok(m)
    }

    /// UIDs matching, oldest first.
    pub async fn search(&mut self, what: Search, p: &ReadPermit) -> Result<Vec<u32>, String> {
        self.check_open(p)?;
        let out = self.exec(&Cmd::UidSearch(what)).await?;
        let mut uids = Vec::new();
        for r in &out.untagged {
            let line = String::from_utf8_lossy(r);
            if let Some(rest) = line.strip_prefix("* SEARCH") {
                uids.extend(
                    rest.split_whitespace()
                        .filter_map(|n| n.parse::<u32>().ok()),
                );
            }
        }
        uids.sort_unstable();
        Ok(uids)
    }

    async fn fetch(&mut self, uids: &[u32], what: Fetch) -> Result<Vec<Fetched>, String> {
        let out = self.exec(&Cmd::UidFetch(uids.to_vec(), what)).await?;
        let mut all = Vec::new();
        for r in &out.untagged {
            if let Some(f) = fetched(r)? {
                all.push(f);
            }
        }
        Ok(all)
    }

    /// The newest `n` UIDs in the open folder.
    pub async fn newest(&mut self, n: usize, p: &ReadPermit) -> Result<Vec<u32>, String> {
        let all = self.search(Search::All, p).await?;
        Ok(all[all.len().saturating_sub(n)..].to_vec())
    }

    /// Headers only (no body, no attachment list) for these UIDs, newest first.
    pub async fn headers(
        &mut self,
        uids: &[u32],
        p: &ReadPermit,
    ) -> Result<Vec<MailMessage>, String> {
        let m = self.check_open(p)?.clone();
        let mut out = Vec::new();
        for chunk in uids.chunks(FETCH_BATCH) {
            for f in self.fetch(chunk, Fetch::Headers).await? {
                let mut header = f.header.unwrap_or_default();
                header.truncate(HEADER_CAP);
                out.push(MailMessage::build(Source {
                    account: &self.account,
                    folder: &m.folder,
                    uid_validity: m.uid_validity,
                    uid: f.uid,
                    header: &header,
                    flags: &f.flags,
                    body: None,
                    attachments: vec![],
                }));
            }
        }
        out.sort_by_key(|x| std::cmp::Reverse(x.uid));
        Ok(out)
    }

    /// One whole mail: headers, the text body (capped), the attachments listed.
    pub async fn message(&mut self, uid: u32, p: &ReadPermit) -> Result<MailMessage, String> {
        let m = self.check_open(p)?.clone();
        let head = self
            .fetch(&[uid], Fetch::Headers)
            .await?
            .into_iter()
            .find(|f| f.uid == uid)
            .ok_or("no such mail in this folder")?;
        let structure = self
            .fetch(&[uid], Fetch::Structure)
            .await?
            .into_iter()
            .find(|f| f.uid == uid)
            .and_then(|f| f.structure);
        let (body_part, attachments) = match &structure {
            Some(s) => split_parts(parts_of(s)),
            None => (None, vec![]),
        };
        let mut body = None;
        if let Some(bp) = body_part {
            let mut bytes = self
                .fetch(&[uid], Fetch::Part(bp.path.clone()))
                .await?
                .into_iter()
                .find(|f| f.uid == uid)
                .and_then(|f| f.part)
                .unwrap_or_default();
            let truncated = bp.size as usize > BODY_CAP || bytes.len() > BODY_CAP;
            bytes.truncate(BODY_CAP);
            body = Some(BodyPart {
                content_type: bp.mime,
                charset: bp.charset,
                encoding: bp.encoding,
                bytes,
                truncated,
            });
        }
        let mut header = head.header.unwrap_or_default();
        header.truncate(HEADER_CAP);
        Ok(MailMessage::build(Source {
            account: &self.account,
            folder: &m.folder,
            uid_validity: m.uid_validity,
            uid,
            header: &header,
            flags: &head.flags,
            // A mail with no text part still counts as fetched.
            body: body.or(Some(BodyPart {
                content_type: "text/plain".into(),
                charset: String::new(),
                encoding: String::new(),
                bytes: vec![],
                truncated: false,
            })),
            attachments,
        }))
    }

    /// Says goodbye. Errors are ignored: the session is over either way.
    pub async fn logout(mut self) {
        let _ = self.exec(&Cmd::Logout).await;
    }

    /// Hands the signed-in connection to the draft writer (`mail_draft`), which
    /// has its own, separate, short list of commands. The reader gives up its
    /// connection; it is not a way for the reader to write.
    pub(crate) fn into_raw(self) -> Raw<S> {
        Raw {
            io: self.io,
            tag: self.tag,
            secrets: self.secrets,
            account: self.account,
        }
    }
}

/// A signed-in connection with nothing on it but the plumbing.
pub(crate) struct Raw<S> {
    pub io: BufReader<S>,
    pub tag: u32,
    pub secrets: Vec<String>,
    pub account: String,
}

struct Exec {
    untagged: Vec<Vec<u8>>,
    #[allow(dead_code)]
    text: String,
}

fn capabilities(untagged: &[Vec<u8>]) -> Vec<String> {
    untagged
        .iter()
        .filter_map(|r| {
            String::from_utf8_lossy(r)
                .strip_prefix("* CAPABILITY ")
                .map(str::to_string)
        })
        .flat_map(|l| {
            l.split_whitespace()
                .map(str::to_uppercase)
                .collect::<Vec<_>>()
        })
        .collect()
}

#[derive(Debug, Default)]
struct Fetched {
    uid: u32,
    flags: Vec<String>,
    header: Option<Vec<u8>>,
    structure: Option<Tok>,
    part: Option<Vec<u8>>,
}

/// One `* n FETCH (...)` response, or `None` for any other response.
fn fetched(resp: &[u8]) -> Result<Option<Fetched>, String> {
    let t = tokens(resp)?;
    let [Tok::Atom(_), Tok::Atom(f), Tok::List(items)] = t.as_slice() else {
        return Ok(None);
    };
    if !f.eq_ignore_ascii_case("FETCH") {
        return Ok(None);
    }
    let mut out = Fetched::default();
    for pair in items.chunks(2) {
        let (Some(Tok::Atom(k)), Some(v)) = (pair.first(), pair.get(1)) else {
            continue;
        };
        let key = k.to_uppercase();
        match key.as_str() {
            "UID" => out.uid = v.text().and_then(|s| s.parse().ok()).unwrap_or(0),
            "FLAGS" => {
                if let Tok::List(l) = v {
                    out.flags = l.iter().filter_map(Tok::text).collect();
                }
            }
            "BODYSTRUCTURE" => out.structure = Some(v.clone()),
            _ if key.starts_with("BODY[") => {
                let bytes = match v {
                    Tok::Str(b) => Some(b.clone()),
                    _ => None,
                };
                let section = key[5..].split(']').next().unwrap_or("");
                if section == "HEADER" {
                    out.header = bytes;
                } else if section.bytes().all(|b| b.is_ascii_digit() || b == b'.') {
                    out.part = bytes;
                }
            }
            _ => {}
        }
    }
    Ok((out.uid != 0).then_some(out))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tok(s: &str) -> Vec<Tok> {
        tokens(s.as_bytes()).unwrap()
    }

    #[test]
    fn the_parser_reads_lists_strings_and_literals() {
        let t =
            tok("1 FETCH (UID 7 FLAGS (\\Seen $x) BODY[HEADER]<0> {5}\r\nab\r\nc NIL \"q\\\"t\")");
        let Tok::List(items) = &t[2] else { panic!() };
        assert_eq!(items[1], Tok::Atom("7".into()));
        assert_eq!(
            items[3],
            Tok::List(vec![Tok::Atom("\\Seen".into()), Tok::Atom("$x".into())])
        );
        assert_eq!(items[5], Tok::Str(b"ab\r\nc".to_vec()));
        assert_eq!(items[6], Tok::Nil);
        assert_eq!(items[7], Tok::Str(b"q\"t".to_vec()));
    }

    #[test]
    fn a_hostile_answer_is_an_error_not_a_crash() {
        assert!(tokens(b"* 1 FETCH (UID 7").is_err());
        assert!(tokens(&format!("* {}", "(".repeat(100)).into_bytes()).is_err());
        assert!(tokens(b"* 1 FETCH (BODY[1] {99}\r\nshort)").is_err());
    }

    #[test]
    fn a_structure_gives_the_text_part_and_the_listed_attachments() {
        let t = tok(concat!(
            "1 FETCH (BODYSTRUCTURE ((\"TEXT\" \"PLAIN\" (\"CHARSET\" \"utf-8\") NIL NIL \"QUOTED-PRINTABLE\" 120 3 NIL NIL NIL)",
            "(\"APPLICATION\" \"PDF\" (\"NAME\" \"a.pdf\") NIL NIL \"BASE64\" 99000 NIL (\"ATTACHMENT\" (\"FILENAME\" \"=?UTF-8?B?w6kucGRm?=\")) NIL) \"MIXED\" (\"BOUNDARY\" \"x\") NIL NIL))"
        ));
        let Tok::List(items) = &t[2] else { panic!() };
        let parts = parts_of(&items[1]);
        assert_eq!(parts.len(), 2);
        assert_eq!(parts[0].path, "1");
        assert_eq!(parts[1].path, "2");
        let (body, atts) = split_parts(parts);
        assert_eq!(body.unwrap().charset, "utf-8");
        assert_eq!(atts.len(), 1);
        assert_eq!(atts[0].name, "é.pdf");
        assert_eq!(atts[0].content_type, "application/pdf");
        assert_eq!(atts[0].size, 99000);
    }

    #[test]
    fn a_single_part_message_is_part_one_and_alternatives_nest() {
        let t = tok("1 FETCH (BODYSTRUCTURE (\"TEXT\" \"HTML\" NIL NIL NIL \"7BIT\" 10 1))");
        let Tok::List(i) = &t[2] else { panic!() };
        assert_eq!(parts_of(&i[1])[0].path, "1");
        let t = tok("1 FETCH (BODYSTRUCTURE (((\"TEXT\" \"PLAIN\" NIL NIL NIL \"7BIT\" 1 1)(\"TEXT\" \"HTML\" NIL NIL NIL \"7BIT\" 2 1) \"ALTERNATIVE\")(\"IMAGE\" \"PNG\" NIL NIL NIL \"BASE64\" 5) \"MIXED\"))");
        let Tok::List(i) = &t[2] else { panic!() };
        let p = parts_of(&i[1]);
        let paths: Vec<_> = p.iter().map(|p| p.path.as_str()).collect();
        assert_eq!(paths, ["1.1", "1.2", "2"]);
        let (body, atts) = split_parts(p);
        assert_eq!(body.unwrap().path, "1.1");
        assert_eq!(atts[0].name, "(unnamed)");
    }

    #[test]
    fn only_read_commands_can_be_rendered() {
        let d = chrono::NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();
        for (c, want) in [
            (Cmd::Examine("INBOX"), "EXAMINE \"INBOX\""),
            (
                Cmd::UidSearch(Search::Since(d)),
                "UID SEARCH SINCE 01-Dec-2026",
            ),
            (Cmd::UidSearch(Search::Uids(5, None)), "UID SEARCH UID 5:*"),
            (
                Cmd::UidSearch(Search::Uids(5, Some(9))),
                "UID SEARCH UID 5:9",
            ),
        ] {
            assert_eq!(c.render().unwrap(), want);
        }
        let h = Cmd::UidFetch(vec![1, 2], Fetch::Headers).render().unwrap();
        assert!(
            h.contains("BODY.PEEK[HEADER]") && !h.contains("BODY[") && !h.contains("RFC822 "),
            "{h}"
        );
        let p = Cmd::UidFetch(vec![1], Fetch::Part("1.2".into()))
            .render()
            .unwrap();
        assert!(p.contains("BODY.PEEK[1.2]<0.262144>"), "{p}");
        assert!(Cmd::UidFetch(vec![1], Fetch::Part("1] STORE".into()))
            .render()
            .is_err());
        assert!(Cmd::Examine("a\r\nb STORE 1").render().is_err());
        assert!(Cmd::Examine("é").render().is_err());
    }

    #[test]
    fn the_password_is_masked_in_every_form() {
        let s = secret_forms("me@example.com", "p4ss \"w0rd");
        let echoed = format!("bad: p4ss \"w0rd and p4ss \\\"w0rd and {}", s[1]);
        let out = scrub_with(&s, echoed);
        assert!(!out.contains("w0rd") && !out.contains(&s[1]), "{out}");
    }

    #[test]
    fn certificate_checks_cannot_be_switched_off_in_this_file() {
        let src = include_str!("mail_imap.rs");
        for bad in [["danger", "_accept"].concat(), ["no", "-verify"].concat()] {
            // The test's own text names the words split in two; the code never does.
            assert!(!src.contains(&bad), "{bad}");
        }
    }
}
