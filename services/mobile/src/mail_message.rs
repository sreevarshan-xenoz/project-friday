//! One mail in FRIDAY's own shape (step 2 of `docs/roadmap/integrations.md`):
//! the headers decoded (RFC 5322, RFC 2047), the text body decoded (quoted-
//! printable or base64, any charset), the attachments listed by name, type and
//! size only, and the result of `mail_guard::inspect`. A message can only be
//! made through [`MailMessage::build`], which always runs the guard, so the
//! text is only ever handed on as quoted data with its [`Inspection`].
//!
//! Nothing here touches the network or a file, calls a model, or opens an
//! attachment: the IMAP adapter hands over bytes it already fetched.

use serde::Serialize;

use crate::mail_guard::{self, Inspection, Mail};

/// A parsed `Name <addr>`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Address {
    pub name: String,
    pub addr: String,
}

/// An attachment as listed by the server's structure. Never downloaded.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Attachment {
    pub name: String,
    pub content_type: String,
    pub size: u64,
}

/// The text part of a mail as fetched (possibly cut at the size cap).
#[derive(Clone, Debug)]
pub struct BodyPart {
    /// `text/plain` or `text/html`.
    pub content_type: String,
    pub charset: String,
    /// The Content-Transfer-Encoding: `base64`, `quoted-printable`, or none.
    pub encoding: String,
    pub bytes: Vec<u8>,
    pub truncated: bool,
}

/// What the adapter hands over for one mail.
pub struct Source<'a> {
    pub account: &'a str,
    pub folder: &'a str,
    pub uid_validity: u32,
    pub uid: u32,
    pub header: &'a [u8],
    pub flags: &'a [String],
    /// `None` when only the headers were fetched.
    pub body: Option<BodyPart>,
    pub attachments: Vec<Attachment>,
}

#[derive(Clone, Debug, Serialize)]
pub struct MailMessage {
    /// `account/folder/uidvalidity/uid`.
    pub id: String,
    pub account: String,
    pub folder: String,
    pub uid: u32,
    pub uid_validity: u32,
    pub message_id: Option<String>,
    /// The ids in the References header, oldest first (no angle brackets).
    pub references: Vec<String>,
    /// Mails of one conversation share it (References, In-Reply-To, else the subject).
    pub thread_key: String,
    pub from: Address,
    pub reply_to: Vec<Address>,
    pub to: Vec<Address>,
    pub cc: Vec<Address>,
    /// Unix seconds.
    pub date: Option<i64>,
    pub subject: String,
    pub attachments: Vec<Attachment>,
    /// IMAP system flags (`\Seen`, ...), read only.
    pub flags: Vec<String>,
    /// IMAP keywords (labels), read only.
    pub labels: Vec<String>,
    pub body_fetched: bool,
    pub body_truncated: bool,
    /// The guard's result; its `text` is the plain-text body, quoted data.
    pub inspection: Inspection,
    /// What the headers say about how the mail was sent (for local triage).
    pub hints: Hints,
}

/// Header facts triage needs, read once here so nothing keeps the raw headers.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Hints {
    pub list_unsubscribe: bool,
    /// `Precedence: bulk|list|junk`.
    pub bulk: bool,
    /// `Auto-Submitted` other than `no`.
    pub auto_submitted: bool,
    pub in_reply_to: bool,
}

impl MailMessage {
    pub fn build(s: Source) -> MailMessage {
        let headers = parse_headers(s.header);
        let get = |name: &str| {
            headers
                .iter()
                .find(|(n, _)| n == name)
                .map(|(_, v)| v.as_str())
        };
        let list = |name: &str| parse_addresses(&decode_words(get(name).unwrap_or("")));
        let from_text = decode_words(get("from").unwrap_or(""));
        let from = parse_addresses(&from_text)
            .into_iter()
            .next()
            .unwrap_or_default();
        let reply_to_text = get("reply-to").map(decode_words);
        let subject = clean(&decode_words(get("subject").unwrap_or("")));
        let message_id = get("message-id").and_then(|v| ids(v).into_iter().next());
        let thread_key = thread_key(
            &ids(get("references").unwrap_or("")),
            &ids(get("in-reply-to").unwrap_or("")),
            message_id.as_deref(),
            &subject,
        );
        let (body_text, truncated) = match &s.body {
            Some(b) => (decode_body(b), b.truncated),
            None => (String::new(), false),
        };
        let inspection = mail_guard::inspect(&Mail {
            from: from_text,
            reply_to: reply_to_text,
            subject: subject.clone(),
            body: body_text,
            attachments: s.attachments.iter().map(|a| a.name.clone()).collect(),
        });
        let (flags, labels) = s.flags.iter().cloned().partition(|f| f.starts_with('\\'));
        MailMessage {
            id: format!("{}/{}/{}/{}", s.account, s.folder, s.uid_validity, s.uid),
            account: s.account.to_string(),
            folder: s.folder.to_string(),
            uid: s.uid,
            uid_validity: s.uid_validity,
            message_id,
            references: ids(get("references").unwrap_or("")),
            thread_key,
            from,
            reply_to: get("reply-to")
                .map(|_| list("reply-to"))
                .unwrap_or_default(),
            to: list("to"),
            cc: list("cc"),
            date: get("date").and_then(parse_date),
            subject,
            attachments: s.attachments,
            flags,
            labels,
            body_fetched: s.body.is_some(),
            body_truncated: truncated,
            inspection,
            hints: Hints {
                list_unsubscribe: get("list-unsubscribe").is_some(),
                bulk: get("precedence").is_some_and(|v| {
                    matches!(v.trim().to_lowercase().as_str(), "bulk" | "list" | "junk")
                }),
                auto_submitted: get("auto-submitted")
                    .is_some_and(|v| !v.trim().eq_ignore_ascii_case("no")),
                in_reply_to: !ids(get("in-reply-to").unwrap_or("")).is_empty(),
            },
        }
    }
}

/// Splits an id made by [`MailMessage::build`] into account, folder, UIDVALIDITY and UID.
pub fn parse_id(id: &str) -> Option<(String, String, u32, u32)> {
    let (account, rest) = id.split_once('/')?;
    let mut it = rest.rsplitn(3, '/');
    let uid = it.next()?.parse().ok()?;
    let validity = it.next()?.parse().ok()?;
    let folder = it.next()?;
    (!account.is_empty() && !folder.is_empty())
        .then(|| (account.into(), folder.into(), validity, uid))
}

/// Control characters (a newline in a subject, an escape sequence) become spaces.
pub fn clean(s: &str) -> String {
    s.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect::<String>()
        .trim()
        .to_string()
}

// ---- headers ----

fn text_of(bytes: &[u8]) -> String {
    match std::str::from_utf8(bytes) {
        Ok(s) => s.to_string(),
        Err(_) => encoding_rs::WINDOWS_1252.decode(bytes).0.into_owned(),
    }
}

/// The header block as (lower-case name, unfolded value), in order. Stops at
/// the first blank line.
pub fn parse_headers(raw: &[u8]) -> Vec<(String, String)> {
    let text = text_of(raw);
    let mut out: Vec<(String, String)> = Vec::new();
    for line in text.split('\n') {
        let line = line.trim_end_matches('\r');
        if line.is_empty() {
            if out.is_empty() {
                continue;
            }
            break;
        }
        if line.starts_with([' ', '\t']) {
            if let Some((_, v)) = out.last_mut() {
                v.push(' ');
                v.push_str(line.trim());
            }
        } else if let Some((n, v)) = line.split_once(':') {
            out.push((n.trim().to_ascii_lowercase(), v.trim().to_string()));
        }
    }
    out
}

fn ids(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = s;
    while let Some(a) = rest.find('<') {
        let Some(b) = rest[a..].find('>') else { break };
        let id = rest[a + 1..a + b].trim();
        if !id.is_empty() {
            out.push(id.to_string());
        }
        rest = &rest[a + b + 1..];
    }
    out
}

fn thread_key(refs: &[String], reply: &[String], own: Option<&str>, subject: &str) -> String {
    if let Some(root) = refs.first().or(reply.first()).map(String::as_str).or(own) {
        return format!("id:{}", root.to_lowercase());
    }
    let mut s = subject.trim().to_lowercase();
    loop {
        let t = ["re:", "fwd:", "fw:", "aw:"]
            .iter()
            .find_map(|p| s.strip_prefix(p))
            .map(|t| t.trim_start().to_string());
        match t {
            Some(t) => s = t,
            None => break,
        }
    }
    format!(
        "subject:{}",
        s.split_whitespace().collect::<Vec<_>>().join(" ")
    )
}

fn parse_date(s: &str) -> Option<i64> {
    // Drop "(UTC)"-style comments, which RFC 2822 allows and chrono does not.
    let mut plain = String::new();
    let mut depth = 0;
    for c in s.chars() {
        match c {
            '(' => depth += 1,
            ')' if depth > 0 => depth -= 1,
            c if depth == 0 => plain.push(c),
            _ => {}
        }
    }
    chrono::DateTime::parse_from_rfc2822(plain.trim())
        .ok()
        .map(|d| d.timestamp())
}

// ---- RFC 2047 ----

/// Decodes `=?charset?B|Q?text?=` words; whitespace between two encoded words
/// is dropped, as the RFC says. Anything malformed stays as written.
pub fn decode_words(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    let mut last_was_word = false;
    while !rest.is_empty() {
        if let Some(start) = rest.find("=?") {
            let gap = &rest[..start];
            if let Some((word, used)) = encoded_word(&rest[start..]) {
                if !(last_was_word && gap.trim().is_empty()) {
                    out.push_str(gap);
                }
                out.push_str(&word);
                rest = &rest[start + used..];
                last_was_word = true;
                continue;
            }
            out.push_str(&rest[..start + 2]);
            rest = &rest[start + 2..];
            last_was_word = false;
        } else {
            out.push_str(rest);
            break;
        }
    }
    out
}

/// One encoded word at the start of `s`: its text and how many bytes it took.
fn encoded_word(s: &str) -> Option<(String, usize)> {
    let body = s.strip_prefix("=?")?;
    let (charset, body) = body.split_once('?')?;
    let (enc, body) = body.split_once('?')?;
    let end = body.find("?=")?;
    let text = &body[..end];
    if text.contains(char::is_whitespace) || charset.is_empty() || enc.len() != 1 {
        return None;
    }
    let charset = charset.split('*').next().unwrap_or(charset);
    let bytes = match enc {
        "B" | "b" => base64_lenient(text),
        "Q" | "q" => qp(&text.replace('_', " "), true),
        _ => return None,
    };
    let used = 2 + charset.len() + 1 + 2 + end + 2;
    Some((to_utf8(&bytes, charset), used))
}

fn to_utf8(bytes: &[u8], charset: &str) -> String {
    let enc =
        encoding_rs::Encoding::for_label(charset.trim().as_bytes()).unwrap_or(encoding_rs::UTF_8);
    enc.decode(bytes).0.into_owned()
}

// ---- addresses ----

/// `Name <addr>, addr, "Name" <addr>` and groups, as a list. Entries with no
/// `@` are dropped.
pub fn parse_addresses(s: &str) -> Vec<Address> {
    let mut parts: Vec<String> = Vec::new();
    let (mut cur, mut quote, mut angle, mut comment) = (String::new(), false, false, 0);
    let mut escaped = false;
    for c in s.chars() {
        if escaped {
            cur.push(c);
            escaped = false;
            continue;
        }
        match c {
            '\\' if quote || comment > 0 => {
                cur.push(c);
                escaped = true;
                continue;
            }
            '"' if comment == 0 => quote = !quote,
            '(' if !quote => comment += 1,
            ')' if !quote && comment > 0 => comment -= 1,
            '<' if !quote && comment == 0 => angle = true,
            '>' if !quote && comment == 0 => angle = false,
            ',' | ';' if !quote && !angle && comment == 0 => {
                parts.push(std::mem::take(&mut cur));
                continue;
            }
            ':' if !quote && !angle && comment == 0 => {
                // A group name ("undisclosed-recipients:"): not an address.
                cur.clear();
                continue;
            }
            _ => {}
        }
        cur.push(c);
    }
    parts.push(cur);
    parts.iter().filter_map(|p| one_address(p)).collect()
}

fn unquote(s: &str) -> String {
    let s = s.trim();
    let inner = s
        .strip_prefix('"')
        .and_then(|t| t.strip_suffix('"'))
        .unwrap_or(s);
    let mut out = String::new();
    let mut esc = false;
    for c in inner.chars() {
        if esc {
            out.push(c);
            esc = false;
        } else if c == '\\' {
            esc = true;
        } else {
            out.push(c);
        }
    }
    out
}

fn one_address(p: &str) -> Option<Address> {
    let p = p.trim();
    if let (Some(a), Some(b)) = (p.rfind('<'), p.rfind('>')) {
        if a < b {
            let addr = p[a + 1..b].trim().to_string();
            if !addr.contains('@') {
                return None;
            }
            let name = clean(&decode_words(&unquote(&p[..a])));
            return Some(Address { name, addr });
        }
    }
    // `addr (Name)` or a bare `addr`.
    let (bare, comment) = match (p.find('('), p.rfind(')')) {
        (Some(a), Some(b)) if a < b => (format!("{}{}", &p[..a], &p[b + 1..]), &p[a + 1..b]),
        _ => (p.to_string(), ""),
    };
    let addr = bare.trim().trim_matches('"').to_string();
    (addr.contains('@') && !addr.contains(char::is_whitespace)).then(|| Address {
        name: clean(&decode_words(comment)),
        addr,
    })
}

// ---- body ----

fn decode_body(b: &BodyPart) -> String {
    let bytes = match b.encoding.to_ascii_lowercase().as_str() {
        "base64" => base64_lenient(&String::from_utf8_lossy(&b.bytes)),
        "quoted-printable" => qp(&String::from_utf8_lossy(&b.bytes), false),
        _ => b.bytes.clone(),
    };
    to_utf8(
        &bytes,
        if b.charset.is_empty() {
            "utf-8"
        } else {
            &b.charset
        },
    )
}

/// Base64 that ignores whitespace and anything not in the alphabet, and a
/// cut-off final group (the body may have been cut at the size cap).
pub fn base64_lenient(s: &str) -> Vec<u8> {
    use base64::Engine;
    let mut clean: String = s
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '/'))
        .collect();
    if clean.len() % 4 == 1 {
        clean.pop();
    }
    base64::engine::general_purpose::STANDARD_NO_PAD
        .decode(clean.as_bytes())
        .unwrap_or_default()
}

/// Quoted-printable. In a header (`header` true) there are no soft line breaks.
pub fn qp(s: &str, header: bool) -> Vec<u8> {
    let b = s.as_bytes();
    let hex = |c: u8| (c as char).to_digit(16).map(|d| d as u8);
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'=' {
            if !header {
                if b.get(i + 1) == Some(&b'\n') {
                    i += 2;
                    continue;
                }
                if b.get(i + 1) == Some(&b'\r') && b.get(i + 2) == Some(&b'\n') {
                    i += 3;
                    continue;
                }
            }
            if let (Some(h), Some(l)) = (
                b.get(i + 1).and_then(|c| hex(*c)),
                b.get(i + 2).and_then(|c| hex(*c)),
            ) {
                out.push(h * 16 + l);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encoded_words_in_every_charset() {
        assert_eq!(decode_words("=?UTF-8?B?Q2Fmw6k=?="), "Café");
        assert_eq!(
            decode_words("=?ISO-8859-1?Q?Caf=E9_au_lait?="),
            "Café au lait"
        );
        assert_eq!(decode_words("=?utf-8?q?a?= =?utf-8?q?b?="), "ab");
        assert_eq!(decode_words("x =?utf-8?q?a?= y"), "x a y");
        assert_eq!(decode_words("=?broken"), "=?broken");
        assert_eq!(decode_words("=?utf-8?B?5pel5pys?="), "日本");
    }

    #[test]
    fn addresses_with_names_quotes_comments_and_groups() {
        let a = parse_addresses(
            r#""Roe, Ana" <ana@example.com>, bob@example.org (Bob), undisclosed:;"#,
        );
        assert_eq!(a.len(), 2, "{a:?}");
        assert_eq!(a[0].name, "Roe, Ana");
        assert_eq!(a[0].addr, "ana@example.com");
        assert_eq!(a[1].addr, "bob@example.org");
        assert_eq!(a[1].name, "Bob");
        assert!(parse_addresses("no address here").is_empty());
        let g = parse_addresses("Team: a@example.com, b@example.com;");
        assert_eq!(g.len(), 2, "{g:?}");
    }

    #[test]
    fn bodies_decode_from_quoted_printable_and_base64() {
        assert_eq!(qp("a=3Db =\r\nc", false), b"a=b c");
        let b = |enc: &str, charset: &str, bytes: &[u8]| BodyPart {
            content_type: "text/plain".into(),
            charset: charset.into(),
            encoding: enc.into(),
            bytes: bytes.to_vec(),
            truncated: false,
        };
        assert_eq!(
            decode_body(&b("quoted-printable", "iso-8859-1", b"caf=E9")),
            "café"
        );
        assert_eq!(decode_body(&b("base64", "utf-8", b"Y2Fmw6k=\r\n")), "café");
        // Cut in the middle of a group: what is whole survives.
        assert_eq!(decode_body(&b("base64", "utf-8", b"Y2Fm")), "caf");
        assert_eq!(decode_body(&b("base64", "utf-8", b"Y2FmY")), "caf");
    }

    #[test]
    fn threading_uses_references_then_reply_then_subject() {
        let t = |r: &[&str], i: &[&str], own: Option<&str>, s: &str| {
            thread_key(
                &r.iter().map(|x| x.to_string()).collect::<Vec<_>>(),
                &i.iter().map(|x| x.to_string()).collect::<Vec<_>>(),
                own,
                s,
            )
        };
        assert_eq!(t(&["A@x", "B@x"], &["B@x"], Some("C@x"), "s"), "id:a@x");
        assert_eq!(t(&[], &["B@x"], Some("C@x"), "s"), "id:b@x");
        assert_eq!(t(&[], &[], Some("C@x"), "s"), "id:c@x");
        assert_eq!(
            t(&[], &[], None, "Re: RE: Fwd:  Hello   there"),
            "subject:hello there"
        );
    }

    #[test]
    fn a_message_has_its_id_headers_and_a_guard_result() {
        let header = b"From: =?UTF-8?B?QW5hIFJvZQ==?= <ana@example.com>\r\nTo: me@example.com,\r\n bob@example.org\r\nSubject: Lunch\r\n on\tThursday\r\nDate: Tue, 01 Dec 2026 10:00:00 +0000 (UTC)\r\nMessage-ID: <m1@example.com>\r\nReply-To: eve@example.org\r\n\r\n";
        let m = MailMessage::build(Source {
            account: "me@example.com",
            folder: "INBOX",
            uid_validity: 7,
            uid: 42,
            header,
            flags: &["\\Seen".into(), "$label".into()],
            body: None,
            attachments: vec![],
        });
        assert_eq!(m.id, "me@example.com/INBOX/7/42");
        assert_eq!(
            parse_id(&m.id),
            Some(("me@example.com".into(), "INBOX".into(), 7, 42))
        );
        assert_eq!(m.from.name, "Ana Roe");
        assert_eq!(m.to.len(), 2);
        assert_eq!(m.subject, "Lunch on Thursday");
        assert_eq!(m.date, Some(1_796_119_200));
        assert_eq!(m.flags, ["\\Seen"]);
        assert_eq!(m.labels, ["$label"]);
        assert!(m.inspection.quoted);
        assert_eq!(m.inspection.reply_target, "ana@example.com");
        assert!(m
            .inspection
            .flags
            .contains(&crate::mail_guard::Flag::ReplyToMismatch));
        assert!(!m.body_fetched);
    }

    #[test]
    fn ids_with_slashes_in_the_folder_split_from_the_right() {
        assert_eq!(
            parse_id("me@example.com/INBOX/Sub/3/9"),
            Some(("me@example.com".into(), "INBOX/Sub".into(), 3, 9))
        );
        assert_eq!(parse_id("nonsense"), None);
    }

    #[test]
    fn control_characters_in_a_subject_do_not_reach_a_terminal() {
        assert_eq!(clean("a\u{1b}[31mb\r\nc"), "a [31mb  c");
    }
}
