//! An in-process CalDAV and CardDAV server for the tests: plain HTTP on
//! 127.0.0.1 (or TLS with a throwaway certificate), a few paths, minimal
//! PROPFIND, REPORT, GET, PUT and DELETE with ETags, Basic login, and a record
//! of every request. No real server, no real account, nothing leaves this
//! computer. Example addresses only.
#![allow(dead_code)]

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};

use friday_mobile::secrets::Keychain;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::TcpListener;

pub const USER: &str = "alice@example.com";
pub const PASS: &str = "fake-app-password-0000";
pub const CAL: &str = "/dav/cal/alice/personal/";
pub const WORK: &str = "/dav/cal/alice/work/";
pub const BOOK: &str = "/dav/card/alice/contacts/";

#[derive(Clone, Debug)]
pub struct Obj {
    pub etag: String,
    pub body: String,
}

#[derive(Clone, Debug)]
pub struct Req {
    pub method: String,
    pub path: String,
    pub headers: HashMap<String, String>,
    pub body: String,
}

#[derive(Default)]
pub struct State {
    pub objects: BTreeMap<String, Obj>,
    pub requests: Vec<Req>,
    counter: u64,
    /// `/.well-known/caldav` answers 301 to `/dav/`.
    pub well_known: bool,
    /// An answer's hrefs point at another server.
    pub evil_href: bool,
    /// The home redirect points at another server.
    pub evil_redirect: bool,
    /// REPORT answers with this many bytes of padding in each calendar-data.
    pub pad: usize,
    /// PUT answers without an ETag header.
    pub no_etag_on_put: bool,
    /// After the next GET of this path, somebody else edits it (the body given).
    pub edit_after_get: Option<(String, String)>,
}

impl State {
    fn next_etag(&mut self) -> String {
        self.counter += 1;
        format!("\"e{}\"", self.counter)
    }

    pub fn put_object(&mut self, path: &str, body: &str) -> String {
        let etag = self.next_etag();
        self.objects.insert(
            path.into(),
            Obj {
                etag: etag.clone(),
                body: body.into(),
            },
        );
        etag
    }

    pub fn count(&self, method: &str) -> usize {
        self.requests.iter().filter(|r| r.method == method).count()
    }

    /// Every request that is not a plain read.
    pub fn writes(&self) -> Vec<&Req> {
        self.requests
            .iter()
            .filter(|r| !matches!(r.method.as_str(), "PROPFIND" | "REPORT" | "GET"))
            .collect()
    }
}

pub struct Fake {
    pub port: u16,
    pub state: Arc<Mutex<State>>,
}

impl Fake {
    pub fn url(&self) -> String {
        format!("http://127.0.0.1:{}/dav/", self.port)
    }

    pub fn https_url(&self) -> String {
        format!("https://localhost:{}/dav/", self.port)
    }

    pub fn st(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap()
    }
}

pub async fn start() -> Fake {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = l.local_addr().unwrap().port();
    let state = Arc::new(Mutex::new(State {
        well_known: true,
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

/// The same server over TLS with this certificate (PEM) and key.
pub async fn start_tls(cert: &[u8], key: &[u8]) -> Fake {
    let identity = native_tls::Identity::from_pkcs8(cert, key).unwrap();
    let acceptor = Arc::new(tokio_native_tls::TlsAcceptor::from(
        native_tls::TlsAcceptor::new(identity).unwrap(),
    ));
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = l.local_addr().unwrap().port();
    let state = Arc::new(Mutex::new(State {
        well_known: true,
        ..Default::default()
    }));
    let st = state.clone();
    tokio::spawn(async move {
        loop {
            let Ok((tcp, _)) = l.accept().await else {
                return;
            };
            let (st, acceptor) = (st.clone(), acceptor.clone());
            tokio::spawn(async move {
                // A client that does not trust the certificate never gets a connection.
                if let Ok(tls) = acceptor.accept(tcp).await {
                    serve(tls, st, port).await;
                }
            });
        }
    });
    Fake { port, state }
}

/// A throwaway certificate for localhost (needs the `openssl` command).
pub fn make_cert() -> (Vec<u8>, Vec<u8>) {
    let dir = std::env::temp_dir().join(format!(
        "friday-caldav-cert-{}-{}",
        std::process::id(),
        rand::random::<u32>()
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
    let out = (std::fs::read(&c).unwrap(), std::fs::read(&k).unwrap());
    let _ = std::fs::remove_dir_all(&dir);
    out
}

async fn serve<S: AsyncRead + AsyncWrite + Unpin>(mut s: S, st: Arc<Mutex<State>>, port: u16) {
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
    let (method, path) = (
        parts.next().unwrap_or("").to_string(),
        parts.next().unwrap_or("").to_string(),
    );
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

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn http(code: u16, extra: &[(&str, String)], body: &str) -> Vec<u8> {
    let text = match code {
        200 => "OK",
        201 => "Created",
        204 => "No Content",
        207 => "Multi-Status",
        301 => "Moved Permanently",
        401 => "Unauthorized",
        404 => "Not Found",
        412 => "Precondition Failed",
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

fn multistatus(entries: &[String]) -> Vec<u8> {
    http(
        207,
        &[("Content-Type", "application/xml".into())],
        &format!(
            "<?xml version=\"1.0\"?><D:multistatus xmlns:D=\"DAV:\" xmlns:C=\"urn:ietf:params:xml:ns:caldav\" xmlns:A=\"urn:ietf:params:xml:ns:carddav\">{}</D:multistatus>",
            entries.concat()
        ),
    )
}

fn entry(href: &str, props: &str) -> String {
    format!("<D:response><D:href>{}</D:href><D:propstat><D:prop>{props}</D:prop><D:status>HTTP/1.1 200 OK</D:status></D:propstat></D:response>", esc(href))
}

fn is_basic_ok(req: &Req) -> bool {
    use base64::Engine;
    let want = format!(
        "Basic {}",
        base64::engine::general_purpose::STANDARD.encode(format!("{USER}:{PASS}"))
    );
    req.headers.get("authorization") == Some(&want)
}

fn respond(st: &mut State, req: &Req, port: u16) -> Vec<u8> {
    if !is_basic_ok(req) {
        return http(401, &[("WWW-Authenticate", "Basic realm=\"x\"".into())], "");
    }
    let host = |p: &str| {
        if st.evil_href {
            format!("https://evil.example.net{p}")
        } else {
            p.to_string()
        }
    };
    let p = req.path.as_str();
    match req.method.as_str() {
        "PROPFIND" => {
            if p.starts_with("/.well-known/") {
                if !st.well_known {
                    return http(404, &[], "");
                }
                let to = if st.evil_redirect {
                    "https://evil.example.net/dav/".to_string()
                } else {
                    "/dav/".to_string()
                };
                return http(301, &[("Location", to)], "");
            }
            match p {
                "/dav/" => multistatus(&[entry("/dav/", "<D:current-user-principal><D:href>/dav/principals/alice/</D:href></D:current-user-principal>")]),
                "/dav/principals/alice/" => multistatus(&[entry(
                    "/dav/principals/alice/",
                    &format!("<C:calendar-home-set><D:href>{}</D:href></C:calendar-home-set><A:addressbook-home-set><D:href>/dav/card/alice/</D:href></A:addressbook-home-set>", host("/dav/cal/alice/")),
                )]),
                "/dav/cal/alice/" => multistatus(&[
                    entry("/dav/cal/alice/", "<D:displayname>home</D:displayname><D:resourcetype><D:collection/></D:resourcetype>"),
                    entry(CAL, "<D:displayname>Personal</D:displayname><D:resourcetype><D:collection/><C:calendar/></D:resourcetype><C:supported-calendar-component-set><C:comp name=\"VEVENT\"/></C:supported-calendar-component-set>"),
                    entry(WORK, "<D:displayname>Work</D:displayname><D:resourcetype><D:collection/><C:calendar/></D:resourcetype><C:supported-calendar-component-set><C:comp name=\"VEVENT\"/><C:comp name=\"VTODO\"/></C:supported-calendar-component-set>"),
                    entry("/dav/cal/alice/tasks/", "<D:displayname>Tasks</D:displayname><D:resourcetype><D:collection/><C:calendar/></D:resourcetype><C:supported-calendar-component-set><C:comp name=\"VTODO\"/></C:supported-calendar-component-set>"),
                ]),
                "/dav/card/alice/" => multistatus(&[
                    entry("/dav/card/alice/", "<D:resourcetype><D:collection/></D:resourcetype>"),
                    entry(BOOK, "<D:displayname>Contacts</D:displayname><D:resourcetype><D:collection/><A:addressbook/></D:resourcetype>"),
                ]),
                _ => http(404, &[], ""),
            }
        }
        "REPORT" => {
            let uid = req
                .body
                .split("<c:text-match")
                .nth(1)
                .and_then(|t| t.split_once('>'))
                .and_then(|(_, t)| t.split_once("</c:text-match>"))
                .map(|(t, _)| {
                    t.replace("&lt;", "<")
                        .replace("&gt;", ">")
                        .replace("&quot;", "\"")
                        .replace("&amp;", "&")
                });
            let data_tag = if req.body.contains("address-data") {
                "A:address-data"
            } else {
                "C:calendar-data"
            };
            let entries: Vec<String> = st
                .objects
                .iter()
                .filter(|(path, _)| path.starts_with(p))
                .filter(|(_, o)| {
                    uid.as_ref()
                        .is_none_or(|u| o.body.contains(&format!("UID:{u}")))
                })
                .map(|(path, o)| {
                    let pad = "X".repeat(st.pad);
                    entry(
                        &host(path),
                        &format!(
                            "<D:getetag>{}</D:getetag><{data_tag}>{}{}</{data_tag}>",
                            esc(&o.etag),
                            esc(&o.body),
                            pad
                        ),
                    )
                })
                .collect();
            multistatus(&entries)
        }
        "GET" => match st.objects.get(p).cloned() {
            Some(o) => {
                if let Some((path, body)) = st.edit_after_get.clone() {
                    if path == p {
                        st.edit_after_get = None;
                        st.put_object(&path, &body);
                    }
                }
                http(
                    200,
                    &[
                        ("ETag", o.etag.clone()),
                        ("Content-Type", "text/calendar".into()),
                    ],
                    &o.body,
                )
            }
            None => http(404, &[], ""),
        },
        "PUT" => {
            let existing = st.objects.get(p).cloned();
            let ok = if let Some(inm) = req.headers.get("if-none-match") {
                inm == "*" && existing.is_none()
            } else if let Some(im) = req.headers.get("if-match") {
                existing.as_ref().is_some_and(|o| &o.etag == im)
            } else {
                true
            };
            if !ok {
                return http(412, &[], "");
            }
            let etag = st.put_object(p, &req.body);
            let code = if existing.is_some() { 204 } else { 201 };
            if st.no_etag_on_put {
                http(code, &[], "")
            } else {
                http(code, &[("ETag", etag)], "")
            }
        }
        "DELETE" => {
            let Some(o) = st.objects.get(p).cloned() else {
                return http(404, &[], "");
            };
            if req.headers.get("if-match").is_some_and(|im| im != &o.etag) {
                return http(412, &[], "");
            }
            st.objects.remove(p);
            http(204, &[], "")
        }
        _ => http(404, &[], &format!("port {port}")),
    }
}

// ---- helpers shared by the tests ----

#[derive(Default)]
pub struct MemKeychain {
    pub items: Mutex<HashMap<String, String>>,
}

impl Keychain for MemKeychain {
    fn get(&self, name: &str) -> Option<String> {
        self.items.lock().unwrap().get(name).cloned()
    }
    fn set(&self, name: &str, value: &str) -> Result<(), String> {
        self.items.lock().unwrap().insert(name.into(), value.into());
        Ok(())
    }
    fn delete(&self, name: &str) -> Result<(), String> {
        self.items.lock().unwrap().remove(name);
        Ok(())
    }
}

/// Temp folders for config, state and home.
pub struct Dirs {
    pub config: std::path::PathBuf,
    pub state: std::path::PathBuf,
    pub home: std::path::PathBuf,
}

impl Dirs {
    pub fn new() -> Dirs {
        // Whatever reads a settings or state folder reads these, never the person's own.
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| {
            let base =
                std::env::temp_dir().join(format!("friday-caldav-env-{}", std::process::id()));
            std::fs::create_dir_all(&base).unwrap();
            std::env::set_var("HOME", &base);
            std::env::set_var("XDG_CONFIG_HOME", base.join("cfg"));
            std::env::set_var("XDG_STATE_HOME", base.join("st"));
            std::env::remove_var("FRIDAY_STATE_FILE");
        });
        let root = std::env::temp_dir().join(format!(
            "friday-caldav-test-{}-{}",
            std::process::id(),
            rand::random::<u32>()
        ));
        let d = Dirs {
            config: root.join("config"),
            state: root.join("state"),
            home: root.join("home"),
        };
        for p in [&d.config, &d.state, &d.home] {
            std::fs::create_dir_all(p).unwrap();
        }
        d
    }
}

impl Dirs {
    /// Folders laid out the way the real binary finds them from `XDG_CONFIG_HOME`
    /// and `XDG_STATE_HOME` (`<xdg>/friday`).
    pub fn xdg() -> Dirs {
        let d = Dirs::new();
        let root = d.config.parent().unwrap().to_path_buf();
        let xdg = Dirs {
            config: root.join("cfg/friday"),
            state: root.join("st/friday"),
            home: root.join("home"),
        };
        for p in [&xdg.config, &xdg.state] {
            std::fs::create_dir_all(p).unwrap();
        }
        // `d` would delete the root when dropped; `xdg` owns it now.
        std::mem::forget(d);
        xdg
    }

    pub fn root(&self) -> std::path::PathBuf {
        self.home.parent().unwrap().to_path_buf()
    }
}

impl Drop for Dirs {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(self.root());
    }
}

pub fn ics(uid: &str, title: &str, day: &str, extra: &str) -> String {
    format!(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:{uid}\r\nDTSTAMP:20261201T000000Z\r\nDTSTART:{day}T090000\r\nDTEND:{day}T100000\r\nSUMMARY:{title}\r\n{extra}END:VEVENT\r\nEND:VCALENDAR\r\n"
    )
}
