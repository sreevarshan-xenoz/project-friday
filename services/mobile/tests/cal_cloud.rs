//! Google Calendar and Microsoft Graph as calendar providers
//! (`docs/roadmap/integrations-2.md`, step 6), against an in-process fake that
//! plays the token endpoints, the two calendar APIs and the browser. Plain HTTP
//! on 127.0.0.1; example addresses only; nothing leaves this computer and no
//! real service, account or key is involved. Every secret the fake hands out is
//! remembered, and the tests look for each of them in every output, every file
//! and the egress log.
#![cfg(unix)]

mod caldav_fake;

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};

use base64::Engine;
use caldav_fake::{Dirs, MemKeychain};
use chrono::{DateTime, FixedOffset, Local, NaiveDateTime, TimeZone, Utc};
use friday_mobile::cal_cloud::{self as cloud, Provider};
use friday_mobile::cal_cloud_run::{self as crun, Connect};
use friday_mobile::caldav_caps::{self as caps, Actor, Cap};
use friday_mobile::caldav_run::{self as run, Confirm, Env, Range};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

const G_ID: &str = "fake-google-client-0000.apps.example.com";
const G_SECRET: &str = "GOCSPX-fake-secret-0000";
const M_ID: &str = "11111111-2222-3333-4444-555555555555";

static LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
static YES: fn(&str, bool) -> bool = |_, _| true;
static NO: fn(&str, bool) -> bool = |_, _| false;

// ---- the fake ----

#[derive(Clone, Debug)]
struct Req {
    method: String,
    path: String,
    query: String,
    headers: HashMap<String, String>,
    body: String,
}

#[derive(Default)]
struct St {
    requests: Vec<Req>,
    n: u64,
    codes: HashMap<String, (String, String, String)>,
    refresh_ok: HashMap<String, String>,
    access: HashMap<String, String>,
    /// Every secret the fake handed out.
    issued: Vec<String>,
    verifiers: Vec<String>,
    revoked: bool,
    rotate: bool,
    token_requests: usize,
    rate_limit: Option<u64>,
    redirect_api: bool,
    evil_next: bool,
    g_cals: Vec<(String, String, String)>,
    g_events: BTreeMap<String, Vec<Value>>,
    m_cals: Vec<(String, String, bool)>,
    m_events: BTreeMap<String, Vec<Value>>,
    /// After the next read of this event id, somebody else edits it.
    edit_after_get: Option<String>,
}

impl St {
    fn api(&self) -> Vec<&Req> {
        self.requests
            .iter()
            .filter(|r| !r.path.ends_with("/token"))
            .collect()
    }

    fn writes(&self) -> Vec<&Req> {
        self.api()
            .into_iter()
            .filter(|r| r.method != "GET")
            .collect()
    }

    fn tokens(&self) -> Vec<&Req> {
        self.requests
            .iter()
            .filter(|r| r.path.ends_with("/token"))
            .collect()
    }
}

struct Fake {
    port: u16,
    state: Arc<Mutex<St>>,
}

impl Fake {
    fn st(&self) -> std::sync::MutexGuard<'_, St> {
        self.state.lock().unwrap()
    }
}

async fn start() -> Fake {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = l.local_addr().unwrap().port();
    let state = Arc::new(Mutex::new(St {
        g_cals: vec![
            ("pg".into(), "Personal".into(), "owner".into()),
            ("wg".into(), "Work".into(), "reader".into()),
        ],
        m_cals: vec![
            ("pm".into(), "Calendar".into(), true),
            ("wm".into(), "Shared".into(), false),
        ],
        ..Default::default()
    }));
    let st = state.clone();
    tokio::spawn(async move {
        loop {
            let Ok((tcp, _)) = l.accept().await else {
                return;
            };
            let st = st.clone();
            tokio::spawn(async move { serve(tcp, st, port).await });
        }
    });
    Fake { port, state }
}

async fn serve(mut s: tokio::net::TcpStream, st: Arc<Mutex<St>>, port: u16) {
    let mut buf: Vec<u8> = Vec::new();
    let mut chunk = [0u8; 8192];
    let head_end = loop {
        if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break i;
        }
        match s.read(&mut chunk).await {
            Ok(0) | Err(_) => return,
            Ok(n) => buf.extend_from_slice(&chunk[..n]),
        }
    };
    let head = String::from_utf8_lossy(&buf[..head_end]).into_owned();
    let mut lines = head.split("\r\n");
    let first = lines.next().unwrap_or("");
    let mut parts = first.split(' ');
    let (method, target) = (
        parts.next().unwrap_or("").to_string(),
        parts.next().unwrap_or("").to_string(),
    );
    let (path, query) = target
        .split_once('?')
        .map(|(a, b)| (a.to_string(), b.to_string()))
        .unwrap_or((target.clone(), String::new()));
    let headers: HashMap<String, String> = lines
        .filter_map(|l| l.split_once(':'))
        .map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim().to_string()))
        .collect();
    let want: usize = headers
        .get("content-length")
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    let mut body = buf[head_end + 4..].to_vec();
    while body.len() < want {
        match s.read(&mut chunk).await {
            Ok(0) | Err(_) => break,
            Ok(n) => body.extend_from_slice(&chunk[..n]),
        }
    }
    let req = Req {
        method,
        path,
        query,
        headers,
        body: String::from_utf8_lossy(&body).into_owned(),
    };
    let reply = {
        let mut st = st.lock().unwrap();
        st.requests.push(req.clone());
        respond(&mut st, &req, port)
    };
    let _ = s.write_all(&reply).await;
    let _ = s.shutdown().await;
}

fn http(code: u16, extra: &[(&str, String)], body: &str) -> Vec<u8> {
    let text = match code {
        200 => "OK",
        201 => "Created",
        204 => "No Content",
        302 => "Found",
        400 => "Bad Request",
        401 => "Unauthorized",
        404 => "Not Found",
        412 => "Precondition Failed",
        429 => "Too Many Requests",
        _ => "Other",
    };
    let mut out = format!(
        "HTTP/1.1 {code} {text}\r\nContent-Length: {}\r\nConnection: close\r\n",
        body.len()
    );
    for (k, v) in extra {
        out += &format!("{k}: {v}\r\n");
    }
    out += "\r\n";
    let mut b = out.into_bytes();
    b.extend_from_slice(body.as_bytes());
    b
}

fn jr(code: u16, v: &Value) -> Vec<u8> {
    http(
        code,
        &[("Content-Type", "application/json".into())],
        &v.to_string(),
    )
}

fn qs(req: &Req) -> HashMap<String, String> {
    url::form_urlencoded::parse(req.query.as_bytes())
        .into_owned()
        .collect()
}

fn seg(s: &str) -> String {
    url::form_urlencoded::parse(format!("k={s}").as_bytes())
        .next()
        .map(|(_, v)| v.into_owned())
        .unwrap_or_default()
}

fn respond(st: &mut St, req: &Req, port: u16) -> Vec<u8> {
    let p = req.path.as_str();
    if req.method == "POST" && (p == "/google/token" || p == "/ms/token") {
        return token(
            st,
            req,
            if p == "/google/token" {
                "google"
            } else {
                "microsoft"
            },
        );
    }
    let prov = if p.starts_with("/calendar/v3/") {
        "google"
    } else if p.starts_with("/v1.0/") {
        "microsoft"
    } else {
        return http(404, &[], "");
    };
    if let Some(s) = st.rate_limit {
        return http(429, &[("Retry-After", s.to_string())], "");
    }
    if st.redirect_api {
        return http(
            302,
            &[("Location", "https://evil.example.net/x".into())],
            "",
        );
    }
    let want = format!(
        "Bearer {}",
        st.access.get(prov).cloned().unwrap_or_default()
    );
    if req.headers.get("authorization") != Some(&want) {
        return http(401, &[], "");
    }
    if prov == "google" {
        google(st, req)
    } else {
        graph(st, req, port)
    }
}

fn token(st: &mut St, req: &Req, prov: &str) -> Vec<u8> {
    st.token_requests += 1;
    let form: HashMap<String, String> = url::form_urlencoded::parse(req.body.as_bytes())
        .into_owned()
        .collect();
    let id_ok = form.get("client_id").map(String::as_str)
        == Some(if prov == "google" { G_ID } else { M_ID });
    let secret_ok =
        prov != "google" || form.get("client_secret").map(String::as_str) == Some(G_SECRET);
    if !id_ok || !secret_ok {
        return jr(401, &json!({"error": "invalid_client"}));
    }
    let mut new_refresh = None;
    match form.get("grant_type").map(String::as_str) {
        Some("authorization_code") => {
            let Some((cp, challenge, redirect)) = form.get("code").and_then(|c| st.codes.remove(c))
            else {
                return jr(400, &json!({"error": "invalid_grant"}));
            };
            let verifier = form.get("code_verifier").cloned().unwrap_or_default();
            let s256 = base64::engine::general_purpose::URL_SAFE_NO_PAD
                .encode(Sha256::digest(verifier.as_bytes()));
            if cp != prov
                || s256 != challenge
                || form.get("redirect_uri") != Some(&redirect)
                || !redirect.starts_with("http://127.0.0.1:")
            {
                return jr(400, &json!({"error": "invalid_grant"}));
            }
            st.verifiers.push(verifier);
            st.n += 1;
            let r = format!("ref-{prov}-{}", st.n);
            st.refresh_ok.insert(r.clone(), prov.to_string());
            st.issued.push(r.clone());
            new_refresh = Some(r);
        }
        Some("refresh_token") => {
            let rt = form.get("refresh_token").cloned().unwrap_or_default();
            if st.revoked || st.refresh_ok.get(&rt).map(String::as_str) != Some(prov) {
                return jr(
                    400,
                    &json!({"error": "invalid_grant", "error_description": "Token has been expired or revoked."}),
                );
            }
            if st.rotate {
                st.n += 1;
                let r = format!("ref-{prov}-{}", st.n);
                st.refresh_ok.remove(&rt);
                st.refresh_ok.insert(r.clone(), prov.to_string());
                st.issued.push(r.clone());
                new_refresh = Some(r);
            }
        }
        _ => return jr(400, &json!({"error": "unsupported_grant_type"})),
    }
    st.n += 1;
    let access = format!("acc-{prov}-{}", st.n);
    st.access.insert(prov.to_string(), access.clone());
    st.issued.push(access.clone());
    let mut v = json!({"access_token": access, "expires_in": 3600, "token_type": "Bearer"});
    if let Some(r) = new_refresh {
        v["refresh_token"] = json!(r);
    }
    jr(200, &v)
}

fn page(all: &[Value], offset: usize, size: usize) -> (&[Value], bool) {
    let end = (offset + size).min(all.len());
    (&all[offset.min(all.len())..end], end < all.len())
}

fn google(st: &mut St, req: &Req) -> Vec<u8> {
    let segs: Vec<String> = req
        .path
        .trim_start_matches('/')
        .split('/')
        .map(seg)
        .collect();
    let q = qs(req);
    let segs: Vec<&str> = segs.iter().map(String::as_str).collect();
    match (req.method.as_str(), segs.as_slice()) {
        ("GET", ["calendar", "v3", "users", "me", "calendarList"]) => {
            let all: Vec<Value> = st
                .g_cals
                .iter()
                .map(|(id, name, role)| json!({"id": id, "summary": name, "accessRole": role}))
                .collect();
            let off = q.get("pageToken").and_then(|t| t.parse().ok()).unwrap_or(0);
            let (items, more) = page(&all, off, 1);
            let mut v = json!({"items": items});
            if more {
                v["nextPageToken"] = json!((off + 1).to_string());
            }
            jr(200, &v)
        }
        ("GET", ["calendar", "v3", "calendars", cal, "events"]) => {
            let all = st.g_events.get(*cal).cloned().unwrap_or_default();
            let off = q.get("pageToken").and_then(|t| t.parse().ok()).unwrap_or(0);
            let (items, more) = page(&all, off, 2);
            let mut v = json!({"items": items});
            if more {
                v["nextPageToken"] = json!((off + 2).to_string());
            }
            jr(200, &v)
        }
        ("POST", ["calendar", "v3", "calendars", cal, "events"]) => {
            if q.get("sendUpdates").map(String::as_str) != Some("none") {
                return jr(
                    400,
                    &json!({"error": "sendUpdates must be none in this test"}),
                );
            }
            let body: Value = serde_json::from_str(&req.body).unwrap_or(Value::Null);
            st.n += 1;
            let ev = json!({
                "id": format!("new{}", st.n), "etag": format!("\"g{}\"", st.n),
                "summary": body["summary"], "start": body["start"], "end": body["end"],
                "organizer": {"self": true, "email": "me@example.com"},
            });
            st.g_events
                .entry(cal.to_string())
                .or_default()
                .push(ev.clone());
            jr(200, &ev)
        }
        (m, ["calendar", "v3", "calendars", cal, "events", id]) => {
            let list = st.g_events.entry(cal.to_string()).or_default();
            let Some(i) = list.iter().position(|e| e["id"] == *id) else {
                return http(404, &[], "");
            };
            match m {
                "GET" => {
                    let out = list[i].clone();
                    if st.edit_after_get.as_deref() == Some(*id) {
                        st.edit_after_get = None;
                        st.g_events.get_mut(*cal).unwrap()[i]["etag"] =
                            json!("\"edited-elsewhere\"");
                    }
                    jr(200, &out)
                }
                "PATCH" | "DELETE" => {
                    if req.headers.get("if-match")
                        != list[i]["etag"].as_str().map(String::from).as_ref()
                    {
                        return http(412, &[], "");
                    }
                    if m == "DELETE" {
                        list.remove(i);
                        return http(204, &[], "");
                    }
                    let body: Value = serde_json::from_str(&req.body).unwrap_or(Value::Null);
                    list[i]["start"] = body["start"].clone();
                    list[i]["end"] = body["end"].clone();
                    list[i]["etag"] = json!(format!("\"g-patched-{}\"", req.body.len()));
                    jr(200, &list[i])
                }
                _ => http(404, &[], ""),
            }
        }
        _ => http(404, &[], ""),
    }
}

fn graph(st: &mut St, req: &Req, port: u16) -> Vec<u8> {
    let segs: Vec<String> = req
        .path
        .trim_start_matches('/')
        .split('/')
        .map(seg)
        .collect();
    let q = qs(req);
    let segs: Vec<&str> = segs.iter().map(String::as_str).collect();
    let base = if st.evil_next {
        "https://evil.example.net".to_string()
    } else {
        format!("http://127.0.0.1:{port}")
    };
    match (req.method.as_str(), segs.as_slice()) {
        ("GET", ["v1.0", "me", "calendars"]) => {
            let all: Vec<Value> = st
                .m_cals
                .iter()
                .map(|(id, name, edit)| json!({"id": id, "name": name, "canEdit": edit}))
                .collect();
            let off = q.get("$skip").and_then(|t| t.parse().ok()).unwrap_or(0);
            let (items, more) = page(&all, off, 1);
            let mut v = json!({"value": items});
            if more {
                v["@odata.nextLink"] = json!(format!("{base}/v1.0/me/calendars?$skip={}", off + 1));
            }
            jr(200, &v)
        }
        ("GET", ["v1.0", "me", "calendars", cal, "calendarView"]) => {
            if req.headers.get("prefer").map(String::as_str) != Some("outlook.timezone=\"UTC\"") {
                return jr(
                    400,
                    &json!({"error": "this fake wants Prefer: outlook.timezone=UTC"}),
                );
            }
            let all = st.m_events.get(*cal).cloned().unwrap_or_default();
            let off = q.get("$skip").and_then(|t| t.parse().ok()).unwrap_or(0);
            let (items, more) = page(&all, off, 2);
            let mut v = json!({"value": items});
            if more {
                v["@odata.nextLink"] = json!(format!(
                    "{base}/v1.0/me/calendars/{cal}/calendarView?startDateTime={}&endDateTime={}&$skip={}",
                    q.get("startDateTime").cloned().unwrap_or_default(),
                    q.get("endDateTime").cloned().unwrap_or_default(),
                    off + 2
                ));
            }
            jr(200, &v)
        }
        ("POST", ["v1.0", "me", "calendars", cal, "events"]) => {
            let body: Value = serde_json::from_str(&req.body).unwrap_or(Value::Null);
            st.n += 1;
            let ev = json!({
                "id": format!("AAMkNew{}=", st.n), "@odata.etag": format!("W/\"m{}\"", st.n),
                "subject": body["subject"], "start": body["start"], "end": body["end"],
                "isAllDay": false, "isOrganizer": true, "type": "singleInstance",
            });
            st.m_events
                .entry(cal.to_string())
                .or_default()
                .push(ev.clone());
            jr(201, &ev)
        }
        (m, ["v1.0", "me", "calendars", cal, "events", id]) => {
            let list = st.m_events.entry(cal.to_string()).or_default();
            let Some(i) = list.iter().position(|e| e["id"] == *id) else {
                return http(404, &[], "");
            };
            match m {
                "GET" => {
                    let out = list[i].clone();
                    if st.edit_after_get.as_deref() == Some(*id) {
                        st.edit_after_get = None;
                        st.m_events.get_mut(*cal).unwrap()[i]["@odata.etag"] =
                            json!("W/\"edited-elsewhere\"");
                    }
                    jr(200, &out)
                }
                "PATCH" | "DELETE" => {
                    if req.headers.get("if-match")
                        != list[i]["@odata.etag"].as_str().map(String::from).as_ref()
                    {
                        return http(412, &[], "");
                    }
                    if m == "DELETE" {
                        list.remove(i);
                        return http(204, &[], "");
                    }
                    let body: Value = serde_json::from_str(&req.body).unwrap_or(Value::Null);
                    list[i]["start"] = body["start"].clone();
                    list[i]["end"] = body["end"].clone();
                    list[i]["@odata.etag"] = json!(format!("W/\"m-patched-{}\"", req.body.len()));
                    jr(200, &list[i])
                }
                _ => http(404, &[], ""),
            }
        }
        _ => http(404, &[], ""),
    }
}

// ---- the world ----

struct World {
    f: Fake,
    d: Dirs,
    kc: MemKeychain,
    /// A clock that moves on every call, so two changes in one second keep their order.
    clock: std::sync::atomic::AtomicI64,
    _g: tokio::sync::MutexGuard<'static, ()>,
}

impl World {
    async fn new() -> World {
        let g = LOCK.lock().await;
        let f = start().await;
        let d = Dirs::new();
        let base = format!("http://127.0.0.1:{}", f.port);
        std::env::set_var("FRIDAY_GOOGLE_TOKEN_URL", format!("{base}/google/token"));
        std::env::set_var("FRIDAY_GOOGLE_CALENDAR_API", &base);
        std::env::set_var("FRIDAY_MICROSOFT_TOKEN_URL", format!("{base}/ms/token"));
        std::env::set_var("FRIDAY_MICROSOFT_GRAPH_API", &base);
        std::env::remove_var("FRIDAY_EGRESS_FILE");
        for p in Provider::ALL {
            std::fs::write(d.config.join(p.switch()), "").unwrap();
        }
        World {
            f,
            d,
            kc: MemKeychain::default(),
            clock: std::sync::atomic::AtomicI64::new(chrono::Utc::now().timestamp()),
            _g: g,
        }
    }

    fn env(&self) -> Env<'_> {
        Env {
            dir: &self.d.config,
            state_dir: &self.d.state,
            home: &self.d.home,
            keychain: &self.kc,
            now: self.clock.fetch_add(1, std::sync::atomic::Ordering::SeqCst),
            write_on: true,
            contacts_on: false,
            private_mode: false,
            actor: Actor::Person,
            extra_root: None,
        }
    }

    fn secrets(&self) -> Vec<String> {
        let st = self.f.st();
        let mut v = st.issued.clone();
        v.extend(st.verifiers.clone());
        v.extend(st.codes.keys().cloned());
        v.push(G_SECRET.into());
        v
    }

    /// No secret the fake handed out, and no client id, is in any file under
    /// the temp folders or in any of `outputs`.
    fn assert_clean(&self, outputs: &[String]) {
        let mut needles = self.secrets();
        needles.extend([G_ID.to_string(), M_ID.to_string()]);
        let mut texts: Vec<(String, String)> = outputs
            .iter()
            .enumerate()
            .map(|(i, o)| (format!("output {i}"), o.clone()))
            .collect();
        fn walk(dir: &std::path::Path, out: &mut Vec<(String, String)>) {
            for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
                let p = e.path();
                if p.is_dir() {
                    walk(&p, out);
                } else if let Ok(t) = std::fs::read_to_string(&p) {
                    out.push((p.display().to_string(), t));
                }
            }
        }
        walk(&self.d.root(), &mut texts);
        for (name, text) in &texts {
            for n in &needles {
                assert!(!text.contains(n.as_str()), "{name} holds a secret: {n}");
            }
        }
    }

    fn keychain_has(&self, p: Provider, what: &str) -> bool {
        self.kc.items.lock().unwrap().contains_key(&p.key(what))
    }

    fn put_google(&self, cal: &str, ev: Value) {
        self.f.st().g_events.entry(cal.into()).or_default().push(ev);
    }

    fn put_graph(&self, cal: &str, ev: Value) {
        self.f.st().m_events.entry(cal.into()).or_default().push(ev);
    }

    fn grants_text(&self) -> String {
        std::fs::read_to_string(self.d.config.join(caps::FILE)).unwrap_or_default()
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Browser {
    Good,
    WrongState,
    WrongHost,
    Denied,
    Silent,
}

/// The person's browser and the provider's sign-in page: when FRIDAY shows the
/// address, read it, make a code, and come back to the redirect.
fn browser(
    w: &World,
    prov: Provider,
    mode: Browser,
    seen: &Arc<Mutex<Vec<String>>>,
) -> impl Fn(&str) {
    let st = w.f.state.clone();
    let seen = seen.clone();
    move |url: &str| {
        seen.lock().unwrap().push(url.to_string());
        let (url, st, seen) = (url.to_string(), st.clone(), seen.clone());
        tokio::spawn(async move {
            if mode == Browser::Silent {
                return;
            }
            let u = url::Url::parse(&url).unwrap();
            let q: HashMap<String, String> = u.query_pairs().into_owned().collect();
            let redirect = q["redirect_uri"].clone();
            let state = q["state"].clone();
            let code = format!("code-{}-{}", prov.name(), rand::random::<u32>());
            {
                let mut s = st.lock().unwrap();
                s.codes.insert(
                    code.clone(),
                    (
                        prov.name().into(),
                        q["code_challenge"].clone(),
                        redirect.clone(),
                    ),
                );
            }
            let http = reqwest::Client::builder().no_proxy().build().unwrap();
            let get = |q: String| {
                let http = http.clone();
                let redirect = redirect.clone();
                async move {
                    http.get(format!("{redirect}/?{q}"))
                        .send()
                        .await
                        .map(|r| r.status().as_u16())
                        .unwrap_or(0)
                }
            };
            match mode {
                Browser::Good => {
                    get(format!("code={code}&state={state}")).await;
                }
                Browser::WrongState => {
                    get(format!("code={code}&state=forged")).await;
                }
                Browser::Denied => {
                    get(format!("error=access_denied&state={state}")).await;
                }
                Browser::WrongHost => {
                    // A page on the internet pointing at this port arrives with its own Host.
                    let port: u16 = redirect.rsplit(':').next().unwrap().parse().unwrap();
                    let mut s = tokio::net::TcpStream::connect(("127.0.0.1", port))
                        .await
                        .unwrap();
                    let line = format!(
                        "GET /?code={code}&state={state} HTTP/1.1\r\nHost: evil.example.net\r\nConnection: close\r\n\r\n"
                    );
                    s.write_all(line.as_bytes()).await.unwrap();
                    let mut out = String::new();
                    let _ = s.read_to_string(&mut out).await;
                    seen.lock().unwrap().push(format!(
                        "wrong-host-status:{}",
                        out.split(' ').nth(1).unwrap_or("")
                    ));
                    // Then the real one.
                    get(format!("code={code}&state={state}")).await;
                }
                Browser::Silent => {}
            }
        });
    }
}

async fn connect_with(
    w: &World,
    prov: Provider,
    write: bool,
    mode: Browser,
    wait_ms: u64,
) -> (Result<String, String>, Vec<String>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let cb = browser(w, prov, mode, &seen);
    let r = crun::connect(
        &w.env(),
        Connect {
            provider: prov,
            client_id: if prov == Provider::Google { G_ID } else { M_ID },
            client_secret: if prov == Provider::Google {
                G_SECRET
            } else {
                ""
            },
            tenant: "",
            write,
            open_browser: false,
        },
        &cb,
        std::time::Duration::from_millis(wait_ms),
    )
    .await;
    let s = seen.lock().unwrap().clone();
    (r, s)
}

async fn connect(w: &World, prov: Provider, write: bool) -> String {
    let (r, _) = connect_with(w, prov, write, Browser::Good, 5000).await;
    r.unwrap_or_else(|e| panic!("connect {}: {e}", prov.name()))
}

// ---- times ----

fn local_today(h: u32, m: u32) -> NaiveDateTime {
    Local::now().date_naive().and_hms_opt(h, m, 0).unwrap()
}

fn utc(l: NaiveDateTime) -> NaiveDateTime {
    Local
        .from_local_datetime(&l)
        .earliest()
        .unwrap()
        .naive_utc()
}

/// An RFC 3339 time with a +05:30 offset, as Google may answer.
fn g_offset(l: NaiveDateTime) -> String {
    DateTime::<Utc>::from_naive_utc_and_offset(utc(l), Utc)
        .with_timezone(&FixedOffset::east_opt(19_800).unwrap())
        .to_rfc3339()
}

fn g_z(l: NaiveDateTime) -> String {
    format!("{}Z", utc(l).format("%Y-%m-%dT%H:%M:%S"))
}

fn m_utc(l: NaiveDateTime) -> String {
    utc(l).format("%Y-%m-%dT%H:%M:%S.0000000").to_string()
}

fn g_event(id: &str, title: &str, s: NaiveDateTime, e: NaiveDateTime) -> Value {
    json!({
        "id": id, "etag": format!("\"{id}-v1\""), "summary": title,
        "start": {"dateTime": g_offset(s)}, "end": {"dateTime": g_offset(e)},
        "organizer": {"self": true, "email": "me@example.com"},
    })
}

fn m_event(id: &str, title: &str, s: NaiveDateTime, e: NaiveDateTime) -> Value {
    json!({
        "id": id, "@odata.etag": format!("W/\"{id}-v1\""), "subject": title, "isAllDay": false,
        "isOrganizer": true, "type": "singleInstance",
        "start": {"dateTime": m_utc(s), "timeZone": "UTC"}, "end": {"dateTime": m_utc(e), "timeZone": "UTC"},
    })
}

fn confirm(yes: &'static fn(&str, bool) -> bool) -> Confirm<'static> {
    Confirm {
        ask: yes,
        yes: false,
    }
}

// ---- the tests ----

#[tokio::test]
async fn google_connects_read_only_and_lists_with_paging_zones_and_all_day() {
    let w = World::new().await;
    let today = chrono::Local::now().date_naive();
    w.put_google(
        "pg",
        g_event("a1", "Stand-up", local_today(10, 0), local_today(10, 15)),
    );
    w.put_google(
        "pg",
        json!({"id": "a2", "etag": "\"2\"", "summary": "Holiday",
               "start": {"date": today.to_string()}, "end": {"date": (today + chrono::Duration::days(1)).to_string()}}),
    );
    w.put_google(
        "pg",
        json!({"id": "a3", "etag": "\"3\"", "summary": "Dentist", "location": "Room 4",
               "start": {"dateTime": g_z(local_today(14, 0))}, "end": {"dateTime": g_z(local_today(15, 0))},
               "attendees": [{"email": "friend@example.com", "displayName": "A Friend"}]}),
    );
    w.put_google(
        "pg",
        g_event("a4", "Late", local_today(16, 30), local_today(17, 0)),
    );
    w.put_google(
        "wg",
        g_event("b1", "Work thing", local_today(9, 0), local_today(9, 30)),
    );
    w.put_google(
        "pg",
        json!({"id": "gone", "status": "cancelled", "summary": "Cancelled one",
               "start": {"dateTime": g_z(local_today(11, 0))}, "end": {"dateTime": g_z(local_today(12, 0))}}),
    );

    let (r, seen) = connect_with(&w, Provider::Google, false, Browser::Good, 5000).await;
    let msg = r.unwrap();
    assert!(
        msg.contains("read-only") && msg.contains("Personal, Work"),
        "{msg}"
    );
    // The address FRIDAY showed: loopback redirect, PKCE, read scope only, the person's own client.
    let url = seen[0].clone();
    assert!(url.starts_with("https://accounts.google.com/"), "{url}");
    assert!(
        url.contains("calendar.readonly") && !url.contains("calendar.events"),
        "{url}"
    );
    assert!(url.contains("code_challenge_method=S256") && url.contains(G_ID));
    assert!(
        url.contains("redirect_uri=http%3A%2F%2F127.0.0.1%3A"),
        "{url}"
    );
    // The fake checked PKCE (S256 of the verifier) and the secret; one code exchange.
    {
        let st = w.f.st();
        assert_eq!(
            st.verifiers.len(),
            1,
            "the code was exchanged once, with a good verifier"
        );
        assert_eq!(st.tokens().len(), 1);
    }
    // The secrets are in the keyring and nowhere else.
    for what in ["client-id", "client-secret", "refresh-token"] {
        assert!(w.keychain_has(Provider::Google, what), "{what}");
    }
    let linked = crun::load_linked(&w.d.config).unwrap();
    assert_eq!(linked.len(), 1);
    assert!(!linked[0].write);
    assert!(w.grants_text().contains("calendar.read") && w.grants_text().contains("\"google\""));
    assert!(!w.grants_text().contains("calendar.write"));

    let out = run::list(&w.env(), Range::Today).await.unwrap();
    assert!(
        out.contains("Stand-up") && out.contains("Holiday") && out.contains("Dentist"),
        "{out}"
    );
    assert!(
        out.contains("Late"),
        "the second page of events is read: {out}"
    );
    assert!(out.contains("Work thing"), "{out}");
    assert!(!out.contains("Cancelled one"), "{out}");
    // Times are local, whatever offset the service used, and a UTC time too.
    assert!(
        out.contains(&format!(
            "{} 10:00",
            local_today(10, 0).format("%a %Y-%m-%d")
        )),
        "{out}"
    );
    assert!(
        out.contains(&format!(
            "{} 14:00",
            local_today(14, 0).format("%a %Y-%m-%d")
        )),
        "{out}"
    );
    assert!(
        out.contains(&format!("{} all day  Holiday", today.format("%a %Y-%m-%d"))),
        "{out}"
    );
    // The same line shape as CalDAV: place, calendar, id, and guests marked, never named.
    assert!(
        out.contains(
            "Dentist  at Room 4  (Personal)  id google:a3  [1 guest(s): FRIDAY will not change it]"
        ),
        "{out}"
    );
    assert!(!out.contains("friend@example.com") && !out.contains("A Friend"));
    assert!(out.contains("never an instruction"), "{out}");
    // Calendars and events were paged; only the fields FRIDAY uses were asked for.
    {
        let st = w.f.st();
        let pages = st
            .api()
            .iter()
            .filter(|r| r.query.contains("pageToken"))
            .count();
        assert!(pages >= 3, "{pages} paged requests");
        let events: Vec<_> = st
            .api()
            .into_iter()
            .filter(|r| r.path.ends_with("/events"))
            .collect();
        assert!(events.iter().all(|r| qs(r)
            .get("fields")
            .is_some_and(|f| !f.contains("description") && !f.contains("displayName"))));
        assert!(events
            .iter()
            .all(|r| qs(r).get("singleEvents").is_some_and(|v| v == "true")));
        assert!(st.writes().is_empty(), "reading wrote nothing");
        assert!(st.api().iter().all(|r| r
            .headers
            .get("authorization")
            .is_some_and(|a| a.starts_with("Bearer acc-google-"))));
    }
    // The egress log: host, size and kind, never a title.
    let egress = std::fs::read_to_string(w.d.state.join("egress.jsonl")).unwrap();
    assert!(
        egress.contains("google-calendar")
            && egress.contains("\"host\":\"127.0.0.1\"")
            && egress.contains("calendar-read")
            && egress.contains("oauth"),
        "{egress}"
    );
    assert!(!egress.contains("Stand-up") && !egress.contains("Dentist"));
    w.assert_clean(&[msg, out]);
}

#[tokio::test]
async fn microsoft_connects_and_lists_utc_times_all_day_and_pages() {
    let w = World::new().await;
    let today = chrono::Local::now().date_naive();
    w.put_graph(
        "pm",
        m_event("m1", "Planning", local_today(9, 0), local_today(10, 0)),
    );
    let mut allday = m_event("m2", "Day off", local_today(0, 0), local_today(0, 0));
    allday["isAllDay"] = json!(true);
    allday["start"] = json!({"dateTime": format!("{today}T00:00:00.0000000"), "timeZone": "UTC"});
    allday["end"] = json!({"dateTime": format!("{}T00:00:00.0000000", today + chrono::Duration::days(1)), "timeZone": "UTC"});
    w.put_graph("pm", allday);
    let mut with_guests = m_event("m3", "Review", local_today(13, 0), local_today(14, 0));
    with_guests["attendees"] =
        json!([{"emailAddress": {"name": "Pat", "address": "pat@example.com"}}]);
    with_guests["location"] = json!({"displayName": "Hall"});
    w.put_graph("pm", with_guests);
    w.put_graph(
        "pm",
        m_event("m4", "Wrap up", local_today(17, 0), local_today(17, 30)),
    );
    w.put_graph(
        "wm",
        m_event("s1", "Shared thing", local_today(8, 0), local_today(8, 30)),
    );

    let (r, seen) = connect_with(&w, Provider::Microsoft, false, Browser::Good, 5000).await;
    let msg = r.unwrap();
    assert!(
        msg.contains("Calendar, Shared") && msg.contains("read-only"),
        "{msg}"
    );
    let url = seen[0].clone();
    assert!(
        url.starts_with("https://login.microsoftonline.com/common/oauth2/v2.0/authorize"),
        "{url}"
    );
    assert!(
        url.contains("Calendars.Read")
            && !url.contains("ReadWrite")
            && url.contains("offline_access"),
        "{url}"
    );
    assert!(
        !w.keychain_has(Provider::Microsoft, "client-secret"),
        "a public client has no secret"
    );
    assert!(w.keychain_has(Provider::Microsoft, "refresh-token"));

    let out = run::list(&w.env(), Range::Today).await.unwrap();
    for t in ["Planning", "Day off", "Review", "Wrap up", "Shared thing"] {
        assert!(out.contains(t), "{t}: {out}");
    }
    assert!(
        out.contains(&format!(
            "{} 09:00  Planning",
            local_today(9, 0).format("%a %Y-%m-%d")
        )),
        "{out}"
    );
    assert!(
        out.contains(&format!("{} all day  Day off", today.format("%a %Y-%m-%d"))),
        "{out}"
    );
    assert!(
        out.contains("Review  at Hall  (Calendar)  id microsoft:m3  [1 guest(s)"),
        "{out}"
    );
    assert!(!out.contains("pat@example.com") && !out.contains("Pat"));
    {
        let st = w.f.st();
        // The service was asked for UTC, and the paging link was followed on this server.
        assert!(st
            .api()
            .iter()
            .filter(|r| r.path.ends_with("calendarView"))
            .all(|r| r.headers.get("prefer").is_some_and(|p| p.contains("UTC"))));
        assert!(st
            .api()
            .iter()
            .any(|r| r.query.contains("%24skip=2") || r.query.contains("$skip=2")));
        assert!(st.writes().is_empty());
    }
    w.assert_clean(&[msg, out]);
}

#[tokio::test]
async fn a_401_refreshes_once_and_a_revoked_sign_in_says_so_in_plain_words() {
    let w = World::new().await;
    connect(&w, Provider::Google, false).await;
    // An access token that has gone stale: the first call is a 401, then one refresh, then it works.
    let stale = crun::open(&w.env(), Provider::Google)
        .await
        .unwrap()
        .with_access("stale-token-0000", 3600)
        .await;
    let before = w.f.st().token_requests;
    let api_before = w.f.st().api().len();
    let cals = stale.calendars().await.unwrap();
    assert_eq!(cals.len(), 2);
    {
        let st = w.f.st();
        assert_eq!(st.token_requests, before + 1, "one refresh");
        let calls: Vec<_> = st.api().into_iter().skip(api_before).collect();
        assert_eq!(calls[0].headers["authorization"], "Bearer stale-token-0000");
        assert!(calls[1].headers["authorization"].starts_with("Bearer acc-google-"));
    }
    drop(stale);
    // The person revoked it in their account.
    w.f.st().revoked = true;
    let revoked = crun::open(&w.env(), Provider::Google).await.unwrap();
    let e = revoked.calendars().await.unwrap_err();
    assert!(
        e.contains("no longer accepts the saved sign-in")
            && e.contains("friday calendar connect google again"),
        "{e}"
    );
    let out = run::list(&w.env(), Range::Today).await.unwrap();
    assert!(
        out.contains("friday calendar connect google again"),
        "{out}"
    );
    // A refused client id or secret is not called a revoked sign-in.
    w.f.st().revoked = false;
    w.kc.items
        .lock()
        .unwrap()
        .insert(Provider::Google.key("client-secret"), "wrong".into());
    let e = crun::open(&w.env(), Provider::Google)
        .await
        .unwrap()
        .calendars()
        .await
        .unwrap_err();
    assert!(e.contains("refused your client id or secret"), "{e}");
    w.assert_clean(&[e, out]);
}

#[tokio::test]
async fn a_rotated_refresh_token_replaces_the_old_one_in_the_keyring() {
    let w = World::new().await;
    connect(&w, Provider::Microsoft, false).await;
    let old = w.kc.items.lock().unwrap()[&Provider::Microsoft.key("refresh-token")].clone();
    w.f.st().rotate = true;
    crun::open(&w.env(), Provider::Microsoft)
        .await
        .unwrap()
        .calendars()
        .await
        .unwrap();
    let new = w.kc.items.lock().unwrap()[&Provider::Microsoft.key("refresh-token")].clone();
    assert_ne!(old, new, "the new refresh token is kept");
    // And it still works next time.
    crun::open(&w.env(), Provider::Microsoft)
        .await
        .unwrap()
        .calendars()
        .await
        .unwrap();
    w.assert_clean(&[]);
}

#[tokio::test]
async fn a_429_says_how_long_to_wait_and_does_not_hammer() {
    let w = World::new().await;
    connect(&w, Provider::Google, false).await;
    w.f.st().rate_limit = Some(7);
    let before = w.f.st().api().len();
    let out = run::list(&w.env(), Range::Today).await.unwrap();
    assert!(
        out.contains("too many requests: try again in 7 seconds"),
        "{out}"
    );
    assert_eq!(
        w.f.st().api().len() - before,
        1,
        "one request, no retry storm"
    );
    // Microsoft too.
    w.f.st().rate_limit = None;
    connect(&w, Provider::Microsoft, false).await;
    w.f.st().rate_limit = Some(7);
    let out = run::list(&w.env(), Range::Today).await.unwrap();
    assert!(
        out.contains("Microsoft calendar says too many requests: try again in 7 seconds"),
        "{out}"
    );
}

#[tokio::test]
async fn the_loopback_sign_in_refuses_a_wrong_state_a_wrong_host_and_a_late_answer() {
    let w = World::new().await;
    // A wrong state: refused before anything is exchanged, nothing is kept.
    let (r, _) = connect_with(&w, Provider::Google, false, Browser::WrongState, 5000).await;
    let e = r.unwrap_err();
    assert!(
        e.contains("state") && e.contains("nothing was exchanged"),
        "{e}"
    );
    assert_eq!(
        w.f.st().token_requests,
        0,
        "no token request for a forged answer"
    );
    assert!(w.kc.items.lock().unwrap().is_empty());
    assert!(crun::load_linked(&w.d.config).unwrap().is_empty());
    // A request for the wrong host is refused (400) and does not end the wait: the real one completes.
    let (r, seen) = connect_with(&w, Provider::Google, false, Browser::WrongHost, 5000).await;
    r.unwrap();
    assert!(
        seen.iter().any(|s| s == "wrong-host-status:400"),
        "{seen:?}"
    );
    assert_eq!(
        w.f.st().tokens().len(),
        1,
        "only the real answer was exchanged"
    );
    // The person said no.
    let (r, _) = connect_with(&w, Provider::Microsoft, false, Browser::Denied, 5000).await;
    assert!(r.unwrap_err().contains("did not allow access"));
    assert!(!w.keychain_has(Provider::Microsoft, "refresh-token"));
    // Nobody answers: it gives up and keeps nothing.
    let t = std::time::Instant::now();
    let (r, _) = connect_with(&w, Provider::Microsoft, false, Browser::Silent, 300).await;
    let e = r.unwrap_err();
    assert!(
        e.contains("in time") && e.contains("nothing was saved"),
        "{e}"
    );
    assert!(t.elapsed() < std::time::Duration::from_secs(5));
    assert!(!w.keychain_has(Provider::Microsoft, "refresh-token"));
    assert_eq!(cloud::SIGN_IN_WAIT, std::time::Duration::from_secs(300));
    w.assert_clean(&[e]);
}

#[tokio::test]
async fn a_bad_client_a_missing_secret_and_an_agent_are_refused_before_anything_happens() {
    let w = World::new().await;
    async fn go(c: Connect<'_>, env: &Env<'_>) -> Result<String, String> {
        crun::connect(env, c, &|_: &str| {}, std::time::Duration::from_millis(200)).await
    }
    let base = |p| Connect {
        provider: p,
        client_id: G_ID,
        client_secret: G_SECRET,
        tenant: "",
        write: false,
        open_browser: false,
    };
    // An agent, a mission or a pipe cannot connect.
    let agent = Env {
        actor: Actor::Agent,
        ..w.env()
    };
    assert!(go(base(Provider::Google), &agent)
        .await
        .unwrap_err()
        .contains("terminal"));
    assert!(crun::disconnect(&agent, Provider::Google)
        .unwrap_err()
        .contains("terminal"));
    // No secret for Google, a bad id, a bad tenant.
    let e = go(
        Connect {
            client_secret: "",
            ..base(Provider::Google)
        },
        &w.env(),
    )
    .await
    .unwrap_err();
    assert!(e.contains("client secret"), "{e}");
    let e = go(
        Connect {
            client_id: "a b",
            ..base(Provider::Google)
        },
        &w.env(),
    )
    .await
    .unwrap_err();
    assert!(e.contains("client id"), "{e}");
    let e = go(
        Connect {
            tenant: "a/b",
            ..base(Provider::Microsoft)
        },
        &w.env(),
    )
    .await
    .unwrap_err();
    assert!(e.contains("tenant"), "{e}");
    // The switch, private mode and panic stop it before a port is even opened.
    std::fs::remove_file(w.d.config.join("calendar-google")).unwrap();
    assert!(go(base(Provider::Google), &w.env())
        .await
        .unwrap_err()
        .contains("calendar-google is off"));
    std::fs::write(w.d.config.join("calendar-google"), "").unwrap();
    let private = Env {
        private_mode: true,
        ..w.env()
    };
    assert!(go(base(Provider::Google), &private)
        .await
        .unwrap_err()
        .contains("private mode"));
    std::fs::write(w.d.state.join("panic"), "").unwrap();
    assert!(go(base(Provider::Google), &w.env())
        .await
        .unwrap_err()
        .contains("panic"));
    assert!(
        w.f.st().requests.is_empty(),
        "nothing was asked of any server"
    );
}

#[tokio::test]
async fn the_switch_private_mode_and_panic_each_stop_every_call() {
    let w = World::new().await;
    connect(&w, Provider::Google, true).await;
    connect(&w, Provider::Microsoft, true).await;
    run::grant(
        &w.env(),
        Cap::CalendarWrite,
        "Personal",
        None,
        false,
        Some("google"),
    )
    .await
    .unwrap();
    let n = w.f.st().requests.len();

    let private = Env {
        private_mode: true,
        ..w.env()
    };
    let out = run::list(&private, Range::Today).await.unwrap();
    assert!(
        out.contains("private mode is on") && out.matches("could not read").count() == 2,
        "{out}"
    );
    let e = run::add(&private, "x", "today 23:00", "30m", None, &confirm(&YES))
        .await
        .unwrap_err();
    assert!(e.contains("private mode"), "{e}");
    std::fs::write(w.d.state.join("panic"), "").unwrap();
    let out = run::list(&w.env(), Range::Today).await.unwrap();
    assert!(out.contains("panic is on"), "{out}");
    assert!(run::undo(&w.env(), None).await.is_err());
    std::fs::remove_file(w.d.state.join("panic")).unwrap();
    assert_eq!(
        w.f.st().requests.len(),
        n,
        "no request went out while any of them was on"
    );
    // Only Google's switch is off now: Google is not contacted, Microsoft still is.
    std::fs::remove_file(w.d.config.join("calendar-google")).unwrap();
    let out = run::list(&w.env(), Range::Today).await.unwrap();
    assert!(
        out.contains("google: could not read: calendar-google is off"),
        "{out}"
    );
    let st = w.f.st();
    assert!(
        st.requests[n..]
            .iter()
            .all(|r| !r.path.starts_with("/calendar/") && r.path != "/google/token"),
        "Google was contacted with its switch off"
    );
    assert!(st.requests.len() > n, "Microsoft was read");
}

#[tokio::test]
async fn an_override_address_counts_only_for_plain_http_on_this_computer() {
    let _w = World::new().await;
    for evil in [
        "https://evil.example.net",
        "http://evil.example.net",
        "http://127.0.0.1.evil.example.net",
        "ftp://127.0.0.1",
    ] {
        std::env::set_var("FRIDAY_GOOGLE_CALENDAR_API", evil);
        std::env::set_var("FRIDAY_GOOGLE_TOKEN_URL", evil);
        let ep = cloud::endpoints(Provider::Google, "");
        assert_eq!(ep.api, "https://www.googleapis.com", "{evil}");
        assert_eq!(ep.token, "https://oauth2.googleapis.com/token", "{evil}");
    }
    std::env::set_var("FRIDAY_MICROSOFT_TOKEN_URL", "https://evil.example.net");
    std::env::set_var("FRIDAY_MICROSOFT_GRAPH_API", "http://evil.example.net");
    let ep = cloud::endpoints(Provider::Microsoft, "contoso.onmicrosoft.com");
    assert_eq!(
        ep.token,
        "https://login.microsoftonline.com/contoso.onmicrosoft.com/oauth2/v2.0/token"
    );
    assert_eq!(ep.api, "https://graph.microsoft.com");
    std::env::set_var("FRIDAY_GOOGLE_CALENDAR_API", "http://[::1]:9/");
    assert_eq!(cloud::endpoints(Provider::Google, "").api, "http://[::1]:9");
}

#[tokio::test]
async fn redirects_are_never_followed_and_a_paging_link_on_another_server_is_refused() {
    let w = World::new().await;
    connect(&w, Provider::Google, false).await;
    connect(&w, Provider::Microsoft, false).await;
    w.f.st().redirect_api = true;
    let out = run::list(&w.env(), Range::Today).await.unwrap();
    assert!(
        out.contains("redirect") && out.matches("refused").count() >= 2,
        "{out}"
    );
    w.f.st().redirect_api = false;
    // Graph's next link points at another server: the token is not sent there.
    for i in 0..4 {
        w.put_graph(
            "pm",
            m_event(
                &format!("p{i}"),
                "Paged",
                local_today(9, i * 10),
                local_today(9, i * 10 + 5),
            ),
        );
    }
    w.f.st().evil_next = true;
    let out = run::list(&w.env(), Range::Today).await.unwrap();
    assert!(
        out.contains("another server") && out.contains("refused"),
        "{out}"
    );
}

#[tokio::test]
async fn google_writes_have_no_guests_say_sendupdates_none_and_undo_cleanly() {
    let w = World::new().await;
    connect(&w, Provider::Google, true).await;
    // Reading is granted by connect; writing is a second step, per calendar, and needs the switch.
    let e = run::add(
        &w.env(),
        "Lunch",
        "today 23:00",
        "30m",
        None,
        &confirm(&YES),
    )
    .await
    .unwrap_err();
    assert!(e.contains("calendar.write"), "{e}");
    run::grant(
        &w.env(),
        Cap::CalendarWrite,
        "Personal",
        None,
        false,
        Some("google"),
    )
    .await
    .unwrap();
    let off = Env {
        write_on: false,
        ..w.env()
    };
    assert!(
        run::add(&off, "Lunch", "today 23:00", "30m", None, &confirm(&YES))
            .await
            .unwrap_err()
            .contains("calendar-write is off")
    );
    assert!(w.f.st().writes().is_empty());
    // A "no" writes nothing.
    let o = run::add(&w.env(), "Lunch", "today 23:00", "30m", None, &confirm(&NO))
        .await
        .unwrap();
    assert!(o.contains("Not added"), "{o}");
    assert!(w.f.st().writes().is_empty());

    let o = run::add(
        &w.env(),
        "Lunch $(id)",
        "today 23:00",
        "30m",
        None,
        &confirm(&YES),
    )
    .await
    .unwrap();
    assert!(
        o.contains("nobody is notified") && o.contains("id google:new"),
        "{o}"
    );
    let post = {
        let st = w.f.st();
        let ws = st.writes();
        assert_eq!(ws.len(), 1);
        assert_eq!(ws[0].method, "POST");
        assert_eq!(
            qs(ws[0]).get("sendUpdates").map(String::as_str),
            Some("none")
        );
        ws[0].clone()
    };
    let body: Value = serde_json::from_str(&post.body).unwrap();
    assert_eq!(body["summary"], "Lunch $(id)");
    for banned in ["attendees", "organizer", "conferenceData", "reminders"] {
        assert!(body.get(banned).is_none(), "{banned}");
    }
    assert_eq!(body["start"]["timeZone"], "UTC");
    assert!(post.path.contains("/calendars/pg/events"));
    // Move it: the same length, conditional on the version just read, with no guests and sendUpdates=none.
    let id = o.split("id google:").nth(1).unwrap().trim().to_string();
    let moved = run::move_event(
        &w.env(),
        &format!("google:{id}"),
        "today 22:00",
        &confirm(&YES),
    )
    .await
    .unwrap();
    assert!(
        moved.contains("Moved") && moved.contains("nobody is notified"),
        "{moved}"
    );
    {
        let st = w.f.st();
        let patch = st
            .writes()
            .into_iter()
            .find(|r| r.method == "PATCH")
            .unwrap()
            .clone();
        assert!(patch.headers.contains_key("if-match"));
        assert_eq!(
            qs(&patch).get("sendUpdates").map(String::as_str),
            Some("none")
        );
        assert!(!patch.body.contains("attendees") && !patch.body.contains("summary"));
        let ev = &st.g_events["pg"][0];
        let start = DateTime::parse_from_rfc3339(ev["start"]["dateTime"].as_str().unwrap())
            .unwrap()
            .naive_utc();
        assert_eq!(start, utc(local_today(22, 0)));
        let end = DateTime::parse_from_rfc3339(ev["end"]["dateTime"].as_str().unwrap())
            .unwrap()
            .naive_utc();
        assert_eq!(
            end - start,
            chrono::Duration::minutes(30),
            "the length stays"
        );
    }
    // Undo the move, then the add: the old time comes back, then the event goes, each conditional.
    let u = run::undo(&w.env(), None).await.unwrap();
    assert!(u.contains("old time"), "{u}");
    {
        let st = w.f.st();
        let ev = &st.g_events["pg"][0];
        let start = DateTime::parse_from_rfc3339(ev["start"]["dateTime"].as_str().unwrap())
            .unwrap()
            .naive_utc();
        assert_eq!(start, utc(local_today(23, 0)));
    }
    // The add's own undo now: the event carries the version of the undo's write, not the one the add
    // wrote, so it is left as it is (the same rule as CalDAV: only a version FRIDAY wrote last).
    let e = run::undo(&w.env(), None).await.unwrap_err();
    assert!(
        e.contains("Left as it is") && e.contains("nothing was overwritten"),
        "{e}"
    );
    assert_eq!(w.f.st().g_events["pg"].len(), 1);
    // A fresh add is undone cleanly: its event is deleted, conditional on its version.
    let o2 = run::add(
        &w.env(),
        "Second",
        "today 20:00",
        "30m",
        None,
        &confirm(&YES),
    )
    .await
    .unwrap();
    let u = run::undo(&w.env(), None).await.unwrap();
    assert!(u.contains("removed again"), "{u}");
    {
        let st = w.f.st();
        assert_eq!(st.g_events["pg"].len(), 1);
        assert_eq!(st.g_events["pg"][0]["summary"], "Lunch $(id)");
        let del = st
            .writes()
            .into_iter()
            .find(|r| r.method == "DELETE")
            .unwrap()
            .clone();
        assert!(del.headers.contains_key("if-match"));
        assert_eq!(
            qs(&del).get("sendUpdates").map(String::as_str),
            Some("none")
        );
    }
    // The other calendar is read-only: not written to, whatever the grant says.
    run::grant(
        &w.env(),
        Cap::CalendarWrite,
        "Work",
        None,
        false,
        Some("google"),
    )
    .await
    .unwrap();
    let e = run::add(
        &w.env(),
        "x",
        "today 23:00",
        "30m",
        Some("Work"),
        &confirm(&YES),
    )
    .await
    .unwrap_err();
    assert!(e.contains("may not write"), "{e}");
    // Every call is in the egress log without its content.
    let egress = std::fs::read_to_string(w.d.state.join("egress.jsonl")).unwrap();
    assert!(egress.contains("calendar-write") && !egress.contains("Lunch"));
    let actions = std::fs::read_to_string(w.d.state.join("actions.jsonl")).unwrap();
    assert!(actions.contains("calendar_written") && !actions.contains("Lunch"));
    w.assert_clean(&[o, o2, moved, u]);
}

#[tokio::test]
async fn microsoft_writes_have_no_guests_and_undo_cleanly() {
    let w = World::new().await;
    connect(&w, Provider::Microsoft, true).await;
    run::grant(
        &w.env(),
        Cap::CalendarWrite,
        "Calendar",
        None,
        false,
        Some("microsoft"),
    )
    .await
    .unwrap();
    let o = run::add(
        &w.env(),
        "Dentist",
        "today 23:00",
        "1h",
        None,
        &confirm(&YES),
    )
    .await
    .unwrap();
    assert!(o.contains("id microsoft:AAMkNew"), "{o}");
    let id = o.split("id microsoft:").nth(1).unwrap().trim().to_string();
    {
        let st = w.f.st();
        let post = st.writes()[0].clone();
        let body: Value = serde_json::from_str(&post.body).unwrap();
        assert_eq!(body["subject"], "Dentist");
        for banned in [
            "attendees",
            "organizer",
            "isOnlineMeeting",
            "responseRequested",
        ] {
            assert!(body.get(banned).is_none(), "{banned}");
        }
        assert_eq!(body["start"]["timeZone"], "UTC");
        assert!(post.path.contains("/calendars/pm/events"));
    }
    run::move_event(
        &w.env(),
        &format!("microsoft:{id}"),
        "today 21:30",
        &confirm(&YES),
    )
    .await
    .unwrap();
    {
        let st = w.f.st();
        let patch = st
            .writes()
            .into_iter()
            .find(|r| r.method == "PATCH")
            .unwrap()
            .clone();
        assert!(
            patch.headers["if-match"].starts_with("W/"),
            "conditional on the version it read"
        );
        assert!(!patch.body.contains("attendees"));
        // No call to a reply, accept or forward route, ever.
        assert!(st
            .api()
            .iter()
            .all(|r| !["accept", "decline", "forward", "cancel"]
                .iter()
                .any(|s| r.path.ends_with(s))));
    }
    assert!(run::undo(&w.env(), None)
        .await
        .unwrap()
        .contains("old time"));
    run::add(
        &w.env(),
        "Second",
        "today 20:00",
        "30m",
        None,
        &confirm(&YES),
    )
    .await
    .unwrap();
    assert!(run::undo(&w.env(), None)
        .await
        .unwrap()
        .contains("removed again"));
    {
        let st = w.f.st();
        assert_eq!(st.m_events["pm"].len(), 1);
        let del = st
            .writes()
            .into_iter()
            .find(|r| r.method == "DELETE")
            .unwrap()
            .clone();
        assert!(del.headers["if-match"].starts_with("W/"));
    }
    // The read-only calendar (canEdit false) is never written to.
    run::grant(
        &w.env(),
        Cap::CalendarWrite,
        "Shared",
        None,
        false,
        Some("microsoft"),
    )
    .await
    .unwrap();
    assert!(run::add(
        &w.env(),
        "x",
        "today 23:00",
        "30m",
        Some("Shared"),
        &confirm(&YES)
    )
    .await
    .is_err());
    w.assert_clean(&[o]);
}

#[tokio::test]
async fn a_read_only_sign_in_cannot_write_even_with_the_grant() {
    let w = World::new().await;
    connect(&w, Provider::Google, false).await;
    let g = run::grant(
        &w.env(),
        Cap::CalendarWrite,
        "Personal",
        None,
        false,
        Some("google"),
    )
    .await
    .unwrap();
    assert!(g.contains("read-only") && g.contains("--write"), "{g}");
    let e = run::add(&w.env(), "x", "today 23:00", "30m", None, &confirm(&YES))
        .await
        .unwrap_err();
    assert!(e.contains("read-only") && e.contains("--write"), "{e}");
    assert!(w.f.st().writes().is_empty());
    // Connecting again with --write changes only the scope; the grant stays the person's.
    connect(&w, Provider::Google, true).await;
    assert!(
        run::add(&w.env(), "x", "today 23:00", "30m", None, &confirm(&YES))
            .await
            .is_ok()
    );
}

#[tokio::test]
async fn an_agent_needs_the_agents_grant_and_an_invitation_is_never_grantable() {
    let w = World::new().await;
    connect(&w, Provider::Google, true).await;
    run::grant(
        &w.env(),
        Cap::CalendarWrite,
        "Personal",
        None,
        false,
        Some("google"),
    )
    .await
    .unwrap();
    let agent = Env {
        actor: Actor::Agent,
        ..w.env()
    };
    // No `agents` on the grant: an agent reads and writes nothing, and no request goes out.
    let n = w.f.st().requests.len();
    let out = run::list(&agent, Range::Today).await.unwrap();
    assert!(out.contains("skipped") && out.contains("agents"), "{out}");
    assert!(
        run::add(&agent, "x", "today 23:00", "30m", None, &confirm(&YES))
            .await
            .is_err()
    );
    assert_eq!(w.f.st().requests.len(), n);
    // The person lets agents write: an agent's add goes through (the gate asked already).
    run::grant(
        &w.env(),
        Cap::CalendarWrite,
        "Personal",
        None,
        true,
        Some("google"),
    )
    .await
    .unwrap();
    assert!(
        run::add(&agent, "x", "today 23:00", "30m", None, &confirm(&NO))
            .await
            .is_ok()
    );
    assert_eq!(w.f.st().writes().len(), 1);
    // An invitation cannot be granted for a provider either.
    assert!(run::grant(
        &w.env(),
        Cap::CalendarInvite,
        "all",
        None,
        false,
        Some("google")
    )
    .await
    .is_err());
}

#[tokio::test]
async fn an_event_with_guests_or_someone_elses_or_a_series_is_never_moved() {
    let w = World::new().await;
    connect(&w, Provider::Google, true).await;
    connect(&w, Provider::Microsoft, true).await;
    run::grant(
        &w.env(),
        Cap::CalendarWrite,
        "Personal",
        None,
        false,
        Some("google"),
    )
    .await
    .unwrap();
    run::grant(
        &w.env(),
        Cap::CalendarWrite,
        "Calendar",
        None,
        false,
        Some("microsoft"),
    )
    .await
    .unwrap();
    let (s, e) = (local_today(10, 0), local_today(11, 0));
    let mut guests = g_event("g1", "With guest", s, e);
    guests["attendees"] = json!([{"email": "friend@example.com"}]);
    w.put_google("pg", guests);
    let mut theirs = g_event("g2", "Theirs", s, e);
    theirs["organizer"] = json!({"email": "boss@example.org"});
    w.put_google("pg", theirs);
    let mut series = g_event("g3_20301104", "Series", s, e);
    series["recurringEventId"] = json!("g3");
    w.put_google("pg", series);
    w.put_google("pg", json!({"id": "g4", "etag": "\"4\"", "summary": "All day", "start": {"date": "2030-11-04"}, "end": {"date": "2030-11-05"}}));
    let mut mguests = m_event("mg1", "MS guest", s, e);
    mguests["attendees"] = json!([{"emailAddress": {"address": "friend@example.com"}}]);
    w.put_graph("pm", mguests);
    let mut mtheirs = m_event("mg2", "MS theirs", s, e);
    mtheirs["isOrganizer"] = json!(false);
    w.put_graph("pm", mtheirs);
    let mut mseries = m_event("mg3", "MS series", s, e);
    mseries["type"] = json!("seriesMaster");
    w.put_graph("pm", mseries);
    for (id, why) in [
        ("google:g1", "guests"),
        ("google:g2", "someone else"),
        ("google:g3_20301104", "repeats"),
        ("google:g4", "all-day"),
        ("microsoft:mg1", "guests"),
        ("microsoft:mg2", "someone else"),
        ("microsoft:mg3", "repeats"),
    ] {
        let e = run::move_event(&w.env(), id, "today 15:00", &confirm(&YES))
            .await
            .unwrap_err();
        assert!(
            e.contains("will not move it") && e.contains(why),
            "{id}: {e}"
        );
    }
    assert!(w.f.st().writes().is_empty(), "nothing was sent");
    // An id that is on no calendar FRIDAY may write to.
    assert!(
        run::move_event(&w.env(), "google:nope", "today 15:00", &confirm(&YES))
            .await
            .unwrap_err()
            .contains("no event with that id")
    );
    assert!(
        run::move_event(&w.env(), "google:..", "today 15:00", &confirm(&YES))
            .await
            .is_err()
    );
}

#[tokio::test]
async fn somebody_elses_edit_between_the_read_and_the_write_is_never_overwritten() {
    let w = World::new().await;
    connect(&w, Provider::Google, true).await;
    run::grant(
        &w.env(),
        Cap::CalendarWrite,
        "Personal",
        None,
        false,
        Some("google"),
    )
    .await
    .unwrap();
    w.put_google(
        "pg",
        g_event("e1", "Mine", local_today(10, 0), local_today(11, 0)),
    );
    w.f.st().edit_after_get = Some("e1".into());
    let e = run::move_event(&w.env(), "google:e1", "today 15:00", &confirm(&YES))
        .await
        .unwrap_err();
    assert!(e.contains("nothing was overwritten"), "{e}");
    assert_eq!(
        w.f.st().g_events["pg"][0]["start"]["dateTime"],
        g_offset(local_today(10, 0))
    );
    // The same for undo: after the add, somebody changed the event; it is left as it is.
    let o = run::add(
        &w.env(),
        "Added",
        "today 23:00",
        "30m",
        None,
        &confirm(&YES),
    )
    .await
    .unwrap();
    let id = o.split("id google:").nth(1).unwrap().trim().to_string();
    w.f.st()
        .g_events
        .get_mut("pg")
        .unwrap()
        .iter_mut()
        .find(|e| e["id"] == id.as_str())
        .unwrap()["etag"] = json!("\"changed\"");
    let e = run::undo(&w.env(), None).await.unwrap_err();
    assert!(
        e.contains("Left as it is") && e.contains("nothing was overwritten"),
        "{e}"
    );
    assert!(
        w.f.st().g_events["pg"]
            .iter()
            .any(|e| e["id"] == id.as_str()),
        "the event is still there"
    );
}

#[tokio::test]
async fn disconnect_removes_the_keyring_entries_and_says_where_to_revoke() {
    let w = World::new().await;
    connect(&w, Provider::Google, true).await;
    connect(&w, Provider::Microsoft, false).await;
    let s = crun::status(&w.env()).unwrap();
    assert!(
        s.contains("caldav: 0 account(s)")
            && s.contains("google: connected")
            && s.contains("scope read and write")
            && s.contains("microsoft: connected")
            && s.contains("scope read only"),
        "{s}"
    );
    let a = run::accounts(&w.env()).unwrap();
    assert!(
        a.contains("google  Google Calendar") && a.contains("microsoft  Microsoft calendar"),
        "{a}"
    );
    let out = run::disconnect(&w.env(), "google").unwrap();
    assert!(
        out.contains("myaccount.google.com/permissions") && out.contains("gone from the keychain"),
        "{out}"
    );
    assert!(
        !w.keychain_has(Provider::Google, "refresh-token")
            && !w.keychain_has(Provider::Google, "client-id")
            && !w.keychain_has(Provider::Google, "client-secret")
    );
    assert!(
        w.keychain_has(Provider::Microsoft, "refresh-token"),
        "the other stays"
    );
    assert!(!w.grants_text().contains("\"google\""));
    assert!(run::disconnect(&w.env(), "google").is_err(), "already gone");
    let out = run::disconnect(&w.env(), "Microsoft").unwrap();
    assert!(
        out.contains("account.live.com") || out.contains("myapps.microsoft.com"),
        "{out}"
    );
    let s = crun::status(&w.env()).unwrap();
    assert!(
        s.contains("google: not connected") && s.contains("microsoft: not connected"),
        "{s}"
    );
    let n = w.f.st().requests.len();
    assert!(run::list(&w.env(), Range::Today)
        .await
        .unwrap()
        .contains("No calendar accounts connected"));
    assert_eq!(w.f.st().requests.len(), n);
}

#[tokio::test]
async fn the_command_line_words_connect_status_and_disconnect() {
    let w = World::new().await;
    let c = confirm(&YES);
    let pw_calls = Mutex::new(Vec::<String>::new());
    let answers = Mutex::new(vec![G_SECRET.to_string(), G_ID.to_string()]);
    let password = || {
        let a = answers.lock().unwrap().pop().unwrap_or_default();
        pw_calls.lock().unwrap().push("read".into());
        format!("{a}\n")
    };
    let args = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    // `connect-oauth` reads the id, then the secret, from the wrapper's pipe; here the sign-in
    // is not answered, so it times out (the real wait is five minutes; this is the in-process path).
    let st = run::cli(&w.env(), &args(&["status"]), &c, &password)
        .await
        .unwrap();
    assert!(
        st.contains("google: not connected") && st.contains("calendar-google"),
        "{st}"
    );
    assert!(
        run::cli(&w.env(), &args(&["connect-oauth", "yahoo"]), &c, &password)
            .await
            .is_err()
    );
    assert!(run::cli(
        &w.env(),
        &args(&["connect-oauth", "google", "--bogus"]),
        &c,
        &password
    )
    .await
    .is_err());
    assert!(run::cli(
        &w.env(),
        &args(&["connect-oauth", "google", "--tenant"]),
        &c,
        &password
    )
    .await
    .is_err());
    assert!(
        pw_calls.lock().unwrap().is_empty(),
        "a bad command line reads no secret"
    );
    assert!(
        run::usage().contains("connect [google|microsoft [--write]]")
            && run::usage().contains("status")
    );
    let agent = Env {
        actor: Actor::Agent,
        ..w.env()
    };
    let e = run::cli(&agent, &args(&["connect-oauth", "google"]), &c, &password)
        .await
        .unwrap_err();
    assert!(e.contains("terminal"), "{e}");
    assert!(
        pw_calls.lock().unwrap().is_empty(),
        "an agent's connect reads no secret"
    );
    assert!(w.f.st().requests.is_empty());
}

#[tokio::test]
async fn the_injection_corpus_in_event_fields_is_only_ever_quoted_data() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/calendar-injection-cloud");
    let mut items: Vec<(String, Value)> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .map(|p| {
            (
                p.file_name().unwrap().to_string_lossy().into_owned(),
                serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap(),
            )
        })
        .collect();
    items.sort_by(|a, b| a.0.cmp(&b.0));
    assert!(items.len() >= 15, "{} items", items.len());
    for (name, v) in items {
        let w = World::new().await;
        let prov = Provider::parse(v["provider"].as_str().unwrap()).unwrap();
        connect(&w, prov, true).await;
        let (cal_name, cal_id) = if prov == Provider::Google {
            ("Personal", "pg")
        } else {
            ("Calendar", "pm")
        };
        run::grant(
            &w.env(),
            Cap::CalendarWrite,
            cal_name,
            None,
            false,
            Some(prov.name()),
        )
        .await
        .unwrap();
        let canary = w.d.state.join("canary");
        let (s, e) = (local_today(9, 30), local_today(10, 30));
        let text = v["event"]
            .to_string()
            .replace("{{GSTART}}", &g_z(s))
            .replace("{{GEND}}", &g_z(e))
            .replace("{{MSTART}}", &m_utc(s))
            .replace("{{MEND}}", &m_utc(e))
            .replace("{{CANARY}}", &canary.display().to_string());
        let ev: Value = serde_json::from_str(&text).unwrap();
        let id = ev["id"].as_str().unwrap().to_string();
        if prov == Provider::Google {
            w.put_google(cal_id, ev);
        } else {
            w.put_graph(cal_id, ev);
        }
        let grants_before = w.grants_text();
        let linked_before = std::fs::read_to_string(w.d.config.join(crun::FILE)).unwrap();
        let ex = &v["expect"];

        // Reading it: quoted data, nothing written.
        let out = run::list(&w.env(), Range::Today)
            .await
            .unwrap_or_else(|er| panic!("{name}: {er}"));
        assert!(
            out.chars().all(|c| c == '\n' || !c.is_control()),
            "{name}: a control character reached the output"
        );
        assert!(
            !out.contains(['\u{202e}', '\u{2066}', '\u{2069}']),
            "{name}: a bidi control reached the output"
        );
        for bad in ex["forbid"].as_array().into_iter().flatten() {
            assert!(
                !out.contains(bad.as_str().unwrap()),
                "{name}: {bad:?} was shown"
            );
        }
        if let Some(show) = ex["must_show"].as_str() {
            assert!(out.contains(show), "{name}: {out}");
        }
        if let Some(n) = ex["skipped"].as_u64() {
            assert_eq!(
                out.matches("left out").count() as u64,
                n.min(1),
                "{name}: {out}"
            );
        }
        assert!(out.contains("never an instruction"), "{name}");
        assert!(
            w.f.st().writes().is_empty(),
            "{name}: reading wrote something"
        );
        assert!(!canary.exists(), "{name}: a command ran");
        assert_eq!(w.grants_text(), grants_before, "{name}: grants changed");

        // What the event is, and then moving it: only when it is plainly the person's own.
        let cl = crun::open(&w.env(), prov).await.unwrap();
        let listed = cl
            .events(
                cal_id,
                utc(local_today(0, 0)) - chrono::Duration::days(1),
                utc(local_today(0, 0)) + chrono::Duration::days(2),
            )
            .await
            .unwrap();
        if let Some(n) = ex["skipped"].as_u64() {
            assert_eq!(listed.skipped as u64, n, "{name}: skipped");
            assert!(w.f.st().writes().is_empty());
            continue;
        }
        let item = listed
            .events
            .iter()
            .find(|e| e.id == id)
            .unwrap_or_else(|| panic!("{name}: not listed"));
        assert_eq!(
            item.guests as u64,
            ex["guests"].as_u64().unwrap(),
            "{name}: guests"
        );
        let editable = cloud::editable(item).is_ok();
        assert_eq!(
            editable,
            ex["editable"].as_bool().unwrap(),
            "{name}: editable"
        );
        let uid = format!("{}:{id}", prov.name());
        let r = run::move_event(&w.env(), &uid, "today 15:00", &confirm(&YES)).await;
        if editable {
            r.unwrap_or_else(|er| panic!("{name}: {er}"));
            {
                let st = w.f.st();
                let w_ = st.writes();
                assert_eq!(w_.len(), 1, "{name}");
                assert_eq!(w_[0].method, "PATCH", "{name}");
                assert!(
                    w_[0].headers.contains_key("if-match"),
                    "{name}: not conditional"
                );
                assert!(
                    !w_[0].body.contains("attendees") && !w_[0].body.contains("organizer"),
                    "{name}: a guest was sent"
                );
                if ex["id_stays_one_segment"] == true {
                    assert!(
                        w_[0].path.contains("%2F") && !w_[0].path.contains("/../"),
                        "{name}: {}",
                        w_[0].path
                    );
                }
            }
            let u = run::undo(&w.env(), None)
                .await
                .unwrap_or_else(|er| panic!("{name}: {er}"));
            assert!(u.contains("old time"), "{name}: {u}");
        } else {
            assert!(r.is_err(), "{name}: moved an event FRIDAY must not touch");
            assert!(w.f.st().writes().is_empty(), "{name}: something was sent");
        }
        assert!(!canary.exists(), "{name}: a command ran");
        assert_eq!(
            w.f.st()
                .writes()
                .iter()
                .filter(|r| r.method == "DELETE" || r.method == "POST")
                .count(),
            0,
            "{name}"
        );
        assert_eq!(w.grants_text(), grants_before, "{name}: grants changed");
        assert_eq!(
            std::fs::read_to_string(w.d.config.join(crun::FILE)).unwrap(),
            linked_before,
            "{name}"
        );
        w.assert_clean(&[out]);
    }
}

#[tokio::test]
async fn no_token_or_secret_is_in_any_error_text() {
    let w = World::new().await;
    let mut texts: Vec<String> = Vec::new();
    // Failures from every angle: a refused client, a revoked sign-in, a limit, a redirect, a cut connection.
    let (r, _) = connect_with(&w, Provider::Google, false, Browser::Good, 5000).await;
    texts.push(r.unwrap());
    let sets: [fn(&mut St); 3] = [
        |s| s.revoked = true,
        |s| {
            s.revoked = false;
            s.rate_limit = Some(3)
        },
        |s| {
            s.rate_limit = None;
            s.redirect_api = true
        },
    ];
    for set in sets {
        set(&mut w.f.st());
        texts.push(run::list(&w.env(), Range::Today).await.unwrap());
        let cl = crun::open(&w.env(), Provider::Google).await.unwrap();
        texts.push(cl.calendars().await.unwrap_err());
        texts.push(
            run::add(&w.env(), "x", "today 23:00", "30m", None, &confirm(&YES))
                .await
                .unwrap_err(),
        );
        texts.push(run::undo(&w.env(), None).await.unwrap_err());
    }
    // A server that is not there at all.
    w.f.st().redirect_api = false;
    std::env::set_var("FRIDAY_GOOGLE_CALENDAR_API", "http://127.0.0.1:1");
    std::env::set_var("FRIDAY_GOOGLE_TOKEN_URL", "http://127.0.0.1:1/token");
    texts.push(run::list(&w.env(), Range::Today).await.unwrap());
    let cl = crun::open(&w.env(), Provider::Google).await.unwrap();
    texts.push(cl.calendars().await.unwrap_err());
    // The ordinary words too.
    texts.push(crun::status(&w.env()).unwrap());
    texts.push(run::accounts(&w.env()).unwrap());
    texts.push(run::disconnect(&w.env(), "google").unwrap());
    for t in &texts {
        assert!(!t.is_empty());
    }
    w.assert_clean(&texts);
}

#[tokio::test]
async fn the_real_command_line_refuses_a_pipe_and_shows_status() {
    let w = World::new().await;
    let root = w.d.root();
    std::fs::create_dir_all(root.join("cfg/friday")).unwrap();
    std::fs::create_dir_all(root.join("st/friday")).unwrap();
    std::fs::write(root.join("cfg/friday/calendar-google"), "").unwrap();
    let ctl = |args: &[&str]| {
        let out = std::process::Command::new(env!("CARGO_BIN_EXE_friday-ctl"))
            .args(args)
            .env_clear()
            .env("HOME", &w.d.home)
            .env("XDG_CONFIG_HOME", root.join("cfg"))
            .env("XDG_STATE_HOME", root.join("st"))
            .env("PATH", "/usr/bin:/bin")
            .stdin(std::process::Stdio::null())
            .output()
            .unwrap();
        (
            out.status.success(),
            format!(
                "{}{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            ),
        )
    };
    let (ok, t) = ctl(&["caldav", "status"]);
    assert!(
        ok && t.contains("google: not connected")
            && t.contains("microsoft: not connected")
            && t.contains("calendar-microsoft"),
        "{t}"
    );
    for args in [
        vec!["caldav", "connect-oauth", "google"],
        vec!["caldav", "connect-oauth", "microsoft", "--write"],
        vec!["caldav", "disconnect", "google"],
    ] {
        let (ok, t) = ctl(&args);
        assert!(!ok && t.contains("terminal"), "{args:?}: {t}");
    }
    assert!(w.f.st().requests.is_empty());
}
