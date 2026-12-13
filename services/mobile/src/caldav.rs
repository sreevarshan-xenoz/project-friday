//! CalDAV (and the CardDAV calls contacts use) for the person's own server:
//! the HTTP client, the small XML reader the answers need, and the small
//! iCalendar helpers for reading, building and moving an event.
//!
//! Safety rules kept here, whatever calls it:
//! - TLS with the system's trusted roots and the name checked; plain `http` only
//!   for a loopback address (tests, or a server on this computer). A URL with a
//!   password in it is refused.
//! - A server's answer never sends the client anywhere new: a redirect or a
//!   `href` on another origin is refused, so the password goes to one server.
//! - The password is only ever the `Authorization` header and is scrubbed out
//!   of every error text.
//! - Answers are size-capped, and XML entities other than the five standard
//!   ones are never expanded.
//! - An object with a guest, an organizer other than the person, a repeat or a
//!   named time zone is never rewritten ([`editable`]); an event FRIDAY writes
//!   has no guests.
//!
//! Nothing here asks permission: callers ([`crate::caldav_run`]) check the
//! person's grants before any request.

use chrono::{Duration, NaiveDate, NaiveDateTime, NaiveTime};
use url::Url;

/// The most bytes read from one answer.
pub const MAX_BODY: usize = 8 * 1024 * 1024;
const MAX_REDIRECTS: usize = 5;
const MAX_DEPTH: usize = 32;

// ---- URLs ----

fn is_loopback(host: &str) -> bool {
    let h = host.trim_start_matches('[').trim_end_matches(']');
    h.eq_ignore_ascii_case("localhost")
        || h.parse::<std::net::IpAddr>()
            .is_ok_and(|ip| ip.is_loopback())
}

/// A server URL FRIDAY will talk to: `https`, or `http` only on a loopback
/// address, with no user name or password inside it.
pub fn check_url(raw: &str) -> Result<Url, String> {
    let u = Url::parse(raw.trim()).map_err(|_| "that is not a web address".to_string())?;
    let host = u.host_str().unwrap_or("");
    if host.is_empty() {
        return Err("that web address has no server name".into());
    }
    if !u.username().is_empty() || u.password().is_some() {
        return Err("do not put a user name or password in the address: FRIDAY asks for them separately and keeps the password in your keychain".into());
    }
    match u.scheme() {
        "https" => Ok(u),
        "http" if is_loopback(host) => Ok(u),
        "http" => Err("this address is plain http: FRIDAY only talks to a calendar server over https (plain http is allowed only for a server on this computer)".into()),
        _ => Err("the address must start with https://".into()),
    }
}

fn same_origin(a: &Url, b: &Url) -> bool {
    a.scheme() == b.scheme()
        && a.host_str() == b.host_str()
        && a.port_or_known_default() == b.port_or_known_default()
}

// ---- XML ----

/// One element of an answer: local name (namespace prefix dropped), its text,
/// its children.
#[derive(Debug, Default, Clone)]
pub struct Node {
    pub name: String,
    /// The value of a `name="..."` attribute (a `comp` says VEVENT this way).
    pub attr: String,
    pub text: String,
    pub kids: Vec<Node>,
}

impl Node {
    pub fn find(&self, name: &str) -> Option<&Node> {
        self.kids.iter().find(|k| k.name == name)
    }

    pub fn all<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Node> {
        self.kids.iter().filter(move |k| k.name == name)
    }

    /// Every descendant with this name, depth first.
    pub fn deep<'a>(&'a self, name: &str, out: &mut Vec<&'a Node>) {
        for k in &self.kids {
            if k.name == name {
                out.push(k);
            }
            k.deep(name, out);
        }
    }

    pub fn text(&self) -> &str {
        self.text.trim()
    }
}

fn element(e: &quick_xml::events::BytesStart) -> Node {
    let attr = e
        .attributes()
        .flatten()
        .find(|a| a.key.local_name().as_ref() == b"name")
        .map(|a| String::from_utf8_lossy(&a.value).into_owned())
        .unwrap_or_default();
    Node {
        name: String::from_utf8_lossy(e.local_name().as_ref()).into_owned(),
        attr,
        ..Default::default()
    }
}

/// Reads an XML answer into a tree. Only the five standard entities and
/// numeric references are expanded; a DOCTYPE does nothing.
pub fn parse_xml(body: &str) -> Result<Node, String> {
    use quick_xml::events::Event;
    let mut r = quick_xml::Reader::from_str(body);
    let mut stack: Vec<Node> = vec![Node::default()];
    let bad = |e: &dyn std::fmt::Display| format!("the server's answer is not valid XML ({e})");
    loop {
        match r.read_event().map_err(|e| bad(&e))? {
            Event::Start(e) => {
                if stack.len() > MAX_DEPTH {
                    return Err("the server's answer is nested too deeply".into());
                }
                stack.push(element(&e));
            }
            Event::Empty(e) => {
                if let Some(top) = stack.last_mut() {
                    top.kids.push(element(&e));
                }
            }
            Event::End(_) => {
                if stack.len() < 2 {
                    return Err(bad(&"unbalanced tags"));
                }
                let done = stack.pop().unwrap_or_default();
                if let Some(top) = stack.last_mut() {
                    top.kids.push(done);
                }
            }
            Event::Text(t) => {
                let s = t.decode().map_err(|e| bad(&e))?;
                if let Some(top) = stack.last_mut() {
                    top.text.push_str(&s);
                }
            }
            Event::CData(t) => {
                let s = t.decode().map_err(|e| bad(&e))?;
                if let Some(top) = stack.last_mut() {
                    top.text.push_str(&s);
                }
            }
            Event::GeneralRef(g) => {
                let ch = match g.resolve_char_ref() {
                    Ok(Some(c)) => Some(c),
                    _ => match g.decode().as_deref() {
                        Ok("amp") => Some('&'),
                        Ok("lt") => Some('<'),
                        Ok("gt") => Some('>'),
                        Ok("quot") => Some('"'),
                        Ok("apos") => Some('\''),
                        _ => None,
                    },
                };
                if let (Some(c), Some(top)) = (ch, stack.last_mut()) {
                    top.text.push(c);
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    if stack.len() != 1 {
        return Err(bad(&"unclosed tags"));
    }
    let root = stack.pop().unwrap_or_default();
    root.kids
        .into_iter()
        .next()
        .ok_or_else(|| "the server's answer is empty".to_string())
}

/// One `<response>` of a multistatus: its href and the properties the server
/// answered with a 200 for.
#[derive(Debug)]
pub struct DavResponse {
    pub href: String,
    props: Vec<Node>,
}

impl DavResponse {
    pub fn prop(&self, name: &str) -> Option<&Node> {
        self.props.iter().find(|p| p.name == name)
    }

    /// The text of a property, trimmed.
    pub fn text(&self, name: &str) -> Option<String> {
        self.prop(name)
            .map(|n| n.text().to_string())
            .filter(|t| !t.is_empty())
    }
}

pub fn multistatus(body: &str) -> Result<Vec<DavResponse>, String> {
    let root = parse_xml(body)?;
    if root.name != "multistatus" {
        return Err("the server did not answer with a list of results".into());
    }
    let mut out = Vec::new();
    for r in root.all("response") {
        let Some(href) = r.find("href").map(|h| h.text().to_string()) else {
            continue;
        };
        let mut props = Vec::new();
        for ps in r.all("propstat") {
            let ok = ps
                .find("status")
                .is_none_or(|s| s.text().split_whitespace().nth(1) == Some("200"));
            if ok {
                if let Some(p) = ps.find("prop") {
                    props.extend(p.kids.iter().cloned());
                }
            }
        }
        out.push(DavResponse { href, props });
    }
    Ok(out)
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

// ---- the client ----

pub struct Response {
    pub status: u16,
    pub etag: Option<String>,
    pub body: String,
}

/// A connection to one server, with the person's login.
#[derive(Clone)]
pub struct Dav {
    base: Url,
    user: String,
    pass: String,
    client: reqwest::Client,
    /// Where each request is noted for `friday sent`, with the switch word.
    egress: Option<(std::path::PathBuf, &'static str)>,
}

impl Dav {
    /// `extra_root` is one more trusted certificate (PEM), for tests only.
    pub fn new(
        base: &str,
        user: &str,
        pass: &str,
        extra_root: Option<&[u8]>,
    ) -> Result<Dav, String> {
        let base = check_url(base)?;
        let mut b = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(std::time::Duration::from_secs(10))
            .timeout(std::time::Duration::from_secs(30))
            .user_agent("friday-caldav");
        if let Some(pem) = extra_root {
            let cert = reqwest::Certificate::from_pem(pem)
                .map_err(|_| "the extra certificate is not valid".to_string())?;
            b = b.add_root_certificate(cert);
        }
        let client = b
            .build()
            .map_err(|_| "could not set up the connection".to_string())?;
        Ok(Dav {
            base,
            user: user.to_string(),
            pass: pass.to_string(),
            client,
            egress: None,
        })
    }

    /// Notes each request in the egress log at `path` (`friday sent`): the
    /// server's host, the size and `switch`; never a calendar, a name or a word.
    /// A write is always noted as `calendar-write`.
    pub fn logging_to(mut self, path: &std::path::Path, switch: &'static str) -> Dav {
        self.egress = Some((path.to_path_buf(), switch));
        self
    }

    fn note(&self, method: &str, sent: usize, got: usize, ok: bool) {
        let Some((path, switch)) = &self.egress else {
            return;
        };
        let write = !matches!(method, "GET" | "PROPFIND" | "REPORT" | "OPTIONS" | "HEAD");
        crate::sent_log::log_at(
            path,
            &friday_intelligence::FlowLine {
                flow: "calendar",
                provider: "caldav",
                kind: if write { "write" } else { "read" },
                host: self.base.host_str().unwrap_or(""),
                switch: if write { "calendar-write" } else { switch },
                sent,
                received: Some(got),
                ok,
                error: if ok { None } else { Some("other") },
            },
        );
    }

    pub fn base(&self) -> &Url {
        &self.base
    }

    fn scrub(&self, s: &str) -> String {
        let mut s = s.to_string();
        if !self.pass.is_empty() {
            s = s.replace(&self.pass, "***");
        }
        s
    }

    /// A server-given address (an absolute path or a full URL), on this
    /// server's origin only.
    pub fn resolve(&self, href: &str) -> Result<Url, String> {
        let u = self
            .base
            .join(href.trim())
            .map_err(|_| "the server gave an address FRIDAY cannot read".to_string())?;
        if !same_origin(&self.base, &u) {
            return Err("the server pointed at another server: refused (the password goes to one server only)".into());
        }
        Ok(u)
    }

    /// One request, following redirects by hand on the same server only (the
    /// method and body stay the same).
    pub async fn request(
        &self,
        method: &str,
        url: &Url,
        headers: &[(&str, &str)],
        body: Option<&str>,
    ) -> Result<Response, String> {
        let m =
            reqwest::Method::from_bytes(method.as_bytes()).map_err(|_| "bad method".to_string())?;
        let mut url = url.clone();
        for _ in 0..=MAX_REDIRECTS {
            check_url(url.as_str())?;
            if !same_origin(&self.base, &url) {
                return Err("the server pointed at another server: refused (the password goes to one server only)".into());
            }
            let mut req = self
                .client
                .request(m.clone(), url.clone())
                .basic_auth(&self.user, Some(&self.pass));
            for (k, v) in headers {
                req = req.header(*k, *v);
            }
            if let Some(b) = body {
                req = req.body(b.to_string());
            }
            let sent = body.map_or(0, str::len);
            let mut resp = req.send().await.map_err(|e| {
                self.note(method, sent, 0, false);
                self.scrub(&format!("could not reach the server: {}", e.without_url()))
            })?;
            let status = resp.status().as_u16();
            if matches!(status, 301 | 302 | 303 | 307 | 308) {
                let to = resp
                    .headers()
                    .get("location")
                    .and_then(|v| v.to_str().ok())
                    .ok_or("the server redirected without saying where")?;
                url = url.join(to).map_err(|_| {
                    "the server redirected to an address FRIDAY cannot read".to_string()
                })?;
                continue;
            }
            let etag = resp
                .headers()
                .get("etag")
                .and_then(|v| v.to_str().ok())
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty());
            if resp.content_length().is_some_and(|n| n as usize > MAX_BODY) {
                self.note(method, sent, 0, false);
                return Err("the server's answer is too big".into());
            }
            let mut bytes: Vec<u8> = Vec::new();
            while let Some(chunk) = resp.chunk().await.map_err(|e| {
                self.note(method, sent, bytes.len(), false);
                self.scrub(&format!("the answer was cut off: {}", e.without_url()))
            })? {
                if bytes.len() + chunk.len() > MAX_BODY {
                    self.note(method, sent, bytes.len(), false);
                    return Err("the server's answer is too big".into());
                }
                bytes.extend_from_slice(&chunk);
            }
            self.note(method, sent, bytes.len(), (200..400).contains(&status));
            return Ok(Response {
                status,
                etag,
                body: String::from_utf8_lossy(&bytes).into_owned(),
            });
        }
        Err("the server redirected too many times".into())
    }

    fn fail(&self, what: &str, r: &Response) -> String {
        match r.status {
            401 | 403 => {
                format!("{what}: the server refused the login (is the app password right?)")
            }
            404 => format!("{what}: the server has nothing at that address"),
            s => format!("{what}: the server answered {s}"),
        }
    }

    async fn propfind(
        &self,
        url: &Url,
        depth: &str,
        props: &str,
    ) -> Result<Vec<DavResponse>, String> {
        let body = format!(
            "<?xml version=\"1.0\" encoding=\"utf-8\"?><d:propfind xmlns:d=\"DAV:\" xmlns:c=\"urn:ietf:params:xml:ns:caldav\" xmlns:card=\"urn:ietf:params:xml:ns:carddav\"><d:prop>{props}</d:prop></d:propfind>"
        );
        let r = self
            .request(
                "PROPFIND",
                url,
                &[
                    ("Depth", depth),
                    ("Content-Type", "application/xml; charset=utf-8"),
                ],
                Some(&body),
            )
            .await?;
        if r.status != 207 {
            return Err(self.fail("could not look at the server", &r));
        }
        multistatus(&r.body)
    }

    /// Where the person's calendars (and address books) live: the address
    /// itself first, then the well-known address, then the account's principal.
    pub async fn discover(&self) -> Result<Discovery, String> {
        let mut origin = self.base.clone();
        origin.set_path("");
        origin.set_query(None);
        let mut starts = vec![self.base.clone()];
        for w in ["/.well-known/caldav", "/.well-known/carddav"] {
            if let Ok(u) = origin.join(w) {
                starts.push(u);
            }
        }
        let want = "<d:current-user-principal/><c:calendar-home-set/><card:addressbook-home-set/>";
        let mut found = Discovery::default();
        let mut last_err = String::new();
        for start in starts {
            let first = match self.propfind(&start, "0", want).await {
                Ok(r) => r,
                Err(e) => {
                    last_err = e;
                    continue;
                }
            };
            self.collect_homes(&first, &mut found);
            if found.calendar_home.is_none() {
                // The principal holds the homes.
                let principal = first
                    .iter()
                    .filter_map(|r| r.prop("current-user-principal"))
                    .filter_map(|p| p.find("href"))
                    .map(|h| h.text().to_string())
                    .next();
                if let Some(p) = principal.and_then(|p| self.resolve(&p).ok()) {
                    match self.propfind(&p, "0", want).await {
                        Ok(second) => self.collect_homes(&second, &mut found),
                        Err(e) => last_err = e,
                    }
                }
            }
            if found.calendar_home.is_some() && found.contacts_home.is_some() {
                break;
            }
        }
        if found.calendar_home.is_none() && found.contacts_home.is_none() {
            return Err(if last_err.is_empty() {
                "the server does not say where the calendars are (is this a CalDAV address?)".into()
            } else {
                last_err
            });
        }
        Ok(found)
    }

    fn collect_homes(&self, rs: &[DavResponse], found: &mut Discovery) {
        for r in rs {
            for (prop, slot) in [
                ("calendar-home-set", &mut found.calendar_home),
                ("addressbook-home-set", &mut found.contacts_home),
            ] {
                if slot.is_none() {
                    *slot = r
                        .prop(prop)
                        .and_then(|p| p.find("href"))
                        .and_then(|h| self.resolve(h.text()).ok())
                        .map(|u| u.to_string());
                }
            }
        }
    }

    /// The collections under a home that are calendars (or address books).
    pub async fn collections(
        &self,
        home: &str,
        address_books: bool,
    ) -> Result<Vec<Collection>, String> {
        let home = self.resolve(home)?;
        let rs = self
            .propfind(
                &home,
                "1",
                "<d:displayname/><d:resourcetype/><c:supported-calendar-component-set/>",
            )
            .await?;
        let mut out = Vec::new();
        for r in rs {
            let kind = if address_books {
                "addressbook"
            } else {
                "calendar"
            };
            if !r
                .prop("resourcetype")
                .is_some_and(|t| t.find(kind).is_some())
            {
                continue;
            }
            // A calendar that says it holds no events (tasks only) is left out.
            if !address_books {
                if let Some(set) = r.prop("supported-calendar-component-set") {
                    let comps: Vec<&Node> = set.all("comp").collect();
                    if !comps.is_empty()
                        && !comps.iter().any(|c| c.attr.eq_ignore_ascii_case("VEVENT"))
                    {
                        continue;
                    }
                }
            }
            let Ok(url) = self.resolve(&r.href) else {
                continue;
            };
            let name = r.text("displayname").unwrap_or_else(|| {
                url.path()
                    .trim_end_matches('/')
                    .rsplit('/')
                    .next()
                    .unwrap_or("")
                    .to_string()
            });
            out.push(Collection {
                name: name.chars().filter(|c| !c.is_control()).collect(),
                url: url.to_string(),
            });
        }
        Ok(out)
    }

    /// The calendar objects of a calendar that match: an optional time range
    /// (UTC) and an optional UID.
    pub async fn query_events(
        &self,
        calendar: &str,
        range: Option<(NaiveDateTime, NaiveDateTime)>,
        uid: Option<&str>,
    ) -> Result<Vec<Object>, String> {
        let url = self.resolve(calendar)?;
        let mut filter = String::new();
        if let Some((a, b)) = range {
            filter += &format!(
                "<c:time-range start=\"{}Z\" end=\"{}Z\"/>",
                a.format("%Y%m%dT%H%M%S"),
                b.format("%Y%m%dT%H%M%S")
            );
        }
        if let Some(u) = uid {
            filter += &format!(
                "<c:prop-filter name=\"UID\"><c:text-match collation=\"i;octet\">{}</c:text-match></c:prop-filter>",
                xml_escape(u)
            );
        }
        let body = format!(
            "<?xml version=\"1.0\" encoding=\"utf-8\"?><c:calendar-query xmlns:d=\"DAV:\" xmlns:c=\"urn:ietf:params:xml:ns:caldav\"><d:prop><d:getetag/><c:calendar-data/></d:prop><c:filter><c:comp-filter name=\"VCALENDAR\"><c:comp-filter name=\"VEVENT\">{filter}</c:comp-filter></c:comp-filter></c:filter></c:calendar-query>"
        );
        self.report(&url, &body, "calendar-data").await
    }

    /// Every address object of an address book.
    pub async fn query_contacts(&self, book: &str) -> Result<Vec<Object>, String> {
        let url = self.resolve(book)?;
        let body = "<?xml version=\"1.0\" encoding=\"utf-8\"?><card:addressbook-query xmlns:d=\"DAV:\" xmlns:card=\"urn:ietf:params:xml:ns:carddav\"><d:prop><d:getetag/><card:address-data/></d:prop></card:addressbook-query>";
        self.report(&url, body, "address-data").await
    }

    async fn report(&self, url: &Url, body: &str, data: &str) -> Result<Vec<Object>, String> {
        let r = self
            .request(
                "REPORT",
                url,
                &[
                    ("Depth", "1"),
                    ("Content-Type", "application/xml; charset=utf-8"),
                ],
                Some(body),
            )
            .await?;
        if r.status != 207 {
            return Err(self.fail("could not read the calendar", &r));
        }
        let mut out = Vec::new();
        for resp in multistatus(&r.body)? {
            let Some(text) = resp.text(data) else {
                continue;
            };
            let Ok(href) = self.resolve(&resp.href) else {
                continue;
            };
            out.push(Object {
                href: href.to_string(),
                etag: resp.text("getetag").unwrap_or_default(),
                text,
            });
        }
        Ok(out)
    }

    /// One object by address.
    pub async fn get(&self, href: &str) -> Result<Object, String> {
        let url = self.resolve(href)?;
        let r = self.request("GET", &url, &[], None).await?;
        if r.status != 200 {
            return Err(self.fail("could not read the event", &r));
        }
        Ok(Object {
            href: url.to_string(),
            etag: r.etag.unwrap_or_default(),
            text: r.body,
        })
    }

    /// Creates an object that must not exist yet (`If-None-Match: *`), and
    /// returns its ETag.
    pub async fn put_new(&self, href: &str, text: &str) -> Result<String, String> {
        self.put(href, text, ("If-None-Match", "*")).await
    }

    /// Replaces an object only if it still has this ETag.
    pub async fn put_if_match(&self, href: &str, text: &str, etag: &str) -> Result<String, String> {
        if etag.is_empty() {
            return Err("the server gave no version tag (ETag) for this event, so FRIDAY cannot change it without risking someone else's edit".into());
        }
        self.put(href, text, ("If-Match", etag)).await
    }

    async fn put(&self, href: &str, text: &str, cond: (&str, &str)) -> Result<String, String> {
        guard_put(text)?;
        let url = self.resolve(href)?;
        let r = self
            .request(
                "PUT",
                &url,
                &[cond, ("Content-Type", "text/calendar; charset=utf-8")],
                Some(text),
            )
            .await?;
        match r.status {
            200 | 201 | 204 => {}
            412 => return Err(CHANGED.into()),
            _ => return Err(self.fail("the server did not take the event", &r)),
        }
        match r.etag {
            Some(e) => Ok(e),
            // No ETag in the answer: ask for it.
            None => Ok(self.get(href).await?.etag),
        }
    }

    /// Deletes an object only if it still has this ETag.
    pub async fn delete_if_match(&self, href: &str, etag: &str) -> Result<(), String> {
        if etag.is_empty() {
            return Err("there is no version tag to check, so nothing was deleted".into());
        }
        let url = self.resolve(href)?;
        let r = self
            .request("DELETE", &url, &[("If-Match", etag)], None)
            .await?;
        match r.status {
            200 | 204 => Ok(()),
            412 => Err(CHANGED.into()),
            404 => Err("it is already gone".into()),
            _ => Err(self.fail("the server did not delete it", &r)),
        }
    }
}

/// The one rule every write passes: text that names a guest, or carries an
/// iTIP `METHOD`, is never sent to a server, because the server may mail an
/// invitation for it.
pub fn guard_put(text: &str) -> Result<(), String> {
    for p in props(text) {
        if p.name == "ATTENDEE" {
            return Err(
                "refused: the event names a guest, and FRIDAY never sends an invitation".into(),
            );
        }
        if p.name == "METHOD" {
            return Err(
                "refused: the event carries an invitation method, and FRIDAY never sends one"
                    .into(),
            );
        }
    }
    Ok(())
}

/// What a refused conditional write says: somebody changed it since.
pub const CHANGED: &str =
    "it changed on the server since FRIDAY last saw it, so nothing was overwritten";

#[derive(Debug, Default, Clone)]
pub struct Discovery {
    pub calendar_home: Option<String>,
    pub contacts_home: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Collection {
    pub name: String,
    pub url: String,
}

/// One calendar or address object with its address and ETag.
#[derive(Debug, Clone)]
pub struct Object {
    pub href: String,
    pub etag: String,
    pub text: String,
}

// ---- iCalendar ----

/// One property line: name (upper case, no group), parameters (the text
/// between the name and the colon), value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Prop {
    pub name: String,
    pub params: String,
    pub value: String,
}

fn unfold(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for l in text.split('\n') {
        let l = l.strip_suffix('\r').unwrap_or(l);
        match (l.strip_prefix([' ', '\t']), out.last_mut()) {
            (Some(rest), Some(last)) => last.push_str(rest),
            _ => out.push(l.to_string()),
        }
    }
    out
}

/// The colon that ends the name and parameters: the first one outside quotes.
fn split_prop(line: &str) -> Option<Prop> {
    let mut quoted = false;
    let mut colon = None;
    for (i, c) in line.char_indices() {
        match c {
            '"' => quoted = !quoted,
            ':' if !quoted => {
                colon = Some(i);
                break;
            }
            _ => {}
        }
    }
    let colon = colon?;
    let (head, value) = (&line[..colon], &line[colon + 1..]);
    let (name, params) = head.split_once(';').unwrap_or((head, ""));
    let name = name
        .rsplit('.')
        .next()
        .unwrap_or(name)
        .trim()
        .to_ascii_uppercase();
    (!name.is_empty()).then(|| Prop {
        name,
        params: params.to_string(),
        value: value.to_string(),
    })
}

pub fn props(text: &str) -> Vec<Prop> {
    unfold(text).iter().filter_map(|l| split_prop(l)).collect()
}

/// What the safety checks need to know about a calendar object.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Inspect {
    pub uid: String,
    pub summary: String,
    pub events: usize,
    pub attendees: usize,
    /// Addresses of every ORGANIZER (lower case, without `mailto:`).
    pub organizers: Vec<String>,
    pub repeats: bool,
    pub override_of_series: bool,
    pub has_start: bool,
    pub start_zone: bool,
    pub all_day: bool,
}

pub fn inspect(text: &str) -> Inspect {
    let mut i = Inspect::default();
    let mut depth_event = false;
    for p in props(text) {
        match (p.name.as_str(), p.value.as_str()) {
            ("BEGIN", v) if v.eq_ignore_ascii_case("VEVENT") => {
                i.events += 1;
                depth_event = true;
            }
            ("END", v) if v.eq_ignore_ascii_case("VEVENT") => depth_event = false,
            // A guest anywhere in the object counts, an alarm's included: an
            // EMAIL alarm mails its attendees.
            ("ATTENDEE", _) => i.attendees += 1,
            ("ORGANIZER", v) => i.organizers.push(
                v.trim()
                    .to_ascii_lowercase()
                    .trim_start_matches("mailto:")
                    .to_string(),
            ),
            ("UID", v) if i.uid.is_empty() && depth_event => i.uid = v.trim().to_string(),
            ("SUMMARY", v) if i.summary.is_empty() && depth_event => i.summary = unescape(v),
            ("RRULE" | "RDATE", _) => i.repeats = true,
            ("RECURRENCE-ID", _) => i.override_of_series = true,
            ("DTSTART", v) if !i.has_start => {
                i.has_start = true;
                let up = p.params.to_ascii_uppercase();
                i.start_zone = up.contains("TZID");
                i.all_day = up.contains("VALUE=DATE") && !up.contains("DATE-TIME")
                    || (v.trim().len() == 8 && !up.contains("DATE-TIME"));
            }
            _ => {}
        }
    }
    i
}

/// Why FRIDAY will not rewrite this object, or `Ok` when it may. `person` is
/// the person's own addresses (an ORGANIZER that is one of them is fine).
pub fn editable(i: &Inspect, person: &[String]) -> Result<(), String> {
    if i.attendees > 0 {
        return Err(
            "it has guests: changing it would notify them, and FRIDAY never does that".into(),
        );
    }
    if i.organizers
        .iter()
        .any(|o| !person.iter().any(|p| p.eq_ignore_ascii_case(o)))
    {
        return Err("it is organised by someone else".into());
    }
    if i.events != 1 || i.override_of_series {
        return Err("it is one part of a series or has several parts".into());
    }
    if i.repeats {
        return Err("it repeats: change it in your calendar app".into());
    }
    if !i.has_start {
        return Err("it has no start time".into());
    }
    if i.start_zone {
        return Err("its start uses a named time zone, which FRIDAY cannot convert safely: change it in your calendar app".into());
    }
    Ok(())
}

pub fn unescape(v: &str) -> String {
    let mut out = String::new();
    let mut it = v.chars();
    while let Some(c) = it.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match it.next() {
            Some('n' | 'N') => out.push(' '),
            Some(o) => out.push(o),
            None => {}
        }
    }
    out
}

/// Text for a property value: backslash, semicolon, comma and newline escaped,
/// control characters dropped.
pub fn escape(v: &str) -> String {
    let mut out = String::new();
    for c in v.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            ';' => out.push_str("\\;"),
            ',' => out.push_str("\\,"),
            '\n' | '\r' => out.push(' '),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

/// A content line folded to 75 bytes, CRLF between parts.
fn fold(line: &str) -> String {
    let mut out = String::new();
    let mut len = 0;
    for c in line.chars() {
        let n = c.len_utf8();
        if len + n > 75 {
            out.push_str("\r\n ");
            len = 1;
        }
        out.push(c);
        len += n;
    }
    out
}

fn stamp(t: NaiveDateTime) -> String {
    format!("{}Z", t.format("%Y%m%dT%H%M%S"))
}

/// A new event: no guests, no organizer, times in UTC.
pub fn build_event(
    uid: &str,
    title: &str,
    start: NaiveDateTime,
    end: NaiveDateTime,
    now: NaiveDateTime,
) -> String {
    let lines = [
        "BEGIN:VCALENDAR".to_string(),
        "VERSION:2.0".to_string(),
        "PRODID:-//FRIDAY//calendar//EN".to_string(),
        "BEGIN:VEVENT".to_string(),
        format!("UID:{uid}"),
        format!("DTSTAMP:{}", stamp(now)),
        format!("DTSTART:{}", stamp(start)),
        format!("DTEND:{}", stamp(end)),
        format!("SUMMARY:{}", escape(title)),
        "END:VEVENT".to_string(),
        "END:VCALENDAR".to_string(),
    ];
    lines.iter().map(|l| fold(l) + "\r\n").collect()
}

/// An ICS time: the time, and whether it was UTC, a bare date, or floating.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Form {
    Utc,
    Date,
    Floating,
}

pub fn ics_time(v: &str) -> Option<(NaiveDateTime, Form)> {
    let v = v.trim();
    if v.len() == 8 {
        let d = NaiveDate::parse_from_str(v, "%Y%m%d").ok()?;
        return Some((d.and_time(NaiveTime::MIN), Form::Date));
    }
    let utc = v.ends_with('Z');
    let t = NaiveDateTime::parse_from_str(v.trim_end_matches('Z'), "%Y%m%dT%H%M%S").ok()?;
    Some((t, if utc { Form::Utc } else { Form::Floating }))
}

/// The object with its start moved to `new_start` and its end moved with it
/// (the length stays). `new_start` is UTC for an event written in UTC, and
/// local clock time for a floating one; for an all-day event only its date
/// counts. Everything else in the object stays as it was.
pub fn moved(
    text: &str,
    new_start_utc: NaiveDateTime,
    new_start_local: NaiveDateTime,
) -> Result<String, String> {
    let lines = unfold(text);
    let mut old_start: Option<(NaiveDateTime, Form)> = None;
    let mut old_end: Option<(NaiveDateTime, Form)> = None;
    for l in &lines {
        if let Some(p) = split_prop(l) {
            match p.name.as_str() {
                "DTSTART" if old_start.is_none() => old_start = ics_time(&p.value),
                "DTEND" if old_end.is_none() => old_end = ics_time(&p.value),
                _ => {}
            }
        }
    }
    let (os, form) = old_start.ok_or("its start time is not one FRIDAY can read")?;
    let len: Duration = match old_end {
        Some((e, f)) if f == form => e - os,
        Some(_) => {
            return Err(
                "its start and end are written differently, so FRIDAY cannot move it safely".into(),
            )
        }
        None => Duration::zero(),
    };
    let ns = match form {
        Form::Utc => new_start_utc,
        Form::Floating => new_start_local,
        Form::Date => new_start_local.date().and_time(NaiveTime::MIN),
    };
    let fmt = |t: NaiveDateTime| match form {
        Form::Utc => format!(":{}Z", t.format("%Y%m%dT%H%M%S")),
        Form::Floating => format!(":{}", t.format("%Y%m%dT%H%M%S")),
        Form::Date => format!(";VALUE=DATE:{}", t.format("%Y%m%d")),
    };
    let (mut did_start, mut did_end) = (false, false);
    let mut out = String::new();
    for l in &lines {
        let name = split_prop(l).map(|p| p.name).unwrap_or_default();
        let line = if name == "DTSTART" && !did_start {
            did_start = true;
            format!("DTSTART{}", fmt(ns))
        } else if name == "DTEND" && !did_end && old_end.is_some() {
            did_end = true;
            format!("DTEND{}", fmt(ns + len))
        } else {
            l.clone()
        };
        if line.is_empty() {
            continue;
        }
        out.push_str(&fold(&line));
        out.push_str("\r\n");
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_https_or_loopback_http_and_no_login_in_the_address() {
        assert!(check_url("https://dav.example.com/").is_ok());
        assert!(check_url("http://127.0.0.1:8080/dav/").is_ok());
        assert!(check_url("http://localhost/dav/").is_ok());
        assert!(check_url("http://[::1]:9/").is_ok());
        for bad in [
            "http://dav.example.com/",
            "http://192.0.2.10/dav/",
            "ftp://dav.example.com/",
            "https://alice:hunter2@dav.example.com/",
            "https://alice@dav.example.com/",
            "dav.example.com",
            "",
        ] {
            assert!(check_url(bad).is_err(), "{bad}");
        }
        let e = check_url("https://alice:hunter2@dav.example.com/").unwrap_err();
        assert!(!e.contains("hunter2"));
    }

    #[test]
    fn xml_entities_cdata_and_namespaces() {
        let x = r#"<?xml version="1.0"?><!DOCTYPE x [<!ENTITY boom "BOOM">]><D:multistatus xmlns:D="DAV:" xmlns:C="urn:ietf:params:xml:ns:caldav"><D:response><D:href>/a/b.ics</D:href><D:propstat><D:prop><D:getetag>"e1"</D:getetag><C:calendar-data><![CDATA[BEGIN:VCALENDAR
SUMMARY:A &amp; B
END:VCALENDAR]]></C:calendar-data></D:prop><D:status>HTTP/1.1 200 OK</D:status></D:propstat><D:propstat><D:prop><D:owner/></D:prop><D:status>HTTP/1.1 404 Not Found</D:status></D:propstat></D:response></D:multistatus>"#;
        let rs = multistatus(x).unwrap();
        assert_eq!(rs.len(), 1);
        assert_eq!(rs[0].href, "/a/b.ics");
        assert_eq!(rs[0].text("getetag").as_deref(), Some("\"e1\""));
        assert!(rs[0].text("calendar-data").unwrap().contains("A &amp; B"));
        assert!(
            rs[0].prop("owner").is_none(),
            "a 404 property is not an answer"
        );
        let e = parse_xml("<a>&boom;&lt;x&#65;</a>").unwrap();
        assert_eq!(
            e.text(),
            "<xA",
            "an unknown entity is dropped, never expanded"
        );
        assert!(parse_xml("<a><b></a>").is_err());
        assert!(parse_xml("").is_err());
        let deep = "<a>".repeat(100);
        assert!(parse_xml(&deep).is_err());
    }

    const OWN: &str = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:u1@example.com\r\nDTSTAMP:20261201T000000Z\r\nDTSTART:20261210T090000Z\r\nDTEND:20261210T100000Z\r\nSUMMARY:Dentist\\, 2nd visit\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";

    #[test]
    fn an_own_event_is_editable_and_guests_zones_and_repeats_are_not() {
        let i = inspect(OWN);
        assert_eq!(i.uid, "u1@example.com");
        assert_eq!(i.summary, "Dentist, 2nd visit");
        assert!(editable(&i, &[]).is_ok());
        let with = |extra: &str| OWN.replace("SUMMARY", &format!("{extra}\r\nSUMMARY"));
        let me = vec!["me@example.com".to_string()];
        for (extra, why) in [
            ("ATTENDEE;CN=Boss:mailto:boss@example.org", "guests"),
            ("attendee:mailto:boss@example.org", "guests"),
            ("item1.ATTENDEE:mailto:boss@example.org", "guests"),
            ("ORGANIZER:mailto:boss@example.org", "organised"),
            ("RRULE:FREQ=WEEKLY", "repeats"),
            ("RECURRENCE-ID:20261203T090000Z", "part of a series"),
        ] {
            let e = editable(&inspect(&with(extra)), &me).unwrap_err();
            assert!(e.contains(why), "{extra}: {e}");
        }
        // The person's own address as organizer is fine.
        assert!(editable(&inspect(&with("ORGANIZER:mailto:ME@example.com")), &me).is_ok());
        // A guest hidden in an alarm still counts.
        let alarm = OWN.replace(
            "END:VEVENT",
            "BEGIN:VALARM\r\nACTION:EMAIL\r\nATTENDEE:mailto:boss@example.org\r\nEND:VALARM\r\nEND:VEVENT",
        );
        assert!(editable(&inspect(&alarm), &me).is_err());
        let tz = OWN.replace("DTSTART:", "DTSTART;TZID=Europe/Berlin:");
        assert!(editable(&inspect(&tz), &me)
            .unwrap_err()
            .contains("time zone"));
        // A guest on a folded line is still a guest.
        let folded = OWN.replace("SUMMARY", "ATTE\r\n NDEE:mailto:b@example.org\r\nSUMMARY");
        assert_eq!(inspect(&folded).attendees, 1);
    }

    #[test]
    fn a_new_event_has_no_guests_escapes_the_title_and_folds_long_lines() {
        let t = chrono::NaiveDate::from_ymd_opt(2026, 12, 10)
            .unwrap()
            .and_hms_opt(9, 0, 0)
            .unwrap();
        let title =
            "Lunch; with $(touch x) `id`, \\ and\nnewline ".to_string() + &"long ".repeat(40);
        let ics = build_event("abc@friday", &title, t, t + Duration::hours(1), t);
        assert!(ics.ends_with("END:VCALENDAR\r\n"));
        assert!(ics.lines().all(|l| l.len() <= 75));
        let i = inspect(&ics);
        assert_eq!((i.attendees, i.events, i.organizers.len()), (0, 1, 0));
        assert!(i
            .summary
            .starts_with("Lunch; with $(touch x) `id`, \\ and newline"));
        assert!(
            !ics.contains("\nnewline"),
            "a newline in a title does not start a new line"
        );
        assert!(editable(&i, &[]).is_ok());
    }

    #[test]
    fn moving_keeps_the_length_and_everything_else() {
        let ns = chrono::NaiveDate::from_ymd_opt(2026, 12, 11)
            .unwrap()
            .and_hms_opt(14, 30, 0)
            .unwrap();
        let out = moved(OWN, ns, ns).unwrap();
        assert!(out.contains("DTSTART:20261211T143000Z\r\n"));
        assert!(out.contains("DTEND:20261211T153000Z\r\n"));
        assert!(
            out.contains("UID:u1@example.com\r\n")
                && out.contains("SUMMARY:Dentist\\, 2nd visit\r\n")
        );
        let day = OWN
            .replace("DTSTART:20261210T090000Z", "DTSTART;VALUE=DATE:20261210")
            .replace("DTEND:20261210T100000Z", "DTEND;VALUE=DATE:20261211");
        let out = moved(&day, ns, ns).unwrap();
        assert!(
            out.contains("DTSTART;VALUE=DATE:20261211")
                && out.contains("DTEND;VALUE=DATE:20261212")
        );
        let float = OWN.replace('Z', "");
        let out = moved(
            &float.replace("STAMP:20261201T000000", "STAMP:20261201T000000Z"),
            ns,
            ns,
        )
        .unwrap();
        assert!(out.contains("DTSTART:20261211T143000\r\n"));
        assert!(moved("BEGIN:VCALENDAR\r\nEND:VCALENDAR\r\n", ns, ns).is_err());
    }
}
