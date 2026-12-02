//! Background work waits while the computer is short of power (switch: `battery-aware`).
//!
//! On battery under 30%, with the low-power platform profile on, or when hot,
//! work FRIDAY started on its own (watched pages, recurring and event tasks)
//! is held until a later tick. What the person asked for, and alerts, never wait.

use std::path::Path;

/// Battery percent under which background work waits while unplugged.
pub const LOW_PERCENT: u8 = 30;
/// Thermal zone reading (millidegrees Celsius) counted as hot.
const HOT_MILLI: i64 = 85_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PowerState {
    /// Battery level, `None` when the machine has no battery.
    pub percent: Option<u8>,
    pub charging: bool,
    /// The low-power platform profile (battery saver) is on.
    pub saver: bool,
    pub hot: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkKind {
    /// Started by FRIDAY itself: page looks, recurring and event tasks.
    Background,
    /// Typed or said by the person.
    Asked,
    /// Alerts, reminders and confirmations.
    Alert,
}

/// Whether this work should wait for a later tick.
pub fn defer_background(state: PowerState, work: WorkKind) -> bool {
    if work != WorkKind::Background {
        return false;
    }
    let low = state
        .percent
        .is_some_and(|p| !state.charging && p < LOW_PERCENT);
    low || state.saver || state.hot
}

/// Reads the power state once. Windows and other systems count as plugged in.
pub fn read() -> PowerState {
    #[cfg(target_os = "linux")]
    {
        read_from(
            Path::new("/sys/class/power_supply"),
            Path::new("/sys/class/thermal"),
            Path::new("/sys/firmware/acpi/platform_profile"),
        )
    }
    #[cfg(not(target_os = "linux"))]
    {
        PowerState::default()
    }
}

/// The parser behind [`read`], with the sysfs folders passed in.
pub fn read_from(supplies: &Path, thermal: &Path, profile: &Path) -> PowerState {
    let mut s = PowerState::default();
    let text = |p: std::path::PathBuf| std::fs::read_to_string(p).unwrap_or_default();
    for e in std::fs::read_dir(supplies).into_iter().flatten().flatten() {
        let p = e.path();
        if text(p.join("type")).trim() != "Battery" {
            continue;
        }
        if let Ok(n) = text(p.join("capacity")).trim().parse::<u8>() {
            s.percent = Some(n);
            s.charging = matches!(
                text(p.join("status")).trim(),
                "Charging" | "Full" | "Not charging"
            );
            break;
        }
    }
    s.saver = text(profile.to_path_buf()).trim() == "low-power";
    for e in std::fs::read_dir(thermal).into_iter().flatten().flatten() {
        let p = e.path();
        let is_zone = e.file_name().to_string_lossy().starts_with("thermal_zone");
        if is_zone
            && text(p.join("temp"))
                .trim()
                .parse::<i64>()
                .is_ok_and(|t| t >= HOT_MILLI)
        {
            s.hot = true;
        }
    }
    s
}

/// The line shown in `friday self` while background work waits.
pub fn paused_line() -> Option<&'static str> {
    (crate::features::on("battery-aware") && defer_background(read(), WorkKind::Background))
        .then_some("Background work paused on battery.")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn st(percent: Option<u8>, charging: bool, saver: bool, hot: bool) -> PowerState {
        PowerState {
            percent,
            charging,
            saver,
            hot,
        }
    }

    #[test]
    fn low_battery_unplugged_defers_only_background_work() {
        let low = st(Some(20), false, false, false);
        assert!(defer_background(low, WorkKind::Background));
        assert!(!defer_background(low, WorkKind::Asked));
        assert!(!defer_background(low, WorkKind::Alert));
    }

    #[test]
    fn plugged_in_or_enough_charge_defers_nothing() {
        assert!(!defer_background(
            st(Some(10), true, false, false),
            WorkKind::Background
        ));
        assert!(!defer_background(
            st(Some(30), false, false, false),
            WorkKind::Background
        ));
        assert!(!defer_background(
            PowerState::default(),
            WorkKind::Background
        ));
    }

    #[test]
    fn saver_or_heat_defers_even_when_plugged_in() {
        assert!(defer_background(
            st(None, false, true, false),
            WorkKind::Background
        ));
        assert!(defer_background(
            st(Some(90), true, false, true),
            WorkKind::Background
        ));
        assert!(!defer_background(
            st(Some(90), true, true, true),
            WorkKind::Asked
        ));
    }

    #[test]
    fn reads_sysfs_from_folders() {
        let d = std::env::temp_dir().join(format!("friday-bsched-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let bat = d.join("ps/BAT0");
        let ac = d.join("ps/AC");
        let zone = d.join("th/thermal_zone0");
        for p in [&bat, &ac, &zone] {
            std::fs::create_dir_all(p).unwrap();
        }
        std::fs::write(ac.join("type"), "Mains\n").unwrap();
        std::fs::write(bat.join("type"), "Battery\n").unwrap();
        std::fs::write(bat.join("capacity"), "18\n").unwrap();
        std::fs::write(bat.join("status"), "Discharging\n").unwrap();
        std::fs::write(zone.join("temp"), "91000\n").unwrap();
        std::fs::write(d.join("profile"), "low-power\n").unwrap();
        let s = read_from(&d.join("ps"), &d.join("th"), &d.join("profile"));
        assert_eq!(s, st(Some(18), false, true, true));
        let none = read_from(&d.join("x"), &d.join("y"), &d.join("z"));
        assert_eq!(none, PowerState::default());
        let _ = std::fs::remove_dir_all(&d);
    }
}
