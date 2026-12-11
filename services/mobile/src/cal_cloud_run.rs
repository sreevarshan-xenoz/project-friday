//! `friday calendar connect google|microsoft`, `status`, and `disconnect` for
//! the two OAuth providers (`docs/roadmap/integrations-2.md`, step 6), and the
//! one place that says whether a provider may be contacted at all. The reads,
//! writes and undo that use a connection live beside CalDAV's in
//! [`crate::caldav_run`], under the same grants.
//!
//! - Connecting is the person's, at a terminal: an agent, a mission, a
//!   standing task or a pipe cannot do it. FRIDAY ships no client id: the
//!   person gives their own (and Google's client secret), and they go into the
//!   keyring with the refresh token, never a file or a log.
//! - Reading is the default scope. The write scope is only asked for by
//!   `connect <provider> --write`, and even then FRIDAY writes only with the
//!   `calendar-write` switch and a `calendar.write` grant.
//! - [`gate`] is the one yes or no before any network call: the provider's
//!   switch (off by default), panic and private mode.

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::cal_cloud::{self as cloud, Cloud, Creds, Provider};
use crate::caldav_caps::{self as caps, Cap, Grant};
use crate::caldav_run::{clean, may_try, only_the_person, Env, SAYS_OWN_ONLY};

pub const FILE: &str = "calendar-oauth.json";
const VERSION: u32 = 1;

/// A connected provider: nothing secret (the secrets are in the keyring).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Linked {
    pub provider: String,
    /// The sign-in was made with the write scope.
    pub write: bool,
    /// Microsoft's tenant (`common` unless the person's app needs another).
    #[serde(default)]
    pub tenant: String,
    #[serde(default)]
    pub created: i64,
}

#[derive(Serialize, Deserialize)]
struct LinkedFile {
    version: u32,
    #[serde(default)]
    providers: Vec<Linked>,
}

fn path_in(dir: &Path) -> PathBuf {
    dir.join(FILE)
}

pub fn load_linked(dir: &Path) -> Result<Vec<Linked>, String> {
    let text = match std::fs::read_to_string(path_in(dir)) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
        Err(e) => return Err(format!("{FILE}: {e}")),
    };
    let f: LinkedFile = serde_json::from_str(&text).map_err(|e| format!("{FILE}: {e}"))?;
    if f.version != VERSION {
        return Err(format!(
            "{FILE}: version {} is not one this FRIDAY knows",
            f.version
        ));
    }
    Ok(f.providers)
}

fn save_linked(dir: &Path, providers: Vec<Linked>) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let tmp = dir.join(format!("{FILE}.tmp"));
    let text = serde_json::to_string_pretty(&LinkedFile {
        version: VERSION,
        providers,
    })
    .map_err(|e| e.to_string())?;
    std::fs::write(&tmp, text + "\n").map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600));
    }
    std::fs::rename(&tmp, path_in(dir)).map_err(|e| e.to_string())
}

/// The connection to `p`, if the person made one.
pub fn linked(env: &Env, p: Provider) -> Option<Linked> {
    load_linked(env.dir)
        .ok()?
        .into_iter()
        .find(|l| l.provider == p.name())
}

/// Whether `p`'s switch is on: its flag file is there and it is not listed off.
pub fn switch_on(dir: &Path, p: Provider) -> bool {
    crate::features::on_in_dir(dir, p.switch()) && dir.join(p.switch()).is_file()
}

/// The one yes or no before any call to a provider: the switch (off by
/// default), panic, and private mode (which stops it for everyone, the person
/// included: nothing goes to Google or Microsoft while it is on).
pub fn gate(env: &Env, p: Provider) -> Result<(), String> {
    if !switch_on(env.dir, p) {
        return Err(format!(
            "{} is off (friday feature {} on)",
            p.switch(),
            p.switch()
        ));
    }
    if env.state_dir.join("panic").exists() {
        return Err(format!(
            "panic is on: nothing is sent to {} until you turn FRIDAY back on",
            p.title()
        ));
    }
    if env.private_mode {
        return Err(format!(
            "private mode is on: nothing is sent to {}",
            p.title()
        ));
    }
    Ok(())
}

/// Where the egress log is: its own variable if set, else the state folder.
pub fn egress_file(env: &Env) -> PathBuf {
    std::env::var_os("FRIDAY_EGRESS_FILE")
        .map(PathBuf::from)
        .unwrap_or_else(|| env.state_dir.join("egress.jsonl"))
}

/// A signed-in connection, after the gate: the secrets come from the keyring.
pub async fn open<'a>(env: &Env<'a>, p: Provider) -> Result<Cloud<'a>, String> {
    gate(env, p)?;
    let l = linked(env, p).ok_or_else(|| {
        format!(
            "{} is not connected (friday calendar connect {})",
            p.title(),
            p.name()
        )
    })?;
    let missing = || {
        format!(
            "the keychain has no sign-in for {} (locked, or removed): run friday calendar connect {} again",
            p.title(),
            p.name()
        )
    };
    let refresh = env
        .keychain
        .get(&p.key("refresh-token"))
        .ok_or_else(missing)?;
    let client_id = env.keychain.get(&p.key("client-id")).ok_or_else(missing)?;
    let client_secret = env
        .keychain
        .get(&p.key("client-secret"))
        .unwrap_or_default();
    Cloud::new(
        p,
        cloud::endpoints(p, &l.tenant),
        Creds {
            client_id,
            client_secret,
        },
        refresh,
        env.keychain,
        egress_file(env),
    )
}

fn open_browser(url: &str) {
    #[cfg(target_os = "linux")]
    {
        let _ = std::process::Command::new("xdg-open")
            .arg(url)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn();
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = url;
    }
}

pub struct Connect<'a> {
    pub provider: Provider,
    pub client_id: &'a str,
    /// Google's; ignored for Microsoft's public client.
    pub client_secret: &'a str,
    /// Microsoft's tenant; empty means `common`.
    pub tenant: &'a str,
    pub write: bool,
    /// The person said yes to opening the browser with `xdg-open`.
    pub open_browser: bool,
}

fn forget_secrets(env: &Env, p: Provider) {
    for what in ["client-id", "client-secret", "refresh-token"] {
        let _ = env.keychain.delete(&p.key(what));
    }
}

/// `friday calendar connect google|microsoft [--write]`: the OAuth sign-in
/// with the person's own client. `on_url` shows the address to open. Nothing is
/// kept if a step before the keyring fails.
pub async fn connect(
    env: &Env<'_>,
    c: Connect<'_>,
    on_url: &dyn Fn(&str),
    wait: Duration,
) -> Result<String, String> {
    let p = c.provider;
    only_the_person(env, "connecting a calendar")?;
    gate(env, p)?;
    let id = c.client_id.trim();
    if id.is_empty()
        || id.len() > 300
        || id.contains(|ch: char| ch.is_control() || ch.is_whitespace())
    {
        return Err("the client id needs to be filled in (no spaces)".into());
    }
    let secret = match p {
        Provider::Google => c.client_secret.trim(),
        Provider::Microsoft => "",
    };
    if p == Provider::Google && secret.is_empty() {
        return Err("Google needs the client secret of your OAuth client (for a desktop app it is not really secret, but it is needed)".into());
    }
    if secret.contains(|ch: char| ch.is_control() || ch.is_whitespace()) {
        return Err("the client secret has a space or a control character in it".into());
    }
    let tenant = match p {
        Provider::Google => String::new(),
        Provider::Microsoft => {
            let t = c.tenant.trim();
            let t = if t.is_empty() { "common" } else { t };
            if !cloud::valid_tenant(t) {
                return Err(
                    "the tenant is a word like common, organizations, consumers, a domain or an id"
                        .into(),
                );
            }
            t.to_string()
        }
    };

    let redirect = cloud::Redirect::bind().await?;
    let uri = redirect.uri();
    let pk = cloud::pkce();
    let state = cloud::new_state();
    let url = cloud::auth_url(p, &tenant, id, &uri, c.write, &state, &pk.challenge);
    on_url(&url);
    if c.open_browser {
        open_browser(&url);
    }
    let code = redirect.wait_for_code(&state, wait).await?;

    let creds = Creds {
        client_id: id.to_string(),
        client_secret: secret.to_string(),
    };
    let ep = cloud::endpoints(p, &tenant);
    let egress = egress_file(env);
    let tokens = cloud::exchange(p, &ep, &creds, &code, &pk.verifier, &uri, &egress).await?;
    let refresh = tokens.refresh.clone().ok_or_else(|| {
        format!(
            "{} gave no refresh token, so FRIDAY could not stay signed in: remove the app's access in your account and connect again",
            p.title()
        )
    })?;
    let session = Cloud::new(p, ep, creds, refresh.clone(), env.keychain, egress)?
        .with_access(&tokens.access, tokens.expires_in)
        .await;
    let cals = session.calendars().await?;
    if cals.is_empty() {
        return Err(format!(
            "{} answered, but this sign-in has no calendars",
            p.title()
        ));
    }

    let kept = env
        .keychain
        .set(&p.key("client-id"), id)
        .and_then(|_| {
            if secret.is_empty() {
                env.keychain.delete(&p.key("client-secret"))
            } else {
                env.keychain.set(&p.key("client-secret"), secret)
            }
        })
        .and_then(|_| env.keychain.set(&p.key("refresh-token"), &refresh));
    if let Err(e) = kept {
        forget_secrets(env, p);
        return Err(e);
    }
    let saved = load_linked(env.dir).and_then(|mut all| {
        all.retain(|l| l.provider != p.name());
        all.push(Linked {
            provider: p.name().into(),
            write: c.write,
            tenant: tenant.clone(),
            created: env.now,
        });
        save_linked(env.dir, all)
    });
    let granted = saved.and_then(|_| {
        caps::add_in(
            env.dir,
            Grant {
                cap: Cap::CalendarRead.name().into(),
                by: "person".into(),
                account: p.name().into(),
                calendar: String::new(),
                agents: false,
                created: env.now,
                expires: 0,
            },
        )
    });
    if let Err(e) = granted {
        forget_secrets(env, p);
        return Err(e);
    }
    let names: Vec<String> = cals.iter().map(|c| clean(&c.name)).collect();
    let scope = if c.write {
        format!(
            "This sign-in also allows writing. FRIDAY still writes nothing until you turn the switch on (friday feature {} on) and grant it per calendar (friday calendar grant write <calendar> --account {}).",
            caps::SWITCH,
            p.name()
        )
    } else {
        format!(
            "This sign-in is read-only: FRIDAY cannot write anything. To allow writing later, connect again with --write (friday calendar connect {} --write).",
            p.name()
        )
    };
    Ok(format!(
        "Connected {}: signed in and found {} calendar(s): {}.\nYour client id, client secret and sign-in are in your keychain, not in any file; the short-lived access token is kept in memory only.\nYou now have a calendar.read grant for {}, every calendar.\n{scope}\n{SAYS_OWN_ONLY}",
        p.title(),
        cals.len(),
        names.join(", "),
        p.name(),
    ))
}

/// `friday calendar disconnect google|microsoft`: the keyring entries, the
/// connection and its grants. FRIDAY does not call the provider to revoke
/// (that would be one more call out); it says where to do it.
pub fn disconnect(env: &Env<'_>, p: Provider) -> Result<String, String> {
    only_the_person(env, "disconnecting a calendar")?;
    let mut all = load_linked(env.dir)?;
    if !all.iter().any(|l| l.provider == p.name()) {
        return Err(format!(
            "{} is not connected (friday calendar status).",
            p.title()
        ));
    }
    let mut failed = Vec::new();
    for what in ["client-id", "client-secret", "refresh-token"] {
        if env.keychain.delete(&p.key(what)).is_err() {
            failed.push(p.key(what));
        }
    }
    all.retain(|l| l.provider != p.name());
    save_linked(env.dir, all)?;
    let n = caps::remove_account_in(env.dir, p.name())?;
    let mut out = format!(
        "Disconnected {}: removed the connection and {n} grant(s).",
        p.title()
    );
    if failed.is_empty() {
        out += " The client id, the client secret and the sign-in are gone from the keychain.";
    } else {
        out += &format!(
            " Some keychain entries could not be removed ({}); delete them there by hand.",
            failed.join(", ")
        );
    }
    out += &format!("\n{}", p.revoke_hint());
    Ok(out)
}

/// `friday calendar status`: every kind of calendar, no secrets.
pub fn status(env: &Env<'_>) -> Result<String, String> {
    let caldav = crate::caldav_run::load_accounts(env.dir)?.accounts.len();
    let mut out = vec![format!(
        "caldav: {caldav} account(s) (friday calendar accounts)"
    )];
    let me = Env {
        actor: caps::Actor::Person,
        write_on: true,
        ..*env
    };
    let grants = caps::load_in(env.dir).unwrap_or_default();
    let linked = load_linked(env.dir)?;
    for p in Provider::ALL {
        let switch = if switch_on(env.dir, p) { "on" } else { "off" };
        match linked.iter().find(|l| l.provider == p.name()) {
            None => out.push(format!(
                "{}: not connected, switch {} {switch} (friday calendar connect {})",
                p.name(),
                p.switch(),
                p.name()
            )),
            Some(l) => {
                let yes = |cap| may_try(&me, &grants, cap, p.name()).is_allow();
                let stored = env.keychain.get(&p.key("refresh-token")).is_some();
                out.push(format!(
                    "{}: connected, sign-in {}, scope {}, switch {} {switch}, read grant: {}, write grant: {}{}",
                    p.name(),
                    if stored { "in the keychain" } else { "MISSING from the keychain (connect again)" },
                    if l.write { "read and write" } else { "read only" },
                    p.switch(),
                    if yes(Cap::CalendarRead) { "yes" } else { "no" },
                    if yes(Cap::CalendarWrite) { "yes" } else { "no" },
                    if l.write || !yes(Cap::CalendarWrite) { "" } else { " (but the sign-in is read-only: connect with --write)" },
                ));
            }
        }
    }
    Ok(out.join("\n"))
}
