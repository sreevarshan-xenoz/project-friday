//! Power profile follows the situation (switch: `power-profile`).
//!
//! Off until turned on (`friday power-profile on`, flag file
//! `$XDG_CONFIG_HOME/friday/power-profile`). On battery or during a call,
//! FRIDAY asks `power-profiles-daemon` (`net.hadess.PowerProfiles`) for
//! `power-saver`, and restores the previous profile when the situation ends or
//! when the daemon stops. UPower `OnBattery` changes arrive over D-Bus
//! `PropertiesChanged`; call state (`presence.json`) is read on those signals
//! and on a quiet 60-second tick.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use futures::StreamExt;
use zbus::zvariant::{OwnedValue, Value};

pub const POWER_SAVER: &str = "power-saver";

const UPOWER_NAME: &str = "org.freedesktop.UPower";
const UPOWER_PATH: &str = "/org/freedesktop/UPower";
const PROFILES_NAME: &str = "net.hadess.PowerProfiles";
const PROFILES_PATH: &str = "/net/hadess/PowerProfiles";
const PROPS_IFACE: &str = "org.freedesktop.DBus.Properties";

/// What the watcher should do next for `ActiveProfile`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// Leave `ActiveProfile` and `remembered` as they are.
    Keep,
    /// Remember `remember` (what was active before FRIDAY intervened) and switch to `power-saver`.
    SetPowerSaver { remember: String },
    /// Restore `ActiveProfile` to the remembered profile and forget it.
    Restore(String),
    /// The person changed the profile meanwhile: do nothing and forget `remembered`.
    Forget,
}

/// Pure policy deciding whether to switch to `power-saver`, restore, or leave alone.
///
/// - On battery or on a call: remember `current` once and set `power-saver`, unless it
///   is already `power-saver` or FRIDAY already remembered a profile.
/// - Neither on battery nor on a call: restore `remembered` if `current` is still
///   `power-saver`; if the person changed it meanwhile, do nothing and forget.
/// - Never touches `performance` (or anything else) set by the person while plugged in.
pub fn decide(on_battery: bool, on_call: bool, current: &str, remembered: Option<&str>) -> Action {
    if current.is_empty() {
        return Action::Keep;
    }
    if on_battery || on_call {
        if current == POWER_SAVER || remembered.is_some() {
            Action::Keep
        } else {
            Action::SetPowerSaver {
                remember: current.to_string(),
            }
        }
    } else {
        match remembered {
            None => Action::Keep,
            Some(prev) if current == POWER_SAVER => Action::Restore(prev.to_string()),
            Some(_) => Action::Forget,
        }
    }
}

/// Plain text for the ledger entry when switching to `power-saver`.
pub fn set_action_text(on_battery: bool, on_call: bool) -> &'static str {
    match (on_battery, on_call) {
        (true, true) => "set power-saver (on battery, on a call)",
        (true, false) => "set power-saver (on battery)",
        (false, true) => "set power-saver (on a call)",
        (false, false) => "set power-saver",
    }
}

/// `power-profile` flag file in FRIDAY's config folder.
pub fn flag_file() -> PathBuf {
    flag_file_in(
        std::env::var_os("XDG_CONFIG_HOME").as_deref(),
        std::env::var_os("HOME").as_deref(),
    )
}

fn flag_file_in(xdg: Option<&std::ffi::OsStr>, home: Option<&std::ffi::OsStr>) -> PathBuf {
    let base = xdg
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| home.map(|h| PathBuf::from(h).join(".config")));
    base.unwrap_or_default()
        .join("friday")
        .join("power-profile")
}

/// Whether the person turned this on (flag file present and switch on).
pub fn enabled() -> bool {
    crate::features::on("power-profile") && flag_file().is_file()
}

/// Appends one `did_without_asking` entry to the action log (`friday ledger`).
pub fn record_ledger(state_dir: &Path, action: &str) {
    crate::desktop_tool::append_audit(
        state_dir,
        &serde_json::json!({
            "ts": chrono::Local::now().to_rfc3339(),
            "verb": "did_without_asking",
            "tool": "power-profile",
            "action": action,
            "by": "power profile",
            "ok": true,
        }),
    );
}

fn is_on_call(state_dir: &Path) -> bool {
    let now = chrono::Utc::now().timestamp();
    crate::presence::current(state_dir, now).is_some_and(|p| p.state == "in-call")
}

async fn read_active_profile(conn: &zbus::Connection) -> Option<String> {
    let reply = conn
        .call_method(
            Some(PROFILES_NAME),
            PROFILES_PATH,
            Some(PROPS_IFACE),
            "Get",
            &(PROFILES_NAME, "ActiveProfile"),
        )
        .await
        .ok()?;
    let val = reply.body().deserialize::<OwnedValue>().ok()?;
    <&str>::try_from(&val).ok().map(str::to_string)
}

async fn set_active_profile(conn: &zbus::Connection, profile: &str) -> bool {
    conn.call_method(
        Some(PROFILES_NAME),
        PROFILES_PATH,
        Some(PROPS_IFACE),
        "Set",
        &(PROFILES_NAME, "ActiveProfile", Value::from(profile)),
    )
    .await
    .is_ok()
}

async fn read_on_battery(conn: &zbus::Connection) -> Option<bool> {
    let reply = conn
        .call_method(
            Some(UPOWER_NAME),
            UPOWER_PATH,
            Some(PROPS_IFACE),
            "Get",
            &(UPOWER_NAME, "OnBattery"),
        )
        .await
        .ok()?;
    let val = reply.body().deserialize::<OwnedValue>().ok()?;
    bool::try_from(&val).ok()
}

async fn extract_on_battery(conn: &zbus::Connection, msg: &zbus::Message) -> Option<bool> {
    let (_iface, changed, invalidated) = msg
        .body()
        .deserialize::<(String, HashMap<String, OwnedValue>, Vec<String>)>()
        .ok()?;
    if let Some(v) = changed.get("OnBattery") {
        return bool::try_from(v).ok();
    }
    if invalidated.iter().any(|k| k == "OnBattery") {
        return read_on_battery(conn).await;
    }
    None
}

static REMEMBERED: std::sync::OnceLock<tokio::sync::Mutex<Option<String>>> =
    std::sync::OnceLock::new();

fn remembered_slot() -> &'static tokio::sync::Mutex<Option<String>> {
    REMEMBERED.get_or_init(|| tokio::sync::Mutex::new(None))
}

async fn reconcile(conn: &zbus::Connection, state_dir: &Path, on_battery: bool, on_call: bool) {
    let mut remembered = remembered_slot().lock().await;
    let is_enabled = enabled();
    if !is_enabled && remembered.is_none() {
        return;
    }
    let Some(current) = read_active_profile(conn).await else {
        return;
    };
    let (bat, call) = if is_enabled {
        (on_battery, on_call)
    } else {
        (false, false)
    };
    match decide(bat, call, &current, remembered.as_deref()) {
        Action::Keep => {}
        Action::SetPowerSaver { remember } => {
            if set_active_profile(conn, POWER_SAVER).await {
                *remembered = Some(remember);
                record_ledger(state_dir, set_action_text(bat, call));
            }
        }
        Action::Restore(target) => {
            if set_active_profile(conn, &target).await {
                *remembered = None;
                record_ledger(state_dir, &format!("restored {target}"));
            }
        }
        Action::Forget => {
            *remembered = None;
        }
    }
}

async fn listen_once(state_dir: &Path) -> bool {
    let Ok(conn) = zbus::Connection::system().await else {
        tracing::info!("[power-profile] no system bus");
        return false;
    };
    let rule = match zbus::MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .sender(UPOWER_NAME)
        .and_then(|b| b.interface(PROPS_IFACE))
        .and_then(|b| b.member("PropertiesChanged"))
        .and_then(|b| b.path(UPOWER_PATH))
        .and_then(|b| b.add_arg(UPOWER_NAME))
    {
        Ok(b) => b.build(),
        Err(_) => return false,
    };
    let Ok(mut stream) = zbus::MessageStream::for_match_rule(rule, &conn, None).await else {
        return false;
    };
    let mut on_battery = read_on_battery(&conn).await.unwrap_or(false);
    reconcile(&conn, state_dir, on_battery, is_on_call(state_dir)).await;

    let mut tick = tokio::time::interval(Duration::from_secs(60));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    tick.tick().await;

    loop {
        tokio::select! {
            next = stream.next() => {
                match next {
                    Some(Ok(msg)) => {
                        if let Some(b) = extract_on_battery(&conn, &msg).await {
                            on_battery = b;
                        }
                        reconcile(&conn, state_dir, on_battery, is_on_call(state_dir)).await;
                    }
                    Some(Err(_)) | None => {
                        tracing::info!("[power-profile] system bus stream broke; starting again");
                        return true;
                    }
                }
            }
            _ = tick.tick() => {
                reconcile(&conn, state_dir, on_battery, is_on_call(state_dir)).await;
            }
        }
    }
}

async fn watch_loop(state_dir: PathBuf) {
    let mut wait = 5u64;
    let mut failed = 0u32;
    loop {
        if listen_once(&state_dir).await {
            wait = 5;
            failed = 0;
        } else {
            failed += 1;
            if failed >= 3 {
                tracing::info!(
                    "[power-profile] system bus unavailable; power profile watcher stopping"
                );
                return;
            }
            wait = (wait * 2).min(300);
        }
        tokio::time::sleep(Duration::from_secs(wait)).await;
    }
}

/// Starts watching UPower `OnBattery` and call presence.
pub fn start(state_dir: PathBuf) {
    tokio::spawn(watch_loop(state_dir));
}

/// Restores the remembered profile on daemon shutdown if FRIDAY set `power-saver`
/// and it is still `power-saver`. Best-effort and bounded to 2 seconds.
pub async fn restore_on_exit(state_dir: &Path) {
    let mut remembered = remembered_slot().lock().await;
    let Some(prev) = remembered.take() else {
        return;
    };
    let work = async {
        let Ok(conn) = zbus::Connection::system().await else {
            return;
        };
        let Some(current) = read_active_profile(&conn).await else {
            return;
        };
        if let Action::Restore(target) = decide(false, false, &current, Some(&prev)) {
            if set_active_profile(&conn, &target).await {
                record_ledger(state_dir, &format!("restored {target} (daemon stopping)"));
            }
        }
    };
    let _ = tokio::time::timeout(Duration::from_secs(2), work).await;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sets_power_saver_on_battery_or_call_and_remembers_once() {
        assert_eq!(
            decide(true, false, "balanced", None),
            Action::SetPowerSaver {
                remember: "balanced".into()
            }
        );
        assert_eq!(
            decide(false, true, "performance", None),
            Action::SetPowerSaver {
                remember: "performance".into()
            }
        );
        // Already remembered once: do not overwrite or re-set.
        assert_eq!(
            decide(true, true, "power-saver", Some("balanced")),
            Action::Keep
        );
        // Already power-saver before FRIDAY acted: nothing to remember or change.
        assert_eq!(decide(true, false, "power-saver", None), Action::Keep);
        // Person switched away from power-saver while still on battery: don't fight them.
        assert_eq!(
            decide(true, false, "performance", Some("balanced")),
            Action::Keep
        );
    }

    #[test]
    fn restores_when_situation_ends_unless_person_changed_it() {
        assert_eq!(
            decide(false, false, "power-saver", Some("balanced")),
            Action::Restore("balanced".into())
        );
        // Person changed it meanwhile: do nothing and forget.
        assert_eq!(
            decide(false, false, "performance", Some("balanced")),
            Action::Forget
        );
        assert_eq!(
            decide(false, false, "balanced", Some("performance")),
            Action::Forget
        );
    }

    #[test]
    fn never_changes_performance_while_plugged_in_and_not_on_call() {
        assert_eq!(decide(false, false, "performance", None), Action::Keep);
        assert_eq!(decide(false, false, "balanced", None), Action::Keep);
        assert_eq!(decide(false, false, "", None), Action::Keep);
    }

    #[test]
    fn flag_file_follows_xdg_config_home_or_home() {
        use std::ffi::OsStr;
        assert_eq!(
            flag_file_in(Some(OsStr::new("/tmp/cfg")), Some(OsStr::new("/home/u"))),
            PathBuf::from("/tmp/cfg/friday/power-profile")
        );
        assert_eq!(
            flag_file_in(None, Some(OsStr::new("/home/u"))),
            PathBuf::from("/home/u/.config/friday/power-profile")
        );
    }

    #[test]
    fn ledger_records_power_profile_changes() {
        let d = std::env::temp_dir().join(format!("power-profile-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        record_ledger(&d, set_action_text(true, false));
        record_ledger(&d, "restored balanced");
        let entries = crate::ledger::unasked(&d, 0);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].tool, "power-profile");
        assert_eq!(entries[0].action, "set power-saver (on battery)");
        assert_eq!(entries[1].action, "restored balanced");
        let report = crate::ledger::report(&entries, 1);
        assert!(report.contains("set power-saver (on battery)"));
        let _ = std::fs::remove_dir_all(&d);
    }
}
