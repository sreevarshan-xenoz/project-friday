//! Other speech-to-text engines, each opt-in (`friday voice hear`). whisper.cpp
//! stays the default; a person can pick Parakeet (the one FRIDAY recommends:
//! most accurate here at about a second for a long ask) or Moonshine (the
//! lightest, for short asks). They run through sherpa-onnx's `sherpa-onnx-offline`
//! program, one piece at a time like whisper, on this computer; the audio is
//! never kept or sent. Pinned by sha256 like the voices.

use std::path::{Path, PathBuf};

/// One engine a person can choose.
pub struct Engine {
    pub name: &'static str,
    pub about: &'static str,
    archive: &'static str,
    sha: &'static str,
}

pub const ENGINES: [Engine; 2] = [
    Engine {
        name: "parakeet",
        about: "NVIDIA Parakeet 110M (CC-BY-4.0): the most accurate here, about 1 s for a long ask, 0.3 GB. Recommended.",
        archive: "sherpa-onnx-nemo-parakeet_tdt_ctc_110m-en-36000-int8.tar.bz2",
        sha: "17f945007b52ccd8b7200ffc7c5652e9e8e961dfdf479cefcabd06cf5703630b",
    },
    Engine {
        name: "moonshine",
        about: "Moonshine tiny (MIT): the lightest and fastest, 0.15 GB; best for short asks (long ones are cut in 7 s pieces).",
        archive: "sherpa-onnx-moonshine-tiny-en-quantized-2026-02-27.tar.bz2",
        sha: "9ec31b342d8fa3240c3b81b8f82e1cf7e3ac467c93ca5a999b741d5887164f8d",
    },
];

/// Moonshine's longest piece, in seconds (it returns nothing for more).
const MOONSHINE_MAX: usize = 7;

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

fn installed(e: &Engine) -> bool {
    program().is_file() && dir().join(e.name).is_dir()
}

/// The engine the person picked, if it is still installed.
pub fn chosen() -> Option<&'static Engine> {
    if !crate::features::on("hear-engines") {
        return None;
    }
    let name = std::fs::read_to_string(choice_file()).ok()?;
    ENGINES
        .iter()
        .find(|e| e.name == name.trim())
        .filter(|e| installed(e))
}

/// What `find_whisper` hands the callers when an engine is chosen: the
/// program and the engine's folder, which `transcribe_as` tells apart from
/// whisper by the program's name.
pub fn pair() -> Option<(PathBuf, PathBuf)> {
    let e = chosen()?;
    Some((program(), dir().join(e.name)))
}

pub fn is_engine(bin: &Path) -> bool {
    bin.file_stem().is_some_and(|n| n == "sherpa-onnx-offline")
}

/// Picks an engine (`whisper` goes back to the default).
pub fn choose(name: &str) -> Result<(), String> {
    let file = choice_file();
    if name == "whisper" {
        let _ = std::fs::remove_file(&file);
        return Ok(());
    }
    let e = ENGINES
        .iter()
        .find(|e| e.name == name)
        .ok_or_else(|| format!("no engine called {name}"))?;
    if !installed(e) {
        return Err(format!(
            "{name} isn't installed: friday voice hear setup {name}"
        ));
    }
    if let Some(d) = file.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    std::fs::write(&file, name).map_err(|e| e.to_string())
}

pub fn status() -> String {
    let now = chosen().map_or("whisper", |e| e.name);
    let mut out = format!("Hearing: {now}\n  whisper   whisper.cpp base.en, the default\n");
    for e in &ENGINES {
        let state = if installed(e) {
            "installed"
        } else {
            "not installed"
        };
        out += &format!("  {:<9} {} ({state})\n", e.name, e.about);
    }
    out
}

/// Installs an engine: the program (once) and its model, checked against the
/// pinned checksums. Picks it when done.
pub fn setup(name: &str) -> Result<(), String> {
    let e = ENGINES
        .iter()
        .find(|e| e.name == name)
        .ok_or_else(|| format!("no engine called {name}"))?;
    let root = dir();
    std::fs::create_dir_all(&root).map_err(|e| e.to_string())?;
    let work = root.join(format!(".setup-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).map_err(|e| e.to_string())?;
    let result: Result<(), String> = (|| {
        if !program().is_file() {
            let out = work.join("engine");
            std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
            crate::speech::untar(&crate::speech::fetch(crate::speech::ENGINE, &work)?, &out)?;
            let top = crate::speech::only_dir(&out)?;
            crate::speech::copy_files(&top.join("bin"), &root.join("bin"), |n| {
                n.starts_with("sherpa-onnx-offline") && !n.contains("tts") || n.ends_with(".dll")
            })?;
            crate::speech::copy_files(&top.join("lib"), &root.join("lib"), |n| n.contains(".so"))?;
        }
        let out = work.join("model");
        std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
        let archive = crate::speech::fetch(("asr-models", e.archive, e.sha), &work)?;
        crate::speech::untar(&archive, &out)?;
        let model = crate::speech::only_dir(&out)?;
        let _ = std::fs::remove_dir_all(root.join(e.name));
        std::fs::rename(&model, root.join(e.name)).map_err(|e| e.to_string())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(program(), std::fs::Permissions::from_mode(0o755));
        }
        if !program().is_file() {
            return Err("the engine download held no recognizer program".into());
        }
        Ok(())
    })();
    let _ = std::fs::remove_dir_all(&work);
    result?;
    choose(name)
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

/// The text of the first `"text": "..."` in the program's output.
fn text_of(out: &str) -> String {
    let Some(i) = out.find("\"text\"") else {
        return String::new();
    };
    let rest = out[i + 6..].trim_start_matches([' ', ':']).trim_start();
    let Some(rest) = rest.strip_prefix('"') else {
        return String::new();
    };
    let mut text = String::new();
    let mut chars = rest.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => break,
            '\\' => match chars.next() {
                Some('n') => text.push(' '),
                Some(o) => text.push(o),
                None => break,
            },
            c => text.push(c),
        }
    }
    text.trim().to_string()
}

/// Recognizes one piece of speech with the program and folder `find_whisper`
/// handed back. Pieces too long for Moonshine are cut and joined.
pub fn recognize(bin: &Path, model: &Path, samples: &[i16]) -> Option<String> {
    let max = if model.join("encoder_model.ort").is_file() {
        MOONSHINE_MAX * crate::listen::RATE
    } else {
        usize::MAX
    };
    let parts: Vec<String> = samples
        .chunks(max)
        .filter_map(|c| recognize_one(bin, model, c))
        .collect();
    let text = parts.join(" ");
    (!text.is_empty()).then_some(text)
}

fn recognize_one(bin: &Path, model: &Path, samples: &[i16]) -> Option<String> {
    let file = crate::runtime_dir().join(format!("friday-hear-{}.wav", std::process::id()));
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut opts, 0o600);
    std::io::Write::write_all(
        &mut opts.open(&file).ok()?,
        &crate::listen::wav_bytes(samples),
    )
    .ok()?;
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
    let text = text_of(&String::from_utf8_lossy(&out.ok()?.stdout));
    (!text.is_empty()).then_some(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_text_comes_out_of_the_programs_json_line() {
        let out = "Started\n{\"lang\": \"\", \"emotion\": \"\", \"text\": \"hello \\\"world\\\" now\", \"tokens\": [\"a\"]}\nDone";
        assert_eq!(text_of(out), "hello \"world\" now");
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
            assert_eq!(e.sha.len(), 64);
            assert!(e.archive.ends_with(".tar.bz2"));
        }
    }

    #[test]
    fn an_engine_that_is_not_installed_cannot_be_picked() {
        let d = std::env::temp_dir().join(format!("friday-hear-pick-{}", std::process::id()));
        std::env::set_var("FRIDAY_VOICE_DIR", d.join("voice"));
        assert!(choose("parakeet").is_err());
        assert!(choose("nope").is_err());
        assert!(choose("whisper").is_ok());
        assert!(chosen().is_none());
    }

    /// Downloads both engines and hears a 16 kHz mono WAV: FRIDAY_HEAR_TEST_WAV=<file>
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
            setup(e.name).unwrap();
            let (bin, model) = pair().unwrap();
            let text = recognize(&bin, &model, &samples).unwrap();
            println!("{}: {text}", e.name);
            assert!(text.split_whitespace().count() > 3);
        }
    }
}
