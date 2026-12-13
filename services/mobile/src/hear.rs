//! The speech-to-text engines (`friday voice hear`). For English the default is
//! Moonshine (MIT): the base model where the computer has memory to spare, the
//! tiny one where it has not; more accurate than whisper.cpp base.en and
//! several times faster. whisper.cpp stays as the fallback (nothing else is
//! installed yet, or Moonshine fails) and Parakeet as the opt-in accuracy
//! engine. They run through sherpa-onnx's `sherpa-onnx-offline` program, one
//! piece at a time like whisper, on this computer; the audio is never kept or
//! sent. Nothing is downloaded until a person sets one up; pinned by sha256
//! like the voices.

use std::path::{Path, PathBuf};

/// One engine a person can choose.
pub struct Engine {
    pub name: &'static str,
    pub about: &'static str,
    archive: &'static str,
    sha: &'static str,
    /// Its folder beside the program. Moonshine tiny keeps the name "moonshine"
    /// from before there was a base model, so older installs still count.
    folder: &'static str,
    /// The archive's size, for what setup says before it downloads.
    mb: u32,
}

pub const ENGINES: [Engine; 3] = [
    Engine {
        name: "parakeet",
        about: "NVIDIA Parakeet 110M (CC-BY-4.0): the most accurate here, about 1 s for a long ask, 0.3 GB.",
        archive: "sherpa-onnx-nemo-parakeet_tdt_ctc_110m-en-36000-int8.tar.bz2",
        sha: "17f945007b52ccd8b7200ffc7c5652e9e8e961dfdf479cefcabd06cf5703630b",
        folder: "parakeet",
        mb: 104,
    },
    Engine {
        name: "moonshine-base",
        about: "Moonshine base (MIT): the default for English with 1.5 GB or more of free memory; more accurate than whisper.cpp and about three times faster, 0.4 GB of memory.",
        archive: "sherpa-onnx-moonshine-base-en-quantized-2026-02-27.tar.bz2",
        sha: "43232c1d13013d37317163baec3135bd771a186a4356f28c889bab453bb0e891",
        folder: "moonshine-base",
        mb: 111,
    },
    Engine {
        name: "moonshine-tiny",
        about: "Moonshine tiny (MIT): the default for English with less free memory; about as accurate as whisper.cpp at half the memory (0.15 GB) and the fastest.",
        archive: "sherpa-onnx-moonshine-tiny-en-quantized-2026-02-27.tar.bz2",
        sha: "9ec31b342d8fa3240c3b81b8f82e1cf7e3ac467c93ca5a999b741d5887164f8d",
        folder: "moonshine",
        mb: 30,
    },
];

/// `moonshine` on its own means whichever size fits this computer.
const MOONSHINE: &str = "moonshine";
/// Free memory, in MB, from which Moonshine base is used instead of tiny.
const BASE_MIN_FREE_MB: u64 = 1536;

/// The recognizer program, pinned like the voices' engine package but kept
/// apart from it: 1.13.8 (the voices' package) makes Moonshine fail on any
/// piece over about 9 s, and 2.0 (the release that fixed it) dropped the
/// espeak-ng phonemizer the Kitten voice needs, so each keeps its own.
/// The "no TTS" build is the same program and ONNX Runtime without the voices.
#[cfg(not(windows))]
const PROGRAM: (&str, &str, &str) = (
    "v2.0.4",
    "sherpa-onnx-v2.0.4-linux-x64-shared-no-tts.tar.bz2",
    "cfcec5d93bf52bd3d4653fe766a6cf6018ca2986563a4245617b9353c1eb1327",
);
#[cfg(windows)]
const PROGRAM: (&str, &str, &str) = (
    "v2.0.4",
    "sherpa-onnx-v2.0.4-win-x64-shared-MT-Release-no-tts.tar.bz2",
    "156c0bc9d11c2e487988af145b1884e52b407930e4fbe5f0ff16fb65c7a639a8",
);

/// Moonshine's longest piece, in seconds. The pinned program handles 35 s, but
/// the model is made for short speech: a long ask is cut at a quiet moment
/// before 30 s.
const MOONSHINE_MAX: usize = 25;
/// What an older install's program (1.13.8) can do: nothing past about 9 s.
const MOONSHINE_MAX_OLD: usize = 7;

fn dir() -> PathBuf {
    crate::speech::voice_dir()
        .parent()
        .map(|p| p.join("hear"))
        .unwrap_or_else(|| PathBuf::from("hear"))
}

fn choice_file() -> PathBuf {
    friday_intelligence::egress::state_dir_from(|k| std::env::var(k).ok(), cfg!(windows))
        .join("hear-engine")
}

fn program() -> PathBuf {
    dir().join("bin").join(if cfg!(windows) {
        "sherpa-onnx-offline.exe"
    } else {
        "sherpa-onnx-offline"
    })
}

/// The release tag of the installed program, written when it was installed.
fn program_version_file() -> PathBuf {
    dir().join("program-version")
}

/// Is the installed program the pinned one? Installs from before the pin
/// carry the older 1.13.8 and no marker.
fn program_current() -> bool {
    std::fs::read_to_string(program_version_file()).is_ok_and(|t| t.trim() == PROGRAM.0)
}

fn installed(e: &Engine) -> bool {
    program().is_file() && dir().join(e.folder).is_dir()
}

/// Memory the computer can give now, in MB.
fn free_mb() -> u64 {
    let mut sys = sysinfo::System::new();
    sys.refresh_memory();
    sys.available_memory() / 1_048_576
}

/// The Moonshine size for a computer with this much free memory.
fn moonshine_for(free_mb: u64) -> &'static Engine {
    if free_mb >= BASE_MIN_FREE_MB {
        &ENGINES[1]
    } else {
        &ENGINES[2]
    }
}

/// The engine by name; `moonshine` is the size that fits this computer.
fn find(name: &str) -> Option<&'static Engine> {
    if name == MOONSHINE {
        return Some(moonshine_for(free_mb()));
    }
    ENGINES.iter().find(|e| e.name == name)
}

/// Which engine hears, from the person's choice (the text of the choice file,
/// if any), what is installed and the free memory. None is whisper.cpp: the
/// person chose it, or nothing else is installed. With no choice (or one that
/// is not installed) the default for English is Moonshine, the size that fits
/// the memory, or the other size if only that one is installed.
fn pick(
    choice: Option<&str>,
    is_installed: impl Fn(&Engine) -> bool,
    free_mb: u64,
) -> Option<&'static Engine> {
    match choice.map(str::trim) {
        Some("whisper") => return None,
        Some(name) if name != MOONSHINE => {
            if let Some(e) = ENGINES.iter().find(|e| e.name == name && is_installed(e)) {
                return Some(e);
            }
        }
        _ => {}
    }
    let want = moonshine_for(free_mb);
    let other = if want.name == ENGINES[1].name {
        &ENGINES[2]
    } else {
        &ENGINES[1]
    };
    [want, other].into_iter().find(|e| is_installed(e))
}

/// The engine that hears now, or None for whisper.cpp.
pub fn chosen() -> Option<&'static Engine> {
    if !crate::features::on("hear-engines") {
        return None;
    }
    let choice = std::fs::read_to_string(choice_file()).ok();
    pick(choice.as_deref(), installed, free_mb())
}

/// What `find_whisper` hands the callers when an engine is chosen: the
/// program and the engine's folder, which `transcribe_as` tells apart from
/// whisper by the program's name.
pub fn pair() -> Option<(PathBuf, PathBuf)> {
    let e = chosen()?;
    Some((program(), dir().join(e.folder)))
}

pub fn is_engine(bin: &Path) -> bool {
    bin.file_stem().is_some_and(|n| n == "sherpa-onnx-offline")
}

/// Picks an engine, or `whisper` for whisper.cpp only.
pub fn choose(name: &str) -> Result<(), String> {
    let file = choice_file();
    if name != "whisper" {
        let e = find(name).ok_or_else(|| format!("no engine called {name}"))?;
        if !installed(e) {
            return Err(format!(
                "{name} isn't installed: friday voice hear setup {name}"
            ));
        }
    }
    if let Some(d) = file.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    std::fs::write(&file, name).map_err(|e| e.to_string())
}

pub fn status() -> String {
    let now = chosen().map_or("whisper", |e| e.name);
    let default = moonshine_for(free_mb()).name;
    let mut out = format!(
        "Hearing: {now}\n  moonshine the default for English: {default} on this computer (friday voice hear setup moonshine)\n  whisper   whisper.cpp base.en, the fallback; \"friday voice hear whisper\" uses only it\n"
    );
    for e in &ENGINES {
        let state = if installed(e) {
            "installed"
        } else {
            "not installed"
        };
        out += &format!("  {:<14} {} ({state})\n", e.name, e.about);
    }
    out
}

/// Installs an engine (`moonshine`: the size that fits this computer) and
/// picks it. Says what it downloads first.
pub fn setup(name: &str) -> Result<(), String> {
    let e = find(name).ok_or_else(|| format!("no engine called {name}"))?;
    install(e)?;
    choose(name)
}

/// Installs the default for English (Moonshine, the size that fits) if no
/// Moonshine is there yet, and leaves the person's choice alone. This is the
/// step `friday voice setup` and the Windows "Set up talking" button add.
pub fn setup_default() -> Result<&'static str, String> {
    let e = moonshine_for(free_mb());
    if !installed(&ENGINES[1]) && !installed(&ENGINES[2]) {
        install(e)?;
    }
    Ok(e.name)
}

/// The program (once) and the model, checked against the pinned checksums.
fn install(e: &Engine) -> Result<(), String> {
    let root = dir();
    let program_wanted = !program().is_file() || !program_current();
    println!(
        "Downloading {} ({} MB{}, checked against a pinned checksum; hearing stays on this computer)...",
        e.name,
        e.mb,
        if program_wanted {
            " and the recognizer program, about 40 MB, once"
        } else {
            ""
        }
    );
    std::fs::create_dir_all(&root).map_err(|e| e.to_string())?;
    let work = root.join(format!(".setup-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).map_err(|e| e.to_string())?;
    let result: Result<(), String> = (|| {
        if program_wanted {
            let out = work.join("engine");
            std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
            crate::speech::untar(&crate::speech::fetch(PROGRAM, &work)?, &out)?;
            let top = crate::speech::only_dir(&out)?;
            let exe = program();
            let exe = exe.file_name().unwrap_or_default().to_string_lossy();
            crate::speech::copy_files(&top.join("bin"), &root.join("bin"), |n| {
                n == exe || n.ends_with(".dll")
            })?;
            crate::speech::copy_files(&top.join("lib"), &root.join("lib"), |n| n.contains(".so"))?;
        }
        let out = work.join("model");
        std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
        let archive = crate::speech::fetch(("asr-models", e.archive, e.sha), &work)?;
        crate::speech::untar(&archive, &out)?;
        let model = crate::speech::only_dir(&out)?;
        let _ = std::fs::remove_dir_all(root.join(e.folder));
        std::fs::rename(&model, root.join(e.folder)).map_err(|e| e.to_string())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(program(), std::fs::Permissions::from_mode(0o755));
        }
        if !program().is_file() {
            return Err("the engine download held no recognizer program".into());
        }
        std::fs::write(program_version_file(), PROGRAM.0).map_err(|e| e.to_string())?;
        Ok(())
    })();
    let _ = std::fs::remove_dir_all(&work);
    result
}

/// The program's arguments for an engine's folder (`model`), by what is in it.
fn model_args(model: &Path) -> Vec<String> {
    let f = |n: &str| model.join(n).to_string_lossy().into_owned();
    if model.join("model.int8.onnx").is_file() {
        vec![
            format!("--nemo-ctc-model={}", f("model.int8.onnx")),
            format!("--tokens={}", f("tokens.txt")),
        ]
    } else {
        vec![
            format!("--moonshine-encoder={}", f("encoder_model.ort")),
            format!(
                "--moonshine-merged-decoder={}",
                f("decoder_model_merged.ort")
            ),
            format!("--tokens={}", f("tokens.txt")),
        ]
    }
}

/// The text of the first JSON line of the program's output that has one.
fn text_of(out: &str) -> String {
    out.lines()
        .filter_map(|l| serde_json::from_str::<serde_json::Value>(l.trim()).ok())
        .find_map(|v| {
            v.get("text")?
                .as_str()
                .map(|t| t.split_whitespace().collect::<Vec<_>>().join(" "))
        })
        .unwrap_or_default()
}

/// Recognizes one piece of speech with the program and folder `find_whisper`
/// handed back. Pieces too long for Moonshine are cut and joined. Ok(None):
/// it ran and heard no words; Err: it could not run (a missing or broken
/// program, a crash, a timeout), so the caller may use whisper.cpp instead.
pub fn recognize(bin: &Path, model: &Path, samples: &[i16]) -> Result<Option<String>, String> {
    let max = if model.join("encoder_model.ort").is_file() {
        let secs = if program_current() {
            MOONSHINE_MAX
        } else {
            MOONSHINE_MAX_OLD
        };
        secs * crate::listen::RATE
    } else {
        usize::MAX
    };
    recognize_in(bin, model, samples, max)
}

/// `recognize` with the longest piece the engine may be given, in samples.
fn recognize_in(
    bin: &Path,
    model: &Path,
    samples: &[i16],
    max: usize,
) -> Result<Option<String>, String> {
    let mut parts = Vec::new();
    for piece in pieces(samples, max) {
        parts.extend(recognize_one(bin, model, piece)?);
    }
    let text = parts.join(" ");
    Ok((!text.is_empty()).then_some(text))
}

/// Cuts `samples` into pieces of at most `max`, each cut at the quietest tenth
/// of a second in the last three seconds it could have, so a word isn't split.
fn pieces(mut samples: &[i16], max: usize) -> Vec<&[i16]> {
    const FRAME: usize = crate::listen::FRAME;
    let mut out = Vec::new();
    while samples.len() > max {
        let from = max.saturating_sub(3 * crate::listen::RATE);
        let cut = (from..=max - FRAME)
            .step_by(FRAME)
            .min_by(|&a, &b| {
                let (qa, qb) = (
                    crate::listen::rms(&samples[a..a + FRAME]),
                    crate::listen::rms(&samples[b..b + FRAME]),
                );
                qa.total_cmp(&qb)
            })
            .map_or(max, |i| i + FRAME / 2);
        let (head, rest) = samples.split_at(cut);
        out.push(head);
        samples = rest;
    }
    if !samples.is_empty() {
        out.push(samples);
    }
    out
}

fn recognize_one(bin: &Path, model: &Path, samples: &[i16]) -> Result<Option<String>, String> {
    let file = crate::runtime_dir().join(format!("friday-hear-{}.wav", std::process::id()));
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut opts, 0o600);
    let written = opts
        .open(&file)
        .and_then(|mut f| std::io::Write::write_all(&mut f, &crate::listen::wav_bytes(samples)));
    if let Err(e) = written {
        let _ = std::fs::remove_file(&file);
        return Err(format!("couldn't write the piece: {e}"));
    }
    let mut cmd = std::process::Command::new(bin);
    cmd.arg("--num-threads=2")
        .args(model_args(model))
        .arg(&file);
    if let Some(lib) = bin.parent().and_then(|b| b.parent()).map(|r| r.join("lib")) {
        cmd.env("LD_LIBRARY_PATH", lib);
    }
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut cmd, 0x0800_0000);
    let out = crate::listen::with_timeout(cmd.stderr(std::process::Stdio::null()));
    let _ = std::fs::remove_file(&file);
    let out = out.map_err(|e| format!("couldn't run the recognizer: {e}"))?;
    if !out.status.success() {
        return Err("the recognizer failed".into());
    }
    let text = text_of(&String::from_utf8_lossy(&out.stdout));
    Ok((!text.is_empty()).then_some(text))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_text_comes_out_of_the_programs_json_line() {
        let out = "Started\n{\"lang\": \"\", \"emotion\": \"\", \"text\": \"hello \\\"world\\\" now\", \"tokens\": [\"a\"]}\nDone";
        assert_eq!(text_of(out), "hello \"world\" now");
        assert_eq!(text_of("{\"text\": \"caf\\u00e9\\nbar\"}"), "café bar");
        assert_eq!(text_of("no json here"), "");
        assert_eq!(text_of("{\"text\": \"\"}"), "");
    }

    #[test]
    fn a_model_folder_picks_its_arguments() {
        let d = std::env::temp_dir().join(format!("friday-hear-test-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("model.int8.onnx"), b"x").unwrap();
        assert!(model_args(&d)[0].starts_with("--nemo-ctc-model="));
        std::fs::remove_file(d.join("model.int8.onnx")).unwrap();
        assert!(model_args(&d)[0].starts_with("--moonshine-encoder="));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_pins_are_full_digests() {
        for e in &ENGINES {
            assert_eq!(e.sha.len(), 64, "{}", e.name);
            assert!(e.sha.chars().all(|c| c.is_ascii_hexdigit()), "{}", e.name);
            assert!(e.archive.ends_with(".tar.bz2"));
            assert!(e.mb > 0);
        }
        assert_eq!(PROGRAM.2.len(), 64);
        // The release tag and the file name agree (a half-done bump would 404).
        assert!(PROGRAM.1.contains(PROGRAM.0));
        assert!(PROGRAM.1.contains("no-tts"));
    }

    #[test]
    fn the_engine_list_names_each_pinned_model_once() {
        let names: Vec<_> = ENGINES.iter().map(|e| e.name).collect();
        assert_eq!(names, ["parakeet", "moonshine-base", "moonshine-tiny"]);
        let mut folders: Vec<_> = ENGINES.iter().map(|e| e.folder).collect();
        folders.sort_unstable();
        folders.dedup();
        assert_eq!(folders.len(), ENGINES.len());
        // The index the memory rule uses.
        assert!(ENGINES[1].archive.contains("moonshine-base-en"));
        assert!(ENGINES[2].archive.contains("moonshine-tiny-en"));
        // Older installs of the tiny model keep their folder.
        assert_eq!(ENGINES[2].folder, "moonshine");
        assert_eq!(
            ENGINES[2].sha,
            "9ec31b342d8fa3240c3b81b8f82e1cf7e3ac467c93ca5a999b741d5887164f8d"
        );
    }

    #[test]
    fn moonshine_base_needs_a_gigabyte_and_a_half_free() {
        assert_eq!(moonshine_for(8000).name, "moonshine-base");
        assert_eq!(moonshine_for(1536).name, "moonshine-base");
        assert_eq!(moonshine_for(1535).name, "moonshine-tiny");
        assert_eq!(moonshine_for(0).name, "moonshine-tiny");
    }

    #[test]
    fn the_default_is_moonshine_and_whisper_is_the_fallback() {
        let all = |_: &Engine| true;
        let only = |names: &'static [&'static str]| move |e: &Engine| names.contains(&e.name);
        let name = |e: Option<&Engine>| e.map(|e| e.name);
        // Nothing installed, or nothing picked and nothing Moonshine: whisper.cpp.
        assert_eq!(name(pick(None, |_| false, 8000)), None);
        assert_eq!(name(pick(None, only(&["parakeet"]), 8000)), None);
        // No choice: Moonshine, the size that fits the memory.
        assert_eq!(name(pick(None, all, 8000)), Some("moonshine-base"));
        assert_eq!(name(pick(None, all, 1000)), Some("moonshine-tiny"));
        // Only the other size is installed: it hears (it beats whisper.cpp).
        assert_eq!(
            name(pick(None, only(&["moonshine-tiny"]), 8000)),
            Some("moonshine-tiny")
        );
        assert_eq!(
            name(pick(None, only(&["moonshine-base"]), 1000)),
            Some("moonshine-base")
        );
        // The alias and an empty choice file mean the default.
        assert_eq!(
            name(pick(Some("moonshine\n"), all, 8000)),
            Some("moonshine-base")
        );
        assert_eq!(name(pick(Some(""), all, 8000)), Some("moonshine-base"));
        // Whisper is a choice too.
        assert_eq!(name(pick(Some("whisper"), all, 8000)), None);
        // Parakeet stays selectable; if it went away the default takes over.
        assert_eq!(name(pick(Some("parakeet"), all, 1000)), Some("parakeet"));
        assert_eq!(
            name(pick(Some("parakeet"), only(&["moonshine-tiny"]), 8000)),
            Some("moonshine-tiny")
        );
        assert_eq!(name(pick(Some("parakeet"), |_| false, 8000)), None);
        // A name nobody knows is not an engine.
        assert_eq!(name(pick(Some("nope"), all, 8000)), Some("moonshine-base"));
    }

    #[test]
    fn an_engine_that_is_not_installed_cannot_be_picked() {
        let d = std::env::temp_dir().join(format!("friday-hear-pick-{}", std::process::id()));
        std::env::set_var("FRIDAY_VOICE_DIR", d.join("voice"));
        assert!(choose("parakeet").is_err());
        assert!(choose("moonshine").is_err());
        assert!(choose("moonshine-base").is_err());
        assert!(choose("nope").is_err());
        assert!(chosen().is_none());
    }

    /// A long dictation reaches the program in pieces under the limit, in order,
    /// and the texts are joined (a stand-in program that counts what it is given).
    #[cfg(unix)]
    #[test]
    fn a_long_dictation_reaches_the_program_in_short_pieces() {
        use std::os::unix::fs::PermissionsExt;
        let d = std::env::temp_dir().join(format!("friday-hear-long-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("bin")).unwrap();
        std::fs::create_dir_all(d.join("model")).unwrap();
        let log = d.join("sizes");
        let bin = d.join("bin").join("sherpa-onnx-offline");
        std::fs::write(
            &bin,
            format!(
                "#!/bin/sh\nfor a; do f=\"$a\"; done\nwc -c < \"$f\" >> '{}'\necho '{{\"text\": \"piece\"}}'\n",
                log.display()
            ),
        )
        .unwrap();
        std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
        let rate = crate::listen::RATE;
        let speech = vec![3000i16; 70 * rate];
        let text = recognize_in(&bin, &d.join("model"), &speech, MOONSHINE_MAX * rate)
            .unwrap()
            .unwrap();
        let words = text.split(' ').collect::<Vec<_>>();
        assert!(words.iter().all(|w| *w == "piece"));
        let sizes: Vec<usize> = std::fs::read_to_string(&log)
            .unwrap()
            .lines()
            .map(|l| l.trim().parse().unwrap())
            .collect();
        // 70 s at 25 s a piece is three pieces; a cut a little early makes a fourth.
        assert!((3..=4).contains(&sizes.len()), "{sizes:?}");
        assert_eq!(words.len(), sizes.len());
        // Every piece (a 44-byte header and 16-bit samples) is under 30 s.
        assert!(sizes.iter().all(|&n| n <= 44 + 2 * MOONSHINE_MAX * rate));
        assert_eq!(
            sizes.iter().map(|n| n - 44).sum::<usize>(),
            2 * speech.len()
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Hears a recording with Moonshine already installed (skipped unless set):
    /// FRIDAY_HEAR_DATA=<the hear folder: bin/, lib/, moonshine-base/ or moonshine/>
    /// FRIDAY_HEAR_TEST_WAV=<16 kHz mono WAV> [FRIDAY_HEAR_EXPECT=<words in it>]
    /// cargo test -p friday-mobile --lib installed_moonshine
    #[test]
    fn installed_moonshine_hears_a_clip() {
        let (Some(root), Some(wav)) = (
            std::env::var_os("FRIDAY_HEAR_DATA").map(PathBuf::from),
            std::env::var_os("FRIDAY_HEAR_TEST_WAV"),
        ) else {
            return;
        };
        let samples = crate::listen::wav_samples(&std::fs::read(wav).unwrap()).unwrap();
        let bin = root.join("bin").join(if cfg!(windows) {
            "sherpa-onnx-offline.exe"
        } else {
            "sherpa-onnx-offline"
        });
        let mut heard = 0;
        for folder in [ENGINES[1].folder, ENGINES[2].folder] {
            let model = root.join(folder);
            if !model.is_dir() {
                continue;
            }
            let text = recognize_in(&bin, &model, &samples, MOONSHINE_MAX * crate::listen::RATE)
                .unwrap()
                .unwrap();
            println!("{folder}: {text}");
            assert!(text.split_whitespace().count() > 3, "{folder}: {text}");
            if let Ok(expect) = std::env::var("FRIDAY_HEAR_EXPECT") {
                assert!(
                    text.to_lowercase().contains(&expect.to_lowercase()),
                    "{folder}: {text}"
                );
            }
            heard += 1;
        }
        assert!(heard > 0, "no Moonshine folder under FRIDAY_HEAR_DATA");
    }

    /// Downloads all three engines and hears a 16 kHz mono WAV: FRIDAY_HEAR_TEST_WAV=<file>
    /// FRIDAY_VOICE_DIR=<empty folder> cargo test -p friday-mobile --lib -- --ignored real_engines
    #[test]
    #[ignore]
    fn real_engines_hear_a_clip() {
        let wav = std::fs::read(std::env::var("FRIDAY_HEAR_TEST_WAV").unwrap()).unwrap();
        let samples: Vec<i16> = wav[44..]
            .chunks_exact(2)
            .map(|b| i16::from_le_bytes([b[0], b[1]]))
            .collect();
        for e in &ENGINES {
            if !installed(e) {
                setup(e.name).unwrap();
            }
            choose(e.name).unwrap();
            let (bin, model) = pair().unwrap();
            let text = recognize(&bin, &model, &samples).unwrap().unwrap();
            println!("{}: {text}", e.name);
            assert!(text.split_whitespace().count() > 3);
        }
    }
}
