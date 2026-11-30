//! A monthly cap on what paid providers may use (`friday limit`, switch:
//! monthly-limit). Each successful call to a provider that is neither local
//! nor a free tier adds its tokens to this month's counter (the provider's
//! own count when it gives one, else an estimate of a quarter of the prompt's
//! characters). Once the counter reaches the cap, those providers are
//! skipped until next month; free and local ones go on. The counter is its
//! own small file, not the egress log, which is trimmed to about 1 MB.

use std::path::{Path, PathBuf};

/// What a person is told when the cap has stopped every provider left.
pub const REACHED: &str = "Your monthly AI limit is reached, so paid providers are skipped until \
    next month, and no free provider could answer just now. See it with `friday limit`, raise it \
    or remove it with `friday limit off`.";

fn config_dir() -> Option<PathBuf> {
    std::env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .map(|d| d.join("friday"))
}

/// This month, as the counter's file name carries it (local time).
pub fn month_now() -> String {
    chrono::Local::now().format("%Y-%m").to_string()
}

/// The cap in tokens from `monthly-token-limit` in `config`, if one is set.
pub fn limit_in(config: &Path) -> Option<u64> {
    std::fs::read_to_string(config.join("monthly-token-limit"))
        .ok()?
        .trim()
        .parse::<u64>()
        .ok()
        .filter(|n| *n > 0)
}

fn counter(state: &Path, month: &str) -> PathBuf {
    state.join(format!("spend-{month}"))
}

/// Tokens counted so far in `month`.
pub fn used_in(state: &Path, month: &str) -> u64 {
    std::fs::read_to_string(counter(state, month))
        .ok()
        .and_then(|t| t.trim().parse().ok())
        .unwrap_or(0)
}

/// One writer at a time, so two calls finishing together both count.
static ADD: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Adds `tokens` to `month`'s counter (owner-only file).
pub fn add_in(state: &Path, month: &str, tokens: u64) {
    if tokens == 0 {
        return;
    }
    let _one = ADD.lock().unwrap_or_else(|e| e.into_inner());
    let total = used_in(state, month).saturating_add(tokens);
    let _ = std::fs::create_dir_all(state);
    let path = counter(state, month);
    let tmp = path.with_extension("tmp");
    #[cfg(unix)]
    let written = {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(&tmp)
            .and_then(|mut f| write!(f, "{total}"))
            .is_ok()
    };
    #[cfg(not(unix))]
    let written = std::fs::write(&tmp, total.to_string()).is_ok();
    // A failed write leaves the counter as it was, never a stale temp file.
    if written {
        let _ = std::fs::rename(&tmp, &path);
    }
}

/// Whether `used` has reached the cap in `config`.
pub fn reached_in(config: &Path, state: &Path, month: &str) -> bool {
    limit_in(config).is_some_and(|cap| used_in(state, month) >= cap)
}

/// The folders the cap reads and writes by default: FRIDAY's config folder
/// (where `friday limit` keeps the cap; empty when there is no home folder,
/// so no cap is set) and its state folder (the counter).
pub fn default_dirs() -> (PathBuf, PathBuf) {
    (
        config_dir().unwrap_or_default(),
        crate::egress::default_state_dir(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("friday-budget-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn the_cap_is_a_positive_number_or_nothing() {
        let c = dir("cap");
        assert_eq!(limit_in(&c), None);
        for (text, want) in [
            ("500000\n", Some(500_000)),
            ("0", None),
            ("lots", None),
            ("-5", None),
        ] {
            std::fs::write(c.join("monthly-token-limit"), text).unwrap();
            assert_eq!(limit_in(&c), want, "{text:?}");
        }
    }

    #[test]
    fn paid_tokens_add_up_by_month_and_reach_the_cap() {
        let (c, s) = (dir("c"), dir("s"));
        std::fs::write(c.join("monthly-token-limit"), "1000").unwrap();
        assert!(!reached_in(&c, &s, "2026-11"));
        add_in(&s, "2026-11", 600);
        add_in(&s, "2026-11", 0);
        assert_eq!(used_in(&s, "2026-11"), 600);
        assert!(!reached_in(&c, &s, "2026-11"));
        add_in(&s, "2026-11", 400);
        assert!(reached_in(&c, &s, "2026-11"));
        // A new month starts at zero; no cap never stops anything.
        assert!(!reached_in(&c, &s, "2026-12"));
        std::fs::remove_file(c.join("monthly-token-limit")).unwrap();
        assert!(!reached_in(&c, &s, "2026-11"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(s.join("spend-2026-11"))
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o600);
        }
    }
}
