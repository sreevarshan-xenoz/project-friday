//! "Go back after a bad update" (`friday downgrade <pkg>`, switch:
//! `downgrade-help`): the exact steps to put the previous cached version of
//! a package back, as text. Arch (pacman) only. It runs nothing that changes
//! the system: the steps need root, so the person runs them.

use std::cmp::Ordering;
use std::path::{Path, PathBuf};

pub const CACHE_DIR: &str = "/var/cache/pacman/pkg";

/// Plain package names only (they end up in text the person will paste).
pub fn valid_name(pkg: &str) -> bool {
    !pkg.is_empty()
        && !pkg.starts_with('-')
        && pkg
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"@._+-".contains(&b))
}

/// Splits `<pkg>-<ver>-<rel>-<arch>.pkg.tar.<ext>` into (name, "ver-rel").
/// The name may contain dashes, so the last three fields are taken from the end.
fn parse_file(file: &str) -> Option<(String, String)> {
    let stem = file.split(".pkg.tar").next()?;
    let parts: Vec<&str> = stem.rsplitn(4, '-').collect();
    if parts.len() < 4 {
        return None;
    }
    // rsplitn gives [arch, rel, ver, name].
    Some((parts[3].to_string(), format!("{}-{}", parts[2], parts[1])))
}

/// Compares two version strings the way pacman does, close enough: epoch
/// first, then runs of digits (as numbers) against runs of letters.
fn vercmp(a: &str, b: &str) -> Ordering {
    fn split_epoch(v: &str) -> (u64, &str) {
        match v.split_once(':') {
            Some((e, rest)) if e.bytes().all(|c| c.is_ascii_digit()) && !e.is_empty() => {
                (e.parse().unwrap_or(0), rest)
            }
            _ => (0, v),
        }
    }
    fn segs(v: &str) -> Vec<&str> {
        v.split(|c: char| !c.is_ascii_alphanumeric())
            .filter(|s| !s.is_empty())
            .flat_map(|s| {
                let mut out = Vec::new();
                let mut start = 0;
                let b = s.as_bytes();
                for i in 1..=b.len() {
                    if i == b.len() || b[i].is_ascii_digit() != b[start].is_ascii_digit() {
                        out.push(&s[start..i]);
                        start = i;
                    }
                }
                out
            })
            .collect()
    }
    let (ea, ra) = split_epoch(a);
    let (eb, rb) = split_epoch(b);
    if ea != eb {
        return ea.cmp(&eb);
    }
    let (sa, sb) = (segs(ra), segs(rb));
    for (x, y) in sa.iter().zip(sb.iter()) {
        let xd = x.as_bytes()[0].is_ascii_digit();
        let yd = y.as_bytes()[0].is_ascii_digit();
        let o = match (xd, yd) {
            (true, true) => {
                let (x, y) = (x.trim_start_matches('0'), y.trim_start_matches('0'));
                x.len().cmp(&y.len()).then_with(|| x.cmp(y))
            }
            (true, false) => Ordering::Greater,
            (false, true) => Ordering::Less,
            (false, false) => x.cmp(y),
        };
        if o != Ordering::Equal {
            return o;
        }
    }
    sa.len().cmp(&sb.len())
}

/// Cached package files for `pkg` as (version-release, full path), newest first.
pub fn cached_versions(pkg: &str, cache_dir: &Path) -> Vec<(String, PathBuf)> {
    if !valid_name(pkg) {
        return Vec::new();
    }
    let mut out: Vec<(String, PathBuf)> = std::fs::read_dir(cache_dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let file = e.file_name().into_string().ok()?;
            if file.ends_with(".sig") {
                return None;
            }
            let (name, ver) = parse_file(&file)?;
            (name == pkg).then(|| (ver, e.path()))
        })
        .collect();
    out.sort_by(|a, b| vercmp(&b.0, &a.0));
    out
}

/// The installed "version-release" from `pacman -Q` (read only, 3 seconds).
pub fn installed_version(pkg: &str) -> Option<String> {
    if !valid_name(pkg) {
        return None;
    }
    let out = std::process::Command::new("timeout")
        .args(["-k", "1", "3", "pacman", "-Q", "--", pkg])
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    parse_q(&String::from_utf8_lossy(&out.stdout))
}

fn parse_q(text: &str) -> Option<String> {
    text.split_whitespace().nth(1).map(str::to_string)
}

fn have_snapper() -> bool {
    std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).any(|d| d.join("snapper").is_file()))
        .unwrap_or(false)
}

/// The steps as plain text. Nothing here is run.
pub fn steps_for(
    pkg: &str,
    installed: Option<&str>,
    cached: &[(String, PathBuf)],
    snapper: bool,
) -> String {
    if !valid_name(pkg) {
        return format!(
            "\"{pkg}\" is not a plain package name (letters, digits and @ . _ + - only)."
        );
    }
    let Some(installed) = installed else {
        return format!("{pkg} is not installed (or this is not an Arch system), so there is nothing to go back to.");
    };
    let mut out = format!("Going back to the previous {pkg} (installed now: {installed}).\nFRIDAY runs none of this: it needs root, so you run it.\n\n");
    let Some((ver, path)) = cached
        .iter()
        .find(|(v, _)| vercmp(v, installed) == Ordering::Less)
    else {
        out.push_str(&format!(
            "No older {pkg} is in the package cache ({CACHE_DIR}).\nOlder builds are kept in the Arch Linux Archive: download the older package file from there, then run: sudo pacman -U <that file>\nThen hold it: add IgnorePkg = {pkg} to /etc/pacman.conf until the fix is out (remove it later)."
        ));
        return out;
    };
    let mut n = 1;
    if snapper {
        out.push_str(&format!(
            "{n}. Snapshot first: sudo snapper create -d before-downgrade-{pkg}\n"
        ));
        n += 1;
    }
    out.push_str(&format!(
        "{n}. Go back to {ver}: sudo pacman -U {}\n",
        path.display()
    ));
    out.push_str(&format!(
        "{}. And hold it: add IgnorePkg = {pkg} to /etc/pacman.conf until the fix is out (remove it later).",
        n + 1
    ));
    out
}

/// What `friday downgrade <pkg>` prints.
pub fn steps(pkg: &str) -> String {
    if !valid_name(pkg) {
        return steps_for(pkg, None, &[], false);
    }
    let cached = cached_versions(pkg, Path::new(CACHE_DIR));
    steps_for(
        pkg,
        installed_version(pkg).as_deref(),
        &cached,
        have_snapper(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    // Package file names hold a ':' (the epoch), which Windows can't create.
    #[cfg(unix)]
    struct Dir(PathBuf);
    #[cfg(unix)]
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[cfg(unix)]
    fn cache(files: &[&str]) -> (Dir, Vec<(String, PathBuf)>, String) {
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let p = std::env::temp_dir().join(format!(
            "friday-downgrade-{}-{}",
            std::process::id(),
            N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&p).unwrap();
        let d = Dir(p);
        for f in files {
            std::fs::write(d.0.join(f), "").unwrap();
        }
        let dir = d.0.display().to_string();
        let v = cached_versions("lib-foo-bar", &d.0);
        (d, v, dir)
    }

    #[test]
    #[cfg(unix)]
    fn names_with_dashes_and_epochs_parse_and_sort_newest_first() {
        let (_d, v, _) = cache(&[
            "lib-foo-bar-1:2.3-1-x86_64.pkg.tar.zst",
            "lib-foo-bar-1:2.3-1-x86_64.pkg.tar.zst.sig",
            "lib-foo-bar-2.10-1-x86_64.pkg.tar.zst",
            "lib-foo-bar-1:2.9-2-x86_64.pkg.tar.zst",
            "lib-foo-1.0-1-x86_64.pkg.tar.zst",
            "lib-foo-bar-extra-9.0-1-any.pkg.tar.xz",
            "notes.txt",
        ]);
        let vers: Vec<&str> = v.iter().map(|(v, _)| v.as_str()).collect();
        assert_eq!(vers, ["1:2.9-2", "1:2.3-1", "2.10-1"].map(String::from));
    }

    #[test]
    #[cfg(unix)]
    fn steps_pick_the_file_just_before_the_installed_version() {
        let (_d, v, dir) = cache(&[
            "lib-foo-bar-1:2.3-1-x86_64.pkg.tar.zst",
            "lib-foo-bar-1:2.9-2-x86_64.pkg.tar.zst",
            "lib-foo-bar-1:3.0-1-x86_64.pkg.tar.zst",
        ]);
        let s = steps_for("lib-foo-bar", Some("1:3.0-1"), &v, true);
        let snap = s
            .find("snapper create -d before-downgrade-lib-foo-bar")
            .unwrap();
        let pacman = s
            .find(&format!(
                "sudo pacman -U {dir}/lib-foo-bar-1:2.9-2-x86_64.pkg.tar.zst"
            ))
            .unwrap();
        assert!(snap < pacman);
        assert!(s.contains("IgnorePkg = lib-foo-bar"));
        assert!(s.contains("runs none of this"));
        assert!(!steps_for("lib-foo-bar", Some("1:3.0-1"), &v, false).contains("snapper"));
    }

    #[test]
    #[cfg(unix)]
    fn no_older_file_points_at_the_archive_by_name() {
        let (_d, v, _) = cache(&["lib-foo-bar-1:3.0-1-x86_64.pkg.tar.zst"]);
        let s = steps_for("lib-foo-bar", Some("1:3.0-1"), &v, false);
        assert!(s.contains("No older lib-foo-bar") && s.contains("Arch Linux Archive"));
        assert!(!s.contains("http"));
    }

    #[test]
    fn bad_names_and_missing_packages_are_refused() {
        for bad in ["", "-U", "a b", "x;rm", "Foo", "a/b", "$(id)"] {
            assert!(!valid_name(bad), "{bad}");
            assert!(steps_for(bad, Some("1-1"), &[], false).contains("not a plain package name"));
        }
        assert!(valid_name("gtk+3") && valid_name("python-a.b_c@x"));
        assert!(steps_for("mesa", None, &[], false).contains("not installed"));
        assert_eq!(parse_q("mesa 1:25.0-2\n").as_deref(), Some("1:25.0-2"));
    }

    #[test]
    fn versions_compare_like_pacman() {
        assert_eq!(vercmp("2.10-1", "2.9-1"), Ordering::Greater);
        assert_eq!(vercmp("1:1.0-1", "9.0-1"), Ordering::Greater);
        assert_eq!(vercmp("1.0-1", "1.0-2"), Ordering::Less);
        assert_eq!(vercmp("1.0-1", "1.0-1"), Ordering::Equal);
    }
}
