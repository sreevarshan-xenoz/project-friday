//! A disk that is nearly full (`disk-full`): one line in the brief when the
//! home disk is 90% used or more. It reads one number from the file system
//! (nothing is scanned) and changes nothing: cleaning up is yours to start.

/// Percent used and the free space in whole gigabytes, from byte counts.
pub fn usage(total: u64, avail: u64) -> Option<(u64, u64)> {
    (total > 0).then(|| {
        (
            100 - (avail.min(total) * 100 / total),
            avail / 1_000_000_000,
        )
    })
}

/// The line, or None below 90%.
pub fn line_for(total: u64, avail: u64) -> Option<String> {
    let (used, free_gb) = usage(total, avail)?;
    (used >= 90).then(|| {
        let how = if used >= 97 { "almost full" } else { "getting full" };
        format!(
            "Your home disk is {how}: {used}% used, {free_gb} GB free. See what takes room: friday storage (FRIDAY's own) or ncdu in your home folder. I will not delete anything."
        )
    })
}

/// The brief's line for these numbers; when it speaks, the reflex bus hears
/// the same (a `system` `disk-low` event) at the same moment.
pub fn announce(state_dir: &std::path::Path, total: u64, avail: u64, now: i64) -> Option<String> {
    let line = line_for(total, avail);
    if line.is_some() {
        crate::reflex_run::publish(
            state_dir,
            crate::reflex_sources::disk_low_event(total, avail, now),
        );
    }
    line
}

#[cfg(unix)]
pub fn brief_line(state_dir: &std::path::Path) -> Option<String> {
    if !crate::features::on("disk-full") {
        return None;
    }
    let home = std::env::var_os("HOME")?;
    let path =
        std::ffi::CString::new(std::os::unix::ffi::OsStrExt::as_bytes(home.as_os_str())).ok()?;
    let mut st: libc::statvfs = unsafe { std::mem::zeroed() };
    // SAFETY: `path` is a valid C string and `st` a zeroed statvfs it fills.
    if unsafe { libc::statvfs(path.as_ptr(), &mut st) } != 0 {
        return None;
    }
    #[allow(clippy::unnecessary_cast)] // the field types differ by platform
    let frsize = st.f_frsize as u64;
    #[allow(clippy::unnecessary_cast)]
    let (blocks, avail) = (st.f_blocks as u64, st.f_bavail as u64);
    announce(
        state_dir,
        blocks * frsize,
        avail * frsize,
        chrono::Local::now().timestamp(),
    )
}

#[cfg(not(unix))]
pub fn brief_line(_state_dir: &std::path::Path) -> Option<String> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    const GB: u64 = 1_000_000_000;

    #[test]
    fn silent_below_ninety_and_plain_above() {
        assert!(line_for(500 * GB, 100 * GB).is_none());
        let l = line_for(500 * GB, 40 * GB).unwrap();
        assert!(
            l.contains("getting full") && l.contains("92% used") && l.contains("40 GB free"),
            "{l}"
        );
        assert!(line_for(500 * GB, 5 * GB).unwrap().contains("almost full"));
        assert!(line_for(0, 0).is_none());
    }

    #[test]
    fn the_reflex_bus_hears_of_a_full_disk_when_the_line_is_said() {
        let d = std::env::temp_dir().join(format!("friday-diskfull-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        assert!(announce(&d, 500 * GB, 100 * GB, 1_800_000_000).is_none());
        assert!(crate::reflex_run::drain_spool(&d).is_empty());
        let l = announce(&d, 500 * GB, 40 * GB, 1_800_000_000).unwrap();
        assert!(l.contains("40 GB free"));
        let heard = crate::reflex_run::drain_spool(&d);
        assert_eq!(heard.len(), 1);
        assert_eq!((heard[0].source(), heard[0].kind()), ("system", "disk-low"));
        let _ = std::fs::remove_dir_all(&d);
    }
}
