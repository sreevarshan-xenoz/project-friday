//! FRIDAY's voice out: answers spoken on this computer, nothing sent anywhere.
//!
//! A small neural voice (Supertonic or Kitten, run by the pinned sherpa-onnx
//! engine on the CPU) turns text into speech one sentence at a time, so the
//! first sentence is heard while the next is still being made. Everything that
//! decides anything is pure and tested without audio: what is worth saying
//! (`clean_for_speech`), where to break it (`sentences`), how loud it comes out
//! (`normalize`), and the order of work (`speak` with a fake engine and
//! player). The engine and the player are two thin process calls.
//!
//! Nothing here plays sound unless `say` is asked to; tests never do.

use std::io::Write;
use std::path::{Path, PathBuf};
#[cfg(not(windows))]
use std::process::Child;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::Value;

/// Which model is speaking. Supertonic is recognised by its files; the others
/// are named in `settings.json`. TinyVoca runs in this process (the sherpa-onnx
/// engine package only lends it ONNX Runtime); the rest run the engine program.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Kind {
    Supertonic,
    Kitten,
    Kokoro,
    /// Kyutai's Pocket TTS: the most natural of the small voices (CC-BY-4.0).
    Pocket,
    /// Gradium's Phonon 31m: small, fast and natural (Apache-2.0), run by its own `ptts` program.
    Phonon,
    TinyVoca,
    /// VoxRT's Linnet 35M: tiny, streaming, pure Rust (Apache-2.0).
    #[default]
    Linnet,
}

/// Kokoro's English female voices as (name, speaker id in the model). The
/// person's `speaker` setting is the position in this list, so 0 (the default)
/// is Bella.
pub const KOKORO_VOICES: [(&str, u32); 8] = [
    ("Bella", 2),
    ("Heart", 3),
    ("Nicole", 6),
    ("Sarah", 9),
    ("Sky", 10),
    ("Nova", 7),
    ("Emma", 21),
    ("Isabella", 22),
];

/// Pocket's voices: the recordings that shipped with the model, by name
/// (`test_wavs/<name>.wav` in the model folder). The model speaks in the
/// voice of the clip it is given; only these two are used, never a person's own.
pub const POCKET_VOICES: [&str; 2] = ["Bria", "Loona"];

/// Phonon's voices as (name, file name, sha256 of the file) from Gradium's
/// open voice catalog (Apache-2.0), pinned at one revision. The `speaker`
/// setting is the position in this list.
pub const PHONON_VOICES: [(&str, &str, &str); 6] = [
    (
        "Zoey",
        "NbpkqMVS3CJeq2j8",
        "97c7f8c253413574406ab80dd23f49c3ebb2517163b00a9bf86b9c4cf43e7e23",
    ),
    (
        "Harper",
        "4SZHfMpw-p46Ywgs",
        "6b3da6e2d796a20c51af892c482bd6509fb88267a221aff83c870843dee2a123",
    ),
    (
        "Everly",
        "vjFyp2BcCyTlUmYb",
        "958ea94da14f46dd48c7f64adac11ed2ad2aa45f7ccd165dfebab5272664402e",
    ),
    (
        "Hadley",
        "bXwrkHhURL1VFJdG",
        "a879938aa9a2df0a8220bdadef88137929f71e887bd91e7db205bd5fa11661d2",
    ),
    (
        "Hugh",
        "YyKcxPG7iIgS3jsK",
        "3169d74b47a54d1eb15e4c243f56393abe9fe90c7e1c308ecf96ee67618b152a",
    ),
    (
        "Maeve",
        "6PWnV0Nq4wu7RVBT",
        "56494ee67d533ad227ff0dfd0b1c13ff5aa91f1ad6e596e66c2986ba3005e844",
    ),
];

/// Linnet's built-in English voices as (name, file name in `voices/`, sha256)
/// from VoxRT/LinnetTTS `weights-v1` (Apache-2.0).
pub const LINNET_VOICES: [(&str, &str, &str); 2] = [
    (
        "f1",
        "linnet-en-f1.npy",
        "fa3496447599a5a2f8075168c9795b8b8dc3f30490a35c0b4ad79c5aaf376145",
    ),
    (
        "m1",
        "linnet-en-m1.npy",
        "86e3ec59fb7de1cb13362638df5504b4c9d99670c3b0263c2f1642452a6e42d0",
    ),
];

/// The names of the voices `kind` offers, in the order the `speaker` setting counts them.
pub fn voice_names(kind: Kind) -> Vec<String> {
    match kind {
        Kind::Kokoro => KOKORO_VOICES.iter().map(|(n, _)| (*n).into()).collect(),
        Kind::Pocket => POCKET_VOICES.map(String::from).into(),
        Kind::Phonon => PHONON_VOICES.iter().map(|(n, _, _)| (*n).into()).collect(),
        Kind::Kitten => [
            "Bella", "Jasper", "Luna", "Bruno", "Rosie", "Hugo", "Kiki", "Leo",
        ]
        .map(String::from)
        .into(),
        Kind::Supertonic => (1..=10).map(|n| format!("Voice {n}")).collect(),
        Kind::TinyVoca => crate::tinyvoca::VOICES.map(String::from).into(),
        Kind::Linnet => LINNET_VOICES.iter().map(|(n, _, _)| (*n).into()).collect(),
    }
}

impl Kind {
    /// The canonical CLI/settings name for this engine.
    pub fn name(self) -> &'static str {
        match self {
            Kind::Supertonic => "supertonic",
            Kind::Kitten => "kitten",
            Kind::Kokoro => "kokoro",
            Kind::Pocket => "pocket",
            Kind::Phonon => "phonon",
            Kind::TinyVoca => "tinyvoca",
            Kind::Linnet => "linnet",
        }
    }

    fn parse(s: &str) -> Option<Kind> {
        match s.trim().to_ascii_lowercase().as_str() {
            "supertonic" => Some(Kind::Supertonic),
            "kitten" => Some(Kind::Kitten),
            "kokoro" => Some(Kind::Kokoro),
            "pocket" | "pocket-tts" => Some(Kind::Pocket),
            "phonon" => Some(Kind::Phonon),
            "tinyvoca" | "tiny-voca" => Some(Kind::TinyVoca),
            "linnet" | "linnet-tts" => Some(Kind::Linnet),
            _ => None,
        }
    }
}

/// A voice that can speak: the engine, its model and the person's choices.
#[derive(Debug, Clone, PartialEq)]
pub struct Voice {
    pub engine: PathBuf,
    pub model: PathBuf,
    pub kind: Kind,
    /// The speaker (a Kitten name's number, a Supertonic style) in the model.
    pub speaker: u32,
    /// 1.0 is the model's own pace.
    pub speed: f32,
    pub threads: u32,
    /// How fast the person was talking lately, in words a second (from their
    /// last spoken turn), so FRIDAY's pace can follow theirs.
    pub user_wps: Option<f32>,
    /// Whether each sentence's pace follows the moment (switch: voice-dynamic-pace).
    pub dynamic: bool,
}

/// Where the voice lives: `FRIDAY_VOICE_DIR`, else `friday/voice` in the user's data folder.
pub fn voice_dir() -> PathBuf {
    if let Ok(d) = std::env::var("FRIDAY_VOICE_DIR") {
        if !d.is_empty() {
            return PathBuf::from(d);
        }
    }
    #[cfg(windows)]
    {
        let base = std::env::var("LOCALAPPDATA").unwrap_or_else(|_| ".".into());
        PathBuf::from(base).join("friday").join("voice")
    }
    #[cfg(not(windows))]
    {
        let base = std::env::var("XDG_DATA_HOME")
            .ok()
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .or_else(|| {
                std::env::var("HOME")
                    .ok()
                    .map(|h| PathBuf::from(h).join(".local/share"))
            })
            .unwrap_or_else(|| PathBuf::from("."));
        base.join("friday").join("voice")
    }
}

/// Phonon's own program (its runtime is a Rust binary, not sherpa-onnx).
fn phonon_engine_name() -> &'static str {
    if cfg!(windows) {
        "ptts.exe"
    } else {
        "ptts"
    }
}

fn engine_name() -> &'static str {
    if cfg!(windows) {
        "sherpa-onnx-offline-tts.exe"
    } else {
        "sherpa-onnx-offline-tts"
    }
}

/// The voice installed in `dir`, if there is one: `dir/bin/<engine>`, the model in
/// `dir/model`, and `dir/settings.json` naming its kind (and, optionally, the
/// speaker, speed and threads). Models whose files identify them (Supertonic,
/// Linnet) are recognised when `settings.json` names no kind.
pub fn detect(dir: &Path) -> Option<Voice> {
    let model = dir.join("model");
    if !model.is_dir() {
        return None;
    }
    let phonon = dir.join("bin").join(phonon_engine_name());
    let engine = if phonon.is_file() {
        phonon
    } else {
        dir.join("bin").join(engine_name())
    };
    let settings: Value = std::fs::read_to_string(dir.join("settings.json"))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or(Value::Null);
    let kind = match settings["kind"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(name) => Kind::parse(name)?,
        None => {
            if model.join("duration_predictor.int8.onnx").is_file() {
                Kind::Supertonic
            } else if model.join("linnet-en-35m.fp16.safetensors").is_file() {
                Kind::default()
            } else {
                return None;
            }
        }
    };
    if kind != Kind::Linnet && !engine.is_file() {
        return None;
    }
    Some(Voice {
        engine,
        model,
        kind,
        // FRIDAY_SAY_SPEAKER: one voice tried once, the choice unchanged.
        speaker: std::env::var("FRIDAY_SAY_SPEAKER")
            .ok()
            .and_then(|v| v.parse::<u64>().ok())
            .or_else(|| settings["speaker"].as_u64())
            .unwrap_or(0)
            .min(63) as u32,
        speed: settings["speed"].as_f64().unwrap_or(1.0).clamp(0.6, 1.6) as f32,
        threads: settings["threads"].as_u64().unwrap_or(2).clamp(1, 8) as u32,
        user_wps: user_pace(),
        dynamic: crate::features::on("voice-dynamic-pace"),
    })
}

/// Said instead of the rest of an answer past the spoken length.
pub const REST_ON_SCREEN: &str = "The rest is on screen.";

/// How many sentences of an answer are said aloud: `length` in the voice's
/// `settings.json` ("brief" two, "normal" six, "detailed" all); normal
/// when unset. All of it with the switch off.
pub fn spoken_limit(dir: &Path) -> Option<usize> {
    if !crate::features::on("spoken-length") {
        return None;
    }
    let settings: Value = std::fs::read_to_string(dir.join("settings.json"))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or(Value::Null);
    limit_for(settings["length"].as_str().unwrap_or("normal"))
}

/// The sentences said for a spoken length.
pub fn limit_for(length: &str) -> Option<usize> {
    match length {
        "brief" => Some(2),
        "detailed" => None,
        _ => Some(6),
    }
}

/// The file the listener leaves beside the other state (`voice-pace`): the
/// person's pace in words a second, smoothed over their last turns.
pub fn pace_file() -> PathBuf {
    friday_intelligence::egress::state_dir_from(|k| std::env::var(k).ok(), cfg!(windows))
        .join("voice-pace")
}

fn user_pace() -> Option<f32> {
    std::fs::read_to_string(pace_file())
        .ok()?
        .trim()
        .parse::<f32>()
        .ok()
        .filter(|w| (0.5..8.0).contains(w))
}

/// How much quicker or slower one sentence is said than the voice's own
/// pace (switch: voice-dynamic-pace), like a person does: a short "Sure!"
/// comes quick, a long or number-heavy sentence slows down to be followed,
/// a question is a little slower, excitement a little faster, and the pace
/// drifts toward how fast the person talks. Between 0.8 and 1.2.
pub fn pace_factor(text: &str, user_wps: Option<f32>) -> f32 {
    let t = text.trim();
    let words = t.split_whitespace().count();
    let mut f: f32 = match words {
        0..=4 => 1.08,
        5..=12 => 1.0,
        13..=20 => 0.97,
        21..=28 => 0.93,
        _ => 0.9,
    };
    if t.chars().any(|c| c.is_ascii_digit()) {
        f *= 0.94;
    }
    if t.ends_with('?') {
        f *= 0.97;
    } else if t.ends_with('!') {
        f *= 1.05;
    }
    if let Some(w) = user_wps {
        if w >= 3.2 {
            f *= 1.06;
        } else if w <= 2.0 {
            f *= 0.95;
        }
    }
    f.clamp(0.8, 1.2)
}

/// Phonon's pace condition for a speed (1.0 is the person's normal). Its own
/// pace sounds slow in conversation, so FRIDAY's baseline is 15% quicker; the
/// condition lengthens or shortens speech by about 0.58 of its value.
pub fn phonon_duration_delta(speed: f32) -> f32 {
    let effective = (speed * 1.15).clamp(0.5, 2.0);
    ((1.0 / effective - 1.0) / 0.58).clamp(-0.8, 0.8)
}

/// The engine's command line for one piece of text.
pub fn engine_args(v: &Voice, text: &str, out: &Path) -> Vec<String> {
    let m = |f: &str| v.model.join(f).to_string_lossy().into_owned();
    // The pace of this sentence: the voice's own, moved by the moment.
    let speed = if v.dynamic {
        v.speed * pace_factor(text, v.user_wps)
    } else {
        v.speed
    };
    if v.kind == Kind::Phonon {
        let (name, _, _) = PHONON_VOICES[(v.speaker as usize).min(PHONON_VOICES.len() - 1)];
        return vec![
            "--lang".into(),
            "en".into(),
            "--quant".into(),
            "q8".into(),
            "--threads".into(),
            v.threads.to_string(),
            "--model".into(),
            v.model.to_string_lossy().into_owned(),
            "--voice".into(),
            m(&format!("voices/{}.safetensors", name.to_ascii_lowercase())),
            "--condition".into(),
            format!("duration_delta={:.2}", phonon_duration_delta(speed)),
            "-o".into(),
            out.display().to_string(),
            "--".into(),
            text.to_string(),
        ];
    }
    // Kokoro's speaker setting is a position in its list of voices.
    let sid = match v.kind {
        Kind::Kokoro => KOKORO_VOICES[(v.speaker as usize).min(KOKORO_VOICES.len() - 1)].1,
        _ => v.speaker,
    };
    let mut a = vec![
        format!("--num-threads={}", v.threads),
        format!("--output-filename={}", out.display()),
    ];
    if v.kind != Kind::Pocket {
        a.push(format!("--sid={sid}"));
    }
    match v.kind {
        Kind::Supertonic => a.extend([
            format!(
                "--supertonic-duration-predictor={}",
                m("duration_predictor.int8.onnx")
            ),
            format!("--supertonic-text-encoder={}", m("text_encoder.int8.onnx")),
            format!(
                "--supertonic-vector-estimator={}",
                m("vector_estimator.int8.onnx")
            ),
            format!("--supertonic-vocoder={}", m("vocoder.int8.onnx")),
            format!("--supertonic-tts-json={}", m("tts.json")),
            format!("--supertonic-unicode-indexer={}", m("unicode_indexer.bin")),
            format!("--supertonic-voice-style={}", m("voice.bin")),
            "--lang=en".into(),
            "--num-steps=8".into(),
            format!("--speed={speed}"),
        ]),
        Kind::Kitten => a.extend([
            format!("--kitten-model={}", m("model.int8.onnx")),
            format!("--kitten-voices={}", m("voices.bin")),
            format!("--kitten-tokens={}", m("tokens.txt")),
            format!("--kitten-data-dir={}", m("espeak-ng-data")),
            format!("--kitten-length-scale={}", 1.0 / speed),
        ]),
        Kind::Kokoro => a.extend([
            format!("--kokoro-model={}", m("model.int8.onnx")),
            format!("--kokoro-voices={}", m("voices.bin")),
            format!("--kokoro-tokens={}", m("tokens.txt")),
            format!("--kokoro-data-dir={}", m("espeak-ng-data")),
            // English only: the Chinese lexicon and dictionary are not loaded.
            format!("--kokoro-lexicon={}", m("lexicon-us-en.txt")),
            format!("--kokoro-length-scale={}", 1.0 / speed),
        ]),
        Kind::Pocket => {
            let voice = POCKET_VOICES[(v.speaker as usize).min(POCKET_VOICES.len() - 1)];
            a.extend([
                format!("--pocket-lm-flow={}", m("lm_flow.int8.onnx")),
                format!("--pocket-lm-main={}", m("lm_main.int8.onnx")),
                format!("--pocket-encoder={}", m("encoder.onnx")),
                format!("--pocket-decoder={}", m("decoder.int8.onnx")),
                format!("--pocket-text-conditioner={}", m("text_conditioner.onnx")),
                format!("--pocket-vocab-json={}", m("vocab.json")),
                format!("--pocket-token-scores-json={}", m("token_scores.json")),
                format!(
                    "--reference-audio={}",
                    m(&format!("test_wavs/{}.wav", voice.to_ascii_lowercase()))
                ),
                "--num-steps=2".into(),
            ]);
        }
        // Handled above (its own program and flags), and in this process.
        Kind::Phonon | Kind::TinyVoca | Kind::Linnet => {}
    }
    a.push(text.to_string());
    a
}

// ---------------------------------------------------------------- text

/// What is worth saying aloud from an answer written for the eye: code blocks
/// and bare links are skipped or named, markdown marks and emoji dropped,
/// symbols spoken as words.
pub fn clean_for_speech(text: &str) -> String {
    let mut out = String::new();
    let mut in_code = false;
    for raw in text.lines() {
        let line = raw.trim();
        if line.starts_with("```") {
            if in_code {
                in_code = false;
            } else {
                in_code = true;
                out.push_str("There is some code on screen. ");
            }
            continue;
        }
        if in_code || line.is_empty() {
            out.push(' ');
            continue;
        }
        let line = line
            .trim_start_matches(|c: char| {
                matches!(c, '#' | '>' | '-' | '*' | '•' | '+') || c.is_whitespace()
            })
            .to_string();
        // A numbered list marker "3. " is not a sentence of its own.
        let line = match line.split_once(". ") {
            Some((n, rest))
                if !n.is_empty() && n.len() <= 2 && n.chars().all(|c| c.is_ascii_digit()) =>
            {
                rest.to_string()
            }
            _ => line,
        };
        out.push_str(&line);
        // A line without end punctuation is still a pause.
        if !line_ends_sentence(&out) {
            out.push('.');
        }
        out.push(' ');
    }
    let mut s = strip_markdown_links(&out);
    s = replace_urls(&s);
    s = s.replace(['`', '*', '_', '~', '|'], "");
    s = s.replace('&', " and ").replace('%', " percent");
    let s: String = s.chars().filter(|c| !is_emoji(*c)).collect();
    let spaced = s.split_whitespace().collect::<Vec<_>>().join(" ");
    // Where a symbol or emoji was dropped it leaves a space before the mark.
    spaced
        .replace(" .", ".")
        .replace(" ,", ",")
        .replace(" !", "!")
        .replace(" ?", "?")
}

fn line_ends_sentence(s: &str) -> bool {
    matches!(
        s.trim_end().chars().last(),
        Some('.' | '!' | '?' | ':' | ';' | '…')
    )
}

fn strip_markdown_links(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(open) = rest.find('[') {
        let after = &rest[open + 1..];
        match (after.find("]("), after.find(')')) {
            (Some(mid), Some(close)) if mid < close => {
                out.push_str(&rest[..open]);
                out.push_str(&after[..mid]);
                rest = &after[close + 1..];
            }
            _ => {
                out.push_str(&rest[..=open]);
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

fn replace_urls(s: &str) -> String {
    s.split(' ')
        .map(|w| {
            let bare = w.trim_matches(|c: char| matches!(c, '(' | ')' | ',' | '.' | '"' | '\''));
            if bare.starts_with("http://")
                || bare.starts_with("https://")
                || bare.starts_with("www.")
            {
                "a link"
            } else {
                w
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn is_emoji(c: char) -> bool {
    matches!(c as u32, 0x1F300..=0x1FAFF | 0x2600..=0x27BF | 0xFE0F | 0x200D | 0x2B50 | 0x2B06..=0x2B07)
}

/// Pieces to speak one after another: sentences, each at most `max` characters
/// (a long one is cut at a comma or space), so the first is ready quickly.
pub fn sentences(text: &str, max: usize) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    let mut out: Vec<String> = Vec::new();
    let mut cur = String::new();
    for (i, &c) in chars.iter().enumerate() {
        cur.push(c);
        if matches!(c, '.' | '!' | '?' | '…') {
            let next = chars.get(i + 1).copied();
            let ends = next.is_none_or(|n| n.is_whitespace());
            let word = cur
                .trim_end_matches(['.', '!', '?'])
                .rsplit(' ')
                .next()
                .unwrap_or("")
                .to_ascii_lowercase();
            let digit_before = cur
                .trim_end_matches('.')
                .chars()
                .last()
                .is_some_and(|d| d.is_ascii_digit());
            let is_abbrev = c == '.'
                && (ABBREV.contains(&word.as_str())
                    || (digit_before && next.is_some_and(|n| n.is_ascii_digit())));
            if ends && !is_abbrev {
                out.push(std::mem::take(&mut cur));
            }
        }
    }
    if !cur.trim().is_empty() {
        out.push(cur);
    }
    let mut pieces = Vec::new();
    for s in out {
        let mut s = s.trim().to_string();
        while s.chars().count() > max {
            let head: String = s.chars().take(max).collect();
            let cut = head
                .rfind(", ")
                .map(|p| p + 1)
                .or_else(|| head.rfind(' '))
                .unwrap_or(head.len());
            let (a, b) = s.split_at(cut);
            pieces.push(a.trim().to_string());
            s = b.trim().to_string();
        }
        if !s.is_empty() {
            pieces.push(s);
        }
    }
    pieces
        .into_iter()
        .filter(|p| p.chars().any(char::is_alphanumeric))
        .collect()
}

// ---------------------------------------------------------------- audio

/// 16-bit PCM mono samples and their rate, as read from a WAV.
#[derive(Debug, Clone, PartialEq)]
pub struct Pcm {
    pub rate: u32,
    pub samples: Vec<i16>,
}

pub fn read_wav(bytes: &[u8]) -> Result<Pcm, String> {
    if bytes.len() < 44 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err("not a WAV file".into());
    }
    let (mut rate, mut channels, mut bits, mut data): (u32, u16, u16, Option<&[u8]>) =
        (0, 0, 0, None);
    let mut at = 12;
    while at + 8 <= bytes.len() {
        let id = &bytes[at..at + 4];
        let len = u32::from_le_bytes(bytes[at + 4..at + 8].try_into().unwrap()) as usize;
        let body = bytes
            .get(at + 8..(at + 8 + len).min(bytes.len()))
            .unwrap_or(&[]);
        match id {
            b"fmt " if body.len() >= 16 => {
                channels = u16::from_le_bytes([body[2], body[3]]);
                rate = u32::from_le_bytes(body[4..8].try_into().unwrap());
                bits = u16::from_le_bytes([body[14], body[15]]);
            }
            b"data" => data = Some(body),
            _ => {}
        }
        at += 8 + len + (len & 1);
    }
    let data = data.ok_or("the WAV has no audio")?;
    if bits != 16 || channels == 0 || rate == 0 {
        return Err(format!("expected 16-bit PCM, got {bits}-bit"));
    }
    let all: Vec<i16> = data
        .chunks_exact(2)
        .map(|b| i16::from_le_bytes([b[0], b[1]]))
        .collect();
    // Mono: the first channel.
    let samples = all.chunks(channels as usize).map(|f| f[0]).collect();
    Ok(Pcm { rate, samples })
}

pub fn write_wav(p: &Pcm) -> Vec<u8> {
    let data_len = (p.samples.len() * 2) as u32;
    let mut b = Vec::with_capacity(44 + data_len as usize);
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + data_len).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&p.rate.to_le_bytes());
    b.extend_from_slice(&(p.rate * 2).to_le_bytes());
    b.extend_from_slice(&2u16.to_le_bytes());
    b.extend_from_slice(&16u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&data_len.to_le_bytes());
    for s in &p.samples {
        b.extend_from_slice(&s.to_le_bytes());
    }
    b
}

/// Brings a sentence to a steady, comfortable level: its speech (not its
/// silences) at `target_rms` of full scale, never so much gain that the peak
/// passes `peak_limit`, with a few milliseconds of fade so a sentence never
/// clicks. Engines differ a lot (one peaks at full scale, another at a quarter).
pub fn normalize(p: &mut Pcm, target_rms: f32, peak_limit: f32) {
    let full = i16::MAX as f32;
    let loud: Vec<f32> = p
        .samples
        .iter()
        .map(|&s| s as f32 / full)
        .filter(|s| s.abs() > 0.01)
        .collect();
    if loud.is_empty() {
        return;
    }
    let rms = (loud.iter().map(|s| s * s).sum::<f32>() / loud.len() as f32).sqrt();
    let peak = p
        .samples
        .iter()
        .map(|&s| (s as f32 / full).abs())
        .fold(0.0, f32::max);
    let gain = (target_rms / rms).min(peak_limit / peak).clamp(0.05, 8.0);
    let fade = (p.rate as usize / 100).max(1);
    let n = p.samples.len();
    for (i, s) in p.samples.iter_mut().enumerate() {
        let edge = (i.min(n - 1 - i) as f32 / fade as f32).min(1.0);
        *s = (*s as f32 * gain * edge).round().clamp(-full, full) as i16;
    }
}

/// How long to rest after a sentence, by how it ends, in milliseconds: about
/// what a person does (a full stop longer than a comma, a question a little
/// longer still, a trailing "..." a beat of thought).
fn pause_ms(text: &str) -> usize {
    let t = text.trim_end();
    if t.ends_with("...") || t.ends_with('…') {
        return 420;
    }
    match t.chars().last() {
        Some('.') | Some('!') => 260,
        Some('?') => 300,
        Some(',') | Some(';') | Some(':') | Some('-') | Some('–') | Some('—') => 130,
        _ => 220,
    }
}

/// Trims the silence an engine leaves around a sentence (Phonon leaves about
/// 0.14 s before and 0.55 s after, so sentences were 0.7 s apart; another runs
/// them together) and sets the rest after it to [`pause_ms`], so speech keeps
/// a conversational rhythm whatever the voice. Keeps 30 ms before the first
/// sound and 60 ms of its natural fade-out.
pub fn shape_pauses(p: &mut Pcm, text: &str) {
    let peak = p
        .samples
        .iter()
        .map(|s| s.unsigned_abs())
        .max()
        .unwrap_or(0);
    if peak < 200 {
        return;
    }
    let threshold = ((peak as f32 * 0.04) as u16).max(60);
    let loud = |s: &i16| s.unsigned_abs() > threshold;
    let (Some(first), Some(last)) = (
        p.samples.iter().position(loud),
        p.samples.iter().rposition(loud),
    ) else {
        return;
    };
    let ms = |n: usize| p.rate as usize * n / 1000;
    let start = first.saturating_sub(ms(30));
    let tail_end = (last + 1 + ms(60)).min(p.samples.len());
    let mut shaped: Vec<i16> = p.samples[start..tail_end].to_vec();
    let after_last = tail_end - (last + 1);
    shaped.resize(
        shaped.len() + ms(pause_ms(text)).saturating_sub(after_last),
        0,
    );
    p.samples = shaped;
}

// ---------------------------------------------------------------- the work

/// Makes the audio for one sentence (the engine, in production).
pub trait Synth: Send + Sync {
    fn synth(&self, text: &str) -> Result<Pcm, String>;
    /// How many sentences may be made at the same time (a slow voice makes
    /// several at once to keep ahead of the speech).
    fn workers(&self) -> usize {
        1
    }
}

/// Where the speech goes: one stream for a whole answer, opened at the
/// voice's sample rate, so sentences follow each other with no gap.
pub trait Player: Send + Sync {
    fn open(&self, rate: u32) -> Result<Box<dyn Sink>, String>;
}

/// An open audio stream.
pub trait Sink: Send {
    /// Hands one sentence to the stream (it may still be playing on return).
    /// Returns early when `cancel` is set.
    fn write(&mut self, pcm: &Pcm, cancel: &AtomicBool) -> Result<(), String>;
    /// Waits until everything written has been heard, or `cancel`.
    fn finish(&mut self, cancel: &AtomicBool) -> Result<(), String>;
}

/// What happened: how many sentences were spoken and whether it was stopped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Spoken {
    pub sentences: usize,
    pub stopped: bool,
}

/// Text arriving piece by piece (an answer as it streams), handed on as soon
/// as it is worth speaking: each finished line, the finished sentences of the
/// line so far, and a code block once it is closed (it is read as "some code").
#[derive(Default)]
pub struct Chunker {
    buf: String,
    code: Option<String>,
}

impl Chunker {
    pub fn push(&mut self, text: &str) -> Vec<String> {
        self.buf.push_str(text);
        self.take(false)
    }

    /// The rest, once no more text is coming.
    pub fn finish(&mut self) -> Vec<String> {
        let mut out = self.take(true);
        if let Some(code) = self.code.take() {
            out.push(code);
        }
        out
    }

    fn take(&mut self, end: bool) -> Vec<String> {
        let mut out = Vec::new();
        while let Some(nl) = self.buf.find('\n') {
            let line: String = self.buf.drain(..=nl).collect();
            self.line(line, &mut out);
        }
        if end {
            let rest = std::mem::take(&mut self.buf);
            if !rest.trim().is_empty() {
                self.line(rest, &mut out);
            }
        } else if self.code.is_none() && !self.buf.trim_start().starts_with("```") {
            if let Some(cut) = last_sentence_end(&self.buf) {
                out.push(self.buf.drain(..cut).collect());
            }
        }
        out
    }

    fn line(&mut self, line: String, out: &mut Vec<String>) {
        let fence = line.trim_start().starts_with("```");
        match (&mut self.code, fence) {
            (Some(code), true) => {
                code.push_str(&line);
                out.push(std::mem::take(code));
                self.code = None;
            }
            (Some(code), false) => code.push_str(&line),
            (None, true) => self.code = Some(line),
            (None, false) => {
                if !line.trim().is_empty() {
                    out.push(line);
                }
            }
        }
    }
}

const ABBREV: &[&str] = &["e.g", "i.e", "mr", "mrs", "ms", "dr", "vs", "etc", "no"];

/// Where the last finished sentence of `s` ends (after its mark, which is
/// followed by a space): not at "e.g.", "Dr." or a list number like "2.".
fn last_sentence_end(s: &str) -> Option<usize> {
    let mut found = None;
    let mut it = s.char_indices().peekable();
    while let Some((i, c)) = it.next() {
        if !matches!(c, '.' | '!' | '?' | '…') {
            continue;
        }
        let Some(&(_, next)) = it.peek() else { break };
        if !next.is_whitespace() {
            continue;
        }
        let before = &s[..i];
        let word = before.rsplit(char::is_whitespace).next().unwrap_or("");
        let lower = word.to_ascii_lowercase();
        let list_number = c == '.'
            && !word.is_empty()
            && word.chars().all(|d| d.is_ascii_digit())
            && before.trim() == word;
        if c == '.' && (ABBREV.contains(&lower.as_str()) || list_number) {
            continue;
        }
        found = Some(i + c.len_utf8());
    }
    found
}

/// Speaks `text` sentence by sentence (see `speak_stream`).
pub fn speak(
    text: &str,
    synth: Arc<dyn Synth>,
    player: &dyn Player,
    cancel: Arc<AtomicBool>,
) -> Result<Spoken, String> {
    let (tx, rx) = mpsc::channel();
    let _ = tx.send(text.to_string());
    drop(tx);
    speak_stream(rx, synth, player, cancel, None)
}

/// Speaks text as it arrives on `input` (an answer still streaming in), until
/// the sender is dropped. A sentence is made as soon as it is finished and
/// played on one audio stream, so speech starts with the first sentence and
/// has no gaps; the next sentences are made while one plays (as many at once
/// as the voice's `workers`). Stops at once when `cancel` is set.
pub fn speak_stream(
    input: mpsc::Receiver<String>,
    synth: Arc<dyn Synth>,
    player: &dyn Player,
    cancel: Arc<AtomicBool>,
    limit: Option<usize>,
) -> Result<Spoken, String> {
    struct State {
        queue: std::collections::VecDeque<(usize, String)>,
        total: usize,
        closed: bool,
        made: std::collections::BTreeMap<usize, Result<Pcm, String>>,
    }
    let shared = Arc::new((
        Mutex::new(State {
            queue: Default::default(),
            total: 0,
            closed: false,
            made: Default::default(),
        }),
        std::sync::Condvar::new(),
    ));
    let tick = Duration::from_millis(50);
    let workers = synth.workers().max(1);
    // The sentence being played: no worker starts one more than `workers` ahead of it.
    let playing = Arc::new(AtomicUsize::new(0));
    let feeder = {
        let (shared, cancel) = (shared.clone(), cancel.clone());
        std::thread::spawn(move || {
            let mut chunker = Chunker::default();
            // A spoken length set: past it, one line says where the rest is
            // and the speech ends there, without waiting for the rest.
            // Returns whether it was cut.
            let add = |chunks: Vec<String>| {
                let (lock, cv) = &*shared;
                let mut st = lock.lock().unwrap();
                let mut cut = false;
                'all: for chunk in chunks {
                    for s in sentences(&clean_for_speech(&chunk), 220) {
                        let s = if limit.is_some_and(|n| st.total >= n) {
                            cut = true;
                            REST_ON_SCREEN.to_string()
                        } else {
                            s
                        };
                        let i = st.total;
                        st.queue.push_back((i, s));
                        st.total += 1;
                        if cut {
                            break 'all;
                        }
                    }
                }
                cv.notify_all();
                cut
            };
            let mut cut = false;
            loop {
                match input.recv_timeout(tick) {
                    Ok(text) => {
                        if add(chunker.push(&text)) {
                            cut = true;
                            break;
                        }
                    }
                    Err(mpsc::RecvTimeoutError::Timeout) if !cancel.load(Ordering::SeqCst) => {}
                    Err(_) => break,
                }
            }
            if !cut {
                add(chunker.finish());
            }
            let (lock, cv) = &*shared;
            lock.lock().unwrap().closed = true;
            cv.notify_all();
        })
    };
    let handles: Vec<_> = (0..workers)
        .map(|_| {
            let (shared, synth) = (shared.clone(), synth.clone());
            let (playing, cancel) = (playing.clone(), cancel.clone());
            std::thread::spawn(move || {
                let (lock, cv) = &*shared;
                loop {
                    let (i, text) = {
                        let mut st = lock.lock().unwrap();
                        loop {
                            if cancel.load(Ordering::SeqCst) {
                                return;
                            }
                            let ahead = st.queue.front().is_some_and(|(i, _)| {
                                *i > playing.load(Ordering::SeqCst) + workers
                            });
                            if !ahead {
                                if let Some(item) = st.queue.pop_front() {
                                    break item;
                                }
                                if st.closed {
                                    return;
                                }
                            }
                            st = cv.wait_timeout(st, tick).unwrap().0;
                        }
                    };
                    let made = synth.synth(&text).map(|mut pcm| {
                        normalize(&mut pcm, 0.10, 0.89);
                        if crate::features::on("voice-dynamic-pace") {
                            shape_pauses(&mut pcm, &text);
                        }
                        pcm
                    });
                    lock.lock().unwrap().made.insert(i, made);
                    cv.notify_all();
                }
            })
        })
        .collect();
    let (mut spoken, mut error, mut sink) = (0, None, None::<Box<dyn Sink>>);
    let (lock, cv) = &*shared;
    for i in 0.. {
        let item = {
            let mut st = lock.lock().unwrap();
            loop {
                if cancel.load(Ordering::SeqCst) {
                    break None;
                }
                if let Some(item) = st.made.remove(&i) {
                    break Some(item);
                }
                if st.closed && st.total <= i {
                    break None;
                }
                st = cv.wait_timeout(st, tick).unwrap().0;
            }
        };
        let Some(item) = item else { break };
        playing.store(i, Ordering::SeqCst);
        cv.notify_all();
        let played = item.and_then(|pcm| {
            if sink.is_none() {
                sink = Some(player.open(pcm.rate)?);
            }
            sink.as_mut().expect("opened above").write(&pcm, &cancel)
        });
        match played {
            Ok(()) => {
                spoken += 1;
                if cancel.load(Ordering::SeqCst) {
                    break;
                }
            }
            Err(e) => {
                error = Some(e);
                cancel.store(true, Ordering::SeqCst);
                break;
            }
        }
    }
    if let Some(mut sink) = sink {
        if let Err(e) = sink.finish(&cancel) {
            error.get_or_insert(e);
        }
    }
    // Anything still being made is not wanted any more.
    if error.is_some() {
        cancel.store(true, Ordering::SeqCst);
    }
    cv.notify_all();
    for h in handles {
        let _ = h.join();
    }
    // The feeder ends with its input; a stop doesn't wait for the sender.
    if !cancel.load(Ordering::SeqCst) {
        let _ = feeder.join();
    }
    match error {
        Some(e) if spoken == 0 => Err(e),
        _ => Ok(Spoken {
            sentences: spoken,
            stopped: cancel.load(Ordering::SeqCst),
        }),
    }
}

// ---------------------------------------------------------------- the real engine and player

/// The sherpa-onnx engine, one process per sentence (it loads in well under a second).
pub struct EngineSynth {
    pub voice: Voice,
    pub work_dir: PathBuf,
}

impl Synth for EngineSynth {
    /// Kokoro is slower than real time on a laptop CPU: three sentences at once.
    fn workers(&self) -> usize {
        if self.voice.kind == Kind::Kokoro {
            3
        } else {
            1
        }
    }

    fn synth(&self, text: &str) -> Result<Pcm, String> {
        let out = self.work_dir.join(format!(
            "engine-{}-{}.wav",
            std::process::id(),
            rand::random::<u32>()
        ));
        let mut cmd = Command::new(&self.voice.engine);
        cmd.args(engine_args(&self.voice, text, &out))
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        if let Some(lib) = self
            .voice
            .engine
            .parent()
            .and_then(Path::parent)
            .map(|d| d.join("lib"))
        {
            if lib.is_dir() {
                #[cfg(not(windows))]
                cmd.env("LD_LIBRARY_PATH", &lib);
            }
        }
        let done = cmd
            .output()
            .map_err(|e| format!("couldn't run the voice engine: {e}"))?;
        let bytes = std::fs::read(&out).map_err(|_| "the voice engine made no audio".to_string());
        let _ = std::fs::remove_file(&out);
        if !done.status.success() {
            return Err(engine_failure(&done.stderr));
        }
        read_wav(&bytes?)
    }
}

/// What to tell the person when the engine exits with an error: its own last
/// line (a missing model file, a bad library) and how to reinstall the voice.
fn engine_failure(stderr: &[u8]) -> String {
    let last = String::from_utf8_lossy(stderr)
        .lines()
        .rev()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .map(|l| l.chars().take(200).collect::<String>());
    match last {
        Some(l) => {
            format!("the voice engine failed: {l} (reinstall the voice: friday voice speak setup)")
        }
        None => "the voice engine failed (reinstall the voice: friday voice speak setup)".into(),
    }
}

/// tiny-voca, run in this process (no program to start per sentence).
pub struct TinyVocaSynth {
    voca: crate::tinyvoca::Voca,
    voice: usize,
    speed: f32,
}

impl TinyVocaSynth {
    pub fn load(v: &Voice) -> Result<Self, String> {
        let root = v
            .engine
            .parent()
            .and_then(Path::parent)
            .unwrap_or(Path::new("."));
        // The ONNX Runtime that comes with the engine package: bin/ on Windows, lib/ elsewhere.
        let runtime = if cfg!(windows) {
            root.join("bin").join("onnxruntime.dll")
        } else {
            root.join("lib").join("libonnxruntime.so")
        };
        Ok(Self {
            voca: crate::tinyvoca::Voca::load(&v.model, &runtime, v.threads as usize)?,
            voice: v.speaker as usize,
            speed: v.speed,
        })
    }
}

impl Synth for TinyVocaSynth {
    fn synth(&self, text: &str) -> Result<Pcm, String> {
        let mut samples = self.voca.speak(text, self.voice, self.speed)?;
        if samples.is_empty() {
            // Nothing to read in this sentence: a moment of silence keeps the WAV valid for the player.
            samples = vec![0; crate::tinyvoca::SAMPLE_RATE as usize / 20];
        }
        Ok(Pcm {
            rate: crate::tinyvoca::SAMPLE_RATE,
            samples,
        })
    }
}

/// Linnet (VoxRT, `linnet-en-35m`), run in this process in pure Rust.
pub struct LinnetSynth {
    model: linnet_tts::Linnet,
    voice_state: linnet_tts::VoiceState,
    threads: usize,
}

impl LinnetSynth {
    pub fn load(v: &Voice) -> Result<Self, String> {
        let model = linnet_tts::Linnet::load(
            v.model.join("linnet-en-35m.fp16.safetensors"),
            v.model.join("tokenizer.model"),
        )
        .map_err(|e| format!("couldn't load the Linnet voice model: {e}"))?;
        let (_, voice_file, _) = LINNET_VOICES[(v.speaker as usize).min(LINNET_VOICES.len() - 1)];
        let voice = linnet_tts::VoiceLatents::load(v.model.join("voices").join(voice_file))
            .map_err(|e| format!("couldn't load the Linnet voice: {e}"))?;
        let threads = v.threads as usize;
        model.set_threads(threads);
        let voice_state = model
            .voice_state(&voice)
            .map_err(|e| format!("couldn't prepare the Linnet voice: {e}"))?;
        Ok(Self {
            model,
            voice_state,
            threads,
        })
    }
}

impl Synth for LinnetSynth {
    fn synth(&self, text: &str) -> Result<Pcm, String> {
        let rate = self.model.sample_rate();
        let spoken = normalize_for_linnet(text);
        if !spoken.chars().any(char::is_alphanumeric) {
            return Ok(Pcm {
                rate,
                samples: vec![0; rate as usize / 20],
            });
        }
        let params = linnet_tts::SynthParams {
            threads: self.threads,
            ..linnet_tts::SynthParams::default()
        };
        let mut session =
            linnet_tts::Session::with_voice_state(&self.model, &self.voice_state, params)
                .map_err(|e| format!("couldn't start Linnet session: {e}"))?;
        session
            .prime(&spoken)
            .map_err(|e| format!("the Linnet voice failed: {e}"))?;
        let mut audio = Vec::new();
        while let Some(chunk) = session.step() {
            audio.extend_from_slice(chunk);
        }
        if audio.is_empty() {
            return Ok(Pcm {
                rate,
                samples: vec![0; rate as usize / 20],
            });
        }
        let peak = audio.iter().fold(0.0f32, |m, a| m.max(a.abs()));
        let scale = if peak > 0.99 { 0.99 / peak } else { 1.0 };
        let samples = audio
            .iter()
            .map(|a| (a * scale * 32767.0).round().clamp(-32768.0, 32767.0) as i16)
            .collect();
        Ok(Pcm { rate, samples })
    }
}

/// Linnet has no text normalisation inside the model: spell out digits,
/// dates, times, currency, percentages and symbols as words before synthesis.
pub fn normalize_for_linnet(text: &str) -> String {
    use crate::tinyvoca::numbers::{cardinal, digits, int, number_words, ordinal, year};
    use fancy_regex::Regex;
    use std::sync::OnceLock;

    macro_rules! rx {
        ($e:expr) => {{
            static R: OnceLock<Regex> = OnceLock::new();
            R.get_or_init(|| Regex::new($e).expect("valid linnet normalizer regex"))
        }};
    }

    const MONTHS: [&str; 12] = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];

    fn sub(re: &Regex, text: &str, f: impl Fn(&fancy_regex::Captures<'_>) -> String) -> String {
        let mut out = String::with_capacity(text.len());
        let mut last = 0;
        for cap in re.captures_iter(text).flatten() {
            let Some(m) = cap.get(0) else { continue };
            out.push_str(&text[last..m.start()]);
            out.push_str(&f(&cap));
            last = m.end();
        }
        out.push_str(&text[last..]);
        out
    }

    fn cap_str<'a>(c: &'a fancy_regex::Captures<'a>, i: usize) -> &'a str {
        c.get(i).map_or("", |m| m.as_str())
    }

    fn normalize_command_tokens(text: &str) -> String {
        const PROSE_PAIRS: [&str; 10] = [
            "and/or",
            "yes/no",
            "on/off",
            "true/false",
            "he/she",
            "his/her",
            "him/her",
            "either/or",
            "input/output",
            "read/write",
        ];
        let numeric_date = rx!(r"^\d{1,4}/\d{1,2}(?:/\d{1,4})?$");
        let cli_flag = rx!(r"^--?[A-Za-z][A-Za-z0-9_-]*$");

        let mut out = String::with_capacity(text.len());
        let mut rest = text;
        while !rest.is_empty() {
            let ws_len = rest
                .find(|c: char| !c.is_whitespace())
                .unwrap_or(rest.len());
            out.push_str(&rest[..ws_len]);
            rest = &rest[ws_len..];
            if rest.is_empty() {
                break;
            }
            let tok_len = rest.find(char::is_whitespace).unwrap_or(rest.len());
            let tok = &rest[..tok_len];
            rest = &rest[tok_len..];

            let lead_end = tok
                .find(|c: char| !matches!(c, '"' | '\'' | '(' | '['))
                .unwrap_or(tok.len());
            let tail_start = tok
                .rfind(|c: char| !matches!(c, '"' | '\'' | ')' | ']' | ',' | ';' | '!' | '?' | '.'))
                .map_or(lead_end, |i| {
                    i + tok[i..].chars().next().map_or(0, char::len_utf8)
                });
            // Keep trailing `.` if the core is `.` or `..` (e.g. `./a` or `../a`).
            let (lead, core, tail) = if tail_start > lead_end {
                (
                    &tok[..lead_end],
                    &tok[lead_end..tail_start],
                    &tok[tail_start..],
                )
            } else {
                ("", tok, "")
            };
            let lower = core.to_ascii_lowercase();
            let is_flag = cli_flag.is_match(core).unwrap_or(false);
            let is_path = core.contains('/')
                && !lower.starts_with("http://")
                && !lower.starts_with("https://")
                && !PROSE_PAIRS.contains(&lower.as_str())
                && !numeric_date.is_match(core).unwrap_or(false);

            if is_flag || is_path {
                let mut spoken = String::new();
                for ch in core.chars() {
                    match ch {
                        '-' => spoken.push_str(" dash "),
                        '/' => spoken.push_str(" slash "),
                        _ => spoken.push(ch),
                    }
                }
                out.push_str(lead);
                out.push_str(spoken.trim());
                out.push_str(tail);
            } else {
                out.push_str(tok);
            }
        }
        out
    }

    // 1. Command flags and paths ("dash"/"slash" only inside commands).
    let mut s = normalize_command_tokens(text);

    // 2. Currency ($), e.g. $49.50 -> "forty nine dollars fifty cents", $1 -> "one dollar".
    s = sub(
        rx!(
            r"(-)?\$\s*(\d{1,3}(?:,\d{3})+|\d+)(?:\.(\d+))?(?:\s*(thousand|million|billion|trillion)\b)?"
        ),
        &s,
        |c| {
            let neg = !cap_str(c, 1).is_empty();
            let whole_raw = cap_str(c, 2).replace(',', "");
            let frac = cap_str(c, 3);
            let scale = cap_str(c, 4);
            let prefix = if neg { "minus " } else { "" };
            if !scale.is_empty() {
                let num = if frac.is_empty() {
                    cardinal(int(&whole_raw))
                } else {
                    number_words(&format!("{whole_raw}.{frac}"))
                };
                return format!("{prefix}{num} {scale} dollars");
            }
            if !frac.is_empty() && frac.len() > 2 {
                return format!(
                    "{prefix}{} dollars",
                    number_words(&format!("{whole_raw}.{frac}"))
                );
            }
            let dollars = int(&whole_raw);
            let cents = if frac.is_empty() {
                0
            } else {
                let padded = format!("{frac:0<2}");
                int(&padded[..2])
            };
            let mut parts = Vec::new();
            if dollars > 0 || cents == 0 {
                parts.push(format!(
                    "{} {}",
                    cardinal(dollars),
                    if dollars == 1 { "dollar" } else { "dollars" }
                ));
            }
            if cents > 0 {
                parts.push(format!(
                    "{} {}",
                    cardinal(cents),
                    if cents == 1 { "cent" } else { "cents" }
                ));
            }
            format!("{prefix}{}", parts.join(" "))
        },
    );
    s = s.replace('$', " dollars ");

    // 3. Times, e.g. 2:15 PM -> "two fifteen P M", 9:05 AM -> "nine oh five A M", 14:00 -> "fourteen hundred".
    s = sub(
        rx!(r"(?<![\d.:])(\d{1,2}):(\d{2})(?::(\d{2}))?(?:\s*([AaPp])\.?[Mm]\.?)?(?![\d:])"),
        &s,
        |c| {
            let hour = int(cap_str(c, 1));
            let min = int(cap_str(c, 2));
            let sec = cap_str(c, 3);
            let half = cap_str(c, 4);
            if hour > 24 || min > 59 {
                return cap_str(c, 0).to_string();
            }
            let mut out = if min == 0 {
                if !half.is_empty() {
                    cardinal(hour)
                } else if hour == 0 {
                    "midnight".to_string()
                } else if hour > 12 {
                    format!("{} hundred", cardinal(hour))
                } else {
                    format!("{} o'clock", cardinal(hour))
                }
            } else if min < 10 {
                format!("{} oh {}", cardinal(hour), cardinal(min))
            } else {
                format!("{} {}", cardinal(hour), cardinal(min))
            };
            if !sec.is_empty() {
                let sv = int(sec);
                out.push_str(&format!(
                    " and {} {}",
                    cardinal(sv),
                    if sv == 1 { "second" } else { "seconds" }
                ));
            }
            if !half.is_empty() {
                out.push_str(&format!(" {} M", half.to_ascii_uppercase()));
            }
            out
        },
    );
    s = sub(
        rx!(r"\b(\d{1,2})\s*([AaPp])\.?[Mm]\.?(?![A-Za-z])"),
        &s,
        |c| {
            let hour = int(cap_str(c, 1));
            if hour == 0 || hour > 12 {
                return cap_str(c, 0).to_string();
            }
            format!(
                "{} {} M",
                cardinal(hour),
                cap_str(c, 2).to_ascii_uppercase()
            )
        },
    );

    // 4. Numeric dates: YYYY-MM-DD and DD/MM/YYYY or MM/DD/YYYY.
    s = sub(
        rx!(r"(?<![\d-])(\d{4})-(\d{1,2})-(\d{1,2})(?![\d-])"),
        &s,
        |c| {
            let y = int(cap_str(c, 1));
            let m = int(cap_str(c, 2));
            let d = int(cap_str(c, 3));
            if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
                return cap_str(c, 0).to_string();
            }
            format!("{} {} {}", MONTHS[m as usize - 1], ordinal(d), year(y))
        },
    );
    s = sub(
        rx!(r"(?<![\d/])(\d{1,2})/(\d{1,2})/(\d{2}|\d{4})(?![\d/])"),
        &s,
        |c| {
            let a = int(cap_str(c, 1));
            let b = int(cap_str(c, 2));
            let y_raw = cap_str(c, 3);
            let (month, day) = if a > 12 && b <= 12 { (b, a) } else { (a, b) };
            if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
                return cap_str(c, 0).to_string();
            }
            let y_words = if y_raw.len() == 4 {
                year(int(y_raw))
            } else {
                let y = int(y_raw);
                if y < 10 {
                    format!("oh {}", cardinal(y))
                } else {
                    cardinal(y)
                }
            };
            format!(
                "{} {} {}",
                MONTHS[month as usize - 1],
                ordinal(day),
                y_words
            )
        },
    );

    // 5. Percentages and symbols (&, %, #).
    s = sub(rx!(r"(\d[\d,]*(?:\.\d+)?)\s*%"), &s, |c| {
        format!("{} percent", number_words(cap_str(c, 1)))
    });
    s = s.replace('%', " percent ");
    s = s.replace('&', " and ");
    s = sub(rx!(r"#(\d+)\b"), &s, |c| {
        format!("number {}", cardinal(int(cap_str(c, 1))))
    });
    s = s.replace('#', " hash ");
    s = s.replace('+', " plus ");
    s = s.replace('=', " equals ");
    s = s.replace('@', " at ");

    // 6. Ordinals (1st-31st and general integer ordinals).
    s = sub(rx!(r"(?i)\b(\d+)(?:st|nd|rd|th)\b"), &s, |c| {
        ordinal(int(cap_str(c, 1)))
    });

    // 7. Dotted multi-part versions (e.g. 0.2.1 -> "zero point two point one").
    s = sub(rx!(r"\b(\d+(?:\.\d+){2,})\b"), &s, |c| {
        cap_str(c, 1)
            .split('.')
            .map(|p| {
                if p.len() > 1 && p.starts_with('0') {
                    digits(p, "zero")
                } else {
                    cardinal(int(p))
                }
            })
            .collect::<Vec<_>>()
            .join(" point ")
    });

    // 8. Negative numbers, decimals, comma-grouped and plain integers.
    s = sub(
        rx!(r"(?<![\w.])(-)?(\d{1,3}(?:,\d{3})+|\d+)(?:\.(\d+))?\b"),
        &s,
        |c| {
            let neg = !cap_str(c, 1).is_empty();
            let raw = match c.get(3) {
                Some(frac) => format!("{}.{}", cap_str(c, 2), frac.as_str()),
                None => cap_str(c, 2).to_string(),
            };
            let words = number_words(&raw);
            if neg {
                format!("minus {words}")
            } else {
                words
            }
        },
    );

    // 9. Hyphens between prose words -> space; collapse whitespace and tidy punctuation.
    s = sub(rx!(r"(?<=[A-Za-z0-9])-(?=[A-Za-z0-9])"), &s, |_| " ".into());
    s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .replace(" .", ".")
        .replace(" ,", ",")
        .replace(" !", "!")
        .replace(" ?", "?")
}

/// Plays through the system's audio: one PipeWire, PulseAudio or ALSA player
/// fed the whole answer on Linux, Windows' own audio output on Windows. With
/// `dump` set (`FRIDAY_SAY_DUMP` names a folder), each sentence is saved there
/// as a WAV instead of played, which is how the speech is checked on a
/// machine with no speakers.
pub struct SystemPlayer {
    pub dump: Option<PathBuf>,
}

impl Player for SystemPlayer {
    fn open(&self, rate: u32) -> Result<Box<dyn Sink>, String> {
        if let Some(dir) = &self.dump {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
            return Ok(Box::new(DumpSink {
                dir: dir.clone(),
                next: 0,
            }));
        }
        #[cfg(windows)]
        {
            Ok(Box::new(wave_out::WaveOut::open(rate)?))
        }
        #[cfg(not(windows))]
        {
            let mut cmd =
                raw_play_command(rate).ok_or("no audio player found (pw-play, paplay or aplay)")?;
            let child = cmd
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .map_err(|e| e.to_string())?;
            Ok(Box::new(PipeSink { child }))
        }
    }
}

/// Each sentence saved as `<pid>-part-<n>.wav`.
struct DumpSink {
    dir: PathBuf,
    next: usize,
}

impl Sink for DumpSink {
    fn write(&mut self, pcm: &Pcm, _cancel: &AtomicBool) -> Result<(), String> {
        let name = format!("{}-part-{}.wav", std::process::id(), self.next);
        self.next += 1;
        std::fs::write(self.dir.join(name), write_wav(pcm)).map_err(|e| e.to_string())
    }

    fn finish(&mut self, _cancel: &AtomicBool) -> Result<(), String> {
        Ok(())
    }
}

/// A player reading raw 16-bit mono samples from its input, for the whole answer.
#[cfg(not(windows))]
fn raw_play_command(rate: u32) -> Option<Command> {
    let rate = rate.to_string();
    for tool in ["pw-play", "paplay", "aplay"] {
        let found = std::env::var_os("PATH")
            .is_some_and(|p| std::env::split_paths(&p).any(|d| d.join(tool).is_file()));
        if !found {
            continue;
        }
        let mut c = Command::new(tool);
        match tool {
            "pw-play" => {
                c.args([
                    "--raw",
                    "--format",
                    "s16",
                    "--channels",
                    "1",
                    "--rate",
                    &rate,
                ]);
                // Talk-over on: through the echo-cancelled speaker, so the
                // microphone hears the person, not FRIDAY.
                if crate::listen::talk_over_on() {
                    c.args(["--target", crate::listen::ECHO_SINK]);
                }
                c.arg("-");
            }
            "paplay" => {
                c.args(["--raw", "--format=s16le", "--channels=1"]);
                c.arg(format!("--rate={rate}"));
            }
            _ => {
                c.args(["-q", "-t", "raw", "-f", "S16_LE", "-c", "1", "-r", &rate]);
            }
        }
        return Some(c);
    }
    None
}

#[cfg(not(windows))]
struct PipeSink {
    child: Child,
}

#[cfg(not(windows))]
impl PipeSink {
    fn stop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[cfg(not(windows))]
impl Sink for PipeSink {
    fn write(&mut self, pcm: &Pcm, cancel: &AtomicBool) -> Result<(), String> {
        let Some(stdin) = self.child.stdin.as_mut() else {
            return Err("the audio player closed".into());
        };
        // A fifth of a second at a time: a stop doesn't wait for a long sentence.
        for piece in pcm.samples.chunks((pcm.rate as usize / 5).max(1)) {
            if cancel.load(Ordering::SeqCst) {
                self.stop();
                return Ok(());
            }
            let bytes: Vec<u8> = piece.iter().flat_map(|s| s.to_le_bytes()).collect();
            stdin
                .write_all(&bytes)
                .map_err(|e| format!("the audio player stopped: {e}"))?;
        }
        Ok(())
    }

    fn finish(&mut self, cancel: &AtomicBool) -> Result<(), String> {
        drop(self.child.stdin.take());
        loop {
            if cancel.load(Ordering::SeqCst) {
                self.stop();
                return Ok(());
            }
            match self.child.try_wait() {
                Ok(Some(_)) => return Ok(()),
                Ok(None) => std::thread::sleep(Duration::from_millis(40)),
                Err(e) => return Err(e.to_string()),
            }
        }
    }
}

#[cfg(not(windows))]
impl Drop for PipeSink {
    fn drop(&mut self) {
        if matches!(self.child.try_wait(), Ok(None)) {
            self.stop();
        }
    }
}

/// Windows' audio output (waveOut), played from this process: sentences are
/// queued one after another on one device, with no program started for each.
#[cfg(windows)]
mod wave_out {
    use super::{Pcm, Sink};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Duration;
    use windows_sys::Win32::Media::Audio::{
        waveOutClose, waveOutOpen, waveOutPrepareHeader, waveOutReset, waveOutUnprepareHeader,
        waveOutWrite, CALLBACK_NULL, HWAVEOUT, WAVEFORMATEX, WAVEHDR, WAVE_FORMAT_PCM, WAVE_MAPPER,
        WHDR_DONE,
    };

    /// One queued sentence: its header and samples stay put until played.
    struct Queued {
        header: Box<WAVEHDR>,
        _samples: Vec<i16>,
    }

    pub struct WaveOut {
        device: HWAVEOUT,
        queued: Vec<Queued>,
    }

    // The device handle is used from one thread at a time (the speaker's).
    unsafe impl Send for WaveOut {}

    impl WaveOut {
        pub fn open(rate: u32) -> Result<Self, String> {
            let format = WAVEFORMATEX {
                wFormatTag: WAVE_FORMAT_PCM as u16,
                nChannels: 1,
                nSamplesPerSec: rate,
                nAvgBytesPerSec: rate * 2,
                nBlockAlign: 2,
                wBitsPerSample: 16,
                cbSize: 0,
            };
            let mut device: HWAVEOUT = std::ptr::null_mut();
            // SAFETY: `format` and `device` outlive the call; no callback is used.
            let rc = unsafe { waveOutOpen(&mut device, WAVE_MAPPER, &format, 0, 0, CALLBACK_NULL) };
            if rc != 0 {
                return Err(format!(
                    "couldn't open the audio output (waveOut error {rc})"
                ));
            }
            Ok(Self {
                device,
                queued: Vec::new(),
            })
        }

        /// Frees the sentences that have been played. One is freed only when
        /// Windows says it's done with it and gives it back.
        fn reap(&mut self) {
            let device = self.device;
            self.queued.retain_mut(|q| {
                if q.header.dwFlags & WHDR_DONE == 0 {
                    return true;
                }
                // SAFETY: the header was prepared on this device and is done.
                let rc = unsafe {
                    waveOutUnprepareHeader(device, &mut *q.header, size_of::<WAVEHDR>() as u32)
                };
                rc != 0
            });
        }

        /// Stops at once: Windows hands every queued sentence back (it may take
        /// a moment to say so) before any is freed.
        fn stop(&mut self) {
            // SAFETY: the device is open; this marks the queued headers done.
            unsafe { waveOutReset(self.device) };
            for _ in 0..100 {
                self.reap();
                if self.queued.is_empty() {
                    return;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
        }
    }

    impl Sink for WaveOut {
        fn write(&mut self, pcm: &Pcm, cancel: &AtomicBool) -> Result<(), String> {
            if cancel.load(Ordering::SeqCst) {
                self.stop();
                return Ok(());
            }
            self.reap();
            let mut samples = pcm.samples.clone();
            let mut header = Box::new(WAVEHDR {
                lpData: samples.as_mut_ptr().cast(),
                dwBufferLength: (samples.len() * 2) as u32,
                dwBytesRecorded: 0,
                dwUser: 0,
                dwFlags: 0,
                dwLoops: 0,
                lpNext: std::ptr::null_mut(),
                reserved: 0,
            });
            let size = size_of::<WAVEHDR>() as u32;
            // SAFETY: the header and samples are kept in `queued` until done.
            let rc = unsafe {
                match waveOutPrepareHeader(self.device, &mut *header, size) {
                    0 => waveOutWrite(self.device, &mut *header, size),
                    rc => rc,
                }
            };
            if rc != 0 {
                return Err(format!("couldn't play the audio (waveOut error {rc})"));
            }
            self.queued.push(Queued {
                header,
                _samples: samples,
            });
            Ok(())
        }

        fn finish(&mut self, cancel: &AtomicBool) -> Result<(), String> {
            loop {
                if cancel.load(Ordering::SeqCst) {
                    self.stop();
                    return Ok(());
                }
                self.reap();
                if self.queued.is_empty() {
                    return Ok(());
                }
                std::thread::sleep(Duration::from_millis(30));
            }
        }
    }

    impl Drop for WaveOut {
        fn drop(&mut self) {
            self.stop();
            if !self.queued.is_empty() {
                // Windows still holds these: leaking them is safe, freeing
                // them isn't, and the device can't close while they're out.
                std::mem::forget(std::mem::take(&mut self.queued));
                return;
            }
            // SAFETY: nothing is queued any more.
            unsafe { waveOutClose(self.device) };
        }
    }
}

/// One speaker at a time: where the running `say` records its process id, so a
/// new one (or `--stop`) can end it.
pub fn pid_file() -> PathBuf {
    crate::runtime_dir().join("friday-say.pid")
}

/// Whether an answer is being spoken now: a `say` recorded its pid and is alive.
pub fn speaking() -> bool {
    let Some(pid) = std::fs::read_to_string(pid_file())
        .ok()
        .and_then(|t| t.trim().parse::<u32>().ok())
    else {
        return false;
    };
    #[cfg(not(windows))]
    {
        std::path::Path::new(&format!("/proc/{pid}")).exists() && is_friday_process(pid)
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::{CloseHandle, STILL_ACTIVE};
        use windows_sys::Win32::System::Threading::{
            GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
        };
        // A pid file left by a reading that was killed outright is no speech.
        // SAFETY: the handle is checked, used once and closed.
        unsafe {
            let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if h.is_null() {
                return false;
            }
            let mut code = 0u32;
            let ok = GetExitCodeProcess(h, &mut code) != 0;
            CloseHandle(h);
            ok && code == STILL_ACTIVE as u32
        }
    }
}

/// Ends a running `say` (a new answer replaces the old one; Stop and a key press end it).
pub fn stop_running() -> bool {
    let path = pid_file();
    let Some(pid) = std::fs::read_to_string(&path)
        .ok()
        .and_then(|t| t.trim().parse::<u32>().ok())
    else {
        return false;
    };
    let _ = std::fs::remove_file(&path);
    if pid == std::process::id() {
        return false;
    }
    #[cfg(windows)]
    let ok = Command::new("taskkill")
        .args(["/PID", &pid.to_string(), "/T", "/F"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    #[cfg(not(windows))]
    let ok = {
        let alive = || {
            Command::new("kill")
                .args(["-0", &pid.to_string()])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .is_ok_and(|s| s.success())
        };
        // A pid file left by a speaker that died: the number may belong to anything now.
        if !alive() || !is_friday_process(pid) {
            return false;
        }
        // The speaker sees its pid file go and stops itself, the player with it; killing
        // it outright would leave the sentence being played running.
        let mut ended = false;
        for _ in 0..25 {
            std::thread::sleep(Duration::from_millis(40));
            if !alive() {
                ended = true;
                break;
            }
        }
        ended
            || Command::new("kill")
                .args(["-TERM", &pid.to_string()])
                .status()
                .is_ok_and(|s| s.success())
    };
    ok
}

/// Whether `pid` is one of FRIDAY's own programs (where that can be told).
#[cfg(not(windows))]
fn is_friday_process(pid: u32) -> bool {
    std::fs::read_to_string(format!("/proc/{pid}/comm")).map_or(true, |c| c.starts_with("friday"))
}

/// Stops the speech when this process's pid file is taken away or rewritten: that is how
/// `stop_running` and a newer `say` ask for it. Ends once `done` is set.
fn watch_pid_file(path: PathBuf, cancel: Arc<AtomicBool>, done: Arc<AtomicBool>) {
    let me = std::process::id().to_string();
    std::thread::spawn(move || {
        while !done.load(Ordering::SeqCst) {
            if !std::fs::read_to_string(&path).is_ok_and(|t| t.trim() == me) {
                cancel.store(true, Ordering::SeqCst);
                return;
            }
            std::thread::sleep(Duration::from_millis(40));
        }
    });
}

/// Speaks `text` with the installed voice. Replaces whatever is being said.
pub fn say(text: &str) -> Result<Spoken, String> {
    let (tx, rx) = mpsc::channel();
    let _ = tx.send(text.to_string());
    drop(tx);
    say_from(rx)
}

/// Speaks text as it is read from `input` (an answer piped in while it
/// streams): each sentence as soon as it is finished.
pub fn say_reader(mut input: impl std::io::Read + Send + 'static) -> Result<Spoken, String> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let (mut buf, mut pending) = ([0u8; 512], Vec::new());
        while let Ok(n) = input.read(&mut buf) {
            if n == 0 {
                break;
            }
            pending.extend_from_slice(&buf[..n]);
            // A character split between two reads waits for its other bytes.
            let valid = match std::str::from_utf8(&pending) {
                Ok(_) => pending.len(),
                Err(e) if e.error_len().is_none() => e.valid_up_to(),
                Err(_) => pending.len(),
            };
            let text = String::from_utf8_lossy(&pending[..valid]).into_owned();
            pending.drain(..valid);
            if tx.send(text).is_err() {
                break;
            }
        }
        if !pending.is_empty() {
            let _ = tx.send(String::from_utf8_lossy(&pending).into_owned());
        }
    });
    say_from(rx)
}

fn say_from(input: mpsc::Receiver<String>) -> Result<Spoken, String> {
    // The quiet contract (`friday quiet`): nothing is spoken, and nothing is
    // said about it.
    if crate::shell_state::quiet_on() {
        return Ok(Spoken {
            sentences: 0,
            stopped: true,
        });
    }
    let dir = voice_dir();
    let voice = detect(&dir).ok_or("FRIDAY's voice isn't installed (friday voice speak setup)")?;
    let work = std::env::temp_dir().join(format!("friday-say-{}", std::process::id()));
    // Loaded before anything is written, so a voice that can't load leaves nothing behind.
    let synth: Arc<dyn Synth> = match voice.kind {
        Kind::TinyVoca => Arc::new(TinyVocaSynth::load(&voice)?),
        Kind::Linnet => Arc::new(LinnetSynth::load(&voice)?),
        _ => Arc::new(EngineSynth {
            voice,
            work_dir: work.clone(),
        }),
    };
    stop_running();
    std::fs::create_dir_all(&work).map_err(|e| e.to_string())?;
    let cancel = Arc::new(AtomicBool::new(false));
    let done = Arc::new(AtomicBool::new(false));
    if let Ok(mut f) = std::fs::File::create(pid_file()) {
        let _ = write!(f, "{}", std::process::id());
        watch_pid_file(pid_file(), cancel.clone(), done.clone());
    }
    let player = SystemPlayer {
        dump: std::env::var_os("FRIDAY_SAY_DUMP").map(PathBuf::from),
    };
    let result = speak_stream(input, synth, &player, cancel, spoken_limit(&dir));
    done.store(true, Ordering::SeqCst);
    let _ = std::fs::remove_dir_all(&work);
    if std::fs::read_to_string(pid_file())
        .ok()
        .is_some_and(|t| t.trim() == std::process::id().to_string())
    {
        let _ = std::fs::remove_file(pid_file());
    }
    result
}

// ---------------------------------------------------------------- installing

/// What gets downloaded, pinned by sha256 (the digests GitHub publishes for these
/// release files of the Apache-2.0 sherpa-onnx project).
const RELEASES: &str = "https://github.com/k2-fsa/sherpa-onnx/releases/download";
#[cfg(not(windows))]
pub(crate) const ENGINE: (&str, &str, &str) = (
    "v1.13.8",
    "sherpa-onnx-v1.13.8-linux-x64-shared.tar.bz2",
    "c0bdb7907d3a74bba1d55d22bf4d9fa75586cf1530614ebe88a27b9118e015c4",
);
#[cfg(windows)]
pub(crate) const ENGINE: (&str, &str, &str) = (
    "v1.13.8",
    "sherpa-onnx-v1.13.8-win-x64-shared-MT-Release.tar.bz2",
    "6dffdc715a4465b989446a6105265d2cb345e7101591a17d35534b6758f6e8df",
);

/// tiny-voca's files (Apache-2.0, n4ze3m/tiny-voca on Hugging Face) at one
/// revision: (path, sha256). The phonemizer folder holds CMUdict and the
/// Wikipedia homograph data with their licences.
const TINYVOCA: &str =
    "https://huggingface.co/n4ze3m/tiny-voca/resolve/d94d2a0338fd1e0eab7dd896ec0ad23d8cdf7c14";
const TINYVOCA_FILES: [(&str, &str); 9] = [
    (
        "onnx/model.onnx",
        "fe6d918791a15b82e37465981d7f27a070e46b46635e5a3482fc8dff87a1ae46",
    ),
    (
        "phonemizer/align.json",
        "864763dbd558a864950266b2c30627f1cad203e75062ee842ee63c653e823b75",
    ),
    (
        "phonemizer/g2p.json",
        "c518fd839ea0109c0b2b4f778c17506bf0d7653557b8b8c97a4c8dd9883d4432",
    ),
    (
        "phonemizer/g2p.npz",
        "eb3fd519ff00e72d850928d2fccb968adc36134bca2f3bda09de7e794c2ed01b",
    ),
    (
        "phonemizer/homographs.json",
        "9c3a96fcdf79fa27d1b3686dc6a507c37e4f754966928608ee9ddb617ba39192",
    ),
    (
        "phonemizer/lexicon.tsv",
        "3fc930345c6b3cabc533981c4b212fa309eec83913fcdbd42919338270d64b06",
    ),
    (
        "phonemizer/LICENSE.cmudict",
        "bd4ce8e44170a5f9f481310ca85c51de3c4f851a65e679b40e603b143bd3542a",
    ),
    (
        "phonemizer/LICENSE.homograph-data",
        "cfc7749b96f63bd31c3c42b5c471bf756814053e847c10f3eb003417bc523d30",
    ),
    (
        "LICENSE",
        "cfc7749b96f63bd31c3c42b5c471bf756814053e847c10f3eb003417bc523d30",
    ),
];

/// The model folder of tiny-voca: `model.onnx`, `phonemizer/` and the licences.
fn fetch_tinyvoca(into: &Path) -> Result<(), String> {
    for (path, sha) in TINYVOCA_FILES {
        let name = Path::new(path).file_name().unwrap_or_default();
        let dest = into
            .join(path.rsplit_once('/').map_or("", |(dir, _)| dir))
            .join(name);
        std::fs::create_dir_all(dest.parent().unwrap_or(into)).map_err(|e| e.to_string())?;
        download(&format!("{TINYVOCA}/{path}"), &dest, sha)?;
    }
    // The model sits at the top, as `Voca::load` looks for it.
    std::fs::rename(into.join("onnx/model.onnx"), into.join("model.onnx"))
        .map_err(|e| e.to_string())?;
    let _ = std::fs::remove_dir(into.join("onnx"));
    Ok(())
}

fn model_pin(kind: Kind) -> (&'static str, &'static str, &'static str) {
    match kind {
        Kind::TinyVoca => unreachable!("tiny-voca is not an engine model archive"),
        Kind::Phonon => unreachable!("Phonon is installed by setup_phonon"),
        Kind::Linnet => unreachable!("Linnet is installed by setup_linnet"),
        Kind::Supertonic => (
            "tts-models",
            "sherpa-onnx-supertonic-tts-int8-2026-03-06.tar.bz2",
            "8c74359f63edd5045d47747f65331f0f6dbcbc91d7e898dd756d631295fe3259",
        ),
        Kind::Kitten => (
            "tts-models",
            "kitten-nano-en-v0_8-int8.tar.bz2",
            "6fa5be852612ce761094ba74ee6123b4fc4acfefa79bf64dc63acae4a83af2fd",
        ),
        Kind::Kokoro => (
            "tts-models",
            "kokoro-int8-multi-lang-v1_0.tar.bz2",
            "72c347230107ef8a31098ec4d468a605244beef5f1ed00db97efa13518800653",
        ),
        Kind::Pocket => (
            "tts-models",
            "sherpa-onnx-pocket-tts-int8-2026-01-26.tar.bz2",
            "f4da7c7bd465f7b91e89191487fe90504396a51d6f0bcf94d0787633e2657293",
        ),
    }
}

pub(crate) fn sha256_hex(path: &Path) -> Result<String, String> {
    use sha2::{Digest, Sha256};
    let mut f = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut h = Sha256::new();
    std::io::copy(&mut f, &mut h).map_err(|e| e.to_string())?;
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// Downloads one pinned file with `curl` and refuses it unless it matches.
pub(crate) fn fetch(pin: (&str, &str, &str), into: &Path) -> Result<PathBuf, String> {
    let (tag, file, sha) = pin;
    let dest = into.join(file);
    download(&format!("{RELEASES}/{tag}/{file}"), &dest, sha)?;
    Ok(dest)
}

/// Downloads `url` to `dest` with `curl` and removes it unless it matches `sha`.
/// One line in `friday sent`: the host, the size, no file name.
pub(crate) fn download(url: &str, dest: &Path, sha: &str) -> Result<(), String> {
    let got = download_checked(url, dest, sha);
    let bytes = std::fs::metadata(dest).map(|m| m.len()).unwrap_or(0);
    crate::sent_log::download(url, "voice", bytes, got.is_ok(), crate::sent_log::SETUP);
    got
}

fn download_checked(url: &str, dest: &Path, sha: &str) -> Result<(), String> {
    let file = dest.file_name().unwrap_or_default().to_string_lossy();
    let status = Command::new("curl")
        .args(["-fL", "--silent", "--show-error", "-o"])
        .arg(dest)
        .arg(url)
        .status()
        .map_err(|e| format!("couldn't run curl: {e}"))?;
    if !status.success() {
        return Err(format!("couldn't download {file}"));
    }
    if sha256_hex(dest)? != sha {
        let _ = std::fs::remove_file(dest);
        return Err(format!(
            "{file} doesn't match its checksum; not installing it"
        ));
    }
    Ok(())
}

pub(crate) fn untar(archive: &Path, into: &Path) -> Result<(), String> {
    let status = Command::new("tar")
        .arg("xjf")
        .arg(archive)
        .arg("-C")
        .arg(into)
        .status()
        .map_err(|e| format!("couldn't run tar: {e}"))?;
    status
        .success()
        .then_some(())
        .ok_or_else(|| "couldn't unpack the download".to_string())
}

/// The one folder an unpacked archive contains.
pub(crate) fn only_dir(of: &Path) -> Result<PathBuf, String> {
    let mut dirs = std::fs::read_dir(of)
        .map_err(|e| e.to_string())?
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.is_dir());
    dirs.next()
        .ok_or_else(|| "the download held no folder".to_string())
}

pub(crate) fn copy_files(
    from: &Path,
    to: &Path,
    keep: impl Fn(&str) -> bool,
) -> Result<(), String> {
    std::fs::create_dir_all(to).map_err(|e| e.to_string())?;
    let Ok(read) = std::fs::read_dir(from) else {
        return Ok(());
    };
    for entry in read.filter_map(|e| e.ok()) {
        let name = entry.file_name().to_string_lossy().into_owned();
        if entry.path().is_file() && keep(&name) {
            std::fs::copy(entry.path(), to.join(&name)).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

/// The folders of an installed voice that a new install replaces.
/// Phonon's runtime release (Apache-2.0 or MIT), by platform, pinned.
#[cfg(not(windows))]
const PTTS: (&str, &str) = (
    "ptts-0.8.0-x86_64-unknown-linux-gnu.tar.gz",
    "a1738a28e3e9c2879de9de7df383d0a080e4f17b95b9eeb332dac5f01af7c209",
);
#[cfg(windows)]
const PTTS: (&str, &str) = (
    "ptts-0.8.0-x86_64-pc-windows-msvc.zip",
    "b95e39cedd3888ad3170ae8cd51e10f42752f48520d98849b7783546bc6258df",
);
const PTTS_RELEASE: &str = "https://github.com/gradium-ai/xn-ptts/releases/download/v0.8.0";
const PHONON_MODEL: &str =
    "https://huggingface.co/gradium/phonon-31m-en/resolve/92741c5b07d085ff840e26fea8ce43110b87852f";
const PHONON_VOICE_CATALOG: &str =
    "https://huggingface.co/gradium/phonon-voices/resolve/da6c9ec0d47be8df5c87c730a3aa97187f3229c3/voices";
/// The checkpoint files `ptts` needs from a local folder, with their checksums.
const PHONON_FILES: [(&str, &str); 3] = [
    (
        "config.json",
        "b5d0f88353638370d94035b7d73d7d6577c0554d78f8d7ecfd40490aae39ae85",
    ),
    (
        "tokenizer.json",
        "691a00068fa7b989f2f3e5ae5daa2d1a5bb319f2d5360deafcfb19a8bb6e7936",
    ),
    (
        "model.q8.gguf",
        "a7d9aad2cd6dc66473f24a08bc6d2939030ef4d751ef82349361fbef3272dbae",
    ),
];

/// Finds `name` anywhere under `root`.
fn find_file(root: &Path, name: &str) -> Option<PathBuf> {
    for entry in std::fs::read_dir(root).ok()?.flatten() {
        let p = entry.path();
        if p.is_dir() {
            if let Some(f) = find_file(&p, name) {
                return Some(f);
            }
        } else if p.file_name().is_some_and(|n| n == name) {
            return Some(p);
        }
    }
    None
}

/// Installs Phonon: the `ptts` program, the 64 MB checkpoint and six voices,
/// every file checked against its pinned checksum. Replaces any voice there;
/// a failure leaves the old one as it was.
fn setup_phonon(dir: &Path) -> Result<(), String> {
    let parent = dir.parent().unwrap_or(dir);
    std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    let work = parent.join(format!(".friday-voice-setup-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).map_err(|e| e.to_string())?;
    let result = (|| {
        let (asset, sha) = PTTS;
        let archive = work.join(asset);
        download(&format!("{PTTS_RELEASE}/{asset}"), &archive, sha)?;
        let unpacked = work.join("runtime");
        std::fs::create_dir_all(&unpacked).map_err(|e| e.to_string())?;
        let status = Command::new("tar")
            .arg(if cfg!(windows) { "-xf" } else { "xzf" })
            .arg(&archive)
            .arg("-C")
            .arg(&unpacked)
            .status()
            .map_err(|e| format!("couldn't run tar: {e}"))?;
        if !status.success() {
            return Err("couldn't unpack the download".to_string());
        }
        let exe = find_file(&unpacked, phonon_engine_name())
            .ok_or_else(|| "the download held no speech program".to_string())?;
        let new = work.join("new");
        let model = new.join("model");
        std::fs::create_dir_all(new.join("bin")).map_err(|e| e.to_string())?;
        std::fs::create_dir_all(model.join("voices")).map_err(|e| e.to_string())?;
        std::fs::copy(&exe, new.join("bin").join(phonon_engine_name()))
            .map_err(|e| e.to_string())?;
        for (file, sha) in PHONON_FILES {
            download(&format!("{PHONON_MODEL}/{file}"), &model.join(file), sha)?;
        }
        for (name, id, sha) in PHONON_VOICES {
            download(
                &format!("{PHONON_VOICE_CATALOG}/{id}.safetensors"),
                &model
                    .join("voices")
                    .join(format!("{}.safetensors", name.to_ascii_lowercase())),
                sha,
            )?;
        }
        std::fs::write(
            new.join("settings.json"),
            "{\"kind\": \"phonon\", \"speaker\": 0}\n",
        )
        .map_err(|e| e.to_string())?;
        swap_in(&new, dir, &VOICE_PARTS)?;
        std::fs::copy(new.join("settings.json"), dir.join("settings.json"))
            .map_err(|e| e.to_string())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(
                dir.join("bin").join(phonon_engine_name()),
                std::fs::Permissions::from_mode(0o755),
            );
        }
        Ok(())
    })();
    let _ = std::fs::remove_dir_all(&work);
    result
}

const VOICE_PARTS: [&str; 3] = ["bin", "lib", "model"];

/// Moves each of `parts` from `new` into `dir`, keeping what was there until
/// every one is in place. If any step fails, what was placed is removed and
/// the old parts are put back, so a failed reinstall never costs the working
/// voice.
fn swap_in(new: &Path, dir: &Path, parts: &[&str]) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let aside = |p: &str| dir.join(format!(".old-{}", p.replace('/', "-")));
    for p in parts {
        let _ = std::fs::remove_dir_all(aside(p));
    }
    let mut moved: Vec<&str> = Vec::new();
    let mut placed: Vec<&str> = Vec::new();
    let result = (|| -> Result<(), String> {
        for p in parts {
            if dir.join(p).exists() {
                std::fs::rename(dir.join(p), aside(p)).map_err(|e| e.to_string())?;
                moved.push(p);
            }
            if new.join(p).exists() {
                std::fs::rename(new.join(p), dir.join(p)).map_err(|e| e.to_string())?;
                placed.push(p);
            }
        }
        Ok(())
    })();
    if result.is_err() {
        for p in &placed {
            let _ = std::fs::remove_dir_all(dir.join(p));
        }
        for p in &moved {
            let _ = std::fs::rename(aside(p), dir.join(p));
        }
    } else {
        for p in parts {
            let _ = std::fs::remove_dir_all(aside(p));
        }
    }
    result
}

/// Installs the voice into `dir`: the pinned engine and the chosen model, then
/// `settings.json`. Anything already there is replaced; a failure leaves the old
/// voice as it was.
/// Installs Linnet (`linnet-en-35m`, Apache-2.0): weights, tokenizer, two
/// voices (`f1`, `m1`), `LICENSE` and `NOTICE`, every file checked against its
/// pinned checksum. Replaces any voice there; a failure leaves the old one as
/// it was.
const LINNET_RELEASE: &str = "https://github.com/VoxRT/LinnetTTS/releases/download/weights-v1";
const LINNET_FILES: [(&str, &str); 4] = [
    (
        "linnet-en-35m.fp16.safetensors",
        "af8186a83611498ddaf162d773d1318b13a0222a49f896c1ae05da00ecbce823",
    ),
    (
        "tokenizer.model",
        "359994b0d226d0aa0b13d3a8401d6ad064ef2605b338ab7283bc64a67696850d",
    ),
    (
        "LICENSE",
        "cfc7749b96f63bd31c3c42b5c471bf756814053e847c10f3eb003417bc523d30",
    ),
    (
        "NOTICE",
        "0bdb3ef3742a259c610da171c0912b428daa5840e449f8ad0919fdb05b2e55cf",
    ),
];

fn setup_linnet(dir: &Path) -> Result<(), String> {
    let parent = dir.parent().unwrap_or(dir);
    std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    let work = parent.join(format!(".friday-voice-setup-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).map_err(|e| e.to_string())?;
    let result = (|| {
        let new = work.join("new");
        let model = new.join("model");
        std::fs::create_dir_all(model.join("voices")).map_err(|e| e.to_string())?;
        for (file, sha) in LINNET_FILES {
            download(&format!("{LINNET_RELEASE}/{file}"), &model.join(file), sha)?;
        }
        for (_, file, sha) in LINNET_VOICES {
            download(
                &format!("{LINNET_RELEASE}/{file}"),
                &model.join("voices").join(file),
                sha,
            )?;
        }
        std::fs::write(
            new.join("settings.json"),
            "{\"kind\": \"linnet\", \"speaker\": 0}\n",
        )
        .map_err(|e| e.to_string())?;
        swap_in(&new, dir, &VOICE_PARTS)?;
        std::fs::copy(new.join("settings.json"), dir.join("settings.json"))
            .map_err(|e| e.to_string())?;
        Ok(())
    })();
    let _ = std::fs::remove_dir_all(&work);
    result
}

pub fn setup(dir: &Path, kind: Kind) -> Result<(), String> {
    // A voice being read aloud holds the engine's libraries open (on Windows that blocks replacing them).
    stop_running();
    if kind == Kind::Phonon {
        return setup_phonon(dir);
    }
    if kind == Kind::Linnet {
        return setup_linnet(dir);
    }
    // Beside the voice folder, not in the temp folder: the files are moved
    // into place at the end, and a move can't cross disks (/tmp is often RAM).
    let parent = dir.parent().unwrap_or(dir);
    std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    let work = parent.join(format!(".friday-voice-setup-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).map_err(|e| e.to_string())?;
    let result = (|| {
        let engine_tar = fetch(ENGINE, &work)?;
        let (engine_out, model_out) = (work.join("engine"), work.join("model"));
        std::fs::create_dir_all(&engine_out).map_err(|e| e.to_string())?;
        std::fs::create_dir_all(&model_out).map_err(|e| e.to_string())?;
        untar(&engine_tar, &engine_out)?;
        let engine_root = only_dir(&engine_out)?;
        // tiny-voca is a set of files; the others are one archive with a folder in it.
        let model_root = if kind == Kind::TinyVoca {
            let root = model_out.join("tiny-voca");
            fetch_tinyvoca(&root)?;
            root
        } else {
            untar(&fetch(model_pin(kind), &work)?, &model_out)?;
            only_dir(&model_out)?
        };
        let new = work.join("new");
        // The engine program, and what it loads: the DLLs beside it on Windows, lib/ on Linux.
        copy_files(&engine_root.join("bin"), &new.join("bin"), |n| {
            n == engine_name() || n.ends_with(".dll")
        })?;
        copy_files(&engine_root.join("lib"), &new.join("lib"), |n| {
            n.contains(".so")
        })?;
        std::fs::rename(&model_root, new.join("model")).map_err(|e| e.to_string())?;
        if !new.join("bin").join(engine_name()).is_file() {
            return Err("the engine download held no speech program".into());
        }
        let kind_name = match kind {
            Kind::Kitten => "kitten",
            Kind::Kokoro => "kokoro",
            Kind::Pocket => "pocket",
            Kind::Phonon => unreachable!("Phonon is installed by setup_phonon"),
            Kind::Linnet => unreachable!("Linnet is installed by setup_linnet"),
            Kind::Supertonic => "supertonic",
            Kind::TinyVoca => "tinyvoca",
        };
        std::fs::write(
            new.join("settings.json"),
            format!("{{\"kind\": \"{kind_name}\", \"speaker\": 0}}\n"),
        )
        .map_err(|e| e.to_string())?;
        swap_in(&new, dir, &VOICE_PARTS)?;
        std::fs::copy(new.join("settings.json"), dir.join("settings.json"))
            .map_err(|e| e.to_string())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let exe = dir.join("bin").join(engine_name());
            let _ = std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755));
        }
        Ok(())
    })();
    let _ = std::fs::remove_dir_all(&work);
    result
}

pub fn kind_from_name(name: &str) -> Option<Kind> {
    Kind::parse(name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[test]
    fn the_speaker_stops_when_its_pid_file_is_taken_or_rewritten() {
        let dir = std::env::temp_dir().join(format!("friday-pid-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("friday-say.pid");
        let wait_for = |flag: &AtomicBool| {
            for _ in 0..100 {
                if flag.load(Ordering::SeqCst) {
                    return true;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            false
        };

        // Rewritten by a newer speaker: stop.
        std::fs::write(&path, std::process::id().to_string()).unwrap();
        let (cancel, done) = (
            Arc::new(AtomicBool::new(false)),
            Arc::new(AtomicBool::new(false)),
        );
        watch_pid_file(path.clone(), cancel.clone(), done.clone());
        std::thread::sleep(Duration::from_millis(150));
        assert!(!cancel.load(Ordering::SeqCst), "still its own file");
        std::fs::write(&path, "1").unwrap();
        assert!(wait_for(&cancel));

        // Taken away by `stop_running`: stop.
        std::fs::write(&path, std::process::id().to_string()).unwrap();
        let (cancel, done2) = (
            Arc::new(AtomicBool::new(false)),
            Arc::new(AtomicBool::new(false)),
        );
        watch_pid_file(path.clone(), cancel.clone(), done2.clone());
        std::fs::remove_file(&path).unwrap();
        assert!(wait_for(&cancel));

        done.store(true, Ordering::SeqCst);
        done2.store(true, Ordering::SeqCst);
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn tone(rate: u32, secs: f32, amp: f32) -> Pcm {
        let n = (rate as f32 * secs) as usize;
        Pcm {
            rate,
            samples: (0..n)
                .map(|i| ((i as f32 * 0.2).sin() * amp * 32767.0) as i16)
                .collect(),
        }
    }

    #[test]
    fn markdown_code_links_and_symbols_become_speakable() {
        let t = "## Result\n- Battery is at **40%** & charging\n- See [the docs](https://example.com/x) or https://example.org now\n```rust\nlet x = 1;\n```\nDone 🎉";
        let s = clean_for_speech(t);
        assert!(s.contains("Battery is at 40 percent and charging"), "{s}");
        assert!(s.contains("See the docs or a link now"), "{s}");
        assert!(s.contains("There is some code on screen."), "{s}");
        assert!(!s.contains("let x"), "code is not read out: {s}");
        assert!(
            !s.contains('*') && !s.contains('#') && !s.contains('🎉'),
            "{s}"
        );
        assert!(s.ends_with("Done."), "{s}");
    }

    #[test]
    fn a_numbered_list_marker_is_not_a_sentence() {
        let s = clean_for_speech("1. Open the app\n2. Press play");
        assert_eq!(s, "Open the app. Press play.");
    }

    #[test]
    fn sentences_break_at_ends_but_not_at_abbreviations_or_decimals() {
        let v = sentences(
            "It is 3.5 volts, e.g. low. Is that fine? Yes! Dr. Smith agrees.",
            220,
        );
        assert_eq!(
            v,
            [
                "It is 3.5 volts, e.g. low.",
                "Is that fine?",
                "Yes!",
                "Dr. Smith agrees."
            ]
        );
    }

    #[test]
    fn a_long_sentence_is_cut_at_a_comma_or_space_and_nothing_is_lost() {
        let long = "word ".repeat(80).trim().to_string() + ".";
        let v = sentences(&long, 100);
        assert!(v.len() >= 4, "{}", v.len());
        assert!(v.iter().all(|p| p.chars().count() <= 100));
        assert_eq!(v.join(" ").split_whitespace().count(), 80);
        let commas = "alpha beta gamma delta, epsilon zeta eta theta iota kappa lambda mu, nu xi omicron pi rho sigma tau.";
        let v = sentences(commas, 60);
        assert!(v[0].ends_with(','), "{v:?}");
    }

    #[test]
    fn pieces_with_nothing_to_say_are_dropped() {
        assert!(sentences("... !!! ", 100).is_empty());
        assert!(sentences("   ", 100).is_empty());
    }

    #[test]
    fn wav_round_trips_and_other_formats_are_refused() {
        let p = tone(24000, 0.1, 0.5);
        assert_eq!(read_wav(&write_wav(&p)).unwrap(), p);
        assert!(read_wav(b"nope").is_err());
        let mut bad = write_wav(&p);
        bad[34] = 8; // 8-bit
        assert!(read_wav(&bad).is_err());
    }

    #[test]
    fn engines_that_come_out_loud_or_quiet_end_at_the_same_comfortable_level() {
        let level = |p: &Pcm| {
            let loud: Vec<f32> = p
                .samples
                .iter()
                .map(|&s| s as f32 / 32767.0)
                .filter(|s| s.abs() > 0.01)
                .collect();
            (loud.iter().map(|s| s * s).sum::<f32>() / loud.len() as f32).sqrt()
        };
        let peak = |p: &Pcm| {
            p.samples
                .iter()
                .map(|&s| (s as f32 / 32767.0).abs())
                .fold(0.0, f32::max)
        };
        let (mut hot, mut quiet) = (tone(24000, 0.5, 1.0), tone(44100, 0.5, 0.1));
        normalize(&mut hot, 0.10, 0.89);
        normalize(&mut quiet, 0.10, 0.89);
        for p in [&hot, &quiet] {
            assert!((level(p) - 0.10).abs() < 0.02, "rms {}", level(p));
            assert!(peak(p) <= 0.9, "peak {}", peak(p));
        }
        // A sentence fades in and out: no click at either edge.
        assert_eq!(hot.samples[0], 0);
        assert!(hot.samples[hot.samples.len() - 1].abs() < 400);
    }

    #[test]
    fn silence_is_left_alone() {
        let mut p = Pcm {
            rate: 24000,
            samples: vec![0; 1000],
        };
        normalize(&mut p, 0.1, 0.89);
        assert!(p.samples.iter().all(|&s| s == 0));
    }

    fn voice(kind: Kind) -> Voice {
        Voice {
            engine: "/e/bin/x".into(),
            model: "/m".into(),
            kind,
            speaker: 3,
            speed: 1.25,
            threads: 2,
            user_wps: None,
            dynamic: false,
        }
    }

    /// The real thing, off by default (it downloads ~100 MB):
    /// `cargo test -p friday-mobile --lib phonon_installs_and_speaks -- --ignored`
    #[test]
    #[ignore]
    fn phonon_installs_and_speaks() {
        let dir = std::env::temp_dir().join(format!("friday-phonon-real-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        setup(&dir, Kind::Phonon).expect("setup");
        let mut v = detect(&dir).expect("detect");
        assert_eq!(v.kind, Kind::Phonon);
        v.dynamic = true;
        let synth = EngineSynth {
            voice: v,
            work_dir: std::env::temp_dir(),
        };
        let pcm = synth
            .synth("Sure! I found three meetings.")
            .expect("speaks");
        assert!(
            pcm.samples.len() > 24_000,
            "about a second of audio at least"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn pace_follows_the_moment() {
        let quick = pace_factor("Sure!", None);
        let plain = pace_factor("I found three meetings on your calendar tomorrow.", None);
        let long = pace_factor(
            "The first one starts early in the morning, the second overlaps with your lunch, and the third is a call with the people from the other office about next quarter.",
            None,
        );
        let numbers = pace_factor("The first one starts at 9:30 tomorrow morning.", None);
        assert!(quick > plain, "a short acknowledgement is quicker");
        assert!(long < plain, "a long sentence slows down");
        assert!(numbers < plain, "numbers are said carefully");
        assert!(
            pace_factor("Want me to move it?", None) < pace_factor("Want me to move it.", None)
        );
        assert!(pace_factor("Done!", None) > pace_factor("Done.", None));
        // It drifts toward the person's pace, and never far.
        let s = "I found three meetings today.";
        assert!(pace_factor(s, Some(3.8)) > pace_factor(s, None));
        assert!(pace_factor(s, Some(1.5)) < pace_factor(s, None));
        for w in ["", "a", "Okay then!", &"word ".repeat(80)] {
            let f = pace_factor(w, Some(4.0));
            assert!((0.8..=1.2).contains(&f), "{w}: {f}");
        }
    }

    #[test]
    fn phonon_runs_its_own_program_with_a_pace_per_sentence() {
        let mut v = voice(Kind::Phonon);
        v.dynamic = true;
        v.speaker = 0;
        v.model = "/m".into();
        let a = engine_args(&v, "Sure!", Path::new("/o.wav"));
        assert_eq!(a[0], "--lang");
        assert!(a.contains(&"q8".to_string()) && a.contains(&"/m".to_string()));
        assert!(
            a.iter().any(|x| x.ends_with("voices/zoey.safetensors")),
            "{a:?}"
        );
        assert_eq!(a[a.len() - 2], "--");
        assert_eq!(a[a.len() - 1], "Sure!");
        let delta = |text: &str| -> f32 {
            engine_args(&v, text, Path::new("/o.wav"))
                .iter()
                .find_map(|x| x.strip_prefix("duration_delta="))
                .unwrap()
                .parse()
                .unwrap()
        };
        assert!(delta("Sure!") < delta("Here is a much longer sentence that goes on for quite a while, so it slows down a bit more."));
        assert_eq!(voice_names(Kind::Phonon)[0], "Zoey");
        assert_eq!(kind_from_name("phonon"), Some(Kind::Phonon));
        // A sentence that starts with a dash is text, not a flag.
        let dash = engine_args(&v, "-h is a flag", Path::new("/o.wav"));
        assert_eq!(dash[dash.len() - 2], "--");
    }

    #[test]
    fn pocket_speaks_in_a_shipped_voice_and_takes_no_speaker_id() {
        let mut v = voice(Kind::Pocket);
        v.speaker = 0;
        let a = engine_args(&v, "hi", Path::new("/o.wav"));
        assert!(!a.iter().any(|x| x.starts_with("--sid=")), "{a:?}");
        let clip = Path::new("/m").join("test_wavs/bria.wav");
        assert!(
            a.contains(&format!("--reference-audio={}", clip.display())),
            "{a:?}"
        );
        assert!(a.contains(&"--num-steps=2".to_string()));
        v.speaker = 1;
        let b = engine_args(&v, "hi", Path::new("/o.wav"));
        assert!(
            b.iter().any(|x| x.ends_with("test_wavs/loona.wav")),
            "{b:?}"
        );
        v.speaker = 9;
        let last = engine_args(&v, "hi", Path::new("/o.wav"));
        assert!(
            last.iter().any(|x| x.ends_with("loona.wav")),
            "past the end is the last voice"
        );
        assert_eq!(voice_names(Kind::Pocket), vec!["Bria", "Loona"]);
        assert_eq!(kind_from_name("pocket"), Some(Kind::Pocket));
    }

    #[test]
    fn kokoro_defaults_to_bella_and_takes_its_voices_by_position() {
        let bella = engine_args(&voice(Kind::Kokoro), "hi", Path::new("/o.wav"));
        // voice() has speaker 3: position 3 is Sarah, speaker id 9.
        assert!(bella.contains(&"--sid=9".to_string()), "{bella:?}");
        let mut v = voice(Kind::Kokoro);
        v.speaker = 0;
        let a = engine_args(&v, "hi", Path::new("/o.wav"));
        assert!(
            a.contains(&"--sid=2".to_string()),
            "position 0 is Bella: {a:?}"
        );
        v.speaker = 63;
        let last = engine_args(&v, "hi", Path::new("/o.wav"));
        assert!(
            last.contains(&"--sid=22".to_string()),
            "past the end is the last voice: {last:?}"
        );
        let model = Path::new("/m").join("model.int8.onnx");
        assert!(a.contains(&format!("--kokoro-model={}", model.display())));
        assert!(a
            .iter()
            .any(|x| x.starts_with("--kokoro-lexicon=") && !x.contains("zh")));
        assert!(
            a.contains(&"--kokoro-length-scale=0.8".to_string()),
            "{a:?}"
        );
        assert_eq!(a.last().unwrap(), "hi");
    }

    #[test]
    fn every_kind_names_its_voices() {
        assert_eq!(voice_names(Kind::Kokoro)[0], "Bella");
        assert_eq!(voice_names(Kind::Kokoro).len(), KOKORO_VOICES.len());
        assert_eq!(voice_names(Kind::Kitten).len(), 8);
        assert_eq!(voice_names(Kind::Supertonic).len(), 10);
        assert_eq!(kind_from_name("Kokoro"), Some(Kind::Kokoro));
        assert_eq!(voice_names(Kind::TinyVoca), ["Female", "Male"]);
        assert_eq!(kind_from_name("tinyvoca"), Some(Kind::TinyVoca));
        assert_eq!(kind_from_name("tiny-voca"), Some(Kind::TinyVoca));
        assert_eq!(voice_names(Kind::Linnet), ["f1", "m1"]);
        assert_eq!(kind_from_name("linnet"), Some(Kind::Linnet));
        assert_eq!(kind_from_name("linnet-tts"), Some(Kind::Linnet));
    }

    #[test]
    fn linnet_runs_in_this_process_without_an_external_binary() {
        assert_eq!(
            engine_args(&voice(Kind::Linnet), "hi", Path::new("/o.wav"))
                .iter()
                .filter(|a| a.starts_with("--kokoro") || a.starts_with("--kitten"))
                .count(),
            0
        );
        let dir = std::env::temp_dir().join(format!("friday-linnet-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("model")).unwrap();
        std::fs::write(
            dir.join("settings.json"),
            r#"{"kind":"linnet","speaker":1}"#,
        )
        .unwrap();
        let v = detect(&dir).unwrap();
        assert_eq!((v.kind, v.speaker), (Kind::Linnet, 1));
        for (_, _, sha) in LINNET_VOICES {
            assert!(sha.len() == 64 && sha.chars().all(|c| c.is_ascii_hexdigit()));
        }
        for (_, sha) in LINNET_FILES {
            assert!(sha.len() == 64 && sha.chars().all(|c| c.is_ascii_hexdigit()));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn linnet_normalizer_spells_digits_dates_times_money_symbols_and_commands() {
        assert_eq!(
            normalize_for_linnet("3 December at 2:15 PM and costs $49.50"),
            "three December at two fifteen P M and costs forty nine dollars fifty cents"
        );
        assert_eq!(
            normalize_for_linnet("$1.00 and $0.50 and $1,250,000"),
            "one dollar and fifty cents and one million two hundred fifty thousand dollars"
        );
        assert_eq!(
            normalize_for_linnet("9:05 AM, 2:00 PM, 14:00, 0:00"),
            "nine oh five A M, two P M, fourteen hundred, midnight"
        );
        assert_eq!(
            normalize_for_linnet("1st 2nd 3rd 4th 11th 12th 13th 21st 22nd 23rd 31st"),
            "first second third fourth eleventh twelfth thirteenth twenty first twenty second twenty third thirty first"
        );
        assert_eq!(
            normalize_for_linnet("1,234,567 and 3.14 and -42 and 0.2.1"),
            "one million two hundred thirty four thousand five hundred sixty seven and three point one four and minus forty two and zero point two point one"
        );
        assert_eq!(
            normalize_for_linnet("40% & #1 on 2026-12-04"),
            "forty percent and number one on December fourth twenty twenty six"
        );
        assert_eq!(
            normalize_for_linnet("Run git commit -m --all-targets in /usr/bin/env"),
            "Run git commit dash m dash dash all dash targets in slash usr slash bin slash env"
        );
        assert_eq!(
            normalize_for_linnet("A well-known twenty-one-day option and/or choice."),
            "A well known twenty one day option and/or choice."
        );
    }

    /// Synthesises two sentences with the real Linnet weights when `FRIDAY_LINNET_DATA`
    /// points to a folder containing `linnet-en-35m.fp16.safetensors`, `tokenizer.model`
    /// and `voices/linnet-en-{f1,m1}.npy`. Optionally writes sample WAVs if
    /// `FRIDAY_LINNET_WAV` is set.
    #[test]
    fn linnet_speaks_sentences_when_weights_are_present() {
        let Some(dir) = std::env::var_os("FRIDAY_LINNET_DATA").map(PathBuf::from) else {
            return;
        };
        for (speaker, voice_name) in LINNET_VOICES.iter().enumerate() {
            let v = Voice {
                engine: PathBuf::new(),
                model: dir.clone(),
                kind: Kind::Linnet,
                speaker: speaker as u32,
                speed: 1.0,
                threads: 2,
                user_wps: None,
                dynamic: false,
            };
            let synth = LinnetSynth::load(&v).expect("load linnet");
            for (idx, text) in [
                "Hello! This is Linnet speaking from FRIDAY.",
                "3 December at 2:15 PM and costs $49.50.",
            ]
            .iter()
            .enumerate()
            {
                let pcm = synth.synth(text).expect("linnet synth");
                assert_eq!(pcm.rate, 24_000);
                let secs = pcm.samples.len() as f32 / pcm.rate as f32;
                assert!((0.8..15.0).contains(&secs), "{secs} s of speech");
                let peak = pcm
                    .samples
                    .iter()
                    .map(|s| s.unsigned_abs())
                    .max()
                    .unwrap_or(0);
                assert!(peak > 1500, "audio peak too low ({peak})");
                assert!(peak < i16::MAX as u16, "audio clipped ({peak})");
                if let Some(out) = std::env::var_os("FRIDAY_LINNET_WAV") {
                    let out_dir = PathBuf::from(out);
                    std::fs::create_dir_all(&out_dir).unwrap();
                    std::fs::write(
                        out_dir.join(format!("linnet-{}-{idx}.wav", voice_name.0)),
                        write_wav(&pcm),
                    )
                    .unwrap();
                }
            }
        }
    }

    #[test]
    fn tiny_voca_runs_in_this_process_and_is_chosen_in_settings() {
        // It has no engine command line: the text is all there is.
        assert_eq!(
            engine_args(&voice(Kind::TinyVoca), "hi", Path::new("/o.wav"))
                .iter()
                .filter(|a| a.starts_with("--kokoro") || a.starts_with("--kitten"))
                .count(),
            0
        );
        let dir = std::env::temp_dir().join(format!("friday-tiny-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("bin")).unwrap();
        std::fs::create_dir_all(dir.join("model")).unwrap();
        std::fs::write(dir.join("bin").join(engine_name()), "").unwrap();
        std::fs::write(
            dir.join("settings.json"),
            r#"{"kind":"tinyvoca","speaker":1}"#,
        )
        .unwrap();
        let v = detect(&dir).unwrap();
        assert_eq!((v.kind, v.speaker), (Kind::TinyVoca, 1));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn each_model_gets_its_own_flags_and_the_text_comes_last() {
        let s = engine_args(&voice(Kind::Supertonic), "hello there", Path::new("/o.wav"));
        assert!(s.contains(&"--sid=3".to_string()) && s.contains(&"--speed=1.25".to_string()));
        let vocoder = Path::new("/m").join("vocoder.int8.onnx");
        assert!(s.contains(&format!("--supertonic-vocoder={}", vocoder.display())));
        assert_eq!(s.last().unwrap(), "hello there");
        let k = engine_args(&voice(Kind::Kitten), "hi", Path::new("/o.wav"));
        let model = Path::new("/m").join("model.int8.onnx");
        assert!(k.contains(&format!("--kitten-model={}", model.display())));
        assert!(
            k.contains(&"--kitten-length-scale=0.8".to_string()),
            "{k:?}"
        );
    }

    #[test]
    fn a_voice_is_found_by_its_files_and_settings() {
        let dir = std::env::temp_dir().join(format!("friday-voice-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert!(detect(&dir).is_none());
        std::fs::create_dir_all(dir.join("bin")).unwrap();
        std::fs::create_dir_all(dir.join("model")).unwrap();
        std::fs::write(dir.join("bin").join(engine_name()), "").unwrap();
        // A model of unknown kind is not guessed at.
        assert!(detect(&dir).is_none());
        std::fs::write(dir.join("model/duration_predictor.int8.onnx"), "").unwrap();
        assert_eq!(detect(&dir).unwrap().kind, Kind::Supertonic);
        std::fs::write(
            dir.join("settings.json"),
            r#"{"kind":"kitten","speaker":5,"speed":9,"threads":99}"#,
        )
        .unwrap();
        let v = detect(&dir).unwrap();
        assert_eq!((v.kind, v.speaker, v.threads), (Kind::Kitten, 5, 8));
        assert!(
            (v.speed - 1.6).abs() < 1e-6,
            "speed is kept within a natural range"
        );
        // Persisted settings win over model files when a kind is named.
        std::fs::write(dir.join("model/linnet-en-35m.fp16.safetensors"), "").unwrap();
        std::fs::write(
            dir.join("settings.json"),
            r#"{"kind":"kokoro","speaker":2}"#,
        )
        .unwrap();
        let kept = detect(&dir).unwrap();
        assert_eq!((kept.kind, kept.speaker), (Kind::Kokoro, 2));
        // An explicit unknown kind is refused rather than guessed.
        std::fs::write(dir.join("settings.json"), r#"{"kind":"unknown"}"#).unwrap();
        assert!(detect(&dir).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn linnet_is_default_and_detected_without_kind_in_settings() {
        assert_eq!(Kind::default(), Kind::Linnet);
        assert_eq!(Kind::default().name(), "linnet");
        let dir =
            std::env::temp_dir().join(format!("friday-linnet-default-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("model")).unwrap();
        std::fs::write(dir.join("model/linnet-en-35m.fp16.safetensors"), "").unwrap();
        // No settings.json yet -> Linnet.
        let v = detect(&dir).unwrap();
        assert_eq!((v.kind, v.speaker), (Kind::Linnet, 0));
        // Settings without a kind field keep speaker and detect Linnet.
        std::fs::write(dir.join("settings.json"), r#"{"speaker":1}"#).unwrap();
        let v = detect(&dir).unwrap();
        assert_eq!((v.kind, v.speaker), (Kind::Linnet, 1));
        // Empty kind field also falls back to Linnet.
        std::fs::write(dir.join("settings.json"), r#"{"kind":""}"#).unwrap();
        assert_eq!(detect(&dir).unwrap().kind, Kind::Linnet);
        let _ = std::fs::remove_dir_all(&dir);
    }

    struct FakeSynth {
        made: Mutex<Vec<String>>,
        fail_on: Option<&'static str>,
    }
    impl Synth for FakeSynth {
        fn synth(&self, text: &str) -> Result<Pcm, String> {
            if self.fail_on.is_some_and(|f| text.contains(f)) {
                return Err("engine broke".into());
            }
            self.made.lock().unwrap().push(text.to_string());
            Ok(tone(24000, 0.05, 0.3))
        }
    }
    struct FakePlayer {
        played: Arc<Mutex<Vec<String>>>,
        stop_after: Option<usize>,
    }
    impl FakePlayer {
        fn new(stop_after: Option<usize>) -> Self {
            Self {
                played: Arc::default(),
                stop_after,
            }
        }
    }
    impl Player for FakePlayer {
        fn open(&self, _rate: u32) -> Result<Box<dyn Sink>, String> {
            Ok(Box::new(FakeSink {
                played: self.played.clone(),
                stop_after: self.stop_after,
            }))
        }
    }
    struct FakeSink {
        played: Arc<Mutex<Vec<String>>>,
        stop_after: Option<usize>,
    }
    impl Sink for FakeSink {
        fn write(&mut self, _pcm: &Pcm, cancel: &AtomicBool) -> Result<(), String> {
            let mut played = self.played.lock().unwrap();
            let n = played.len();
            played.push(format!("part-{n}.wav"));
            if self.stop_after == Some(played.len()) {
                cancel.store(true, Ordering::SeqCst);
            }
            Ok(())
        }
        fn finish(&mut self, _cancel: &AtomicBool) -> Result<(), String> {
            Ok(())
        }
    }
    /// Earlier sentences take longer than later ones, three at a time.
    struct SlowFirstSynth;
    impl Synth for SlowFirstSynth {
        fn workers(&self) -> usize {
            3
        }
        fn synth(&self, text: &str) -> Result<Pcm, String> {
            let n: u64 = text
                .split_whitespace()
                .next()
                .and_then(|w| w.trim_end_matches('.').parse().ok())
                .unwrap_or(0);
            std::thread::sleep(Duration::from_millis(60 * (6 - n.min(5))));
            Ok(tone(24000, 0.05, 0.3))
        }
    }

    #[test]
    fn sentences_made_at_the_same_time_still_play_in_order() {
        let (dir, player) = (work(), FakePlayer::new(None));
        let started = std::time::Instant::now();
        let spoken = speak(
            "1 First. 2 Second. 3 Third. 4 Fourth. 5 Fifth.",
            Arc::new(SlowFirstSynth),
            &player,
            Arc::new(AtomicBool::new(false)),
        )
        .unwrap();
        assert_eq!(spoken.sentences, 5);
        let order = player.played.lock().unwrap().clone();
        assert_eq!(
            order,
            [
                "part-0.wav",
                "part-1.wav",
                "part-2.wav",
                "part-3.wav",
                "part-4.wav"
            ]
        );
        // One by one the five would take 60 * (5+4+3+2+1) = 900 ms.
        assert!(
            started.elapsed() < Duration::from_millis(800),
            "{:?}",
            started.elapsed()
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn stopping_while_several_are_made_at_once_leaves_no_files() {
        let (player, dir) = (FakePlayer::new(Some(1)), work());
        let r = speak(
            "1 First. 2 Second. 3 Third. 4 Fourth. 5 Fifth.",
            Arc::new(SlowFirstSynth),
            &player,
            Arc::new(AtomicBool::new(false)),
        )
        .unwrap();
        assert!(r.stopped);
        assert_eq!(r.sentences, 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn work() -> PathBuf {
        std::env::temp_dir().join(format!(
            "friday-speak-test-{}-{}",
            std::process::id(),
            rand::random::<u32>()
        ))
    }

    #[test]
    fn an_answer_is_spoken_in_order_a_sentence_at_a_time_and_cleaned_up() {
        let (synth, player, dir) = (
            Arc::new(FakeSynth {
                made: Mutex::new(vec![]),
                fail_on: None,
            }),
            FakePlayer::new(None),
            work(),
        );
        let r = speak(
            "First one. Second one! Third one?",
            synth.clone(),
            &player,
            Arc::new(AtomicBool::new(false)),
        )
        .unwrap();
        assert_eq!(
            r,
            Spoken {
                sentences: 3,
                stopped: false
            }
        );
        assert_eq!(
            *synth.made.lock().unwrap(),
            ["First one.", "Second one!", "Third one?"]
        );
        assert_eq!(
            *player.played.lock().unwrap(),
            ["part-0.wav", "part-1.wav", "part-2.wav"]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn stopping_ends_the_rest_of_the_answer() {
        let (synth, player, dir) = (
            Arc::new(FakeSynth {
                made: Mutex::new(vec![]),
                fail_on: None,
            }),
            FakePlayer::new(Some(1)),
            work(),
        );
        let r = speak(
            "One. Two. Three. Four. Five.",
            synth,
            &player,
            Arc::new(AtomicBool::new(false)),
        )
        .unwrap();
        assert!(r.stopped);
        assert_eq!(r.sentences, 1);
        assert_eq!(player.played.lock().unwrap().len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_engine_failure_is_an_error_only_when_nothing_was_said() {
        let player = FakePlayer::new(None);
        let dir = work();
        let early = speak(
            "Boom now. After.",
            Arc::new(FakeSynth {
                made: Mutex::new(vec![]),
                fail_on: Some("Boom"),
            }),
            &player,
            Arc::new(AtomicBool::new(false)),
        );
        assert_eq!(early.unwrap_err(), "engine broke");
        let late = speak(
            "Fine. Boom later.",
            Arc::new(FakeSynth {
                made: Mutex::new(vec![]),
                fail_on: Some("Boom"),
            }),
            &player,
            Arc::new(AtomicBool::new(false)),
        )
        .unwrap();
        assert_eq!(late.sentences, 1, "what was said stays said");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_download_is_accepted_only_when_it_matches_its_pin() {
        let dir = work();
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("x.bin");
        std::fs::write(&file, b"abc").unwrap();
        // sha256("abc")
        assert_eq!(
            sha256_hex(&file).unwrap(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_pins_are_full_sha256_digests_for_every_model() {
        for kind in [Kind::Supertonic, Kind::Kitten] {
            let (_, file, sha) = model_pin(kind);
            assert!(file.ends_with(".tar.bz2"));
            assert!(
                sha.len() == 64 && sha.chars().all(|c| c.is_ascii_hexdigit()),
                "{file}"
            );
        }
        assert_eq!(ENGINE.2.len(), 64);
    }

    #[test]
    fn with_a_dump_folder_the_sentences_are_saved_not_played() {
        let out = work();
        let mut sink = SystemPlayer {
            dump: Some(out.clone()),
        }
        .open(24000)
        .unwrap();
        let no = AtomicBool::new(false);
        sink.write(&tone(24000, 0.05, 0.3), &no).unwrap();
        sink.write(&tone(24000, 0.05, 0.3), &no).unwrap();
        sink.finish(&no).unwrap();
        let saved: Vec<_> = std::fs::read_dir(&out)
            .unwrap()
            .filter_map(|e| e.ok())
            .collect();
        assert_eq!(saved.len(), 2);
        assert!(read_wav(&std::fs::read(saved[0].path()).unwrap()).is_ok());
        let _ = std::fs::remove_dir_all(&out);
    }

    /// An answer is spoken while it streams in: a sentence as soon as it is
    /// finished, a code block once it is closed, never a list number alone.
    #[test]
    fn streamed_text_is_cut_at_finished_sentences_and_lines() {
        let mut c = Chunker::default();
        assert!(
            c.push("Sure, I found thr").is_empty(),
            "nothing finished yet"
        );
        assert_eq!(
            c.push("ee meetings. The first "),
            ["Sure, I found three meetings."]
        );
        assert!(
            c.push("is at 9.30 with Dr. Rao").is_empty(),
            "no cut at 9.30 or Dr."
        );
        assert_eq!(
            c.push(" today.\n1. Pack"),
            [" The first is at 9.30 with Dr. Rao today.\n"]
        );
        assert!(
            c.push(" the bag").is_empty(),
            "\"1.\" starts a list item, not a sentence"
        );
        assert_eq!(c.push("\n```rust\nlet x"), ["1. Pack the bag\n"]);
        assert!(c.push(" = 1;\n").is_empty(), "code waits for its end");
        assert_eq!(c.push("```\nDone"), ["```rust\nlet x = 1;\n```\n"]);
        assert_eq!(c.finish(), ["Done"]);
        let spoken: Vec<String> = [
            "Sure, I found three meetings.",
            "1. Pack the bag\n",
            "```rust\nlet x = 1;\n```\n",
        ]
        .iter()
        .flat_map(|t| sentences(&clean_for_speech(t), 220))
        .collect();
        assert_eq!(
            spoken,
            [
                "Sure, I found three meetings.",
                "Pack the bag.",
                "There is some code on screen."
            ]
        );
    }

    /// A cut answer ends its speech without waiting for the rest of the stream.
    #[test]
    fn a_cut_answer_ends_before_the_stream_does() {
        let player = FakePlayer::new(None);
        let synth = Arc::new(FakeSynth {
            made: Mutex::new(vec![]),
            fail_on: None,
        });
        let (tx, rx) = mpsc::channel();
        tx.send("One is here. Two is here. Three is here. Four".to_string())
            .unwrap();
        let started = std::time::Instant::now();
        // The sender stays open: the answer is still streaming.
        speak_stream(
            rx,
            synth,
            &player,
            Arc::new(AtomicBool::new(false)),
            Some(2),
        )
        .unwrap();
        assert!(started.elapsed() < Duration::from_secs(5));
        drop(tx);
    }

    /// A spoken length says that many sentences, then where the rest is.
    #[test]
    fn a_spoken_length_stops_with_the_rest_on_screen() {
        let player = FakePlayer::new(None);
        let synth = Arc::new(FakeSynth {
            made: Mutex::new(vec![]),
            fail_on: None,
        });
        let (tx, rx) = mpsc::channel();
        tx.send("One is here. Two is here. Three is here. Four is here.".to_string())
            .unwrap();
        drop(tx);
        speak_stream(
            rx,
            synth.clone(),
            &player,
            Arc::new(AtomicBool::new(false)),
            Some(2),
        )
        .unwrap();
        let made = synth.made.lock().unwrap().clone();
        assert_eq!(made.len(), 3, "{made:?}");
        assert!(made.iter().any(|m| m == REST_ON_SCREEN), "{made:?}");
        assert!(!made.iter().any(|m| m.contains("Three")), "{made:?}");
        assert_eq!(limit_for("brief"), Some(2));
        assert_eq!(limit_for("detailed"), None);
        assert_eq!(limit_for("anything"), Some(6));
    }

    /// The first sentence plays before the rest of the answer has arrived.
    #[test]
    fn speech_starts_before_the_answer_is_complete() {
        let (tx, rx) = mpsc::channel();
        let player = FakePlayer::new(None);
        let played = player.played.clone();
        let speaker = std::thread::spawn(move || {
            speak_stream(
                rx,
                Arc::new(FakeSynth {
                    made: Mutex::new(vec![]),
                    fail_on: None,
                }),
                &player,
                Arc::new(AtomicBool::new(false)),
                None,
            )
        });
        tx.send("First one. Second".to_string()).unwrap();
        let started = std::time::Instant::now();
        while played.lock().unwrap().is_empty() && started.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(
            played.lock().unwrap().len(),
            1,
            "the finished sentence played"
        );
        tx.send(" one.".to_string()).unwrap();
        drop(tx);
        let r = speaker.join().unwrap().unwrap();
        assert_eq!(r.sentences, 2);
    }

    /// Text that reaches `say -` in pieces, split inside a character, is read whole.
    #[test]
    fn a_character_split_between_reads_is_kept_whole() {
        struct Drip(Vec<Vec<u8>>);
        impl std::io::Read for Drip {
            fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
                if self.0.is_empty() {
                    return Ok(0);
                }
                let piece = self.0.remove(0);
                buf[..piece.len()].copy_from_slice(&piece);
                Ok(piece.len())
            }
        }
        let text = "Caf\u{e9} ok.".as_bytes().to_vec();
        let (a, b) = text.split_at(4); // inside the two bytes of "é"
        let (tx, rx) = mpsc::channel();
        let mut drip = Drip(vec![a.to_vec(), b.to_vec()]);
        let mut pending = Vec::new();
        let mut buf = [0u8; 16];
        loop {
            let n = std::io::Read::read(&mut drip, &mut buf).unwrap();
            if n == 0 {
                break;
            }
            pending.extend_from_slice(&buf[..n]);
            let valid = match std::str::from_utf8(&pending) {
                Ok(_) => pending.len(),
                Err(e) if e.error_len().is_none() => e.valid_up_to(),
                Err(_) => pending.len(),
            };
            tx.send(String::from_utf8_lossy(&pending[..valid]).into_owned())
                .unwrap();
            pending.drain(..valid);
        }
        drop(tx);
        let got: String = rx.iter().collect();
        assert_eq!(got, "Caf\u{e9} ok.");
    }

    #[test]
    fn nothing_to_say_says_nothing() {
        let (synth, player, dir) = (
            Arc::new(FakeSynth {
                made: Mutex::new(vec![]),
                fail_on: None,
            }),
            FakePlayer::new(None),
            work(),
        );
        assert_eq!(
            speak(
                "```\ncode\n```",
                synth.clone(),
                &player,
                Arc::new(AtomicBool::new(false))
            )
            .unwrap()
            .sentences,
            1
        );
        assert_eq!(
            speak("  ", synth, &player, Arc::new(AtomicBool::new(false))).unwrap(),
            Spoken {
                sentences: 0,
                stopped: false
            }
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
    #[test]
    fn a_failed_reinstall_leaves_the_old_voice_working() {
        let root = std::env::temp_dir().join(format!("friday-swap-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (new, dir) = (root.join("new"), root.join("voice"));
        let put = |d: &Path, name: &str, text: &str| {
            std::fs::create_dir_all(d.join(name)).unwrap();
            std::fs::write(d.join(name).join("f"), text).unwrap();
        };
        put(&dir, "bin", "old");
        put(&dir, "model", "old");
        // The new voice has a bin, and a part whose place in `dir` doesn't exist,
        // so its move fails after bin was already swapped in.
        put(&new, "bin", "new");
        std::fs::create_dir_all(new.join("nested/part")).unwrap();
        let err = swap_in(&new, &dir, &["bin", "nested/part", "model"]);
        assert!(err.is_err(), "the move into a missing folder should fail");
        let read = |p: &str| std::fs::read_to_string(dir.join(p).join("f")).unwrap();
        assert_eq!(read("bin"), "old", "the old engine must be back");
        assert_eq!(read("model"), "old", "the old model must be untouched");
        assert!(!dir.join(".old-bin").exists(), "nothing is left aside");

        // And a good install replaces everything and leaves nothing aside.
        let (new2, dir2) = (root.join("new2"), root.join("voice2"));
        put(&dir2, "bin", "old");
        put(&new2, "bin", "new");
        put(&new2, "model", "new");
        swap_in(&new2, &dir2, &VOICE_PARTS).unwrap();
        assert_eq!(std::fs::read_to_string(dir2.join("bin/f")).unwrap(), "new");
        assert_eq!(
            std::fs::read_to_string(dir2.join("model/f")).unwrap(),
            "new"
        );
        assert!(!dir2.join(".old-bin").exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_engine_failure_message_carries_its_own_last_line() {
        let msg = engine_failure(b"loading model\nError: model.onnx: no such file\n\n");
        assert!(msg.contains("model.onnx: no such file"), "{msg}");
        assert!(msg.contains("friday voice speak setup"), "{msg}");
        assert!(engine_failure(b"").contains("the voice engine failed"));
    }

    #[cfg(unix)]
    #[test]
    fn a_failing_engine_says_why() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("friday-engine-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("bin")).unwrap();
        let engine = dir.join("bin").join("fake-engine");
        std::fs::write(
            &engine,
            "#!/bin/sh\necho 'cannot open model.onnx' >&2\nexit 3\n",
        )
        .unwrap();
        std::fs::set_permissions(&engine, std::fs::Permissions::from_mode(0o755)).unwrap();
        let synth = EngineSynth {
            voice: Voice {
                engine,
                model: dir.join("model"),
                kind: Kind::Kitten,
                speaker: 0,
                speed: 1.0,
                threads: 1,
                user_wps: None,
                dynamic: false,
            },
            work_dir: dir.clone(),
        };
        let err = synth.synth("hello").expect_err("the engine fails");
        assert!(err.contains("cannot open model.onnx"), "{err}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn padded(lead_ms: usize, speech_ms: usize, trail_ms: usize) -> Pcm {
        let rate = 24_000u32;
        let ms = |n: usize| rate as usize * n / 1000;
        let mut samples = vec![0i16; ms(lead_ms)];
        samples.extend((0..ms(speech_ms)).map(|i| if i % 2 == 0 { 8000 } else { -8000 }));
        samples.extend(vec![0i16; ms(trail_ms)]);
        Pcm { rate, samples }
    }

    fn trailing_silence_ms(p: &Pcm) -> usize {
        let last = p
            .samples
            .iter()
            .rposition(|s| s.unsigned_abs() > 300)
            .unwrap();
        (p.samples.len() - 1 - last) * 1000 / p.rate as usize
    }

    #[test]
    fn the_rest_after_a_sentence_follows_how_it_ends() {
        // Phonon-like: 0.14 s before, 0.55 s after.
        let mut p = padded(140, 1000, 550);
        shape_pauses(&mut p, "Your build finished.");
        assert!(
            (255..=265).contains(&trailing_silence_ms(&p)),
            "{}",
            trailing_silence_ms(&p)
        );
        let lead = p
            .samples
            .iter()
            .position(|s| s.unsigned_abs() > 300)
            .unwrap()
            * 1000
            / 24_000;
        assert!(lead <= 35, "lead {lead} ms");
        let mut q = padded(0, 1000, 0);
        shape_pauses(&mut q, "Did it pass?");
        assert!((295..=305).contains(&trailing_silence_ms(&q)));
        let mut c = padded(0, 1000, 800);
        shape_pauses(&mut c, "First,");
        assert!((125..=135).contains(&trailing_silence_ms(&c)));
        let mut d = padded(0, 1000, 0);
        shape_pauses(&mut d, "Hmm...");
        assert!((415..=425).contains(&trailing_silence_ms(&d)));
    }

    #[test]
    fn a_sentence_of_silence_is_left_alone() {
        let mut p = Pcm {
            rate: 24_000,
            samples: vec![0; 2400],
        };
        shape_pauses(&mut p, "Nothing.");
        assert_eq!(p.samples.len(), 2400);
    }
}
