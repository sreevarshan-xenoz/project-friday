//! Features the person switched off (`friday feature <name> off`, the
//! Features page). The list is read each time, so a switch counts from the
//! next ask without a restart.

use std::path::PathBuf;

fn config_dir() -> PathBuf {
    #[cfg(windows)]
    let base = std::env::var_os("APPDATA").map(PathBuf::from);
    #[cfg(not(windows))]
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")));
    base.unwrap_or_default().join("friday")
}

/// `features-off` in FRIDAY's config folder (`$XDG_CONFIG_HOME/friday`), one
/// name per line. On Windows the tray lists them in `FRIDAY_FEATURES_OFF`,
/// comma-separated, instead.
fn off_file() -> PathBuf {
    config_dir().join("features-off")
}

/// Whether `name` is on: not a line of the file, nor in the variable.
pub fn on(name: &str) -> bool {
    let file = std::fs::read_to_string(off_file()).unwrap_or_default();
    let var = std::env::var("FRIDAY_FEATURES_OFF").unwrap_or_default();
    on_in(&file, &var, name)
}

/// Whether an opt-in feature `name` is on (default OFF): its flag file exists
/// in FRIDAY's config folder (`$XDG_CONFIG_HOME/friday/<name>`) and it is not
/// switched off in `features-off` or `FRIDAY_FEATURES_OFF`.
pub fn opt_in_on(name: &str) -> bool {
    let dir = config_dir();
    let file = std::fs::read_to_string(dir.join("features-off")).unwrap_or_default();
    let var = std::env::var("FRIDAY_FEATURES_OFF").unwrap_or_default();
    opt_in_on_in(&dir, &file, &var, name)
}

fn opt_in_on_in(config_dir: &std::path::Path, file: &str, var: &str, name: &str) -> bool {
    on_in(file, var, name) && config_dir.join(name).is_file()
}

fn on_in(file: &str, var: &str, name: &str) -> bool {
    !file.lines().any(|l| l.trim() == name) && !var.split(',').any(|v| v.trim() == name)
}

#[cfg(test)]
mod tests {
    use super::{on_in, opt_in_on_in};

    #[test]
    fn a_feature_is_on_unless_listed() {
        assert!(on_in("", "", "area-text"));
        assert!(!on_in("mentions\narea-text\n", "", "area-text"));
        assert!(!on_in("", "update-check, couldnt-check", "couldnt-check"));
        // Whole names only.
        assert!(on_in("area-text-old\n", "area", "area-text"));
    }

    #[test]
    fn an_opt_in_feature_is_off_until_flagged() {
        let dir = std::env::temp_dir().join(format!("friday-optin-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        assert!(!opt_in_on_in(&dir, "", "", "hedged-first-answer"));
        std::fs::write(dir.join("hedged-first-answer"), "").unwrap();
        assert!(opt_in_on_in(&dir, "", "", "hedged-first-answer"));
        assert!(!opt_in_on_in(
            &dir,
            "hedged-first-answer\n",
            "",
            "hedged-first-answer"
        ));
        assert!(!opt_in_on_in(
            &dir,
            "",
            "hedged-first-answer",
            "hedged-first-answer"
        ));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
