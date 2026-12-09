//! The GitHub and GitLab permission boundary (like `mail_caps`): what each
//! forge capability may do, who may grant it, and the one place that says yes
//! or no. Nothing here runs `gh` or `glab`.
//!
//! Everything is denied by default. A grant is a line in `forge-grants.json`
//! (config folder, hand-editable, versioned) for one host and, optionally, one
//! repo. Only a grant made by the person counts: one made by a mission, an
//! agent, or copied from text in an issue or a page is ignored. `forge.post` can
//! never be granted in this version, whatever the file says: posting as you is a
//! hard stop that asks every time (`autonomy.rs`), single use.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub const FILE: &str = "forge-grants.json";
const VERSION: u32 = 1;
/// The switch (off by default): while it is off every decision is a Deny.
pub const SWITCH: &str = "forge-integration";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cap {
    Read,
    Draft,
    Post,
    Modify,
}

impl Cap {
    pub const ALL: [Cap; 4] = [Cap::Read, Cap::Draft, Cap::Post, Cap::Modify];

    pub fn name(self) -> &'static str {
        match self {
            Cap::Read => "forge.read",
            Cap::Draft => "forge.draft",
            Cap::Post => "forge.post",
            Cap::Modify => "forge.modify",
        }
    }

    pub fn parse(s: &str) -> Option<Cap> {
        Cap::ALL.into_iter().find(|c| c.name() == s.trim())
    }
}

/// Who is acting: the main run, or a reader step (it reads issue and PR text and
/// has no tools beyond reading).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Main,
    Reader,
}

/// One line of `forge-grants.json`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Grant {
    pub cap: String,
    /// `person` or a mission id. Only `person` counts.
    pub by: String,
    /// The host it covers (`github.com`, `gitlab.example.com`).
    pub host: String,
    /// `owner/repo`, or empty for every repo on the host.
    #[serde(default)]
    pub repo: String,
    /// Unix seconds.
    #[serde(default)]
    pub created: i64,
    /// Unix seconds; 0 means it does not expire.
    #[serde(default)]
    pub expires: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Grants {
    pub version: u32,
    #[serde(default)]
    pub grants: Vec<Grant>,
}

impl Default for Grants {
    fn default() -> Self {
        Grants {
            version: VERSION,
            grants: Vec::new(),
        }
    }
}

/// Why a grant line does nothing, if it does nothing.
pub fn ignored_reason(g: &Grant, now: i64) -> Option<&'static str> {
    let Some(cap) = Cap::parse(&g.cap) else {
        return Some("not a capability this version knows");
    };
    if g.by != "person" {
        return Some("not granted by you (a mission, an agent or text from outside cannot grant)");
    }
    if cap == Cap::Post {
        return Some("posting always asks and cannot be granted");
    }
    if g.host.trim().is_empty() {
        return Some("it names no host");
    }
    if g.expires != 0 && g.expires <= now {
        return Some("expired");
    }
    None
}

/// What is being asked, and in which situation.
#[derive(Clone, Debug)]
pub struct Ctx<'a> {
    pub grants: &'a Grants,
    pub now: i64,
    /// The `forge-integration` switch.
    pub on: bool,
    pub role: Role,
    pub private_mode: bool,
    pub host: &'a str,
    /// `owner/repo` when the command names one.
    pub repo: Option<&'a str>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Decision {
    Allow,
    Deny(&'static str),
}

impl Decision {
    pub fn is_allow(&self) -> bool {
        *self == Decision::Allow
    }
}

fn covers(g: &Grant, ctx: &Ctx) -> bool {
    g.host.eq_ignore_ascii_case(ctx.host)
        && (g.repo.is_empty() || ctx.repo.is_some_and(|r| g.repo.eq_ignore_ascii_case(r)))
}

/// The one yes or no. Pure: the same inputs give the same answer.
pub fn decide(cap: Cap, ctx: &Ctx) -> Decision {
    use Decision::{Allow, Deny};
    if !ctx.on {
        return Deny("the forge integration is off");
    }
    if cap == Cap::Post {
        return Deny("posting as you always asks, every time");
    }
    if ctx.role == Role::Reader && cap != Cap::Read {
        return Deny("a reader step has no tool for that");
    }
    if ctx.private_mode {
        return Deny("private mode: nothing is fetched from a forge");
    }
    let granted = ctx
        .grants
        .grants
        .iter()
        .filter(|g| Cap::parse(&g.cap) == Some(cap) && ignored_reason(g, ctx.now).is_none())
        .any(|g| covers(g, ctx));
    if granted {
        Allow
    } else {
        Deny("you have not granted this")
    }
}

// ---- the grant store ----

pub fn path_in(dir: &Path) -> PathBuf {
    dir.join(FILE)
}

/// Reads the file; a missing file is no grants. A file this version cannot
/// read is an error, and callers then treat it as no grants.
pub fn load_in(dir: &Path) -> Result<Grants, String> {
    let text = match std::fs::read_to_string(path_in(dir)) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Grants::default()),
        Err(e) => return Err(format!("{FILE}: {e}")),
    };
    let g: Grants = serde_json::from_str(&text).map_err(|e| format!("{FILE}: {e}"))?;
    if g.version != VERSION {
        return Err(format!(
            "{FILE}: version {} is not one this FRIDAY knows (it knows {VERSION}); no grants count",
            g.version
        ));
    }
    Ok(g)
}

fn save_in(dir: &Path, g: &Grants) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let tmp = dir.join(format!("{FILE}.tmp"));
    let text = serde_json::to_string_pretty(g).map_err(|e| e.to_string())?;
    std::fs::write(&tmp, text + "\n").map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600));
    }
    std::fs::rename(&tmp, path_in(dir)).map_err(|e| e.to_string())
}

fn when(ts: i64) -> String {
    if ts == 0 {
        return "never".into();
    }
    chrono::DateTime::from_timestamp(ts, 0)
        .map(|d| d.format("%Y-%m-%d %H:%M").to_string())
        .unwrap_or_else(|| ts.to_string())
}

fn scope(g: &Grant) -> String {
    if g.repo.is_empty() {
        format!("{} (every repo)", g.host)
    } else {
        format!("{}/{}", g.host, g.repo)
    }
}

/// `host` or `host/owner/repo`, as the person types it. Case is folded.
pub fn parse_scope(s: &str) -> Result<(String, String), String> {
    let word = |p: &str| {
        !p.is_empty()
            && p.chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
    };
    let parts: Vec<&str> = s.split('/').collect();
    match parts.as_slice() {
        [h] if word(h) && h.contains('.') => Ok((h.to_ascii_lowercase(), String::new())),
        [h, o, n] if word(h) && h.contains('.') && word(o) && word(n) => {
            Ok((h.to_ascii_lowercase(), format!("{o}/{n}")))
        }
        _ => Err("Say where: <host> or <host>/<owner>/<repo>, for example github.com or github.com/example-org/demo.".into()),
    }
}

/// Adds the person's grant, replacing an earlier one with the same capability,
/// host and repo. `forge.post` is refused here as well as in `decide`.
pub fn add_in(dir: &Path, g: Grant) -> Result<(), String> {
    if let Some(why) = ignored_reason(&g, 0) {
        if why != "expired" {
            return Err(format!("{}: {why}", g.cap));
        }
    }
    let mut all = load_in(dir)?;
    all.grants
        .retain(|x| !(x.cap == g.cap && x.host.eq_ignore_ascii_case(&g.host) && x.repo == g.repo));
    all.grants.push(g);
    save_in(dir, &all)
}

/// `friday forge grants list`.
pub fn list_in(dir: &Path, now: i64) -> String {
    let g = match load_in(dir) {
        Ok(g) => g,
        Err(e) => return format!("{e}\nNothing is granted."),
    };
    if g.grants.is_empty() {
        return "No forge grants: every forge capability is denied.\n(friday forge grant read <host>[/<owner/repo>] lets FRIDAY read; posting always asks.)".into();
    }
    let mut out = String::new();
    for (i, x) in g.grants.iter().enumerate() {
        out += &format!(
            "{}. {}  {}  granted by {}  expires {}",
            i + 1,
            x.cap,
            scope(x),
            x.by,
            when(x.expires)
        );
        if let Some(why) = ignored_reason(x, now) {
            out += &format!("  [ignored: {why}]");
        }
        out.push('\n');
    }
    out.trim_end().to_string()
}

/// `friday forge grants revoke <n>` (n counts from 1, as `list` shows).
pub fn revoke_in(dir: &Path, n: usize) -> Result<String, String> {
    let mut g = load_in(dir)?;
    if n == 0 || n > g.grants.len() {
        return Err(format!("There is no grant {n} (friday forge grants list)."));
    }
    let x = g.grants.remove(n - 1);
    save_in(dir, &g)?;
    Ok(format!("Revoked {} ({}).", x.cap, scope(&x)))
}

/// `friday forge grants clear`.
pub fn clear_in(dir: &Path) -> Result<String, String> {
    let n = load_in(dir).map(|g| g.grants.len()).unwrap_or(0);
    save_in(dir, &Grants::default())?;
    Ok(format!(
        "Cleared {n} grant(s). Every forge capability is denied."
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_800_000_000;

    fn grant(cap: &str, by: &str, host: &str, repo: &str) -> Grant {
        Grant {
            cap: cap.into(),
            by: by.into(),
            host: host.into(),
            repo: repo.into(),
            created: NOW - 1,
            expires: 0,
        }
    }

    fn ctx<'a>(g: &'a Grants, host: &'a str, repo: Option<&'a str>) -> Ctx<'a> {
        Ctx {
            grants: g,
            now: NOW,
            on: true,
            role: Role::Main,
            private_mode: false,
            host,
            repo,
        }
    }

    fn tmp(name: &str) -> PathBuf {
        let d =
            std::env::temp_dir().join(format!("friday-forge-caps-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn denied_by_default() {
        let g = Grants::default();
        for cap in Cap::ALL {
            assert!(!decide(cap, &ctx(&g, "github.com", None)).is_allow());
        }
    }

    #[test]
    fn a_host_grant_covers_every_repo_and_a_repo_grant_only_its_repo() {
        let g = Grants {
            version: 1,
            grants: vec![
                grant("forge.read", "person", "github.com", ""),
                grant("forge.read", "person", "gitlab.com", "example-group/demo"),
            ],
        };
        assert!(decide(Cap::Read, &ctx(&g, "github.com", None)).is_allow());
        assert!(decide(Cap::Read, &ctx(&g, "GitHub.com", Some("a/b"))).is_allow());
        assert!(!decide(Cap::Read, &ctx(&g, "ghe.example.com", None)).is_allow());
        assert!(decide(
            Cap::Read,
            &ctx(&g, "gitlab.com", Some("example-group/demo"))
        )
        .is_allow());
        assert!(!decide(
            Cap::Read,
            &ctx(&g, "gitlab.com", Some("example-group/other"))
        )
        .is_allow());
        // A search names no repo, so a repo grant does not cover it.
        assert!(!decide(Cap::Read, &ctx(&g, "gitlab.com", None)).is_allow());
        // Reading does not grant drafting or changing.
        assert!(!decide(Cap::Draft, &ctx(&g, "github.com", None)).is_allow());
        assert!(!decide(Cap::Modify, &ctx(&g, "github.com", None)).is_allow());
    }

    #[test]
    fn only_the_person_can_grant_and_expiry_counts() {
        let mut expired = grant("forge.read", "person", "github.com", "");
        expired.expires = NOW - 5;
        let g = Grants {
            version: 1,
            grants: vec![
                grant("forge.read", "mission-7", "github.com", ""),
                grant("forge.read", "agent", "github.com", ""),
                grant("forge.read", "", "github.com", ""),
                grant("forge.nonsense", "person", "github.com", ""),
                grant("forge.read", "person", "", ""),
                expired,
            ],
        };
        assert!(!decide(Cap::Read, &ctx(&g, "github.com", None)).is_allow());
        let list = {
            let d = tmp("ignored");
            save_in(&d, &g).unwrap();
            list_in(&d, NOW)
        };
        assert_eq!(list.matches("[ignored:").count(), 6, "{list}");
    }

    #[test]
    fn posting_is_never_allowed_even_with_every_grant_written() {
        let g = Grants {
            version: 1,
            grants: Cap::ALL
                .iter()
                .map(|c| grant(c.name(), "person", "github.com", ""))
                .collect(),
        };
        for role in [Role::Main, Role::Reader] {
            let mut c = ctx(&g, "github.com", Some("a/b"));
            c.role = role;
            assert!(matches!(decide(Cap::Post, &c), Decision::Deny(_)));
        }
        // And a reader may only read.
        let mut c = ctx(&g, "github.com", None);
        c.role = Role::Reader;
        assert!(decide(Cap::Read, &c).is_allow());
        for cap in [Cap::Draft, Cap::Modify] {
            assert!(!decide(cap, &c).is_allow());
        }
    }

    #[test]
    fn the_switch_and_private_mode_win() {
        let g = Grants {
            version: 1,
            grants: vec![grant("forge.read", "person", "github.com", "")],
        };
        let mut c = ctx(&g, "github.com", None);
        assert!(decide(Cap::Read, &c).is_allow());
        c.on = false;
        assert!(!decide(Cap::Read, &c).is_allow());
        c.on = true;
        c.private_mode = true;
        assert!(!decide(Cap::Read, &c).is_allow());
    }

    #[test]
    fn add_list_revoke_clear_and_post_is_refused() {
        let d = tmp("store");
        assert!(list_in(&d, NOW).contains("denied"));
        add_in(&d, grant("forge.read", "person", "github.com", "")).unwrap();
        add_in(&d, grant("forge.read", "person", "github.com", "a/b")).unwrap();
        // The same capability, host and repo replaces itself.
        add_in(&d, grant("forge.read", "person", "GITHUB.com", "")).unwrap();
        assert_eq!(load_in(&d).unwrap().grants.len(), 2);
        assert!(add_in(&d, grant("forge.post", "person", "github.com", "")).is_err());
        assert!(add_in(&d, grant("forge.read", "mission-1", "github.com", "")).is_err());
        assert!(list_in(&d, NOW).contains("github.com/a/b"));
        assert!(revoke_in(&d, 9).is_err());
        assert!(revoke_in(&d, 1).unwrap().contains("Revoked forge.read"));
        assert_eq!(load_in(&d).unwrap().grants.len(), 1);
        assert!(clear_in(&d).unwrap().contains("Cleared 1"));
        assert!(load_in(&d).unwrap().grants.is_empty());
    }

    #[test]
    fn a_file_of_another_version_grants_nothing() {
        let d = tmp("version");
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(
            path_in(&d),
            r#"{"version":9,"grants":[{"cap":"forge.read","by":"person","host":"github.com"}]}"#,
        )
        .unwrap();
        assert!(load_in(&d).is_err());
        assert!(list_in(&d, NOW).contains("Nothing is granted"));
    }

    #[test]
    fn scope_is_parsed_strictly() {
        assert_eq!(
            parse_scope("GitHub.com").unwrap(),
            ("github.com".into(), String::new())
        );
        assert_eq!(
            parse_scope("github.com/example-org/demo").unwrap(),
            ("github.com".into(), "example-org/demo".into())
        );
        for bad in [
            "",
            "github",
            "github.com/x",
            "github.com/a/b/c",
            "a b.com",
            "-x/..;",
        ] {
            assert!(parse_scope(bad).is_err(), "{bad}");
        }
    }
}
