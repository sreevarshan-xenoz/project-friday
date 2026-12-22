//! The Start menu's programs, read the way the Windows host's `findapp` and `open` read
//! them (the `.lnk` shortcuts under the all-users and the per-user `Programs` folders), for
//! the exact open (I2 in `docs/roadmap/friday-live.md`): "open Notepad" with exactly ONE
//! installed app called Notepad needs no model.
//!
//! Built on every platform so it is tested on Linux, used on Windows. This file only
//! reads: it never starts anything. A shortcut is a row only when it is a plain program:
//! its target is an existing `.exe`, with no arguments, not run as administrator, and
//! neither its name nor its program is on the never-a-row lists (uninstallers, help and
//! website shortcuts, shells and script hosts). A shortcut to a document or a script, a
//! packaged (Store) app without a plain program path, a name in another script, or one
//! this file cannot read is simply not a row: the model decides, as before.
//!
//! The list is kept between asks ([`cached`]: no process, no timer): one `stat`-free walk
//! (the directory entries already carry each file's time and size on Windows) tells whether
//! a shortcut was added, removed or changed, and only then are the files read again. The
//! host reads the Start menu again right before it starts the shortcut, so a shortcut that
//! changed after this list was read never starts by mistake.

use std::collections::HashMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

/// One program the Start menu shows: its name as the menu shows it (the shortcut's file name,
/// the same on every display language) and the program it starts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartApp {
    pub name: String,
    pub target: String,
}

/// What a shortcut file says (the parts the exact open needs).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lnk {
    pub target: String,
    pub args: String,
    pub run_as_admin: bool,
}

fn le32(b: &[u8], o: usize) -> Option<u32> {
    Some(u32::from_le_bytes(
        b.get(o..o.checked_add(4)?)?.try_into().ok()?,
    ))
}

fn le16(b: &[u8], o: usize) -> Option<u16> {
    Some(u16::from_le_bytes(
        b.get(o..o.checked_add(2)?)?.try_into().ok()?,
    ))
}

/// A NUL-ended string at `o`: UTF-16 or one byte per character.
fn text_at(b: &[u8], o: usize, wide: bool) -> Option<String> {
    let rest = b.get(o..)?;
    if wide {
        let units: Vec<u16> = rest
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .take_while(|u| *u != 0)
            .collect();
        Some(String::from_utf16_lossy(&units))
    } else {
        let end = rest.iter().position(|c| *c == 0).unwrap_or(rest.len());
        Some(rest[..end].iter().map(|c| *c as char).collect())
    }
}

/// The target program, the arguments and the run-as-administrator flag of a Shell Link
/// file ([MS-SHLLINK]): the local base path in its LinkInfo block, and the arguments in its
/// string data. A shortcut with no plain path (one that only names a shell item, as a
/// packaged app's does) has no target: `None`.
pub fn parse_lnk(b: &[u8]) -> Option<Lnk> {
    const CLSID: [u8; 16] = [
        0x01, 0x14, 0x02, 0x00, 0, 0, 0, 0, 0xC0, 0, 0, 0, 0, 0, 0, 0x46,
    ];
    if le32(b, 0)? != 0x4C || b.get(4..20)? != CLSID {
        return None;
    }
    let flags = le32(b, 20)?;
    let mut pos = 76usize;
    if flags & 0x1 != 0 {
        pos = pos.checked_add(2 + usize::from(le16(b, pos)?))?;
    }
    if flags & 0x2 == 0 {
        return None;
    }
    let info = pos;
    let size = le32(b, info)? as usize;
    let header = le32(b, info + 4)? as usize;
    if le32(b, info + 8)? & 0x1 == 0 {
        return None;
    }
    let (base, suffix) = if header >= 0x24 && le32(b, info + 28)? != 0 {
        (
            text_at(b, info + le32(b, info + 28)? as usize, true)?,
            text_at(b, info + le32(b, info + 32)? as usize, true)?,
        )
    } else {
        (
            text_at(b, info + le32(b, info + 16)? as usize, false)?,
            text_at(b, info + le32(b, info + 24)? as usize, false)?,
        )
    };
    let target = format!("{base}{suffix}");
    pos = info.checked_add(size)?;
    // String data: name, relative path, working directory, arguments, icon (each only when
    // its flag is set), a 16-bit count then that many characters.
    let wide = flags & 0x80 != 0;
    let mut args = String::new();
    for bit in [0x4u32, 0x8, 0x10, 0x20, 0x40] {
        if flags & bit == 0 {
            continue;
        }
        let n = usize::from(le16(b, pos)?);
        pos += 2;
        let len = if wide { n * 2 } else { n };
        let raw = b.get(pos..pos.checked_add(len)?)?;
        if bit == 0x20 {
            args = if wide {
                String::from_utf16_lossy(
                    &raw.chunks_exact(2)
                        .map(|c| u16::from_le_bytes([c[0], c[1]]))
                        .collect::<Vec<_>>(),
                )
            } else {
                raw.iter().map(|c| *c as char).collect()
            };
        }
        pos += len;
    }
    if target.trim().is_empty() {
        return None;
    }
    Some(Lnk {
        target,
        args,
        run_as_admin: flags & 0x2000 != 0,
    })
}

/// Words in a shortcut's name that make it no program to open: the Start menu's own
/// uninstallers, help, website and document shortcuts (the host's search skips these too).
const NOISE: [&str; 14] = [
    "uninstall",
    "readme",
    "help",
    "documentation",
    "release notes",
    "license",
    "website",
    "web site",
    "manual",
    "online",
    "support",
    "changelog",
    "what's new",
    "whats new",
];

/// Programs a shortcut may not start here, whatever it is called: command interpreters,
/// script hosts, installers, system-changing tools.
const TARGET_BLOCKED: [&str; 28] = [
    "cmd",
    "powershell",
    "pwsh",
    "wscript",
    "cscript",
    "mshta",
    "rundll32",
    "regsvr32",
    "msiexec",
    "reg",
    "regedit",
    "schtasks",
    "sc",
    "net",
    "net1",
    "wmic",
    "bcdedit",
    "diskpart",
    "format",
    "cipher",
    "takeown",
    "icacls",
    "runas",
    "wsl",
    "bash",
    "certutil",
    "bitsadmin",
    "taskkill",
];

/// The row for one shortcut file's text, or `None` when it is not a plain program (see the
/// module's words).
fn app_of(name: &str, lnk: &Lnk) -> Option<StartApp> {
    let lower = name.to_lowercase();
    if name.trim().is_empty()
        || NOISE.iter().any(|n| lower.contains(n))
        || !lnk.args.trim().is_empty()
        || lnk.run_as_admin
        || !crate::find_launch::is_safe(name)
    {
        return None;
    }
    let target = Path::new(&lnk.target);
    // Both separators, whatever the platform this runs on (a Windows path in a test too).
    let file = lnk.target.rsplit(['\\', '/']).next().unwrap_or("");
    let stem = file
        .strip_suffix(".exe")
        .or_else(|| file.strip_suffix(".EXE"));
    let stem = match stem {
        Some(s) if file.len() > 4 => s,
        _ => file
            .rsplit_once('.')
            .filter(|(_, ext)| ext.eq_ignore_ascii_case("exe"))
            .map(|(s, _)| s)?,
    };
    if TARGET_BLOCKED.contains(&stem.to_lowercase().as_str())
        || !crate::find_launch::bare_name_is_safe(stem)
        || !target.is_file()
    {
        return None;
    }
    // The key a row is launched by: plain characters only.
    crate::find_launch::parse_key(&format!("app:{name}"))?;
    Some(StartApp {
        name: name.to_string(),
        target: lnk.target.clone(),
    })
}

/// Most files read from one menu: a Start menu has a few hundred shortcuts, so this only
/// stops a runaway folder.
const MAX_FILES: usize = 5000;
/// Deepest folder read.
const MAX_DEPTH: usize = 6;

type FileStamp = (PathBuf, Option<SystemTime>, u64);

/// Every `.lnk` file under `dirs`: path, modification time and size (a directory entry
/// already holds both on Windows, so this is a listing, not a `stat` each).
fn lnk_files(dirs: &[PathBuf]) -> (Vec<FileStamp>, Option<SystemTime>) {
    let mut out: Vec<FileStamp> = Vec::new();
    let mut newest: Option<SystemTime> = None;
    let mut stack: Vec<(PathBuf, usize)> = dirs.iter().rev().map(|d| (d.clone(), 0)).collect();
    while let Some((dir, depth)) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        for e in rd.flatten() {
            let Ok(meta) = e.metadata() else { continue };
            let path = e.path();
            if meta.is_dir() {
                if depth < MAX_DEPTH {
                    stack.push((path, depth + 1));
                }
            } else if path
                .extension()
                .is_some_and(|x| x.eq_ignore_ascii_case("lnk"))
                && out.len() < MAX_FILES
            {
                let mtime = meta.modified().ok();
                newest = newest.max(mtime);
                out.push((path, mtime, meta.len()));
            }
        }
    }
    out.sort();
    (out, newest)
}

/// The programs under `dirs`, read now. The same name for the same program twice (a
/// per-user and an all-users shortcut) is one row; the same name for two different
/// programs is two (so a name that means two is never "exactly one").
pub fn read(dirs: &[PathBuf]) -> Vec<StartApp> {
    from_files(&lnk_files(dirs).0)
}

fn from_files(files: &[FileStamp]) -> Vec<StartApp> {
    let mut apps: Vec<StartApp> = Vec::new();
    for (path, _, _) in files {
        let Some(name) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        let Ok(bytes) = std::fs::read(path) else {
            continue;
        };
        let Some(app) = parse_lnk(&bytes).and_then(|l| app_of(name, &l)) else {
            continue;
        };
        let same = |a: &StartApp| {
            a.name.eq_ignore_ascii_case(&app.name) && a.target.eq_ignore_ascii_case(&app.target)
        };
        if !apps.iter().any(same) {
            apps.push(app);
        }
    }
    apps
}

/// How long after its newest change the menu is still read again on every call (two changes
/// inside one timestamp tick cannot then be missed).
const SETTLE: Duration = Duration::from_secs(2);

/// How many times each list of folders was read (by its first folder), for the tests.
#[cfg(test)]
pub(crate) static READS: Mutex<Vec<(PathBuf, usize)>> = Mutex::new(Vec::new());

/// The programs under `dirs`, read once and kept until a shortcut is added, removed or
/// changed (its name, time or size), and never while the newest change is under [`SETTLE`]
/// old. One listing per call; the files are read only when it differs from the last one.
pub fn cached(dirs: &[PathBuf]) -> Arc<Vec<StartApp>> {
    type Index = HashMap<Vec<PathBuf>, (Vec<FileStamp>, Arc<Vec<StartApp>>)>;
    static INDEX: Mutex<Option<Index>> = Mutex::new(None);
    let (files, newest) = lnk_files(dirs);
    let settled = newest.is_none_or(|t| t.elapsed().is_ok_and(|age| age >= SETTLE));
    if settled {
        let slot = INDEX.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((seen, apps)) = slot.as_ref().and_then(|m| m.get(dirs)) {
            if *seen == files {
                return apps.clone();
            }
        }
    }
    #[cfg(test)]
    if let Some(first) = dirs.first() {
        let mut reads = READS.lock().unwrap();
        match reads.iter_mut().find(|(d, _)| d == first) {
            Some((_, n)) => *n += 1,
            None => reads.push((first.clone(), 1)),
        }
    }
    let apps = Arc::new(from_files(&files));
    if settled {
        let mut slot = INDEX.lock().unwrap_or_else(|e| e.into_inner());
        slot.get_or_insert_with(HashMap::new)
            .insert(dirs.to_vec(), (files, apps.clone()));
    }
    apps
}

/// The programs named `name` as they are NOW (not from the kept list), read right before a
/// launch.
pub fn fresh(dirs: &[PathBuf], name: &str) -> Vec<StartApp> {
    read(dirs)
        .into_iter()
        .filter(|a| a.name.eq_ignore_ascii_case(name))
        .collect()
}

/// This machine's Start menu folders: all users, then this user. `FRIDAY_TEST_APP_DIRS` (a
/// list of folders, `;` on Windows) replaces them for TESTS only, like the Linux menu's
/// (`friday_actions::adapters::apps::app_dirs`): it is set by `tests/e2e/open.ps1` and the
/// scripts that send "open X" asks, so none of them reads the machine's own menu.
pub fn dirs() -> Vec<PathBuf> {
    dirs_from(
        std::env::var_os("FRIDAY_TEST_APP_DIRS"),
        std::env::var_os("ProgramData"),
        std::env::var_os("APPDATA"),
    )
}

fn dirs_from(
    test: Option<OsString>,
    program_data: Option<OsString>,
    app_data: Option<OsString>,
) -> Vec<PathBuf> {
    if let Some(list) = test {
        return std::env::split_paths(&list)
            .filter(|d| !d.as_os_str().is_empty())
            .collect();
    }
    let tail = Path::new("Microsoft")
        .join("Windows")
        .join("Start Menu")
        .join("Programs");
    [program_data, app_data]
        .into_iter()
        .flatten()
        .filter(|d| !d.is_empty())
        .map(|d| Path::new(&d).join(&tail))
        .collect()
}

/// A shortcut file's bytes, for tests: a Shell Link with a local base path (and, when asked,
/// arguments and the run-as-administrator flag), the layout Windows writes.
#[cfg(test)]
pub(crate) fn lnk_bytes(target: &str, args: &str, admin: bool) -> Vec<u8> {
    let mut flags = 0x2u32 | 0x80; // LinkInfo, Unicode
    if !args.is_empty() {
        flags |= 0x20;
    }
    if admin {
        flags |= 0x2000;
    }
    let mut b = vec![0u8; 76];
    b[0] = 0x4C;
    b[4..20].copy_from_slice(&[
        0x01, 0x14, 0x02, 0x00, 0, 0, 0, 0, 0xC0, 0, 0, 0, 0, 0, 0, 0x46,
    ]);
    b[20..24].copy_from_slice(&flags.to_le_bytes());
    // LinkInfo: header 0x24, flags 1, offsets, then the ANSI and the wide paths.
    let ansi: Vec<u8> = target.bytes().chain([0]).collect();
    let wide: Vec<u8> = target
        .encode_utf16()
        .chain([0])
        .flat_map(u16::to_le_bytes)
        .collect();
    let volume = [0u8; 16];
    let base = 0x24 + volume.len();
    let suffix_a = base + ansi.len();
    let base_w = suffix_a + 1;
    let suffix_w = base_w + wide.len();
    let size = suffix_w + 2;
    let mut info = Vec::new();
    for v in [size, 0x24, 1, 0x24, base, 0, suffix_a, base_w, suffix_w] {
        info.extend((v as u32).to_le_bytes());
    }
    info.extend(volume);
    info.extend(&ansi);
    info.push(0);
    info.extend(&wide);
    info.extend([0, 0]);
    b.extend(info);
    if !args.is_empty() {
        let units: Vec<u16> = args.encode_utf16().collect();
        b.extend((units.len() as u16).to_le_bytes());
        b.extend(units.iter().flat_map(|u| u.to_le_bytes()));
    }
    b
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder removed when the test ends.
    struct Temp(PathBuf);
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn menu() -> (Temp, PathBuf) {
        let t = std::env::temp_dir().join(format!("friday-startmenu-{}", uuid::Uuid::new_v4()));
        let d = t.join("Programs");
        std::fs::create_dir_all(&d).unwrap();
        (Temp(t), d)
    }

    /// A shortcut called `name` in `dir` (a subfolder is made) to a real file `prog`.
    fn put(dir: &Path, sub: &str, name: &str, prog: &str, args: &str, admin: bool) {
        let exe = dir.join("bin").join(prog);
        std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
        std::fs::write(&exe, b"").unwrap();
        let folder = dir.join(sub);
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(
            folder.join(format!("{name}.lnk")),
            lnk_bytes(exe.to_str().unwrap(), args, admin),
        )
        .unwrap();
    }

    #[test]
    fn a_shortcut_file_gives_its_program_arguments_and_admin_flag() {
        let l = parse_lnk(&lnk_bytes("C:\\Windows\\notepad.exe", "", false)).unwrap();
        assert_eq!(l.target, "C:\\Windows\\notepad.exe");
        assert_eq!((l.args.as_str(), l.run_as_admin), ("", false));
        let l = parse_lnk(&lnk_bytes("C:\\a b\\x.exe", "--flag \"q\"", true)).unwrap();
        assert_eq!(l.args, "--flag \"q\"");
        assert!(l.run_as_admin);
    }

    #[test]
    fn bytes_that_are_not_a_shortcut_are_none_and_never_panic() {
        let good = lnk_bytes("C:\\x.exe", "", false);
        assert!(parse_lnk(b"").is_none());
        assert!(parse_lnk(b"MZ not a shortcut at all, but longer than the header ....").is_none());
        // Every cut of a real file is read as None or a whole answer, never a panic.
        for n in 0..good.len() {
            let _ = parse_lnk(&good[..n]);
        }
        // A LinkInfo that points outside the file.
        let mut bad = good.clone();
        bad[76 + 16..76 + 20].copy_from_slice(&u32::MAX.to_le_bytes());
        bad[76 + 28..76 + 32].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(parse_lnk(&bad).is_none());
        // No LinkInfo (a shell item only, as a packaged app's shortcut): no target.
        let mut shell_only = good;
        shell_only[20..24].copy_from_slice(&0x80u32.to_le_bytes());
        assert!(parse_lnk(&shell_only).is_none());
    }

    #[test]
    fn only_plain_programs_are_rows() {
        let (_t, d) = menu();
        put(&d, "", "Notepad", "notepad.exe", "", false);
        put(&d, "Tools", "Calculator", "calc.EXE", "", false);
        // Not rows: an uninstaller, help, a website, a document, a script, an interpreter,
        // arguments, administrator rights, an unsafe name, a missing program.
        put(&d, "Acme", "Uninstall Acme", "unins.exe", "", false);
        put(&d, "Acme", "Acme Help", "help.exe", "", false);
        put(&d, "Acme", "Acme Website", "web.exe", "", false);
        put(&d, "", "Manual", "man.exe", "", false);
        put(&d, "", "Terminal", "cmd.exe", "", false);
        put(&d, "", "Shell", "PowerShell.exe", "", false);
        put(&d, "", "Editor Safe Mode", "edit.exe", "-safe", false);
        put(&d, "", "Registry Thing", "regedit.exe", "", false);
        put(&d, "", "Disk Tool", "tool.exe", "", true);
        put(&d, "", "Restart Now", "x.exe", "", false);
        put(&d, "", "Readme", "doc.txt", "", false);
        put(&d, "", "Script", "run.bat", "", false);
        let ghost = d.join("Ghost.lnk");
        std::fs::write(&ghost, lnk_bytes("/nowhere/ghost.exe", "", false)).unwrap();
        std::fs::write(
            d.join("Notes.url"),
            b"[InternetShortcut]\nURL=https://example.com\n",
        )
        .unwrap();
        std::fs::write(d.join("broken.lnk"), b"not a shortcut").unwrap();
        let mut names: Vec<String> = read(&[d]).into_iter().map(|a| a.name).collect();
        names.sort();
        assert_eq!(names, ["Calculator", "Notepad"]);
    }

    #[test]
    fn the_same_program_twice_is_one_row_and_two_programs_are_two() {
        let (_t, d) = menu();
        let (_u, user) = menu();
        // All users and this user: one program. Another program under the same name: two.
        let exe = d.join("bin").join("app.exe");
        std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
        std::fs::write(&exe, b"").unwrap();
        for dir in [&d, &user] {
            std::fs::write(
                dir.join("Paint.lnk"),
                lnk_bytes(exe.to_str().unwrap(), "", false),
            )
            .unwrap();
        }
        put(&d, "", "Calculator", "calc.exe", "", false);
        put(&user, "Other", "Calculator", "calc2.exe", "", false);
        let all = read(&[d.clone(), user.clone()]);
        assert_eq!(all.iter().filter(|a| a.name == "Paint").count(), 1);
        assert_eq!(all.iter().filter(|a| a.name == "Calculator").count(), 2);
        assert_eq!(fresh(&[d, user], "calculator").len(), 2);
    }

    #[test]
    fn the_list_is_read_once_and_again_only_when_a_shortcut_changes() {
        let (_t, d) = menu();
        put(&d, "", "Notepad", "notepad.exe", "", false);
        // A menu changed in the last two seconds is read every time (two changes inside one
        // timestamp tick must not be missed): age every file past that first.
        let old = SystemTime::now() - Duration::from_secs(60);
        let age = |dir: &Path| {
            for (p, _, _) in lnk_files(&[dir.to_path_buf()]).0 {
                let f = std::fs::File::options().write(true).open(&p).unwrap();
                f.set_modified(old).unwrap();
            }
        };
        age(&d);
        let dirs = vec![d.clone()];
        let reads = || {
            READS
                .lock()
                .unwrap()
                .iter()
                .find(|(p, _)| *p == d)
                .map_or(0, |(_, n)| *n)
        };
        assert_eq!(cached(&dirs).len(), 1);
        assert_eq!(cached(&dirs).len(), 1);
        assert_eq!(cached(&dirs).len(), 1);
        assert_eq!(reads(), 1, "three asks, one read");
        put(&d, "", "Paint", "paint.exe", "", false);
        age(&d);
        assert_eq!(cached(&dirs).len(), 2);
        assert_eq!(cached(&dirs).len(), 2);
        std::fs::remove_file(d.join("Paint.lnk")).unwrap();
        assert_eq!(cached(&dirs).len(), 1);
    }

    #[test]
    fn the_menu_folders_are_this_machines_or_the_test_override() {
        let pd = Some(OsString::from("/pd"));
        let ad = Some(OsString::from("/ad"));
        let real = dirs_from(None, pd.clone(), ad.clone());
        assert_eq!(real.len(), 2);
        assert!(real[0].starts_with("/pd") && real[1].starts_with("/ad"));
        assert!(real[0].ends_with(Path::new("Start Menu").join("Programs")));
        let joined = std::env::join_paths(["/one", "/two"]).unwrap();
        assert_eq!(
            dirs_from(Some(joined), pd, ad),
            [PathBuf::from("/one"), PathBuf::from("/two")]
        );
        assert!(dirs_from(None, None, Some(OsString::new())).is_empty());
    }

    /// The cost with a realistic menu (about 300 shortcuts), printed with `--nocapture`.
    #[test]
    fn cost_of_a_realistic_menu() {
        let (_t, d) = menu();
        let exe = d.join("bin").join("app.exe");
        std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
        std::fs::write(&exe, b"").unwrap();
        for i in 0..300 {
            let sub = d.join(format!("Vendor {}", i % 40));
            std::fs::create_dir_all(&sub).unwrap();
            std::fs::write(
                sub.join(format!("App Number {i}.lnk")),
                lnk_bytes(exe.to_str().unwrap(), "", false),
            )
            .unwrap();
        }
        let t0 = std::time::Instant::now();
        let all = read(std::slice::from_ref(&d));
        let cold = t0.elapsed();
        let t1 = std::time::Instant::now();
        let listing = lnk_files(std::slice::from_ref(&d)).0.len();
        let warm = t1.elapsed();
        eprintln!(
            "start menu cost: {} rows, cold read {cold:?}, listing alone {warm:?} ({listing} files)",
            all.len()
        );
        assert_eq!(all.len(), 300);
    }
}
