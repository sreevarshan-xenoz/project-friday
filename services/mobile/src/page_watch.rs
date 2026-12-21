//! Watching one web page for changes (switch: `page-watch`; `friday watch`).
//!
//! A standing task with the trigger `PageChanges` looks at its page every so
//! often: a plain GET with the validators from the last look (`ETag`,
//! `Last-Modified`), so an unchanged page costs almost nothing. When the
//! page's text (tags, scripts and styles stripped) differs from the last
//! look, one notice names the page and up to two changed lines. No model is
//! asked and nothing is acted on. Never in private mode; the fetch is in
//! `egress.jsonl` like a page read.
//!
//! What was last seen lives in `page-watch.json` beside `standing.json`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Most watched pages.
pub const MAX_WATCHES: usize = 20;
/// Shortest and default look interval, in minutes.
pub const MIN_MINUTES: u32 = 30;
pub const DEFAULT_MINUTES: u32 = 360;
/// Largest page read, and the stored text kept for the line diff.
const MAX_BYTES: usize = 1_000_000;
const KEEP_CHARS: usize = 20_000;
const LINE_CHARS: usize = 160;

/// What was last seen of one page.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WatchState {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub etag: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_modified: Option<String>,
    #[serde(default)]
    pub hash: String,
    /// The first 300 characters of the text, for `friday watch list`.
    #[serde(default)]
    pub extract: String,
    /// The text itself (capped), so a change can name the lines that differ.
    #[serde(default)]
    pub text: String,
}

/// One answer from the page.
#[derive(Debug, Clone, Default)]
pub struct Response {
    pub not_modified: bool,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
    pub body: String,
}

/// Whether `url` may be watched: http or https, no credentials, not this
/// computer or the home network.
pub fn check_url(url: &str) -> Result<url::Url, String> {
    let u = url::Url::parse(url.trim()).map_err(|_| "that is not a web address".to_string())?;
    if !matches!(u.scheme(), "http" | "https") {
        return Err("only http and https addresses can be watched".into());
    }
    if !u.username().is_empty() || u.password().is_some() {
        return Err("an address with a user name or password cannot be watched".into());
    }
    let host = u.host_str().unwrap_or("");
    if host.is_empty() || crate::page_read::is_local(host) {
        return Err("addresses on this computer or your own network cannot be watched".into());
    }
    if url.chars().count() > 500 {
        return Err("that address is too long".into());
    }
    Ok(u)
}

/// "example.com/path" for the notice title.
pub fn short_name(url: &str) -> String {
    match url::Url::parse(url) {
        Ok(u) => {
            let path = u.path().trim_end_matches('/');
            format!("{}{}", u.host_str().unwrap_or(""), path)
        }
        Err(_) => url.chars().take(80).collect(),
    }
}

/// The visible text of a page, one trimmed line per row, empty rows gone.
pub fn stripped(body: &str) -> String {
    let (_, text) = crate::page_read::html_to_text(body);
    text.lines()
        .map(|l| l.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

fn hash(text: &str) -> String {
    Sha256::digest(text.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn clip(s: &str, n: usize) -> String {
    let t: String = s.chars().take(n).collect();
    friday_goal_execution::mask_secrets(&t).0
}

/// Up to two lines that are new in `new` (else, if lines only went away, the
/// first of those), each at most 160 characters with secrets masked.
pub fn changed_lines(old: &str, new: &str) -> Vec<String> {
    let before: std::collections::HashSet<&str> = old.lines().collect();
    let after: std::collections::HashSet<&str> = new.lines().collect();
    let added: Vec<String> = new
        .lines()
        .filter(|l| !before.contains(l))
        .take(2)
        .map(|l| clip(l, LINE_CHARS))
        .collect();
    if !added.is_empty() {
        return added;
    }
    old.lines()
        .find(|l| !after.contains(l))
        .map(|l| vec![format!("gone: {}", clip(l, LINE_CHARS - 6))])
        .unwrap_or_default()
}

/// Takes in one answer. `Some(lines)` when the page changed since the last
/// look (the first look only remembers the page, so it is `None`).
pub fn decide(state: &mut WatchState, resp: &Response) -> Option<Vec<String>> {
    if resp.not_modified {
        return None;
    }
    let text = stripped(&resp.body);
    let new_hash = hash(&text);
    let first = state.hash.is_empty();
    let changed = !first && state.hash != new_hash;
    let lines = if changed {
        changed_lines(&state.text, &text)
    } else {
        Vec::new()
    };
    state.etag = resp.etag.clone();
    state.last_modified = resp.last_modified.clone();
    state.hash = new_hash;
    state.extract = text.chars().take(300).collect();
    state.text = text.chars().take(KEEP_CHARS).collect();
    changed.then_some(lines)
}

/// The notice for a change: title and body.
pub fn notice_text(url: &str, lines: &[String]) -> (String, String) {
    let mut body = lines.join("\n");
    if body.is_empty() {
        body = "The page's text is different from last time.".into();
    }
    body.push_str("\nAll watches: friday watch list");
    (format!("Page changed: {}", short_name(url)), body)
}

/// Where the last-seen state lives: beside `standing.json`.
pub fn state_path() -> PathBuf {
    crate::standing::store_path().with_file_name("page-watch.json")
}

pub fn load(path: &Path) -> HashMap<String, WatchState> {
    std::fs::read(path)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

pub fn save(path: &Path, all: &HashMap<String, WatchState>) {
    let Ok(json) = serde_json::to_vec(all) else {
        return;
    };
    let tmp = path.with_extension("json.tmp");
    if std::fs::write(&tmp, json).is_ok() {
        let _ = std::fs::rename(tmp, path);
    }
}

/// Private mode, as the rest of FRIDAY reads it (the variable, `friday.env` live, the state file)
/// and failing closed: a state file that cannot be read counts as private.
fn private_now() -> bool {
    crate::find_launch::private_now(
        false,
        Some(&crate::shell_state::ShellState::default_path()),
        &crate::features::config_dir(),
    )
}

/// Reads the page: validators sent, 15 seconds, at most 1 MB.
async fn fetch(url: &str, state: &WatchState) -> Result<Response, String> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(15))
        .redirect(reqwest::redirect::Policy::custom(|attempt| {
            let target = attempt.url().host_str().unwrap_or("").to_string();
            if crate::page_read::is_local(&target) {
                attempt.error("a redirect to the local network")
            } else if attempt.previous().len() >= 5 {
                attempt.stop()
            } else {
                attempt.follow()
            }
        }))
        .build()
        .map_err(|e| e.to_string())?;
    if crate::page_read::reaches_local(url, true).await {
        return Err("that address is on your own network".into());
    }
    let mut req = client.get(url).header(
        "User-Agent",
        format!("FRIDAY/{} (page watch)", env!("CARGO_PKG_VERSION")),
    );
    if let Some(e) = &state.etag {
        req = req.header("If-None-Match", e);
    }
    if let Some(m) = &state.last_modified {
        req = req.header("If-Modified-Since", m);
    }
    let mut r = req.send().await.map_err(|_| "no connection".to_string())?;
    let status = r.status();
    if status == reqwest::StatusCode::NOT_MODIFIED {
        return Ok(Response {
            not_modified: true,
            ..Default::default()
        });
    }
    if !status.is_success() {
        return Err(format!("HTTP {}", status.as_u16()));
    }
    let header = |name: &str| {
        r.headers()
            .get(name)
            .and_then(|v| v.to_str().ok())
            .map(str::to_string)
    };
    let (etag, last_modified) = (header("etag"), header("last-modified"));
    let mut bytes = Vec::new();
    while let Some(chunk) = r
        .chunk()
        .await
        .map_err(|_| "unreadable answer".to_string())?
    {
        bytes.extend_from_slice(&chunk);
        if bytes.len() >= MAX_BYTES {
            bytes.truncate(MAX_BYTES);
            break;
        }
    }
    Ok(Response {
        not_modified: false,
        etag,
        last_modified,
        body: String::from_utf8_lossy(&bytes).into_owned(),
    })
}

fn log_fetch(url: &str, ok: bool) {
    let ctx = friday_intelligence::current_egress_context();
    friday_intelligence::append_entry(
        &crate::egress_path(),
        &friday_intelligence::EgressEntry {
            ts: chrono::Utc::now().to_rfc3339(),
            goal_id: ctx.goal_id,
            provider: crate::page_read::host(url).to_string(),
            model: "-".to_string(),
            kinds: vec!["page".to_string()],
            text_chars: url.chars().count(),
            masked: ctx.masked,
            outcome: if ok { "ok" } else { "error" }.to_string(),
            ..Default::default()
        },
    );
}

/// One look at the task `id`'s page: fetch, compare, remember, and tell on a
/// change. Nothing happens in private mode or with the switch off.
pub async fn look(id: &str, url: &str) {
    if !crate::features::on("page-watch") || private_now() || check_url(url).is_err() {
        return;
    }
    let path = state_path();
    let mut all = load(&path);
    let state = all.get(id).cloned().unwrap_or_default();
    let got = fetch(url, &state).await;
    log_fetch(url, got.is_ok());
    if let Some(dir) = path.parent() {
        crate::auto_disable::record(dir, "page-watch", got.is_ok());
    }
    let resp = match got {
        Ok(r) => r,
        Err(e) => {
            tracing::info!("[watch] {id}: {e}");
            return;
        }
    };
    let mut state = state;
    let change = decide(&mut state, &resp);
    all.insert(id.to_string(), state);
    save(&path, &all);
    if let Some(lines) = change {
        let (title, body) = notice_text(url, &lines);
        #[cfg(target_os = "linux")]
        crate::unit_watch::notice(
            path.parent().unwrap_or(Path::new(".")),
            &title,
            &body,
            chrono::Utc::now().timestamp(),
        );
        #[cfg(not(target_os = "linux"))]
        tracing::info!("[watch] {id}: changed ({} chars)", title.len() + body.len());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(body: &str) -> Response {
        Response {
            body: body.into(),
            ..Default::default()
        }
    }

    #[test]
    fn scripts_styles_and_tags_do_not_count_as_text() {
        let a = "<html><head><style>p{}</style><script>var t=1;</script></head><body><p>Price:   $5</p></body></html>";
        let b = "<html><head><style>p{color:red}</style><script>var t=2;</script></head><body><p>Price: $5</p></body></html>";
        assert_eq!(stripped(a), stripped(b));
        assert!(stripped(a).contains("Price: $5"));
        assert!(!stripped(a).contains("var t"));
    }

    #[test]
    fn the_first_look_remembers_and_a_change_names_the_lines() {
        let mut s = WatchState::default();
        assert_eq!(
            decide(&mut s, &page("<p>Price: $5</p><p>Stock: yes</p>")),
            None
        );
        assert!(!s.hash.is_empty());
        assert!(s.extract.starts_with("Price: $5"));
        assert_eq!(
            decide(&mut s, &page("<p>Price: $5</p><p>Stock: yes</p>")),
            None
        );
        let lines = decide(&mut s, &page("<p>Price: $4</p><p>Stock: yes</p>")).unwrap();
        assert_eq!(lines, vec!["Price: $4".to_string()]);
        // Now the new page is the one remembered.
        assert_eq!(
            decide(&mut s, &page("<p>Price: $4</p><p>Stock: yes</p>")),
            None
        );
    }

    #[test]
    fn not_modified_changes_nothing() {
        let mut s = WatchState::default();
        decide(&mut s, &page("<p>one</p>"));
        s.etag = Some("\"a\"".into());
        let before = s.clone();
        let r = Response {
            not_modified: true,
            ..Default::default()
        };
        assert_eq!(decide(&mut s, &r), None);
        assert_eq!(s, before);
    }

    #[test]
    fn validators_are_kept_from_the_last_answer() {
        let mut s = WatchState::default();
        let r = Response {
            etag: Some("\"v1\"".into()),
            last_modified: Some("Tue, 01 Dec 2026 10:00:00 GMT".into()),
            body: "<p>x</p>".into(),
            ..Default::default()
        };
        decide(&mut s, &r);
        assert_eq!(s.etag.as_deref(), Some("\"v1\""));
        assert_eq!(
            s.last_modified.as_deref(),
            Some("Tue, 01 Dec 2026 10:00:00 GMT")
        );
    }

    #[test]
    fn line_diff_is_short_masked_and_names_removals() {
        let long = "x".repeat(400);
        let d = changed_lines("a\nb", &format!("a\nb\n{long}\nc\nd"));
        assert_eq!(d.len(), 2);
        assert_eq!(d[0].chars().count(), 160);
        assert_eq!(d[1], "c");
        assert_eq!(changed_lines("a\nb", "a"), vec!["gone: b".to_string()]);
        let key = format!("token sk-{}", "a1b2c3d4".repeat(5));
        let masked = changed_lines("a", &format!("a\n{key}"));
        assert!(!masked[0].contains("a1b2c3d4a1b2c3d4"), "{masked:?}");
    }

    #[test]
    fn only_public_web_addresses_can_be_watched() {
        assert!(check_url("https://example.com/releases").is_ok());
        assert!(check_url("http://example.com").is_ok());
        for bad in [
            "ftp://example.com/x",
            "file:///etc/passwd",
            "https://user:pw@example.com/",
            "https://user@example.com/",
            "http://localhost:8080/",
            "http://127.0.0.1/",
            "http://127.1.2.3/",
            "http://[::1]/",
            "http://10.0.0.5/",
            "http://172.16.0.1/",
            "http://172.31.255.1/",
            "http://192.168.1.1/",
            "http://169.254.169.254/latest",
            "http://[fc00::1]/",
            "http://[fd12::1]/",
            "http://0x7f.0.0.1/",
            "not a url",
        ] {
            assert!(check_url(bad).is_err(), "{bad} was accepted");
        }
    }

    #[test]
    fn the_notice_names_host_and_path() {
        let (t, b) = notice_text("https://example.com/releases/", &["v2 is out".into()]);
        assert_eq!(t, "Page changed: example.com/releases");
        assert!(b.starts_with("v2 is out"));
    }

    #[test]
    fn state_file_round_trips_and_old_files_load() {
        let dir = std::env::temp_dir().join(format!("watch-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("page-watch.json");
        assert!(load(&p).is_empty());
        let mut all = HashMap::new();
        all.insert(
            "t1".to_string(),
            WatchState {
                hash: "h".into(),
                ..Default::default()
            },
        );
        save(&p, &all);
        assert_eq!(load(&p), all);
        std::fs::write(&p, r#"{"t2":{"hash":"x"}}"#).unwrap();
        assert_eq!(load(&p)["t2"].hash, "x");
        let _ = std::fs::remove_dir_all(dir);
    }
}
