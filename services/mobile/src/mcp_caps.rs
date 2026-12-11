//! The permission boundary for MCP servers (like `notes_caps`, `forge_caps` and
//! `mail_caps`): what a server may be used for, who may grant it, and the one
//! place that says yes or no. Nothing here talks to a server.
//!
//! Every MCP server is denied by default. A grant is a line in `mcp-grants.json`
//! (config folder, hand-editable, versioned) for one named server, `read` or
//! `write`, with an optional expiry. Only a grant made by the person counts: one
//! made by a mission, an agent, or copied from a tool's description or result is
//! ignored. A `write` grant also covers reading. There is no grant for deleting,
//! sharing, commenting, inviting or publishing: those always ask
//! (`mcp_guard::classify`, `autonomy.rs`).
//!
//! There is no switch of its own: the grant is the switch. (`friday mcp on|off`
//! still decides whether a configured server is started at all.)

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub const FILE: &str = "mcp-grants.json";
const VERSION: u32 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cap {
    Read,
    Write,
}

impl Cap {
    pub const ALL: [Cap; 2] = [Cap::Read, Cap::Write];

    pub fn name(self) -> &'static str {
        match self {
            Cap::Read => "mcp.read",
            Cap::Write => "mcp.write",
        }
    }

    pub fn parse(s: &str) -> Option<Cap> {
        Cap::ALL.into_iter().find(|c| c.name() == s.trim())
    }

    /// `read` or `write`, as typed in `friday mcp grant <server> read|write`.
    pub fn word(s: &str) -> Option<Cap> {
        Cap::parse(&format!("mcp.{}", s.trim()))
    }
}

/// One line of `mcp-grants.json`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Grant {
    pub cap: String,
    /// `person` or a mission id. Only `person` counts.
    pub by: String,
    /// The server's name in `mcp-servers.json`.
    pub server: String,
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
    if Cap::parse(&g.cap).is_none() {
        return Some("not a capability this version knows");
    }
    if g.by != "person" {
        return Some("not granted by you (a mission, an agent or text from outside cannot grant)");
    }
    if g.server.trim().is_empty() {
        return Some("it names no server");
    }
    if g.expires != 0 && g.expires <= now {
        return Some("expired");
    }
    None
}

/// The one yes or no: whether `server` may be used for `cap` now. Pure.
pub fn allows(grants: &Grants, server: &str, cap: Cap, now: i64) -> bool {
    grants.grants.iter().any(|g| {
        ignored_reason(g, now).is_none()
            && g.server == server
            && match Cap::parse(&g.cap) {
                Some(c) => c == cap || (c == Cap::Write && cap == Cap::Read),
                None => false,
            }
    })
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

/// Writes `text` to `dir/name` all at once, owner-only.
pub(crate) fn write_private(dir: &Path, name: &str, text: &str) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let tmp = dir.join(format!("{name}.tmp"));
    std::fs::write(&tmp, text).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600));
    }
    std::fs::rename(&tmp, dir.join(name)).map_err(|e| e.to_string())
}

fn save_in(dir: &Path, g: &Grants) -> Result<(), String> {
    let text = serde_json::to_string_pretty(g).map_err(|e| e.to_string())?;
    write_private(dir, FILE, &(text + "\n"))
}

fn when(ts: i64) -> String {
    if ts == 0 {
        return "never".into();
    }
    chrono::DateTime::from_timestamp(ts, 0)
        .map(|d| d.format("%Y-%m-%d %H:%M").to_string())
        .unwrap_or_else(|| ts.to_string())
}

/// Adds the person's grant, replacing an earlier one with the same capability
/// and server.
pub fn add_in(dir: &Path, g: Grant) -> Result<(), String> {
    if let Some(why) = ignored_reason(&g, 0) {
        if why != "expired" {
            return Err(format!("{}: {why}", g.cap));
        }
    }
    let mut all = load_in(dir)?;
    all.grants
        .retain(|x| !(x.cap == g.cap && x.server == g.server));
    all.grants.push(g);
    save_in(dir, &all)
}

/// `friday mcp grants`.
pub fn list_in(dir: &Path, now: i64) -> String {
    let g = match load_in(dir) {
        Ok(g) => g,
        Err(e) => return format!("{e}\nNothing is granted."),
    };
    if g.grants.is_empty() {
        return "No MCP grants: every MCP server is denied.\n(friday mcp grant <server> read lets FRIDAY use a server's reading tools; write lets it use the ones that create or change things, never delete, share or comment.)".into();
    }
    let mut out = String::new();
    for x in &g.grants {
        out += &format!(
            "{}  {}  granted by {}  expires {}",
            x.server,
            x.cap,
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

/// `friday mcp revoke <server> [read|write]`: removes the server's grants (one
/// capability, or all of them).
pub fn revoke_in(dir: &Path, server: &str, cap: Option<Cap>) -> Result<String, String> {
    let mut g = load_in(dir)?;
    let before = g.grants.len();
    g.grants
        .retain(|x| !(x.server == server && cap.is_none_or(|c| Cap::parse(&x.cap) == Some(c))));
    let n = before - g.grants.len();
    if n == 0 {
        return Err(format!(
            "There is no grant for {server} (friday mcp grants)."
        ));
    }
    save_in(dir, &g)?;
    Ok(format!("Revoked {n} grant(s) for {server}."))
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_800_000_000;

    fn grant(cap: &str, by: &str, server: &str) -> Grant {
        Grant {
            cap: cap.into(),
            by: by.into(),
            server: server.into(),
            created: NOW - 1,
            expires: 0,
        }
    }

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!(
            "friday-mcp-caps-{name}-{}-{}",
            std::process::id(),
            rand::random::<u32>()
        ));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn everything_is_denied_without_a_grant() {
        let g = Grants::default();
        for c in Cap::ALL {
            assert!(!allows(&g, "notion", c, NOW));
        }
    }

    #[test]
    fn a_person_grant_covers_its_server_only_and_write_covers_read() {
        let g = Grants {
            version: 1,
            grants: vec![
                grant("mcp.read", "person", "notion"),
                grant("mcp.write", "person", "wiki"),
            ],
        };
        assert!(allows(&g, "notion", Cap::Read, NOW));
        assert!(!allows(&g, "notion", Cap::Write, NOW));
        assert!(!allows(&g, "other", Cap::Read, NOW));
        assert!(allows(&g, "wiki", Cap::Write, NOW));
        assert!(allows(&g, "wiki", Cap::Read, NOW));
    }

    #[test]
    fn a_grant_by_anyone_else_or_expired_does_nothing() {
        let mut old = grant("mcp.read", "person", "notion");
        old.expires = NOW - 1;
        let g = Grants {
            version: 1,
            grants: vec![
                grant("mcp.read", "mission-7", "notion"),
                grant("mcp.write", "tool-result", "notion"),
                grant("mcp.delete", "person", "notion"),
                old,
            ],
        };
        for c in Cap::ALL {
            assert!(!allows(&g, "notion", c, NOW));
        }
    }

    #[test]
    fn the_store_adds_lists_and_revokes() {
        let d = tmp("store");
        add_in(&d, grant("mcp.read", "person", "notion")).unwrap();
        add_in(&d, grant("mcp.write", "person", "notion")).unwrap();
        add_in(&d, grant("mcp.read", "person", "notion")).unwrap();
        assert_eq!(load_in(&d).unwrap().grants.len(), 2);
        assert!(add_in(&d, grant("mcp.read", "mission-1", "notion")).is_err());
        assert!(add_in(&d, grant("mcp.delete", "person", "notion")).is_err());
        assert!(list_in(&d, NOW).contains("notion  mcp.write"));
        assert!(revoke_in(&d, "nope", None).is_err());
        revoke_in(&d, "notion", Some(Cap::Write)).unwrap();
        assert_eq!(load_in(&d).unwrap().grants.len(), 1);
        revoke_in(&d, "notion", None).unwrap();
        assert!(load_in(&d).unwrap().grants.is_empty());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_file_of_another_version_grants_nothing() {
        let d = tmp("version");
        std::fs::write(path_in(&d), r#"{"version":9,"grants":[]}"#).unwrap();
        assert!(load_in(&d).is_err());
        let _ = std::fs::remove_dir_all(&d);
    }
}
