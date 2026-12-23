//! Listening on this computer: live captions for any audio, and an opt-in
//! "hey Friday" wake word. Audio comes from PipeWire (`pw-record`), is cut
//! into spoken pieces by loudness, and each piece is turned into text by
//! whisper.cpp (the same model as `friday voice`). Audio is never stored or
//! sent anywhere (the one exception: with the opt-in `meeting-speakers`
//! switch, `friday meeting` keeps a temporary WAV until the notes are written,
//! see `meeting_speakers`); only the text of a piece leaves this module, and wake-word
//! listening hands on nothing unless a piece starts with "hey Friday".
//! On Windows, `hold` records the microphone while the talk key is held and
//! prints what was said (the tray asks it), with whisper.cpp that `setup`
//! downloads, pinned by sha256.

use std::path::Path;

/// Samples per second.
pub const RATE: usize = 16_000;
/// One frame is 100 ms.
pub const FRAME: usize = RATE / 10;

/// What a piece of speech must never be heard through: lost audio. The frames
/// of a microphone are counted against the clock as they are read
/// (`friday_sensors::gap`), and a piece is judged when it ends: [`Gaps::hit`].
/// `Gaps::default()` watches nothing and never says a piece is spoiled.
#[derive(Clone)]
pub struct Gaps(std::rc::Rc<std::cell::RefCell<Shared>>);

/// What asking a source for its next frame gave.
enum Pull {
    /// A frame, and when it was read (`friday_sensors::gap::clock_secs`).
    Frame(f64, Vec<i16>),
    /// Nothing came in time, the stream ended, or (a hold) the stop was asked.
    Nothing,
}

/// A microphone, or a simulated one. Asked with `Some(t)` it gives a frame that
/// is already buffered at once and otherwise waits for one until the clock
/// reaches `t`; asked with `None` it waits as long as it takes.
type Source = Box<dyn FnMut(Option<f64>) -> Pull>;

/// A source of (clock seconds, frame) pairs that never has to wait.
fn iter_source(mut iter: impl Iterator<Item = (f64, Vec<i16>)> + 'static) -> Source {
    Box::new(move |_| {
        iter.next()
            .map_or(Pull::Nothing, |(t, f)| Pull::Frame(t, f))
    })
}

struct Shared {
    src: Source,
    meter: friday_sensors::gap::GapMeter,
    /// Frames read to settle a verdict but not yet given to the consumer.
    ahead: std::collections::VecDeque<Vec<i16>>,
    /// Frames given to the consumer.
    served: u64,
}

impl Default for Gaps {
    fn default() -> Self {
        Gaps::over(iter_source(std::iter::empty()))
    }
}

/// What a spoiled piece makes FRIDAY say, in the way each path already talks.
pub const MISSED: &str = "I missed part of that.";

/// The exit code of `listen hold`, `record`, `answer` and `barge` when audio went
/// missing (2 is "usage" in `friday-ctl`; 3 to 5 mean no voice, no microphone, a tap).
pub const EXIT_MISSED: u8 = 7;

impl Gaps {
    fn over(src: Source) -> Self {
        Gaps(std::rc::Rc::new(std::cell::RefCell::new(Shared {
            src,
            meter: friday_sensors::gap::GapMeter::new(),
            ahead: Default::default(),
            served: 0,
        })))
    }

    /// Did audio go missing in the piece of `len` samples that has just come
    /// out of the frames given so far (or in the two seconds before it)? A
    /// clean piece is answered at once. When the lag is raised this reads what
    /// is already buffered, then waits at most half a second on the clock for
    /// more, to see whether the reader was only behind: nothing in time, or
    /// the stream ending, counts as a gap, so it never blocks for long. The
    /// frames read are kept for the consumer. Ask it BEFORE a piece is heard
    /// or acted on (hearing takes longer than the wait).
    pub fn hit(&self, len: usize) -> bool {
        let to = self.0.borrow().served * FRAME as u64;
        self.judge(to.saturating_sub((len / FRAME * FRAME) as u64), to)
    }

    /// Everything of a hold, `0..to` samples, without the lookback: nothing
    /// came before it.
    #[cfg(unix)]
    fn judge_to(&self, to: u64) -> bool {
        self.judge_with(0, to, 0.0)
    }

    /// Takes every frame that is already here (read ahead, or waiting in the
    /// source, none waited for) into `out`, each one counted by the meter on
    /// the way: what goes into a recording has passed the detector.
    #[cfg(unix)]
    fn drain_into(&self, out: &mut Vec<i16>) {
        let mut sh = self.0.borrow_mut();
        let Shared {
            src,
            meter,
            ahead,
            served,
        } = &mut *sh;
        while let Some(f) = ahead.pop_front() {
            out.extend(f);
            *served += 1;
        }
        while let Pull::Frame(t, f) = src(Some(0.0)) {
            meter.arrive(t, f.len());
            out.extend(f);
            *served += 1;
        }
    }

    /// `n` more samples (less than a frame) arrived now.
    #[cfg(unix)]
    fn arrive_partial(&self, n: usize) {
        self.0
            .borrow_mut()
            .meter
            .arrive(friday_sensors::gap::clock_secs(), n);
    }

    fn judge(&self, from: u64, to: u64) -> bool {
        self.judge_with(from, to, friday_sensors::gap::PIPE_LOOKBACK_SECS)
    }

    fn judge_with(&self, from: u64, to: u64, lookback: f64) -> bool {
        let mut sh = self.0.borrow_mut();
        let Shared {
            src, meter, ahead, ..
        } = &mut *sh;
        friday_sensors::gap::settle(
            meter,
            from,
            to,
            lookback,
            friday_sensors::gap::clock_secs(),
            |m, deadline| match src(Some(deadline)) {
                Pull::Frame(t, frame) => {
                    m.arrive(t, frame.len());
                    ahead.push_back(frame);
                    true
                }
                Pull::Nothing => false,
            },
        )
    }

    fn next_frame(&self) -> Option<Vec<i16>> {
        let mut sh = self.0.borrow_mut();
        let frame = match sh.ahead.pop_front() {
            Some(f) => f,
            None => {
                let Pull::Frame(t, f) = (sh.src)(None) else {
                    return None;
                };
                sh.meter.arrive(t, f.len());
                f
            }
        };
        sh.served += 1;
        Some(frame)
    }
}

/// The frames of a microphone, watched by their `Gaps`.
struct Watched(Gaps);

impl Iterator for Watched {
    type Item = Vec<i16>;

    fn next(&mut self) -> Option<Vec<i16>> {
        self.0.next_frame()
    }
}

fn watched_at(src: Source) -> (impl Iterator<Item = Vec<i16>>, Gaps) {
    let gaps = Gaps::over(src);
    (Watched(gaps.clone()), gaps)
}

/// Cuts a stream of 100 ms frames into spoken pieces: a piece starts when a
/// frame is clearly louder than the room, keeps a little before it, and ends
/// after a pause or at its maximum length.
pub struct Segmenter {
    floor: f64,
    pre: std::collections::VecDeque<Vec<i16>>,
    piece: Vec<i16>,
    quiet: usize,
    speaking: bool,
    /// Frames of lead-in kept before the piece began.
    lead: usize,
    /// Frames heard while learning the room's noise level.
    heard: usize,
    /// Their levels, until the floor is the middle one.
    calibration: Vec<f64>,
    /// The DC blocker's memory: the last sample in, and out.
    dc: (f64, f64),
    /// The last piece was cut at its maximum length: what follows continues it.
    cut: bool,
    hang: usize,
    max_frames: usize,
}

const PRE_ROLL: usize = 3;
const CALIBRATE: usize = 10;
const MIN_LOUD: f64 = 250.0;
/// A piece shorter than this many frames is noise (a click, a cough).
const MIN_FRAMES: usize = 4;

pub fn rms(frame: &[i16]) -> f64 {
    if frame.is_empty() {
        return 0.0;
    }
    (frame.iter().map(|&s| (s as f64) * (s as f64)).sum::<f64>() / frame.len() as f64).sqrt()
}

impl Segmenter {
    /// `hang`: quiet frames that end a piece; `max_frames`: its longest.
    pub fn new(hang: usize, max_frames: usize) -> Self {
        Segmenter {
            floor: 100.0,
            pre: Default::default(),
            piece: Vec::new(),
            quiet: 0,
            speaking: false,
            lead: 0,
            heard: 0,
            calibration: Vec::new(),
            dc: (0.0, 0.0),
            cut: false,
            hang,
            max_frames,
        }
    }

    /// A segmenter that already knows this room (no calibration second).
    pub fn continuing(&self, hang: usize, max_frames: usize) -> Self {
        Segmenter {
            heard: CALIBRATE,
            floor: self.floor,
            ..Segmenter::new(hang, max_frames)
        }
    }

    /// How loud a frame is, with any steady offset taken out first (a
    /// one-pole high-pass, about 13 Hz). A microphone that has just been
    /// opened starts with a huge decaying offset (this laptop's: full scale,
    /// then down to the noise in a second); without this the first second
    /// taught a floor so high that speech was ignored for seconds.
    fn level(&mut self, frame: &[i16]) -> f64 {
        const R: f64 = 0.995;
        let (mut x1, mut y1) = self.dc;
        let mut sum = 0.0;
        for &s in frame {
            let x = s as f64;
            let y = x - x1 + R * y1;
            x1 = x;
            y1 = y;
            sum += y * y;
        }
        self.dc = (x1, y1);
        if frame.is_empty() {
            0.0
        } else {
            (sum / frame.len() as f64).sqrt()
        }
    }

    /// Feeds one frame; returns a finished piece when one ends.
    pub fn feed(&mut self, frame: &[i16]) -> Option<Vec<i16>> {
        let level = self.level(frame);
        // The first second only teaches the room's level, whatever it is:
        // the middle one of its frames, so one odd frame can't set it.
        if self.heard < CALIBRATE {
            self.calibration.push(level);
            self.heard += 1;
            if self.heard == CALIBRATE {
                let mut seen = std::mem::take(&mut self.calibration);
                seen.sort_by(|a, b| a.total_cmp(b));
                self.floor = seen[seen.len() / 2];
            }
            return None;
        }
        let loud = level > (self.floor * 3.0).max(MIN_LOUD);
        if !self.speaking {
            if !loud {
                // The room's own noise level, slowly followed.
                self.floor = 0.95 * self.floor + 0.05 * level;
                self.pre.push_back(frame.to_vec());
                if self.pre.len() > PRE_ROLL {
                    self.pre.pop_front();
                }
                return None;
            }
            self.speaking = true;
            self.quiet = 0;
            self.lead = self.pre.len();
            self.piece = self.pre.drain(..).flatten().collect();
        }
        self.piece.extend_from_slice(frame);
        self.quiet = if loud { 0 } else { self.quiet + 1 };
        let frames = self.piece.len() / FRAME;
        if self.quiet >= self.hang || frames >= self.max_frames {
            self.speaking = false;
            let piece = std::mem::take(&mut self.piece);
            let speech_frames = frames.saturating_sub(self.quiet + self.lead);
            // The end of a long piece, after a cut, may be short.
            let long_enough = speech_frames >= MIN_FRAMES || self.cut;
            self.cut = self.quiet < self.hang && frames >= self.max_frames;
            return long_enough.then_some(piece);
        }
        None
    }
}

/// 16-bit mono WAV bytes for whisper.
pub fn wav_bytes(samples: &[i16]) -> Vec<u8> {
    let data = (samples.len() * 2) as u32;
    let mut out = Vec::with_capacity(44 + samples.len() * 2);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&1u16.to_le_bytes()); // mono
    out.extend_from_slice(&(RATE as u32).to_le_bytes());
    out.extend_from_slice(&((RATE * 2) as u32).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data.to_le_bytes());
    for s in samples {
        out.extend_from_slice(&s.to_le_bytes());
    }
    out
}

/// The samples of a 16 kHz mono 16-bit WAV (what `wav_bytes` writes and
/// `pw-record` records). The recorder may be stopped before it fixes the sizes
/// in the header, so a data chunk that claims more than the file holds, or
/// nothing, runs to the end of the file.
pub fn wav_samples(bytes: &[u8]) -> Option<Vec<i16>> {
    if bytes.get(..4)? != b"RIFF" || bytes.get(8..12)? != b"WAVE" {
        return None;
    }
    let mut at = 12;
    let mut format_ok = false;
    while at + 8 <= bytes.len() {
        let id = &bytes[at..at + 4];
        let size = u32::from_le_bytes(bytes[at + 4..at + 8].try_into().ok()?) as usize;
        let start = at + 8;
        if id == b"fmt " {
            let f = bytes.get(start..start + 16)?;
            let channels = u16::from_le_bytes([f[2], f[3]]);
            let rate = u32::from_le_bytes([f[4], f[5], f[6], f[7]]);
            let bits = u16::from_le_bytes([f[14], f[15]]);
            format_ok = channels == 1 && rate == RATE as u32 && bits == 16;
        } else if id == b"data" {
            if !format_ok {
                return None;
            }
            let end = if size == 0 || start + size > bytes.len() {
                bytes.len()
            } else {
                start + size
            };
            return Some(
                bytes[start..end]
                    .chunks_exact(2)
                    .map(|b| i16::from_le_bytes([b[0], b[1]]))
                    .collect(),
            );
        }
        at = start + size + (size & 1);
    }
    None
}

/// Whisper's text without its bracketed markers ("[BLANK_AUDIO]", "(music)")
/// and extra spaces.
pub fn clean_text(raw: &str) -> String {
    let mut out = String::new();
    let mut depth = 0;
    for c in raw.chars() {
        match c {
            '[' | '(' => depth += 1,
            ']' | ')' if depth > 0 => depth -= 1,
            _ if depth > 0 => {}
            '\n' | '\t' => out.push(' '),
            c => out.push(c),
        }
    }
    let text = out.split_whitespace().collect::<Vec<_>>().join(" ");
    // On faint noise whisper makes up a lone "you".
    if text.eq_ignore_ascii_case("you") || text.eq_ignore_ascii_case("you.") {
        return String::new();
    }
    text
}

/// Sounds whisper writes out that nobody means to type or ask.
const FILLERS: &[&str] = &["um", "umm", "uh", "uhh", "uhm", "erm", "hmm"];

/// The text without "um" and "uh": "So, um, open it" → "So, open it", and
/// a first word dropped hands its capital on.
pub fn drop_fillers(text: &str) -> String {
    let bare = |w: &str| {
        w.trim_matches(|c: char| !c.is_alphanumeric())
            .to_lowercase()
    };
    let words: Vec<&str> = text.split_whitespace().collect();
    let mut kept: Vec<String> = Vec::new();
    for w in &words {
        if !FILLERS.contains(&bare(w).as_str()) {
            kept.push(w.to_string());
            continue;
        }
        // "I think so, um." keeps its full stop: the filler's end goes to
        // the word before it, in place of a comma there.
        if let (Some(end @ ('.' | '?' | '!')), Some(prev)) = (w.chars().last(), kept.last_mut()) {
            let trimmed = prev.trim_end_matches(',').to_string();
            *prev = format!("{trimmed}{end}");
        }
    }
    let mut out = kept.join(" ");
    if kept.first().map(String::as_str) != words.first().copied() {
        if let Some(c) = out.chars().next() {
            out = c.to_uppercase().chain(out.chars().skip(1)).collect();
        }
    }
    out
}

/// The person's own words for voice (`dictionary` in FRIDAY's config folder):
/// a line `Kubernetes` is a word whisper should know (it is told them up
/// front), a line `cube cuddle => kubectl` fixes what it hears.
#[derive(Debug, Default, PartialEq)]
pub struct Dictionary {
    pub words: Vec<String>,
    pub fixes: Vec<(String, String)>,
}

impl Dictionary {
    pub fn parse(text: &str) -> Self {
        let mut dict = Dictionary::default();
        for line in text.lines().map(str::trim) {
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            match line.split_once("=>") {
                Some((heard, written))
                    if !heard.trim().is_empty() && !written.trim().is_empty() =>
                {
                    dict.fixes
                        .push((heard.trim().to_lowercase(), written.trim().to_string()))
                }
                Some(_) => {}
                None => dict.words.push(line.to_string()),
            }
        }
        dict
    }

    /// `dictionary` in FRIDAY's config folder (`%APPDATA%\friday` on Windows).
    pub fn load() -> Self {
        #[cfg(windows)]
        let base = std::env::var_os("APPDATA").map(std::path::PathBuf::from);
        #[cfg(not(windows))]
        let base = std::env::var_os("XDG_CONFIG_HOME")
            .filter(|v| !v.is_empty())
            .map(std::path::PathBuf::from)
            .or_else(|| {
                std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".config"))
            });
        base.and_then(|b| std::fs::read_to_string(b.join("friday").join("dictionary")).ok())
            .map(|t| Self::parse(&t))
            .unwrap_or_default()
    }

    /// The text with each fix applied, whole words only, any case; a fixed
    /// phrase keeps the punctuation after it.
    pub fn apply(&self, text: &str) -> String {
        let mut words: Vec<String> = text.split_whitespace().map(str::to_string).collect();
        for (heard, written) in &self.fixes {
            let want: Vec<&str> = heard.split_whitespace().collect();
            let mut i = 0;
            while !want.is_empty() && i + want.len() <= words.len() {
                let matches = want.iter().enumerate().all(|(k, w)| {
                    words[i + k]
                        .trim_matches(|c: char| !c.is_alphanumeric())
                        .to_lowercase()
                        == *w
                });
                if matches {
                    let head: String = words[i]
                        .chars()
                        .take_while(|c| !c.is_alphanumeric())
                        .collect();
                    let last = &words[i + want.len() - 1];
                    let tail: String = last
                        .chars()
                        .rev()
                        .take_while(|c| !c.is_alphanumeric())
                        .collect::<Vec<_>>()
                        .into_iter()
                        .rev()
                        .collect();
                    words.splice(i..i + want.len(), [format!("{head}{written}{tail}")]);
                }
                i += 1;
            }
        }
        words.join(" ")
    }
}

/// Words that leave a thought unfinished when they come at the end of a piece.
const CONNECTORS: &[&str] = &[
    "and", "but", "so", "because", "or", "then", "if", "that", "which", "to", "of", "the", "a",
    "with", "for", "like", "also", "plus",
];

/// Short standalone utterances that are complete on their own (never wait for more).
const SHORT_COMMANDS: &[&str] = &[
    "stop",
    "yes",
    "no",
    "cancel",
    "run",
    "ok",
    "okay",
    "yeah",
    "yep",
    "nope",
    "sure",
    "thanks",
    "thank you",
    "goodbye",
    "bye",
    "done",
    "quit",
    "pause",
    "quiet",
    "be quiet",
    "enough",
    "undo",
    "nevermind",
    "never mind",
    "thats all",
    "that's all",
    "that's it",
    "thats it",
    "no thanks",
    "yes please",
    "go ahead",
    "run it",
    "do it",
];

/// Short acknowledgments while someone else speaks: not meant to interrupt.
const BACKCHANNELS: &[&str] = &[
    "mm-hm", "mm-hmm", "mhm", "uh-huh", "uh huh", "yeah", "yep", "okay", "ok", "right", "i see",
    "got it", "sure", "hmm",
];

/// Words that always stop FRIDAY speaking, even alongside a backchannel.
const BARGE_STOP: &[&str] = &["wait", "stop", "hold on", "no", "pause", "cancel"];

fn bare_word(w: &str) -> String {
    w.trim_matches(|c: char| !c.is_alphanumeric())
        .to_lowercase()
}

/// Whether the transcript of a finished piece suggests the person has not
/// finished speaking (a trailing comma/ellipsis/dash, a trailing connector,
/// or a 1-2 word fragment that isn't a standalone command).
pub fn continues(text: &str) -> bool {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return false;
    }
    let mut tokens: Vec<&str> = trimmed.split_whitespace().collect();
    while let Some(&last) = tokens.last() {
        let bare = bare_word(last);
        if !bare.is_empty() && FILLERS.contains(&bare.as_str()) {
            tokens.pop();
        } else {
            break;
        }
    }
    let words: Vec<String> = tokens
        .iter()
        .map(|t| bare_word(t))
        .filter(|w| !w.is_empty())
        .collect();
    if words.is_empty() {
        return false;
    }
    if let Some(last_raw) = tokens.last() {
        if last_raw.ends_with(',')
            || last_raw.ends_with("...")
            || last_raw.ends_with('…')
            || last_raw.ends_with('-')
            || last_raw.ends_with('–')
            || last_raw.ends_with('—')
        {
            return true;
        }
    }
    if words
        .last()
        .is_some_and(|w| CONNECTORS.contains(&w.as_str()))
    {
        return true;
    }
    if words.len() <= 2 {
        return !SHORT_COMMANDS.contains(&words.join(" ").as_str());
    }
    false
}

/// Whether a piece heard while FRIDAY is speaking is only a backchannel or
/// non-speech marker (and not a stop/interrupt word like "wait" or "stop").
pub fn is_backchannel(text: &str) -> bool {
    let mut outside = String::new();
    let mut depth = 0usize;
    let mut marker_non_empty = false;
    let mut saw_marker = false;
    for c in text.trim().chars() {
        match c {
            '[' | '(' => {
                if depth == 0 {
                    marker_non_empty = false;
                }
                depth += 1;
            }
            ']' | ')' if depth > 0 => {
                depth -= 1;
                if depth == 0 && marker_non_empty {
                    saw_marker = true;
                }
            }
            _ if depth > 0 => {
                if !c.is_whitespace() {
                    marker_non_empty = true;
                }
            }
            c => outside.push(c),
        }
    }
    let words: Vec<String> = outside
        .split_whitespace()
        .map(bare_word)
        .filter(|w| !w.is_empty())
        .collect();
    for i in 0..words.len() {
        if BARGE_STOP.contains(&words[i].as_str()) {
            return false;
        }
        if i + 1 < words.len() {
            let pair = format!("{} {}", words[i], words[i + 1]);
            if BARGE_STOP.contains(&pair.as_str()) {
                return false;
            }
        }
    }
    if words.is_empty() {
        return saw_marker;
    }
    let mut i = 0;
    while i < words.len() {
        if i + 1 < words.len() {
            let pair = format!("{} {}", words[i], words[i + 1]);
            if BACKCHANNELS.contains(&pair.as_str()) {
                i += 2;
                continue;
            }
        }
        if BACKCHANNELS.contains(&words[i].as_str()) {
            i += 1;
            continue;
        }
        return false;
    }
    true
}

/// Whether the text starts with "hey Friday" (or "ok / okay / hi Friday"),
/// and what follows it. "Friday" alone isn't enough: it is a day of the week.
pub fn wake_phrase(text: &str) -> Option<String> {
    let words: Vec<&str> = text.split_whitespace().collect();
    let bare = |w: &str| {
        w.trim_matches(|c: char| !c.is_alphanumeric())
            .to_lowercase()
    };
    if words.len() < 2 || !matches!(bare(words[0]).as_str(), "hey" | "ok" | "okay" | "hi") {
        return None;
    }
    (bare(words[1]) == "friday").then(|| {
        words[2..]
            .join(" ")
            .trim_start_matches(|c: char| !c.is_alphanumeric())
            .to_string()
    })
}

/// What a heard piece means for the wake word and a hands-free conversation.
#[derive(Debug, PartialEq)]
pub enum Heard {
    /// "Hey Friday, keep listening": what follows needs no wake word.
    Start,
    /// "Stop listening" (or "that's all") during a conversation.
    Stop,
    /// A question (empty: the wake word alone, the question comes next).
    Ask(String),
    /// The wake word while FRIDAY speaks: stop speaking, then this question.
    Interrupt(String),
    Ignore,
}

/// Decides what `text` means. During a conversation no wake word is needed;
/// while FRIDAY speaks only the wake word counts (anything else is most
/// likely its own voice coming back through the microphone).
pub fn heard(text: &str, conversing: bool, speaking: bool) -> Heard {
    let plain = |t: &str| {
        t.to_lowercase()
            .chars()
            .filter(|c| c.is_alphanumeric() || c.is_whitespace())
            .collect::<String>()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    };
    let stop_words = |t: &str| {
        matches!(
            t,
            "stop listening"
                | "thats all"
                | "that is all"
                | "goodbye"
                | "thank you thats all"
                | "thanks thats all"
        )
    };
    if let Some(rest) = wake_phrase(text) {
        if matches!(
            plain(&rest).as_str(),
            "keep listening" | "lets talk" | "let us talk" | "stay with me"
        ) {
            return Heard::Start;
        }
        // "Hey Friday, stop listening": ends the conversation (and the speech).
        if conversing && stop_words(&plain(&rest)) {
            return Heard::Stop;
        }
        return if speaking {
            if !rest.trim().is_empty()
                && crate::features::on("natural-turns")
                && is_backchannel(&rest)
            {
                Heard::Ignore
            } else {
                Heard::Interrupt(rest)
            }
        } else {
            Heard::Ask(rest)
        };
    }
    if !conversing || speaking {
        return Heard::Ignore;
    }
    let said = plain(text);
    match said.as_str() {
        "" => Heard::Ignore,
        "stop" => Heard::Stop,
        t if stop_words(t) => Heard::Stop,
        _ => Heard::Ask(text.trim().to_string()),
    }
}

/// Runs whisper.cpp on a piece and returns its cleaned text, without "um"
/// and with the person's own words (`dictation-cleanup`).
pub fn transcribe(whisper: &Path, model: &Path, samples: &[i16]) -> Option<String> {
    let text = transcribe_as(
        whisper,
        model,
        samples,
        crate::features::on("dictation-cleanup"),
    )?;
    note_pace(&text, samples.len());
    Some(text)
}

/// Keeps how fast the person just spoke (words a second, smoothed with the
/// turns before) for FRIDAY's spoken pace to follow. Only the number is kept,
/// never the words.
fn note_pace(text: &str, sample_count: usize) {
    let secs = sample_count as f32 / RATE as f32;
    let words = text.split_whitespace().count();
    if secs < 1.0 || words < 3 {
        return;
    }
    let now = words as f32 / secs;
    let file = crate::speech::pace_file();
    let before = std::fs::read_to_string(&file)
        .ok()
        .and_then(|s| s.trim().parse::<f32>().ok());
    let smoothed = before.map_or(now, |b| (b + now) / 2.0);
    if let Some(dir) = file.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(&file, format!("{smoothed:.2}"));
}

/// Runs whisper.cpp on a piece: tidied (fillers, dictionary) or word for
/// word (captions of what the computer plays).
fn transcribe_as(whisper: &Path, model: &Path, samples: &[i16], tidy: bool) -> Option<String> {
    // The engine `friday voice hear` picked (Moonshine by default): same tidying after.
    if crate::hear::is_engine(whisper) {
        return transcribe_engine(whisper, model, samples, tidy, whisper_pair);
    }
    let file = crate::runtime_dir().join(format!("friday-listen-{}.wav", std::process::id()));
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut opts, 0o600);
    std::io::Write::write_all(&mut opts.open(&file).ok()?, &wav_bytes(samples)).ok()?;
    // A loud piece with no voice in it (music, typing, a fan) never reaches
    // the model: the small speech detector looks first (`voice-vad`).
    if crate::features::on("voice-vad") && speech_in(whisper, model, &file) == Some(false) {
        let _ = std::fs::remove_file(&file);
        return None;
    }
    #[cfg(unix)]
    let mut cmd = {
        let mut c = std::process::Command::new("timeout");
        c.arg("60").arg(whisper);
        c
    };
    #[cfg(windows)]
    let mut cmd = {
        // No console window flashing up from the tray.
        let mut c = std::process::Command::new(whisper);
        std::os::windows::process::CommandExt::creation_flags(&mut c, 0x0800_0000);
        c
    };
    // Your own words go first, so whisper spells them your way.
    let cleanup = tidy;
    let dict = if cleanup {
        Dictionary::load()
    } else {
        Dictionary::default()
    };
    cmd.arg("-m")
        .arg(model)
        .arg("-f")
        .arg(&file)
        .args(["-nt", "-np"]);
    if !dict.words.is_empty() {
        cmd.arg("--prompt").arg(dict.words.join(", "));
    }
    let out = with_timeout(cmd.stderr(std::process::Stdio::null()));
    let _ = std::fs::remove_file(&file);
    let mut text = clean_text(&String::from_utf8_lossy(&out.ok()?.stdout));
    if cleanup {
        text = dict.apply(&drop_fillers(&text));
    }
    (!text.is_empty()).then_some(text)
}

/// An engine hears the piece; if it could not run at all (a broken install, a
/// crash, a timeout) whisper.cpp, when `fallback` finds it, hears it instead.
/// An engine that ran and found no words is an answer, not a failure.
fn transcribe_engine(
    program: &Path,
    model: &Path,
    samples: &[i16],
    tidy: bool,
    fallback: impl FnOnce() -> Option<(std::path::PathBuf, std::path::PathBuf)>,
) -> Option<String> {
    match crate::hear::recognize(program, model, samples) {
        Ok(heard) => {
            let mut text = clean_text(&heard?);
            if tidy {
                text = Dictionary::load().apply(&drop_fillers(&text));
            }
            (!text.is_empty()).then_some(text)
        }
        Err(_) => {
            let (whisper, model) = fallback()?;
            transcribe_as(&whisper, &model, samples, tidy)
        }
    }
}

/// Whether whisper.cpp's speech detector (Silero, beside the model) hears a
/// voice in `wav`: Some(false) only when it ran and found none. Anything
/// missing or going wrong is None, and the piece goes to whisper as before.
fn speech_in(whisper: &Path, model: &Path, wav: &Path) -> Option<bool> {
    let vad = model.with_file_name(VAD_MODEL.0);
    let name = if cfg!(windows) {
        "whisper-vad-speech-segments.exe"
    } else {
        "whisper-vad-speech-segments"
    };
    let tool = whisper.with_file_name(name);
    if !vad.is_file() || !tool.is_file() {
        return None;
    }
    #[cfg(unix)]
    let mut cmd = {
        let mut c = std::process::Command::new("timeout");
        c.arg("10").arg(&tool);
        c
    };
    #[cfg(windows)]
    let mut cmd = {
        let mut c = std::process::Command::new(&tool);
        std::os::windows::process::CommandExt::creation_flags(&mut c, 0x0800_0000);
        c
    };
    cmd.arg("-np").arg("-vm").arg(&vad).arg("-f").arg(wav);
    let out = with_timeout(cmd.stderr(std::process::Stdio::null())).ok()?;
    if !out.status.success() {
        return None;
    }
    speech_segments(&String::from_utf8_lossy(&out.stdout)).map(|n| n > 0)
}

/// The count in the speech detector's "Detected N speech segments:" line.
pub fn speech_segments(out: &str) -> Option<usize> {
    out.lines().find_map(|l| {
        l.trim()
            .strip_prefix("Detected ")?
            .strip_suffix(" speech segments:")?
            .parse()
            .ok()
    })
}

/// Runs whisper.cpp and returns what it printed; `timeout 60` already bounds
/// it on Linux.
#[cfg(unix)]
pub(crate) fn with_timeout(
    cmd: &mut std::process::Command,
) -> std::io::Result<std::process::Output> {
    cmd.output()
}

/// Runs whisper.cpp and returns what it printed, stopping it after 60 s.
#[cfg(windows)]
pub(crate) fn with_timeout(
    cmd: &mut std::process::Command,
) -> std::io::Result<std::process::Output> {
    use std::io::Read;
    let mut child = cmd.stdout(std::process::Stdio::piped()).spawn()?;
    let mut out = child.stdout.take().ok_or(std::io::ErrorKind::BrokenPipe)?;
    let reader = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = out.read_to_end(&mut buf);
        buf
    });
    let until = std::time::Instant::now() + std::time::Duration::from_secs(60);
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if std::time::Instant::now() > until {
            let _ = child.kill();
            break child.wait()?;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    };
    let stdout = reader.join().unwrap_or_default();
    Ok(std::process::Output {
        status,
        stdout,
        stderr: Vec::new(),
    })
}

/// whisper.cpp and the model `friday voice setup` installs, if both are there.
#[cfg(not(windows))]
pub fn find_whisper() -> Option<(std::path::PathBuf, std::path::PathBuf)> {
    crate::hear::pair().or_else(whisper_pair)
}

/// whisper.cpp alone: what hears when no engine is picked or one can't run.
#[cfg(not(windows))]
fn whisper_pair() -> Option<(std::path::PathBuf, std::path::PathBuf)> {
    let path = std::env::var_os("PATH")?;
    let bin = std::env::split_paths(&path)
        .flat_map(|d| [d.join("whisper-cli"), d.join("whisper-cpp")])
        .find(|p| p.is_file())?;
    let model = std::env::var_os("XDG_DATA_HOME")
        .filter(|v| !v.is_empty())
        .map(std::path::PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".local/share"))
        })?
        .join("friday/whisper/ggml-base.en.bin");
    model.is_file().then_some((bin, model))
}

/// whisper.cpp and the model `friday-ctl listen setup` installs, if both are there.
#[cfg(windows)]
pub fn find_whisper() -> Option<(std::path::PathBuf, std::path::PathBuf)> {
    crate::hear::pair().or_else(whisper_pair)
}

/// whisper.cpp alone: what hears when no engine is picked or one can't run.
#[cfg(windows)]
fn whisper_pair() -> Option<(std::path::PathBuf, std::path::PathBuf)> {
    let dir = whisper_dir();
    let (bin, model) = (
        dir.join("Release").join("whisper-cli.exe"),
        dir.join(MODEL.0),
    );
    (bin.is_file() && model.is_file()).then_some((bin, model))
}

/// Where Windows keeps whisper.cpp and its model.
pub fn whisper_dir() -> std::path::PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    base.join("friday").join("whisper")
}

/// The English base model (MIT, ggerganov/whisper.cpp on Hugging Face, the
/// same one `friday voice setup` uses), pinned at one revision by sha256.
pub const MODEL: (&str, &str, &str) = (
    "ggml-base.en.bin",
    "https://huggingface.co/ggerganov/whisper.cpp/resolve/5359861c739e955e79d9a303bcbc70fb988958b1/ggml-base.en.bin",
    "a03779c86df3323075f5e796cb2ce5029f00ec8869eee3fdfb897afe36c6d002",
);

/// whisper.cpp's speech detector, Silero VAD v5.1.2 in ggml form (MIT,
/// ggml-org/whisper-vad on Hugging Face, 0.9 MB), pinned at one revision.
pub const VAD_MODEL: (&str, &str, &str) = (
    "ggml-silero-v5.1.2.bin",
    "https://huggingface.co/ggml-org/whisper-vad/resolve/9ffd54a1e1ee413ddf265af9913beaf518d1639b/ggml-silero-v5.1.2.bin",
    "29940d98d42b91fbd05ce489f3ecf7c72f0a42f027e4875919a28fb4c04ea2cf",
);

/// whisper.cpp's own Windows build (MIT), pinned by the sha256 GitHub publishes.
pub const WHISPER_WIN: (&str, &str, &str) = (
    "whisper-bin-x64.zip",
    "https://github.com/ggml-org/whisper.cpp/releases/download/b5454/whisper-bin-x64.zip",
    "6ba69e3482d7826214f90a6a9c84ca07782aec1e1d0c6a7c30c994fd5d816ccb",
);

/// Downloads whisper.cpp and the model for hold-to-talk (Windows; Linux has
/// `friday voice setup`). What is already there is kept.
pub fn setup(dir: &std::path::Path) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    if !dir.join("Release").join("whisper-cli.exe").is_file() {
        let zip = dir.join(WHISPER_WIN.0);
        crate::speech::download(WHISPER_WIN.1, &zip, WHISPER_WIN.2)?;
        // Windows' own tar unpacks zip files too.
        let ok = std::process::Command::new("tar")
            .arg("-xf")
            .arg(&zip)
            .arg("-C")
            .arg(dir)
            .status()
            .map_err(|e| format!("couldn't run tar: {e}"))?
            .success();
        let _ = std::fs::remove_file(&zip);
        if !ok {
            return Err("couldn't unpack whisper.cpp".into());
        }
    }
    for (name, url, sha) in [MODEL, VAD_MODEL] {
        let file = dir.join(name);
        if !file.is_file() {
            let part = dir.join(format!("{name}.part"));
            crate::speech::download(url, &part, sha)?;
            std::fs::rename(&part, &file).map_err(|e| e.to_string())?;
        }
    }
    // The default for English, Moonshine. whisper.cpp above stays as the
    // fallback, so a failure here leaves hearing working.
    match crate::hear::setup_default() {
        Ok(name) => {
            println!("Hearing: {name} (the default for English), whisper.cpp as the fallback.")
        }
        Err(e) => eprintln!("friday-ctl: Moonshine didn't install ({e}); whisper.cpp hears you."),
    }
    Ok(())
}

/// `friday-ctl listen file <wav>`: what the chosen engine hears in a recording
/// (`friday voice hear`: Moonshine by default once it is installed), printed.
/// Exit 0 with the text; 1 when nothing was caught; 3 when no engine is
/// installed (the caller's own whisper.cpp hears it then, and checks the
/// engine first, so a bad file is also 3 then); 4 when the file is missing or
/// not a 16 kHz mono WAV. It does not look for lost audio: a recording has
/// no clock (`listen record` does that while it records).
pub fn run_file(path: &str) -> u8 {
    let Some((program, model)) = crate::hear::pair() else {
        return 3;
    };
    let Some(samples) = std::fs::read(path).ok().and_then(|b| wav_samples(&b)) else {
        eprintln!("friday-ctl: {path} is not a 16 kHz mono WAV");
        return 4;
    };
    match transcribe(&program, &model, &samples) {
        Some(text) => {
            println!("{text}");
            0
        }
        None => 1,
    }
}

/// Where a `listen record` that found audio missing says so: the recording's
/// path with this ending, an empty file (the recording itself is not kept).
pub const MISSED_SUFFIX: &str = ".missed";

#[cfg(unix)]
static STOP_PIPE: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(-1);

#[cfg(unix)]
extern "C" fn on_stop(_: libc::c_int) {
    let fd = STOP_PIPE.load(std::sync::atomic::Ordering::Relaxed);
    if fd >= 0 {
        // SAFETY: write(2) is async-signal-safe; one byte from a static.
        unsafe {
            libc::write(fd, b"x".as_ptr().cast(), 1);
        }
    }
}

/// The exit code of `listen record` when the key came up before a single
/// frame came in: a tap, nothing is written (the same as `listen hold`'s).
pub const EXIT_TAP: u8 = 5;
/// `listen record`: its press was cancelled (a cancel mark, or its folder gone):
/// nothing is kept.
pub const EXIT_CANCEL: u8 = 6;
/// `listen record` with a decision file: a real hold (not a tap) whose recorder heard
/// nothing at all: no ask box, "I didn't catch that".
pub const EXIT_HEARD_NOTHING: u8 = 8;

/// Hold to talk on Linux: records the microphone (`pw-record` through a pipe,
/// the same frames and the same lost-audio check as the wake and answer
/// paths) until SIGUSR1 or the `stop_flag` file (the key was let go; the flag is
/// looked for once the handler is in place, so a release at any moment is seen,
/// before, during or after start-up; SIGTERM, `friday panic`'s way, ends it at
/// once with nothing kept, and the recorder dies with it) or `max` seconds,
/// then writes the recording to `path` (a 16 kHz mono WAV, only you can read
/// it). Everything in the recording has passed the detector, and it is judged
/// once, at the end. When audio went missing while it listened nothing is
/// written but an empty `path` + [`MISSED_SUFFIX`]: what was heard is not what
/// was said. The check starts at the first frame received, so a slow start of
/// the recorder (a Bluetooth headset switching profile) is not a loss. A clean
/// hold is answered at once; one whose lag is raised at the release waits up to
/// half a second to tell a late read from a loss. `check` off (voice typing,
/// which types what was heard in front of you, even when the recorder dies
/// part way) skips it. Exit 0 with the file, 7 missed, 5 when no frame came
/// before the release (a tap), 6 when the press was cancelled, 4 when
/// `pw-record` could not be started or gave nothing. The press is the folder
/// of `stop_flag`: it is looked at on every frame (and every 200 ms when none
/// comes), so a release or a cancel is seen whether or not the signal came:
/// the stop flag is a release, a `cancel` mark in the folder, or the folder
/// gone, is a cancel (nothing kept, `pw-record` ended).
///
/// `decide` (record at press, `listen-at-press`): the microphone is opened at the
/// key press, before anyone knows whether it is a hold or a tap. Everything heard
/// stays in memory. The file names who decided: only a release says "tap" (it
/// claims by its own clock, before `hold_at`, the wall-clock moment in
/// microseconds that the hold delay is over); "hold" is claimed by the shell's
/// timer or, when `hold_at` is passed with no release, by this recorder, the same
/// word, so a late timer or a late start cannot turn a hold into a tap. A
/// release that finds "tap" returns [`EXIT_TAP`] with nothing written and nothing
/// transcribed.
#[cfg(unix)]
pub fn run_record(
    path: &str,
    max_secs: usize,
    check: bool,
    stop_flag: Option<&str>,
    decide: Option<&str>,
    hold_at: Option<u64>,
) -> u8 {
    if decide.is_some() {
        // What a tap heard is in this process's memory only: no core dump of it.
        // SAFETY: a plain prctl on this process.
        unsafe {
            libc::prctl(libc::PR_SET_DUMPABLE, 0, 0, 0, 0);
        }
    }
    let mut fds = [0 as libc::c_int; 2];
    // SAFETY: a two-int array for pipe2 to fill in.
    if unsafe { libc::pipe2(fds.as_mut_ptr(), libc::O_CLOEXEC | libc::O_NONBLOCK) } != 0 {
        return 4;
    }
    STOP_PIPE.store(fds[1], std::sync::atomic::Ordering::Relaxed);
    // SAFETY: a handler that only writes one byte (see `on_stop`).
    unsafe {
        libc::signal(libc::SIGUSR1, on_stop as *const () as libc::sighandler_t);
    }
    // The press is looked at on every frame, not only when the signal comes:
    // the signal only makes the stop quicker, so one that was never sent, or
    // came too early, costs at most a frame.
    let hold_at = hold_at.map(|us| std::time::UNIX_EPOCH + std::time::Duration::from_micros(us));
    let mut watch = stop_flag.map(|f| PressWatch::new(f, decide, hold_at));
    // A release before the handler was in place was ignored (the caller starts
    // this with SIGUSR1 ignored) but left the flag: seen now, no recorder needed.
    match watch.as_mut().map(PressWatch::state) {
        Some(PressState::Cancelled) => return EXIT_CANCEL,
        Some(PressState::Stopped) => {
            // A release is seen before the recorder began: its word (hold, when the
            // key was down past the delay) decides, and a hold has heard nothing.
            return if decide.is_some() && !release_is_tap(decide) {
                EXIT_HEARD_NOTHING
            } else {
                EXIT_TAP
            };
        }
        _ => {}
    }
    let mut cmd = recorder();
    cmd.arg("-");
    let Ok(mut feed) = PipeFeed::spawn(cmd, Some(fds[0])) else {
        eprintln!("friday-ctl: couldn't start pw-record");
        return 4;
    };
    feed.watch = watch;
    let feed = std::rc::Rc::new(std::cell::RefCell::new(feed));
    let (frames, gaps) = watched_at(pipe_source(&feed));
    let max = max_secs * RATE;
    let mut samples: Vec<i16> = Vec::new();
    for frame in frames {
        samples.extend(frame);
        if samples.len() >= max {
            break;
        }
    }
    if feed.borrow().cancelled {
        return EXIT_CANCEL;
    }
    let stopped = feed.borrow().stopped;
    if !stopped && samples.len() < max {
        // The recorder ended by itself: nothing at all is no microphone;
        // otherwise it stopped under the person's voice (voice typing types
        // what was heard, as it always did).
        if samples.is_empty() {
            return 4;
        }
        // Record at press: a tap is not a hold that lost its microphone, and nothing of
        // it is written: whether it is one is settled first (by the delay's moment, a
        // release, or a cancel), and only a hold goes on to a verdict and a file.
        if decide.is_some() {
            if let Some(code) = ended_press_is_tap(&feed, fds[0], hold_at, decide) {
                return code;
            }
        }
        if check {
            return missed_file(path);
        }
    }
    if stopped && release_is_tap(decide) {
        // A tap: what was heard in its first moments is dropped from memory;
        // it was never written, and is never heard by anything.
        return EXIT_TAP;
    }
    if stopped {
        // Whatever the pipe holds at the release is part of the hold, and is
        // counted like the rest.
        gaps.drain_into(&mut samples);
        let tail = feed.borrow_mut().take_partial();
        gaps.arrive_partial(tail.len());
        samples.extend(tail);
    }
    if samples.is_empty() {
        return if decide.is_some() {
            EXIT_HEARD_NOTHING
        } else {
            EXIT_TAP
        };
    }
    if check && gaps.judge_to(samples.len() as u64) {
        return missed_file(path);
    }
    samples.truncate(max);
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create(true).truncate(true);
    std::os::unix::fs::OpenOptionsExt::mode(&mut opts, 0o600);
    let part = format!("{path}.part");
    let written = opts
        .open(&part)
        .and_then(|mut f| std::io::Write::write_all(&mut f, &wav_bytes(&samples)))
        .and_then(|()| std::fs::rename(&part, path));
    if written.is_err() {
        let _ = std::fs::remove_file(&part);
        return 4;
    }
    0
}

/// The recorder ended by itself with a press that is not decided yet: wait (one `poll` on
/// the release signal, to the moment the delay is over, no timer of its own) and look:
/// `Some(code)` when it was a tap or was cancelled, `None` when it is a hold.
#[cfg(unix)]
fn ended_press_is_tap(
    feed: &std::rc::Rc<std::cell::RefCell<PipeFeed>>,
    stop_fd: std::os::fd::RawFd,
    hold_at: Option<std::time::SystemTime>,
    decide: Option<&str>,
) -> Option<u8> {
    if let Some(at) = hold_at {
        let left = at
            .duration_since(std::time::SystemTime::now())
            .unwrap_or_default();
        if !left.is_zero() {
            let mut fd = libc::pollfd {
                fd: stop_fd,
                events: libc::POLLIN,
                revents: 0,
            };
            // SAFETY: one valid pollfd, a count of one.
            unsafe { libc::poll(&mut fd, 1, left.as_millis().min(60_000) as libc::c_int + 1) };
        }
    }
    match feed.borrow_mut().watch.as_mut().map(PressWatch::state) {
        Some(PressState::Cancelled) => Some(EXIT_CANCEL),
        _ => release_is_tap(decide).then_some(EXIT_TAP),
    }
}

#[cfg(unix)]
fn missed_file(path: &str) -> u8 {
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create(true).truncate(true);
    std::os::unix::fs::OpenOptionsExt::mode(&mut opts, 0o600);
    let _ = opts.open(format!("{path}{MISSED_SUFFIX}"));
    EXIT_MISSED
}

/// Whether the release that was just seen is a tap, by `decide`'s file: the word
/// of whoever claimed it ("tap" is the release's, by its own clock, "hold" the
/// timer's or this recorder's). The release makes its claim a moment after its
/// stop flag, so an absent or still empty file is waited for (half a second at
/// most; the claimant writes at once). No word, or no file: a tap, nothing kept.
/// Without a file every release is a hold's.
#[cfg(unix)]
fn release_is_tap(decide: Option<&str>) -> bool {
    let Some(path) = decide else { return false };
    for _ in 0..250 {
        match std::fs::read_to_string(path) {
            Ok(word) if !word.is_empty() => return !word.starts_with("hold"),
            _ => std::thread::sleep(std::time::Duration::from_millis(2)),
        }
    }
    true
}

/// Claims "hold" in `decide`'s file when nobody has (`create_new`: exactly one
/// claim wins; if the other was a "hold" too, nothing is different).
#[cfg(unix)]
fn claim_hold(path: &std::path::Path) {
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create_new(true);
    std::os::unix::fs::OpenOptionsExt::mode(&mut opts, 0o600);
    if let Ok(mut f) = opts.open(path) {
        let _ = std::io::Write::write_all(&mut f, b"hold\n");
    }
}

#[cfg(not(unix))]
pub fn run_record(
    _path: &str,
    _max_secs: usize,
    _check: bool,
    _stop_flag: Option<&str>,
    _decide: Option<&str>,
    _hold_at: Option<u64>,
) -> u8 {
    4
}

/// The longest hold that is recorded.
pub const HOLD_MAX_SECS: usize = 30;

/// Reads the microphone until `stop` says so (the key was let go) or `max`
/// samples are in, then once more for what came in meanwhile.
pub fn record_with(
    mut read: impl FnMut() -> Option<Vec<i16>>,
    stop: impl Fn() -> bool,
    max: usize,
) -> Vec<i16> {
    let mut all = Vec::new();
    // A microphone with nothing pending reads empty, so time counts too.
    let until = std::time::Instant::now()
        + std::time::Duration::from_secs_f64(max as f64 / RATE as f64 + 1.0);
    while !stop() && all.len() < max && std::time::Instant::now() < until {
        match read() {
            Some(piece) => all.extend(piece),
            None => break,
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    if let Some(piece) = read() {
        all.extend(piece);
    }
    all.truncate(max);
    all
}

/// What `listen hold` hears through: the microphone, or (a test hook; like the other
/// `FRIDAY_TEST_` inputs it is read by nothing else and nobody sets it) a WAV that
/// "plays" in real time. `FRIDAY_TEST_MIC_WAV` names the file (at most 32 MB, any rate,
/// first channel); `FRIDAY_TEST_MIC_T0` is the moment it began, in microseconds since
/// 1970 (default: now); `FRIDAY_TEST_MIC_NOTE` names a file that is written (the moment,
/// the same way) when the microphone is opened, so a test can tell it was not opened early;
/// `FRIDAY_TEST_MIC_BUS` (`wired`) stands for a microphone that is clearly built in. A
/// recorder that opens later hears only what comes after it opens, like a real microphone.
/// A file that cannot be read, or is not a regular file (a pipe or a device), is a microphone
/// that cannot be opened. Not gated on debug builds, unlike `show_me.rs`'s controls file: the
/// Windows CI step drives the installed release `friday-ctl` through these variables. They are
/// read by nothing else, and the files are the caller's own.
enum HoldMic {
    Real(friday_sensors::audio::Mic),
    Fake(FakeMic),
}

struct FakeMic {
    samples: Vec<i16>,
    origin: std::time::SystemTime,
    next: std::cell::Cell<usize>,
}

/// The largest WAV the test hook reads.
const FAKE_MIC_MAX_BYTES: u64 = 32 * 1024 * 1024;

impl FakeMic {
    /// `Some` when the test hook is on: the microphone, or none if it cannot be opened.
    fn from_env() -> Option<Option<Self>> {
        let path = std::env::var_os("FRIDAY_TEST_MIC_WAV")?;
        let t0 = std::env::var("FRIDAY_TEST_MIC_T0")
            .ok()
            .and_then(|v| v.parse::<u64>().ok())
            .map(|us| std::time::UNIX_EPOCH + std::time::Duration::from_micros(us));
        let now = std::time::SystemTime::now();
        let mic = Self::open_at(Path::new(&path), t0, now);
        if let (Some(_), Some(note)) = (&mic, std::env::var_os("FRIDAY_TEST_MIC_NOTE")) {
            let us = now
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_micros();
            let _ = std::fs::write(note, us.to_string());
        }
        Some(mic)
    }

    /// Opened at `now`; the WAV began at `t0` (default: `now`).
    fn open_at(
        path: &Path,
        t0: Option<std::time::SystemTime>,
        now: std::time::SystemTime,
    ) -> Option<Self> {
        let meta = std::fs::metadata(path).ok()?;
        if !meta.is_file() || meta.len() > FAKE_MIC_MAX_BYTES {
            return None;
        }
        let pcm = crate::speech::read_wav(&std::fs::read(path).ok()?).ok()?;
        let samples = if pcm.rate as usize == RATE {
            pcm.samples
        } else {
            // Linear, speech-grade: the same shape the real microphone is brought to.
            let n = pcm.samples.len() * RATE / pcm.rate as usize;
            (0..n)
                .map(|i| {
                    let at = i as f64 * f64::from(pcm.rate) / RATE as f64;
                    let (a, f) = (at as usize, at.fract());
                    let x = |k: usize| f64::from(*pcm.samples.get(k).unwrap_or(&0));
                    (x(a) + (x(a + 1) - x(a)) * f) as i16
                })
                .collect()
        };
        let mic = FakeMic {
            samples,
            origin: t0.unwrap_or(now),
            next: std::cell::Cell::new(0),
        };
        mic.next.set(mic.due(now));
        Some(mic)
    }

    /// How many samples the microphone has made at `now` since the WAV began.
    fn due(&self, now: std::time::SystemTime) -> usize {
        let t = now.duration_since(self.origin).unwrap_or_default();
        (t.as_micros() * RATE as u128 / 1_000_000) as usize
    }

    /// What came in since the last read; after the WAV's end, silence (so the count keeps up with the clock).
    fn read_at(&self, now: std::time::SystemTime) -> Vec<i16> {
        let (from, to) = (self.next.get(), self.due(now));
        self.next.set(to.max(from));
        (from..to)
            .map(|i| self.samples.get(i).copied().unwrap_or(0))
            .collect()
    }
}

impl HoldMic {
    fn read(&self) -> Option<Vec<i16>> {
        match self {
            HoldMic::Real(m) => m.read(),
            HoldMic::Fake(m) => Some(m.read_at(std::time::SystemTime::now())),
        }
    }
}

/// What the tray has said over `listen hold`'s stdin, with `--at-press`: `open` (the
/// microphone may be opened: the process is alive and the press was not ended meanwhile),
/// `hold` (the key is held past the delay), `end` (the key is up: stop and transcribe),
/// and whether stdin has closed. A close without `end` is a tap, or the tray is gone.
#[derive(Default)]
struct HoldSignal {
    said: std::sync::Mutex<Said>,
    changed: std::sync::Condvar,
}

#[derive(Default, Clone, Copy)]
struct Said {
    open: bool,
    hold: bool,
    end: bool,
    gone: bool,
}

impl HoldSignal {
    fn update(&self, f: impl FnOnce(&mut Said)) {
        f(&mut self.said.lock().unwrap_or_else(|e| e.into_inner()));
        self.changed.notify_all();
    }

    fn wait(&self, until: impl Fn(&Said) -> bool) -> Said {
        let said = self.said.lock().unwrap_or_else(|e| e.into_inner());
        *self
            .changed
            .wait_while(said, |s| !until(s))
            .unwrap_or_else(|e| e.into_inner())
    }

    /// Waits until the microphone may be opened; false: it never will be (a tap, or the tray is gone).
    fn wait_open(&self) -> bool {
        let s = self.wait(|s| s.open || s.hold || s.gone);
        s.open || s.hold
    }

    /// Waits until it is known whether this is a hold; true: a hold.
    fn wait_hold(&self) -> bool {
        self.wait(|s| s.hold || s.gone).hold
    }

    /// Waits for the key to come up; false: stdin closed without it (the tray is gone).
    fn wait_end(&self) -> bool {
        self.wait(|s| s.end || s.gone).end
    }
}

/// Opens the microphone for `listen hold`. With `at_press` the tray's `open` is waited for first
/// (so a press that is already over never opens it), and a microphone that is not clearly built
/// in (Windows moves a Bluetooth headset to its call profile the moment a capture stream opens
/// on it, with no wait) is opened only once "hold" is said. `Err` is the exit code.
fn open_hold_mic(at_press: bool, signal: &HoldSignal) -> Result<HoldMic, u8> {
    if at_press && !signal.wait_open() {
        return Err(EXIT_TAP);
    }
    if std::env::var_os("FRIDAY_TEST_MIC_WAV").is_some() {
        if at_press
            && std::env::var("FRIDAY_TEST_MIC_BUS").as_deref() != Ok("wired")
            && !signal.wait_hold()
        {
            return Err(EXIT_TAP);
        }
        // Opened (and noted) only now, after the waits.
        return FakeMic::from_env().flatten().map(HoldMic::Fake).ok_or(4);
    }
    if at_press {
        match friday_sensors::audio::Mic::open_if(&friday_sensors::audio::is_built_in) {
            friday_sensors::audio::OpenIf::Opened(m) => return Ok(HoldMic::Real(m)),
            friday_sensors::audio::OpenIf::NoMic => return Err(4),
            friday_sensors::audio::OpenIf::Refused => {
                if !signal.wait_hold() {
                    return Err(EXIT_TAP);
                }
            }
        }
    }
    friday_sensors::audio::Mic::open()
        .map(HoldMic::Real)
        .ok_or(4)
}

/// Hold-to-talk: records until stdin closes (with `--at-press`, until `end` or a close; the tray closes it when the key
/// is let go), then prints what was said. Exit 0 with the text; 1 when
/// nothing was caught; 7 when audio went missing while it listened (nothing
/// is heard: the tray says so); 3 when voice isn't set up; 4 with no
/// microphone; 5 when the key was let go almost at once (a tap: the tray opens
/// the box).
///
/// `at_press` (record at press, `listen-at-press`): the tray starts this at the key press,
/// before it knows a tap from a hold, and says on stdin: `open` (the microphone may be opened),
/// `hold` (the delay is over with the key down), `end` (the key is up). Everything heard stays in
/// memory and the microphone is closed before anything is transcribed. Stdin closing without `end`,
/// whatever came before (a tap, or the tray is gone), is exit 5 with nothing transcribed. A hold
/// that heard under a quarter of a second is exit 1, not a tap. See [`open_hold_mic`].
pub fn run_hold(at_press: bool) -> u8 {
    let Some((whisper, model)) = find_whisper() else {
        eprintln!("friday-ctl: voice isn't set up yet: friday-ctl listen setup");
        return 3;
    };
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let signal = std::sync::Arc::new(HoldSignal::default());
    {
        let (stopped, said) = (stop.clone(), signal.clone());
        std::thread::spawn(move || {
            use std::io::BufRead;
            let mut input = std::io::stdin().lock();
            let mut line = Vec::new();
            loop {
                line.clear();
                match input.read_until(b'\n', &mut line) {
                    Ok(0) | Err(_) => break,
                    Ok(_) => match line.trim_ascii() {
                        b"open" => said.update(|s| s.open = true),
                        b"hold" => said.update(|s| s.hold = true),
                        b"end" => {
                            said.update(|s| s.end = true);
                            stopped.store(true, std::sync::atomic::Ordering::SeqCst);
                        }
                        _ => {}
                    },
                }
            }
            said.update(|s| s.gone = true);
            stopped.store(true, std::sync::atomic::Ordering::SeqCst);
        });
    }
    let mic = match open_hold_mic(at_press, &signal) {
        Ok(mic) => mic,
        Err(code) => {
            if code == 4 {
                eprintln!("friday-ctl: couldn't open the microphone");
            }
            return code;
        }
    };
    // The time it ran is counted from the first sound the microphone gave, as
    // on Linux (the check starts at the first frame): a driver that is slow to
    // deliver its first packet is not a loss.
    let first = std::cell::Cell::new(None::<f64>);
    let samples = record_with(
        || {
            let got = mic.read();
            if first.get().is_none() && got.as_ref().is_some_and(|v| !v.is_empty()) {
                first.set(Some(friday_sensors::gap::clock_secs()));
            }
            got
        },
        || stop.load(std::sync::atomic::Ordering::SeqCst),
        RATE * HOLD_MAX_SECS,
    );
    // The microphone is closed here, before anything is recognised (which can take a while).
    drop(mic);
    // Nothing is judged, written or transcribed before it is a hold the tray has ended itself.
    if at_press && !(signal.wait_hold() && signal.wait_end()) {
        return EXIT_TAP;
    }
    // The whole recording against the time it ran: what a stall took is
    // missing from the total however it fell. Judged first: a stall that
    // leaves almost nothing is not a tap of the key.
    let ran = first
        .get()
        .map_or(0.0, |t| friday_sensors::gap::clock_secs() - t);
    if friday_sensors::gap::file_gap(samples.len(), ran, friday_sensors::gap::OPEN_SLACK_SECS) {
        return EXIT_MISSED;
    }
    // Under a quarter of a second is a tap of the key, not speech; with record at press
    // the tray has already said hold, so it is a hold that heard nothing.
    if samples.len() < RATE / 4 {
        return if at_press { 1 } else { EXIT_TAP };
    }
    match transcribe(&whisper, &model, &samples) {
        Some(text) => {
            println!("{text}");
            0
        }
        None => 1,
    }
}

/// How long a spoken answer may take to begin after the chime.
pub const ANSWER_WAIT_FRAMES: usize = 60;
/// How long `run_answer` waits for a continuing piece after a trailing pause (2 s).
pub const CONTINUE_WAIT_FRAMES: usize = 20;
/// Maximum number of pieces joined into one spoken turn.
pub const MAX_TURN_PIECES: usize = 3;

/// A spoken turn that had audio missing: nothing of it is used.
struct Missed;

fn answer_with(
    frames: impl Iterator<Item = Vec<i16>>,
    wait: usize,
    natural_turns: bool,
    gaps: &Gaps,
    mut on_listening: impl FnMut(),
    mut transcribe_piece: impl FnMut(&[i16]) -> Option<String>,
) -> Result<Option<String>, Missed> {
    let mut seg = Segmenter::new(6, 40);
    let mut frames = frames.enumerate();
    let mut joined: Option<String> = None;
    for (n, frame) in frames.by_ref() {
        if n >= CALIBRATE + wait {
            break;
        }
        let piece = seg.feed(&frame);
        if n + 1 == CALIBRATE {
            on_listening();
        }
        if let Some(p) = piece {
            // A "yes" with a hole in it is not a yes.
            if gaps.hit(p.len()) {
                return Err(Missed);
            }
            if let Some(text) = transcribe_piece(&p) {
                joined = Some(text);
                break;
            }
        }
    }
    let Some(mut text) = joined else {
        return Ok(None);
    };
    if !natural_turns || !continues(&text) {
        return Ok(Some(text));
    }
    let mut pieces = 1usize;
    let (mut idle, mut total) = (0usize, 0usize);
    for (_, frame) in frames {
        total += 1;
        let piece = seg.feed(&frame);
        if let Some(p) = piece {
            if gaps.hit(p.len()) {
                return Err(Missed);
            }
            if let Some(next) = transcribe_piece(&p) {
                text.push(' ');
                text.push_str(&next);
                pieces += 1;
                if pieces >= MAX_TURN_PIECES || !continues(&text) {
                    break;
                }
                idle = 0;
                total = 0;
                continue;
            }
        }
        if !seg.speaking {
            idle += 1;
        }
        if idle >= CONTINUE_WAIT_FRAMES || total >= CONTINUE_WAIT_FRAMES + 40 {
            break;
        }
    }
    Ok(Some(text))
}

/// Tells the person, where the path can (a notice on Linux; on Windows the
/// tray reads this process's lines as the words heard, so it says nothing
/// there and the exit code tells it), that a turn was dropped.
fn say_missed() {
    #[cfg(not(windows))]
    tell("note", MISSED);
}

/// One short spoken answer, for Run/Cancel by voice: the first second learns
/// the room ("listening" is printed then, for the caller's chime), then the
/// first thing said within six seconds is printed. Exit 0 with the text; 1
/// when nothing was said; 7 when audio went missing in it (nothing printed:
/// it is never an answer); 3 when voice isn't set up; 4 with no microphone.
pub fn run_answer(wait_secs: Option<usize>) -> u8 {
    // Frames are 100 ms; a conversation waits longer than a Run/Cancel does.
    let wait = wait_secs
        .map(|s| (s.clamp(1, 30)) * 10)
        .unwrap_or(ANSWER_WAIT_FRAMES);
    use std::io::Write;
    let Some((whisper, model)) = find_whisper() else {
        eprintln!("friday-ctl: voice isn't set up yet");
        return 3;
    };
    let Some((frames, gaps)) = mic_frames() else {
        eprintln!("friday-ctl: couldn't open the microphone");
        return 4;
    };
    match answer_with(
        frames,
        wait,
        crate::features::on("natural-turns"),
        &gaps,
        || {
            println!("listening");
            let _ = std::io::stdout().flush();
        },
        |p| transcribe(&whisper, &model, p),
    ) {
        Ok(Some(text)) => {
            println!("{text}");
            0
        }
        Ok(None) => 1,
        Err(Missed) => {
            say_missed();
            EXIT_MISSED
        }
    }
}

/// 100 ms frames of one microphone.
type Frames = Box<dyn Iterator<Item = Vec<i16>>>;

/// The microphone as 100 ms frames: PipeWire on Linux, WASAPI on Windows.
fn mic_frames() -> Option<(Frames, Gaps)> {
    #[cfg(windows)]
    {
        let mic = friday_sensors::audio::Mic::open()?;
        let mut buf: Vec<i16> = Vec::new();
        let (frames, gaps) = watched_at(Box::new(move |deadline| loop {
            if buf.len() >= FRAME {
                return Pull::Frame(
                    friday_sensors::gap::clock_secs(),
                    buf.drain(..FRAME).collect(),
                );
            }
            // What the microphone holds now is read at once; otherwise wait
            // for it (20 ms at a time) until the deadline, if there is one.
            let Some(more) = mic.read() else {
                return Pull::Nothing;
            };
            if !more.is_empty() {
                buf.extend(more);
                continue;
            }
            if deadline.is_some_and(|d| friday_sensors::gap::clock_secs() >= d) {
                return Pull::Nothing;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }));
        Some((Box::new(frames) as Frames, gaps))
    }
    #[cfg(not(windows))]
    {
        // With talk-over on, the echo-cancelled microphone: FRIDAY's own voice
        // is taken out of it.
        frames_from(talk_over_on().then_some(ECHO_SOURCE))
            .ok()
            .map(|(f, g)| (Box::new(f) as Frames, g))
    }
}

/// Talk-over (`friday voice talk-over on`, Linux): PipeWire's echo
/// cancellation gives FRIDAY its own speaker and microphone, so what it says
/// is taken out of what the microphone hears and the person can talk over it.
pub const ECHO_SINK: &str = "friday-echo-sink";
pub const ECHO_SOURCE: &str = "friday-echo-source";

/// The PipeWire setting `friday voice talk-over on` writes.
pub fn talk_over_conf() -> Option<std::path::PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(std::path::PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".config"))
        })?;
    Some(base.join("pipewire/pipewire.conf.d/friday-echo-cancel.conf"))
}

/// On, and FRIDAY can play through its echo-cancelled speaker (`pw-play`):
/// without that, the microphone would hear FRIDAY's own voice.
pub fn talk_over_on() -> bool {
    cfg!(not(windows))
        && talk_over_conf().is_some_and(|p| p.is_file())
        && std::env::var_os("PATH")
            .is_some_and(|p| std::env::split_paths(&p).any(|d| d.join("pw-play").is_file()))
}

/// Loud frames in a row (0.4 s) before FRIDAY stops talking for them: a
/// click or a cough doesn't.
pub const BARGE_FRAMES: usize = 4;

fn barge_with(
    frames: impl Iterator<Item = Vec<i16>>,
    natural_turns: bool,
    gaps: &Gaps,
    mut speaking: impl FnMut() -> bool,
    mut stop_speech: impl FnMut(),
    mut transcribe_piece: impl FnMut(&[i16]) -> Option<String>,
) -> Result<Option<String>, Missed> {
    let mut seg = Segmenter::new(8, 150);
    let (mut loud, mut started, mut stopped, mut n) = (0, false, false, 0usize);
    for frame in frames {
        n += 1;
        if !stopped {
            // The reading may not have begun yet; once it has, its end ends this.
            if speaking() {
                started = true;
            } else if started || n > 30 {
                return Ok(None);
            }
        } else if n > 80 {
            // Stopped for something that never became words.
            return Ok(None);
        }
        let level = rms(&frame);
        let piece = seg.feed(&frame);
        if !stopped && !natural_turns {
            let clear = seg.heard >= CALIBRATE && level > (seg.floor * 3.0).max(MIN_LOUD);
            loud = if clear { loud + 1 } else { 0 };
            if loud >= BARGE_FRAMES {
                stop_speech();
                stopped = true;
                n = 0;
            }
        }
        if let Some(p) = piece {
            if !natural_turns && !stopped {
                continue;
            }
            // Judged before it is heard, and before FRIDAY stops speaking for
            // it: a piece with audio missing is never a backchannel "okay" or
            // a question.
            if gaps.hit(p.len()) {
                return Err(Missed);
            }
            if !natural_turns {
                return Ok(transcribe_piece(&p));
            }
            if let Some(text) = transcribe_piece(&p) {
                if !is_backchannel(&text) {
                    stop_speech();
                    return Ok(Some(text));
                }
            }
        }
    }
    Ok(None)
}

/// Talking over FRIDAY (talk-over on): while it speaks, listens on the
/// echo-cancelled microphone; once the person has spoken for a moment, the
/// speech stops and what they say is printed. Exit 0 with the text; 1 when
/// nothing was said before the speech ended; 7 when audio went missing in
/// it (nothing printed); 3 without voice or talk-over.
pub fn run_barge() -> u8 {
    let Some((whisper, model)) = find_whisper() else {
        return 3;
    };
    if !talk_over_on() {
        return 3;
    }
    let Ok((frames, gaps)) = frames_from(Some(ECHO_SOURCE)) else {
        return 3;
    };
    match barge_with(
        frames,
        crate::features::on("natural-turns"),
        &gaps,
        crate::speech::speaking,
        || {
            crate::speech::stop_running();
        },
        |p| transcribe(&whisper, &model, p),
    ) {
        Ok(Some(text)) => {
            println!("{text}");
            0
        }
        Ok(None) => 1,
        Err(Missed) => {
            say_missed();
            EXIT_MISSED
        }
    }
}

/// Frames of 100 ms from PipeWire: what is heard (`sink`: the sound the
/// computer plays) or the microphone. Ends when the recorder does.
fn frames(sink: bool) -> std::io::Result<(impl Iterator<Item = Vec<i16>>, Gaps)> {
    let mut cmd = recorder();
    if sink {
        cmd.args(["-P", "stream.capture.sink=true"]);
    }
    read_frames(cmd)
}

/// Frames of 100 ms from one PipeWire source (`None`: the default microphone).
fn frames_from(target: Option<&str>) -> std::io::Result<(impl Iterator<Item = Vec<i16>>, Gaps)> {
    let mut cmd = recorder();
    if let Some(t) = target {
        cmd.args(["--target", t]);
    }
    read_frames(cmd)
}

fn recorder() -> std::process::Command {
    let mut cmd = std::process::Command::new("pw-record");
    cmd.args([
        "--raw",
        "--rate",
        "16000",
        "--channels",
        "1",
        "--format",
        "s16",
    ]);
    cmd
}

/// The frames of a recorder's pipe, read with a clock on them and a limit on
/// how long a read may wait (see [`Source`]): `poll` on the pipe, so the wait
/// is the kernel's, with no thread or timer of its own.
#[cfg(unix)]
enum PressState {
    Held,
    Stopped,
    Cancelled,
}

/// A hold's press folder, looked at while the microphone is open: its stop
/// flag (the key came up), its cancel mark or its absence (cancelled).
#[cfg(unix)]
struct PressWatch {
    dir: std::path::PathBuf,
    stop: std::path::PathBuf,
    cancel: std::path::PathBuf,
    /// Record at press: the `decide` file and the moment (wall clock) the hold
    /// delay is over, until this recorder has claimed "hold" there.
    claim: Option<(std::path::PathBuf, std::time::SystemTime)>,
}

#[cfg(unix)]
impl PressWatch {
    fn new(stop_flag: &str, decide: Option<&str>, hold_at: Option<std::time::SystemTime>) -> Self {
        let stop = std::path::PathBuf::from(stop_flag);
        let dir = match stop.parent() {
            Some(d) if !d.as_os_str().is_empty() => d.to_path_buf(),
            _ => std::path::PathBuf::from("."),
        };
        PressWatch {
            cancel: dir.join("cancel"),
            dir,
            stop,
            claim: decide
                .zip(hold_at)
                .map(|(d, t)| (std::path::PathBuf::from(d), t)),
        }
    }

    /// Milliseconds until the hold delay is over, while "hold" is not claimed.
    fn claim_in(&self) -> Option<libc::c_int> {
        let (_, at) = self.claim.as_ref()?;
        let left = at
            .duration_since(std::time::SystemTime::now())
            .unwrap_or_default();
        Some(left.as_millis().min(60_000) as libc::c_int + 1)
    }

    fn state(&mut self) -> PressState {
        if !self.dir.is_dir() || self.cancel.exists() {
            return PressState::Cancelled;
        }
        if self.stop.exists() {
            // The release decides, by its own clock: nothing is claimed here.
            return PressState::Stopped;
        }
        // The delay is over and the key is still down: a hold, the same claim the
        // shell's timer makes (two claims of "hold" agree, so who is first does
        // not matter, and a slow timer cannot turn a hold into a tap).
        if let Some((file, at)) = &self.claim {
            if std::time::SystemTime::now() >= *at {
                claim_hold(file);
                self.claim = None;
            }
        }
        PressState::Held
    }
}

/// How long a wait on the pipe may last while a press is watched.
#[cfg(unix)]
const WATCH_MS: libc::c_int = 200;

#[cfg(unix)]
struct PipeFeed {
    child: std::process::Child,
    out: std::process::ChildStdout,
    buf: Vec<u8>,
    /// A descriptor that becomes readable when the reader should stop (a hold:
    /// the key was let go). It is asked about once, then not any more.
    stop: Option<std::os::fd::RawFd>,
    stopped: bool,
    ended: bool,
    /// The press this recording belongs to, if any (a hold).
    watch: Option<PressWatch>,
    /// The press was cancelled: nothing of this is kept.
    cancelled: bool,
}

#[cfg(unix)]
impl PipeFeed {
    fn spawn(
        mut cmd: std::process::Command,
        stop: Option<std::os::fd::RawFd>,
    ) -> std::io::Result<Self> {
        // The recorder never outlives this process, however it ends (a TERM
        // from `friday panic` gives no chance to clean up).
        // SAFETY: prctl between fork and exec touches nothing but this child.
        unsafe {
            std::os::unix::process::CommandExt::pre_exec(&mut cmd, || {
                libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL);
                // No core dump of what the recorder holds either (kept across exec).
                let none = libc::rlimit {
                    rlim_cur: 0,
                    rlim_max: 0,
                };
                libc::setrlimit(libc::RLIMIT_CORE, &none);
                Ok(())
            });
        }
        let mut child = cmd
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null())
            .spawn()?;
        let out = child.stdout.take().ok_or(std::io::ErrorKind::BrokenPipe)?;
        Ok(PipeFeed {
            child,
            out,
            buf: Vec::new(),
            stop,
            stopped: false,
            ended: false,
            watch: None,
            cancelled: false,
        })
    }

    /// One frame: what is buffered at once, else what comes before `deadline`
    /// (`None`: whenever it comes).
    fn pull(&mut self, deadline: Option<f64>) -> Pull {
        use std::os::fd::AsRawFd;
        loop {
            if !self.stopped && !self.cancelled {
                match self.watch.as_mut().map(PressWatch::state) {
                    Some(PressState::Cancelled) => {
                        self.cancelled = true;
                        self.ended = true;
                        self.buf.clear();
                        return Pull::Nothing;
                    }
                    // What the pipe holds is still read (and counted) by the caller.
                    Some(PressState::Stopped) => {
                        self.stopped = true;
                        self.stop = None;
                        return Pull::Nothing;
                    }
                    _ => {}
                }
            }
            if self.buf.len() >= FRAME * 2 {
                let frame = self
                    .buf
                    .drain(..FRAME * 2)
                    .collect::<Vec<u8>>()
                    .chunks_exact(2)
                    .map(|b| i16::from_le_bytes([b[0], b[1]]))
                    .collect();
                return Pull::Frame(friday_sensors::gap::clock_secs(), frame);
            }
            if self.ended {
                return Pull::Nothing;
            }
            let mut wait_ms = match deadline {
                None => -1,
                Some(d) => ((d - friday_sensors::gap::clock_secs()).max(0.0) * 1000.0).ceil()
                    as libc::c_int,
            };
            // A watched press is looked at again when nothing comes, so a
            // silent stalled stream cannot keep the microphone open.
            let watched = self.watch.is_some() && !self.stopped && !self.cancelled;
            if watched && !(0..=WATCH_MS).contains(&wait_ms) {
                wait_ms = WATCH_MS;
            }
            // Woken when the hold delay is over, not a poll: one wait to a known moment.
            if let Some(left) = self
                .watch
                .as_ref()
                .filter(|_| watched)
                .and_then(PressWatch::claim_in)
            {
                wait_ms = wait_ms.min(left);
            }
            let mut fds = [
                libc::pollfd {
                    fd: self.out.as_raw_fd(),
                    events: libc::POLLIN,
                    revents: 0,
                },
                libc::pollfd {
                    fd: self.stop.unwrap_or(-1),
                    events: libc::POLLIN,
                    revents: 0,
                },
            ];
            // SAFETY: two valid pollfd structs, a count of two.
            let n = unsafe { libc::poll(fds.as_mut_ptr(), 2, wait_ms) };
            if n < 0 {
                if std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted {
                    continue;
                }
                self.ended = true;
                return Pull::Nothing;
            }
            if n == 0 {
                if watched && deadline.is_none_or(|d| friday_sensors::gap::clock_secs() < d) {
                    continue;
                }
                return Pull::Nothing;
            }
            // Data first: what is in the pipe when the stop comes is read (and
            // counted) before the stop is acted on.
            if fds[0].revents != 0 {
                self.fill();
                continue;
            }
            if fds[1].revents != 0 {
                self.stopped = true;
                self.stop = None;
                return Pull::Nothing;
            }
        }
    }

    /// Reads what the pipe holds now (it was said to be readable).
    fn fill(&mut self) {
        use std::os::fd::AsRawFd;
        let mut tmp = [0u8; 8192];
        // SAFETY: a valid buffer and its length; the descriptor is open.
        let n = unsafe { libc::read(self.out.as_raw_fd(), tmp.as_mut_ptr().cast(), tmp.len()) };
        if n > 0 {
            self.buf.extend_from_slice(&tmp[..n as usize]);
        } else if n == 0
            || std::io::Error::last_os_error().kind() != std::io::ErrorKind::Interrupted
        {
            self.ended = true;
        }
    }

    /// The bytes of a frame that never completed, as samples (called after
    /// everything ready has been read).
    fn take_partial(&mut self) -> Vec<i16> {
        std::mem::take(&mut self.buf)
            .chunks_exact(2)
            .map(|b| i16::from_le_bytes([b[0], b[1]]))
            .collect()
    }
}

#[cfg(unix)]
impl Drop for PipeFeed {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[cfg(unix)]
fn pipe_source(feed: &std::rc::Rc<std::cell::RefCell<PipeFeed>>) -> Source {
    let feed = feed.clone();
    Box::new(move |deadline| feed.borrow_mut().pull(deadline))
}

fn read_frames(
    mut cmd: std::process::Command,
) -> std::io::Result<(impl Iterator<Item = Vec<i16>>, Gaps)> {
    #[cfg(unix)]
    {
        let feed = PipeFeed::spawn(
            {
                cmd.arg("-");
                cmd
            },
            None,
        )?;
        Ok(watched_at(pipe_source(&std::rc::Rc::new(
            std::cell::RefCell::new(feed),
        ))))
    }
    #[cfg(not(unix))]
    {
        let _ = &mut cmd;
        Err::<(std::vec::IntoIter<Vec<i16>>, Gaps), _>(std::io::ErrorKind::Unsupported.into())
    }
}

/// The `friday` command with `args`. What this module hands on was heard,
/// never typed: FRIDAY_UNTYPED keeps `friday ask` from marking it typed, so a
/// public free tier (switch `free-tiers`) never receives it.
fn friday_command(args: &[&str]) -> std::process::Command {
    let mut cmd = std::process::Command::new("friday");
    cmd.args(args)
        .env("FRIDAY_UNTYPED", "1")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    cmd
}

fn friday(args: &[&str]) {
    let _ = friday_command(args).status();
}

/// Live captions: every spoken piece of what the computer plays (or, with
/// `mic`, the microphone) is shown on screen and kept in a notes file.
/// Runs until stopped.
pub fn run_captions(mic: bool, record: bool) -> u8 {
    use std::io::Write;
    let Some((whisper, model)) = find_whisper() else {
        eprintln!("friday-ctl: captions need voice first: friday voice setup");
        return 1;
    };
    let Ok((frames, gaps)) = frames(!mic) else {
        eprintln!("friday-ctl: couldn't start pw-record");
        return 1;
    };
    let notes = notes_file(chrono::Local::now());
    if let Some(dir) = notes.parent() {
        let _ = std::fs::create_dir_all(dir);
        // What was said can be private: only you can open the notes.
        #[cfg(unix)]
        let _ = std::fs::set_permissions(dir, std::os::unix::fs::PermissionsExt::from_mode(0o700));
    }
    println!("{}", notes.display());
    // Speaker labels (opt-in, `friday meeting`): a temporary recording of the
    // call, deleted when the notes are written or at the first sign of trouble.
    let mut rec = if record {
        crate::meeting_speakers::start_for_captions(&notes)
    } else {
        None
    };
    let mut heard = 0u32;
    let mut seg = Segmenter::new(6, 80);
    let mut last = String::new();
    let mut shown: Vec<String> = Vec::new();
    for frame in frames {
        if let Some(r) = rec.as_mut() {
            heard += 1;
            // Private mode or the switch turning on/off ends the recording now.
            if r.frame(&frame).is_err()
                || (heard % 50 == 0 && !crate::meeting_speakers::still_allowed())
            {
                rec = None;
            }
        }
        let Some(piece) = seg.feed(&frame) else {
            continue;
        };
        // Notes act on nothing, so they keep what was heard; the place where
        // audio went missing is marked in the file. Judged before it is
        // heard: hearing takes longer than the check's wait.
        let lost = gaps.hit(piece.len());
        // Captions are word for word.
        let Some(text) = transcribe_as(&whisper, &model, &piece, false) else {
            continue;
        };
        if text == last && !lost {
            continue;
        }
        last = text.clone();
        let mut opts = std::fs::OpenOptions::new();
        opts.create(true).append(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut opts, 0o600);
        let line = format!("{} {text}", chrono::Local::now().format("%H:%M:%S"));
        if let Ok(mut f) = opts.open(&notes) {
            if lost {
                let _ = writeln!(f, "[audio was lost here]");
            }
            let _ = writeln!(f, "{line}");
        }
        if let Some(r) = rec.as_mut() {
            let end = r.millis();
            r.piece(
                &line,
                end.saturating_sub(piece.len() as u64 * 1000 / RATE as u64),
                end,
            );
        }
        shown.push(text);
        if shown.len() > 2 {
            shown.remove(0);
        }
        friday(&["shell", "ipc", "captions", "put", &shown.join("\n")]);
    }
    // The audio ended on its own: what was recorded waits for `friday meeting stop`.
    if let Some(r) = rec {
        r.keep();
    }
    0
}

/// The wake word: listens to the microphone for a piece that starts with
/// "hey Friday", then asks what follows it (or, when nothing does, listens
/// for the question). Nothing is kept or sent until then.
pub fn run_wake() -> u8 {
    let Some((whisper, model)) = find_whisper() else {
        eprintln!("friday-ctl: the wake word needs voice first: friday voice setup");
        return 1;
    };
    let Some((mut frames, gaps)) = mic_frames() else {
        eprintln!("friday-ctl: couldn't open the microphone");
        return 1;
    };
    let mut seg = Segmenter::new(8, 50);
    let mut quiet_until = std::time::Instant::now();
    // A hands-free conversation: on since this moment, ends after a minute of quiet.
    let mut conversing: Option<std::time::Instant> = None;
    // When an answer was last heard being spoken (its echo is ignored).
    let mut last_spoke = std::time::Instant::now()
        .checked_sub(std::time::Duration::from_secs(60))
        .unwrap_or_else(std::time::Instant::now);
    let note = |text: &str| tell("note", text);
    // A call or meeting holds the microphone: the wake word rests meanwhile
    // (looked at every few seconds; `call-pause` off keeps it listening).
    let mut on_call: Option<&'static str> = None;
    let mut call_checked = std::time::Instant::now()
        .checked_sub(std::time::Duration::from_secs(60))
        .unwrap_or_else(std::time::Instant::now);
    // The optional pre-filter (friday voice wake): a spotter that decides which
    // pieces whisper hears. Looked at with the call check, never on its own timer.
    let mut prefilter: Option<crate::wake_spotter::Gate<crate::wake_spotter::Helper>> = None;
    let mut prefilter_wanted = false;
    let mut sync_prefilter = |gate: &mut Option<_>| {
        let want = crate::features::opt_in_on(crate::wake_spotter::SWITCH);
        if want != prefilter_wanted {
            prefilter_wanted = want;
            *gate = want.then(crate::wake_spotter::real_gate);
        }
    };
    sync_prefilter(&mut prefilter);
    while let Some(frame) = frames.next() {
        if call_checked.elapsed() > std::time::Duration::from_secs(5) {
            call_checked = std::time::Instant::now();
            sync_prefilter(&mut prefilter);
            let now = if crate::features::on("call-pause") {
                // Couldn't tell: as it was.
                call_holds_mic().unwrap_or(on_call)
            } else {
                None
            };
            match (on_call, now) {
                (None, Some(app)) => note(&format!(
                    "Paused \"Hey Friday\" while {app} uses the microphone."
                )),
                (Some(_), None) => note("Listening for \"Hey Friday\" again."),
                _ => {}
            }
            if now.is_some() && on_call.is_none() {
                conversing = None;
                // Nothing heard before the call carries over to after it.
                seg = Segmenter::new(8, 50);
            }
            on_call = now;
        }
        if on_call.is_some() {
            continue;
        }
        if conversing.is_some_and(|t| t.elapsed() > std::time::Duration::from_secs(60))
            && !crate::speech::speaking()
        {
            conversing = None;
            note("Stopped listening.");
        }
        if conversing.is_some() && crate::speech::speaking() {
            last_spoke = std::time::Instant::now();
        }
        if conversing.is_none() {
            if let Some(g) = prefilter.as_mut() {
                g.push(&frame);
                if let Some(n) = g.take_notice() {
                    note(&n);
                }
            }
        }
        let Some(piece) = seg.feed(&frame) else {
            continue;
        };
        if std::time::Instant::now() < quiet_until {
            continue;
        }
        // With the pre-filter working, only a piece it fired on goes to whisper.
        let wanted =
            crate::wake_spotter::send_to_whisper(&mut prefilter, conversing.is_some(), piece.len());
        if let Some(n) = prefilter.as_mut().and_then(|g| g.take_notice()) {
            note(&n);
        }
        if !wanted {
            continue;
        }
        // Judged when the piece ends, before anything is made of it. A spoiled
        // piece is still heard, only to tell talk meant for FRIDAY (which gets
        // the notice) from talk that was not (which gets nothing); its words
        // are never used.
        let gapped = gaps.hit(piece.len());
        let Some(text) = transcribe(&whisper, &model, &piece) else {
            continue;
        };
        // Its own voice can still be in the piece just after it stopped speaking.
        let echo = crate::speech::speaking()
            || last_spoke.elapsed() < std::time::Duration::from_millis(1500);
        let said = heard(&text, conversing.is_some(), echo);
        // Audio went missing in what was said: not a wake word, a stop or a
        // question, whatever it sounds like. Talk that was not for FRIDAY
        // (an ignored piece) is passed over without a word.
        if gapped && !matches!(said, Heard::Ignore) {
            note(MISSED);
            continue;
        }
        let (rest, follow_up) = match said {
            Heard::Ignore => continue,
            Heard::Start => {
                conversing = Some(std::time::Instant::now());
                note("Listening: just talk. Say \"stop listening\" to end.");
                seg = Segmenter::new(8, 50);
                continue;
            }
            Heard::Stop => {
                crate::speech::stop_running();
                conversing = None;
                note("Stopped listening.");
                continue;
            }
            Heard::Interrupt(rest) => {
                crate::speech::stop_running();
                // "Hey Friday, stop" (or wait/pause/cancel) only stops the speech.
                let plain_rest = rest
                    .trim()
                    .to_lowercase()
                    .trim_matches(|c: char| !c.is_alphanumeric())
                    .to_string();
                if matches!(
                    plain_rest.as_str(),
                    "stop"
                        | "quiet"
                        | "be quiet"
                        | "enough"
                        | "wait"
                        | "hold on"
                        | "pause"
                        | "cancel"
                ) {
                    continue;
                }
                (rest, conversing.is_some())
            }
            Heard::Ask(rest) => (rest, conversing.is_some()),
        };
        if conversing.is_some() {
            conversing = Some(std::time::Instant::now());
        }
        let mut question = rest;
        if question.trim().is_empty() {
            note("Listening…");
            // The question: the next piece, if it starts within 8 seconds.
            let mut ask = seg.continuing(12, 150);
            let mut waited = 0;
            question = String::new();
            let mut missed = false;
            for f in frames.by_ref() {
                waited += 1;
                if let Some(p) = ask.feed(&f) {
                    missed = gaps.hit(p.len());
                    if !missed {
                        question = transcribe(&whisper, &model, &p).unwrap_or_default();
                    }
                    break;
                }
                if waited > 80 + 150 {
                    break;
                }
            }
            if missed {
                note(MISSED);
                quiet_until = std::time::Instant::now() + std::time::Duration::from_secs(3);
                seg = Segmenter::new(8, 50);
                continue;
            }
        }
        // "Cancel that", "no, I meant X", "resume": for a task that is running
        // (voice-steer); anything else, or nothing running, is asked as usual.
        #[cfg(not(windows))]
        if !question.trim().is_empty()
            && crate::voice_task::parse(&question).is_some()
            && crate::voice_task::spoken(&question, echo).is_some()
        {
            quiet_until = std::time::Instant::now() + std::time::Duration::from_secs(3);
            seg = Segmenter::new(8, 50);
            continue;
        }
        if !question.trim().is_empty() {
            // On its own thread: the answer streams for a while, and the
            // microphone's pipe mustn't back up meanwhile. In a conversation
            // each question follows on from the last answer.
            std::thread::spawn(move || tell(if follow_up { "followup" } else { "ask" }, &question));
        }
        quiet_until = std::time::Instant::now() + std::time::Duration::from_secs(3);
        seg = Segmenter::new(8, 50);
    }
    0
}

/// Apps whose holding the microphone means a call or a meeting (browsers
/// included: a site with the microphone is nearly always one).
const CALL_APPS: &[&str] = &[
    "zoom", "teams", "slack", "discord", "webex", "skype", "signal", "telegram", "whatsapp",
    "element", "jitsi", "firefox", "chrome", "chromium", "brave", "zen", "vivaldi", "msedge",
];

/// The call app (as named in `CALL_APPS`) found in `name`, if any.
fn call_app(name: &str) -> Option<&'static str> {
    let name = name.to_lowercase();
    CALL_APPS.iter().copied().find(|a| name.contains(a))
}

/// The call app recording from the microphone now, in `pw-dump`'s JSON: a
/// running input stream of one of `CALL_APPS`.
pub fn call_in_pw_dump(json: &str) -> Option<&'static str> {
    let nodes: Vec<serde_json::Value> = serde_json::from_str(json).ok()?;
    nodes.iter().find_map(|n| {
        let props = &n["info"]["props"];
        if props["media.class"] != "Stream/Input/Audio" || n["info"]["state"] != "running" {
            return None;
        }
        let who = format!(
            "{} {}",
            props["application.process.binary"].as_str().unwrap_or(""),
            props["application.name"].as_str().unwrap_or("")
        );
        call_app(&who)
    })
}

/// The call app using the microphone now, in `reg query … microphone /s`
/// (Windows' own privacy record): an app's key whose `LastUsedTimeStop` is 0,
/// started in the last 12 hours (an app that crashed mid-call never writes
/// its stop). `now` is the time as a FILETIME. Only the program's own name
/// counts, never its folders or FRIDAY itself.
pub fn call_in_reg(text: &str, now: u64) -> Option<&'static str> {
    let (mut name, mut started) = (String::new(), 0u64);
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with("HKEY_") {
            name = line.rsplit(['\\', '#']).next().unwrap_or("").to_lowercase();
            started = 0;
        } else if line.starts_with("LastUsedTimeStart") {
            started = line
                .rsplit("0x")
                .next()
                .and_then(|h| u64::from_str_radix(h, 16).ok())
                .unwrap_or(0);
        } else if line.starts_with("LastUsedTimeStop")
            && line.ends_with(" 0x0")
            && !name.starts_with("friday")
            && now.saturating_sub(started) < 12 * 3600 * 10_000_000
        {
            if let Some(app) = call_app(&name) {
                return Some(app);
            }
        }
    }
    None
}

/// The call app using the microphone now, so the wake word pauses for it:
/// `Some(None)` when none is, `None` when it couldn't be told.
fn call_holds_mic() -> Option<Option<&'static str>> {
    #[cfg(windows)]
    {
        let mut cmd = std::process::Command::new("reg");
        std::os::windows::process::CommandExt::creation_flags(&mut cmd, 0x0800_0000);
        let out = cmd
            .args([
                "query",
                r"HKCU\Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\microphone",
                "/s",
            ])
            .output()
            .ok()?;
        // Now as a FILETIME: 100 ns steps since 1601.
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .ok()?
            .as_nanos() as u64
            / 100
            + 116_444_736_000_000_000;
        out.status
            .success()
            .then(|| call_in_reg(&String::from_utf8_lossy(&out.stdout), now))
    }
    #[cfg(not(windows))]
    {
        let out = std::process::Command::new("timeout")
            .args(["3", "pw-dump"])
            .stderr(std::process::Stdio::null())
            .output()
            .ok()?;
        let json = String::from_utf8_lossy(&out.stdout);
        // A timeout or a PipeWire restart: not known, not "no call".
        serde_json::from_str::<serde_json::Value>(&json).ok()?;
        Some(call_in_pw_dump(&json))
    }
}

/// What the wake word heard, handed on: on Linux a notification or `friday
/// ask` (`--follow-up` in a conversation); on Windows a line `<kind>\t<text>`
/// for the tray, which asks it.
fn tell(kind: &str, text: &str) {
    #[cfg(windows)]
    {
        use std::io::Write;
        let mut out = std::io::stdout().lock();
        let _ = writeln!(out, "{kind}\t{}", text.replace(['\n', '\t'], " "));
        let _ = out.flush();
    }
    #[cfg(not(windows))]
    match tell_command(kind, text) {
        None => {
            crate::notify::send(&["-a", "FRIDAY", "-t", "4000", "--"], "FRIDAY", text);
        }
        Some(mut cmd) => {
            let _ = cmd.status();
        }
    }
}

/// The `friday ask` that hands on what was heard (`None`: a note is only
/// shown). Built here, and only here, so the test sees what `tell` runs.
#[cfg(not(windows))]
fn tell_command(kind: &str, text: &str) -> Option<std::process::Command> {
    match kind {
        "note" => None,
        "followup" => Some(friday_command(&["ask", "--follow-up", text])),
        _ => Some(friday_command(&["ask", text])),
    }
}

/// Where captions' notes are kept: `captions/<date>-<time>.txt` under
/// FRIDAY's data directory.
pub fn notes_file(now: chrono::DateTime<chrono::Local>) -> std::path::PathBuf {
    std::env::var_os("XDG_DATA_HOME")
        .filter(|v| !v.is_empty())
        .map(std::path::PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".local/share"))
        })
        .unwrap_or_else(|| "/tmp".into())
        .join("friday/captions")
        .join(format!("{}.txt", now.format("%Y-%m-%d-%H%M")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(not(windows))]
    #[test]
    fn what_tell_hands_on_is_asked_as_untyped_text() {
        assert!(tell_command("note", "a note").is_none());
        for (kind, args) in [
            ("ask", vec!["ask", "what time is it"]),
            ("followup", vec!["ask", "--follow-up", "and tomorrow?"]),
        ] {
            let text = args.last().unwrap();
            let cmd = tell_command(kind, text).expect("an ask");
            let untyped = cmd
                .get_envs()
                .any(|(k, v)| k == "FRIDAY_UNTYPED" && v == Some(std::ffi::OsStr::new("1")));
            assert!(
                untyped,
                "{kind}: the wake/caption ask must not be marked typed"
            );
            let got: Vec<_> = cmd
                .get_args()
                .map(|a| a.to_string_lossy().to_string())
                .collect();
            assert_eq!(got, args, "{kind}");
        }
    }

    #[test]
    fn a_recording_is_read_back_even_with_an_unfinished_header() {
        let samples: Vec<i16> = (0..1000).map(|i| (i * 7 - 3000) as i16).collect();
        let good = wav_bytes(&samples);
        assert_eq!(wav_samples(&good).unwrap(), samples);
        // pw-record killed mid-stream: the data size is zero, or more than there is.
        let mut open = good.clone();
        open[40..44].copy_from_slice(&0u32.to_le_bytes());
        assert_eq!(wav_samples(&open).unwrap(), samples);
        open[40..44].copy_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(wav_samples(&open).unwrap(), samples);
        // A header with extra chunks before the data is walked.
        let mut extra = good[..36].to_vec();
        extra.extend_from_slice(b"LIST");
        extra.extend_from_slice(&4u32.to_le_bytes());
        extra.extend_from_slice(b"abcd");
        extra.extend_from_slice(&good[36..]);
        assert_eq!(wav_samples(&extra).unwrap(), samples);
        // Not a recording this program makes: stereo, 48 kHz, or not a WAV.
        let mut stereo = good.clone();
        stereo[22..24].copy_from_slice(&2u16.to_le_bytes());
        assert!(wav_samples(&stereo).is_none());
        let mut fast = good.clone();
        fast[24..28].copy_from_slice(&48_000u32.to_le_bytes());
        assert!(wav_samples(&fast).is_none());
        assert!(wav_samples(b"not a wav at all").is_none());
        assert!(wav_samples(&[]).is_none());
    }

    #[test]
    fn a_call_app_holding_the_microphone_is_found() {
        let dump = r#"[
          {"type":"PipeWire:Interface:Node","info":{"state":"running","props":{"media.class":"Stream/Input/Audio","application.process.binary":"pw-record","application.name":"pw-record"}}},
          {"type":"PipeWire:Interface:Node","info":{"state":"idle","props":{"media.class":"Stream/Input/Audio","application.process.binary":"zoom"}}},
          {"type":"PipeWire:Interface:Node","info":{"state":"running","props":{"media.class":"Stream/Output/Audio","application.process.binary":"firefox"}}}
        ]"#;
        assert_eq!(
            call_in_pw_dump(dump),
            None,
            "FRIDAY's own recording, an idle call, a tab playing sound"
        );
        let call = dump.replace(r#""state":"idle""#, r#""state":"running""#);
        assert_eq!(call_in_pw_dump(&call), Some("zoom"));

        let reg = r"
HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\microphone\NonPackaged\C:#Program Files#FRIDAY#friday-ctl.exe
    LastUsedTimeStart    REG_QWORD    0x1db3c
    LastUsedTimeStop    REG_QWORD    0x0
HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\microphone\MSTeams_8wekyb3d8bbwe
    LastUsedTimeStart    REG_QWORD    0x1db3c
    LastUsedTimeStop    REG_QWORD    0x1db3d
";
        let now = 0x1db3c + 3600 * 10_000_000;
        assert_eq!(
            call_in_reg(reg, now),
            None,
            "FRIDAY itself, and a call that ended"
        );
        assert_eq!(
            call_in_reg(&reg.replace("0x1db3d", "0x0"), now),
            Some("teams")
        );
        let later = 0x1db3c + 13 * 3600 * 10_000_000;
        assert_eq!(
            call_in_reg(&reg.replace("0x1db3d", "0x0"), later),
            None,
            "a stop never written"
        );
        let zen_user = reg.replace(
            "C:#Program Files#FRIDAY#",
            "C:#Users#Zenaida#AppData#Local#FRIDAY#",
        );
        assert_eq!(
            call_in_reg(&zen_user, now),
            None,
            "folder names don't count"
        );
    }

    #[test]
    fn fillers_go_and_the_sentence_stays() {
        assert_eq!(drop_fillers("So, um, open Firefox"), "So, open Firefox");
        assert_eq!(
            drop_fillers("um open firefox uh please"),
            "Open firefox please"
        );
        assert_eq!(drop_fillers("Umbrella or summary"), "Umbrella or summary");
        assert_eq!(drop_fillers("Uh."), "");
        assert_eq!(drop_fillers("I think so, um."), "I think so.");
        assert_eq!(drop_fillers("a 10 mm bolt"), "a 10 mm bolt");
    }

    #[test]
    fn the_dictionary_teaches_words_and_fixes_what_was_heard() {
        let dict = Dictionary::parse(
            "# my words\nKubernetes\nSreevarsh => Sreevarshan\ncube cuddle => kubectl\n=> nothing\n",
        );
        assert_eq!(dict.words, vec!["Kubernetes".to_string()]);
        assert_eq!(dict.fixes.len(), 2);
        assert_eq!(
            dict.apply("Run cube cuddle get pods, then CUBE CUDDLE logs."),
            "Run kubectl get pods, then kubectl logs."
        );
        assert_eq!(dict.apply("cubes cuddle"), "cubes cuddle");
        assert_eq!(dict.apply("(cube cuddle get pods)"), "(kubectl get pods)");
    }

    fn tone(level: i16) -> Vec<i16> {
        (0..FRAME)
            .map(|i| if i % 2 == 0 { level } else { -level })
            .collect()
    }

    /// What this laptop's microphone does on a cold start (measured with
    /// pw-record): the first second is a huge DC step that decays, about 0.2 s
    /// time constant, before the room's own faint noise (rms ~800) remains.
    fn cold_start_frame(index: usize) -> Vec<i16> {
        (0..FRAME)
            .map(|i| {
                let t = (index * FRAME + i) as f64 / RATE as f64;
                let dc = (60_000.0 * (-t / 0.2).exp()).min(32_767.0);
                let noise = if i % 2 == 0 { 800.0 } else { -800.0 };
                (dc + noise).clamp(-32_768.0, 32_767.0) as i16
            })
            .collect()
    }

    #[test]
    fn a_microphone_that_starts_with_a_dc_burst_still_hears_the_first_words() {
        let mut seg = Segmenter::new(6, 80);
        for i in 0..14 {
            assert!(seg.feed(&cold_start_frame(i)).is_none());
        }
        // Speech (rms 4000 over the same faint noise) starts 1.4 s in.
        let mut piece = None;
        for i in 0..10 {
            if let Some(p) = seg.feed(&tone(4000)) {
                piece = Some(p);
            }
            let _ = i;
        }
        for _ in 0..8 {
            if let Some(p) = seg.feed(&cold_start_frame(40)) {
                piece = Some(p);
            }
        }
        assert!(
            piece.is_some(),
            "the first words after a cold start were missed"
        );
    }

    /// Real recordings: FRIDAY_NOISE_WAVS="a.wav:b.wav" (16 kHz mono, room noise
    /// only, started cold) must give no piece; cargo test -- --ignored real_room
    #[test]
    #[ignore]
    fn real_room_noise_after_a_cold_start_gives_no_piece() {
        for f in std::env::var("FRIDAY_NOISE_WAVS").unwrap().split(':') {
            let wav = std::fs::read(f).unwrap();
            let samples: Vec<i16> = wav[44..]
                .chunks_exact(2)
                .map(|b| i16::from_le_bytes([b[0], b[1]]))
                .collect();
            let mut seg = Segmenter::new(6, 80);
            let pieces = samples
                .chunks_exact(FRAME)
                .filter_map(|c| seg.feed(c))
                .count();
            println!("{f}: floor {:.0}, pieces {pieces}", seg.floor);
            assert_eq!(pieces, 0, "{f} made a piece out of room noise");
        }
    }

    #[test]
    fn a_conversation_starts_stops_and_needs_no_wake_word_in_between() {
        assert_eq!(
            heard("Hey Friday, keep listening.", false, false),
            Heard::Start
        );
        assert_eq!(heard("Okay Friday let's talk", false, false), Heard::Start);
        assert_eq!(
            heard("what time is it in Tokyo", false, false),
            Heard::Ignore
        );
        assert_eq!(
            heard("What time is it in Tokyo?", true, false),
            Heard::Ask("What time is it in Tokyo?".into())
        );
        assert_eq!(heard("Stop listening.", true, false), Heard::Stop);
        assert_eq!(heard("Thanks, that's all!", true, false), Heard::Stop);
        assert_eq!(
            heard("Hey Friday, stop listening", true, false),
            Heard::Stop
        );
        assert_eq!(heard("Hey Friday, stop listening", true, true), Heard::Stop);
        assert_eq!(
            heard("hey friday what is rust", false, false),
            Heard::Ask("what is rust".into())
        );
    }

    #[test]
    fn while_friday_speaks_only_the_wake_word_counts() {
        // Its own voice through the microphone isn't a question.
        assert_eq!(
            heard("The capital of Peru is Lima.", true, true),
            Heard::Ignore
        );
        assert_eq!(
            heard("Hey Friday, stop", true, true),
            Heard::Interrupt("stop".into())
        );
        assert_eq!(
            heard("Hey Friday", false, true),
            Heard::Interrupt(String::new())
        );
    }

    #[test]
    fn a_spoken_piece_is_cut_out_with_a_little_before_it() {
        let mut s = Segmenter::new(5, 50);
        let mut got = Vec::new();
        // A second of calibration, then the room.
        for _ in 0..14 {
            assert!(s.feed(&tone(20)).is_none());
        }
        for _ in 0..8 {
            assert!(s.feed(&tone(4000)).is_none());
        }
        for _ in 0..5 {
            got.extend(s.feed(&tone(20)));
        }
        assert_eq!(got.len(), 1);
        // 3 frames before, 8 spoken, 5 of pause.
        assert_eq!(got[0].len() / FRAME, 16);
    }

    #[test]
    fn a_click_is_not_a_piece_and_a_long_one_is_cut() {
        let mut s = Segmenter::new(3, 10);
        for _ in 0..12 {
            s.feed(&tone(20));
        }
        s.feed(&tone(5000));
        let click = (0..3).filter_map(|_| s.feed(&tone(20))).count();
        assert_eq!(click, 0);
        let mut pieces = 0;
        for _ in 0..25 {
            pieces += s.feed(&tone(5000)).is_some() as usize;
        }
        assert!(pieces >= 2, "{pieces}");
    }

    #[test]
    fn a_continuing_segmenter_hears_at_once_and_a_cut_tail_may_be_short() {
        let mut first = Segmenter::new(3, 10);
        for _ in 0..14 {
            first.feed(&tone(20));
        }
        // No second of calibration: speech right away is heard.
        let mut next = first.continuing(3, 10);
        let mut pieces = 0;
        for _ in 0..6 {
            pieces += next.feed(&tone(4000)).is_some() as usize;
        }
        for _ in 0..4 {
            pieces += next.feed(&tone(20)).is_some() as usize;
        }
        assert_eq!(pieces, 1);
        // A long piece is cut at 10 frames; two more spoken frames after the
        // cut still make a piece.
        let mut long = first.continuing(3, 10);
        let mut got = 0;
        for _ in 0..10 {
            got += long.feed(&tone(4000)).is_some() as usize;
        }
        for _ in 0..2 {
            got += long.feed(&tone(4000)).is_some() as usize;
        }
        for _ in 0..3 {
            got += long.feed(&tone(20)).is_some() as usize;
        }
        assert_eq!(got, 2);
    }

    #[test]
    fn a_noisy_room_raises_the_bar() {
        let mut s = Segmenter::new(3, 50);
        for _ in 0..40 {
            assert!(s.feed(&tone(600)).is_none());
        }
        // The same level is the room, not speech.
        assert!(s.feed(&tone(700)).is_none() && !s.speaking);
    }

    #[test]
    fn the_wav_has_a_proper_header() {
        let w = wav_bytes(&[1, -1, 2]);
        assert_eq!(&w[..4], b"RIFF");
        assert_eq!(&w[8..16], b"WAVEfmt ");
        assert_eq!(
            u32::from_le_bytes(w[24..28].try_into().unwrap()),
            RATE as u32
        );
        assert_eq!(u32::from_le_bytes(w[40..44].try_into().unwrap()), 6);
        assert_eq!(w.len(), 50);
    }

    #[test]
    fn whispers_markers_are_dropped() {
        assert_eq!(clean_text(" [BLANK_AUDIO]\n"), "");
        assert_eq!(
            clean_text("Hello (music) there\n  friend [x] "),
            "Hello there friend"
        );
        assert_eq!(clean_text(" you\n"), "");
        assert_eq!(clean_text("Thank you"), "Thank you");
    }

    #[test]
    fn only_hey_friday_wakes_it() {
        assert_eq!(
            wake_phrase("Hey Friday, what time is it?").as_deref(),
            Some("what time is it?")
        );
        assert_eq!(wake_phrase("okay friday").as_deref(), Some(""));
        assert_eq!(
            wake_phrase("Hey, Friday! open the settings").as_deref(),
            Some("open the settings")
        );
        assert_eq!(wake_phrase("see you on Friday"), None);
        assert_eq!(wake_phrase("Friday is the day"), None);
        assert_eq!(wake_phrase("hey there friday"), None);
        assert_eq!(wake_phrase(""), None);
    }

    #[test]
    fn notes_are_named_by_time() {
        let t = chrono::TimeZone::with_ymd_and_hms(&chrono::Local, 2026, 11, 20, 9, 5, 0).unwrap();
        assert!(notes_file(t).ends_with("friday/captions/2026-11-20-0905.txt"));
    }

    #[test]
    fn a_hold_records_until_the_key_is_let_go() {
        let reads = std::cell::Cell::new(0);
        let got = record_with(
            || {
                reads.set(reads.get() + 1);
                Some(vec![1; 100])
            },
            || reads.get() >= 3,
            10_000,
        );
        // Three reads while held, one more for what came in meanwhile.
        assert_eq!(got.len(), 400);
    }

    #[cfg(unix)]
    #[test]
    fn a_release_is_a_tap_by_the_word_in_the_decide_file() {
        let dir = std::env::temp_dir().join(format!("friday-decide-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mark = dir.join("mode");
        let mark = mark.to_str().unwrap();
        // No file given: every release is a hold's.
        assert!(!release_is_tap(None));
        // The release's own claim, "tap", is a tap; the timer's or recorder's "hold" is not.
        std::fs::write(mark, "tap\n").unwrap();
        assert!(release_is_tap(Some(mark)));
        std::fs::write(mark, "hold\n").unwrap();
        assert!(!release_is_tap(Some(mark)));
        // The claim that comes a moment after the stop flag is waited for, not guessed.
        std::fs::remove_file(mark).unwrap();
        let late = mark.to_string();
        let writer = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(100));
            std::fs::write(late, "hold\n").unwrap();
        });
        assert!(!release_is_tap(Some(mark)));
        writer.join().unwrap();
        // No claim at all (folder gone): nothing is kept.
        let _ = std::fs::remove_dir_all(&dir);
        assert!(release_is_tap(Some(mark)));
    }

    #[cfg(unix)]
    #[test]
    fn the_recorder_claims_hold_when_the_delay_is_over_without_a_release() {
        let dir = std::env::temp_dir().join(format!("friday-claim-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let stop = dir.join("stop");
        let mode = dir.join("mode");
        let now = std::time::SystemTime::now();
        let soon = now + std::time::Duration::from_secs(30);
        let mut w = PressWatch::new(stop.to_str().unwrap(), mode.to_str(), Some(soon));
        // Not over yet: held, nothing claimed, and a wait to the known moment.
        assert!(matches!(w.state(), PressState::Held));
        assert!(!mode.exists());
        assert!(w.claim_in().is_some_and(|ms| ms > 25_000));
        // Over (a recorder that started late, or a timer that did): hold is claimed.
        let mut w = PressWatch::new(stop.to_str().unwrap(), mode.to_str(), Some(now));
        assert!(matches!(w.state(), PressState::Held));
        assert_eq!(std::fs::read_to_string(&mode).unwrap(), "hold\n");
        assert!(w.claim_in().is_none());
        // The release's word is never overwritten, and a stop it has made is not claimed over.
        std::fs::write(&mode, "tap\n").unwrap();
        let mut w = PressWatch::new(stop.to_str().unwrap(), mode.to_str(), Some(now));
        assert!(matches!(w.state(), PressState::Held));
        assert_eq!(std::fs::read_to_string(&mode).unwrap(), "tap\n");
        std::fs::remove_file(&mode).unwrap();
        std::fs::write(&stop, "").unwrap();
        let mut w = PressWatch::new(stop.to_str().unwrap(), mode.to_str(), Some(now));
        assert!(matches!(w.state(), PressState::Stopped));
        assert!(!mode.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_fake_microphone_plays_in_real_time_and_misses_what_came_before_it_opened() {
        let dir = std::env::temp_dir().join(format!("friday-fakemic-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // A second of a constant at 8 kHz: brought to 16 kHz, twice as long as it has samples.
        let wav = dir.join("a.wav");
        let pcm = crate::speech::Pcm {
            rate: 8_000,
            samples: vec![1_000; 8_000],
        };
        std::fs::write(&wav, crate::speech::write_wav(&pcm)).unwrap();
        // Only a regular file: a directory (or, on Unix, a pipe or a device) is no microphone.
        let now = std::time::SystemTime::now();
        assert!(FakeMic::open_at(&dir, None, now).is_none());
        #[cfg(unix)]
        assert!(FakeMic::open_at(Path::new("/dev/null"), None, now).is_none());
        // The clock is given, not read: it began 300 ms before this recorder opened.
        let t0 = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_000);
        let ms = |n| t0 + std::time::Duration::from_millis(n);
        let mic = FakeMic::open_at(&wav, Some(t0), ms(300)).unwrap();
        assert_eq!(mic.samples.len(), 16_000);
        // 100 ms later: exactly 1600 samples, none of the first 300 ms.
        let got = mic.read_at(ms(400));
        assert_eq!(got.len(), 1_600);
        assert!(got.iter().all(|s| *s == 1_000));
        // After the WAV's end: silence, still keeping up with the clock.
        let tail = mic.read_at(ms(1_300));
        assert_eq!(tail.len(), 14_400);
        assert!(tail[tail.len() - 1_000..].iter().all(|s| *s == 0));
        // Reading again at the same moment gives nothing, and the clock never runs backwards.
        assert!(mic.read_at(ms(1_300)).is_empty());
        assert!(mic.read_at(ms(100)).is_empty());
        // A file that cannot be read, or is too big, is a microphone that cannot be opened.
        assert!(FakeMic::open_at(&dir.join("none.wav"), None, ms(0)).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn what_the_tray_says_is_kept_and_a_close_without_end_is_not_an_end() {
        let a = HoldSignal::default();
        a.update(|s| s.open = true);
        assert!(a.wait_open());
        a.update(|s| s.hold = true);
        a.update(|s| s.gone = true);
        // Hold was said before stdin closed: it stays a hold, but there was no end.
        assert!(a.wait_hold());
        assert!(!a.wait_end());
        let b = HoldSignal::default();
        b.update(|s| s.gone = true);
        assert!(!b.wait_open());
        assert!(!b.wait_hold());
        let c = HoldSignal::default();
        c.update(|s| {
            s.hold = true;
            s.end = true;
        });
        assert!(c.wait_open() && c.wait_hold() && c.wait_end());
    }

    #[test]
    fn a_hold_stops_at_its_longest() {
        let got = record_with(|| Some(vec![1; 300]), || false, 1_000);
        assert_eq!(got.len(), 1_000);
    }

    #[test]
    fn a_microphone_that_goes_away_ends_the_hold() {
        let n = std::cell::Cell::new(0);
        let got = record_with(
            || {
                n.set(n.get() + 1);
                (n.get() < 3).then(|| vec![1; 10])
            },
            || false,
            10_000,
        );
        assert_eq!(got.len(), 20);
    }

    #[test]
    fn the_downloads_are_pinned_by_full_digests() {
        for (_, url, sha) in [MODEL, WHISPER_WIN, VAD_MODEL] {
            assert!(url.starts_with("https://"));
            assert_eq!(sha.len(), 64);
            assert!(sha.chars().all(|c| c.is_ascii_hexdigit()));
        }
        // The model at a fixed revision, not whatever "main" is today.
        assert!(!MODEL.1.contains("/main/"));
        assert!(!VAD_MODEL.1.contains("/main/"));
    }

    #[cfg(unix)]
    #[test]
    fn an_engine_that_cannot_run_falls_back_to_whisper() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("friday-fallback-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("bin")).unwrap();
        let script = |name: &str, body: &str| {
            let p = dir.join(name);
            std::fs::write(&p, format!("#!/bin/sh\n{body}\n")).unwrap();
            std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
            p
        };
        let model = dir.join("model");
        std::fs::create_dir_all(&model).unwrap();
        let whisper = (script("whisper-cli", "echo from whisper"), dir.join("ggml"));
        let piece = vec![1000i16; FRAME * 5];
        let say = |text: &str| {
            script(
                "bin/sherpa-onnx-offline",
                &format!("echo '{{\"text\": \"{text}\"}}'"),
            )
        };
        // The engine hears: whisper is not asked.
        let engine = say("from moonshine");
        let asked = std::cell::Cell::new(false);
        let text = transcribe_engine(&engine, &model, &piece, false, || {
            asked.set(true);
            Some(whisper.clone())
        });
        assert_eq!(text.as_deref(), Some("from moonshine"));
        assert!(!asked.get());
        // The engine ran and heard no words: that is the answer, not a failure.
        let engine = say("");
        let text = transcribe_engine(&engine, &model, &piece, false, || {
            asked.set(true);
            Some(whisper.clone())
        });
        assert_eq!(text, None);
        assert!(!asked.get());
        // The engine crashes: whisper.cpp hears it, and with no whisper there is nothing.
        let engine = script("bin/sherpa-onnx-offline", "exit 1");
        let text = transcribe_engine(&engine, &model, &piece, false, || Some(whisper.clone()));
        assert_eq!(text.as_deref(), Some("from whisper"));
        assert_eq!(
            transcribe_engine(&engine, &model, &piece, false, || None),
            None
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn a_piece_with_no_voice_never_reaches_whisper() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("friday-vad-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let script = |name: &str, body: &str| {
            let p = dir.join(name);
            std::fs::write(&p, format!("#!/bin/sh\n{body}\n")).unwrap();
            std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
            p
        };
        let ran = dir.join("whisper-ran");
        let whisper = script(
            "whisper-cli",
            &format!("touch {}; echo hello there", ran.display()),
        );
        let model = dir.join("ggml-base.en.bin");
        std::fs::write(&model, b"m").unwrap();
        let piece = vec![1000i16; FRAME * 5];
        // No detector beside it: whisper as before.
        assert_eq!(
            transcribe_as(&whisper, &model, &piece, false).as_deref(),
            Some("hello there")
        );
        std::fs::write(dir.join(VAD_MODEL.0), b"v").unwrap();
        script(
            "whisper-vad-speech-segments",
            "echo 'Detected 0 speech segments:'",
        );
        let _ = std::fs::remove_file(&ran);
        assert_eq!(transcribe_as(&whisper, &model, &piece, false), None);
        assert!(!ran.exists(), "whisper ran on a piece with no voice");
        script(
            "whisper-vad-speech-segments",
            "echo 'Detected 1 speech segments:'",
        );
        assert_eq!(
            transcribe_as(&whisper, &model, &piece, false).as_deref(),
            Some("hello there")
        );
        // A detector that fails doesn't drop what was said.
        script("whisper-vad-speech-segments", "exit 1");
        assert_eq!(
            transcribe_as(&whisper, &model, &piece, false).as_deref(),
            Some("hello there")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_speech_detector_s_count_is_read() {
        let found = "\nDetected 2 speech segments:\nSpeech segment 0: start = 0.10, end = 1.20\n";
        assert_eq!(speech_segments(found), Some(2));
        assert_eq!(speech_segments("Detected 0 speech segments:\n"), Some(0));
        // Anything else is not a "no": the piece goes to whisper as before.
        assert_eq!(speech_segments("error: failed to detect speech"), None);
        assert_eq!(speech_segments(""), None);
    }

    #[test]
    fn continues_detects_unfinished_pieces_and_lets_normal_ones_finish() {
        // Continuing endings: connectors, trailing punctuation, trailing fillers.
        for s in [
            "Open the browser and",
            "I was going to, um.",
            "Check the logs because",
            "Tell me about the",
            "Open it with",
            "I want to check,",
            "Well...",
            "Actually…",
            "Wait a second—",
            "I meant -",
            "Do this OR.",
            "So, uh",
        ] {
            assert!(continues(s), "expected continues({s:?}) = true");
        }
        // Normal endings.
        for s in [
            "What time is it in Tokyo?",
            "Open the browser now.",
            "Run the tests please!",
        ] {
            assert!(!continues(s), "expected continues({s:?}) = false");
        }
        // One- and two-word pieces vs short commands.
        assert!(continues("Open"));
        assert!(continues("Check it"));
        assert!(continues("Python"));
        assert!(!continues("Stop"));
        assert!(!continues("yes."));
        assert!(!continues("NO!"));
        assert!(!continues("Cancel"));
        assert!(!continues("Thank you."));
        // Empty and filler-only strings.
        assert!(!continues(""));
        assert!(!continues("   "));
        assert!(!continues("um"));
        assert!(!continues("..."));
    }

    #[test]
    fn backchannels_and_markers_do_not_interrupt_but_real_words_and_wait_do() {
        // Backchannels alone.
        for s in [
            "mm-hm",
            "MHM.",
            "uh-huh!",
            "Yeah",
            "yep",
            "  Okay, ok  ",
            "right",
            "I see.",
            "Got it!",
            "sure",
            "hmm",
            "yeah, okay, sure",
        ] {
            assert!(is_backchannel(s), "expected is_backchannel({s:?}) = true");
        }
        // Non-speech markers.
        for s in [
            "[cough]",
            "(coughs)",
            "[laughter]",
            "[noise]",
            "[breath]",
            "[cough] yeah",
        ] {
            assert!(is_backchannel(s), "expected is_backchannel({s:?}) = true");
        }
        // Mixed with real words.
        assert!(!is_backchannel("yeah, what about Rust?"));
        assert!(!is_backchannel("I see the problem now"));
        assert!(!is_backchannel("okay tell me more"));
        // Always-stop words, alone or mixed with backchannels.
        for s in [
            "wait",
            "WAIT",
            "stop",
            "hold on",
            "no",
            "pause",
            "cancel",
            "yeah, wait",
            "okay hold on",
            "[cough] stop",
        ] {
            assert!(!is_backchannel(s), "expected is_backchannel({s:?}) = false");
        }
        // Empty / punctuation only.
        assert!(!is_backchannel(""));
        assert!(!is_backchannel("   "));
        assert!(!is_backchannel("..."));
    }

    #[test]
    fn heard_ignores_backchannels_while_speaking_but_stops_on_wait() {
        assert_eq!(heard("Hey Friday, yeah", true, true), Heard::Ignore);
        assert_eq!(heard("Okay Friday, mm-hm", false, true), Heard::Ignore);
        assert_eq!(
            heard("Hey Friday, wait", true, true),
            Heard::Interrupt("wait".into())
        );
        assert_eq!(
            heard("Hey Friday, hold on", false, true),
            Heard::Interrupt("hold on".into())
        );
    }

    fn push_piece(frames: &mut Vec<Vec<i16>>, speech_len: usize, quiet_after: usize) {
        frames.extend(std::iter::repeat_n(tone(4000), speech_len));
        frames.extend(std::iter::repeat_n(tone(20), quiet_after));
    }

    #[test]
    fn answer_joins_continuing_pieces_up_to_three_and_stops_on_normal_ending() {
        // Calibration + 2 quiet frames, piece 1 (8 spoken + 6 hang), 4 quiet frames (<2s),
        // piece 2 (8 spoken + 6 hang), 4 quiet frames, piece 3, 4 quiet frames, piece 4.
        let mut frames = vec![tone(20); CALIBRATE + 2];
        push_piece(&mut frames, 8, 6);
        frames.extend(std::iter::repeat_n(tone(20), 4));
        push_piece(&mut frames, 8, 6);
        frames.extend(std::iter::repeat_n(tone(20), 4));
        push_piece(&mut frames, 8, 6);
        frames.extend(std::iter::repeat_n(tone(20), 4));
        push_piece(&mut frames, 8, 6);

        let transcripts = std::cell::RefCell::new(
            vec![
                "Open the browser and".to_string(),
                "check the logs because".to_string(),
                "they might have".to_string(),
                "extra errors.".to_string(),
            ]
            .into_iter(),
        );
        let got = answer_with(
            frames.clone().into_iter(),
            60,
            true,
            &Gaps::default(),
            || {},
            |_| transcripts.borrow_mut().next(),
        )
        .ok()
        .flatten();
        // Capped at 3 pieces.
        assert_eq!(
            got.as_deref(),
            Some("Open the browser and check the logs because they might have")
        );

        // Normal ending finishes at once without waiting for piece 2.
        let calls = std::cell::Cell::new(0);
        let got_normal = answer_with(
            frames.clone().into_iter(),
            60,
            true,
            &Gaps::default(),
            || {},
            |_| {
                calls.set(calls.get() + 1);
                Some("What time is it?".into())
            },
        )
        .ok()
        .flatten();
        assert_eq!(got_normal.as_deref(), Some("What time is it?"));
        assert_eq!(calls.get(), 1);

        // Feature off: even a continuing piece finishes at once.
        let calls_off = std::cell::Cell::new(0);
        let got_off = answer_with(
            frames.into_iter(),
            60,
            false,
            &Gaps::default(),
            || {},
            |_| {
                calls_off.set(calls_off.get() + 1);
                Some("Open the browser and".into())
            },
        )
        .ok()
        .flatten();
        assert_eq!(got_off.as_deref(), Some("Open the browser and"));
        assert_eq!(calls_off.get(), 1);
    }

    #[test]
    fn answer_stops_waiting_after_two_seconds_of_silence() {
        let mut frames = vec![tone(20); CALIBRATE + 2];
        push_piece(&mut frames, 8, 6);
        frames.extend(std::iter::repeat_n(tone(20), CONTINUE_WAIT_FRAMES + 5));
        push_piece(&mut frames, 8, 6);

        let calls = std::cell::Cell::new(0);
        let got = answer_with(
            frames.into_iter(),
            60,
            true,
            &Gaps::default(),
            || {},
            |_| {
                calls.set(calls.get() + 1);
                Some("Check the".into())
            },
        )
        .ok()
        .flatten();
        assert_eq!(got.as_deref(), Some("Check the"));
        assert_eq!(calls.get(), 1);
    }

    #[test]
    fn barge_skips_backchannels_and_stops_on_wait_or_real_speech() {
        let mut frames = vec![tone(20); CALIBRATE + 2];
        push_piece(&mut frames, 6, 8); // piece 1: backchannel
        frames.extend(std::iter::repeat_n(tone(20), 2));
        push_piece(&mut frames, 6, 8); // piece 2: stop word

        let transcripts =
            std::cell::RefCell::new(vec!["yeah".to_string(), "wait".to_string()].into_iter());
        let stopped = std::cell::Cell::new(0);
        let got = barge_with(
            frames.into_iter(),
            true,
            &Gaps::default(),
            || true,
            || stopped.set(stopped.get() + 1),
            |_| transcripts.borrow_mut().next(),
        )
        .ok()
        .flatten();
        assert_eq!(got.as_deref(), Some("wait"));
        assert_eq!(stopped.get(), 1);
    }

    /// Frames read on a clock at 100 ms each, with `lost` seconds of audio
    /// gone before frame `at` (the clock went on, the samples did not), as the
    /// frames of a microphone and the `Gaps` that judge them.
    fn simulated(
        frames: Vec<Vec<i16>>,
        loss: Option<(usize, f64)>,
    ) -> (impl Iterator<Item = Vec<i16>>, Gaps) {
        watched_at(iter_source(frames.into_iter().enumerate().map(
            move |(k, f)| {
                let lost = loss.filter(|(at, _)| k >= *at).map_or(0.0, |(_, d)| d);
                (0.1 * (k + 1) as f64 + lost, f)
            },
        )))
    }

    /// A short answer: a second of room, a piece, then quiet to read on in.
    fn a_short_answer() -> Vec<Vec<i16>> {
        let mut frames = vec![tone(20); CALIBRATE + 2];
        push_piece(&mut frames, 8, 6);
        frames.extend(std::iter::repeat_n(tone(20), 12));
        frames
    }

    #[test]
    fn a_yes_with_a_hole_in_it_is_never_a_yes() {
        let said = std::cell::Cell::new(0);
        let frames = a_short_answer();
        // First speech frame 12, last 19, the piece ends at 25 (hang 6).
        for at in [8, 12, 15, 19, 22, 25] {
            let (iter, gaps) = simulated(frames.clone(), Some((at, 0.3)));
            let got = answer_with(
                iter,
                60,
                true,
                &gaps,
                || {},
                |_| {
                    said.set(said.get() + 1);
                    Some("yes".into())
                },
            );
            assert!(got.is_err(), "a loss at frame {at}");
        }
        assert_eq!(said.get(), 0, "a spoiled piece is not even transcribed");
        // The same audio with nothing lost.
        let (iter, gaps) = simulated(frames, None);
        let got = answer_with(iter, 60, true, &gaps, || {}, |_| Some("yes".into()));
        assert_eq!(got.ok().flatten().as_deref(), Some("yes"));
    }

    #[test]
    fn a_loss_on_the_closing_read_with_nothing_after_it_is_a_gap_too() {
        let mut frames = vec![tone(20); CALIBRATE + 2];
        push_piece(&mut frames, 8, 6);
        // The recording ends with the piece's last frame, which is the one
        // that follows the loss.
        let (iter, gaps) = simulated(frames, Some((CALIBRATE + 2 + 8 + 5, 0.3)));
        let got = answer_with(iter, 60, true, &gaps, || {}, |_| Some("yes".into()));
        assert!(got.is_err());
    }

    #[test]
    fn a_loss_in_a_later_piece_of_a_turn_spoils_the_whole_turn() {
        let mut frames = vec![tone(20); CALIBRATE + 2];
        push_piece(&mut frames, 8, 6);
        frames.extend(std::iter::repeat_n(tone(20), 4));
        let second = frames.len() + 3;
        push_piece(&mut frames, 8, 6);
        frames.extend(std::iter::repeat_n(tone(20), 12));
        let (iter, gaps) = simulated(frames, Some((second, 0.3)));
        let texts = std::cell::RefCell::new(vec!["delete".to_string(), "the backup".into()]);
        let got = answer_with(
            iter,
            60,
            true,
            &gaps,
            || {},
            |_| Some(texts.borrow_mut().remove(0)),
        );
        assert!(got.is_err(), "the first piece was clean, the turn is not");
    }

    #[test]
    fn a_loss_long_before_a_piece_does_not_spoil_it() {
        let mut frames = vec![tone(20); CALIBRATE + 2 + 40];
        push_piece(&mut frames, 8, 6);
        frames.extend(std::iter::repeat_n(tone(20), 12));
        // Lost at frame 2, four seconds before the speech.
        let (iter, gaps) = simulated(frames, Some((2, 1.0)));
        let got = answer_with(iter, 60, true, &gaps, || {}, |_| Some("what time".into()));
        assert_eq!(got.ok().flatten().as_deref(), Some("what time"));
    }

    #[test]
    fn talking_over_with_a_hole_in_it_is_not_heard_or_asked() {
        for natural in [true, false] {
            let mut frames = vec![tone(20); CALIBRATE + 2];
            push_piece(&mut frames, 6, 8);
            frames.extend(std::iter::repeat_n(tone(20), 12));
            let (iter, gaps) = simulated(frames, Some((CALIBRATE + 4, 0.3)));
            let heard = std::cell::Cell::new(0);
            let stopped = std::cell::Cell::new(0);
            let got = barge_with(
                iter,
                natural,
                &gaps,
                || true,
                || stopped.set(stopped.get() + 1),
                |_| {
                    heard.set(heard.get() + 1);
                    Some("okay".into())
                },
            );
            assert!(got.is_err(), "natural turns {natural}");
            assert_eq!(heard.get(), 0, "never transcribed (natural {natural})");
            if natural {
                assert_eq!(stopped.get(), 0, "speech is not stopped for it");
            }
        }
    }

    #[cfg(unix)]
    fn feed(script: &str) -> PipeFeed {
        let mut cmd = std::process::Command::new("sh");
        cmd.args(["-c", script]);
        PipeFeed::spawn(cmd, None).unwrap()
    }

    #[cfg(unix)]
    #[test]
    fn a_stream_that_stalls_without_ending_does_not_hold_the_check_for_ever() {
        // One frame, then a recorder that goes quiet for 5 s without closing.
        let mut f = feed("head -c 3200 /dev/zero; exec sleep 5");
        assert!(matches!(f.pull(None), Pull::Frame(..)));
        let start = std::time::Instant::now();
        let deadline = friday_sensors::gap::clock_secs() + 0.3;
        assert!(matches!(f.pull(Some(deadline)), Pull::Nothing));
        assert!(start.elapsed() < std::time::Duration::from_secs(2));
        // And the verdict built on it: a raised lag with nothing coming is a gap.
        let gaps = Gaps::over(Box::new(move |d| f.pull(d)));
        {
            let mut sh = gaps.0.borrow_mut();
            sh.meter.arrive(1.0, FRAME);
            sh.meter.arrive(1.5, FRAME);
            sh.served = 2;
        }
        let start = std::time::Instant::now();
        assert!(gaps.hit(FRAME * 2));
        assert!(start.elapsed() < std::time::Duration::from_secs(2));
    }

    #[cfg(unix)]
    #[test]
    fn what_is_already_in_the_pipe_is_read_at_once_whatever_the_deadline() {
        // Six frames waiting: all are read with a deadline long past, then the
        // end of the stream is nothing.
        let mut f = feed("head -c 19200 /dev/zero");
        std::thread::sleep(std::time::Duration::from_millis(200));
        for k in 0..6 {
            assert!(matches!(f.pull(Some(0.0)), Pull::Frame(..)), "frame {k}");
        }
        assert!(matches!(f.pull(Some(0.0)), Pull::Nothing));
    }

    #[cfg(unix)]
    #[test]
    fn a_press_is_held_stopped_or_cancelled_by_its_folder() {
        let dir = std::env::temp_dir().join(format!("friday-press-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut w = PressWatch::new(dir.join("stop").to_str().unwrap(), None, None);
        assert!(matches!(w.state(), PressState::Held));
        std::fs::write(dir.join("stop"), "").unwrap();
        assert!(matches!(w.state(), PressState::Stopped));
        std::fs::write(dir.join("cancel"), "").unwrap();
        assert!(
            matches!(w.state(), PressState::Cancelled),
            "cancel beats stop"
        );
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(
            matches!(w.state(), PressState::Cancelled),
            "no folder is a cancel"
        );
    }

    #[cfg(unix)]
    #[test]
    fn the_stop_is_seen_without_a_timer_and_what_is_in_the_pipe_is_read_first() {
        let mut fds = [0 as libc::c_int; 2];
        // SAFETY: a two-int array for pipe2 to fill in.
        assert_eq!(unsafe { libc::pipe2(fds.as_mut_ptr(), libc::O_CLOEXEC) }, 0);
        // Four frames and 100 bytes are in the pipe, then the recorder waits.
        let mut cmd = std::process::Command::new("sh");
        cmd.args(["-c", "head -c 12900 /dev/zero; exec sleep 5"]);
        let mut f = PipeFeed::spawn(cmd, Some(fds[0])).unwrap();
        assert!(matches!(f.pull(None), Pull::Frame(..)));
        std::thread::sleep(std::time::Duration::from_millis(200));
        // The stop is asked while three more frames are ready: all three come
        // out before the stop is seen.
        // SAFETY: one byte written to the open write end.
        unsafe { libc::write(fds[1], b"x".as_ptr().cast(), 1) };
        for k in 0..3 {
            assert!(matches!(f.pull(None), Pull::Frame(..)), "frame {k}");
        }
        assert!(!f.stopped);
        assert!(matches!(f.pull(None), Pull::Nothing));
        assert!(f.stopped);
        assert_eq!(
            f.take_partial().len(),
            50,
            "the 100 bytes of a frame to come"
        );
        // SAFETY: closing the two ends made above.
        unsafe {
            libc::close(fds[0]);
            libc::close(fds[1]);
        }
    }

    #[cfg(unix)]
    #[test]
    fn everything_taken_at_the_release_is_counted_by_the_detector() {
        // Three frames the reader has not taken, 0.4 s of audio lost before
        // them: draining them at the release counts them, so the hold is a gap.
        let frames = vec![tone(20); 6];
        let (iter, gaps) = simulated(frames, Some((3, 0.4)));
        let mut got: Vec<i16> = Vec::new();
        for f in iter.take(3) {
            got.extend(f);
        }
        gaps.drain_into(&mut got);
        assert_eq!(got.len(), 6 * FRAME);
        assert!(gaps.judge_to(got.len() as u64));
        // The same without the loss is clean.
        let (iter, gaps) = simulated(vec![tone(20); 6], None);
        let mut got: Vec<i16> = Vec::new();
        for f in iter.take(3) {
            got.extend(f);
        }
        gaps.drain_into(&mut got);
        assert!(!gaps.judge_to(got.len() as u64));
    }
}
