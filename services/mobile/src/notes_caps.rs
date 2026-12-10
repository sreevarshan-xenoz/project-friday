//! The notes permission boundary (like `mail_caps` and `forge_caps`): what each
//! notes capability may do, who may grant it, and the one place that says yes
//! or no. Nothing here reads a vault.
//!
//! Everything is denied by default. A grant is a line in `notes-grants.json`
//! (config folder, hand-editable, versioned) for one named vault. Only a grant
//! made by the person counts: one made by a mission, an agent, or copied from
//! the text of a note is ignored. `notes.write` (changing an existing note) can
//! never be granted in this version, whatever the file says: overwriting or
//! appending to a note that is there is the overwrite hard stop (`autonomy.rs`).

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub const FILE: &str = "notes-grants.json";
const VERSION: u32 = 1;
/// The switch (off by default): while it is off every decision is a Deny.
pub const SWITCH: &str = "notes-integration";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cap {
    Read,
    Create,
    Write,
}

impl Cap {
    pub const ALL: [Cap; 3] = [Cap::Read, Cap::Create, Cap::Write];

    pub fn name(self) -> &'static str {
        match self {
            Cap::Read => "notes.read",
            Cap::Create => "notes.create",
            Cap::Write => "notes.write",
        }
    }

    pub fn parse(s: &str) -> Option<Cap> {
        Cap::ALL.into_iter().find(|c| c.name() == s.trim())
    }
}

/// One line of `notes-grants.json`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Grant {
    pub cap: String,
    /// `person` or a mission id. Only `person` counts.
    pub by: String,
    /// The vault's name (`friday notes vault add`).
    pub vault: String,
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
    if cap == Cap::Write {
        return Some("changing an existing note always asks and cannot be granted");
    }
    if g.vault.trim().is_empty() {
        return Some("it names no vault");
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
    /// The `notes-integration` switch.
    pub on: bool,
    pub vault: &'a str,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Decision {
    Allow,
    Deny(&'static str),
}

/// The one yes or no. Pure: the same inputs give the same answer.
pub fn decide(cap: Cap, ctx: &Ctx) -> Decision {
    use Decision::{Allow, Deny};
    if !ctx.on {
        return Deny("the notes integration is off");
    }
    if cap == Cap::Write {
        return Deny("changing an existing note always asks, every time");
    }
    let granted = ctx.grants.grants.iter().any(|g| {
        Cap::parse(&g.cap) == Some(cap)
            && ignored_reason(g, ctx.now).is_none()
            && g.vault.eq_ignore_ascii_case(ctx.vault)
    });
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

/// Adds the person's grant, replacing an earlier one with the same capability
/// and vault. `notes.write` is refused here as well as in `decide`.
pub fn add_in(dir: &Path, g: Grant) -> Result<(), String> {
    if let Some(why) = ignored_reason(&g, 0) {
        if why != "expired" {
            return Err(format!("{}: {why}", g.cap));
        }
    }
    let mut all = load_in(dir)?;
    all.grants
        .retain(|x| !(x.cap == g.cap && x.vault.eq_ignore_ascii_case(&g.vault)));
    all.grants.push(g);
    save_in(dir, &all)
}

/// `friday notes grants list`.
pub fn list_in(dir: &Path, now: i64) -> String {
    let g = match load_in(dir) {
        Ok(g) => g,
        Err(e) => return format!("{e}\nNothing is granted."),
    };
    if g.grants.is_empty() {
        return "No notes grants: every notes capability is denied.\n(friday notes grant read <vault> lets FRIDAY read a vault; changing an existing note always asks.)".into();
    }
    let mut out = String::new();
    for (i, x) in g.grants.iter().enumerate() {
        out += &format!(
            "{}. {}  vault {}  granted by {}  expires {}",
            i + 1,
            x.cap,
            x.vault,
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

/// `friday notes grants revoke <n>` (n counts from 1, as `list` shows).
pub fn revoke_in(dir: &Path, n: usize) -> Result<String, String> {
    let mut g = load_in(dir)?;
    if n == 0 || n > g.grants.len() {
        return Err(format!("There is no grant {n} (friday notes grants list)."));
    }
    let x = g.grants.remove(n - 1);
    save_in(dir, &g)?;
    Ok(format!("Revoked {} (vault {}).", x.cap, x.vault))
}

/// `friday notes grants clear`.
pub fn clear_in(dir: &Path) -> Result<String, String> {
    let n = load_in(dir).map(|g| g.grants.len()).unwrap_or(0);
    save_in(dir, &Grants::default())?;
    Ok(format!(
        "Cleared {n} grant(s). Every notes capability is denied."
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_800_000_000;

    fn grant(cap: &str, by: &str, vault: &str) -> Grant {
        Grant {
            cap: cap.into(),
            by: by.into(),
            vault: vault.into(),
            created: NOW - 1,
            expires: 0,
        }
    }

    fn ctx<'a>(g: &'a Grants, vault: &'a str) -> Ctx<'a> {
        Ctx {
            grants: g,
            now: NOW,
            on: true,
            vault,
        }
    }

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!(
            "friday-notes-caps-{name}-{}-{}",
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
            assert!(matches!(decide(c, &ctx(&g, "demo")), Decision::Deny(_)));
        }
    }

    #[test]
    fn a_person_grant_covers_its_vault_only_and_only_while_on() {
        let g = Grants {
            version: 1,
            grants: vec![grant("notes.read", "person", "Demo")],
        };
        assert_eq!(decide(Cap::Read, &ctx(&g, "demo")), Decision::Allow);
        assert!(matches!(
            decide(Cap::Read, &ctx(&g, "other")),
            Decision::Deny(_)
        ));
        assert!(matches!(
            decide(Cap::Create, &ctx(&g, "demo")),
            Decision::Deny(_)
        ));
        let mut c = ctx(&g, "demo");
        c.on = false;
        assert!(matches!(decide(Cap::Read, &c), Decision::Deny(_)));
    }

    #[test]
    fn a_grant_by_anyone_else_or_expired_does_nothing_and_write_is_never_granted() {
        let mut old = grant("notes.read", "person", "demo");
        old.expires = NOW - 1;
        let g = Grants {
            version: 1,
            grants: vec![
                grant("notes.read", "mission-7", "demo"),
                grant("notes.create", "note-text", "demo"),
                grant("notes.write", "person", "demo"),
                old,
            ],
        };
        for c in Cap::ALL {
            assert!(matches!(decide(c, &ctx(&g, "demo")), Decision::Deny(_)));
        }
    }

    #[test]
    fn the_store_adds_lists_revokes_and_refuses_write() {
        let d = tmp("store");
        add_in(&d, grant("notes.read", "person", "demo")).unwrap();
        add_in(&d, grant("notes.create", "person", "demo")).unwrap();
        add_in(&d, grant("notes.read", "person", "DEMO")).unwrap();
        assert_eq!(load_in(&d).unwrap().grants.len(), 2);
        assert!(add_in(&d, grant("notes.write", "person", "demo")).is_err());
        assert!(add_in(&d, grant("notes.read", "mission-1", "demo")).is_err());
        assert!(list_in(&d, NOW).contains("notes.create"));
        assert!(revoke_in(&d, 9).is_err());
        revoke_in(&d, 1).unwrap();
        assert_eq!(load_in(&d).unwrap().grants.len(), 1);
        clear_in(&d).unwrap();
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
