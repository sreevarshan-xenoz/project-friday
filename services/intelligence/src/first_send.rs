//! First-send preview (switch `first-send-preview`, off until turned on).
//!
//! Before the first request FRIDAY ever sends to a provider host it has not
//! sent to before (keyed by provider id and host), the request is held and the
//! person sees exactly what would go: method, URL (secrets masked), headers
//! (keys masked to their last four characters) and the body, with the screen
//! or any other attachment listed by kind and size instead of its bytes.
//! Send once and the host is remembered (host and first-seen time, never any
//! content), so it is never previewed again.
//!
//! Who can be asked is decided outside this crate: the ask path installs a
//! [`Gate`] around a goal the person gave (see `friday-mobile`'s
//! `first_send`). With no gate installed (an agent, a mission, a script, a
//! background job) a new host is not sent to: the provider is skipped, as for
//! a provider failure. Local engines on loopback never count.
//!
//! The preview text is only ever built in memory and handed to the gate; this
//! module never writes it anywhere.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::providers::Provider;

/// The switch's name (`friday feature first-send-preview`).
pub const SWITCH: &str = "first-send-preview";

/// The file of remembered hosts, in FRIDAY's state folder (`0600`).
pub const HOSTS_FILE: &str = "first-send-hosts.json";

/// Whether the switch is on: an opt-in (default off), so its flag file is in
/// FRIDAY's config folder and it is not in `features-off`.
pub fn enabled() -> bool {
    crate::providers::config_dir().is_some_and(|d| d.join(SWITCH).is_file())
        && crate::providers::feature_on(SWITCH)
}

/// The real request a provider is about to send, with every secret already
/// masked: the provider builds it from the same pieces it sends.
#[derive(Debug, Clone, PartialEq)]
pub struct RequestPreview {
    pub provider: String,
    pub host: String,
    pub method: String,
    /// The URL with no user or password, and secret query values masked.
    pub url: String,
    /// Header values that are keys or tokens are masked to their last four.
    pub headers: Vec<(String, String)>,
    /// The JSON body; an attachment (a `data:` URI) is replaced by a note.
    pub body: serde_json::Value,
    /// What was taken out of the body, by kind and size.
    pub attachments: Vec<String>,
    /// The body's size on the wire.
    pub body_bytes: usize,
}

impl RequestPreview {
    /// Builds the preview from the real pieces, masking as it goes. The real
    /// key is only ever in `headers` here, never in the result.
    pub fn new(
        provider: &str,
        host: &str,
        method: &str,
        url: &str,
        headers: &[(String, String)],
        body: &serde_json::Value,
    ) -> Self {
        let body_bytes = serde_json::to_vec(body).map(|b| b.len()).unwrap_or(0);
        let mut attachments = Vec::new();
        let mut body = body.clone();
        take_attachments(&mut body, &mut attachments);
        RequestPreview {
            provider: provider.to_string(),
            host: host.to_string(),
            method: method.to_string(),
            url: mask_url(url),
            headers: headers
                .iter()
                .map(|(k, v)| (k.clone(), mask_header_value(k, v)))
                .collect(),
            body,
            attachments,
            body_bytes,
        }
    }

    /// The text the person is shown.
    pub fn render(&self) -> String {
        let mut out = format!("{} {}\n", self.method, self.url);
        for (k, v) in &self.headers {
            out.push_str(&format!("{k}: {v}\n"));
        }
        out.push_str(&format!("\nBody ({} bytes):\n", self.body_bytes));
        out.push_str(&serde_json::to_string_pretty(&self.body).unwrap_or_default());
        if !self.attachments.is_empty() {
            out.push_str("\n\nAttachments sent with it:\n");
            for a in &self.attachments {
                out.push_str(&format!("- {a}\n"));
            }
        }
        out
    }
}

/// A key or token shown by its last four characters only.
pub fn mask_last4(secret: &str) -> String {
    let chars: Vec<char> = secret.chars().collect();
    if chars.len() < 8 {
        return "****".to_string();
    }
    format!(
        "****{}",
        chars[chars.len() - 4..].iter().collect::<String>()
    )
}

fn secret_name(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    [
        "authorization",
        "key",
        "token",
        "secret",
        "password",
        "auth",
    ]
    .iter()
    .any(|w| n.contains(w))
}

fn mask_header_value(name: &str, value: &str) -> String {
    if !secret_name(name) {
        return value.to_string();
    }
    // "Bearer sk-..." keeps its scheme word.
    match value.split_once(' ') {
        Some((scheme, rest)) => format!("{scheme} {}", mask_last4(rest.trim())),
        None => mask_last4(value),
    }
}

/// The URL with no user or password and every secret query value masked.
pub fn mask_url(url: &str) -> String {
    let Ok(mut u) = reqwest::Url::parse(url) else {
        return "[unreadable address]".to_string();
    };
    let _ = u.set_username("");
    let _ = u.set_password(None);
    if u.query().is_some() {
        let pairs: Vec<(String, String)> = u
            .query_pairs()
            .map(|(k, v)| {
                let v = if secret_name(&k) {
                    mask_last4(&v)
                } else {
                    v.into_owned()
                };
                (k.into_owned(), v)
            })
            .collect();
        u.query_pairs_mut().clear().extend_pairs(pairs);
    }
    u.to_string()
}

/// Replaces each `data:...;base64,...` string in `v` by a note of its kind and
/// size, and lists it.
fn take_attachments(v: &mut serde_json::Value, out: &mut Vec<String>) {
    match v {
        serde_json::Value::String(s) if s.starts_with("data:") => {
            if let Some((head, data)) = s.split_once(";base64,") {
                let mime = head.trim_start_matches("data:");
                let bytes =
                    data.len() / 4 * 3 - data.chars().rev().take_while(|c| *c == '=').count();
                let note = format!("{mime}, {bytes} bytes");
                *s = format!("[attachment: {note}]");
                out.push(note);
            }
        }
        serde_json::Value::Array(a) => a.iter_mut().for_each(|x| take_attachments(x, out)),
        serde_json::Value::Object(o) => o.values_mut().for_each(|x| take_attachments(x, out)),
        _ => {}
    }
}

/// What the gate says about one held request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decision {
    /// Send it (and remember the host).
    Send,
    /// Held for the person's look: this ask ends here, nothing was sent.
    Hold(String),
    /// Not sent, and no one to ask: the provider is skipped, as for a failure.
    Skip(String),
}

/// Whoever may show the person a held request. Installed by the ask path
/// around a goal the person gave; absent for everything else.
pub trait Gate: Send + Sync {
    fn decide(&self, req: &RequestPreview) -> Decision;
}

tokio::task_local! {
    static GATE: Option<Arc<dyn Gate>>;
}

/// Runs `f` with `gate` as the one who may be asked (`None`: nobody).
pub async fn with_gate<F: std::future::Future>(gate: Option<Arc<dyn Gate>>, f: F) -> F::Output {
    GATE.scope(gate, f).await
}

fn current_gate() -> Option<Arc<dyn Gate>> {
    GATE.try_with(|g| g.clone()).ok().flatten()
}

/// `localhost`, `127.0.0.0/8` and `::1`: this computer's own engines.
pub fn is_loopback(host: &str) -> bool {
    let h = host.trim_start_matches('[').trim_end_matches(']');
    let h = h.to_ascii_lowercase();
    if h == "localhost" || h.ends_with(".localhost") {
        return true;
    }
    h.parse::<std::net::IpAddr>()
        .is_ok_and(|ip| ip.is_loopback())
}

/// One remembered host.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Seen {
    pub provider: String,
    pub host: String,
    /// RFC 3339 UTC time of the first send.
    pub first_seen: String,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Hosts {
    #[serde(default)]
    hosts: Vec<Seen>,
}

fn load(dir: &Path) -> Hosts {
    std::fs::read_to_string(dir.join(HOSTS_FILE))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

fn save(dir: &Path, hosts: &Hosts) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let path = dir.join(HOSTS_FILE);
    let tmp = dir.join(format!("{HOSTS_FILE}.tmp"));
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut opts, 0o600);
    {
        use std::io::Write;
        let mut f = opts.open(&tmp)?;
        f.write_all(serde_json::to_string_pretty(hosts)?.as_bytes())?;
    }
    std::fs::rename(&tmp, &path)
}

/// Whether FRIDAY has sent to this provider at this host before.
pub fn known_in(dir: &Path, provider: &str, host: &str) -> bool {
    load(dir)
        .hosts
        .iter()
        .any(|h| h.provider == provider && h.host.eq_ignore_ascii_case(host))
}

/// Remembers a host after its first send was allowed.
pub fn remember_in(dir: &Path, provider: &str, host: &str) {
    let mut hosts = load(dir);
    if hosts
        .hosts
        .iter()
        .any(|h| h.provider == provider && h.host.eq_ignore_ascii_case(host))
    {
        return;
    }
    hosts.hosts.push(Seen {
        provider: provider.to_string(),
        host: host.to_ascii_lowercase(),
        first_seen: chrono::Utc::now().to_rfc3339(),
    });
    if let Err(e) = save(dir, &hosts) {
        tracing::warn!("could not remember a first-send host: {e}");
    }
}

/// Every remembered host, oldest first.
pub fn list_in(dir: &Path) -> Vec<Seen> {
    load(dir).hosts
}

/// Forgets every provider's entry for `host`; how many went.
pub fn forget_in(dir: &Path, host: &str) -> usize {
    let mut hosts = load(dir);
    let before = hosts.hosts.len();
    hosts.hosts.retain(|h| !h.host.eq_ignore_ascii_case(host));
    let gone = before - hosts.hosts.len();
    if gone > 0 && save(dir, &hosts).is_err() {
        return 0;
    }
    gone
}

fn state_dir() -> PathBuf {
    crate::egress::default_state_dir()
}

/// The note an unasked first send gets (a script, an agent, a mission).
pub fn unasked_note(host: &str) -> String {
    format!("not sent: the first request to {host} needs your look")
}

/// The decision for one request, with the switch, the remembered hosts and
/// the gate passed in (so a test sets them).
pub fn check_in(
    on: bool,
    dir: &Path,
    provider: &str,
    host: Option<&str>,
    preview: impl FnOnce() -> Option<RequestPreview>,
    gate: Option<&dyn Gate>,
) -> Decision {
    if !on {
        return Decision::Send;
    }
    let Some(host) = host else {
        // Not an HTTP provider (an app on this computer): no host to see.
        return Decision::Send;
    };
    if is_loopback(host) || known_in(dir, provider, host) {
        return Decision::Send;
    }
    let Some(gate) = gate else {
        return Decision::Skip(unasked_note(host));
    };
    let Some(req) = preview() else {
        return Decision::Skip(format!(
            "not sent: FRIDAY cannot show the first request to {host}"
        ));
    };
    match gate.decide(&req) {
        Decision::Send => {
            remember_in(dir, provider, host);
            Decision::Send
        }
        other => other,
    }
}

/// The decision for the request `provider` is about to send.
pub fn check(
    provider: &dyn Provider,
    model_id: &str,
    prompt: &str,
    stream: bool,
    json: bool,
) -> Decision {
    let on = enabled();
    if !on {
        return Decision::Send;
    }
    let gate = current_gate();
    check_in(
        on,
        &state_dir(),
        provider.name(),
        provider.endpoint_host().as_deref(),
        || provider.preview_request(model_id, prompt, stream, json),
        gate.as_deref(),
    )
}

/// Whether every one of `providers` has been sent to before (or is on this
/// computer, or the switch is off): only then may two of them race each other
/// (the hedge), because a race would send a first request nobody looked at.
pub fn all_approved(providers: &[&dyn Provider]) -> bool {
    if !enabled() {
        return true;
    }
    let dir = state_dir();
    providers.iter().all(|p| match p.endpoint_host() {
        None => true,
        Some(h) => is_loopback(&h) || known_in(&dir, p.name(), &h),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("friday-fsp-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    struct Says(Decision, std::sync::atomic::AtomicUsize);
    impl Gate for Says {
        fn decide(&self, _: &RequestPreview) -> Decision {
            self.1.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            self.0.clone()
        }
    }

    fn req() -> Option<RequestPreview> {
        Some(RequestPreview::new(
            "p",
            "api.example.com",
            "POST",
            "https://api.example.com/v1/chat",
            &[],
            &serde_json::json!({}),
        ))
    }

    #[test]
    fn loopback_hosts() {
        for h in [
            "localhost",
            "127.0.0.1",
            "127.9.9.9",
            "[::1]",
            "::1",
            "a.localhost",
        ] {
            assert!(is_loopback(h), "{h}");
        }
        for h in [
            "192.0.2.7",
            "api.example.com",
            "localhost.example.com",
            "10.0.0.1",
        ] {
            assert!(!is_loopback(h), "{h}");
        }
    }

    #[test]
    fn masks_keys_to_their_last_four() {
        assert_eq!(mask_last4("sk-live-0123456789abcd"), "****abcd");
        assert_eq!(mask_last4("short"), "****");
        assert_eq!(
            mask_header_value("Authorization", "Bearer sk-live-0123456789abcd"),
            "Bearer ****abcd"
        );
        assert_eq!(
            mask_header_value("x-api-key", "k-0123456789wxyz"),
            "****wxyz"
        );
        assert_eq!(
            mask_header_value("Content-Type", "application/json"),
            "application/json"
        );
    }

    #[test]
    fn masks_the_url() {
        let u = mask_url("https://user:pw@api.example.com/v1/x?api_key=sk-live-0123456789abcd&n=2");
        assert!(!u.contains("user") && !u.contains("pw@"));
        assert!(!u.contains("0123456789"));
        assert!(u.contains("api_key=%2A%2A%2A%2Aabcd") || u.contains("api_key=****abcd"));
        assert!(u.contains("n=2"));
    }

    #[test]
    fn attachments_are_listed_not_shown() {
        let body = serde_json::json!({"messages": [{"content": [
            {"type": "text", "text": "what is this"},
            {"type": "image_url", "image_url": {"url": "data:image/png;base64,QUJDREVGRw=="}}
        ]}]});
        let p = RequestPreview::new("p", "h", "POST", "https://h/x", &[], &body);
        assert_eq!(p.attachments, vec!["image/png, 7 bytes".to_string()]);
        let text = p.render();
        assert!(text.contains("what is this"));
        assert!(!text.contains("QUJDREVGRw"));
        assert!(text.contains("image/png, 7 bytes"));
    }

    #[test]
    fn remembers_lists_and_forgets() {
        let d = dir("store");
        assert!(!known_in(&d, "p", "Api.Example.com"));
        remember_in(&d, "p", "api.example.com");
        remember_in(&d, "p", "api.example.com");
        assert!(known_in(&d, "p", "API.example.com"));
        assert!(!known_in(&d, "other", "api.example.com"));
        assert_eq!(list_in(&d).len(), 1);
        let text = std::fs::read_to_string(d.join(HOSTS_FILE)).unwrap();
        assert!(text.contains("first_seen") && !text.contains("body"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let m = std::fs::metadata(d.join(HOSTS_FILE))
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(m & 0o777, 0o600);
        }
        assert_eq!(forget_in(&d, "API.example.com"), 1);
        assert_eq!(forget_in(&d, "api.example.com"), 0);
        assert!(!known_in(&d, "p", "api.example.com"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_decision() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let d = dir("decide");
        let send = Says(Decision::Send, AtomicUsize::new(0));
        // Off: today's behaviour, nobody asked.
        assert_eq!(
            check_in(false, &d, "p", Some("api.example.com"), req, Some(&send)),
            Decision::Send
        );
        assert_eq!(send.1.load(Ordering::SeqCst), 0);
        // On, loopback and no host: never asked.
        assert_eq!(
            check_in(true, &d, "p", Some("127.0.0.1"), req, Some(&send)),
            Decision::Send
        );
        assert_eq!(
            check_in(true, &d, "p", None, req, Some(&send)),
            Decision::Send
        );
        assert_eq!(send.1.load(Ordering::SeqCst), 0);
        // On, no one to ask: skipped, never sent.
        assert_eq!(
            check_in(true, &d, "p", Some("api.example.com"), req, None),
            Decision::Skip(unasked_note("api.example.com"))
        );
        assert!(!known_in(&d, "p", "api.example.com"));
        // Held: nothing remembered.
        let hold = Says(Decision::Hold("held".into()), AtomicUsize::new(0));
        assert_eq!(
            check_in(true, &d, "p", Some("api.example.com"), req, Some(&hold)),
            Decision::Hold("held".into())
        );
        assert!(!known_in(&d, "p", "api.example.com"));
        // Allowed once: remembered, then never asked again.
        assert_eq!(
            check_in(true, &d, "p", Some("api.example.com"), req, Some(&send)),
            Decision::Send
        );
        assert_eq!(send.1.load(Ordering::SeqCst), 1);
        assert_eq!(
            check_in(true, &d, "p", Some("api.example.com"), req, Some(&hold)),
            Decision::Send
        );
        assert_eq!(hold.1.load(Ordering::SeqCst), 1);
        // A request that cannot be shown is not sent.
        assert!(matches!(
            check_in(true, &d, "p", Some("new.example.com"), || None, Some(&send)),
            Decision::Skip(_)
        ));
        let _ = std::fs::remove_dir_all(&d);
    }
}
