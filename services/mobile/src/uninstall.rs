//! Safe target resolution for `friday uninstall --purge`.
//!
//! Resolves only FRIDAY's own XDG state, config, and data folders inside the
//! person's `HOME` directory. Returns nothing (`Vec::new()`) for any unsafe
//! case: unset/empty/root `HOME`, a non-absolute or root XDG base, a symlinked
//! target folder, `$HOME` itself, or any path that resolves outside `$HOME`.

use std::collections::HashSet;
use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf};

fn is_root(path: &Path) -> bool {
    path.parent().is_none()
}

fn has_parent_dir(path: &Path) -> bool {
    path.components().any(|c| matches!(c, Component::ParentDir))
}

/// Resolves FRIDAY's three user-data folders (`state`, `config`, `data`) when
/// they exist and are safely inside `HOME`.
///
/// Returns an empty vector if `HOME` is missing, empty, root, relative, or
/// unresolvable, or if any configured XDG folder or target is a symlink, not a
/// directory, `$HOME` itself, or resolves outside `$HOME`.
pub fn purge_targets(env: impl Fn(&str) -> Option<String>) -> Vec<PathBuf> {
    let Some(home_raw) = env("HOME").filter(|s| !s.is_empty()) else {
        return Vec::new();
    };
    let home_path = PathBuf::from(&home_raw);
    if !home_path.is_absolute() || is_root(&home_path) || has_parent_dir(&home_path) {
        return Vec::new();
    }
    let Ok(home_real) = std::fs::canonicalize(&home_path) else {
        return Vec::new();
    };
    if is_root(&home_real) || !home_real.is_dir() {
        return Vec::new();
    }

    let specs = [
        ("XDG_STATE_HOME", ".local/state"),
        ("XDG_CONFIG_HOME", ".config"),
        ("XDG_DATA_HOME", ".local/share"),
    ];

    let mut seen = HashSet::new();
    let mut out = Vec::new();

    for (xdg_var, default_rel) in specs {
        let base = match env(xdg_var) {
            Some(v) if !v.is_empty() => {
                let b = PathBuf::from(&v);
                if !b.is_absolute() || is_root(&b) || has_parent_dir(&b) {
                    return Vec::new();
                }
                b
            }
            _ => home_path.join(default_rel),
        };

        match std::fs::symlink_metadata(&base) {
            Ok(_) => {
                let Ok(base_real) = std::fs::canonicalize(&base) else {
                    return Vec::new();
                };
                if !base_real.starts_with(&home_real) {
                    return Vec::new();
                }
            }
            Err(e) if e.kind() == ErrorKind::NotFound => {
                if !base.starts_with(&home_path) {
                    return Vec::new();
                }
            }
            Err(_) => return Vec::new(),
        }

        let target = base.join("friday");
        if target == home_path || is_root(&target) {
            return Vec::new();
        }

        match std::fs::symlink_metadata(&target) {
            Ok(meta) => {
                if meta.file_type().is_symlink() || !meta.file_type().is_dir() {
                    return Vec::new();
                }
                let Ok(real) = std::fs::canonicalize(&target) else {
                    return Vec::new();
                };
                if is_root(&real) || real == home_real || !real.starts_with(&home_real) {
                    return Vec::new();
                }
                if seen.insert(real) {
                    out.push(target);
                }
            }
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            Err(_) => return Vec::new(),
        }
    }

    out
}

#[cfg(test)]
mod tests {
    use super::purge_targets;
    use std::collections::HashMap;
    use std::path::PathBuf;

    fn temp_root(tag: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("friday-uninstall-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn lookup<'a>(map: &'a HashMap<&'a str, String>) -> impl Fn(&str) -> Option<String> + 'a {
        move |k| map.get(k).cloned()
    }

    #[test]
    fn resolves_default_three_folders_inside_home() {
        let root = temp_root("defaults");
        let home = root.join("home");
        let state = home.join(".local/state/friday");
        let config = home.join(".config/friday");
        let data = home.join(".local/share/friday");
        std::fs::create_dir_all(&state).unwrap();
        std::fs::create_dir_all(&config).unwrap();
        std::fs::create_dir_all(&data).unwrap();

        let env = HashMap::from([("HOME", home.to_string_lossy().into_owned())]);
        let got = purge_targets(lookup(&env));
        assert_eq!(got, vec![state, config, data]);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn skips_missing_folders_and_accepts_empty_xdg_vars() {
        let root = temp_root("missing-data");
        let home = root.join("home");
        let state = home.join(".local/state/friday");
        std::fs::create_dir_all(&state).unwrap();

        let env = HashMap::from([
            ("HOME", home.to_string_lossy().into_owned()),
            ("XDG_STATE_HOME", String::new()),
            ("XDG_CONFIG_HOME", String::new()),
            ("XDG_DATA_HOME", String::new()),
        ]);
        let got = purge_targets(lookup(&env));
        assert_eq!(got, vec![state]);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn accepts_custom_xdg_folders_inside_home_and_dedups() {
        let root = temp_root("custom-xdg");
        let home = root.join("home");
        let xdg = home.join("custom");
        let target = xdg.join("friday");
        std::fs::create_dir_all(&target).unwrap();

        let env = HashMap::from([
            ("HOME", home.to_string_lossy().into_owned()),
            ("XDG_STATE_HOME", xdg.to_string_lossy().into_owned()),
            ("XDG_CONFIG_HOME", xdg.to_string_lossy().into_owned()),
        ]);
        let got = purge_targets(lookup(&env));
        assert_eq!(got, vec![target]);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn refuses_unset_empty_root_or_relative_home() {
        let empty_env: HashMap<&str, String> = HashMap::new();
        assert!(purge_targets(lookup(&empty_env)).is_empty());

        for bad_home in ["", "/", "relative/home"] {
            let env = HashMap::from([("HOME", bad_home.to_string())]);
            assert!(
                purge_targets(lookup(&env)).is_empty(),
                "expected empty for HOME={bad_home:?}"
            );
        }
    }

    #[test]
    fn refuses_xdg_outside_home_or_root_or_relative() {
        let root = temp_root("xdg-outside");
        let home = root.join("home");
        let outside = root.join("outside");
        std::fs::create_dir_all(home.join(".config/friday")).unwrap();
        std::fs::create_dir_all(outside.join("friday")).unwrap();

        for bad in [
            outside.to_string_lossy().into_owned(),
            "/".to_string(),
            "relative/dir".to_string(),
            format!("{}/../outside", home.display()),
        ] {
            let env = HashMap::from([
                ("HOME", home.to_string_lossy().into_owned()),
                ("XDG_STATE_HOME", bad.clone()),
            ]);
            assert!(
                purge_targets(lookup(&env)).is_empty(),
                "expected empty for XDG_STATE_HOME={bad:?}"
            );
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    #[cfg(unix)]
    #[test]
    fn refuses_symlinked_target_or_symlinked_ancestor_outside_home() {
        use std::os::unix::fs::symlink;

        let root = temp_root("symlinks");
        let home = root.join("home");
        let outside = root.join("outside");
        std::fs::create_dir_all(home.join(".local/state")).unwrap();
        std::fs::create_dir_all(home.join(".config/friday")).unwrap();
        std::fs::create_dir_all(&outside).unwrap();

        // Direct symlink at target pointing outside $HOME.
        let link = home.join(".local/state/friday");
        symlink(&outside, &link).unwrap();
        let env = HashMap::from([("HOME", home.to_string_lossy().into_owned())]);
        assert!(purge_targets(lookup(&env)).is_empty());

        // Symlink pointing to $HOME itself.
        std::fs::remove_file(&link).unwrap();
        symlink(&home, &link).unwrap();
        assert!(purge_targets(lookup(&env)).is_empty());

        // Symlinked ancestor directory resolving outside $HOME.
        std::fs::remove_file(&link).unwrap();
        let escaped = home.join("escaped");
        symlink(&outside, &escaped).unwrap();
        std::fs::create_dir_all(outside.join("friday")).unwrap();
        let env2 = HashMap::from([
            ("HOME", home.to_string_lossy().into_owned()),
            ("XDG_DATA_HOME", escaped.to_string_lossy().into_owned()),
        ]);
        assert!(purge_targets(lookup(&env2)).is_empty());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn refuses_regular_file_at_target() {
        let root = temp_root("file-target");
        let home = root.join("home");
        std::fs::create_dir_all(home.join(".local/state")).unwrap();
        std::fs::write(home.join(".local/state/friday"), "not a dir").unwrap();

        let env = HashMap::from([("HOME", home.to_string_lossy().into_owned())]);
        assert!(purge_targets(lookup(&env)).is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }
}
