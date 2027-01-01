//! An optional fast pre-filter in front of the "hey Friday" check
//! (`friday voice wake`). Off until the person sets it up and turns it on.
//!
//! Today every spoken piece the room makes goes to whisper, which costs CPU in
//! a talky room. With the pre-filter on, a small sherpa-onnx keyword spotter
//! listens to the same 100 ms frames and only the pieces it fired on go on to
//! whisper and `wake_phrase`: the spotter can never wake FRIDAY by itself, it
//! only decides which pieces whisper looks at.
//!
//! The spotter runs in its own process (`friday-ctl listen spotter <folder>`,
//! the same program) that loads sherpa-onnx's C library at run time, so
//! nothing here links sherpa, builds against it or downloads anything unless
//! the person runs `friday voice wake setup sherpa`. If it is missing, does
//! not start or keeps crashing, the wake loop carries on exactly as before and
//! says so once.
//!
//! Helper protocol: raw 16 kHz mono s16le on stdin; one line per event on
//! stdout: `ready`, `at <ms>` (audio heard so far, after every read) and
//! `fired <ms> <keyword>`.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{mpsc, Arc, Condvar, Mutex};
use std::time::Duration;

use crate::listen::FRAME;

/// The Features switch (off until turned on).
pub const SWITCH: &str = "wake-prefilter";

/// A crashed spotter is started again this many times, then the wake loop
/// falls back to the plain path.
const MAX_RESTARTS: u32 = 3;
/// How far before a piece's first frame a detection still counts, in ms.
const FIRE_MARGIN_MS: u64 = 500;
/// How long a piece waits for the spotter to have heard up to its end.
const CATCH_UP: Duration = Duration::from_millis(400);
/// Frames that may wait for the spotter (5 s): more means it is stuck.
const BACKLOG: usize = 50;

const RELEASES: &str = "https://github.com/k2-fsa/sherpa-onnx/releases/download";

/// One pinned download: its path under the releases folder and its sha256.
pub struct Pin<'a> {
    pub path: &'a str,
    pub sha: &'a str,
}

/// Everything setup downloads. Models and libraries are never in the repo.
pub struct Pins<'a> {
    /// sherpa-onnx's shared libraries (Apache-2.0), without the TTS parts.
    pub lib: Pin<'a>,
    /// The English keyword-spotting model (about 3.3 M parameters, int8).
    pub model: Pin<'a>,
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub const PINS: Option<Pins<'static>> = Some(Pins {
    lib: Pin {
        path: "v2.0.3/sherpa-onnx-v2.0.3-linux-x64-shared-no-tts.tar.bz2",
        sha: "c16987540bc90cd10bab271023b2dcfb0864892b5af74cb1c9a9c7f1c4efe3af",
    },
    model: Pin {
        path: "kws-models/sherpa-onnx-kws-zipformer-gigaspeech-3.3M-2024-01-01.tar.bz2",
        sha: "f170013b4716e41b62b9bfd809687c207cef798ef9bc6534d524e17af9b6561a",
    },
});
#[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
pub const PINS: Option<Pins<'static>> = None;

/// The phrases, tokenized with the model's own BPE (sherpa-onnx-cli text2token).
const KEYWORDS: &str = "▁HE Y ▁F RI DAY\n▁O K ▁F RI DAY\n▁HI ▁F RI DAY\n▁OKAY ▁F RI DAY\n";

/// The settings the measurements used (docs/USING.md); a person may edit them.
const DEFAULT_CONF: &str =
    "# FRIDAY's wake pre-filter (friday voice wake). Lower threshold fires more.\n\
threshold=0.05\n\
boost=3.0\n\
threads=1\n\
max_active_paths=4\n\
trailing_blanks=1\n";

/// What the helper runs with, from `spotter.conf` beside the model.
#[derive(Debug, PartialEq)]
pub struct Config {
    pub threshold: f32,
    pub boost: f32,
    pub threads: i32,
    pub max_active_paths: i32,
    pub trailing_blanks: i32,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            threshold: 0.05,
            boost: 3.0,
            threads: 1,
            max_active_paths: 4,
            trailing_blanks: 1,
        }
    }
}

pub fn parse_config(text: &str) -> Config {
    let mut c = Config::default();
    for line in text.lines() {
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let v = v.trim();
        match k.trim() {
            "threshold" => c.threshold = v.parse().unwrap_or(c.threshold),
            "boost" => c.boost = v.parse().unwrap_or(c.boost),
            "threads" => c.threads = v.parse().ok().filter(|n| *n > 0).unwrap_or(c.threads),
            "max_active_paths" => {
                c.max_active_paths = v
                    .parse()
                    .ok()
                    .filter(|n| *n > 0)
                    .unwrap_or(c.max_active_paths)
            }
            "trailing_blanks" => {
                c.trailing_blanks = v
                    .parse()
                    .ok()
                    .filter(|n| *n >= 0)
                    .unwrap_or(c.trailing_blanks)
            }
            _ => {}
        }
    }
    c
}

// ---------------------------------------------------------------- install

/// Where the spotter lives: beside the voice folders, under FRIDAY's data.
pub fn dir() -> PathBuf {
    crate::speech::voice_dir()
        .parent()
        .map(|p| p.join("wake"))
        .unwrap_or_else(|| PathBuf::from("wake"))
}

const FILES: [&str; 8] = [
    "lib/libsherpa-onnx-c-api.so",
    "lib/libonnxruntime.so",
    "model/tokens.txt",
    "model/encoder.int8.onnx",
    "model/decoder.int8.onnx",
    "model/joiner.int8.onnx",
    "model/keywords.txt",
    "spotter.conf",
];

pub fn installed_in(root: &Path) -> bool {
    FILES.iter().all(|f| root.join(f).is_file())
}

/// Downloads one pinned file with `curl` and refuses it unless it matches.
/// One line in `friday sent`: the host and the size.
fn fetch(base: &str, pin: &Pin, into: &Path, progress: bool) -> Result<PathBuf, String> {
    let got = fetch_checked(base, pin, into, progress);
    let bytes = std::fs::metadata(into.join(pin.path.rsplit('/').next().unwrap_or(pin.path)))
        .map(|m| m.len())
        .unwrap_or(0);
    crate::sent_log::download(
        base,
        "wake-word",
        bytes,
        got.is_ok(),
        crate::sent_log::SETUP,
    );
    got
}

fn fetch_checked(base: &str, pin: &Pin, into: &Path, progress: bool) -> Result<PathBuf, String> {
    let name = pin.path.rsplit('/').next().unwrap_or(pin.path);
    let dest = into.join(name);
    if progress {
        eprintln!("Downloading {name}");
    }
    let status = Command::new("curl")
        .args(["-fL", "--show-error"])
        .arg(if progress {
            "--progress-bar"
        } else {
            "--silent"
        })
        .arg("-o")
        .arg(&dest)
        .arg(format!("{base}/{}", pin.path))
        .status()
        .map_err(|e| format!("couldn't run curl: {e}"))?;
    if !status.success() {
        let _ = std::fs::remove_file(&dest);
        return Err(format!("couldn't download {name}"));
    }
    verify(&dest, pin.sha)?;
    Ok(dest)
}

/// Removes the file unless its sha256 is `sha`: a bad or cut-short download
/// is never used.
pub fn verify(file: &Path, sha: &str) -> Result<(), String> {
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    if crate::speech::sha256_hex(file).is_ok_and(|got| got == sha) {
        return Ok(());
    }
    let _ = std::fs::remove_file(file);
    Err(format!(
        "{name} doesn't match its checksum; not installing it"
    ))
}

/// The explicit step: downloads the pinned files into `root`, checks each,
/// and only then swaps them in.
pub fn setup_in(root: &Path, base: &str, pins: &Pins, progress: bool) -> Result<(), String> {
    std::fs::create_dir_all(root).map_err(|e| e.to_string())?;
    let work = root.join(format!(".setup-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).map_err(|e| e.to_string())?;
    let result = (|| {
        let (lib_out, model_out) = (work.join("lib-unpacked"), work.join("model-unpacked"));
        for d in [&lib_out, &model_out] {
            std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
        }
        crate::speech::untar(&fetch(base, &pins.lib, &work, progress)?, &lib_out)?;
        crate::speech::untar(&fetch(base, &pins.model, &work, progress)?, &model_out)?;
        let (new_lib, new_model) = (work.join("lib"), work.join("model"));
        crate::speech::copy_files(
            &crate::speech::only_dir(&lib_out)?.join("lib"),
            &new_lib,
            |n| n.starts_with("libsherpa-onnx-c-api.so") || n.starts_with("libonnxruntime.so"),
        )?;
        let top = crate::speech::only_dir(&model_out)?;
        std::fs::create_dir_all(&new_model).map_err(|e| e.to_string())?;
        for part in ["encoder", "decoder", "joiner"] {
            let found = std::fs::read_dir(&top)
                .map_err(|e| e.to_string())?
                .filter_map(|e| e.ok())
                .map(|e| e.path())
                .find(|p| {
                    let n = p.file_name().unwrap_or_default().to_string_lossy();
                    n.starts_with(part) && n.ends_with(".int8.onnx")
                })
                .ok_or_else(|| format!("the model download held no {part}"))?;
            std::fs::copy(found, new_model.join(format!("{part}.int8.onnx")))
                .map_err(|e| e.to_string())?;
        }
        std::fs::copy(top.join("tokens.txt"), new_model.join("tokens.txt"))
            .map_err(|e| format!("the model download held no tokens: {e}"))?;
        std::fs::write(new_model.join("keywords.txt"), KEYWORDS).map_err(|e| e.to_string())?;
        for d in ["lib", "model"] {
            let _ = std::fs::remove_dir_all(root.join(d));
            std::fs::rename(work.join(d), root.join(d)).map_err(|e| e.to_string())?;
        }
        // A person's edits to the settings survive a new setup.
        if !root.join("spotter.conf").is_file() {
            std::fs::write(root.join("spotter.conf"), DEFAULT_CONF).map_err(|e| e.to_string())?;
        }
        if installed_in(root) {
            Ok(())
        } else {
            Err("the downloads were missing a file the spotter needs".to_string())
        }
    })();
    let _ = std::fs::remove_dir_all(&work);
    result
}

/// `friday voice wake setup sherpa`.
pub fn setup() -> Result<(), String> {
    let pins = PINS
        .as_ref()
        .ok_or("the wake pre-filter isn't available on this system yet (Linux x86-64 only)")?;
    setup_in(&dir(), RELEASES, pins, true)
}

// --------------------------------------------------------------- protocol

#[derive(Debug, PartialEq)]
pub enum Event {
    Ready,
    /// Milliseconds of audio the helper has heard.
    At(u64),
    /// A keyword fired, at this many milliseconds of audio.
    Fired(u64),
}

/// One helper line; anything else (garbage, a cut-off number) is nothing.
pub fn parse_line(line: &str) -> Option<Event> {
    let mut w = line.split_whitespace();
    match w.next()? {
        "ready" => Some(Event::Ready),
        "at" => w.next()?.parse().ok().map(Event::At),
        "fired" => w.next()?.parse().ok().map(Event::Fired),
        _ => None,
    }
}

/// Cuts a byte stream into whole lines: a line is only handed out once its
/// newline has arrived, so a read that stops mid-line never gives half an event.
#[derive(Default)]
pub struct LineBuf(Vec<u8>);

impl LineBuf {
    pub fn push(&mut self, bytes: &[u8]) -> Vec<String> {
        self.0.extend_from_slice(bytes);
        let mut out = Vec::new();
        while let Some(i) = self.0.iter().position(|&b| b == b'\n') {
            let line: Vec<u8> = self.0.drain(..=i).collect();
            out.push(String::from_utf8_lossy(&line[..i]).into_owned());
        }
        out
    }
}

// ------------------------------------------------------------------- gate

/// Why the spotter can't be used right now.
#[derive(Debug)]
pub struct SpotErr {
    /// A start that never worked: no use trying again.
    pub fatal: bool,
    pub why: String,
}

/// What the gate needs from a spotter (a helper process; a fake in tests).
pub trait Spotter {
    /// One 100 ms frame of what the microphone hears.
    fn feed(&mut self, frame: &[i16]) -> Result<(), SpotErr>;
    /// Whether it fired between these two points in the audio fed to it
    /// (milliseconds), once it has heard up to the second one.
    fn fired_between(&mut self, from_ms: u64, to_ms: u64) -> Result<bool, SpotErr>;
}

/// Decides which spoken pieces go on to whisper.
pub struct Gate<S: Spotter> {
    start: Box<dyn FnMut() -> Result<S, String>>,
    spotter: Option<S>,
    /// Frames fed to the current spotter.
    fed: u64,
    restarts: u32,
    failed: bool,
    notice: Option<String>,
}

impl<S: Spotter> Gate<S> {
    /// Starts the spotter; if it can't be started the gate is open (every
    /// piece goes to whisper) and says so once.
    pub fn new(mut start: impl FnMut() -> Result<S, String> + 'static) -> Self {
        let first = start();
        let mut g = Gate {
            start: Box::new(start),
            spotter: None,
            fed: 0,
            restarts: 0,
            failed: false,
            notice: None,
        };
        match first {
            Ok(s) => g.spotter = Some(s),
            Err(why) => g.give_up(&why),
        }
        g
    }

    pub fn push(&mut self, frame: &[i16]) {
        let Some(s) = self.spotter.as_mut() else {
            return;
        };
        match s.feed(frame) {
            Ok(()) => self.fed += 1,
            Err(e) => self.lose(e),
        }
    }

    /// Whether a piece of this many samples (it ends now) goes on to whisper.
    /// Always yes when the spotter isn't working: that is today's path.
    pub fn allow(&mut self, piece_samples: usize) -> bool {
        let Some(s) = self.spotter.as_mut() else {
            return true;
        };
        let frames = (piece_samples / FRAME) as u64;
        // Part of the piece was never heard by this spotter (it was just
        // started again): don't guess.
        if frames > self.fed {
            return true;
        }
        let to = self.fed * 100;
        let from = (self.fed - frames) * 100;
        match s.fired_between(from.saturating_sub(FIRE_MARGIN_MS), to) {
            Ok(fired) => fired,
            Err(e) => {
                self.lose(e);
                true
            }
        }
    }

    /// The one-time "it stopped" message, once.
    pub fn take_notice(&mut self) -> Option<String> {
        self.notice.take()
    }

    fn lose(&mut self, e: SpotErr) {
        self.spotter = None;
        if e.fatal {
            return self.give_up(&e.why);
        }
        while self.restarts < MAX_RESTARTS {
            self.restarts += 1;
            if let Ok(s) = (self.start)() {
                self.spotter = Some(s);
                self.fed = 0;
                return;
            }
        }
        self.give_up(&e.why);
    }

    fn give_up(&mut self, why: &str) {
        self.spotter = None;
        self.failed = true;
        self.notice = Some(format!(
            "The wake pre-filter isn't working ({why}); listening for \"Hey Friday\" the usual way."
        ));
    }
}

/// The wake loop's question for a finished piece: should whisper hear it?
/// Only with the pre-filter working, and no conversation going (then every
/// piece is wanted), does a piece the spotter didn't fire on stop here.
pub fn send_to_whisper<S: Spotter>(
    gate: &mut Option<Gate<S>>,
    conversing: bool,
    piece_samples: usize,
) -> bool {
    match gate {
        Some(g) if !conversing => g.allow(piece_samples),
        _ => true,
    }
}

// ----------------------------------------------------------- helper process

#[derive(Default)]
struct Shared {
    acked: u64,
    fired: Vec<u64>,
    ready: bool,
    dead: bool,
}

type Link = Arc<(Mutex<Shared>, Condvar)>;

fn lock(link: &Link) -> std::sync::MutexGuard<'_, Shared> {
    link.0.lock().unwrap_or_else(|e| e.into_inner())
}

/// A helper that is gone: one that never said `ready` never worked.
fn gone(s: &Shared) -> SpotErr {
    SpotErr {
        fatal: !s.ready,
        why: if s.ready {
            "the spotter stopped".into()
        } else {
            "the spotter didn't start".into()
        },
    }
}

/// The running helper process, as the gate sees it.
pub struct Helper {
    tx: mpsc::SyncSender<Vec<u8>>,
    link: Link,
    child: std::process::Child,
    pidfile: PathBuf,
    /// How long a piece waits for the spotter to catch up.
    pub catch_up: Duration,
}

impl Helper {
    /// Starts `cmd` (stdin and stdout are taken over) and notes its pid in
    /// `pidfile` for `friday voice wake status`.
    pub fn spawn(mut cmd: Command, pidfile: PathBuf) -> Result<Helper, String> {
        let mut child = cmd
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("couldn't start it: {e}"))?;
        let (mut stdin, mut stdout) = match (child.stdin.take(), child.stdout.take()) {
            (Some(i), Some(o)) => (i, o),
            _ => {
                let _ = child.kill();
                return Err("couldn't reach it".into());
            }
        };
        let link: Link = Arc::default();
        let reader = link.clone();
        std::thread::spawn(move || {
            let (mut buf, mut lines) = ([0u8; 1024], LineBuf::default());
            while let Ok(n) = stdout.read(&mut buf) {
                if n == 0 {
                    break;
                }
                let mut s = lock(&reader);
                for line in lines.push(&buf[..n]) {
                    match parse_line(&line) {
                        Some(Event::Ready) => s.ready = true,
                        Some(Event::At(ms)) => s.acked = s.acked.max(ms),
                        Some(Event::Fired(ms)) => {
                            s.fired.push(ms);
                            let keep = s.fired.len().saturating_sub(64);
                            s.fired.drain(..keep);
                        }
                        None => {}
                    }
                }
                reader.1.notify_all();
            }
            lock(&reader).dead = true;
            reader.1.notify_all();
        });
        let (tx, rx) = mpsc::sync_channel::<Vec<u8>>(BACKLOG);
        std::thread::spawn(move || {
            while let Ok(bytes) = rx.recv() {
                if stdin.write_all(&bytes).is_err() {
                    break;
                }
            }
        });
        let _ = std::fs::write(&pidfile, child.id().to_string());
        Ok(Helper {
            tx,
            link,
            child,
            pidfile,
            catch_up: CATCH_UP,
        })
    }

    fn dead(&self) -> Option<SpotErr> {
        let s = lock(&self.link);
        s.dead.then(|| gone(&s))
    }
}

impl Spotter for Helper {
    fn feed(&mut self, frame: &[i16]) -> Result<(), SpotErr> {
        if let Some(e) = self.dead() {
            return Err(e);
        }
        let bytes: Vec<u8> = frame.iter().flat_map(|s| s.to_le_bytes()).collect();
        match self.tx.try_send(bytes) {
            Ok(()) => Ok(()),
            Err(mpsc::TrySendError::Full(_)) => Err(SpotErr {
                fatal: false,
                why: "the spotter fell behind".into(),
            }),
            Err(mpsc::TrySendError::Disconnected(_)) => Err(self.dead().unwrap_or(SpotErr {
                fatal: false,
                why: "the spotter stopped".into(),
            })),
        }
    }

    fn fired_between(&mut self, from_ms: u64, to_ms: u64) -> Result<bool, SpotErr> {
        let (m, cv) = &*self.link;
        let guard = m.lock().unwrap_or_else(|e| e.into_inner());
        let (mut s, _) = cv
            .wait_timeout_while(guard, self.catch_up, |s| s.acked < to_ms && !s.dead)
            .unwrap_or_else(|e| e.into_inner());
        if s.dead {
            return Err(gone(&s));
        }
        if s.acked < to_ms {
            // Still loading: unknown, so let whisper decide. Loaded and still
            // behind: stuck.
            return if s.ready {
                Err(SpotErr {
                    fatal: false,
                    why: "the spotter fell behind".into(),
                })
            } else {
                Ok(true)
            };
        }
        s.fired.retain(|&ms| ms >= from_ms);
        Ok(s.fired.iter().any(|&ms| ms <= to_ms))
    }
}

impl Drop for Helper {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_file(&self.pidfile);
    }
}

fn pid_file() -> PathBuf {
    crate::runtime_dir().join("friday-wake-spotter.pid")
}

/// The gate with the real helper (this same program, `listen spotter`).
pub fn real_gate() -> Gate<Helper> {
    Gate::new(|| {
        let root = dir();
        if PINS.is_none() {
            return Err("not on this system yet".into());
        }
        if !installed_in(&root) {
            return Err("it isn't installed: friday voice wake setup sherpa".into());
        }
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let mut cmd = Command::new(exe);
        cmd.args(["listen", "spotter"]).arg(&root);
        Helper::spawn(cmd, pid_file())
    })
}

// ------------------------------------------------------------------ status

/// The helper's average CPU since it started, in percent of one core, from
/// its `/proc/<pid>/stat` line.
pub fn cpu_percent(stat: &str, uptime_secs: f64, ticks_per_sec: f64) -> Option<f64> {
    let rest = stat.rsplit_once(')')?.1;
    let f: Vec<&str> = rest.split_whitespace().collect();
    let num = |i: usize| f.get(i)?.parse::<f64>().ok();
    let used = (num(11)? + num(12)?) / ticks_per_sec;
    let alive = uptime_secs - num(19)? / ticks_per_sec;
    (alive > 0.0).then_some(100.0 * used / alive)
}

#[cfg(target_os = "linux")]
fn helper_cpu() -> Option<f64> {
    let pid: u32 = std::fs::read_to_string(pid_file())
        .ok()?
        .trim()
        .parse()
        .ok()?;
    let cmd = std::fs::read(format!("/proc/{pid}/cmdline")).ok()?;
    if !String::from_utf8_lossy(&cmd).contains("spotter") {
        return None;
    }
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let up: f64 = std::fs::read_to_string("/proc/uptime")
        .ok()?
        .split_whitespace()
        .next()?
        .parse()
        .ok()?;
    // SAFETY: sysconf only reads a constant.
    let tick = unsafe { libc::sysconf(libc::_SC_CLK_TCK) } as f64;
    cpu_percent(&stat, up, tick)
}

#[cfg(not(target_os = "linux"))]
fn helper_cpu() -> Option<f64> {
    None
}

pub fn format_status(installed: bool, on: bool, cpu: Option<f64>) -> String {
    let mut out = format!(
        "Wake pre-filter: {}\n",
        if on {
            "on"
        } else {
            "off (friday voice wake on)"
        }
    );
    out += &if installed {
        "  Installed: yes (sherpa-onnx keyword spotter)\n".to_string()
    } else {
        "  Installed: no (friday voice wake setup sherpa); until then the wake word works as before\n"
            .to_string()
    };
    out += &match cpu {
        Some(c) => format!("  Helper: running, {c:.1}% of one core on average since it started\n"),
        None => "  Helper: not running\n".to_string(),
    };
    out
}

pub fn status() -> String {
    format_status(
        installed_in(&dir()),
        crate::features::opt_in_on(SWITCH),
        helper_cpu(),
    )
}

// ------------------------------------------------- the helper's own program

/// `friday-ctl listen spotter <folder>`: reads PCM on stdin, prints events.
#[cfg(unix)]
pub fn run_helper(root: &Path) -> u8 {
    let mut out = std::io::stdout().lock();
    run_helper_io(root, &mut std::io::stdin().lock(), &mut out)
}

#[cfg(not(unix))]
pub fn run_helper(_root: &Path) -> u8 {
    eprintln!("friday-ctl: the wake pre-filter isn't on Windows yet");
    1
}

#[cfg(unix)]
pub fn run_helper_io(root: &Path, input: &mut dyn Read, out: &mut dyn Write) -> u8 {
    #[cfg(target_os = "linux")]
    // SAFETY: asks the kernel to end this process when FRIDAY's does.
    unsafe {
        libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM);
    }
    match ffi::run(root, input, out) {
        Ok(()) => 0,
        Err(e) => {
            let _ = writeln!(out, "error {e}");
            let _ = out.flush();
            1
        }
    }
}

#[cfg(unix)]
mod ffi {
    //! sherpa-onnx's C API (v2.0.3, c-api.h), loaded at run time.
    use super::{parse_config, Config};
    use crate::listen::RATE;
    use std::ffi::{c_char, c_int, c_void, CStr, CString};
    use std::io::{Read, Write};
    use std::path::Path;

    #[repr(C)]
    struct Transducer {
        encoder: *const c_char,
        decoder: *const c_char,
        joiner: *const c_char,
    }
    #[repr(C)]
    struct Paraformer {
        encoder: *const c_char,
        decoder: *const c_char,
    }
    #[repr(C)]
    struct OneModel {
        model: *const c_char,
    }
    #[repr(C)]
    struct ModelConfig {
        transducer: Transducer,
        paraformer: Paraformer,
        zipformer2_ctc: OneModel,
        tokens: *const c_char,
        num_threads: i32,
        provider: *const c_char,
        debug: i32,
        model_type: *const c_char,
        modeling_unit: *const c_char,
        bpe_vocab: *const c_char,
        tokens_buf: *const c_char,
        tokens_buf_size: i32,
        nemo_ctc: OneModel,
        t_one_ctc: OneModel,
    }
    #[repr(C)]
    struct FeatConfig {
        sample_rate: i32,
        feature_dim: i32,
    }
    #[repr(C)]
    struct KwsConfig {
        feat_config: FeatConfig,
        model_config: ModelConfig,
        max_active_paths: i32,
        num_trailing_blanks: i32,
        keywords_score: f32,
        keywords_threshold: f32,
        keywords_file: *const c_char,
        keywords_buf: *const c_char,
        keywords_buf_size: i32,
    }
    /// Only the first field of the result is read.
    #[repr(C)]
    struct KwsResult {
        keyword: *const c_char,
    }

    struct Lib(*mut c_void);

    impl Lib {
        fn open(path: &Path) -> Result<Lib, String> {
            let c = CString::new(path.to_string_lossy().as_bytes()).map_err(|e| e.to_string())?;
            // SAFETY: a plain dlopen of a path we built.
            let h = unsafe { libc::dlopen(c.as_ptr(), libc::RTLD_NOW | libc::RTLD_GLOBAL) };
            if h.is_null() {
                return Err(format!("couldn't load {}", path.display()));
            }
            Ok(Lib(h))
        }

        /// # Safety
        /// `T` must be the function pointer type of the symbol.
        unsafe fn sym<T: Copy>(&self, name: &str) -> Result<T, String> {
            let c = CString::new(name).map_err(|e| e.to_string())?;
            let p = libc::dlsym(self.0, c.as_ptr());
            if p.is_null() {
                return Err(format!("the library has no {name}"));
            }
            Ok(std::mem::transmute_copy::<*mut c_void, T>(&p))
        }
    }

    type Create = unsafe extern "C" fn(*const KwsConfig) -> *const c_void;
    type Stream = unsafe extern "C" fn(*const c_void) -> *const c_void;
    type Accept = unsafe extern "C" fn(*const c_void, c_int, *const f32, c_int);
    type Ready = unsafe extern "C" fn(*const c_void, *const c_void) -> c_int;
    type Step = unsafe extern "C" fn(*const c_void, *const c_void);
    type Get = unsafe extern "C" fn(*const c_void, *const c_void) -> *const KwsResult;
    type Free = unsafe extern "C" fn(*const KwsResult);

    pub fn run(root: &Path, input: &mut dyn Read, out: &mut dyn Write) -> Result<(), String> {
        let conf =
            parse_config(&std::fs::read_to_string(root.join("spotter.conf")).unwrap_or_default());
        let model = root.join("model");
        let path = |n: &str| -> Result<CString, String> {
            CString::new(model.join(n).to_string_lossy().as_bytes()).map_err(|e| e.to_string())
        };
        let (enc, dec, join, tok, kw) = (
            path("encoder.int8.onnx")?,
            path("decoder.int8.onnx")?,
            path("joiner.int8.onnx")?,
            path("tokens.txt")?,
            path("keywords.txt")?,
        );
        let cpu = CString::new("cpu").map_err(|e| e.to_string())?;
        // The runtime first, by path, so the C API finds it whatever the
        // loader's search path is.
        let _ort = Lib::open(&root.join("lib/libonnxruntime.so"))?;
        let lib = Lib::open(&root.join("lib/libsherpa-onnx-c-api.so"))?;
        // SAFETY: the types above are the signatures in c-api.h (v2.0.3), the
        // config is zeroed (null pointers, zeros) then filled, and every
        // string outlives the calls that read it.
        unsafe {
            let create: Create = lib.sym("SherpaOnnxCreateKeywordSpotter")?;
            let new_stream: Stream = lib.sym("SherpaOnnxCreateKeywordStream")?;
            let accept: Accept = lib.sym("SherpaOnnxOnlineStreamAcceptWaveform")?;
            let ready: Ready = lib.sym("SherpaOnnxIsKeywordStreamReady")?;
            let decode: Step = lib.sym("SherpaOnnxDecodeKeywordStream")?;
            let reset: Step = lib.sym("SherpaOnnxResetKeywordStream")?;
            let result: Get = lib.sym("SherpaOnnxGetKeywordResult")?;
            let free: Free = lib.sym("SherpaOnnxDestroyKeywordResult")?;

            let Config {
                threshold,
                boost,
                threads,
                max_active_paths,
                trailing_blanks,
            } = conf;
            let mut cfg: KwsConfig = std::mem::zeroed();
            cfg.feat_config = FeatConfig {
                sample_rate: RATE as i32,
                feature_dim: 80,
            };
            cfg.model_config.transducer = Transducer {
                encoder: enc.as_ptr(),
                decoder: dec.as_ptr(),
                joiner: join.as_ptr(),
            };
            cfg.model_config.tokens = tok.as_ptr();
            cfg.model_config.num_threads = threads;
            cfg.model_config.provider = cpu.as_ptr();
            cfg.max_active_paths = max_active_paths;
            cfg.num_trailing_blanks = trailing_blanks;
            cfg.keywords_score = boost;
            cfg.keywords_threshold = threshold;
            cfg.keywords_file = kw.as_ptr();
            let spotter = create(&cfg);
            if spotter.is_null() {
                return Err("the model didn't load".into());
            }
            let stream = new_stream(spotter);
            if stream.is_null() {
                return Err("couldn't open a stream".into());
            }
            let io = |e: std::io::Error| e.to_string();
            writeln!(out, "ready").map_err(io)?;
            out.flush().map_err(io)?;

            let (mut buf, mut odd, mut heard) = (vec![0u8; 3200], None::<u8>, 0u64);
            loop {
                let n = match input.read(&mut buf) {
                    Ok(0) => return Ok(()),
                    Ok(n) => n,
                    Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                    Err(e) => return Err(e.to_string()),
                };
                let mut bytes: Vec<u8> = odd.take().into_iter().collect();
                bytes.extend_from_slice(&buf[..n]);
                if bytes.len() % 2 == 1 {
                    odd = bytes.pop();
                }
                let samples: Vec<f32> = bytes
                    .chunks_exact(2)
                    .map(|b| i16::from_le_bytes([b[0], b[1]]) as f32 / 32768.0)
                    .collect();
                heard += samples.len() as u64;
                accept(
                    stream,
                    RATE as c_int,
                    samples.as_ptr(),
                    samples.len() as c_int,
                );
                while ready(spotter, stream) != 0 {
                    decode(spotter, stream);
                    let r = result(spotter, stream);
                    if r.is_null() {
                        continue;
                    }
                    let kw = (*r).keyword;
                    if !kw.is_null() && *kw != 0 {
                        let text = CStr::from_ptr(kw)
                            .to_string_lossy()
                            .replace(['\n', '\r'], " ");
                        writeln!(out, "fired {} {text}", heard * 1000 / RATE as u64).map_err(io)?;
                        reset(spotter, stream);
                    }
                    free(r);
                }
                writeln!(out, "at {}", heard * 1000 / RATE as u64).map_err(io)?;
                out.flush().map_err(io)?;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    fn frame() -> Vec<i16> {
        vec![0; FRAME]
    }

    /// A spotter the test scripts: when it fires, when it dies.
    #[derive(Default)]
    struct Fake {
        fired_ms: Vec<u64>,
        die_after: Option<u64>,
        fed: u64,
        err_on_check: bool,
    }

    struct Starts {
        made: u32,
        script: Vec<Result<Fake, String>>,
    }

    /// Each start takes the next scripted spotter (a plain one when the script is empty).
    fn gate(script: Vec<Result<Fake, String>>) -> (Gate<Fake>, Rc<RefCell<Starts>>) {
        let st = Rc::new(RefCell::new(Starts { made: 0, script }));
        let s2 = st.clone();
        let g = Gate::new(move || {
            let mut s = s2.borrow_mut();
            s.made += 1;
            if s.script.is_empty() {
                Ok(Fake::default())
            } else {
                s.script.remove(0)
            }
        });
        (g, st)
    }

    impl Spotter for Fake {
        fn feed(&mut self, _: &[i16]) -> Result<(), SpotErr> {
            self.fed += 1;
            if self.die_after.is_some_and(|n| self.fed > n) {
                return Err(SpotErr {
                    fatal: false,
                    why: "it died".into(),
                });
            }
            Ok(())
        }
        fn fired_between(&mut self, from: u64, to: u64) -> Result<bool, SpotErr> {
            if self.err_on_check {
                return Err(SpotErr {
                    fatal: false,
                    why: "stuck".into(),
                });
            }
            Ok(self.fired_ms.iter().any(|&m| m >= from && m <= to))
        }
    }

    fn feed_n(g: &mut Gate<Fake>, n: usize) {
        for _ in 0..n {
            g.push(&frame());
        }
    }

    /// The wake loop's whisper step: counts the pieces whisper would hear.
    fn whisper_calls(
        g: &mut Option<Gate<Fake>>,
        conversing: bool,
        pieces: &[usize],
        whisper: &mut u32,
    ) {
        for &p in pieces {
            if send_to_whisper(g, conversing, p) {
                *whisper += 1;
            }
        }
    }

    #[test]
    fn only_a_piece_the_spotter_fired_on_goes_to_whisper() {
        let (mut g, _) = gate(vec![Ok(Fake {
            // 3.0 s into the audio: inside the second piece below.
            fired_ms: vec![3000],
            ..Fake::default()
        })]);
        feed_n(&mut g, 20);
        let mut gate = Some(g);
        let mut whisper = 0;
        // A 1 s piece that ended at 2 s (nothing fired) is dropped...
        // (the gate sits at 2 s: piece covers 1.0 to 2.0 s)
        whisper_calls(&mut gate, false, &[10 * FRAME], &mut whisper);
        assert_eq!(whisper, 0);
        feed_n(gate.as_mut().unwrap(), 20);
        // ...and one that ended at 4 s, covering the 3.0 s detection, goes on.
        whisper_calls(&mut gate, false, &[15 * FRAME], &mut whisper);
        assert_eq!(whisper, 1);
        assert!(gate.as_mut().unwrap().take_notice().is_none());
    }

    #[test]
    fn a_detection_a_little_before_the_piece_still_counts() {
        let (mut g, _) = gate(vec![Ok(Fake {
            fired_ms: vec![1700],
            ..Fake::default()
        })]);
        feed_n(&mut g, 30);
        let mut gate = Some(g);
        let mut whisper = 0;
        // The piece covers 2.0 to 3.0 s; 1.7 s is inside the 0.5 s margin.
        whisper_calls(&mut gate, false, &[10 * FRAME], &mut whisper);
        assert_eq!(whisper, 1);
    }

    #[test]
    fn with_the_pre_filter_off_or_in_a_conversation_whisper_hears_everything() {
        let mut whisper = 0;
        let mut none: Option<Gate<Fake>> = None;
        whisper_calls(&mut none, false, &[10 * FRAME; 3], &mut whisper);
        assert_eq!(whisper, 3);
        let (mut g, _) = gate(vec![]);
        feed_n(&mut g, 20);
        let mut gate = Some(g);
        whisper_calls(&mut gate, true, &[10 * FRAME; 3], &mut whisper);
        assert_eq!(whisper, 6);
        // Not in a conversation, the same silent spotter holds them back.
        whisper_calls(&mut gate, false, &[10 * FRAME; 3], &mut whisper);
        assert_eq!(whisper, 6);
    }

    #[test]
    fn a_spotter_that_never_starts_leaves_the_plain_path_and_says_so_once() {
        let (g, st) = gate(vec![Err("it isn't installed".into())]);
        let mut gate = Some(g);
        let g = gate.as_mut().unwrap();
        let notice = g.take_notice().unwrap();
        assert!(notice.contains("it isn't installed") && notice.contains("the usual way"));
        assert!(g.take_notice().is_none());
        feed_n(g, 30);
        assert!(g.take_notice().is_none());
        let mut whisper = 0;
        whisper_calls(&mut gate, false, &[10 * FRAME; 4], &mut whisper);
        assert_eq!(whisper, 4);
        // No retries for a start that never worked.
        assert_eq!(st.borrow().made, 1);
    }

    #[test]
    fn a_crash_starts_it_again_and_a_piece_it_missed_goes_to_whisper() {
        let (mut g, st) = gate(vec![
            Ok(Fake {
                die_after: Some(5),
                ..Fake::default()
            }),
            Ok(Fake::default()),
        ]);
        feed_n(&mut g, 6);
        assert_eq!(st.borrow().made, 2);
        assert!(g.take_notice().is_none());
        // The new spotter has heard nothing yet: a 1 s piece is not guessed at.
        assert!(g.allow(10 * FRAME));
        // After it has heard the whole piece and fired on nothing: dropped.
        feed_n(&mut g, 12);
        assert!(!g.allow(10 * FRAME));
    }

    #[test]
    fn after_three_restarts_it_falls_back_and_says_so_once() {
        let dies = || {
            Ok(Fake {
                die_after: Some(0),
                ..Fake::default()
            })
        };
        let (mut g, st) = gate(vec![dies(), dies(), dies(), dies(), dies()]);
        feed_n(&mut g, 10);
        // One start and three restarts, never more.
        assert_eq!(st.borrow().made, 4);
        let n = g.take_notice().unwrap();
        assert!(n.contains("it died"));
        assert!(g.take_notice().is_none());
        feed_n(&mut g, 10);
        assert_eq!(st.borrow().made, 4);
        assert!(g.allow(10 * FRAME));
    }

    #[test]
    fn restarts_that_cannot_start_also_end_in_the_fallback() {
        let (mut g, st) = gate(vec![
            Ok(Fake {
                die_after: Some(0),
                ..Fake::default()
            }),
            Err("a".into()),
            Err("b".into()),
            Err("c".into()),
        ]);
        feed_n(&mut g, 3);
        assert_eq!(st.borrow().made, 4);
        assert!(g.take_notice().is_some());
        assert!(g.allow(10 * FRAME));
    }

    #[test]
    fn a_spotter_that_gets_stuck_lets_that_piece_through() {
        let (mut g, st) = gate(vec![Ok(Fake {
            err_on_check: true,
            ..Fake::default()
        })]);
        feed_n(&mut g, 20);
        assert!(g.allow(10 * FRAME));
        assert_eq!(st.borrow().made, 2);
    }

    #[test]
    fn helper_lines_are_read_and_garbage_is_not() {
        assert_eq!(parse_line("ready"), Some(Event::Ready));
        assert_eq!(parse_line("at 1200"), Some(Event::At(1200)));
        assert_eq!(
            parse_line("fired 3400 HEY FRIDAY"),
            Some(Event::Fired(3400))
        );
        assert_eq!(parse_line("fired HEY"), None);
        assert_eq!(parse_line("at"), None);
        assert_eq!(parse_line("at -5"), None);
        assert_eq!(parse_line("error the model didn't load"), None);
        assert_eq!(parse_line(""), None);
        assert_eq!(parse_line("\u{0}\u{1}garbage"), None);
    }

    #[test]
    fn a_line_cut_in_two_is_only_read_whole() {
        let mut b = LineBuf::default();
        assert!(b.push(b"ready\nat 10").len() == 1);
        assert!(b.push(b"0").is_empty());
        assert_eq!(
            b.push(b"\nfired 5 x\r\nat 2"),
            vec!["at 100", "fired 5 x\r"]
        );
        assert_eq!(parse_line("fired 5 x\r"), Some(Event::Fired(5)));
        // A cut-off line that never ends is never an event.
        assert!(b.push(b"0").is_empty());
        let mut b = LineBuf::default();
        assert!(b.push(&[0xff, 0xfe, b'\n']).len() == 1);
    }

    #[test]
    fn the_settings_come_from_the_file_and_bad_values_keep_the_defaults() {
        assert_eq!(parse_config(""), Config::default());
        assert_eq!(parse_config(DEFAULT_CONF), Config::default());
        let c = parse_config(
            "# x\nthreshold = 0.25\nboost=1.5\nthreads=0\nmax_active_paths=x\nfoo=1\n",
        );
        assert_eq!(c.threshold, 0.25);
        assert_eq!(c.boost, 1.5);
        assert_eq!(c.threads, 1);
        assert_eq!(c.max_active_paths, 4);
    }

    #[test]
    fn the_keywords_are_the_four_phrases() {
        assert_eq!(KEYWORDS.lines().count(), 4);
        assert!(KEYWORDS.lines().all(|l| l.ends_with("▁F RI DAY")));
    }

    #[test]
    fn the_pins_are_full_digests() {
        if let Some(p) = &PINS {
            for pin in [&p.lib, &p.model] {
                assert_eq!(pin.sha.len(), 64);
                assert!(pin.sha.chars().all(|c| c.is_ascii_hexdigit()));
                assert!(pin.path.ends_with(".tar.bz2"));
            }
        }
    }

    #[test]
    fn the_helpers_cpu_is_worked_out_from_its_stat_line() {
        // pid (comm with a space and a paren) state ppid ... utime=300 stime=100 ... starttime=1000
        let stat =
            "123 (friday ctl)) S 1 123 123 0 -1 4194560 100 0 0 0 300 100 0 0 20 0 2 0 1000 5 6";
        // 4 s of CPU over the 100 s since it started (uptime 110 s, started at 10 s).
        let p = cpu_percent(stat, 110.0, 100.0).unwrap();
        assert!((p - 4.0).abs() < 1e-9, "{p}");
        assert_eq!(cpu_percent("garbage", 10.0, 100.0), None);
        assert_eq!(cpu_percent(stat, 5.0, 100.0), None);
    }

    #[test]
    fn the_status_says_what_is_missing() {
        let s = format_status(false, true, None);
        assert!(s.contains("on") && s.contains("Installed: no") && s.contains("not running"));
        let s = format_status(true, false, Some(2.34));
        assert!(s.contains("off (friday voice wake on)") && s.contains("2.3%"));
    }

    // ------------------------------------------------------------ install

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("friday-wake-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn sha(path: &Path) -> String {
        crate::speech::sha256_hex(path).unwrap()
    }

    fn tar(from: &Path, top: &str, out: &Path) {
        let ok = Command::new("tar")
            .arg("cjf")
            .arg(out)
            .arg("-C")
            .arg(from)
            .arg(top)
            .status()
            .unwrap()
            .success();
        assert!(ok);
    }

    /// Two fake archives shaped like the real ones.
    fn fake_downloads(dir: &Path) -> (PathBuf, PathBuf) {
        let lib = dir.join("src/sherpa-fake/lib");
        std::fs::create_dir_all(&lib).unwrap();
        std::fs::write(lib.join("libsherpa-onnx-c-api.so"), b"c-api").unwrap();
        std::fs::write(lib.join("libonnxruntime.so"), b"ort").unwrap();
        std::fs::write(lib.join("libother.so"), b"not wanted").unwrap();
        let m = dir.join("src/kws-fake");
        std::fs::create_dir_all(&m).unwrap();
        for f in [
            "encoder-epoch-12-avg-2-chunk-16-left-64.int8.onnx",
            "encoder-epoch-12-avg-2-chunk-16-left-64.onnx",
            "decoder-epoch-12-avg-2-chunk-16-left-64.int8.onnx",
            "joiner-epoch-12-avg-2-chunk-16-left-64.int8.onnx",
            "tokens.txt",
        ] {
            std::fs::write(m.join(f), f.as_bytes()).unwrap();
        }
        let www = dir.join("www");
        std::fs::create_dir_all(&www).unwrap();
        let (a, b) = (www.join("lib.tar.bz2"), www.join("model.tar.bz2"));
        tar(&dir.join("src"), "sherpa-fake", &a);
        tar(&dir.join("src"), "kws-fake", &b);
        (a, b)
    }

    /// A local file server: serves `www` over HTTP, optionally cutting the body short.
    fn serve(www: PathBuf, cut: bool) -> String {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        std::thread::spawn(move || {
            for mut s in l.incoming().flatten() {
                let mut buf = [0u8; 2048];
                let n = s.read(&mut buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]).into_owned();
                let name = req
                    .split_whitespace()
                    .nth(1)
                    .unwrap_or("/")
                    .rsplit('/')
                    .next()
                    .unwrap()
                    .to_string();
                match std::fs::read(www.join(&name)) {
                    Ok(body) => {
                        let _ = write!(
                            s,
                            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            body.len()
                        );
                        let end = if cut { body.len() / 2 } else { body.len() };
                        let _ = s.write_all(&body[..end]);
                    }
                    Err(_) => {
                        let _ = write!(s, "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                    }
                }
            }
        });
        format!("http://{addr}")
    }

    #[test]
    fn setup_installs_checked_files_and_keeps_a_persons_settings() {
        let d = temp("setup");
        let (lib, model) = fake_downloads(&d);
        let pins = Pins {
            lib: Pin {
                path: "lib.tar.bz2",
                sha: &sha(&lib),
            },
            model: Pin {
                path: "model.tar.bz2",
                sha: &sha(&model),
            },
        };
        let base = serve(d.join("www"), false);
        let root = d.join("data/wake");
        setup_in(&root, &base, &pins, false).unwrap();
        assert!(installed_in(&root));
        // Each download is a line in `friday sent`: the host and the size, no file name.
        let log = std::fs::read_to_string(crate::egress_path()).unwrap();
        let mine = log
            .lines()
            .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
            .any(|v| {
                v["flow"] == "download"
                    && v["provider"] == "wake-word"
                    && v["host"] == "127.0.0.1"
                    && v["switch"] == "setup command"
                    && v["response_bytes"].as_u64().is_some_and(|n| n > 0)
            });
        assert!(mine, "{log}");
        assert!(!log.contains("lib.tar.bz2") && !log.contains("model.tar.bz2"));
        assert!(!root.join("lib/libother.so").exists());
        assert_eq!(
            std::fs::read_to_string(root.join("model/keywords.txt")).unwrap(),
            KEYWORDS
        );
        assert!(
            std::fs::read_to_string(root.join("model/encoder.int8.onnx"))
                .unwrap()
                .contains("encoder")
        );
        assert!(!root.join("model/encoder.onnx").exists());
        // No leftovers from the work folder.
        assert!(std::fs::read_dir(&root).unwrap().all(|e| !e
            .unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with(".setup")));
        std::fs::write(root.join("spotter.conf"), "threshold=0.3\n").unwrap();
        setup_in(&root, &base, &pins, false).unwrap();
        assert_eq!(
            std::fs::read_to_string(root.join("spotter.conf")).unwrap(),
            "threshold=0.3\n"
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn setup_refuses_a_file_that_does_not_match_its_pin() {
        let d = temp("badsha");
        let (lib, model) = fake_downloads(&d);
        let wrong = "0".repeat(64);
        let pins = Pins {
            lib: Pin {
                path: "lib.tar.bz2",
                sha: &sha(&lib),
            },
            model: Pin {
                path: "model.tar.bz2",
                sha: &wrong,
            },
        };
        let base = serve(d.join("www"), false);
        let root = d.join("data/wake");
        let _ = model;
        let e = setup_in(&root, &base, &pins, false).unwrap_err();
        assert!(e.contains("checksum"), "{e}");
        assert!(!installed_in(&root));
        assert!(!root.join("lib").exists() && !root.join("model").exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn setup_refuses_a_cut_short_download() {
        let d = temp("cut");
        let (lib, model) = fake_downloads(&d);
        let pins = Pins {
            lib: Pin {
                path: "lib.tar.bz2",
                sha: &sha(&lib),
            },
            model: Pin {
                path: "model.tar.bz2",
                sha: &sha(&model),
            },
        };
        let base = serve(d.join("www"), true);
        let root = d.join("data/wake");
        assert!(setup_in(&root, &base, &pins, false).is_err());
        assert!(!installed_in(&root));
        // A missing file is an error too, not a pass.
        let pins = Pins {
            lib: Pin {
                path: "nope.tar.bz2",
                sha: &sha(&lib),
            },
            model: Pin {
                path: "model.tar.bz2",
                sha: &sha(&model),
            },
        };
        let base = serve(d.join("www"), false);
        assert!(setup_in(&root, &base, &pins, false).is_err());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn verify_accepts_the_right_file_and_removes_a_wrong_or_truncated_one() {
        let d = temp("verify");
        let f = d.join("a.bin");
        std::fs::write(&f, b"0123456789").unwrap();
        let good = sha(&f);
        assert!(verify(&f, &good).is_ok());
        assert!(f.exists());
        std::fs::write(&f, b"01234").unwrap();
        assert!(verify(&f, &good).unwrap_err().contains("checksum"));
        assert!(!f.exists());
        assert!(verify(&f, &good).is_err());
        let _ = std::fs::remove_dir_all(&d);
    }

    // ------------------------------------------------------ helper process

    #[cfg(unix)]
    #[test]
    fn a_helper_without_the_library_says_so_and_stops() {
        let d = temp("nolib");
        let mut out = Vec::new();
        let code = run_helper_io(&d, &mut std::io::empty(), &mut out);
        assert_eq!(code, 1);
        assert!(String::from_utf8_lossy(&out).starts_with("error "));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[cfg(unix)]
    fn sh(script: &str) -> Command {
        let mut c = Command::new("sh");
        c.args(["-c", script]);
        c
    }

    #[cfg(unix)]
    #[test]
    fn a_helper_process_is_read_through_its_pipes() {
        let d = temp("proc");
        // Says ready, junk, a detection, a cut-off line, then waits for stdin to close.
        let cmd = sh("echo ready; echo junk; echo 'fired 300 HEY'; printf 'at 4'; echo; echo 'at 500'; cat >/dev/null");
        let mut h = Helper::spawn(cmd, d.join("pid")).unwrap();
        h.catch_up = Duration::from_secs(20);
        assert!(d.join("pid").is_file());
        // Caught up to 500 ms: the detection at 300 is inside.
        assert!(h.fired_between(0, 500).unwrap());
        // None between 400 and 500.
        assert!(!h.fired_between(400, 500).unwrap());
        h.feed(&frame()).unwrap();
        drop(h);
        assert!(!d.join("pid").exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[cfg(unix)]
    #[test]
    fn a_helper_that_dies_before_ready_is_fatal_and_after_ready_is_not() {
        let d = temp("die");
        let mut h = Helper::spawn(sh("exit 1"), d.join("pid")).unwrap();
        h.catch_up = Duration::from_secs(20);
        let e = h.fired_between(0, 100).unwrap_err();
        assert!(e.fatal);
        let mut h2 = Helper::spawn(sh("echo ready"), d.join("pid2")).unwrap();
        h2.catch_up = Duration::from_secs(20);
        let e = h2.fired_between(0, 100).unwrap_err();
        assert!(!e.fatal, "{e:?}");
        assert!(h2.feed(&frame()).is_err());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[cfg(unix)]
    #[test]
    fn a_helper_that_never_runs_is_an_error_not_a_panic() {
        let d = temp("nobin");
        let e = Helper::spawn(Command::new("/nonexistent/friday-spotter"), d.join("pid"));
        assert!(e.is_err());
        let _ = std::fs::remove_dir_all(&d);
    }

    /// With a real install and friday-ctl built:
    /// FRIDAY_WAKE_TEST_ROOT=<installed folder> FRIDAY_WAKE_TEST_CTL=<friday-ctl> FRIDAY_WAKE_TEST_WAV=<16 kHz mono wav with "hey Friday">
    /// cargo test -p friday-mobile --lib -- --ignored real_spotter
    #[cfg(unix)]
    #[test]
    #[ignore]
    fn real_spotter_fires_on_a_clip_and_not_on_silence() {
        let root = std::env::var("FRIDAY_WAKE_TEST_ROOT").unwrap();
        let ctl = std::env::var("FRIDAY_WAKE_TEST_CTL").unwrap();
        let wav = std::fs::read(std::env::var("FRIDAY_WAKE_TEST_WAV").unwrap()).unwrap();
        let d = temp("real");
        let mut gate = Gate::new(move || {
            let mut cmd = Command::new(&ctl);
            cmd.args(["listen", "spotter", &root]);
            let mut h = Helper::spawn(cmd, d.join("pid"))?;
            h.catch_up = Duration::from_secs(20);
            Ok(h)
        });
        let samples: Vec<i16> = wav[44..]
            .chunks_exact(2)
            .map(|b| i16::from_le_bytes([b[0], b[1]]))
            .collect();
        let frames = samples.len() / FRAME;
        for f in samples.chunks_exact(FRAME) {
            gate.push(f);
        }
        assert!(gate.take_notice().is_none());
        assert!(
            gate.allow(frames * FRAME),
            "the spotter should fire on the clip"
        );
        for _ in 0..30 {
            gate.push(&frame());
        }
        let again = gate.allow(10 * FRAME);
        assert!(!again, "and not on silence: {:?}", gate.take_notice());
    }
}
