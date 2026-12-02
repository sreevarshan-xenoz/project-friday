//! A computer that has started booting slower (`boot-regression`): each boot's
//! time (the kernel and user space parts of `systemd-analyze time`; the
//! firmware and boot loader vary on their own) is kept once, and when the
//! newest boot took 30% and at least 10 seconds longer than the usual of the
//! last few, the brief says so in one line and points at `systemd-analyze
//! blame`. It reads one command and changes nothing.

use std::path::{Path, PathBuf};

const KEEP: usize = 30;
/// Boots needed before there is a "usual".
const NEED: usize = 4;

/// Seconds in a systemd duration word: "6.456s", "1min", "812ms".
fn secs(word: &str) -> Option<f64> {
    if let Some(v) = word.strip_suffix("min") {
        return v.parse::<f64>().ok().map(|m| m * 60.0);
    }
    if let Some(v) = word.strip_suffix("ms") {
        return v.parse::<f64>().ok().map(|m| m / 1000.0);
    }
    word.strip_suffix('s')?.parse().ok()
}

/// Kernel plus user space seconds from `systemd-analyze time`'s first line,
/// e.g. `Startup finished in 5s (firmware) + 6s (loader) + 3.8s (kernel) + 1min 4s (userspace) = 1min 19s`.
pub fn boot_seconds(text: &str) -> Option<f64> {
    let line = text.lines().find(|l| l.contains("Startup finished in"))?;
    let body = line
        .split("Startup finished in")
        .nth(1)?
        .split('=')
        .next()?;
    let mut total = 0.0;
    let mut found = false;
    for part in body.split('+') {
        let (nums, label) = part.rsplit_once('(')?;
        let label = label.trim().trim_end_matches(')');
        if label != "kernel" && label != "userspace" {
            continue;
        }
        // "1min 4.1s" is two words.
        let sum: Option<f64> = nums.split_whitespace().map(secs).sum();
        total += sum?;
        found = true;
    }
    found.then_some(total)
}

/// The sentence for a newest boot against the earlier ones, or None.
pub fn verdict(earlier: &[f64], newest: f64) -> Option<String> {
    if earlier.len() < NEED {
        return None;
    }
    let mut sorted = earlier.to_vec();
    sorted.sort_by(f64::total_cmp);
    let usual = sorted[sorted.len() / 2];
    (newest >= usual * 1.3 && newest - usual >= 10.0).then(|| {
        format!(
            "The last start took {newest:.0} s; the usual is about {usual:.0} s. See what is slow: systemd-analyze blame. It may be a recent update (friday why)."
        )
    })
}

fn file(dir: &Path) -> PathBuf {
    dir.join("boots.jsonl")
}

/// (boot id, seconds) lines kept so far.
fn load(dir: &Path) -> Vec<(String, f64)> {
    std::fs::read_to_string(file(dir))
        .unwrap_or_default()
        .lines()
        .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
        .filter_map(|v| Some((v["boot"].as_str()?.to_string(), v["secs"].as_f64()?)))
        .collect()
}

/// Keeps this boot's time once and returns the brief's line, if any.
pub fn brief_line(dir: &Path) -> Option<String> {
    if !crate::features::on("boot-regression") {
        return None;
    }
    let boot = std::fs::read_to_string("/proc/sys/kernel/random/boot_id")
        .ok()?
        .trim()
        .to_string();
    let mut all = load(dir);
    let mut newly = false;
    if !all.iter().any(|(b, _)| *b == boot) {
        let out = std::process::Command::new("systemd-analyze")
            .arg("time")
            .output()
            .ok()?;
        // Still starting up: no number yet, try at the next brief.
        let secs = boot_seconds(&String::from_utf8_lossy(&out.stdout))?;
        all.push((boot.clone(), secs));
        newly = true;
    }
    if newly {
        let skip = all.len().saturating_sub(KEEP);
        let text: String = all[skip..]
            .iter()
            .map(|(b, s)| format!("{}\n", serde_json::json!({"boot": b, "secs": s})))
            .collect();
        let tmp = file(dir).with_extension("tmp");
        if std::fs::write(&tmp, text).is_ok() {
            let _ = std::fs::rename(&tmp, file(dir));
        }
    }
    // Said only for the boot just recorded, not again at every brief.
    if !newly {
        return None;
    }
    let (_, newest) = all.last()?.clone();
    let earlier: Vec<f64> = all[..all.len() - 1].iter().map(|(_, s)| *s).collect();
    verdict(&earlier, newest)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_kernel_and_user_space_parts_only() {
        let t = "Startup finished in 4.993s (firmware) + 6.456s (loader) + 3.848s (kernel) + 44.182s (userspace) = 59.481s \ngraphical.target reached after 3.011s in userspace.";
        assert!((boot_seconds(t).unwrap() - 48.03).abs() < 0.01);
        let m = "Startup finished in 1.2s (kernel) + 1min 4.5s (userspace) = 1min 5.7s";
        assert!((boot_seconds(m).unwrap() - 65.7).abs() < 0.01);
        assert!(boot_seconds(
            "Bootup is not yet finished (org.freedesktop.systemd1.Manager.FinishTimestamp=n/a)."
        )
        .is_none());
    }

    #[test]
    fn only_a_clearly_slower_start_is_said_and_only_with_history() {
        let usual = [20.0, 22.0, 21.0, 19.0, 20.5];
        assert!(verdict(&usual, 24.0).is_none(), "a little slower is normal");
        assert!(
            verdict(&usual, 28.0).is_none(),
            "30% but under 10 s more is noise"
        );
        let v = verdict(&usual, 35.0).unwrap();
        assert!(
            v.contains("35 s") && v.contains("about 20 s") && v.contains("systemd-analyze blame"),
            "{v}"
        );
        assert!(verdict(&[20.0, 21.0], 90.0).is_none(), "too few boots");
    }
}
