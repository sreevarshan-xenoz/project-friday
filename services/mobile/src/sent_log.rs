//! What `friday sent` lists besides the questions asked of an AI provider:
//! mail, chat, forge, calendar and download calls. Each is one line in the
//! same egress log (`egress.jsonl`): the host, what it was, the size, the time
//! and the switch that allowed it. Never any content: no message text,
//! subject, event title, address or file name. A call that never happens (the
//! switch off, private mode, `friday panic`) writes nothing.

use friday_intelligence::{log_flow, FlowLine};

/// The switch word for a download you started by typing its setup command.
pub const SETUP: &str = "setup command";

/// One line for `f` in the person's egress log.
pub fn log(f: &FlowLine) {
    log_flow(&crate::egress_path(), f);
}

/// One line for `f` in the egress log at `path` (a run with its own state folder).
pub fn log_at(path: &std::path::Path, f: &FlowLine) {
    log_flow(path, f);
}

/// Where the egress log is for a run that has its own state folder: the
/// variable that moves it if set, else `egress.jsonl` in that folder.
pub fn file_in(state: &std::path::Path) -> std::path::PathBuf {
    std::env::var_os("FRIDAY_EGRESS_FILE")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| state.join("egress.jsonl"))
}

/// One finished (or failed) download: the host of `url` and how many bytes
/// came, not the address or the file's name.
pub fn download(url: &str, provider: &str, bytes: u64, ok: bool, switch: &str) {
    log(&FlowLine {
        flow: "download",
        provider,
        kind: "download",
        host: url,
        switch,
        sent: 0,
        received: Some(usize::try_from(bytes).unwrap_or(usize::MAX)),
        ok,
        error: if ok { None } else { Some("other") },
    });
}

/// `friday-ctl egress-note <flow> <provider> <kind> <host> <switch> <bytes> [ok|error]`:
/// the shell's downloads write their line through the same writer.
pub fn note(args: &[String]) -> Result<(), String> {
    let [flow, provider, kind, host, switch, bytes, rest @ ..] = args else {
        return Err(
            "usage: egress-note <flow> <provider> <kind> <host> <switch> <bytes> [ok|error]".into(),
        );
    };
    let word = |s: &str| {
        !s.is_empty()
            && s.len() <= 40
            && s.chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || " ._-".contains(c))
    };
    let flow_ok = [
        "mail", "chat", "forge", "calendar", "download", "backup", "update",
    ]
    .contains(&flow.as_str());
    if !flow_ok || ![provider, kind, switch].into_iter().all(|s| word(s)) {
        return Err(
            "egress-note: a flow, provider, kind or switch is not one of the plain words it takes"
                .into(),
        );
    }
    // "-": the size is not known (a git clone).
    let bytes = match bytes.as_str() {
        "-" => None,
        n => Some(
            n.parse::<usize>()
                .map_err(|_| "egress-note: bytes is not a number")?,
        ),
    };
    let ok = rest.first().map(String::as_str) != Some("error");
    log(&FlowLine {
        flow,
        provider,
        kind,
        host,
        switch,
        sent: 0,
        received: bytes,
        ok,
        error: if ok { None } else { Some("other") },
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(p: &std::path::Path) -> String {
        std::fs::read_to_string(p).unwrap_or_default()
    }

    #[test]
    fn a_download_is_a_line_with_the_host_and_size_and_not_the_file() {
        let log_file = crate::egress_path();
        download(
            "https://huggingface.co/example/private-name-fake/resolve/abc/secret-file-fake.bin?token=tok-fake",
            "models",
            1234,
            true,
            "wake-prefilter",
        );
        let all = lines(&log_file);
        let line = all
            .lines()
            .find(|l| l.contains("\"response_bytes\":1234") && l.contains("wake-prefilter"))
            .expect("a new line");
        assert!(line.contains("\"host\":\"huggingface.co\""), "{line}");
        assert!(line.contains("\"flow\":\"download\""), "{line}");
        assert!(line.contains("\"response_bytes\":1234"), "{line}");
        assert!(line.contains("\"switch\":\"wake-prefilter\""), "{line}");
        for never in [
            "private-name-fake",
            "secret-file-fake",
            "tok-fake",
            "example/",
        ] {
            assert!(!line.contains(never), "{never} in {line}");
        }
    }

    #[test]
    fn the_shell_note_takes_plain_words_only() {
        let a = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert!(note(&a(&[
            "download",
            "tool",
            "download",
            "github.com",
            "setup command",
            "10"
        ]))
        .is_ok());
        assert!(note(&a(&[
            "download",
            "tool",
            "download",
            "github.com",
            "setup command",
            "-"
        ]))
        .is_ok());
        assert!(note(&a(&[
            "download",
            "tool",
            "download",
            "github.com",
            "setup command",
            "x"
        ]))
        .is_err());
        assert!(note(&a(&[
            "download",
            "a b/c",
            "download",
            "github.com",
            "s",
            "1"
        ]))
        .is_err());
        assert!(note(&a(&["secret", "tool", "download", "github.com", "s", "1"])).is_err());
        assert!(note(&a(&["download"])).is_err());
    }
}
