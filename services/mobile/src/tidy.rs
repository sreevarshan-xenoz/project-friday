//! Tidying a Downloads folder (`friday tidy`, switch: `downloads-tidy`).
//! `friday tidy` shows what would move where; `friday tidy apply` moves the
//! files and keeps a list; `friday tidy undo` puts them back. It moves only
//! loose files (never folders, hidden files or downloads still in progress,
//! never one touched in the last day), only into a folder named for the kind
//! of file inside the same folder, never over a file that is already there,
//! and never deletes anything.

use std::path::{Path, PathBuf};

/// Most files one run moves.
const MAX: usize = 200;
/// Files changed more recently than this are left alone.
const QUIET_SECS: i64 = 86_400;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Move {
    pub from: PathBuf,
    pub to: PathBuf,
}

/// The folder a kind of file goes to, by its extension.
pub fn kind_of(name: &str) -> Option<&'static str> {
    let ext = name.rsplit_once('.')?.1.to_lowercase();
    Some(match ext.as_str() {
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg" | "heic" | "bmp" => "Images",
        "pdf" | "doc" | "docx" | "odt" | "txt" | "md" | "rtf" | "xls" | "xlsx" | "ods" | "csv"
        | "ppt" | "pptx" | "epub" => "Documents",
        "zip" | "tar" | "gz" | "xz" | "bz2" | "7z" | "rar" | "zst" => "Archives",
        "mp4" | "mkv" | "mov" | "webm" | "avi" => "Videos",
        "mp3" | "flac" | "wav" | "ogg" | "m4a" | "opus" => "Audio",
        "deb" | "rpm" | "appimage" | "exe" | "msi" | "dmg" | "pkg" | "iso" => {
            "Programs and disk images"
        }
        _ => return None,
    })
}

/// What would move, oldest first, at most `MAX`.
pub fn plan(dir: &Path, now: i64) -> Vec<Move> {
    let mut files: Vec<(i64, PathBuf, &'static str)> = Vec::new();
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let Ok(meta) = e.metadata() else { continue };
        if !meta.is_file() || name.starts_with('.') {
            continue;
        }
        if name.ends_with(".part") || name.ends_with(".crdownload") || name.ends_with(".tmp") {
            continue;
        }
        let Some(kind) = kind_of(&name) else { continue };
        let modified = meta
            .modified()
            .ok()
            .and_then(|m| m.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(now, |d| d.as_secs() as i64);
        if now - modified < QUIET_SECS {
            continue;
        }
        files.push((modified, e.path(), kind));
    }
    files.sort();
    files
        .into_iter()
        .filter_map(|(_, from, kind)| {
            let to = dir.join(kind).join(from.file_name()?);
            // Never over something that is there.
            (!to.exists()).then_some(Move { from, to })
        })
        .take(MAX)
        .collect()
}

pub fn preview(moves: &[Move], dir: &Path) -> String {
    if moves.is_empty() {
        return "Nothing to tidy: no loose files older than a day that I know where to put."
            .to_string();
    }
    let mut out = vec![format!(
        "{} file(s) in {} would move:",
        moves.len(),
        dir.display()
    )];
    let mut kinds: Vec<(String, usize)> = Vec::new();
    for m in moves {
        let k =
            m.to.parent()
                .and_then(|p| p.file_name())
                .map_or(String::new(), |n| n.to_string_lossy().into_owned());
        match kinds.iter_mut().find(|x| x.0 == k) {
            Some(x) => x.1 += 1,
            None => kinds.push((k, 1)),
        }
    }
    for (k, n) in kinds {
        out.push(format!("  {n} into {k}/"));
    }
    for m in moves.iter().take(8) {
        out.push(format!(
            "    {}",
            m.from
                .file_name()
                .map_or(String::new(), |n| n.to_string_lossy().into_owned())
        ));
    }
    if moves.len() > 8 {
        out.push(format!("    … and {} more", moves.len() - 8));
    }
    out.push(
        "Nothing moves until you run: friday tidy apply   (and friday tidy undo puts it back)"
            .to_string(),
    );
    out.join("\n")
}

fn manifest(state_dir: &Path) -> PathBuf {
    state_dir.join("tidy-last.json")
}

/// Moves the files and keeps the list; returns how many moved.
pub fn apply(state_dir: &Path, moves: &[Move]) -> std::io::Result<usize> {
    let mut done = Vec::new();
    for m in moves {
        // Checked again here: something may have appeared since the preview.
        if m.to.exists() {
            continue;
        }
        if let Some(parent) = m.to.parent() {
            std::fs::create_dir_all(parent)?;
        }
        if std::fs::rename(&m.from, &m.to).is_ok() {
            done.push((m.from.clone(), m.to.clone()));
        }
    }
    if !done.is_empty() {
        std::fs::create_dir_all(state_dir)?;
        let text = serde_json::to_string(&done).unwrap_or_default();
        let tmp = manifest(state_dir).with_extension("tmp");
        std::fs::write(&tmp, text)?;
        std::fs::rename(&tmp, manifest(state_dir))?;
    }
    Ok(done.len())
}

/// Puts the last tidy back where it was; returns (put back, left because
/// something else is there now or the file is gone).
pub fn undo(state_dir: &Path) -> (usize, usize) {
    let Some(done) = std::fs::read_to_string(manifest(state_dir))
        .ok()
        .and_then(|t| serde_json::from_str::<Vec<(PathBuf, PathBuf)>>(&t).ok())
    else {
        return (0, 0);
    };
    let (mut back, mut left) = (0, 0);
    for (from, to) in done {
        if to.exists() && !from.exists() && std::fs::rename(&to, &from).is_ok() {
            back += 1;
            // The folder this created goes when it is empty.
            if let Some(p) = to.parent() {
                let _ = std::fs::remove_dir(p);
            }
        } else {
            left += 1;
        }
    }
    let _ = std::fs::remove_file(manifest(state_dir));
    (back, left)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir() -> PathBuf {
        let d = std::env::temp_dir().join(format!("friday-tidy-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn old(path: &Path) {
        let t = std::time::SystemTime::now() - std::time::Duration::from_secs(3 * 86_400);
        std::fs::File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_modified(t)
            .unwrap();
    }

    #[test]
    fn kinds_by_extension() {
        assert_eq!(kind_of("Report.PDF"), Some("Documents"));
        assert_eq!(kind_of("a.tar.gz"), Some("Archives"));
        assert_eq!(kind_of("README"), None);
        assert_eq!(kind_of("notes.xyz"), None);
    }

    #[test]
    fn only_old_loose_known_files_move_never_over_a_file_and_undo_puts_them_back() {
        let d = dir();
        let state = dir();
        for (n, is_old) in [
            ("a.png", true),
            ("b.pdf", true),
            ("new.png", false),
            ("c.part", true),
            (".hidden.png", true),
            ("odd.xyz", true),
        ] {
            std::fs::write(d.join(n), "x").unwrap();
            if is_old {
                old(&d.join(n));
            }
        }
        std::fs::create_dir_all(d.join("Documents")).unwrap();
        std::fs::write(d.join("Documents/b.pdf"), "other").unwrap();
        std::fs::create_dir_all(d.join("folder.png")).unwrap();
        let now = chrono::Utc::now().timestamp();
        let moves = plan(&d, now);
        assert_eq!(moves.len(), 1, "{moves:?}");
        assert!(moves[0].to.ends_with("Images/a.png"));
        assert!(preview(&moves, &d).contains("friday tidy apply"));
        assert_eq!(apply(&state, &moves).unwrap(), 1);
        assert!(d.join("Images/a.png").exists() && !d.join("a.png").exists());
        assert_eq!(
            std::fs::read_to_string(d.join("Documents/b.pdf")).unwrap(),
            "other",
            "never overwritten"
        );
        assert!(d.join("b.pdf").exists());
        assert_eq!(undo(&state), (1, 0));
        assert!(d.join("a.png").exists() && !d.join("Images").exists());
        assert_eq!(undo(&state), (0, 0), "nothing left to undo");
        let _ = std::fs::remove_dir_all(&d);
        let _ = std::fs::remove_dir_all(&state);
    }
}
