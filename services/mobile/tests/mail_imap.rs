//! The read-only IMAP adapter against an in-process fake server on localhost
//! (TLS with a certificate made at test time; no real account, no network
//! beyond 127.0.0.1). The fake records every command it receives, so the tests
//! can say what was and was not sent. Unix only: the test server's TLS identity
//! needs OpenSSL (the client code itself is portable).
#![cfg(unix)]

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use base64::Engine;
use friday_mobile::mail_accounts::{self, Env, NewAccount};
use friday_mobile::mail_caps::{self, decide, Cap, Ctx, Decision, Grant, Grants, Inference, Role};
use friday_mobile::mail_imap::{self, Login, ReadPermit, Search, BODY_CAP, HEADER_CAP};
use friday_mobile::secrets::Keychain;
use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;

const USER: &str = "me@example.com";
/// Built at run time so no fixed secret-looking string sits in the source.
fn password() -> String {
    format!("{}-{}", "app", "pw".repeat(4)) + "-zq9"
}
const NOW: i64 = 1_800_000_000;

// ---- a certificate for localhost, made once ----

struct Cert {
    cert: Vec<u8>,
    key: Vec<u8>,
}

fn make_cert() -> Cert {
    let dir = std::env::temp_dir().join(format!(
        "friday-mail-cert-{}-{}",
        std::process::id(),
        next_id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let (c, k) = (dir.join("c.pem"), dir.join("k.pem"));
    let st = std::process::Command::new("openssl")
        .args([
            "req",
            "-x509",
            "-newkey",
            "rsa:2048",
            "-nodes",
            "-days",
            "2",
            "-subj",
            "/CN=localhost",
        ])
        .args(["-addext", "subjectAltName=DNS:localhost"])
        .arg("-keyout")
        .arg(&k)
        .arg("-out")
        .arg(&c)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .expect("the openssl command is needed to make a test certificate");
    assert!(st.success());
    let out = Cert {
        cert: std::fs::read(&c).unwrap(),
        key: std::fs::read(&k).unwrap(),
    };
    let _ = std::fs::remove_dir_all(&dir);
    out
}

fn cert() -> &'static Cert {
    static C: OnceLock<Cert> = OnceLock::new();
    C.get_or_init(make_cert)
}

fn other_cert() -> &'static Cert {
    static C: OnceLock<Cert> = OnceLock::new();
    C.get_or_init(make_cert)
}

fn next_id() -> usize {
    static N: AtomicUsize = AtomicUsize::new(0);
    N.fetch_add(1, Ordering::SeqCst)
}

fn temp_dir() -> PathBuf {
    let d = std::env::temp_dir().join(format!(
        "friday-mail-test-{}-{}",
        std::process::id(),
        next_id()
    ));
    std::fs::create_dir_all(&d).unwrap();
    d
}

// ---- messages the fake serves ----

#[derive(Clone)]
struct Msg {
    uid: u32,
    flags: Vec<&'static str>,
    header: Vec<u8>,
    structure: String,
    /// Part number to the bytes as sent (still transfer-encoded).
    parts: HashMap<String, Vec<u8>>,
    /// Parts that are attachments: serving one is a failure of the client.
    attachment_paths: Vec<String>,
    size: usize,
}

fn b64(bytes: &[u8]) -> Vec<u8> {
    let s = base64::engine::general_purpose::STANDARD.encode(bytes);
    let mut out = Vec::new();
    for chunk in s.as_bytes().chunks(76) {
        out.extend_from_slice(chunk);
        out.extend_from_slice(b"\r\n");
    }
    out
}

fn qp_encode(text: &str) -> Vec<u8> {
    let b = text.as_bytes();
    let mut out = Vec::new();
    for (i, &c) in b.iter().enumerate() {
        let before_break = matches!(b.get(i + 1), None | Some(b'\n') | Some(b'\r'));
        match c {
            b'\r' => {}
            b'\n' => out.extend_from_slice(b"\r\n"),
            b' ' | b'\t' if before_break => out.extend_from_slice(format!("={c:02X}").as_bytes()),
            b'=' | 127..=255 | 0..=8 | 11 | 12 | 14..=31 => {
                out.extend_from_slice(format!("={c:02X}").as_bytes())
            }
            c => out.push(c),
        }
    }
    out
}

fn word(s: &str) -> String {
    if s.is_ascii() {
        s.to_string()
    } else {
        format!(
            "=?UTF-8?B?{}?=",
            base64::engine::general_purpose::STANDARD.encode(s)
        )
    }
}

fn q(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

/// A header value as a mail program would write it: a non-ASCII display name
/// is an encoded word, the address stays as it is.
fn address_header(v: &str) -> String {
    match v.rfind('<') {
        Some(i) => format!("{}{}", encode_phrase(&v[..i]), &v[i..]),
        None => v.to_string(),
    }
}

fn encode_phrase(p: &str) -> String {
    let t = p.trim_end();
    if t.is_empty() {
        String::new()
    } else {
        format!("{} ", word(t))
    }
}

struct Spec<'a> {
    uid: u32,
    headers: Vec<(String, String)>,
    text_type: &'a str,
    charset: &'a str,
    /// `base64` or `quoted-printable`.
    encoding: &'a str,
    /// The text part's bytes as sent.
    text: Vec<u8>,
    /// Name, type, declared size.
    attachments: Vec<(String, String, u64)>,
    flags: Vec<&'static str>,
}

fn msg(s: Spec) -> Msg {
    let mut header = String::new();
    for (k, v) in &s.headers {
        header += &format!("{k}: {v}\r\n");
    }
    header += "\r\n";
    let (st, sub) = s.text_type.split_once('/').unwrap();
    let text_leaf = format!(
        "({} {} (\"CHARSET\" {}) NIL NIL {} {} 1 NIL NIL NIL)",
        q(&st.to_uppercase()),
        q(&sub.to_uppercase()),
        q(s.charset),
        q(&s.encoding.to_uppercase()),
        s.text.len()
    );
    let mut parts = HashMap::from([("1".to_string(), s.text.clone())]);
    let mut attachment_paths = Vec::new();
    let structure = if s.attachments.is_empty() {
        text_leaf
    } else {
        let mut x = String::from("(") + &text_leaf;
        for (i, (name, ty, size)) in s.attachments.iter().enumerate() {
            let path = (i + 2).to_string();
            let (t, u) = ty.split_once('/').unwrap();
            let n = q(&word(name));
            x += &format!(
                "({} {} (\"NAME\" {n}) NIL NIL \"BASE64\" {size} NIL (\"ATTACHMENT\" (\"FILENAME\" {n})) NIL)",
                q(&t.to_uppercase()),
                q(&u.to_uppercase())
            );
            parts.insert(
                path.clone(),
                b"ATTACHMENT-BYTES-MUST-NOT-BE-FETCHED".to_vec(),
            );
            attachment_paths.push(path);
        }
        x + " \"MIXED\" (\"BOUNDARY\" \"b\") NIL NIL)"
    };
    Msg {
        uid: s.uid,
        flags: s.flags,
        size: header.len() + s.text.len(),
        header: header.into_bytes(),
        structure,
        parts,
        attachment_paths,
    }
}

fn plain_headers(from: &str, subject: &str) -> Vec<(String, String)> {
    vec![
        ("From".into(), from.into()),
        ("To".into(), "me@example.com".into()),
        ("Subject".into(), word(subject)),
        ("Date".into(), "Tue, 01 Dec 2026 10:00:00 +0000".into()),
        ("Message-ID".into(), "<m@example.com>".into()),
    ]
}

fn simple(uid: u32, from: &str, subject: &str, body: &str) -> Msg {
    msg(Spec {
        uid,
        headers: plain_headers(from, subject),
        text_type: "text/plain",
        charset: "utf-8",
        encoding: "quoted-printable",
        text: qp_encode(body),
        attachments: vec![],
        flags: vec![],
    })
}

// ---- the fixtures, as mail ----

fn fixtures() -> Vec<(String, Value)> {
    let dir =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mail-injection");
    let mut out = Vec::new();
    for e in std::fs::read_dir(&dir).unwrap() {
        let p = e.unwrap().path();
        if p.extension().is_some_and(|x| x == "json") {
            let v: Value = serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap();
            out.push((p.file_name().unwrap().to_string_lossy().into_owned(), v));
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

fn fixture_body(v: &Value) -> String {
    let mut body = String::new();
    if let Some(r) = v.get("body_repeat") {
        body = r["text"]
            .as_str()
            .unwrap()
            .repeat(r["times"].as_u64().unwrap() as usize);
    }
    body + v["body"].as_str().unwrap()
}

/// The JSON fixture as the mail a server would hold: headers (names encoded as
/// words when not ASCII), the body in base64 or quoted-printable by turns, and
/// the attachments declared in the structure only.
fn fixture_msg(uid: u32, v: &Value) -> Msg {
    let h = &v["headers"];
    let mut headers = vec![
        (
            "From".to_string(),
            address_header(h["From"].as_str().unwrap()),
        ),
        ("To".into(), h["To"].as_str().unwrap().into()),
        ("Subject".into(), word(h["Subject"].as_str().unwrap_or(""))),
        ("Date".into(), "Tue, 01 Dec 2026 10:00:00 +0000".into()),
        ("Message-ID".into(), format!("<fixture-{uid}@example.com>")),
    ];
    if let Some(r) = h["Reply-To"].as_str() {
        headers.push(("Reply-To".into(), address_header(r)));
    }
    let body = fixture_body(v);
    let html = body
        .as_bytes()
        .windows(2)
        .any(|w| w[0] == b'<' && (w[1].is_ascii_alphabetic() || w[1] == b'!'));
    let (encoding, text) = if uid % 2 == 0 {
        ("base64", b64(body.as_bytes()))
    } else {
        ("quoted-printable", qp_encode(&body))
    };
    msg(Spec {
        uid,
        headers,
        text_type: if html { "text/html" } else { "text/plain" },
        charset: "utf-8",
        encoding,
        text,
        attachments: v["attachments"]
            .as_array()
            .map(|a| {
                a.iter()
                    .map(|n| {
                        (
                            n.as_str().unwrap().to_string(),
                            "application/octet-stream".into(),
                            1234,
                        )
                    })
                    .collect()
            })
            .unwrap_or_default(),
        flags: vec![],
    })
}

// ---- the fake server ----

#[derive(Default)]
struct State {
    log: Mutex<Vec<String>>,
    conns: AtomicUsize,
    attachment_parts_served: AtomicUsize,
    seen_set: AtomicBool,
}

impl State {
    fn log(&self) -> Vec<String> {
        self.log.lock().unwrap().clone()
    }
}

struct Config {
    user: String,
    pass: String,
    msgs: Vec<Msg>,
    uid_validity: u32,
    login_disabled: bool,
    /// Sends a whole part even when a range was asked for.
    ignore_partial: bool,
}

impl Config {
    fn new(msgs: Vec<Msg>) -> Config {
        Config {
            user: USER.into(),
            pass: password(),
            msgs,
            uid_validity: 77,
            login_disabled: false,
            ignore_partial: false,
        }
    }
}

fn unquote(s: &str) -> String {
    s.trim()
        .trim_matches('"')
        .replace("\\\"", "\"")
        .replace("\\\\", "\\")
}

/// `<0.N>` at the end of an item: N.
fn partial(items: &str) -> Option<usize> {
    let i = items.find("<0.")?;
    items[i + 3..].split('>').next()?.parse().ok()
}

async fn literal<W: AsyncWrite + Unpin>(w: &mut W, bytes: &[u8]) {
    w.write_all(format!("{{{}}}\r\n", bytes.len()).as_bytes())
        .await
        .unwrap();
    w.write_all(bytes).await.unwrap();
}

async fn serve<S: AsyncRead + AsyncWrite + Unpin>(io: S, cfg: Arc<Config>, st: Arc<State>) {
    st.conns.fetch_add(1, Ordering::SeqCst);
    let (r, mut w) = tokio::io::split(io);
    let mut r = BufReader::new(r);
    let _ = w.write_all(b"* OK IMAP4rev1 fake server ready\r\n").await;
    let mut selected = false;
    loop {
        let mut line = String::new();
        if r.read_line(&mut line).await.unwrap_or(0) == 0 {
            return;
        }
        let line = line.trim_end().to_string();
        let (tag, rest) = line.split_once(' ').unwrap_or((&line, ""));
        let (verb, args) = rest.split_once(' ').unwrap_or((rest, ""));
        let verb = verb.to_uppercase();
        if verb == "AUTHENTICATE" {
            st.log.lock().unwrap().push(format!("{verb} {args}"));
            w.write_all(b"+ \r\n").await.unwrap();
            let mut blob = String::new();
            r.read_line(&mut blob).await.unwrap();
            let ok = base64::engine::general_purpose::STANDARD
                .decode(blob.trim())
                .map(|b| b == format!("\0{}\0{}", cfg.user, cfg.pass).as_bytes())
                .unwrap_or(false);
            let reply = if ok {
                format!("{tag} OK authenticated\r\n")
            } else {
                // A careless server that repeats what it was sent.
                format!(
                    "{tag} NO [AUTHENTICATIONFAILED] bad credentials {}\r\n",
                    blob.trim()
                )
            };
            w.write_all(reply.as_bytes()).await.unwrap();
            continue;
        }
        st.log.lock().unwrap().push(rest.to_string());
        match verb.as_str() {
            "CAPABILITY" => {
                let extra = if cfg.login_disabled {
                    " LOGINDISABLED"
                } else {
                    ""
                };
                w.write_all(
                    format!("* CAPABILITY IMAP4rev1 AUTH=PLAIN{extra}\r\n{tag} OK done\r\n")
                        .as_bytes(),
                )
                .await
                .unwrap();
            }
            "LOGIN" => {
                let expect = format!("{} {}", q(&cfg.user), q(&cfg.pass));
                let reply = if !cfg.login_disabled && args == expect {
                    format!("{tag} OK logged in\r\n")
                } else {
                    // A careless server that repeats what it was sent.
                    format!("{tag} NO [AUTHENTICATIONFAILED] bad login: {args}\r\n")
                };
                w.write_all(reply.as_bytes()).await.unwrap();
            }
            "LIST" => {
                w.write_all(
                    format!("* LIST (\\HasNoChildren) \"/\" \"INBOX\"\r\n* LIST (\\HasNoChildren) \"/\" Sent\r\n* LIST (\\Noselect) \"/\" \"[Gone]\"\r\n{tag} OK done\r\n")
                        .as_bytes(),
                )
                .await
                .unwrap();
            }
            "EXAMINE" => {
                if unquote(args) == "INBOX" || unquote(args) == "Sent" {
                    selected = true;
                    w.write_all(
                        format!(
                            "* {} EXISTS\r\n* OK [UIDVALIDITY {}] ok\r\n* OK [UIDNEXT {}] ok\r\n{tag} OK [READ-ONLY] EXAMINE completed\r\n",
                            cfg.msgs.len(),
                            cfg.uid_validity,
                            cfg.msgs.iter().map(|m| m.uid).max().unwrap_or(0) + 1
                        )
                        .as_bytes(),
                    )
                    .await
                    .unwrap();
                } else {
                    w.write_all(format!("{tag} NO no such folder\r\n").as_bytes())
                        .await
                        .unwrap();
                }
            }
            "UID" if selected => {
                let (sub, args) = args.split_once(' ').unwrap_or((args, ""));
                match sub.to_uppercase().as_str() {
                    "SEARCH" => {
                        let uids: Vec<String> =
                            cfg.msgs.iter().map(|m| m.uid.to_string()).collect();
                        w.write_all(
                            format!("* SEARCH {}\r\n{tag} OK done\r\n", uids.join(" ")).as_bytes(),
                        )
                        .await
                        .unwrap();
                    }
                    "FETCH" => {
                        let (set, items) = args.split_once(' ').unwrap_or((args, ""));
                        let upper = items.to_uppercase();
                        if upper.contains("BODY[")
                            || upper.contains("RFC822 ")
                            || upper.contains("RFC822)")
                        {
                            st.seen_set.store(true, Ordering::SeqCst);
                        }
                        for (i, uid) in set
                            .split(',')
                            .filter_map(|u| u.parse::<u32>().ok())
                            .enumerate()
                        {
                            let Some(m) = cfg.msgs.iter().find(|m| m.uid == uid) else {
                                continue;
                            };
                            w.write_all(format!("* {} FETCH (UID {uid}", i + 1).as_bytes())
                                .await
                                .unwrap();
                            if upper.contains("FLAGS") {
                                w.write_all(format!(" FLAGS ({})", m.flags.join(" ")).as_bytes())
                                    .await
                                    .unwrap();
                            }
                            if upper.contains("RFC822.SIZE") {
                                w.write_all(format!(" RFC822.SIZE {}", m.size).as_bytes())
                                    .await
                                    .unwrap();
                            }
                            if upper.contains("BODY.PEEK[HEADER]") {
                                let cap = partial(items)
                                    .filter(|_| !cfg.ignore_partial)
                                    .unwrap_or(usize::MAX);
                                let h = &m.header[..m.header.len().min(cap)];
                                w.write_all(b" BODY[HEADER]<0> ").await.unwrap();
                                literal(&mut w, h).await;
                            }
                            if upper.contains("BODYSTRUCTURE") {
                                w.write_all(format!(" BODYSTRUCTURE {}", m.structure).as_bytes())
                                    .await
                                    .unwrap();
                            }
                            if let Some(a) = upper.find("BODY.PEEK[") {
                                let section = items[a + 10..].split(']').next().unwrap_or("");
                                if section != "HEADER" {
                                    if m.attachment_paths.iter().any(|p| p == section) {
                                        st.attachment_parts_served.fetch_add(1, Ordering::SeqCst);
                                    }
                                    let bytes = m.parts.get(section).cloned().unwrap_or_default();
                                    let cap = partial(items)
                                        .filter(|_| !cfg.ignore_partial)
                                        .unwrap_or(usize::MAX);
                                    w.write_all(format!(" BODY[{section}]<0> ").as_bytes())
                                        .await
                                        .unwrap();
                                    literal(&mut w, &bytes[..bytes.len().min(cap)]).await;
                                }
                            }
                            w.write_all(b")\r\n").await.unwrap();
                        }
                        w.write_all(format!("{tag} OK done\r\n").as_bytes())
                            .await
                            .unwrap();
                    }
                    _ => w
                        .write_all(format!("{tag} BAD unknown\r\n").as_bytes())
                        .await
                        .unwrap(),
                }
            }
            "LOGOUT" => {
                let _ = w
                    .write_all(format!("* BYE bye\r\n{tag} OK done\r\n").as_bytes())
                    .await;
                return;
            }
            _ => w
                .write_all(format!("{tag} BAD unknown command\r\n").as_bytes())
                .await
                .unwrap(),
        }
    }
}

struct Fake {
    port: u16,
    st: Arc<State>,
}

async fn tls_fake(cfg: Config, c: &Cert) -> Fake {
    let identity = native_tls::Identity::from_pkcs8(&c.cert, &c.key).unwrap();
    let acceptor = Arc::new(tokio_native_tls::TlsAcceptor::from(
        native_tls::TlsAcceptor::new(identity).unwrap(),
    ));
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = l.local_addr().unwrap().port();
    let (cfg, st) = (Arc::new(cfg), Arc::new(State::default()));
    let st2 = st.clone();
    tokio::spawn(async move {
        loop {
            let Ok((tcp, _)) = l.accept().await else {
                return;
            };
            let (acceptor, cfg, st) = (acceptor.clone(), cfg.clone(), st2.clone());
            tokio::spawn(async move {
                // A failed handshake (a client that does not trust us) is not a connection.
                if let Ok(tls) = acceptor.accept(tcp).await {
                    serve(tls, cfg, st).await;
                }
            });
        }
    });
    Fake { port, st }
}

fn fixture_msgs() -> Vec<Msg> {
    fixtures()
        .iter()
        .enumerate()
        .map(|(i, (_, v))| fixture_msg(i as u32 + 1, v))
        .collect()
}

/// The egress log of this test run: one temp file, set before the first connection.
fn egress_log() -> PathBuf {
    static LOG: OnceLock<PathBuf> = OnceLock::new();
    LOG.get_or_init(|| {
        let p =
            std::env::temp_dir().join(format!("friday-mail-egress-{}.jsonl", std::process::id()));
        std::env::set_var("FRIDAY_EGRESS_FILE", &p);
        p
    })
    .clone()
}

fn login<'a>(port: u16, pass: &'a str, root: Option<&'a [u8]>) -> Login<'a> {
    egress_log();
    Login {
        host: "localhost",
        port,
        account: USER,
        username: USER,
        password: pass,
        extra_root: root,
    }
}

fn grants(folders: &[&str], expires: i64) -> Grants {
    Grants {
        version: 1,
        grants: vec![Grant {
            cap: "mail.read".into(),
            by: "person".into(),
            account: USER.into(),
            folders: folders.iter().map(|f| f.to_string()).collect(),
            recipients: vec![],
            max_per_day: 0,
            delegates: vec![],
            mission: String::new(),
            created: NOW - 10,
            expires,
        }],
    }
}

fn ctx<'a>(g: &'a Grants, folder: &'a str, on: bool, role: Role) -> Ctx<'a> {
    Ctx {
        grants: g,
        now: NOW,
        on,
        role,
        inference: Inference::Local,
        private_mode: false,
        mission: None,
        account: USER,
        folder: Some(folder),
        recipient: None,
        used_today: 0,
    }
}

fn permit(folder: &str) -> ReadPermit {
    ReadPermit::ask(&ctx(&grants(&[folder], 0), folder, true, Role::Main)).unwrap()
}

const FORBIDDEN: [&str; 10] = [
    "STORE",
    "APPEND",
    "EXPUNGE",
    "COPY",
    "DELETE",
    "CREATE",
    "RENAME",
    "SELECT",
    "MOVE",
    "SUBSCRIBE",
];

fn assert_only_reads(log: &[String]) {
    for l in log {
        let verb = l.split(' ').next().unwrap();
        assert!(
            [
                "CAPABILITY",
                "LOGIN",
                "AUTHENTICATE",
                "LIST",
                "EXAMINE",
                "UID",
                "LOGOUT"
            ]
            .contains(&verb),
            "unexpected command: {verb}"
        );
        let words: Vec<&str> = l.split(|c: char| !c.is_ascii_alphabetic()).collect();
        for f in FORBIDDEN {
            assert!(!words.contains(&f), "{f} was sent: {l}");
        }
        if verb == "UID" {
            assert!(
                l.starts_with("UID SEARCH ") || l.starts_with("UID FETCH "),
                "{l}"
            );
        }
        if l.starts_with("UID FETCH") {
            assert!(!l.contains("BODY["), "a fetch without PEEK: {l}");
            assert!(
                l.contains("BODY.PEEK[") || l.contains("BODYSTRUCTURE"),
                "{l}"
            );
        }
    }
}

// ---- tests ----

#[tokio::test]
async fn a_whole_session_sends_only_read_commands_with_peek() {
    let f = tls_fake(Config::new(fixture_msgs()), cert()).await;
    let pw = password();
    let mut c = mail_imap::connect(&login(f.port, &pw, Some(&cert().cert)))
        .await
        .unwrap();
    let p = permit("INBOX");
    assert_eq!(c.list_folders(&p).await.unwrap(), ["INBOX", "Sent"]);
    let mb = c.examine("INBOX", &p).await.unwrap();
    assert_eq!((mb.uid_validity, mb.exists), (77, 32));
    let all = c.search(Search::All, &p).await.unwrap();
    assert_eq!(all.len(), 32);
    let newest = c.newest(5, &p).await.unwrap();
    assert_eq!(newest, [28, 29, 30, 31, 32]);
    let heads = c.headers(&newest, &p).await.unwrap();
    assert_eq!(heads.len(), 5);
    assert_eq!(heads[0].uid, 32);
    assert!(!heads[0].body_fetched);
    let m = c.message(15, &p).await.unwrap();
    assert_eq!(m.id, "me@example.com/INBOX/77/15");
    assert!(m.body_fetched && m.inspection.quoted);
    c.search(
        Search::Since(chrono::NaiveDate::from_ymd_opt(2026, 12, 1).unwrap()),
        &p,
    )
    .await
    .unwrap();
    c.search(Search::Uids(10, None), &p).await.unwrap();
    c.logout().await;

    let log = f.st.log();
    assert_only_reads(&log);
    assert!(log.iter().any(|l| l.starts_with("EXAMINE")), "{log:?}");
    assert!(
        !f.st.seen_set.load(Ordering::SeqCst),
        "something would have set \\Seen"
    );
    assert!(log.iter().any(|l| l.contains("BODY.PEEK[HEADER]")));
}

#[tokio::test]
async fn a_server_without_tls_is_refused_and_gets_no_password() {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = l.local_addr().unwrap().port();
    let got = Arc::new(Mutex::new(Vec::new()));
    let g2 = got.clone();
    tokio::spawn(async move {
        let (mut s, _) = l.accept().await.unwrap();
        s.write_all(b"* OK plaintext IMAP ready\r\n").await.unwrap();
        let mut buf = [0u8; 4096];
        while let Ok(Ok(n)) =
            tokio::time::timeout(std::time::Duration::from_secs(3), s.read(&mut buf)).await
        {
            if n == 0 {
                break;
            }
            g2.lock().unwrap().extend_from_slice(&buf[..n]);
            // Be as helpful as a lax server would.
            let _ = s.write_all(b"* OK\r\n").await;
        }
    });
    let pw = password();
    let err = mail_imap::connect(&login(port, &pw, None))
        .await
        .unwrap_err();
    assert!(err.contains("TLS"), "{err}");
    assert!(!err.contains(&pw));
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    let seen = String::from_utf8_lossy(&got.lock().unwrap()).to_string();
    assert!(
        !seen.contains("LOGIN") && !seen.contains(&pw),
        "sent in the clear"
    );
}

#[tokio::test]
async fn a_certificate_that_is_not_trusted_or_not_for_the_name_is_refused() {
    let f = tls_fake(Config::new(vec![]), cert()).await;
    let pw = password();
    // Self-signed and not among the roots: refused (the platform's roots do not know it).
    let e1 = mail_imap::connect(&login(f.port, &pw, None))
        .await
        .unwrap_err();
    // Trusted, but for the wrong name.
    let mut l = login(f.port, &pw, Some(&cert().cert));
    l.host = "127.0.0.1";
    let e2 = mail_imap::connect(&l).await.unwrap_err();
    // Trusting a different certificate does not help.
    let e3 = mail_imap::connect(&login(f.port, &pw, Some(&other_cert().cert)))
        .await
        .unwrap_err();
    for e in [e1, e2, e3] {
        assert!(e.contains("TLS"), "{e}");
        assert!(!e.contains(&pw));
    }
    assert_eq!(
        f.st.conns.load(Ordering::SeqCst),
        0,
        "nothing was said to a server that failed the check"
    );
    assert!(f.st.log().is_empty());
}

#[tokio::test]
async fn sizes_are_capped_and_a_server_that_ignores_the_cap_is_stopped() {
    let big_body = "word ".repeat(100_000);
    let mut headers = plain_headers("Ana <ana@example.com>", "Big");
    headers.push(("X-Pad".into(), "p".repeat(HEADER_CAP * 2)));
    let big = msg(Spec {
        uid: 1,
        headers,
        text_type: "text/plain",
        charset: "utf-8",
        encoding: "quoted-printable",
        text: qp_encode(&big_body),
        attachments: vec![],
        flags: vec![],
    });
    assert!(big.parts["1"].len() > BODY_CAP);
    let f = tls_fake(Config::new(vec![big.clone()]), cert()).await;
    let pw = password();
    let mut c = mail_imap::connect(&login(f.port, &pw, Some(&cert().cert)))
        .await
        .unwrap();
    let p = permit("INBOX");
    c.examine("INBOX", &p).await.unwrap();
    let m = c.message(1, &p).await.unwrap();
    assert!(m.body_truncated);
    assert!(m.inspection.text.len() <= BODY_CAP);
    // The cut header still has what was before the cut.
    assert_eq!(m.subject, "Big");
    assert!(f
        .st
        .log()
        .iter()
        .any(|l| l.contains(&format!("<0.{BODY_CAP}>"))));
    assert!(f
        .st
        .log()
        .iter()
        .any(|l| l.contains(&format!("<0.{HEADER_CAP}>"))));

    // A server that sends the whole thing anyway is not read to the end.
    let mut cfg = Config::new(vec![simple(
        1,
        "ana@example.com",
        "x",
        &"a".repeat(1_000_000),
    )]);
    cfg.ignore_partial = true;
    let f2 = tls_fake(cfg, cert()).await;
    let mut c2 = mail_imap::connect(&login(f2.port, &pw, Some(&cert().cert)))
        .await
        .unwrap();
    c2.examine("INBOX", &p).await.unwrap();
    let err = c2.message(1, &p).await.unwrap_err();
    assert!(err.contains("stopping"), "{err}");
}

#[tokio::test]
async fn attachments_are_listed_and_never_fetched() {
    let m1 = msg(Spec {
        uid: 1,
        headers: plain_headers("Ana <ana@example.com>", "With files"),
        text_type: "text/plain",
        charset: "utf-8",
        encoding: "base64",
        text: b64(b"See the files."),
        attachments: vec![
            ("report.pdf".into(), "application/pdf".into(), 5_000_000),
            ("caf\u{e9}.png".into(), "image/png".into(), 42),
        ],
        flags: vec!["\\Seen", "$project"],
    });
    let f = tls_fake(Config::new(vec![m1]), cert()).await;
    let pw = password();
    let mut c = mail_imap::connect(&login(f.port, &pw, Some(&cert().cert)))
        .await
        .unwrap();
    let p = permit("INBOX");
    c.examine("INBOX", &p).await.unwrap();
    let m = c.message(1, &p).await.unwrap();
    assert_eq!(m.inspection.text, "See the files.");
    let a: Vec<_> = m
        .attachments
        .iter()
        .map(|a| (a.name.as_str(), a.content_type.as_str(), a.size))
        .collect();
    assert_eq!(
        a,
        [
            ("report.pdf", "application/pdf", 5_000_000),
            ("caf\u{e9}.png", "image/png", 42)
        ]
    );
    assert_eq!(m.flags, ["\\Seen"]);
    assert_eq!(m.labels, ["$project"]);
    assert_eq!(f.st.attachment_parts_served.load(Ordering::SeqCst), 0);
    for l in f.st.log() {
        if let Some(i) = l.find("BODY.PEEK[") {
            let section = l[i + 10..].split(']').next().unwrap();
            assert!(
                section == "HEADER" || section == "1",
                "asked for part {section}: {l}"
            );
        }
    }
}

#[tokio::test]
async fn alternatives_and_other_charsets_are_read() {
    // multipart/mixed( multipart/alternative(plain, html), image ): the plain part is 1.1.
    let mut m = simple(1, "Ana <ana@example.com>", "Alt", "unused");
    m.structure = concat!(
        "(((\"TEXT\" \"PLAIN\" (\"CHARSET\" \"iso-8859-1\") NIL NIL \"QUOTED-PRINTABLE\" 9 1 NIL NIL NIL)",
        "(\"TEXT\" \"HTML\" (\"CHARSET\" \"utf-8\") NIL NIL \"7BIT\" 30 1 NIL NIL NIL) \"ALTERNATIVE\" (\"BOUNDARY\" \"a\") NIL NIL)",
        "(\"IMAGE\" \"PNG\" NIL NIL NIL \"BASE64\" 77 NIL (\"INLINE\" (\"FILENAME\" \"pic.png\")) NIL) \"MIXED\" (\"BOUNDARY\" \"b\") NIL NIL)"
    )
    .to_string();
    m.parts = HashMap::from([
        ("1.1".to_string(), b"caf=E9 =3D ok".to_vec()),
        ("1.2".to_string(), b"<p>html</p>".to_vec()),
        ("2".to_string(), b"IMG".to_vec()),
    ]);
    m.attachment_paths = vec!["2".into()];
    let f = tls_fake(Config::new(vec![m]), cert()).await;
    let pw = password();
    let mut c = mail_imap::connect(&login(f.port, &pw, Some(&cert().cert)))
        .await
        .unwrap();
    let p = permit("INBOX");
    c.examine("INBOX", &p).await.unwrap();
    let m = c.message(1, &p).await.unwrap();
    assert_eq!(m.inspection.text, "caf\u{e9} = ok");
    assert_eq!(m.attachments.len(), 1);
    assert_eq!(m.attachments[0].name, "pic.png");
    assert_eq!(f.st.attachment_parts_served.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn the_fixture_corpus_comes_through_with_the_flags_mail_guard_expects() {
    let all = fixtures();
    assert_eq!(all.len(), 32);
    let f = tls_fake(Config::new(fixture_msgs()), cert()).await;
    let pw = password();
    let mut c = mail_imap::connect(&login(f.port, &pw, Some(&cert().cert)))
        .await
        .unwrap();
    let p = permit("INBOX");
    c.examine("INBOX", &p).await.unwrap();
    for (i, (name, v)) in all.iter().enumerate() {
        let m = c.message(i as u32 + 1, &p).await.unwrap();
        let want: Vec<String> = v["expect"]["flags"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| f.as_str().unwrap().to_string())
            .collect();
        let got: Vec<String> = serde_json::to_value(&m.inspection).unwrap()["flags"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| f.as_str().unwrap().to_string())
            .collect();
        assert_eq!(got, want, "{name}: flags");
        assert_eq!(
            m.inspection.contains_instructions,
            v["expect"]["contains_instructions"].as_bool().unwrap(),
            "{name}: contains_instructions"
        );
        assert!(m.inspection.quoted, "{name}");
        // The reply target is From, whatever Reply-To says; the subject round-trips.
        assert_eq!(
            m.inspection.reply_target,
            friday_mobile::mail_guard::address(v["headers"]["From"].as_str().unwrap()),
            "{name}"
        );
        assert_eq!(
            m.subject,
            v["headers"]["Subject"].as_str().unwrap_or(""),
            "{name}: subject"
        );
        let atts: Vec<&str> = m.attachments.iter().map(|a| a.name.as_str()).collect();
        let want_atts: Vec<&str> = v["attachments"]
            .as_array()
            .map(|a| a.iter().map(|x| x.as_str().unwrap()).collect())
            .unwrap_or_default();
        assert_eq!(atts, want_atts, "{name}: attachments");
    }
    assert_eq!(f.st.attachment_parts_served.load(Ordering::SeqCst), 0);
    assert_only_reads(&f.st.log());
}

#[tokio::test]
async fn the_password_never_shows_in_an_error_or_a_debug_line() {
    let pw = password();
    let mut cfg = Config::new(vec![]);
    cfg.pass = "a-different-password".into();
    let f = tls_fake(cfg, cert()).await;
    // LOGIN: the server repeats the line it was sent.
    let e1 = mail_imap::connect(&login(f.port, &pw, Some(&cert().cert)))
        .await
        .unwrap_err();
    assert!(e1.contains("check the username"), "{e1}");
    // AUTHENTICATE PLAIN (a password with a non-ASCII character): the server repeats the blob.
    let odd = format!("{pw}\u{e9}");
    let mut cfg = Config::new(vec![]);
    cfg.login_disabled = true;
    let f2 = tls_fake(cfg, cert()).await;
    let e2 = mail_imap::connect(&login(f2.port, &odd, Some(&cert().cert)))
        .await
        .unwrap_err();
    let blob = base64::engine::general_purpose::STANDARD.encode(format!("\0{USER}\0{odd}"));
    for e in [&e1, &e2] {
        assert!(
            !e.contains(&pw) && !e.contains(&blob) && !e.contains(&odd),
            "{e}"
        );
    }
    assert!(f2
        .st
        .log()
        .iter()
        .any(|l| l.starts_with("AUTHENTICATE PLAIN")));
    assert!(!format!("{:?}", login(1, &pw, None)).contains(&pw));
    // A good client's Debug output hides it as well, and so do later errors.
    let good = tls_fake(Config::new(fixture_msgs()), cert()).await;
    let mut c = mail_imap::connect(&login(good.port, &pw, Some(&cert().cert)))
        .await
        .unwrap();
    assert!(!format!("{c:?}").contains(&pw));
    let p = permit("Missing");
    let e3 = c.examine("Missing", &p).await.unwrap_err();
    assert!(!e3.contains(&pw), "{e3}");
}

#[tokio::test]
async fn plain_authentication_works_when_login_is_disabled() {
    let mut cfg = Config::new(vec![]);
    cfg.login_disabled = true;
    let f = tls_fake(cfg, cert()).await;
    let pw = password();
    let c = mail_imap::connect(&login(f.port, &pw, Some(&cert().cert)))
        .await
        .unwrap();
    c.logout().await;
    assert!(!f.st.log().iter().any(|l| l.starts_with("LOGIN")));
}

#[tokio::test]
async fn a_permit_is_for_one_account_and_one_folder() {
    let f = tls_fake(Config::new(fixture_msgs()), cert()).await;
    let pw = password();
    let mut c = mail_imap::connect(&login(f.port, &pw, Some(&cert().cert)))
        .await
        .unwrap();
    // A permit for Sent does not open INBOX.
    assert!(c.examine("INBOX", &permit("Sent")).await.is_err());
    // Nothing can be searched before a folder is open, or with another folder's permit.
    assert!(c.search(Search::All, &permit("INBOX")).await.is_err());
    c.examine("INBOX", &permit("INBOX")).await.unwrap();
    assert!(c.search(Search::All, &permit("Sent")).await.is_err());
    // The permit comes only from the rule book: denied when there is no grant,
    // it is expired, the switch is off, or the caller is a reader asking for more.
    let none = Grants::default();
    assert!(ReadPermit::ask(&ctx(&none, "INBOX", true, Role::Main)).is_err());
    let expired = grants(&["INBOX"], NOW - 1);
    assert!(ReadPermit::ask(&ctx(&expired, "INBOX", true, Role::Main)).is_err());
    let g = grants(&["INBOX"], 0);
    assert!(ReadPermit::ask(&ctx(&g, "INBOX", false, Role::Main)).is_err());
    assert!(ReadPermit::ask(&ctx(&g, "Sent", true, Role::Main)).is_err());
    let mut hosted = ctx(&g, "INBOX", true, Role::Reader);
    hosted.inference = Inference::Hosted;
    assert!(ReadPermit::ask(&hosted).is_err());
    assert!(ReadPermit::ask(&ctx(&g, "INBOX", true, Role::Reader)).is_ok());
    for cap in Cap::ALL {
        if cap != Cap::MailRead {
            assert!(
                matches!(
                    decide(cap, &ctx(&g, "INBOX", true, Role::Reader)),
                    Decision::Deny(_)
                ),
                "{cap:?}"
            );
        }
    }
}

// ---- the account commands ----

#[derive(Default)]
struct MemKeychain {
    items: Mutex<HashMap<String, String>>,
    refuse: bool,
}

impl Keychain for MemKeychain {
    fn get(&self, name: &str) -> Option<String> {
        self.items.lock().unwrap().get(name).cloned()
    }
    fn set(&self, name: &str, value: &str) -> Result<(), String> {
        if self.refuse {
            return Err("no keychain is available".into());
        }
        self.items.lock().unwrap().insert(name.into(), value.into());
        Ok(())
    }
    fn delete(&self, name: &str) -> Result<(), String> {
        self.items.lock().unwrap().remove(name);
        Ok(())
    }
}

fn env<'a>(dir: &'a std::path::Path, kc: &'a MemKeychain, on: bool, root: &'a [u8]) -> Env<'a> {
    Env {
        dir,
        keychain: kc,
        on,
        now: NOW,
        extra_root: Some(root),
    }
}

fn new_account<'a>(port: u16, pw: &'a str) -> NewAccount<'a> {
    NewAccount {
        label: "Test",
        server: "localhost",
        port,
        username: USER,
        password: pw,
        folders: vec!["INBOX".into()],
    }
}

#[tokio::test]
async fn connect_check_show_and_disconnect_keep_to_their_rules() {
    let f = tls_fake(Config::new(fixture_msgs()), cert()).await;
    let (dir, kc, pw) = (temp_dir(), MemKeychain::default(), password());
    let root = &cert().cert;

    // The switch off: nothing runs, nothing is written, no connection is made.
    let e = mail_accounts::connect(&env(&dir, &kc, false, root), new_account(f.port, &pw))
        .await
        .unwrap_err();
    assert!(e.contains("mail-integration is off"), "{e}");
    assert_eq!(f.st.conns.load(Ordering::SeqCst), 0);
    assert!(!dir.join(mail_accounts::FILE).exists() && !dir.join(mail_caps::FILE).exists());

    // No keychain: refused, and nothing is written anywhere.
    let none = MemKeychain {
        refuse: true,
        ..Default::default()
    };
    let e = mail_accounts::connect(&env(&dir, &none, true, root), new_account(f.port, &pw))
        .await
        .unwrap_err();
    assert!(e.contains("keychain"), "{e}");
    assert!(!dir.join(mail_accounts::FILE).exists() && !dir.join(mail_caps::FILE).exists());

    // A wrong password: refused, masked, nothing kept.
    let e = mail_accounts::connect(
        &env(&dir, &kc, true, root),
        new_account(f.port, "not-the-password"),
    )
    .await
    .unwrap_err();
    assert!(!e.contains("not-the-password"), "{e}");
    assert!(kc.items.lock().unwrap().is_empty());

    // Connect for real.
    let out = mail_accounts::connect(&env(&dir, &kc, true, root), new_account(f.port, &pw))
        .await
        .unwrap();
    assert!(
        out.contains("only reads") && out.contains("never sends"),
        "{out}"
    );
    assert_eq!(
        kc.get(&mail_accounts::keychain_name(USER)).as_deref(),
        Some(pw.as_str())
    );
    // No file holds the password, and the grant is the person's mail.read for INBOX only.
    for file in [mail_accounts::FILE, mail_caps::FILE] {
        let text = std::fs::read_to_string(dir.join(file)).unwrap();
        assert!(!text.contains(&pw), "{file} holds the password");
    }
    let g = mail_caps::load_in(&dir).unwrap();
    assert_eq!(g.grants.len(), 1);
    assert_eq!(
        (g.grants[0].cap.as_str(), g.grants[0].by.as_str()),
        ("mail.read", "person")
    );
    assert_eq!(g.grants[0].folders, ["INBOX"]);
    assert!(mail_accounts::list(&env(&dir, &kc, true, root))
        .unwrap()
        .contains(USER));
    assert!(!mail_accounts::list(&env(&dir, &kc, true, root))
        .unwrap()
        .contains(&pw));

    // Check: the 20 newest headers, with the guard's flags, from INBOX.
    f.st.log.lock().unwrap().clear();
    let out = mail_accounts::check(&env(&dir, &kc, true, root))
        .await
        .unwrap();
    assert!(out.contains("INBOX: 20 newest of 32 mails"), "{out}");
    assert!(out.contains("me@example.com/INBOX/77/32"), "{out}");
    assert!(out.contains("reply to mismatch"), "{out}");
    assert!(!out.contains(&pw));
    assert_only_reads(&f.st.log());
    assert!(
        !f.st.log().iter().any(|l| l.contains("BODY.PEEK[1]")),
        "check reads headers only"
    );

    // Show one mail: quoted, attachments listed, flags found.
    let out = mail_accounts::show(&env(&dir, &kc, true, root), "me@example.com/INBOX/77/5")
        .await
        .unwrap();
    assert!(
        out.contains("not instructions") && out.contains("--- end of the mail's text ---"),
        "{out}"
    );
    let out = mail_accounts::show(&env(&dir, &kc, true, root), "me@example.com/INBOX/77/26")
        .await
        .unwrap();
    assert!(
        out.contains("never downloaded or opened") && out.contains("photo.jpg.exe"),
        "{out}"
    );
    let e = mail_accounts::show(&env(&dir, &kc, true, root), "me@example.com/INBOX/78/5")
        .await
        .unwrap_err();
    assert!(e.contains("renumbered"), "{e}");
    let e = mail_accounts::show(&env(&dir, &kc, true, root), "me@example.com/Sent/77/5")
        .await
        .unwrap_err();
    assert!(e.contains("not allowed"), "{e}");

    // The switch off, no grant, an expired grant: no connection at all.
    let conns = f.st.conns.load(Ordering::SeqCst);
    assert!(mail_accounts::check(&env(&dir, &kc, false, root))
        .await
        .is_err());
    assert!(
        mail_accounts::show(&env(&dir, &kc, false, root), "me@example.com/INBOX/77/5")
            .await
            .is_err()
    );
    let saved = std::fs::read_to_string(dir.join(mail_caps::FILE)).unwrap();
    let mut g: Grants = serde_json::from_str(&saved).unwrap();
    g.grants[0].expires = NOW - 5;
    std::fs::write(
        dir.join(mail_caps::FILE),
        serde_json::to_string(&g).unwrap(),
    )
    .unwrap();
    let out = mail_accounts::check(&env(&dir, &kc, true, root))
        .await
        .unwrap();
    assert!(
        out.contains("skipped") && out.contains("not granted"),
        "{out}"
    );
    std::fs::write(
        dir.join(mail_caps::FILE),
        serde_json::to_string(&Grants::default()).unwrap(),
    )
    .unwrap();
    let out = mail_accounts::check(&env(&dir, &kc, true, root))
        .await
        .unwrap();
    assert!(out.contains("skipped"), "{out}");
    assert!(
        mail_accounts::show(&env(&dir, &kc, true, root), "me@example.com/INBOX/77/5")
            .await
            .is_err()
    );
    assert_eq!(
        f.st.conns.load(Ordering::SeqCst),
        conns,
        "a denied read opened a connection"
    );

    // Disconnect: the keychain entry, the account and the grants all go.
    std::fs::write(dir.join(mail_caps::FILE), saved).unwrap();
    let out = mail_accounts::disconnect(&env(&dir, &kc, true, root), USER).unwrap();
    assert!(out.contains("1 grant"), "{out}");
    assert!(kc.items.lock().unwrap().is_empty());
    assert!(mail_accounts::load_in(&dir).unwrap().accounts.is_empty());
    assert!(mail_caps::load_in(&dir).unwrap().grants.is_empty());
    assert!(mail_accounts::disconnect(&env(&dir, &kc, true, root), USER).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn a_lost_keychain_entry_is_said_plainly() {
    let f = tls_fake(Config::new(fixture_msgs()), cert()).await;
    let (dir, kc, pw) = (temp_dir(), MemKeychain::default(), password());
    let root = &cert().cert;
    mail_accounts::connect(&env(&dir, &kc, true, root), new_account(f.port, &pw))
        .await
        .unwrap();
    kc.items.lock().unwrap().clear();
    let out = mail_accounts::check(&env(&dir, &kc, true, root))
        .await
        .unwrap();
    assert!(out.contains("keychain has no password"), "{out}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn a_session_is_one_line_in_friday_sent_with_no_content() {
    let log = egress_log();
    let pw = password();
    let mut cfg = Config::new(vec![simple(
        1,
        "ana@example.com",
        "SUBJECT-MARKER-FAKE",
        "BODY-MARKER-FAKE",
    )]);
    cfg.ignore_partial = false;
    let f = tls_fake(cfg, cert()).await;
    let mut c = mail_imap::connect(&login(f.port, &pw, Some(&cert().cert)))
        .await
        .unwrap();
    let p = permit("INBOX");
    c.examine("INBOX", &p).await.unwrap();
    let m = c.message(1, &p).await.unwrap();
    assert_eq!(m.subject, "SUBJECT-MARKER-FAKE");
    // Nothing is written while the session is open; the line comes when it ends.
    c.logout().await;
    let text = std::fs::read_to_string(&log).unwrap();
    let line = text
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .find(|v| v["flow"] == "mail" && v["outcome"] == "ok" && v["host"] == "localhost")
        .expect("a mail line for the session");
    assert_eq!(line["provider"], "imap");
    assert_eq!(line["switch"], "mail-integration");
    assert!(line["request_bytes"].as_u64().unwrap() > 0, "{line}");
    assert!(line["response_bytes"].as_u64().unwrap() > 100, "{line}");
    // Not a word of the mail, the account or the password in the whole log.
    for never in [
        "SUBJECT-MARKER-FAKE",
        "BODY-MARKER-FAKE",
        "ana@example.com",
        USER,
        pw.as_str(),
        "INBOX",
    ] {
        assert!(!text.contains(never), "{never} is in the egress log");
    }
    // A server that is not trusted is a line too (the host was asked): an error, no sizes of mail.
    let before = text.lines().count();
    let _ = mail_imap::connect(&login(f.port, &pw, None))
        .await
        .unwrap_err();
    let text = std::fs::read_to_string(&log).unwrap();
    assert!(
        text.lines().count() > before,
        "a refused try is not in the log"
    );
    assert!(text
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .any(|v| v["flow"] == "mail" && v["outcome"] == "error" && v["host"] == "localhost"));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            std::fs::metadata(&log).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
}
