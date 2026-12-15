//! Automatic per-feature disable after an update (switch: `auto-disable-features`).
//!
//! Tracks only feature names, version strings, timestamps, and `(runs, failed)`
//! counts in `feature-health.json` (never question text or paths). If an enabled,
//! non-protected feature starts failing right after an update (within 24 hours,
//! at least 5 runs, at least 60% failure rate, and under 20% or no runs in the
//! previous version), FRIDAY switches that one feature off in `features-off`,
//! writes a one-line notice, and shows it once in the next `friday brief`,
//! `doctor`, or `whats-new`. Turning it back on by hand (`friday feature <name> on`)
//! sets a marker so it is never auto-disabled again for that version.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{LazyLock, Mutex};

use serde::{Deserialize, Serialize};

pub const SWITCH: &str = "auto-disable-features";
pub const HEALTH_FILE: &str = "feature-health.json";
pub const NOTICES_FILE: &str = "auto-disable-notices";
pub const REENABLED_FILE: &str = "feature-reenabled";

/// Window after a version change during which auto-disable applies (24 hours).
pub const WINDOW_SECS: i64 = 24 * 60 * 60;
/// Minimum runs in the current version before auto-disable can trigger.
pub const MIN_RUNS: u64 = 5;

static FILE_LOCK: LazyLock<Mutex<()>> = LazyLock::new(Default::default);

/// Safety, privacy, hard-stop, panic, kill-switch, trust, and consent
/// features that must never be auto-disabled.
pub const PROTECTED_FEATURES: &[&str] = &[
    "action-check",
    "agent-firewall",
    "agent-firewall-strict",
    "always-allow",
    "auto-disable-features",
    "blank-secret-fields",
    "capture-receipt",
    "clipboard-clear",
    "clipboard-expiry",
    "config-guard",
    "consent",
    "daemon-watchdog",
    "earned-trust",
    "egress-receipt",
    "forget-everywhere",
    "free-tiers",
    "free-tiers-everywhere",
    "free-training-ok",
    "hard-stop",
    "kill-switch",
    "ledger",
    "log-chain",
    "mask-history",
    "memory-refusals",
    "monthly-limit",
    "no-inverse-asks",
    "offline-proof",
    "panic",
    "panic-key",
    "private-mode",
    "rehearsal",
    "retention",
    "risk-table",
    "screen-secret-check",
    "sensitive-warn",
    "stale-approvals",
    "stale-plan-guard",
    "standing-reversible",
    "trust",
    "trust-page",
    "typed-confirm",
    "update-rollback",
    "upgrade-restore",
    "voice-confirm",
];

/// Whether `feature` is protected from auto-disable.
pub fn is_protected(feature: &str) -> bool {
    PROTECTED_FEATURES.contains(&feature)
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct FeatureCount {
    pub runs: u64,
    pub failed: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct HealthState {
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub updated_at: i64,
    #[serde(default)]
    pub current: BTreeMap<String, FeatureCount>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prev_version: Option<String>,
    #[serde(default)]
    pub previous: BTreeMap<String, FeatureCount>,
}

/// Pure decision: whether `feature` should be auto-disabled right now.
///
/// Auto-disables only when all of:
/// - `feature` and `current_version` are non-empty
/// - `feature` is not in [`PROTECTED_FEATURES`], not `already_off`, and not
///   manually `reenabled_for_version`
/// - `now` is within the first 24 hours after `updated_at`
/// - `current` has at least 5 runs and a failure rate >= 60%
/// - `previous` had no runs (or is `None`) or had a failure rate < 20%
#[allow(clippy::too_many_arguments)]
pub fn should_disable(
    feature: &str,
    current_version: &str,
    updated_at: i64,
    now: i64,
    current: FeatureCount,
    previous: Option<FeatureCount>,
    already_off: bool,
    reenabled_for_version: bool,
) -> bool {
    if feature.is_empty()
        || current_version.is_empty()
        || is_protected(feature)
        || already_off
        || reenabled_for_version
    {
        return false;
    }
    if now < updated_at || now - updated_at > WINDOW_SECS {
        return false;
    }
    if current.runs < MIN_RUNS {
        return false;
    }
    let failed = current.failed.min(current.runs);
    if (failed as u128) * 5 < (current.runs as u128) * 3 {
        return false;
    }
    match previous {
        None => true,
        Some(prev) if prev.runs == 0 => true,
        Some(prev) => {
            let prev_failed = prev.failed.min(prev.runs);
            (prev_failed as u128) * 5 < (prev.runs as u128)
        }
    }
}

/// Current FRIDAY version (matches `friday whats-new`: `FRIDAY_VERSION`
/// stripped of `.r...` / `-...` when set, else the crate's version).
pub fn current_version() -> String {
    if let Some(v) = std::env::var("FRIDAY_VERSION")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
    {
        let v = v.split(".r").next().unwrap_or(&v);
        return v.split('-').next().unwrap_or(v).to_string();
    }
    env!("CARGO_PKG_VERSION").to_string()
}

/// One-line plain notice shown to the person when a feature is auto-disabled.
pub fn notice_line(feature: &str, failed: u64, runs: u64, version: &str) -> String {
    format!(
        "{feature} was turned off because it failed {failed} of {runs} times since the update to {version}. Turn it back on: friday feature {feature} on"
    )
}

fn write_atomic_0600(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension(format!("tmp.{}", std::process::id()));
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut opts, 0o600);
    let mut f = opts.open(&tmp)?;
    f.write_all(bytes)?;
    f.flush()?;
    drop(f);
    std::fs::rename(&tmp, path)
}

fn append_line_0600(path: &Path, line: &str) -> std::io::Result<()> {
    use std::io::Write;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut opts = std::fs::OpenOptions::new();
    opts.create(true).append(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut opts, 0o600);
    let mut f = opts.open(path)?;
    writeln!(f, "{line}")
}

fn load_health(state_dir: &Path) -> HealthState {
    std::fs::read_to_string(state_dir.join(HEALTH_FILE))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn save_health(state_dir: &Path, state: &HealthState) {
    if let Ok(json) = serde_json::to_string_pretty(state) {
        let _ = write_atomic_0600(&state_dir.join(HEALTH_FILE), json.as_bytes());
    }
}

fn rollover_if_needed(state: &mut HealthState, version: &str, now: i64) -> bool {
    if state.version.is_empty() {
        state.version = version.to_string();
        state.updated_at = now;
        return true;
    }
    if state.version != version {
        state.prev_version = Some(std::mem::take(&mut state.version));
        state.previous = std::mem::take(&mut state.current);
        state.version = version.to_string();
        state.updated_at = now;
        return true;
    }
    false
}

/// Whether `feature` was manually re-enabled by the user during `version`.
pub fn is_reenabled(state_dir: &Path, feature: &str, version: &str) -> bool {
    let text = std::fs::read_to_string(state_dir.join(REENABLED_FILE)).unwrap_or_default();
    text.lines().any(|line| {
        let mut parts = line.split_whitespace();
        matches!(
            (parts.next(), parts.next(), parts.next()),
            (Some(f), Some(v), None) if f == feature && v == version
        )
    })
}

/// Record that the user turned `feature` back on by hand during `version`.
pub fn mark_reenabled(state_dir: &Path, feature: &str, version: &str) -> std::io::Result<()> {
    if feature.is_empty() || version.is_empty() {
        return Ok(());
    }
    let _guard = FILE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    if is_reenabled(state_dir, feature, version) {
        return Ok(());
    }
    append_line_0600(
        &state_dir.join(REENABLED_FILE),
        &format!("{feature} {version}"),
    )
}

fn maybe_disable_one(
    state_dir: &Path,
    config_dir: &Path,
    state: &HealthState,
    feature: &str,
    now: i64,
) -> bool {
    let Some(cur) = state.current.get(feature).copied() else {
        return false;
    };
    let prev = state.previous.get(feature).copied();
    let already_off = !crate::features::on_in_dir(config_dir, feature);
    let reenabled = is_reenabled(state_dir, feature, &state.version);
    if !should_disable(
        feature,
        &state.version,
        state.updated_at,
        now,
        cur,
        prev,
        already_off,
        reenabled,
    ) {
        return false;
    }
    if crate::features::disable_in(config_dir, feature).is_err() {
        return false;
    }
    let line = notice_line(feature, cur.failed.min(cur.runs), cur.runs, &state.version);
    let _ = append_line_0600(&state_dir.join(NOTICES_FILE), &line);
    true
}

/// Sync the current version at daemon startup without recording a feature run.
pub fn sync_version(state_dir: &Path) {
    if cfg!(test) || !crate::features::on(SWITCH) {
        return;
    }
    sync_version_at(
        state_dir,
        &current_version(),
        chrono::Utc::now().timestamp(),
    );
}

pub fn sync_version_at(state_dir: &Path, version: &str, now: i64) {
    if version.is_empty() {
        return;
    }
    let _guard = FILE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut state = load_health(state_dir);
    if rollover_if_needed(&mut state, version, now) {
        save_health(state_dir, &state);
    }
}

/// Record one feature run (`ok = true` or `false`) in `state_dir`, evaluating
/// whether that feature should be auto-disabled right away.
pub fn record(state_dir: &Path, feature: &str, ok: bool) {
    if cfg!(test) || !crate::features::on(SWITCH) {
        return;
    }
    record_at(
        state_dir,
        &crate::features::config_dir(),
        &current_version(),
        feature,
        ok,
        chrono::Utc::now().timestamp(),
    );
}

/// Record one feature run in `state_dir`/`config_dir` at explicit `version` and `now`.
pub fn record_at(
    state_dir: &Path,
    config_dir: &Path,
    version: &str,
    feature: &str,
    ok: bool,
    now: i64,
) {
    if feature.is_empty() || version.is_empty() {
        return;
    }
    let _guard = FILE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut state = load_health(state_dir);
    rollover_if_needed(&mut state, version, now);
    let entry = state.current.entry(feature.to_string()).or_default();
    entry.runs += 1;
    if !ok {
        entry.failed += 1;
    }
    save_health(state_dir, &state);
    maybe_disable_one(state_dir, config_dir, &state, feature, now);
}

/// Evaluate all tracked features in an existing `feature-health.json` and
/// apply any pending auto-disables. Does nothing if `feature-health.json`
/// does not exist yet.
pub fn evaluate_all_at(state_dir: &Path, config_dir: &Path, now: i64) {
    if !state_dir.join(HEALTH_FILE).is_file() {
        return;
    }
    let _guard = FILE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let state = load_health(state_dir);
    if state.version.is_empty() {
        return;
    }
    for feature in state.current.keys() {
        maybe_disable_one(state_dir, config_dir, &state, feature, now);
    }
}

/// Read and clear pending auto-disable notices so each line is shown once.
pub fn consume_notices(state_dir: &Path) -> Vec<String> {
    let path = state_dir.join(NOTICES_FILE);
    let tmp = path.with_extension(format!("tmp.{}", std::process::id()));
    if std::fs::rename(&path, &tmp).is_err() {
        return Vec::new();
    }
    let text = std::fs::read_to_string(&tmp).unwrap_or_default();
    let _ = std::fs::remove_file(&tmp);
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(String::from)
        .collect()
}

/// Evaluate any recorded counts (when enabled) and return pending one-line
/// notices for `friday brief`, consuming them so they show once.
pub fn brief_lines(state_dir: &Path) -> Vec<String> {
    if crate::features::on(SWITCH) {
        evaluate_all_at(
            state_dir,
            &crate::features::config_dir(),
            chrono::Utc::now().timestamp(),
        );
    }
    consume_notices(state_dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dirs(tag: &str) -> (std::path::PathBuf, std::path::PathBuf) {
        let base =
            std::env::temp_dir().join(format!("friday-autoad-{tag}-{}", uuid::Uuid::new_v4()));
        let state = base.join("state");
        let cfg = base.join("config");
        std::fs::create_dir_all(&state).unwrap();
        std::fs::create_dir_all(&cfg).unwrap();
        (state, cfg)
    }

    #[test]
    fn threshold_edges_minimum_runs_and_sixty_percent() {
        let t0 = 1_700_000_000;
        let now = t0 + 60;
        // 4 runs at 100% -> below 5 runs, must not disable.
        assert!(!should_disable(
            "obscura-reader",
            "0.22.0",
            t0,
            now,
            FeatureCount { runs: 4, failed: 4 },
            None,
            false,
            false,
        ));
        // 5 runs, 2 failed (40%) -> below 60%, must not disable.
        assert!(!should_disable(
            "obscura-reader",
            "0.22.0",
            t0,
            now,
            FeatureCount { runs: 5, failed: 2 },
            None,
            false,
            false,
        ));
        // 5 runs, 3 failed (60.0%) -> exact boundary, disables.
        assert!(should_disable(
            "obscura-reader",
            "0.22.0",
            t0,
            now,
            FeatureCount { runs: 5, failed: 3 },
            None,
            false,
            false,
        ));
        // 9 runs, 5 failed (55.5%) -> below 60%, must not disable.
        assert!(!should_disable(
            "obscura-reader",
            "0.22.0",
            t0,
            now,
            FeatureCount { runs: 9, failed: 5 },
            None,
            false,
            false,
        ));
        // 10 runs, 6 failed (60.0%) -> disables.
        assert!(should_disable(
            "obscura-reader",
            "0.22.0",
            t0,
            now,
            FeatureCount {
                runs: 10,
                failed: 6
            },
            None,
            false,
            false,
        ));
    }

    #[test]
    fn previous_version_comparison_blocks_already_failing_features() {
        let t0 = 1_700_000_000;
        let now = t0 + 60;
        let bad_now = FeatureCount { runs: 5, failed: 4 };
        // No runs in previous version -> disables.
        assert!(should_disable(
            "live-web",
            "0.22.0",
            t0,
            now,
            bad_now,
            Some(FeatureCount { runs: 0, failed: 0 }),
            false,
            false,
        ));
        // 1 of 6 (16.7% < 20%) in previous version -> disables.
        assert!(should_disable(
            "live-web",
            "0.22.0",
            t0,
            now,
            bad_now,
            Some(FeatureCount { runs: 6, failed: 1 }),
            false,
            false,
        ));
        // 1 of 5 (20.0%, NOT below 20%) in previous version -> does NOT disable.
        assert!(!should_disable(
            "live-web",
            "0.22.0",
            t0,
            now,
            bad_now,
            Some(FeatureCount { runs: 5, failed: 1 }),
            false,
            false,
        ));
        // 3 of 10 (30%) in previous version -> does NOT disable.
        assert!(!should_disable(
            "live-web",
            "0.22.0",
            t0,
            now,
            bad_now,
            Some(FeatureCount {
                runs: 10,
                failed: 3
            }),
            false,
            false,
        ));
    }

    #[test]
    fn twenty_four_hour_window_boundaries() {
        let t0 = 1_700_000_000;
        let bad_now = FeatureCount { runs: 5, failed: 5 };
        // Clock before updated_at -> does not disable.
        assert!(!should_disable(
            "page-watch",
            "0.22.0",
            t0,
            t0 - 1,
            bad_now,
            None,
            false,
            false,
        ));
        // Exactly at 0s -> disables.
        assert!(should_disable(
            "page-watch",
            "0.22.0",
            t0,
            t0,
            bad_now,
            None,
            false,
            false,
        ));
        // Exactly at 24 hours (86400s) -> disables.
        assert!(should_disable(
            "page-watch",
            "0.22.0",
            t0,
            t0 + WINDOW_SECS,
            bad_now,
            None,
            false,
            false,
        ));
        // 1 second past 24 hours -> does NOT disable.
        assert!(!should_disable(
            "page-watch",
            "0.22.0",
            t0,
            t0 + WINDOW_SECS + 1,
            bad_now,
            None,
            false,
            false,
        ));
    }

    #[test]
    fn protected_features_and_already_off_and_reenabled_never_disable() {
        let t0 = 1_700_000_000;
        let now = t0 + 100;
        let bad = FeatureCount {
            runs: 10,
            failed: 10,
        };
        for feat in PROTECTED_FEATURES {
            assert!(
                !should_disable(feat, "0.22.0", t0, now, bad, None, false, false),
                "protected feature {feat} must never auto-disable"
            );
        }
        // Already off -> never fires again.
        assert!(!should_disable(
            "obscura-reader",
            "0.22.0",
            t0,
            now,
            bad,
            None,
            true,
            false,
        ));
        // Manually re-enabled for this version -> never fires again.
        assert!(!should_disable(
            "obscura-reader",
            "0.22.0",
            t0,
            now,
            bad,
            None,
            false,
            true,
        ));
    }

    #[test]
    fn record_writes_counts_disables_once_and_respects_reenable_marker() {
        let (state, cfg) = temp_dirs("flow");
        let base = state.parent().unwrap().to_path_buf();
        let t0 = 1_700_000_000;

        // Previous version 0.21.0 had 10 healthy runs (0 failures).
        for _ in 0..10 {
            record_at(&state, &cfg, "0.21.0", "obscura-reader", true, t0 - 10_000);
        }
        assert!(crate::features::on_in_dir(&cfg, "obscura-reader"));
        assert!(consume_notices(&state).is_empty());

        // Update to 0.22.0: 1 ok, 3 failed -> 4 runs (below 5).
        record_at(&state, &cfg, "0.22.0", "obscura-reader", true, t0);
        for i in 1..=3 {
            record_at(&state, &cfg, "0.22.0", "obscura-reader", false, t0 + i);
        }
        assert!(crate::features::on_in_dir(&cfg, "obscura-reader"));

        // 5th run fails (4 of 5 = 80% >= 60%) -> auto-disabled once!
        record_at(&state, &cfg, "0.22.0", "obscura-reader", false, t0 + 10);
        assert!(!crate::features::on_in_dir(&cfg, "obscura-reader"));
        let off = std::fs::read_to_string(cfg.join("features-off")).unwrap();
        assert_eq!(off, "obscura-reader\n");

        let notices = consume_notices(&state);
        assert_eq!(
            notices,
            vec![
                "obscura-reader was turned off because it failed 4 of 5 times since the update to 0.22.0. Turn it back on: friday feature obscura-reader on"
            ]
        );
        // Consumed once.
        assert!(consume_notices(&state).is_empty());

        // Verify feature-health.json stores only counts/version/names (no text/paths).
        let health_raw = std::fs::read_to_string(state.join(HEALTH_FILE)).unwrap();
        let health: HealthState = serde_json::from_str(&health_raw).unwrap();
        assert_eq!(health.version, "0.22.0");
        assert_eq!(health.prev_version.as_deref(), Some("0.21.0"));
        assert_eq!(
            health.current.get("obscura-reader"),
            Some(&FeatureCount { runs: 5, failed: 4 })
        );
        assert_eq!(
            health.previous.get("obscura-reader"),
            Some(&FeatureCount {
                runs: 10,
                failed: 0
            })
        );

        // User turns it back on by hand for 0.22.0 -> sets marker, removes from features-off.
        std::fs::write(cfg.join("features-off"), "").unwrap();
        mark_reenabled(&state, "obscura-reader", "0.22.0").unwrap();
        for i in 20..26 {
            record_at(&state, &cfg, "0.22.0", "obscura-reader", false, t0 + i);
        }
        assert!(
            crate::features::on_in_dir(&cfg, "obscura-reader"),
            "must never auto-disable again in the same version after manual re-enable"
        );
        assert!(consume_notices(&state).is_empty());

        // On a subsequent version 0.23.0, if it was <20% in an earlier version? Here 0.22.0 was >20%,
        // so test a fresh feature on 0.23.0 to confirm marker is version-scoped.
        for i in 0..5 {
            record_at(&state, &cfg, "0.23.0", "live-web", false, t0 + 1000 + i);
        }
        assert!(!crate::features::on_in_dir(&cfg, "live-web"));
        assert_eq!(consume_notices(&state).len(), 1);

        let _ = std::fs::remove_dir_all(base);
    }
}
