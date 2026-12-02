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

#[cfg(unix)]
pub fn brief_line() -> Option<String> {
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
    line_for(blocks * frsize, avail * frsize)
}

#[cfg(not(unix))]
pub fn brief_line() -> Option<String> {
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
}
