//! Google Calendar (API v3) and Microsoft Graph (`/me/calendar`) as calendar
//! providers beside CalDAV (`docs/roadmap/integrations-2.md`, step 6): the
//! OAuth sign-in with the person's OWN client, the HTTP client, and the
//! mapping of each service's events into the one [`Ev`] the rest of FRIDAY
//! reads. Plain `reqwest`; no Google or Microsoft library, no hosted service,
//! no client id of FRIDAY's own.
//!
//! Safety rules kept here, whatever calls it:
//! - the sign-in is OAuth 2.0 authorization code with PKCE on a loopback
//!   redirect (`http://127.0.0.1:<random port>`), bound to loopback only, with
//!   the state checked, a request for the wrong host refused and a 5-minute
//!   limit; the access token lives in memory only and is refreshed when it
//!   expires; the refresh token, the client id and the client secret are only
//!   ever in the keyring;
//! - redirects are never followed, an address the service hands back (a paging
//!   link) on another origin is refused, so the token goes to one server;
//! - no token, code, secret or client id is ever in an error text: errors are
//!   fixed phrases plus a status number, and every text is scrubbed;
//! - every call is a line in the egress log (host, size, kind, never content);
//! - only the title, the time, the place, the id, a guest COUNT and the few
//!   flags the safety checks need are kept from an event: a description, an
//!   attendee's name or address and a link are never read into anything;
//! - what FRIDAY writes has no guests, never asks the service to notify anyone
//!   (`sendUpdates=none` on Google; Graph has no notify switch and an event
//!   without guests tells nobody) and is refused if it names one ([`guard`]).
//!
//! Nothing here asks permission: callers ([`crate::cal_cloud_run`] and
//! [`crate::caldav_run`]) check the person's grants, the switch, private mode
//! and panic before any request.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use base64::Engine;
use chrono::{DateTime, Local, NaiveDate, NaiveDateTime, NaiveTime, TimeZone};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use url::Url;

use crate::secrets::Keychain;

/// The sign-in must finish within this long.
pub const SIGN_IN_WAIT: Duration = Duration::from_secs(300);
const MAX_PAGES: usize = 20;
const MAX_STRAYS: usize = 20;
const MAX_ID: usize = 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Provider {
    Google,
    Microsoft,
}

impl Provider {
    pub const ALL: [Provider; 2] = [Provider::Google, Provider::Microsoft];

    /// What grants, accounts and undo records call the account: one per provider.
    pub fn name(self) -> &'static str {
        match self {
            Provider::Google => "google",
            Provider::Microsoft => "microsoft",
        }
    }

    pub fn parse(s: &str) -> Option<Provider> {
        Provider::ALL
            .into_iter()
            .find(|p| p.name().eq_ignore_ascii_case(s.trim()))
    }

    pub fn title(self) -> &'static str {
        match self {
            Provider::Google => "Google Calendar",
            Provider::Microsoft => "Microsoft calendar",
        }
    }

    /// The feature switch (off by default).
    pub fn switch(self) -> &'static str {
        match self {
            Provider::Google => "calendar-google",
            Provider::Microsoft => "calendar-microsoft",
        }
    }

    /// The name of one secret of this provider in the keyring.
    pub fn key(self, what: &str) -> String {
        format!("calendar-oauth:{}:{what}", self.name())
    }

    /// The egress log's provider name.
    fn egress_name(self) -> &'static str {
        match self {
            Provider::Google => "google-calendar",
            Provider::Microsoft => "microsoft-calendar",
        }
    }

    fn scope(self, write: bool) -> &'static str {
        match (self, write) {
            (Provider::Google, false) => "https://www.googleapis.com/auth/calendar.readonly",
            // calendar.events alone cannot list the calendars, so the read scope comes along.
            (Provider::Google, true) => {
                "https://www.googleapis.com/auth/calendar.readonly https://www.googleapis.com/auth/calendar.events"
            }
            (Provider::Microsoft, false) => "offline_access Calendars.Read",
            (Provider::Microsoft, true) => "offline_access Calendars.ReadWrite",
        }
    }

    pub fn token_env(self) -> &'static str {
        match self {
            Provider::Google => "FRIDAY_GOOGLE_TOKEN_URL",
            Provider::Microsoft => "FRIDAY_MICROSOFT_TOKEN_URL",
        }
    }

    pub fn api_env(self) -> &'static str {
        match self {
            Provider::Google => "FRIDAY_GOOGLE_CALENDAR_API",
            Provider::Microsoft => "FRIDAY_MICROSOFT_GRAPH_API",
        }
    }

    /// Where to take the app's access away in the person's own account.
    pub fn revoke_hint(self) -> &'static str {
        match self {
            Provider::Google => "To take the access away in your Google account too, open https://myaccount.google.com/permissions and remove the app you made. If you no longer want the OAuth client itself, delete it in your Google Cloud console.",
            Provider::Microsoft => "To take the access away in your Microsoft account too, open https://account.live.com/consent/Manage (personal accounts) or https://myapps.microsoft.com (work or school) and remove the app you made. If you no longer want the app registration itself, delete it in the Microsoft Entra admin center.",
        }
    }

    /// Where the person makes their own OAuth client.
    pub fn client_help(self) -> &'static str {
        match self {
            Provider::Google => "In the Google Cloud console make a project, turn on the Google Calendar API, set up the consent screen (add yourself as a test user), and make an OAuth client of the type \"Desktop app\". It gives you a client ID and a client secret (for a desktop app the secret is not really secret, but FRIDAY keeps it in your keyring anyway).",
            Provider::Microsoft => "In the Microsoft Entra admin center (App registrations) register an app that allows personal accounts or your organisation, add a \"Mobile and desktop applications\" platform with the redirect address http://127.0.0.1 (a port is ignored), allow public client flows, and add the delegated permission Calendars.Read (Calendars.ReadWrite for --write). It gives you an Application (client) ID; there is no secret.",
        }
    }
}

// ---- addresses ----

fn is_loopback_http(base: &str) -> bool {
    Url::parse(base).is_ok_and(|u| {
        u.scheme() == "http"
            && match u.host() {
                Some(url::Host::Domain(d)) => d == "localhost",
                Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
                Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
                None => false,
            }
    })
}

/// A test may point a provider at a fake on this machine and nowhere else:
/// the variable counts only when it is a plain-http loopback address, so a
/// stray one can never send a token anywhere.
fn loopback_override(var: &str, default: String) -> String {
    match std::env::var(var) {
        Ok(v) if is_loopback_http(v.trim().trim_end_matches('/')) => {
            v.trim().trim_end_matches('/').to_string()
        }
        _ => default,
    }
}

/// The two addresses FRIDAY contacts: the token endpoint and the API.
#[derive(Clone, Debug)]
pub struct Endpoints {
    pub token: String,
    pub api: String,
}

/// A Microsoft tenant: `common`, `organizations`, `consumers`, a domain or an id.
pub fn valid_tenant(t: &str) -> bool {
    !t.is_empty()
        && t.len() <= 100
        && t.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.')
}

pub fn endpoints(p: Provider, tenant: &str) -> Endpoints {
    let (token, api) = match p {
        Provider::Google => (
            "https://oauth2.googleapis.com/token".to_string(),
            "https://www.googleapis.com".to_string(),
        ),
        Provider::Microsoft => (
            format!("https://login.microsoftonline.com/{tenant}/oauth2/v2.0/token"),
            "https://graph.microsoft.com".to_string(),
        ),
    };
    Endpoints {
        token: loopback_override(p.token_env(), token),
        api: loopback_override(p.api_env(), api),
    }
}

fn same_origin(a: &Url, b: &Url) -> bool {
    a.scheme() == b.scheme()
        && a.host_str() == b.host_str()
        && a.port_or_known_default() == b.port_or_known_default()
}

/// The address the person opens to sign in. FRIDAY never contacts it.
pub fn auth_url(
    p: Provider,
    tenant: &str,
    client_id: &str,
    redirect: &str,
    write: bool,
    state: &str,
    challenge: &str,
) -> String {
    let base = match p {
        Provider::Google => "https://accounts.google.com/o/oauth2/v2/auth".to_string(),
        Provider::Microsoft => {
            format!("https://login.microsoftonline.com/{tenant}/oauth2/v2.0/authorize")
        }
    };
    let mut u = Url::parse(&base).expect("a fixed address");
    {
        let mut q = u.query_pairs_mut();
        q.append_pair("client_id", client_id)
            .append_pair("response_type", "code")
            .append_pair("redirect_uri", redirect)
            .append_pair("scope", p.scope(write))
            .append_pair("state", state)
            .append_pair("code_challenge", challenge)
            .append_pair("code_challenge_method", "S256");
        match p {
            Provider::Google => {
                // Without these Google may not give a refresh token.
                q.append_pair("access_type", "offline")
                    .append_pair("prompt", "consent");
            }
            Provider::Microsoft => {
                q.append_pair("response_mode", "query");
            }
        }
    }
    u.to_string()
}

// ---- PKCE, state, and the loopback redirect ----

fn b64url(bytes: &[u8]) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

fn random_b64url(n: usize) -> String {
    let mut buf = vec![0u8; n];
    rand::RngCore::fill_bytes(&mut rand::thread_rng(), &mut buf);
    b64url(&buf)
}

pub struct Pkce {
    pub verifier: String,
    pub challenge: String,
}

/// A fresh PKCE pair: a 43-character verifier and its S256 challenge.
pub fn pkce() -> Pkce {
    let verifier = random_b64url(32);
    let challenge = challenge_of(&verifier);
    Pkce {
        verifier,
        challenge,
    }
}

pub fn challenge_of(verifier: &str) -> String {
    b64url(&Sha256::digest(verifier.as_bytes()))
}

pub fn new_state() -> String {
    random_b64url(16)
}

/// The one-request web server for the redirect, on loopback only.
pub struct Redirect {
    listener: tokio::net::TcpListener,
    pub port: u16,
}

impl Redirect {
    pub async fn bind() -> Result<Redirect, String> {
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .map_err(|_| {
                "could not open a port on this computer for the sign-in answer".to_string()
            })?;
        let port = listener
            .local_addr()
            .map_err(|_| {
                "could not open a port on this computer for the sign-in answer".to_string()
            })?
            .port();
        Ok(Redirect { listener, port })
    }

    pub fn uri(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }

    /// Waits for the browser to come back with the code. Only a `GET /` whose
    /// `Host` is this loopback address counts (a page on the internet that
    /// points at this port arrives with its own host name and is refused); the
    /// state must be the one FRIDAY made; one real request ends it.
    pub async fn wait_for_code(self, state: &str, wait: Duration) -> Result<String, String> {
        let host = format!("127.0.0.1:{}", self.port);
        let run = async {
            let mut strays = 0usize;
            loop {
                let Ok((mut tcp, _)) = self.listener.accept().await else {
                    return Err("could not accept the sign-in answer".to_string());
                };
                let head =
                    match tokio::time::timeout(Duration::from_secs(5), read_head(&mut tcp)).await {
                        Ok(Some(h)) => h,
                        _ => {
                            strays += 1;
                            if strays > MAX_STRAYS {
                                return Err(
                                    "too many unrelated requests came to the sign-in port".into()
                                );
                            }
                            continue;
                        }
                    };
                let mut lines = head.split("\r\n");
                let first = lines.next().unwrap_or("");
                let mut parts = first.split(' ');
                let (method, target) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
                let host_ok = lines
                    .filter_map(|l| l.split_once(':'))
                    .any(|(k, v)| k.trim().eq_ignore_ascii_case("host") && v.trim() == host);
                let q = target.strip_prefix("/?");
                if method != "GET" || !host_ok || q.is_none() {
                    let code = if host_ok { 404 } else { 400 };
                    let _ = reply(&mut tcp, code, "FRIDAY: not the sign-in answer.").await;
                    strays += 1;
                    if strays > MAX_STRAYS {
                        return Err("too many unrelated requests came to the sign-in port".into());
                    }
                    continue;
                }
                let mut code = None;
                let mut got_state = None;
                let mut error = None;
                for (k, v) in url::form_urlencoded::parse(q.unwrap_or("").as_bytes()) {
                    match k.as_ref() {
                        "code" => code = Some(v.into_owned()),
                        "state" => got_state = Some(v.into_owned()),
                        "error" => error = Some(v.into_owned()),
                        _ => {}
                    }
                }
                if got_state.as_deref() != Some(state) {
                    let _ = reply(
                        &mut tcp,
                        400,
                        "FRIDAY: that sign-in answer was not expected. Nothing was saved.",
                    )
                    .await;
                    return Err("the sign-in answer did not carry the state FRIDAY made (a forged or stale request): nothing was exchanged, run connect again".into());
                }
                if let Some(e) = error {
                    let _ = reply(
                        &mut tcp,
                        200,
                        "FRIDAY: sign-in was not completed. You can close this tab.",
                    )
                    .await;
                    return Err(if e == "access_denied" {
                        "you did not allow access, so nothing was connected".to_string()
                    } else {
                        "the sign-in page reported an error, so nothing was connected".to_string()
                    });
                }
                let Some(code) = code.filter(|c| !c.is_empty()) else {
                    let _ = reply(&mut tcp, 400, "FRIDAY: no sign-in code in that answer.").await;
                    return Err("the sign-in answer had no code".into());
                };
                let _ = reply(
                    &mut tcp,
                    200,
                    "FRIDAY is connected. You can close this tab.",
                )
                .await;
                return Ok(code);
            }
        };
        match tokio::time::timeout(wait, run).await {
            Ok(r) => r,
            Err(_) => Err(
                "no sign-in answer came in time (5 minutes): nothing was saved, run connect again"
                    .into(),
            ),
        }
    }
}

async fn read_head(tcp: &mut tokio::net::TcpStream) -> Option<String> {
    use tokio::io::AsyncReadExt;
    let mut buf: Vec<u8> = Vec::new();
    let mut chunk = [0u8; 2048];
    loop {
        if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            return Some(String::from_utf8_lossy(&buf[..i]).into_owned());
        }
        if buf.len() > 16 * 1024 {
            return None;
        }
        match tcp.read(&mut chunk).await {
            Ok(0) | Err(_) => return None,
            Ok(n) => buf.extend_from_slice(&chunk[..n]),
        }
    }
}

async fn reply(tcp: &mut tokio::net::TcpStream, code: u16, text: &str) -> std::io::Result<()> {
    use tokio::io::AsyncWriteExt;
    let reason = match code {
        200 => "OK",
        400 => "Bad Request",
        _ => "Not Found",
    };
    let body = format!("<!doctype html><meta charset=utf-8><title>FRIDAY</title><p>{text}</p>");
    let out = format!(
        "HTTP/1.1 {code} {reason}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    tcp.write_all(out.as_bytes()).await?;
    tcp.shutdown().await
}

// ---- the token endpoint ----

/// What the person gave: their own OAuth client.
#[derive(Clone)]
pub struct Creds {
    pub client_id: String,
    /// Google only; empty for Microsoft's public client.
    pub client_secret: String,
}

/// An access token with when it stops working (in memory only).
struct Access {
    token: String,
    until: Instant,
}

/// What a token request gave.
pub struct Tokens {
    pub access: String,
    pub expires_in: u64,
    pub refresh: Option<String>,
}

pub fn reconnect_words(p: Provider) -> String {
    format!(
        "{} no longer accepts the saved sign-in (it was revoked or it expired): run friday calendar connect {} again",
        p.title(),
        p.name()
    )
}

fn client_words(p: Provider) -> String {
    format!(
        "{} refused your client id or secret: check them in your own {} console, then run friday calendar connect {} again",
        p.title(),
        match p {
            Provider::Google => "Google Cloud",
            Provider::Microsoft => "Entra",
        },
        p.name()
    )
}

fn limit_words(p: Provider, wait: Option<u64>) -> String {
    match wait {
        Some(s) => format!(
            "{} says too many requests: try again in {s} seconds",
            p.title()
        ),
        None => format!(
            "{} says too many requests: try again in a little while",
            p.title()
        ),
    }
}

fn http_client(loopback: bool) -> Result<reqwest::Client, String> {
    let mut b = reqwest::Client::builder()
        // A redirect would carry the token to another host.
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(30))
        .user_agent("friday-calendar");
    if loopback {
        b = b.no_proxy();
    }
    b.build()
        .map_err(|_| "could not set up the connection".to_string())
}

/// One answer: the status, a few headers, the body read up to the cap.
pub struct Reply {
    pub status: u16,
    pub etag: Option<String>,
    pub retry_after: Option<u64>,
    pub body: String,
}

impl Reply {
    pub fn json(&self) -> Value {
        serde_json::from_str(&self.body).unwrap_or(Value::Null)
    }
}

async fn read_reply(mut resp: reqwest::Response) -> Result<Reply, String> {
    let status = resp.status().as_u16();
    let h = |k: &str| {
        resp.headers()
            .get(k)
            .and_then(|v| v.to_str().ok())
            .map(|s| s.trim().to_string())
    };
    let etag = h("etag").filter(|s| !s.is_empty());
    let retry_after = h("retry-after").and_then(|s| s.parse::<u64>().ok());
    if resp
        .content_length()
        .is_some_and(|n| n as usize > crate::caldav::MAX_BODY)
    {
        return Err("the answer is too big".into());
    }
    let mut bytes: Vec<u8> = Vec::new();
    while let Some(chunk) = resp
        .chunk()
        .await
        .map_err(|_| "the answer was cut off".to_string())?
    {
        if bytes.len() + chunk.len() > crate::caldav::MAX_BODY {
            return Err("the answer is too big".into());
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(Reply {
        status,
        etag,
        retry_after,
        body: String::from_utf8_lossy(&bytes).into_owned(),
    })
}

fn net_words(e: &reqwest::Error) -> &'static str {
    if e.is_timeout() {
        "the connection timed out"
    } else if e.is_connect() {
        "could not reach the server"
    } else {
        "the connection failed"
    }
}

/// One line in the egress log: where, how big, what kind. Never the content.
fn log_egress(
    path: &std::path::Path,
    p: Provider,
    host: &str,
    kind: &str,
    bytes: usize,
    status: Option<u16>,
) {
    let ok = status.is_some_and(|s| (200..300).contains(&s));
    let mut e = friday_intelligence::egress::EgressEntry {
        ts: chrono::Utc::now().to_rfc3339(),
        provider: p.egress_name().to_string(),
        model: "calendar-api".into(),
        kinds: vec![kind.to_string()],
        outcome: if ok { "ok" } else { "error" }.into(),
        host: Some(host.to_string()),
        request_bytes: Some(bytes),
        ..Default::default()
    };
    if !ok {
        e.error = Some(
            match status {
                Some(429) => "free_limit",
                None => "timeout",
                _ => "other",
            }
            .into(),
        );
    }
    friday_intelligence::egress::append_entry(path, &e);
}

fn form_size(form: &[(&str, &str)]) -> usize {
    form.iter().map(|(k, v)| k.len() + v.len() + 2).sum()
}

/// One request to the token endpoint.
async fn token_request(
    http: &reqwest::Client,
    p: Provider,
    token_url: &str,
    egress: &std::path::Path,
    form: &[(&str, &str)],
) -> Result<Tokens, String> {
    let url = Url::parse(token_url).map_err(|_| "the token address is not valid".to_string())?;
    let host = url.host_str().unwrap_or("").to_string();
    let sent = http.post(url).form(form).send().await;
    let resp = match sent {
        Ok(r) => r,
        Err(e) => {
            log_egress(egress, p, &host, "oauth", form_size(form), None);
            return Err(net_words(&e).into());
        }
    };
    let r = read_reply(resp).await?;
    log_egress(egress, p, &host, "oauth", form_size(form), Some(r.status));
    let v = r.json();
    if r.status == 200 {
        let access = v["access_token"].as_str().unwrap_or("").to_string();
        if access.is_empty() {
            return Err(format!("{} gave no access token", p.title()));
        }
        return Ok(Tokens {
            access,
            expires_in: v["expires_in"].as_u64().unwrap_or(3600),
            refresh: v["refresh_token"]
                .as_str()
                .filter(|s| !s.is_empty())
                .map(str::to_string),
        });
    }
    if r.status == 429 {
        return Err(limit_words(p, r.retry_after));
    }
    Err(match v["error"].as_str().unwrap_or("") {
        "invalid_grant" | "interaction_required" | "consent_required" | "login_required" => {
            reconnect_words(p)
        }
        "invalid_client" | "unauthorized_client" | "invalid_request" | "invalid_scope"
            if matches!(r.status, 400 | 401) =>
        {
            client_words(p)
        }
        _ => format!("{} answered {} to the sign-in", p.title(), r.status),
    })
}

/// Trades the code from the redirect for tokens.
pub async fn exchange(
    p: Provider,
    ep: &Endpoints,
    creds: &Creds,
    code: &str,
    verifier: &str,
    redirect: &str,
    egress: &std::path::Path,
) -> Result<Tokens, String> {
    let http = http_client(is_loopback_http(&ep.token))?;
    let mut form = vec![
        ("grant_type", "authorization_code"),
        ("code", code),
        ("redirect_uri", redirect),
        ("client_id", creds.client_id.as_str()),
        ("code_verifier", verifier),
    ];
    if !creds.client_secret.is_empty() {
        form.push(("client_secret", creds.client_secret.as_str()));
    }
    token_request(&http, p, &ep.token, egress, &form)
        .await
        .map_err(|e| {
            scrub_all(
                &e,
                &[code, verifier, &creds.client_id, &creds.client_secret],
            )
        })
}

fn scrub_all(s: &str, secrets: &[&str]) -> String {
    let mut s = s.to_string();
    for x in secrets {
        if x.len() >= 4 {
            s = s.replace(x, "***");
        }
    }
    s
}

// ---- events ----

/// One calendar of the account.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cal {
    pub id: String,
    pub name: String,
    /// The person may write to it (owner or writer; Graph's `canEdit`).
    pub writable: bool,
}

/// One event, with only what FRIDAY uses. Times are local clock times.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ev {
    pub id: String,
    pub title: String,
    pub location: String,
    pub start: NaiveDateTime,
    pub end: NaiveDateTime,
    pub all_day: bool,
    /// UTC start and end of a timed event (for a move and its undo).
    pub start_utc: Option<NaiveDateTime>,
    pub end_utc: Option<NaiveDateTime>,
    /// How many guests it names. Their names and addresses are never kept.
    pub guests: usize,
    pub foreign_organizer: bool,
    pub repeats: bool,
    pub odd_kind: bool,
    pub etag: String,
}

impl Ev {
    /// The same event the local `.ics` reader gives ([`crate::calendar::Event`]),
    /// so anything that reads those (the digest, the reflexes, the heads-up, the
    /// list) reads a provider's events unchanged.
    pub fn as_event(&self) -> crate::calendar::Event {
        crate::calendar::Event {
            title: self.title.clone(),
            start: self.start,
            all_day: self.all_day,
            location: self.location.clone(),
            // A provider's guests are only counted (never kept), so there are
            // no domains to offer meeting prep.
            domains: Vec::new(),
        }
    }
}

/// Why FRIDAY will not rewrite this event, or `Ok` when it may.
pub fn editable(e: &Ev) -> Result<(), String> {
    if e.guests > 0 {
        return Err(
            "it has guests: changing it would notify them, and FRIDAY never does that".into(),
        );
    }
    if e.foreign_organizer {
        return Err("it is organised by someone else".into());
    }
    if e.repeats {
        return Err("it repeats or is one part of a series: change it in your calendar app".into());
    }
    if e.odd_kind {
        return Err(
            "it is not an ordinary event (a birthday, an out-of-office or the like)".into(),
        );
    }
    if e.all_day || e.start_utc.is_none() || e.end_utc.is_none() {
        return Err("it is an all-day event: change it in your calendar app".into());
    }
    if e.etag.is_empty() {
        return Err("the service gave no version tag for it, so FRIDAY cannot change it without risking someone else's edit".into());
    }
    Ok(())
}

/// What a refused conditional write says.
pub const CHANGED: &str = "it changed since FRIDAY last saw it, so nothing was overwritten";

fn text(v: &Value) -> String {
    v.as_str().unwrap_or("").to_string()
}

fn local_of(utc: NaiveDateTime) -> NaiveDateTime {
    Local.from_utc_datetime(&utc).naive_local()
}

fn g_time(t: &Value) -> Option<(NaiveDateTime, Option<NaiveDateTime>, bool)> {
    if let Some(dt) = t["dateTime"].as_str() {
        let d = DateTime::parse_from_rfc3339(dt).ok()?;
        return Some((local_of(d.naive_utc()), Some(d.naive_utc()), false));
    }
    let d = NaiveDate::parse_from_str(t["date"].as_str()?, "%Y-%m-%d").ok()?;
    Some((d.and_time(NaiveTime::MIN), None, true))
}

fn google_event(v: &Value) -> Option<Ev> {
    if v["status"] == "cancelled" {
        return None;
    }
    let id = text(&v["id"]);
    let (start, start_utc, all_day) = g_time(&v["start"])?;
    let (end, end_utc, _) = g_time(&v["end"])?;
    Some(Ev {
        id,
        title: text(&v["summary"]),
        location: text(&v["location"]),
        start,
        end,
        all_day,
        start_utc,
        end_utc,
        guests: v["attendees"].as_array().map_or(0, Vec::len),
        // The service omits `self` when it is false, so only `true` is mine.
        foreign_organizer: v["organizer"].is_object() && v["organizer"]["self"] != true,
        repeats: !v["recurringEventId"].is_null() || !v["recurrence"].is_null(),
        odd_kind: v["eventType"].as_str().is_some_and(|k| k != "default"),
        etag: text(&v["etag"]),
    })
}

fn m_time(t: &Value, all_day: bool) -> Option<(NaiveDateTime, Option<NaiveDateTime>)> {
    let naive =
        NaiveDateTime::parse_from_str(t["dateTime"].as_str()?, "%Y-%m-%dT%H:%M:%S%.f").ok()?;
    if all_day {
        return Some((naive.date().and_time(NaiveTime::MIN), None));
    }
    // FRIDAY asks for UTC; an answer in another zone cannot be converted safely.
    if !t["timeZone"].as_str()?.eq_ignore_ascii_case("UTC") {
        return None;
    }
    Some((local_of(naive), Some(naive)))
}

fn graph_event(v: &Value) -> Option<Ev> {
    if v["isCancelled"] == true {
        return None;
    }
    let all_day = v["isAllDay"] == true;
    let (start, start_utc) = m_time(&v["start"], all_day)?;
    let (end, end_utc) = m_time(&v["end"], all_day)?;
    Some(Ev {
        id: text(&v["id"]),
        title: text(&v["subject"]),
        location: text(&v["location"]["displayName"]),
        start,
        end,
        all_day,
        start_utc,
        end_utc,
        guests: v["attendees"].as_array().map_or(0, Vec::len),
        foreign_organizer: v["isOrganizer"] == false,
        repeats: v["type"].as_str().is_some_and(|t| t != "singleInstance"),
        odd_kind: false,
        etag: text(&v["@odata.etag"]),
    })
}

/// An id the service or the person gave, fit for one address segment.
pub fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= MAX_ID
        && id != "."
        && id != ".."
        && !id.chars().any(|c| c.is_control())
}

/// What a read gave.
#[derive(Debug, Default)]
pub struct Listed {
    pub events: Vec<Ev>,
    /// Events left out because their time could not be read.
    pub skipped: usize,
}

fn utc_text(t: NaiveDateTime) -> String {
    format!("{}Z", t.format("%Y-%m-%dT%H:%M:%S"))
}

fn write_time(p: Provider, t: NaiveDateTime) -> Value {
    match p {
        Provider::Google => json!({ "dateTime": utc_text(t), "timeZone": "UTC" }),
        Provider::Microsoft => {
            json!({ "dateTime": t.format("%Y-%m-%dT%H:%M:%S").to_string(), "timeZone": "UTC" })
        }
    }
}

/// The one rule every write passes: a body that names a guest or an
/// organizer, or a Google address that does not say `sendUpdates=none`, or a
/// call that answers or forwards an invitation, is never sent.
pub fn guard(p: Provider, method: &str, url: &Url, body: Option<&Value>) -> Result<(), String> {
    fn names_a_guest(v: &Value) -> bool {
        match v {
            Value::Object(m) => m.iter().any(|(k, x)| {
                matches!(
                    k.to_ascii_lowercase().as_str(),
                    "attendees"
                        | "attendee"
                        | "organizer"
                        | "conferencedata"
                        | "onlinemeeting"
                        | "isonlinemeeting"
                        | "responserequested"
                        | "sendnotifications"
                ) || names_a_guest(x)
            }),
            Value::Array(a) => a.iter().any(names_a_guest),
            _ => false,
        }
    }
    if body.is_some_and(names_a_guest) {
        return Err(
            "refused: the event names a guest, and FRIDAY never sends an invitation".into(),
        );
    }
    let path = url.path().to_ascii_lowercase();
    if [
        "/accept",
        "/decline",
        "/tentativelyaccept",
        "/forward",
        "/cancel",
        "/snooze",
    ]
    .iter()
    .any(|s| path.ends_with(s))
    {
        return Err("refused: FRIDAY never replies to or forwards an invitation".into());
    }
    if p == Provider::Google && method != "GET" {
        let none = url
            .query_pairs()
            .any(|(k, v)| k == "sendUpdates" && v == "none");
        if !none {
            return Err("refused: a Google write must say sendUpdates=none".into());
        }
    }
    Ok(())
}

/// A signed-in connection to one provider.
pub struct Cloud<'a> {
    pub provider: Provider,
    ep: Endpoints,
    http: reqwest::Client,
    creds: Creds,
    refresh: tokio::sync::Mutex<String>,
    access: tokio::sync::Mutex<Option<Access>>,
    keychain: &'a dyn Keychain,
    egress: PathBuf,
}

impl<'a> Cloud<'a> {
    pub fn new(
        provider: Provider,
        ep: Endpoints,
        creds: Creds,
        refresh: String,
        keychain: &'a dyn Keychain,
        egress: PathBuf,
    ) -> Result<Cloud<'a>, String> {
        let loopback = is_loopback_http(&ep.api) || is_loopback_http(&ep.token);
        Ok(Cloud {
            provider,
            http: http_client(loopback)?,
            ep,
            creds,
            refresh: tokio::sync::Mutex::new(refresh),
            access: tokio::sync::Mutex::new(None),
            keychain,
            egress,
        })
    }

    /// Starts with an access token already in hand (the one the sign-in just
    /// got), so the first calls need no refresh.
    pub async fn with_access(self, token: &str, valid_secs: u64) -> Cloud<'a> {
        *self.access.lock().await = Some(Access {
            token: token.to_string(),
            until: Instant::now() + Duration::from_secs(valid_secs.saturating_sub(60)),
        });
        self
    }

    async fn scrub(&self, s: &str) -> String {
        let refresh = self.refresh.lock().await.clone();
        let access = self
            .access
            .lock()
            .await
            .as_ref()
            .map(|a| a.token.clone())
            .unwrap_or_default();
        scrub_all(
            s,
            &[
                &refresh,
                &access,
                &self.creds.client_id,
                &self.creds.client_secret,
            ],
        )
    }

    async fn refresh_access(&self) -> Result<String, String> {
        let rt = self.refresh.lock().await.clone();
        let mut form = vec![
            ("grant_type", "refresh_token"),
            ("refresh_token", rt.as_str()),
            ("client_id", self.creds.client_id.as_str()),
        ];
        if !self.creds.client_secret.is_empty() {
            form.push(("client_secret", self.creds.client_secret.as_str()));
        }
        let t = match token_request(
            &self.http,
            self.provider,
            &self.ep.token,
            &self.egress,
            &form,
        )
        .await
        {
            Ok(t) => t,
            Err(e) => return Err(self.scrub(&e).await),
        };
        if let Some(new) = &t.refresh {
            if *new != rt {
                // The provider rotated it: the old one is no good any more.
                let _ = self.keychain.set(&self.provider.key("refresh-token"), new);
                *self.refresh.lock().await = new.clone();
            }
        }
        *self.access.lock().await = Some(Access {
            token: t.access.clone(),
            until: Instant::now() + Duration::from_secs(t.expires_in.saturating_sub(60)),
        });
        Ok(t.access)
    }

    async fn token(&self, force: bool) -> Result<String, String> {
        if !force {
            if let Some(a) = self.access.lock().await.as_ref() {
                if a.until > Instant::now() {
                    return Ok(a.token.clone());
                }
            }
        }
        self.refresh_access().await
    }

    fn url(&self, segs: &[&str], query: &[(&str, &str)]) -> Result<Url, String> {
        let mut u =
            Url::parse(&self.ep.api).map_err(|_| "the API address is not valid".to_string())?;
        {
            let mut p = u
                .path_segments_mut()
                .map_err(|_| "the API address is not valid".to_string())?;
            p.pop_if_empty();
            for s in segs {
                if !valid_id(s) {
                    return Err("an id FRIDAY will not put in an address".into());
                }
                p.push(s);
            }
        }
        if !query.is_empty() {
            let mut q = u.query_pairs_mut();
            for (k, v) in query {
                q.append_pair(k, v);
            }
        }
        Ok(u)
    }

    /// One API call: the access token, a refresh and one retry on a 401, the
    /// egress line, no redirect, and the limit words on a 429.
    async fn api(
        &self,
        method: &str,
        url: &Url,
        kind: &str,
        headers: &[(&str, &str)],
        body: Option<&Value>,
    ) -> Result<Reply, String> {
        let base =
            Url::parse(&self.ep.api).map_err(|_| "the API address is not valid".to_string())?;
        if !same_origin(&base, url) {
            return Err("the service pointed at another server: refused (the sign-in goes to one server only)".into());
        }
        guard(self.provider, method, url, body)?;
        let m =
            reqwest::Method::from_bytes(method.as_bytes()).map_err(|_| "bad method".to_string())?;
        let host = url.host_str().unwrap_or("").to_string();
        let size = body.map_or(0, |b| b.to_string().len());
        for attempt in 0..2 {
            let token = self.token(attempt == 1).await?;
            let mut req = self
                .http
                .request(m.clone(), url.clone())
                .bearer_auth(&token);
            for (k, v) in headers {
                req = req.header(*k, *v);
            }
            if let Some(b) = body {
                req = req.json(b);
            }
            let resp = match req.send().await {
                Ok(r) => r,
                Err(e) => {
                    log_egress(&self.egress, self.provider, &host, kind, size, None);
                    return Err(net_words(&e).into());
                }
            };
            let r = match read_reply(resp).await {
                Ok(r) => r,
                Err(e) => return Err(self.scrub(&e).await),
            };
            log_egress(
                &self.egress,
                self.provider,
                &host,
                kind,
                size,
                Some(r.status),
            );
            match r.status {
                401 if attempt == 0 => continue,
                401 => return Err(reconnect_words(self.provider)),
                429 => return Err(limit_words(self.provider, r.retry_after)),
                301 | 302 | 303 | 307 | 308 => {
                    return Err("the service tried to redirect FRIDAY: refused".into())
                }
                _ => return Ok(r),
            }
        }
        Err(reconnect_words(self.provider))
    }

    fn fail(&self, what: &str, r: &Reply) -> String {
        match r.status {
            403 => format!(
                "{what}: {} refused (is the Calendar API turned on for your client, and did you connect with --write if this writes?)",
                self.provider.title()
            ),
            404 | 410 => format!("{what}: {} has nothing there", self.provider.title()),
            s => format!("{what}: {} answered {s}", self.provider.title()),
        }
    }

    /// The account's calendars.
    pub async fn calendars(&self) -> Result<Vec<Cal>, String> {
        let mut out = Vec::new();
        let mut next: Option<Url> = None;
        let mut page = String::new();
        for _ in 0..MAX_PAGES {
            let url = match (&next, self.provider) {
                (Some(u), _) => u.clone(),
                (None, Provider::Google) => {
                    let mut q = vec![("minAccessRole", "reader"), ("maxResults", "250")];
                    if !page.is_empty() {
                        q.push(("pageToken", page.as_str()));
                    }
                    self.url(&["calendar", "v3", "users", "me", "calendarList"], &q)?
                }
                (None, Provider::Microsoft) => {
                    self.url(&["v1.0", "me", "calendars"], &[("$top", "100")])?
                }
            };
            let r = self.api("GET", &url, "calendar-read", &[], None).await?;
            if r.status != 200 {
                return Err(self.fail("could not list the calendars", &r));
            }
            let v = r.json();
            for c in v["items"]
                .as_array()
                .or(v["value"].as_array())
                .into_iter()
                .flatten()
            {
                let id = text(&c["id"]);
                if !valid_id(&id) {
                    continue;
                }
                let (name, writable) = match self.provider {
                    Provider::Google => (
                        text(if c["summaryOverride"].is_string() {
                            &c["summaryOverride"]
                        } else {
                            &c["summary"]
                        }),
                        matches!(c["accessRole"].as_str(), Some("owner" | "writer")),
                    ),
                    Provider::Microsoft => (text(&c["name"]), c["canEdit"] == true),
                };
                out.push(Cal { id, name, writable });
            }
            match self.provider {
                Provider::Google => match v["nextPageToken"].as_str().filter(|s| !s.is_empty()) {
                    Some(t) => page = t.to_string(),
                    None => return Ok(out),
                },
                Provider::Microsoft => match self.next_link(&v)? {
                    Some(u) => next = Some(u),
                    None => return Ok(out),
                },
            }
        }
        Ok(out)
    }

    /// Graph's paging link, which must stay on this server.
    fn next_link(&self, v: &Value) -> Result<Option<Url>, String> {
        let Some(l) = v["@odata.nextLink"].as_str().filter(|s| !s.is_empty()) else {
            return Ok(None);
        };
        let base =
            Url::parse(&self.ep.api).map_err(|_| "the API address is not valid".to_string())?;
        let u = Url::parse(l)
            .map_err(|_| "the service gave an address FRIDAY cannot read".to_string())?;
        if !same_origin(&base, &u) {
            return Err("the service pointed at another server: refused (the sign-in goes to one server only)".into());
        }
        Ok(Some(u))
    }

    /// The events of one calendar that overlap `[from, to)` (UTC), paged.
    pub async fn events(
        &self,
        cal: &str,
        from: NaiveDateTime,
        to: NaiveDateTime,
    ) -> Result<Listed, String> {
        let (a, b) = (utc_text(from), utc_text(to));
        let mut listed = Listed::default();
        let mut next: Option<Url> = None;
        let mut page = String::new();
        for _ in 0..MAX_PAGES {
            let (url, headers): (Url, Vec<(&str, &str)>) = match (&next, self.provider) {
                (Some(u), p) => (
                    u.clone(),
                    if p == Provider::Microsoft {
                        vec![("Prefer", "outlook.timezone=\"UTC\"")]
                    } else {
                        vec![]
                    },
                ),
                (None, Provider::Google) => {
                    let mut q = vec![
                        ("timeMin", a.as_str()),
                        ("timeMax", b.as_str()),
                        ("singleEvents", "true"),
                        ("orderBy", "startTime"),
                        ("maxResults", "250"),
                        // Only what FRIDAY uses: no description, no attendee names.
                        ("fields", "nextPageToken,items(id,etag,status,summary,location,start,end,eventType,recurringEventId,recurrence,organizer(self,email),attendees(email,self))"),
                    ];
                    if !page.is_empty() {
                        q.push(("pageToken", page.as_str()));
                    }
                    (self.url(&["calendar", "v3", "calendars", cal, "events"], &q)?, vec![])
                }
                (None, Provider::Microsoft) => (
                    self.url(
                        &["v1.0", "me", "calendars", cal, "calendarView"],
                        &[
                            ("startDateTime", a.as_str()),
                            ("endDateTime", b.as_str()),
                            ("$top", "100"),
                            ("$select", "id,subject,location,start,end,isAllDay,isCancelled,attendees,organizer,isOrganizer,type"),
                        ],
                    )?,
                    vec![("Prefer", "outlook.timezone=\"UTC\"")],
                ),
            };
            let r = self
                .api("GET", &url, "calendar-read", &headers, None)
                .await?;
            if r.status != 200 {
                return Err(self.fail("could not read the calendar", &r));
            }
            let v = r.json();
            for e in v["items"]
                .as_array()
                .or(v["value"].as_array())
                .into_iter()
                .flatten()
            {
                let parsed = match self.provider {
                    Provider::Google => google_event(e),
                    Provider::Microsoft => graph_event(e),
                };
                match parsed {
                    Some(ev) if valid_id(&ev.id) => listed.events.push(ev),
                    // Cancelled events are not events; the rest could not be read.
                    _ if e["status"] == "cancelled" || e["isCancelled"] == true => {}
                    _ => listed.skipped += 1,
                }
            }
            match self.provider {
                Provider::Google => match v["nextPageToken"].as_str().filter(|s| !s.is_empty()) {
                    Some(t) => page = t.to_string(),
                    None => return Ok(listed),
                },
                Provider::Microsoft => match self.next_link(&v)? {
                    Some(u) => next = Some(u),
                    None => return Ok(listed),
                },
            }
        }
        Ok(listed)
    }

    fn event_url(&self, cal: &str, id: &str) -> Result<Url, String> {
        match self.provider {
            Provider::Google => self.url(
                &["calendar", "v3", "calendars", cal, "events", id],
                &[("sendUpdates", "none")],
            ),
            Provider::Microsoft => self.url(&["v1.0", "me", "calendars", cal, "events", id], &[]),
        }
    }

    /// One event by id, or `None` when the calendar has none.
    pub async fn get_event(&self, cal: &str, id: &str) -> Result<Option<Ev>, String> {
        let url = match self.provider {
            Provider::Google => self.url(
                &["calendar", "v3", "calendars", cal, "events", id],
                &[("fields", "id,etag,status,summary,location,start,end,eventType,recurringEventId,recurrence,organizer(self,email),attendees(email,self)")],
            )?,
            Provider::Microsoft => self.url(
                &["v1.0", "me", "calendars", cal, "events", id],
                &[("$select", "id,subject,location,start,end,isAllDay,isCancelled,attendees,organizer,isOrganizer,type")],
            )?,
        };
        let headers: Vec<(&str, &str)> = if self.provider == Provider::Microsoft {
            vec![("Prefer", "outlook.timezone=\"UTC\"")]
        } else {
            vec![]
        };
        let r = self
            .api("GET", &url, "calendar-read", &headers, None)
            .await?;
        match r.status {
            200 => {}
            404 | 410 => return Ok(None),
            _ => return Err(self.fail("could not read the event", &r)),
        }
        let v = r.json();
        let ev = match self.provider {
            Provider::Google => google_event(&v),
            Provider::Microsoft => graph_event(&v),
        };
        ev.map(Some)
            .ok_or_else(|| "its time is not one FRIDAY can read".to_string())
    }

    /// Creates an event with no guests; returns its id and version.
    pub async fn create(
        &self,
        cal: &str,
        title: &str,
        start: NaiveDateTime,
        end: NaiveDateTime,
    ) -> Result<(String, String), String> {
        let (url, body) = match self.provider {
            Provider::Google => (
                self.url(
                    &["calendar", "v3", "calendars", cal, "events"],
                    &[("sendUpdates", "none")],
                )?,
                json!({ "summary": title, "start": write_time(Provider::Google, start), "end": write_time(Provider::Google, end) }),
            ),
            Provider::Microsoft => (
                self.url(&["v1.0", "me", "calendars", cal, "events"], &[])?,
                json!({ "subject": title, "start": write_time(Provider::Microsoft, start), "end": write_time(Provider::Microsoft, end) }),
            ),
        };
        let r = self
            .api("POST", &url, "calendar-write", &[], Some(&body))
            .await?;
        if !matches!(r.status, 200 | 201) {
            return Err(self.fail("the service did not take the event", &r));
        }
        let v = r.json();
        let id = text(&v["id"]);
        if !valid_id(&id) {
            return Err("the service gave no id for the new event".into());
        }
        let etag = match self.provider {
            Provider::Google => text(&v["etag"]),
            Provider::Microsoft => text(&v["@odata.etag"]),
        };
        let etag = if etag.is_empty() {
            r.etag.unwrap_or_default()
        } else {
            etag
        };
        Ok((id, etag))
    }

    /// Sets a timed event's start and end, only if it still has `etag`;
    /// returns the new version.
    pub async fn set_times(
        &self,
        cal: &str,
        id: &str,
        start: NaiveDateTime,
        end: NaiveDateTime,
        etag: &str,
    ) -> Result<String, String> {
        if etag.is_empty() {
            return Err("there is no version tag to check, so nothing was changed".into());
        }
        let url = self.event_url(cal, id)?;
        let body = json!({ "start": write_time(self.provider, start), "end": write_time(self.provider, end) });
        let r = self
            .api(
                "PATCH",
                &url,
                "calendar-write",
                &[("If-Match", etag)],
                Some(&body),
            )
            .await?;
        match r.status {
            200 | 204 => {}
            412 => return Err(CHANGED.into()),
            _ => return Err(self.fail("the service did not take the change", &r)),
        }
        let v = r.json();
        let new = match self.provider {
            Provider::Google => text(&v["etag"]),
            Provider::Microsoft => text(&v["@odata.etag"]),
        };
        let new = if new.is_empty() {
            r.etag.unwrap_or_default()
        } else {
            new
        };
        if new.is_empty() {
            // Ask for the version the change made.
            return match self.get_event(cal, id).await? {
                Some(e) => Ok(e.etag),
                None => Err("the event is gone".into()),
            };
        }
        Ok(new)
    }

    /// Deletes the event FRIDAY created (undo), only if it still has `etag`.
    pub async fn delete_created(&self, cal: &str, id: &str, etag: &str) -> Result<(), String> {
        if etag.is_empty() {
            return Err("there is no version tag to check, so nothing was deleted".into());
        }
        let url = self.event_url(cal, id)?;
        let r = self
            .api(
                "DELETE",
                &url,
                "calendar-write",
                &[("If-Match", etag)],
                None,
            )
            .await?;
        match r.status {
            200 | 204 => Ok(()),
            412 => Err(CHANGED.into()),
            404 | 410 => Err("it is already gone".into()),
            _ => Err(self.fail("the service did not delete it", &r)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pkce_challenge_is_the_s256_of_the_verifier() {
        // RFC 7636 appendix B.
        assert_eq!(
            challenge_of("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
        let p = pkce();
        assert_eq!(p.verifier.len(), 43);
        assert_eq!(p.challenge, challenge_of(&p.verifier));
        assert_ne!(new_state(), new_state());
    }

    #[test]
    fn the_sign_in_address_asks_for_read_only_unless_write_was_chosen() {
        let u = auth_url(
            Provider::Google,
            "",
            "cid",
            "http://127.0.0.1:5",
            false,
            "st",
            "ch",
        );
        assert!(u.starts_with("https://accounts.google.com/"), "{u}");
        assert!(
            u.contains("calendar.readonly") && !u.contains("calendar.events"),
            "{u}"
        );
        assert!(u.contains("code_challenge_method=S256") && u.contains("access_type=offline"));
        let w = auth_url(
            Provider::Google,
            "",
            "cid",
            "http://127.0.0.1:5",
            true,
            "st",
            "ch",
        );
        assert!(w.contains("calendar.events") && w.contains("calendar.readonly"));
        let m = auth_url(
            Provider::Microsoft,
            "common",
            "cid",
            "http://127.0.0.1:5",
            false,
            "st",
            "ch",
        );
        assert!(
            m.starts_with("https://login.microsoftonline.com/common/"),
            "{m}"
        );
        assert!(
            m.contains("Calendars.Read")
                && !m.contains("ReadWrite")
                && m.contains("offline_access")
        );
        assert!(auth_url(Provider::Microsoft, "t", "c", "r", true, "s", "h")
            .contains("Calendars.ReadWrite"));
    }

    #[test]
    fn an_override_counts_only_for_plain_http_on_this_machine() {
        assert!(is_loopback_http("http://127.0.0.1:9"));
        assert!(is_loopback_http("http://localhost:9"));
        assert!(is_loopback_http("http://[::1]:9"));
        assert!(!is_loopback_http("https://127.0.0.1:9"));
        assert!(!is_loopback_http("http://evil.example.com"));
        assert!(!is_loopback_http("http://127.0.0.1.evil.example.com"));
        assert_eq!(loopback_override("FRIDAY_UNSET_TEST_VAR", "x".into()), "x");
    }

    #[test]
    fn tenants_are_plain_words() {
        assert!(valid_tenant("common") && valid_tenant("contoso.onmicrosoft.com"));
        assert!(valid_tenant("0b0f2cc9-3c6b-4c0a-8f0f-000000000000"));
        assert!(
            !valid_tenant("")
                && !valid_tenant("a/b")
                && !valid_tenant("a b")
                && !valid_tenant("a?b")
        );
    }

    #[test]
    fn google_times_with_offsets_and_all_day() {
        let e = google_event(&json!({
            "id": "e1", "summary": "Stand-up", "etag": "\"1\"",
            "start": {"dateTime": "2030-11-04T10:00:00+05:30"},
            "end": {"dateTime": "2030-11-04T10:15:00+05:30"},
        }))
        .unwrap();
        assert_eq!(
            e.start_utc.unwrap().format("%Y-%m-%d %H:%M").to_string(),
            "2030-11-04 04:30"
        );
        assert_eq!(e.start, local_of(e.start_utc.unwrap()));
        assert!(!e.all_day && e.guests == 0 && editable(&e).is_ok());
        let d = google_event(&json!({
            "id": "e2", "summary": "Holiday", "etag": "\"2\"",
            "start": {"date": "2030-11-05"}, "end": {"date": "2030-11-06"},
        }))
        .unwrap();
        assert!(
            d.all_day
                && d.start.to_string() == "2030-11-05 00:00:00"
                && d.end.date().to_string() == "2030-11-06"
        );
        assert!(editable(&d).unwrap_err().contains("all-day"));
        // Cancelled events are not events.
        assert!(google_event(&json!({"id":"x","status":"cancelled","start":{"date":"2030-11-05"},"end":{"date":"2030-11-06"}})).is_none());
    }

    #[test]
    fn graph_times_in_utc_with_seven_digits_and_all_day() {
        let e = graph_event(&json!({
            "id": "AAA=", "subject": "Dentist", "@odata.etag": "W/\"x\"", "isAllDay": false,
            "start": {"dateTime": "2030-11-04T09:00:00.0000000", "timeZone": "UTC"},
            "end": {"dateTime": "2030-11-04T10:00:00.0000000", "timeZone": "UTC"},
            "location": {"displayName": "Room 4"}, "isOrganizer": true, "type": "singleInstance",
        }))
        .unwrap();
        assert_eq!(e.location, "Room 4");
        assert_eq!(e.start, local_of(e.start_utc.unwrap()));
        assert!(editable(&e).is_ok());
        let d = graph_event(&json!({
            "id": "BBB=", "subject": "Off", "isAllDay": true,
            "start": {"dateTime": "2030-11-05T00:00:00.0000000", "timeZone": "UTC"},
            "end": {"dateTime": "2030-11-06T00:00:00.0000000", "timeZone": "UTC"},
        }))
        .unwrap();
        assert!(d.all_day && d.start.to_string() == "2030-11-05 00:00:00");
        // An answer in a zone FRIDAY did not ask for is left out, not guessed at.
        assert!(graph_event(&json!({"id":"C","start":{"dateTime":"2030-11-04T09:00:00","timeZone":"Pacific Standard Time"},"end":{"dateTime":"2030-11-04T10:00:00","timeZone":"Pacific Standard Time"}})).is_none());
        assert!(graph_event(&json!({"id":"D","isCancelled":true,"start":{"dateTime":"2030-11-04T09:00:00","timeZone":"UTC"},"end":{"dateTime":"2030-11-04T10:00:00","timeZone":"UTC"}})).is_none());
    }

    #[test]
    fn events_with_guests_a_series_or_another_organizer_are_not_rewritten() {
        let g = |extra: Value| {
            let mut v = json!({"id":"e","etag":"\"1\"","start":{"dateTime":"2030-11-04T10:00:00Z"},"end":{"dateTime":"2030-11-04T11:00:00Z"}});
            for (k, x) in extra.as_object().unwrap() {
                v[k] = x.clone();
            }
            google_event(&v).unwrap()
        };
        assert!(
            editable(&g(json!({"attendees":[{"email":"a@example.com"}]})))
                .unwrap_err()
                .contains("guests")
        );
        assert!(editable(&g(json!({"organizer":{"self":false}})))
            .unwrap_err()
            .contains("someone else"));
        assert!(
            editable(&g(json!({"organizer":{"email":"boss@example.org"}})))
                .unwrap_err()
                .contains("someone else")
        );
        assert!(editable(&g(json!({"recurringEventId":"r"})))
            .unwrap_err()
            .contains("repeats"));
        assert!(editable(&g(json!({"eventType":"birthday"})))
            .unwrap_err()
            .contains("ordinary"));
        assert!(editable(&g(json!({"organizer":{"self":true}}))).is_ok());
    }

    #[test]
    fn a_providers_events_are_the_events_the_ics_reader_gives() {
        let now = NaiveDate::from_ymd_opt(2030, 11, 4)
            .unwrap()
            .and_hms_opt(9, 55, 0)
            .unwrap();
        let utc = Local
            .from_local_datetime(&now.date().and_hms_opt(10, 0, 0).unwrap())
            .earliest()
            .unwrap()
            .naive_utc();
        let g = google_event(&json!({
            "id": "e1", "summary": "Stand-up", "location": "Room 4", "etag": "\"1\"",
            "start": {"dateTime": format!("{}Z", utc.format("%Y-%m-%dT%H:%M:%S"))},
            "end": {"dateTime": format!("{}Z", (utc + chrono::Duration::minutes(15)).format("%Y-%m-%dT%H:%M:%S"))},
        }))
        .unwrap();
        let ev = vec![g.as_event()];
        // The list, the "starts soon" reflex source and the timer's next wake-up all take them as they are.
        assert_eq!(
            crate::calendar::list(&ev, "today", false),
            "10:00 Stand-up (Room 4)"
        );
        assert_eq!(crate::calendar::starting_soon(&ev, now).len(), 1);
        assert_eq!(
            crate::calendar::next_lead_time(&ev, now - chrono::Duration::hours(1)),
            Some(now - chrono::Duration::minutes(5))
        );
        let mut told = Vec::new();
        assert_eq!(crate::calendar::due_heads_up(&ev, now, &mut told).len(), 1);
    }

    #[test]
    fn the_write_guard_refuses_guests_replies_and_a_google_call_that_may_notify() {
        let g = Url::parse(
            "https://www.googleapis.com/calendar/v3/calendars/c/events?sendUpdates=none",
        )
        .unwrap();
        let g_all =
            Url::parse("https://www.googleapis.com/calendar/v3/calendars/c/events?sendUpdates=all")
                .unwrap();
        let g_bare =
            Url::parse("https://www.googleapis.com/calendar/v3/calendars/c/events").unwrap();
        let ok = json!({"summary":"x"});
        assert!(guard(Provider::Google, "POST", &g, Some(&ok)).is_ok());
        assert!(guard(Provider::Google, "POST", &g_all, Some(&ok)).is_err());
        assert!(guard(Provider::Google, "POST", &g_bare, Some(&ok)).is_err());
        assert!(guard(Provider::Google, "GET", &g_bare, None).is_ok());
        assert!(guard(
            Provider::Google,
            "POST",
            &g,
            Some(&json!({"summary":"x","attendees":[{"email":"a@example.com"}]}))
        )
        .is_err());
        assert!(guard(
            Provider::Google,
            "POST",
            &g,
            Some(&json!({"a":[{"organizer":{}}]}))
        )
        .is_err());
        let m = Url::parse("https://graph.microsoft.com/v1.0/me/events").unwrap();
        assert!(guard(Provider::Microsoft, "POST", &m, Some(&ok)).is_ok());
        assert!(guard(
            Provider::Microsoft,
            "POST",
            &m,
            Some(&json!({"subject":"x","attendees":[]}))
        )
        .is_err());
        for p in [
            "accept",
            "decline",
            "tentativelyAccept",
            "forward",
            "cancel",
        ] {
            let u = Url::parse(&format!(
                "https://graph.microsoft.com/v1.0/me/events/AAA/{p}"
            ))
            .unwrap();
            assert!(
                guard(Provider::Microsoft, "POST", &u, Some(&ok)).is_err(),
                "{p}"
            );
        }
    }

    #[test]
    fn an_id_that_is_a_dot_segment_or_has_control_characters_is_refused() {
        assert!(valid_id("abc123") && valid_id("AAMkAGI2=="));
        assert!(!valid_id("") && !valid_id("..") && !valid_id(".") && !valid_id("a\nb"));
        assert!(!valid_id(&"a".repeat(2000)));
    }
}
