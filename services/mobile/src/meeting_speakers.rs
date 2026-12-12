//! Opt-in speaker labels for `friday meeting` ("Speaker 1", "Speaker 2").
//! Off until the person runs `friday voice speakers setup` and turns the
//! `meeting-speakers` switch on. Linux only for now.
//!
//! While a meeting runs, `friday-ctl listen captions --record` keeps a
//! temporary WAV of the call audio in a private folder of FRIDAY's state
//! directory. When the meeting ends (`friday meeting stop`) `finish` runs
//! speech.cpp's `speech diarize` once, as a child process (never a server), on
//! that WAV, joins the speaker turns to the transcript by time, rewrites the
//! notes with the labels and DELETES the WAV. It is also deleted when
//! something goes wrong (failure, timeout, a panic, a signal), by `friday
//! panic`, when private mode or the switch turns on or off during the call,
//! and by a sweep at the next start. No voiceprint is kept and no name is ever
//! guessed: labels say "Speaker N" until the person renames one for that
//! meeting's notes.
//!
//! The program (a 7 MB zip) and the model (about 106 MB) are downloaded only
//! by the explicit setup, each pinned by sha256 and checked again before
//! every run. The child gets a clean environment, a temporary HOME, a
//! timeout and an output cap.

use std::collections::BTreeSet;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

use crate::wake_spotter::verify;

/// The Features switch (off until turned on).
pub const SWITCH: &str = "meeting-speakers";

/// Said when the switch is turned on, at setup and in the status.
pub const CONSENT: &str = "This keeps a temporary recording of the call on this computer until the notes are written, then deletes it. Nothing leaves the computer.";

const SAMPLE_RATE: u64 = 16_000;
/// 16-bit mono: bytes per millisecond of audio.
const BYTES_PER_MS: u64 = SAMPLE_RATE * 2 / 1000;
const WAV_HEADER: u64 = 44;
/// The diarizer's text output may not be longer than this.
const MAX_OUTPUT: usize = 4 * 1024 * 1024;

// ---------------------------------------------------------------- pins

/// One pinned download: where it comes from, what it is called and its sha256.
pub struct Pin {
    pub url: String,
    pub name: String,
    pub sha: String,
    /// curl refuses to download more than this.
    pub max_bytes: u64,
}

/// Everything setup downloads. Neither is ever in the repo.
pub struct Pins {
    /// speech.cpp's Linux CPU release (MIT).
    pub zip: Pin,
    /// The Nemotron 3 diarization model, 8-bit GGUF (OpenMDW-1.1), at a fixed
    /// Hugging Face revision.
    pub model: Pin,
}

/// The release asset's digest is the one GitHub publishes for it (API
/// `digest`), also in the release's SHA256SUMS; the model's is the LFS sha256
/// Hugging Face lists for the file at the pinned revision.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub fn real_pins() -> Option<Pins> {
    Some(Pins {
        zip: Pin {
            url: "https://github.com/nyosegawa/speech.cpp/releases/download/v0.15.0/speech-0.15.0-linux-x64-cpu.zip".into(),
            name: "speech-0.15.0-linux-x64-cpu.zip".into(),
            sha: "00914e50b8e4656422e3618795ce694f7be4ce2940232ce02b4fc03d0d8ba7ce".into(),
            max_bytes: 20 * 1024 * 1024,
        },
        model: Pin {
            url: "https://huggingface.co/sakasegawa/Nemotron-3-Diarization-GGUF/resolve/9096d41cb78bba7ac882b96d453e25239eac692b/Nemotron-3-Diarization-99M-Q8_0.gguf".into(),
            name: "Nemotron-3-Diarization-99M-Q8_0.gguf".into(),
            sha: "336df6350dce2ea5ff06aa6e2b249d331a859ced13305fbb45c44bdb3c0abe20".into(),
            max_bytes: 200 * 1024 * 1024,
        },
    })
}
#[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
pub fn real_pins() -> Option<Pins> {
    None
}

// ------------------------------------------------------------- install

/// Where the program and model live, beside the voice folders.
pub fn dir() -> PathBuf {
    crate::speech::voice_dir()
        .parent()
        .map(|p| p.join("speakers"))
        .unwrap_or_else(|| PathBuf::from("speakers"))
}

fn program(root: &Path) -> PathBuf {
    root.join("bin/speech")
}

fn model_file(root: &Path, pins: &Pins) -> PathBuf {
    root.join("model").join(&pins.model.name)
}

const MANIFEST: &str = "files.sha256";

pub fn installed_in(root: &Path, pins: &Pins) -> bool {
    program(root).is_file() && model_file(root, pins).is_file() && root.join(MANIFEST).is_file()
}

/// Downloads one pinned file with `curl` and refuses it unless it matches.
/// One line in `friday sent`: the host and the size.
fn fetch(pin: &Pin, into: &Path, progress: bool) -> Result<PathBuf, String> {
    let got = fetch_checked(pin, into, progress);
    let bytes = std::fs::metadata(into.join(&pin.name))
        .map(|m| m.len())
        .unwrap_or(0);
    crate::sent_log::download(
        &pin.url,
        "speaker-labels",
        bytes,
        got.is_ok(),
        crate::sent_log::SETUP,
    );
    got
}

fn fetch_checked(pin: &Pin, into: &Path, progress: bool) -> Result<PathBuf, String> {
    let dest = into.join(&pin.name);
    if progress {
        eprintln!("Downloading {}", pin.name);
    }
    let status = Command::new("curl")
        .args(["-fL", "--show-error"])
        .arg(if progress {
            "--progress-bar"
        } else {
            "--silent"
        })
        .arg("--max-filesize")
        .arg(pin.max_bytes.to_string())
        .arg("-o")
        .arg(&dest)
        .arg(&pin.url)
        .status()
        .map_err(|e| format!("couldn't run curl: {e}"))?;
    if !status.success() {
        let _ = std::fs::remove_file(&dest);
        return Err(format!("couldn't download {}", pin.name));
    }
    verify(&dest, &pin.sha)?;
    Ok(dest)
}

fn unzip(zip: &Path, into: &Path) -> Result<(), String> {
    let tries: [(&str, &[&str]); 2] = [("unzip", &["-q", "-o"]), ("bsdtar", &["-xf"])];
    for (tool, args) in tries {
        let mut cmd = Command::new(tool);
        cmd.args(args).arg(zip);
        if tool == "unzip" {
            cmd.arg("-d");
        } else {
            cmd.arg("-C");
        }
        if cmd
            .arg(into)
            .stdout(Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
        {
            return Ok(());
        }
    }
    Err("couldn't unpack the download (install unzip)".to_string())
}

/// Every file under `dir` (three levels at most) whose name `keep` accepts.
fn find_files(dir: &Path, depth: u32, keep: &dyn Fn(&str) -> bool, out: &mut Vec<PathBuf>) {
    let Ok(read) = std::fs::read_dir(dir) else {
        return;
    };
    for e in read.filter_map(|e| e.ok()) {
        let p = e.path();
        if p.is_dir() {
            if depth > 0 {
                find_files(&p, depth - 1, keep, out);
            }
        } else if p.is_file() && keep(&e.file_name().to_string_lossy()) {
            out.push(p);
        }
    }
}

/// The sha256 of every file under `bin/`, one `sha  name` line each.
fn write_manifest(root: &Path) -> Result<(), String> {
    let mut lines = String::new();
    let mut names: Vec<String> = std::fs::read_dir(root.join("bin"))
        .map_err(|e| e.to_string())?
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    for n in names {
        let sha = crate::speech::sha256_hex(&root.join("bin").join(&n))?;
        lines += &format!("{sha}  bin/{n}\n");
    }
    std::fs::write(root.join(MANIFEST), lines).map_err(|e| e.to_string())
}

/// The explicit step: downloads the pinned files, checks each, unpacks the
/// program, and only then swaps them into `root`.
pub fn setup_in(root: &Path, pins: &Pins, progress: bool) -> Result<(), String> {
    std::fs::create_dir_all(root).map_err(|e| e.to_string())?;
    let work = root.join(format!(".setup-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).map_err(|e| e.to_string())?;
    let result = (|| {
        let zip = fetch(&pins.zip, &work, progress)?;
        let unpacked = work.join("unpacked");
        std::fs::create_dir_all(&unpacked).map_err(|e| e.to_string())?;
        unzip(&zip, &unpacked)?;
        let new_bin = work.join("bin");
        std::fs::create_dir_all(&new_bin).map_err(|e| e.to_string())?;
        let mut found = Vec::new();
        find_files(
            &unpacked,
            3,
            &|n| n == "speech" || n.starts_with("libspeech.so"),
            &mut found,
        );
        for f in &found {
            std::fs::copy(f, new_bin.join(f.file_name().unwrap_or_default()))
                .map_err(|e| e.to_string())?;
        }
        if !new_bin.join("speech").is_file() {
            return Err("the download held no speech program".to_string());
        }
        #[cfg(unix)]
        std::fs::set_permissions(
            new_bin.join("speech"),
            std::os::unix::fs::PermissionsExt::from_mode(0o755),
        )
        .map_err(|e| e.to_string())?;
        let new_model = work.join("model");
        std::fs::create_dir_all(&new_model).map_err(|e| e.to_string())?;
        let model = fetch(&pins.model, &work, progress)?;
        std::fs::rename(&model, new_model.join(&pins.model.name)).map_err(|e| e.to_string())?;
        for d in ["bin", "model"] {
            let _ = std::fs::remove_dir_all(root.join(d));
            std::fs::rename(work.join(d), root.join(d)).map_err(|e| e.to_string())?;
        }
        write_manifest(root)
    })();
    let _ = std::fs::remove_dir_all(&work);
    result
}

/// Checks the installed files against the pins and the manifest setup wrote.
/// Unlike setup's download check it never removes anything.
pub fn verify_install(root: &Path, pins: &Pins) -> Result<(), String> {
    let model = model_file(root, pins);
    if crate::speech::sha256_hex(&model).map_or(true, |got| got != pins.model.sha) {
        return Err(format!(
            "{} doesn't match its checksum (friday voice speakers setup again)",
            pins.model.name
        ));
    }
    let manifest = std::fs::read_to_string(root.join(MANIFEST)).map_err(|_| {
        "the speaker program isn't set up (friday voice speakers setup)".to_string()
    })?;
    let mut listed_speech = false;
    for line in manifest.lines() {
        let Some((sha, name)) = line.split_once("  ") else {
            continue;
        };
        if name == "bin/speech" {
            listed_speech = true;
        }
        let ok = crate::speech::sha256_hex(&root.join(name)).is_ok_and(|got| got == sha);
        if !ok {
            return Err(format!(
                "{name} changed since setup (friday voice speakers setup again)"
            ));
        }
    }
    if listed_speech {
        Ok(())
    } else {
        Err("the speaker program isn't set up (friday voice speakers setup)".to_string())
    }
}

// ------------------------------------------------------ output parsing

/// One stretch of one speaker, in seconds from the start of the audio.
#[derive(Debug, Clone, PartialEq)]
pub struct Turn {
    pub start: f64,
    pub end: f64,
    pub speaker: u32,
}

/// `speech diarize --format text`: one line per segment,
/// `FILE<TAB>START<TAB>END<TAB>SPEAKER`, ordered by start, times in seconds
/// with three decimals, speakers numbered from 0. Anything else is skipped.
pub fn parse_turns(out: &str) -> Vec<Turn> {
    let mut turns = Vec::new();
    for line in out.lines() {
        let f: Vec<&str> = line.trim_end().rsplitn(4, '\t').collect();
        if f.len() < 4 {
            continue;
        }
        let (Ok(start), Ok(end), Ok(speaker)) = (
            f[2].parse::<f64>(),
            f[1].parse::<f64>(),
            f[0].parse::<u32>(),
        ) else {
            continue;
        };
        if start.is_finite() && end.is_finite() && start >= 0.0 && end >= start {
            turns.push(Turn {
                start,
                end,
                speaker,
            });
        }
    }
    turns
}

/// For each caption piece `(start_ms, end_ms)`, the speaker who talked most
/// during it, or `None` when no turn overlaps it. A tie goes to the lower
/// number; a piece with no length belongs to the turn that holds its instant.
pub fn merge(pieces: &[(u64, u64)], turns: &[Turn]) -> Vec<Option<u32>> {
    pieces
        .iter()
        .map(|&(s, e)| {
            let mut best: Option<(u64, u32)> = None;
            for t in turns {
                let (ts, te) = (
                    (t.start * 1000.0).round() as u64,
                    (t.end * 1000.0).round() as u64,
                );
                let overlap = if e > s {
                    e.min(te).saturating_sub(s.max(ts))
                } else if ts <= s && s <= te {
                    1
                } else {
                    0
                };
                if overlap == 0 {
                    continue;
                }
                // Overlap per speaker adds up over all of that speaker's turns.
                let total: u64 = turns
                    .iter()
                    .filter(|o| o.speaker == t.speaker)
                    .map(|o| {
                        let (os, oe) = (
                            (o.start * 1000.0).round() as u64,
                            (o.end * 1000.0).round() as u64,
                        );
                        if e > s {
                            e.min(oe).saturating_sub(s.max(os))
                        } else if os <= s && s <= oe {
                            1
                        } else {
                            0
                        }
                    })
                    .sum();
                let better = match best {
                    None => true,
                    Some((bt, bs)) => total > bt || (total == bt && t.speaker < bs),
                };
                if better {
                    best = Some((total, t.speaker));
                }
            }
            best.map(|(_, s)| s)
        })
        .collect()
}

// ------------------------------------------------------- the child

/// How long the diarizer may run and how much it may print.
pub struct Limits {
    pub timeout: Duration,
    pub max_output: usize,
}

fn kill_pid(pid: u32) {
    #[cfg(unix)]
    // SAFETY: kill(2) with a pid we spawned and a valid signal.
    unsafe {
        libc::kill(pid as libc::pid_t, libc::SIGKILL);
    }
    #[cfg(not(unix))]
    let _ = pid;
}

/// Runs `speech diarize` once on `wav` and returns what it printed. A clean
/// environment, `scratch` as its HOME and temp folder, no stdin, stderr
/// dropped, and the model passed as a path so it never fetches anything.
pub fn run_diarizer(
    program: &Path,
    model: &Path,
    wav: &Path,
    scratch: &Path,
    limits: &Limits,
) -> Result<String, String> {
    let lib_dir = program.parent().unwrap_or(Path::new("."));
    let mut child = Command::new(program)
        .arg("diarize")
        .arg(model)
        .args(["--format", "text", "--threads", "2"])
        .arg(wav)
        .env_clear()
        .env("HOME", scratch)
        .env("TMPDIR", scratch)
        .env("SPEECH_MODEL_DIR", scratch)
        .env("SPEECH_NO_UPDATE_CHECK", "1")
        .env("LD_LIBRARY_PATH", lib_dir)
        .env("PATH", "/usr/bin:/bin")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("couldn't start the speaker program: {e}"))?;
    let pid = child.id();
    let mut stdout = child.stdout.take().ok_or("no output pipe")?;
    enum Msg {
        Out(std::io::Result<Vec<u8>>),
        Exit(Option<i32>, bool),
    }
    let (tx, rx) = mpsc::channel();
    let tx_out = tx.clone();
    let cap = limits.max_output;
    std::thread::spawn(move || {
        let mut buf = Vec::new();
        let r = (&mut stdout)
            .take(cap as u64 + 1)
            .read_to_end(&mut buf)
            .map(|_| buf);
        let _ = tx_out.send(Msg::Out(r));
    });
    std::thread::spawn(move || {
        let st = child.wait();
        let _ = tx.send(Msg::Exit(
            st.as_ref().ok().and_then(|s| s.code()),
            st.is_ok_and(|s| s.success()),
        ));
    });
    let deadline = std::time::Instant::now() + limits.timeout;
    let (mut out, mut exit) = (None, None);
    while out.is_none() || exit.is_none() {
        let left = deadline.saturating_duration_since(std::time::Instant::now());
        match rx.recv_timeout(left) {
            Ok(Msg::Out(Ok(buf))) => {
                if buf.len() > cap {
                    kill_pid(pid);
                    return Err("the speaker program printed too much; stopped it".to_string());
                }
                out = Some(buf);
            }
            Ok(Msg::Out(Err(e))) => {
                kill_pid(pid);
                return Err(format!("couldn't read the speaker program's output: {e}"));
            }
            Ok(Msg::Exit(code, ok)) => exit = Some((code, ok)),
            Err(_) => {
                kill_pid(pid);
                return Err("the speaker program took too long; stopped it".to_string());
            }
        }
    }
    match exit {
        Some((_, true)) => {}
        Some((code, false)) => {
            return Err(format!(
                "the speaker program failed (exit {})",
                code.map_or("by signal".to_string(), |c| c.to_string())
            ))
        }
        None => return Err("the speaker program didn't finish".to_string()),
    }
    String::from_utf8(out.unwrap_or_default())
        .map_err(|_| "the speaker program's output wasn't text".to_string())
}

// ---------------------------------------------------- the temp recording

/// Where the temporary recordings live: private, in FRIDAY's state folder.
pub fn rec_dir() -> PathBuf {
    friday_intelligence::default_state_dir().join("meeting-speakers")
}

fn private_dir(dir: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    #[cfg(unix)]
    std::fs::set_permissions(dir, std::os::unix::fs::PermissionsExt::from_mode(0o700))?;
    Ok(())
}

fn create_private(path: &Path) -> std::io::Result<std::fs::File> {
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut opts, 0o600);
    opts.open(path)
}

fn wav_header() -> [u8; 44] {
    let mut h = [0u8; 44];
    h[0..4].copy_from_slice(b"RIFF");
    h[8..12].copy_from_slice(b"WAVE");
    h[12..16].copy_from_slice(b"fmt ");
    h[16..20].copy_from_slice(&16u32.to_le_bytes());
    h[20..22].copy_from_slice(&1u16.to_le_bytes());
    h[22..24].copy_from_slice(&1u16.to_le_bytes());
    h[24..28].copy_from_slice(&(SAMPLE_RATE as u32).to_le_bytes());
    h[28..32].copy_from_slice(&(SAMPLE_RATE as u32 * 2).to_le_bytes());
    h[32..34].copy_from_slice(&2u16.to_le_bytes());
    h[34..36].copy_from_slice(&16u16.to_le_bytes());
    h[36..40].copy_from_slice(b"data");
    h
}

/// Fills in the two length fields, so a recording that was cut short (a
/// crash, a signal) is still a valid WAV. Returns the seconds of audio.
fn seal_wav(wav: &Path) -> Result<f64, String> {
    let len = std::fs::metadata(wav).map_err(|e| e.to_string())?.len();
    if len <= WAV_HEADER {
        return Ok(0.0);
    }
    let data = ((len - WAV_HEADER) & !1) as u32;
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .open(wav)
        .map_err(|e| e.to_string())?;
    use std::io::{Seek, SeekFrom};
    f.seek(SeekFrom::Start(4)).map_err(|e| e.to_string())?;
    f.write_all(&(data + 36).to_le_bytes())
        .map_err(|e| e.to_string())?;
    f.seek(SeekFrom::Start(40)).map_err(|e| e.to_string())?;
    f.write_all(&data.to_le_bytes())
        .map_err(|e| e.to_string())?;
    Ok(f64::from(data) / (SAMPLE_RATE * 2) as f64)
}

/// A recording in progress: `<id>.wav` (the audio), `<id>.pieces` (what each
/// caption line was and when, in milliseconds of audio) and `<id>.pid`.
/// Dropping it deletes all three, unless `keep` was called.
pub struct Recording {
    id: String,
    dir: PathBuf,
    wav: std::fs::File,
    pieces: std::fs::File,
    bytes: u64,
    keep: bool,
}

impl Recording {
    pub fn start(dir: &Path, notes: &Path) -> Result<Recording, String> {
        private_dir(dir).map_err(|e| e.to_string())?;
        let id = format!(
            "r{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_millis())
        );
        let mut me = Recording {
            wav: create_private(&dir.join(format!("{id}.wav"))).map_err(|e| e.to_string())?,
            pieces: create_private(&dir.join(format!("{id}.pieces"))).map_err(|e| e.to_string())?,
            id,
            dir: dir.to_path_buf(),
            bytes: 0,
            keep: false,
        };
        let mut pid = create_private(&me.path("pid")).map_err(|e| e.to_string())?;
        let _ = write!(pid, "{}", std::process::id());
        me.wav.write_all(&wav_header()).map_err(|e| e.to_string())?;
        let head = serde_json::json!({ "notes": notes.to_string_lossy() });
        writeln!(me.pieces, "{head}").map_err(|e| e.to_string())?;
        Ok(me)
    }

    fn path(&self, ext: &str) -> PathBuf {
        self.dir.join(format!("{}.{ext}", self.id))
    }

    /// The three files, for the signal handler.
    pub fn paths(&self) -> Vec<PathBuf> {
        ["wav", "pieces", "pid"]
            .iter()
            .map(|e| self.path(e))
            .collect()
    }

    pub fn frame(&mut self, samples: &[i16]) -> std::io::Result<()> {
        let mut bytes = Vec::with_capacity(samples.len() * 2);
        for s in samples {
            bytes.extend_from_slice(&s.to_le_bytes());
        }
        self.wav.write_all(&bytes)?;
        self.bytes += bytes.len() as u64;
        Ok(())
    }

    /// Milliseconds of audio written so far.
    pub fn millis(&self) -> u64 {
        self.bytes / BYTES_PER_MS
    }

    /// A caption line (`HH:MM:SS text`, exactly as it went into the notes)
    /// that covers `start_ms` to `end_ms` of the audio.
    pub fn piece(&mut self, line: &str, start_ms: u64, end_ms: u64) {
        let _ = writeln!(
            self.pieces,
            "{}",
            serde_json::json!({ "line": line, "s": start_ms, "e": end_ms })
        );
    }

    /// Leaves the files for `finish` (the recording ended on its own).
    pub fn keep(mut self) {
        self.keep = true;
    }
}

impl Drop for Recording {
    fn drop(&mut self) {
        if !self.keep {
            purge_id(&self.dir, &self.id);
        }
    }
}

fn purge_id(dir: &Path, id: &str) {
    for ext in ["wav", "pieces", "pid"] {
        let _ = std::fs::remove_file(dir.join(format!("{id}.{ext}")));
    }
}

/// Deletes every recording and scratch folder (`friday panic`).
pub fn purge_all(dir: &Path) -> usize {
    let mut n = 0;
    let Ok(read) = std::fs::read_dir(dir) else {
        return 0;
    };
    for e in read.filter_map(|e| e.ok()) {
        let p = e.path();
        let gone = if p.is_dir() {
            std::fs::remove_dir_all(&p).is_ok()
        } else {
            std::fs::remove_file(&p).is_ok()
        };
        if gone && p.extension().is_some_and(|x| x == "wav") {
            n += 1;
        }
    }
    n
}

fn ids_in(dir: &Path) -> BTreeSet<String> {
    std::fs::read_dir(dir)
        .map(|r| {
            r.filter_map(|e| e.ok())
                .filter(|e| e.path().is_file())
                .filter_map(|e| {
                    let n = e.file_name().to_string_lossy().into_owned();
                    n.split_once('.').map(|(id, _)| id.to_string())
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Whether process `pid` is a running `friday-ctl` (a pid can be reused).
pub fn recorder_alive(pid: u32) -> bool {
    #[cfg(target_os = "linux")]
    {
        std::fs::read(format!("/proc/{pid}/cmdline"))
            .is_ok_and(|c| String::from_utf8_lossy(&c).contains("friday-ctl"))
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = pid;
        false
    }
}

/// Removes whatever a recorder that is no longer running left behind: a crash
/// or a kill. The sweep at every start (a meeting, the daemon).
pub fn sweep_stale(dir: &Path, alive: &dyn Fn(u32) -> bool) -> usize {
    let mut removed = 0;
    let Ok(read) = std::fs::read_dir(dir) else {
        return 0;
    };
    for e in read.filter_map(|e| e.ok()) {
        if e.path().is_dir() {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
    for id in ids_in(dir) {
        let pid = std::fs::read_to_string(dir.join(format!("{id}.pid")))
            .ok()
            .and_then(|s| s.trim().parse::<u32>().ok());
        if pid.is_some_and(alive) {
            continue;
        }
        if dir.join(format!("{id}.wav")).exists() {
            removed += 1;
        }
        purge_id(dir, &id);
    }
    removed
}

/// The daemon's startup sweep.
pub fn sweep_on_start() {
    sweep_stale(&rec_dir(), &recorder_alive);
}

/// Recording is allowed only with the switch on and never in private mode.
pub fn recording_allowed(switch_on: bool, private: bool) -> bool {
    switch_on && !private
}

fn allowed_now() -> bool {
    let private = crate::decision_cards::is_private_mode(&friday_intelligence::default_state_dir());
    recording_allowed(crate::features::opt_in_on(SWITCH), private)
}

/// Starts a recording for `friday-ctl listen captions --record`, or says why
/// not (and then the captions run as usual, without one).
pub fn start_for_captions(notes: &Path) -> Option<Recording> {
    let Some(pins) = real_pins() else {
        eprintln!("Speaker labels are not on this system yet.");
        return None;
    };
    if !allowed_now() {
        eprintln!("Speaker labels are off (or private mode is on): nothing is recorded.");
        return None;
    }
    if !installed_in(&dir(), &pins) {
        eprintln!("Speaker labels need setup first: friday voice speakers setup");
        return None;
    }
    let rd = rec_dir();
    sweep_stale(&rd, &recorder_alive);
    match Recording::start(&rd, notes) {
        Ok(r) => {
            #[cfg(unix)]
            install_signal_cleanup(r.paths());
            Some(r)
        }
        Err(e) => {
            eprintln!("Couldn't start the temporary recording: {e}");
            None
        }
    }
}

/// Whether a running recording should go on (looked at every few seconds).
pub fn still_allowed() -> bool {
    allowed_now()
}

#[cfg(unix)]
static CLEANUP: std::sync::OnceLock<Vec<std::ffi::CString>> = std::sync::OnceLock::new();

#[cfg(unix)]
extern "C" fn on_stop_signal(sig: libc::c_int) {
    if let Some(paths) = CLEANUP.get() {
        for p in paths {
            // SAFETY: unlink(2) is async-signal-safe and the paths live forever.
            unsafe {
                libc::unlink(p.as_ptr());
            }
        }
    }
    // SAFETY: _exit(2) is async-signal-safe.
    unsafe { libc::_exit(128 + sig) }
}

/// `friday meeting stop` ends the recorder with SIGUSR1, which leaves the
/// files for `finish`; any other way of being stopped deletes them.
#[cfg(unix)]
extern "C" fn on_graceful_stop(_sig: libc::c_int) {
    // SAFETY: _exit(2) is async-signal-safe.
    unsafe { libc::_exit(0) }
}

#[cfg(unix)]
fn install_signal_cleanup(paths: Vec<PathBuf>) {
    use std::os::unix::ffi::OsStrExt;
    let c: Vec<_> = paths
        .iter()
        .filter_map(|p| std::ffi::CString::new(p.as_os_str().as_bytes()).ok())
        .collect();
    let _ = CLEANUP.set(c);
    // SAFETY: plain handlers that only call async-signal-safe functions.
    unsafe {
        for sig in [libc::SIGTERM, libc::SIGINT, libc::SIGHUP] {
            libc::signal(sig, on_stop_signal as *const () as libc::sighandler_t);
        }
        libc::signal(
            libc::SIGUSR1,
            on_graceful_stop as *const () as libc::sighandler_t,
        );
    }
}

// ----------------------------------------------------------- finishing

/// What `finish` needs, so a test can point it anywhere.
pub struct Env<'a> {
    pub root: &'a Path,
    pub pins: &'a Pins,
    pub dir: &'a Path,
    pub private: bool,
    pub switch_on: bool,
    pub limits: Limits,
    pub alive: &'a dyn Fn(u32) -> bool,
}

#[derive(Debug, PartialEq)]
pub enum Outcome {
    /// There was no recording (the switch was never on for this meeting).
    NothingRecorded,
    Labeled {
        speakers: usize,
        lines: usize,
    },
    NoLabels(String),
}

impl Outcome {
    /// The one line said to the person (and written into the notes).
    pub fn line(&self) -> Option<String> {
        match self {
            Outcome::NothingRecorded => None,
            Outcome::Labeled { speakers, lines } => Some(format!(
                "Speaker labels added to {lines} lines ({speakers} voice{}). The temporary recording is deleted.",
                if *speakers == 1 { "" } else { "s" }
            )),
            Outcome::NoLabels(why) => Some(format!(
                "Speaker labels were not added: {why}. The temporary recording is deleted."
            )),
        }
    }
}

struct Piece {
    line: String,
    start: u64,
    end: u64,
}

fn read_pieces(path: &Path) -> (Option<PathBuf>, Vec<Piece>) {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    let mut notes = None;
    let mut pieces = Vec::new();
    for l in text.lines() {
        let Ok(v) = serde_json::from_str::<serde_json::Value>(l) else {
            continue;
        };
        if let Some(n) = v["notes"].as_str() {
            notes = Some(PathBuf::from(n));
        } else if let (Some(line), Some(s), Some(e)) =
            (v["line"].as_str(), v["s"].as_u64(), v["e"].as_u64())
        {
            pieces.push(Piece {
                line: line.to_string(),
                start: s,
                end: e,
            });
        }
    }
    (notes, pieces)
}

/// The notes rewritten in place (private, replaced in one step).
fn write_notes(notes: &Path, text: &str) -> Result<(), String> {
    let tmp = notes.with_extension("txt.tmp");
    let _ = std::fs::remove_file(&tmp);
    let mut f = create_private(&tmp).map_err(|e| e.to_string())?;
    f.write_all(text.as_bytes()).map_err(|e| e.to_string())?;
    drop(f);
    std::fs::rename(&tmp, notes).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        e.to_string()
    })
}

/// `HH:MM:SS Speaker N: text` for each note line that is one of the pieces.
fn label_notes(text: &str, pieces: &[Piece], who: &[Option<u32>]) -> (String, usize, usize) {
    let mut next = 0;
    let (mut out, mut labeled) = (String::new(), 0);
    let mut seen = BTreeSet::new();
    for line in text.lines() {
        let hit = (next..pieces.len()).find(|&j| pieces[j].line == line);
        let mut done = false;
        if let Some(j) = hit {
            next = j + 1;
            if let (Some(n), Some((at, said))) = (who[j], line.split_once(' ')) {
                out += &format!("{at} Speaker {}: {said}\n", n + 1);
                labeled += 1;
                seen.insert(n);
                done = true;
            }
        }
        if !done {
            out += line;
            out.push('\n');
        }
    }
    (out, labeled, seen.len())
}

/// A scratch folder for the child, removed afterwards.
struct Scratch(PathBuf);
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Ends a meeting's recording: labels the notes if it can, and in every case
/// leaves no recording behind. Never fails the notes: a problem is an
/// `Outcome::NoLabels` with the reason, also written as one line at the top.
pub fn finish(env: &Env, notes_arg: Option<&Path>) -> Outcome {
    // The newest recording is this meeting's; every other one is stale.
    let ids = ids_in(env.dir);
    let id = ids
        .iter()
        .filter(|i| env.dir.join(format!("{i}.wav")).exists())
        .max_by_key(|i| {
            std::fs::metadata(env.dir.join(format!("{i}.wav")))
                .and_then(|m| m.modified())
                .ok()
        })
        .cloned();
    let Some(id) = id else {
        sweep_stale(env.dir, env.alive);
        return Outcome::NothingRecorded;
    };
    struct Guard<'a>(&'a Path, String);
    impl Drop for Guard<'_> {
        fn drop(&mut self) {
            purge_id(self.0, &self.1);
        }
    }
    let _guard = Guard(env.dir, id.clone());
    let (wav, pieces_path) = (
        env.dir.join(format!("{id}.wav")),
        env.dir.join(format!("{id}.pieces")),
    );
    let (saved_notes, pieces) = read_pieces(&pieces_path);
    let notes = notes_arg.map(Path::to_path_buf).or(saved_notes);
    let result = (|| -> Result<(String, usize, usize), String> {
        let notes = notes.as_ref().ok_or("the notes file is unknown")?;
        if !recording_allowed(env.switch_on, env.private) {
            return Err(if env.private {
                "private mode is on".to_string()
            } else {
                "the meeting-speakers switch is off".to_string()
            });
        }
        if !installed_in(env.root, env.pins) {
            return Err("the speaker program isn't installed (friday voice speakers setup)".into());
        }
        verify_install(env.root, env.pins)?;
        let secs = seal_wav(&wav)?;
        if secs < 1.0 {
            return Err("almost no sound was recorded".to_string());
        }
        let scratch = Scratch(env.dir.join(format!("run-{}", std::process::id())));
        private_dir(&scratch.0).map_err(|e| e.to_string())?;
        let out = run_diarizer(
            &program(env.root),
            &model_file(env.root, env.pins),
            &wav,
            &scratch.0,
            &env.limits,
        )?;
        let turns = parse_turns(&out);
        if turns.is_empty() {
            return Err("it heard no speakers".to_string());
        }
        let last = turns.iter().map(|t| t.end).fold(0.0, f64::max);
        if last > secs + 2.0 {
            return Err("the speaker turns don't fit the recording".to_string());
        }
        let spans: Vec<(u64, u64)> = pieces.iter().map(|p| (p.start, p.end)).collect();
        let who = merge(&spans, &turns);
        let text =
            std::fs::read_to_string(notes).map_err(|e| format!("couldn't read the notes: {e}"))?;
        let (labeled_text, lines, speakers) = label_notes(&text, &pieces, &who);
        if lines == 0 {
            return Err("no caption line matched a speaker".to_string());
        }
        write_notes(notes, &labeled_text)?;
        Ok((labeled_text, lines, speakers))
    })();
    let outcome = match result {
        Ok((_, lines, speakers)) => Outcome::Labeled { speakers, lines },
        Err(why) => {
            if let Some(n) = &notes {
                if let Ok(text) = std::fs::read_to_string(n) {
                    let _ = write_notes(
                        n,
                        &format!("(Speaker labels were not added: {why}.)\n{text}"),
                    );
                }
            }
            Outcome::NoLabels(why)
        }
    };
    drop(_guard);
    sweep_stale(env.dir, env.alive);
    outcome
}

/// Renames "Speaker `n`" to `name` in one meeting's notes; returns how many
/// lines changed. Only that file is touched.
pub fn rename_in(notes: &Path, n: u32, name: &str) -> Result<usize, String> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 40 || name.chars().any(char::is_control) {
        return Err("a name is 1 to 40 characters, on one line".to_string());
    }
    let text =
        std::fs::read_to_string(notes).map_err(|e| format!("couldn't read the notes: {e}"))?;
    let tag = format!(" Speaker {n}: ");
    let (mut out, mut changed) = (String::new(), 0);
    for line in text.lines() {
        let at_ok = line.split_once(' ').is_some_and(|(at, _)| {
            at.len() >= 7 && at.chars().all(|c| c.is_ascii_digit() || c == ':')
        });
        if at_ok && line[line.find(' ').unwrap_or(0)..].starts_with(&tag) {
            let (at, rest) = line.split_at(line.find(' ').unwrap_or(0));
            out += &format!("{at} {name}: {}\n", &rest[tag.len()..]);
            changed += 1;
        } else {
            out += line;
            out.push('\n');
        }
    }
    if changed == 0 {
        return Err(format!("no \"Speaker {n}\" in those notes"));
    }
    write_notes(notes, &out)?;
    Ok(changed)
}

// ------------------------------------------------------------- the CLI

pub fn status() -> String {
    let mut out = String::from("Speaker labels for meeting notes (Linux only)\n");
    let Some(pins) = real_pins() else {
        out += "  Not on this system yet.\n";
        return out;
    };
    let on = crate::features::opt_in_on(SWITCH);
    let installed = installed_in(&dir(), &pins);
    out += &format!(
        "  Switch: {}\n  Setup: {}\n",
        if on {
            "on"
        } else {
            "off (friday voice speakers on)"
        },
        if installed {
            "done"
        } else {
            "not done (friday voice speakers setup, about 113 MB)"
        }
    );
    out += &format!("  {CONSENT}\n");
    out += "  Private mode: nothing is recorded and no labels are made.\n";
    out
}

fn limits_for(wav_secs: f64) -> Limits {
    Limits {
        timeout: Duration::from_secs((120.0 + wav_secs / 5.0).min(900.0) as u64),
        max_output: MAX_OUTPUT,
    }
}

/// `friday-ctl meeting-speakers <status|setup|ready|finish NOTES|purge|rename N NAME NOTES>`.
pub fn cli(args: &[String]) -> u8 {
    let say = |s: &str| eprintln!("friday-ctl: {s}");
    match args.first().map(String::as_str) {
        None | Some("status") => {
            print!("{}", status());
            0
        }
        Some("setup") => {
            let Some(pins) = real_pins() else {
                say("speaker labels are not on Windows yet (Linux x86-64 only)");
                return 1;
            };
            println!("{CONSENT}");
            match setup_in(&dir(), &pins, true) {
                Ok(()) => {
                    println!(
                        "Speaker labels are installed. Turn them on: friday voice speakers on"
                    );
                    0
                }
                Err(e) => {
                    say(&e);
                    1
                }
            }
        }
        // Exit 0 only when a meeting may be recorded right now.
        Some("ready") => {
            let ok = real_pins().is_some_and(|p| installed_in(&dir(), &p)) && allowed_now();
            u8::from(!ok)
        }
        Some("purge") => {
            purge_all(&rec_dir());
            0
        }
        Some("finish") => {
            let Some(pins) = real_pins() else {
                purge_all(&rec_dir());
                return 0;
            };
            let rd = rec_dir();
            let secs = std::fs::read_dir(&rd)
                .ok()
                .and_then(|r| {
                    r.filter_map(|e| e.ok())
                        .filter(|e| e.path().extension().is_some_and(|x| x == "wav"))
                        .filter_map(|e| e.metadata().ok())
                        .map(|m| {
                            m.len().saturating_sub(WAV_HEADER) as f64 / (SAMPLE_RATE * 2) as f64
                        })
                        .reduce(f64::max)
                })
                .unwrap_or(0.0);
            let root = dir();
            let private =
                crate::decision_cards::is_private_mode(&friday_intelligence::default_state_dir());
            let env = Env {
                root: &root,
                pins: &pins,
                dir: &rd,
                private,
                switch_on: crate::features::opt_in_on(SWITCH),
                limits: limits_for(secs),
                alive: &recorder_alive,
            };
            let notes = args.get(1).map(PathBuf::from);
            if let Some(line) = finish(&env, notes.as_deref()).line() {
                println!("{line}");
            }
            0
        }
        Some("rename") => {
            let (Some(n), Some(name), Some(notes)) = (
                args.get(1).and_then(|s| s.parse::<u32>().ok()),
                args.get(2),
                args.get(3),
            ) else {
                say("usage: meeting-speakers rename <n> <name> <notes file>");
                return 2;
            };
            match rename_in(Path::new(notes), n, name) {
                Ok(c) => {
                    println!(
                        "Renamed Speaker {n} to {} on {c} lines of those notes only.",
                        name.trim()
                    );
                    0
                }
                Err(e) => {
                    say(&e);
                    1
                }
            }
        }
        Some(_) => {
            say("usage: meeting-speakers [status|setup|ready|finish <notes>|purge|rename <n> <name> <notes>]");
            2
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("friday-ms-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    const SAMPLE: &str = "call.wav\t0.000\t3.200\t0\n\
call.wav\t3.440\t6.000\t1\n\
call.wav\t5.800\t9.120\t0\n\
call.wav\t9.500\t12.000\t1\n";

    #[test]
    fn the_real_pins_are_full_digests() {
        if let Some(p) = real_pins() {
            for pin in [&p.zip, &p.model] {
                assert_eq!(pin.sha.len(), 64);
                assert!(pin.sha.chars().all(|c| c.is_ascii_hexdigit()));
                assert!(pin.url.starts_with("https://"));
            }
            assert!(p.model.url.contains("/resolve/9096d41c"));
        }
    }

    #[test]
    fn the_diarizer_text_output_is_parsed() {
        let t = parse_turns(SAMPLE);
        assert_eq!(t.len(), 4);
        assert_eq!(
            t[1],
            Turn {
                start: 3.44,
                end: 6.0,
                speaker: 1
            }
        );
        assert_eq!(t[3].speaker, 1);
    }

    #[test]
    fn garbage_and_odd_lines_in_the_output_are_skipped() {
        let t = parse_turns("loading\n\nf.wav\tx\t2.0\t0\nf.wav\t5.0\t4.0\t0\nf.wav\t1.0\t2.0\n a b\nf.wav\t1.0\t2.0\t1\n");
        assert_eq!(t.len(), 1);
        assert_eq!(t[0].speaker, 1);
        assert!(parse_turns("").is_empty());
    }

    #[test]
    fn a_file_name_with_tabs_does_not_confuse_the_parser() {
        let t = parse_turns("we\tird.wav\t1.000\t2.000\t3\n");
        assert_eq!(t.len(), 1);
        assert_eq!(t[0].speaker, 3);
    }

    #[test]
    fn pieces_get_the_speaker_who_talked_most() {
        let turns = parse_turns(SAMPLE);
        // Inside speaker 0's first turn; across the 0/1 handover (mostly 1);
        // inside the overlap of turns 1 and 2 (3.44-6.0 vs 5.8-9.12): 300 ms
        // against 200 ms.
        let who = merge(&[(500, 2500), (3000, 5000), (5700, 6000)], &turns);
        assert_eq!(who, vec![Some(0), Some(1), Some(1)]);
    }

    #[test]
    fn a_tie_goes_to_the_lower_number() {
        let turns = vec![
            Turn {
                start: 0.0,
                end: 2.0,
                speaker: 1,
            },
            Turn {
                start: 2.0,
                end: 4.0,
                speaker: 0,
            },
        ];
        assert_eq!(merge(&[(1000, 3000)], &turns), vec![Some(0)]);
    }

    #[test]
    fn a_piece_in_a_gap_or_after_the_last_turn_has_no_speaker() {
        let turns = parse_turns(SAMPLE);
        // 3.2 to 3.44 is a gap; 20 s is past the end; zero length in a gap.
        let who = merge(
            &[(3210, 3430), (20_000, 21_000), (3300, 3300), (4000, 4000)],
            &turns,
        );
        assert_eq!(who, vec![None, None, None, Some(1)]);
    }

    #[test]
    fn a_turn_with_no_transcript_and_no_turns_at_all_are_both_fine() {
        // Turns nobody transcribed change nothing; no pieces, no labels.
        assert!(merge(&[], &parse_turns(SAMPLE)).is_empty());
        assert_eq!(merge(&[(0, 1000)], &[]), vec![None]);
    }

    #[test]
    fn labels_go_on_matching_note_lines_and_nothing_else() {
        let pieces = vec![
            Piece {
                line: "10:00:01 hello there".into(),
                start: 0,
                end: 1000,
            },
            Piece {
                line: "10:00:09 no turn here".into(),
                start: 50_000,
                end: 51_000,
            },
            Piece {
                line: "10:00:12 and me".into(),
                start: 9600,
                end: 11_000,
            },
        ];
        let who = vec![Some(0), None, Some(1)];
        let notes = "# earlier line\n10:00:01 hello there\n10:00:09 no turn here\nnot a caption\n10:00:12 and me\n";
        let (out, lines, speakers) = label_notes(notes, &pieces, &who);
        assert_eq!(
            out,
            "# earlier line\n10:00:01 Speaker 1: hello there\n10:00:09 no turn here\nnot a caption\n10:00:12 Speaker 2: and me\n"
        );
        assert_eq!((lines, speakers), (2, 2));
    }

    #[test]
    fn a_label_is_renamed_in_one_notes_file_only() {
        let d = tmp("rename");
        let (a, b) = (d.join("a.txt"), d.join("b.txt"));
        let text = "10:00:01 Speaker 1: hi\n10:00:05 Speaker 2: hello\n10:00:07 Speaker 1: ok\nSpeaker 1: stray\n";
        std::fs::write(&a, text).unwrap();
        std::fs::write(&b, text).unwrap();
        assert_eq!(rename_in(&a, 1, " Priya ").unwrap(), 2);
        assert_eq!(
            std::fs::read_to_string(&a).unwrap(),
            "10:00:01 Priya: hi\n10:00:05 Speaker 2: hello\n10:00:07 Priya: ok\nSpeaker 1: stray\n"
        );
        assert_eq!(std::fs::read_to_string(&b).unwrap(), text);
        assert!(rename_in(&a, 9, "X").is_err());
        assert!(rename_in(&a, 2, "").is_err());
        assert!(rename_in(&a, 2, "two\nlines").is_err());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn recording_never_happens_in_private_mode_or_with_the_switch_off() {
        assert!(recording_allowed(true, false));
        assert!(!recording_allowed(true, true));
        assert!(!recording_allowed(false, false));
        assert!(!recording_allowed(false, true));
    }

    // ---------------------------------------------------- the checksum

    fn fake_pins(model: &[u8]) -> Pins {
        use sha2::{Digest, Sha256};
        let sha: String = Sha256::digest(model)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        Pins {
            zip: Pin {
                url: String::new(),
                name: "z.zip".into(),
                sha: String::new(),
                max_bytes: 1 << 20,
            },
            model: Pin {
                url: String::new(),
                name: "m.gguf".into(),
                sha,
                max_bytes: 1 << 20,
            },
        }
    }

    fn install_fake(root: &Path, pins: &Pins, model: &[u8], script: &str) {
        std::fs::create_dir_all(root.join("bin")).unwrap();
        std::fs::create_dir_all(root.join("model")).unwrap();
        std::fs::write(root.join("model").join(&pins.model.name), model).unwrap();
        std::fs::write(root.join("bin/speech"), script).unwrap();
        #[cfg(unix)]
        std::fs::set_permissions(
            root.join("bin/speech"),
            std::os::unix::fs::PermissionsExt::from_mode(0o755),
        )
        .unwrap();
        write_manifest(root).unwrap();
    }

    #[test]
    fn the_install_check_accepts_good_files_and_refuses_bad_or_cut_short_ones() {
        let d = tmp("verify");
        let pins = fake_pins(b"model-bytes");
        install_fake(&d, &pins, b"model-bytes", "#!/bin/sh\n");
        assert!(installed_in(&d, &pins));
        assert!(verify_install(&d, &pins).is_ok());
        // A wrong model.
        std::fs::write(d.join("model/m.gguf"), b"model-bytez").unwrap();
        assert!(verify_install(&d, &pins).unwrap_err().contains("checksum"));
        // A cut-short model.
        std::fs::write(d.join("model/m.gguf"), b"model-b").unwrap();
        assert!(verify_install(&d, &pins).is_err());
        std::fs::write(d.join("model/m.gguf"), b"model-bytes").unwrap();
        assert!(verify_install(&d, &pins).is_ok());
        // A changed program.
        std::fs::write(d.join("bin/speech"), "#!/bin/sh\necho hi\n").unwrap();
        assert!(verify_install(&d, &pins)
            .unwrap_err()
            .contains("changed since setup"));
        // A missing manifest.
        std::fs::remove_file(d.join(MANIFEST)).unwrap();
        assert!(verify_install(&d, &pins).is_err());
        let _ = std::fs::remove_dir_all(&d);
    }

    // --------------------------------------------- the recording's life

    fn seconds_of_audio(rec: &mut Recording, secs: usize) {
        for _ in 0..secs * 10 {
            rec.frame(&[100i16; 1600]).unwrap();
        }
    }

    fn leftovers(dir: &Path) -> Vec<String> {
        std::fs::read_dir(dir)
            .map(|r| {
                r.filter_map(|e| e.ok())
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default()
    }

    #[test]
    fn the_recording_is_private_and_dropping_it_deletes_everything() {
        let d = tmp("drop");
        let notes = d.join("n.txt");
        let rd = d.join("rec");
        let mut rec = Recording::start(&rd, &notes).unwrap();
        seconds_of_audio(&mut rec, 2);
        assert_eq!(rec.millis(), 2000);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            for p in rec.paths() {
                assert_eq!(
                    std::fs::metadata(&p).unwrap().permissions().mode() & 0o777,
                    0o600
                );
            }
            assert_eq!(
                std::fs::metadata(&rd).unwrap().permissions().mode() & 0o777,
                0o700
            );
        }
        assert_eq!(leftovers(&rd).len(), 3);
        drop(rec);
        assert!(leftovers(&rd).is_empty());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_panic_while_recording_deletes_the_recording() {
        let d = tmp("panic");
        let rd = d.join("rec");
        let r = std::panic::catch_unwind(|| {
            let rec = Recording::start(&rd, Path::new("/x")).unwrap();
            let _keep_alive = &rec;
            panic!("boom");
        });
        assert!(r.is_err());
        assert!(leftovers(&rd).is_empty());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_recording_that_ended_on_its_own_is_left_for_finish_then_swept() {
        let d = tmp("keep");
        let rd = d.join("rec");
        let mut rec = Recording::start(&rd, Path::new("/x")).unwrap();
        seconds_of_audio(&mut rec, 1);
        rec.keep();
        assert_eq!(leftovers(&rd).len(), 3);
        // Nobody is running: the next start's sweep removes it.
        assert_eq!(sweep_stale(&rd, &|_| false), 1);
        assert!(leftovers(&rd).is_empty());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_startup_sweep_removes_leftovers_but_not_a_live_recorders_files() {
        let d = tmp("sweep");
        let rd = d.join("rec");
        std::fs::create_dir_all(rd.join("run-1")).unwrap();
        std::fs::write(rd.join("run-1/x"), b"x").unwrap();
        std::fs::write(rd.join("rOLD-1.wav"), b"audio").unwrap();
        std::fs::write(rd.join("rOLD-1.pieces"), b"{}").unwrap();
        std::fs::write(rd.join("rNOPID-2.wav"), b"audio").unwrap();
        std::fs::write(rd.join("rLIVE-3.wav"), b"audio").unwrap();
        std::fs::write(rd.join("rLIVE-3.pid"), b"4242").unwrap();
        std::fs::write(rd.join("rOLD-1.pid"), b"1111").unwrap();
        assert_eq!(sweep_stale(&rd, &|p| p == 4242), 2);
        let mut left = leftovers(&rd);
        left.sort();
        assert_eq!(left, vec!["rLIVE-3.pid", "rLIVE-3.wav"]);
        // Panic: everything goes at once, live or not.
        assert_eq!(purge_all(&rd), 1);
        assert!(leftovers(&rd).is_empty());
        let _ = std::fs::remove_dir_all(&d);
    }

    // ------------------------------------------------ the child process

    /// A fake `speech`: prints `body` for `diarize`, whatever the arguments.
    #[cfg(unix)]
    fn script(body: &str) -> String {
        format!("#!/bin/sh\n{body}\n")
    }

    #[cfg(unix)]
    fn env_for<'a>(
        root: &'a Path,
        pins: &'a Pins,
        dir: &'a Path,
        private: bool,
        switch_on: bool,
    ) -> Env<'a> {
        Env {
            root,
            pins,
            dir,
            private,
            switch_on,
            limits: Limits {
                timeout: Duration::from_secs(10),
                max_output: 4096,
            },
            alive: &|_| false,
        }
    }

    /// A finished 12 s recording and its notes, as the captions leave them.
    #[cfg(unix)]
    fn a_meeting(d: &Path) -> (PathBuf, PathBuf) {
        let rd = d.join("rec");
        let notes = d.join("n.txt");
        std::fs::write(
            &notes,
            "10:00:02 hello there\n10:00:08 I agree\n10:00:11 deadline friday\n",
        )
        .unwrap();
        let mut rec = Recording::start(&rd, &notes).unwrap();
        seconds_of_audio(&mut rec, 12);
        rec.piece("10:00:02 hello there", 500, 3000);
        rec.piece("10:00:08 I agree", 4000, 5500);
        rec.piece("10:00:11 deadline friday", 9600, 11_500);
        rec.keep();
        (rd, notes)
    }

    #[cfg(unix)]
    #[test]
    fn a_good_run_labels_the_notes_and_deletes_the_recording() {
        let d = tmp("good");
        let pins = fake_pins(b"M");
        let root = d.join("root");
        // The fake also proves how it is called: a clean environment, a
        // temporary HOME, the model as a path, a WAV, no network settings.
        let body = format!(
            "[ \"$1\" = diarize ] || exit 9\ncase \"$HOME\" in */run-*) ;; *) exit 8;; esac\n[ \"$(env | wc -l)\" -le 12 ] || exit 7\ncase \"$2\" in */m.gguf) ;; *) exit 6;; esac\ncase \"$7\" in *.wav) ;; *) exit 5;; esac\n[ -s \"$7\" ] || exit 4\ncat <<'EOF'\n{SAMPLE}EOF"
        );
        install_fake(&root, &pins, b"M", &script(&body));
        let (rd, notes) = a_meeting(&d);
        let out = finish(&env_for(&root, &pins, &rd, false, true), None);
        assert_eq!(
            out,
            Outcome::Labeled {
                speakers: 2,
                lines: 3
            }
        );
        assert_eq!(
            std::fs::read_to_string(&notes).unwrap(),
            "10:00:02 Speaker 1: hello there\n10:00:08 Speaker 2: I agree\n10:00:11 Speaker 2: deadline friday\n"
        );
        assert!(leftovers(&rd).is_empty(), "left: {:?}", leftovers(&rd));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[cfg(unix)]
    fn no_labels_and_no_wav(tag: &str, body: &str, private: bool, switch_on: bool, expect: &str) {
        let d = tmp(tag);
        let pins = fake_pins(b"M");
        let root = d.join("root");
        install_fake(&root, &pins, b"M", &script(body));
        let (rd, notes) = a_meeting(&d);
        let before = std::fs::read_to_string(&notes).unwrap();
        let mut env = env_for(&root, &pins, &rd, private, switch_on);
        env.limits = Limits {
            timeout: Duration::from_millis(600),
            max_output: 2000,
        };
        match finish(&env, None) {
            Outcome::NoLabels(why) => assert!(why.contains(expect), "{tag}: {why}"),
            other => panic!("{tag}: {other:?}"),
        }
        assert!(leftovers(&rd).is_empty(), "{tag} left {:?}", leftovers(&rd));
        let after = std::fs::read_to_string(&notes).unwrap();
        assert!(
            after.starts_with("(Speaker labels were not added: "),
            "{tag}"
        );
        assert!(after.ends_with(&before), "{tag}: the notes text is intact");
        assert_eq!(after.lines().count(), before.lines().count() + 1);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[cfg(unix)]
    #[test]
    fn a_failing_diarizer_still_writes_notes_and_deletes_the_recording() {
        no_labels_and_no_wav("fail", "exit 1", false, true, "failed (exit 1)");
    }

    #[cfg(unix)]
    #[test]
    fn a_diarizer_that_hangs_is_stopped_and_the_recording_deleted() {
        let t = std::time::Instant::now();
        no_labels_and_no_wav("hang", "exec sleep 30", false, true, "took too long");
        assert!(t.elapsed() < Duration::from_secs(8));
    }

    #[cfg(unix)]
    #[test]
    fn a_diarizer_that_prints_too_much_is_stopped_and_the_recording_deleted() {
        no_labels_and_no_wav("flood", "exec yes", false, true, "too much");
    }

    #[cfg(unix)]
    #[test]
    fn output_that_does_not_fit_the_recording_is_not_used() {
        // Turns far past the 12 s that were recorded: the models disagree.
        no_labels_and_no_wav(
            "disagree",
            "printf 'f.wav\\t0.0\\t300.0\\t0\\n'",
            false,
            true,
            "don't fit",
        );
    }

    #[cfg(unix)]
    #[test]
    fn silence_from_the_diarizer_means_no_labels() {
        no_labels_and_no_wav("silent", "exit 0", false, true, "no speakers");
    }

    #[cfg(unix)]
    #[test]
    fn private_mode_refuses_labels_and_still_deletes_the_recording() {
        // The program would succeed; private mode never lets it run.
        let body = format!("cat <<'EOF'\n{SAMPLE}EOF");
        no_labels_and_no_wav("private", &body, true, true, "private mode");
    }

    #[cfg(unix)]
    #[test]
    fn the_switch_being_off_refuses_labels_and_deletes_the_recording() {
        let body = format!("cat <<'EOF'\n{SAMPLE}EOF");
        no_labels_and_no_wav("off", &body, false, false, "switch is off");
    }

    #[cfg(unix)]
    #[test]
    fn a_changed_program_never_runs_and_the_recording_is_deleted() {
        let d = tmp("tamper");
        let pins = fake_pins(b"M");
        let root = d.join("root");
        install_fake(&root, &pins, b"M", &script("echo ran >&2; exit 0"));
        std::fs::write(root.join("bin/speech"), script("touch ran-marker")).unwrap();
        let (rd, _notes) = a_meeting(&d);
        let out = finish(&env_for(&root, &pins, &rd, false, true), None);
        assert!(matches!(out, Outcome::NoLabels(ref w) if w.contains("changed since setup")));
        assert!(!d.join("ran-marker").exists());
        assert!(leftovers(&rd).is_empty());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[cfg(unix)]
    #[test]
    fn a_missing_program_means_no_labels_and_the_recording_is_deleted() {
        let d = tmp("missing");
        let pins = fake_pins(b"M");
        let (rd, notes) = a_meeting(&d);
        let out = finish(&env_for(&d.join("nothing"), &pins, &rd, false, true), None);
        assert!(matches!(out, Outcome::NoLabels(ref w) if w.contains("isn't installed")));
        assert!(leftovers(&rd).is_empty());
        assert!(std::fs::read_to_string(&notes)
            .unwrap()
            .contains("not added"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn finishing_with_nothing_recorded_changes_nothing() {
        let d = tmp("none");
        let pins = fake_pins(b"M");
        let rd = d.join("rec");
        std::fs::create_dir_all(&rd).unwrap();
        std::fs::write(rd.join("rX-1.pieces"), b"{}").unwrap();
        let env = Env {
            root: &d,
            pins: &pins,
            dir: &rd,
            private: false,
            switch_on: true,
            limits: Limits {
                timeout: Duration::from_secs(1),
                max_output: 10,
            },
            alive: &|_| false,
        };
        assert_eq!(finish(&env, None), Outcome::NothingRecorded);
        assert!(leftovers(&rd).is_empty());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[cfg(unix)]
    #[test]
    fn a_crashed_meetings_wav_is_swept_by_the_next_finish() {
        // A stale recording from a crash, then a new meeting finishes: both go.
        let d = tmp("crash");
        let pins = fake_pins(b"M");
        let root = d.join("root");
        let body = format!("cat <<'EOF'\n{SAMPLE}EOF");
        install_fake(&root, &pins, b"M", &script(&body));
        let rd = d.join("rec");
        std::fs::create_dir_all(&rd).unwrap();
        std::fs::write(rd.join("rCRASH-1.wav"), vec![0u8; 100]).unwrap();
        std::fs::write(rd.join("rCRASH-1.pid"), b"1111").unwrap();
        std::thread::sleep(Duration::from_millis(30));
        let (rd, _notes) = a_meeting(&d);
        let out = finish(&env_for(&root, &pins, &rd, false, true), None);
        assert!(matches!(out, Outcome::Labeled { .. }));
        assert!(leftovers(&rd).is_empty(), "left {:?}", leftovers(&rd));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_cut_short_wav_is_sealed_into_a_valid_header() {
        let d = tmp("seal");
        let mut rec = Recording::start(&d.join("rec"), Path::new("/x")).unwrap();
        seconds_of_audio(&mut rec, 1);
        let wav = rec.path("wav");
        // An odd trailing byte, as a crash can leave.
        std::fs::OpenOptions::new()
            .append(true)
            .open(&wav)
            .unwrap()
            .write_all(&[1])
            .unwrap();
        assert!((seal_wav(&wav).unwrap() - 1.0).abs() < 1e-9);
        let bytes = std::fs::read(&wav).unwrap();
        assert_eq!(&bytes[0..4], b"RIFF");
        assert_eq!(
            u32::from_le_bytes(bytes[40..44].try_into().unwrap()),
            32_000
        );
        assert_eq!(u32::from_le_bytes(bytes[4..8].try_into().unwrap()), 32_036);
        drop(rec);
        let _ = std::fs::remove_dir_all(&d);
    }

    // ----------------------------------------------------------- setup

    /// A one-file-at-a-time HTTP server on 127.0.0.1 for setup tests.
    #[cfg(unix)]
    fn serve(files: Vec<(&'static str, Vec<u8>)>, cut: Option<&'static str>) -> String {
        use std::io::{BufRead, BufReader};
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for s in l.incoming().flatten() {
                let mut r = BufReader::new(s.try_clone().unwrap());
                let mut first = String::new();
                let _ = r.read_line(&mut first);
                let path = first.split_whitespace().nth(1).unwrap_or("").to_string();
                let mut w = s;
                match files.iter().find(|(n, _)| path.ends_with(n)) {
                    Some((n, body)) => {
                        let body: &[u8] = if cut == Some(*n) {
                            &body[..body.len() / 2]
                        } else {
                            body
                        };
                        let full = files.iter().find(|(m, _)| m == n).map_or(0, |f| f.1.len());
                        let _ = write!(w, "HTTP/1.1 200 OK\r\nContent-Length: {full}\r\nConnection: close\r\n\r\n");
                        let _ = w.write_all(body);
                    }
                    None => {
                        let _ = write!(w, "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                    }
                }
            }
        });
        format!("http://127.0.0.1:{port}")
    }

    #[cfg(unix)]
    fn make_zip(dir: &Path) -> Vec<u8> {
        let src = dir.join("zipsrc");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(src.join("speech"), "#!/bin/sh\necho fake\n").unwrap();
        std::fs::write(src.join("libspeech.so.4"), b"lib").unwrap();
        std::fs::write(src.join("speech.h"), b"h").unwrap();
        let zip = dir.join("z.zip");
        let ok = Command::new("python3")
            .args(["-I", "-c", "import sys,zipfile,os\nz=zipfile.ZipFile(sys.argv[2],'w')\nfor n in sorted(os.listdir(sys.argv[1])): z.write(os.path.join(sys.argv[1],n),'pkg/'+n)\nz.close()"])
            .arg(&src)
            .arg(&zip)
            .status()
            .unwrap()
            .success();
        assert!(ok);
        std::fs::read(zip).unwrap()
    }

    #[cfg(unix)]
    fn pins_at(base: &str, zip: &[u8], model: &[u8]) -> Pins {
        let mut p = fake_pins(model);
        p.zip.url = format!("{base}/z.zip");
        p.zip.sha = {
            use sha2::{Digest, Sha256};
            Sha256::digest(zip)
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect()
        };
        p.model.url = format!("{base}/m.gguf");
        p
    }

    #[cfg(unix)]
    #[test]
    fn setup_downloads_checks_and_installs_from_a_local_server() {
        let d = tmp("setup");
        let zip = make_zip(&d);
        let base = serve(
            vec![("z.zip", zip.clone()), ("m.gguf", b"model".to_vec())],
            None,
        );
        let pins = pins_at(&base, &zip, b"model");
        let root = d.join("root");
        setup_in(&root, &pins, false).unwrap();
        assert!(installed_in(&root, &pins));
        assert!(root.join("bin/libspeech.so.4").is_file());
        assert!(!root.join("bin/speech.h").exists());
        assert!(verify_install(&root, &pins).is_ok());
        // Nothing but the install is left behind.
        assert!(!std::fs::read_dir(&root)
            .unwrap()
            .filter_map(|e| e.ok())
            .any(|e| e.file_name().to_string_lossy().starts_with(".setup")));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[cfg(unix)]
    #[test]
    fn setup_refuses_a_download_that_does_not_match_its_pin() {
        let d = tmp("setup-bad");
        let zip = make_zip(&d);
        let base = serve(
            vec![("z.zip", zip.clone()), ("m.gguf", b"tampered".to_vec())],
            None,
        );
        let pins = pins_at(&base, &zip, b"model");
        let root = d.join("root");
        let e = setup_in(&root, &pins, false).unwrap_err();
        assert!(e.contains("checksum"), "{e}");
        assert!(!installed_in(&root, &pins));
        // The same for a bad zip.
        let mut p2 = pins_at(&base, &zip, b"tampered");
        p2.zip.sha = "0".repeat(64);
        assert!(setup_in(&root, &p2, false)
            .unwrap_err()
            .contains("checksum"));
        assert!(!root.join("bin").exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[cfg(unix)]
    #[test]
    fn setup_refuses_a_cut_short_download() {
        let d = tmp("setup-cut");
        let zip = make_zip(&d);
        let base = serve(
            vec![("z.zip", zip.clone()), ("m.gguf", b"model-model".to_vec())],
            Some("m.gguf"),
        );
        let pins = pins_at(&base, &zip, b"model-model");
        let root = d.join("root");
        assert!(setup_in(&root, &pins, false).is_err());
        assert!(!installed_in(&root, &pins));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[cfg(unix)]
    #[test]
    fn setup_keeps_an_earlier_install_when_the_new_download_is_bad() {
        let d = tmp("setup-keep");
        let zip = make_zip(&d);
        let base = serve(
            vec![("z.zip", zip.clone()), ("m.gguf", b"model".to_vec())],
            None,
        );
        let pins = pins_at(&base, &zip, b"model");
        let root = d.join("root");
        setup_in(&root, &pins, false).unwrap();
        let mut bad = pins_at(&base, &zip, b"other");
        bad.model.url = format!("{base}/m.gguf");
        assert!(setup_in(&root, &bad, false).is_err());
        assert!(verify_install(&root, &pins).is_ok());
        let _ = std::fs::remove_dir_all(&d);
    }
}
