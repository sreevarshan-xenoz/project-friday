//! Plain-language failures for the person who asked.
//!
//! Provider and capture errors are written for logs ("HTTP request failed:
//! error sending request for url (...): tcp connect error: Connection
//! refused"). What reaches the notification or the answer window is one
//! sentence that says what went wrong and what to do; the raw error stays in
//! the daemon's log.

use crate::context_read::ContextReadError;

/// Say why the model gave no answer, from the fabric's raw error. OpenCode
/// Zen's free-limit error passes through unchanged: each desktop explains it
/// in its own words (where to add a key differs).
pub fn plain_model_error(raw: &str) -> String {
    if raw.contains("FreeUsageLimitError") {
        if raw.to_ascii_lowercase().contains("kilo") {
            return "Kilo's free models are busy right now. Wait a minute and try again, \
                    or add a key with `friday setup-ai` (on Windows: AI provider in the tray menu)."
                .to_string();
        }
        return raw.to_string();
    }
    // A first request to a new provider host that no one was there to look at
    // (`first-send-preview`): nothing was sent.
    if let Some(host) = raw
        .split_once("not sent: the first request to ")
        .and_then(|(_, rest)| rest.split_once(" needs your look"))
        .map(|(host, _)| host.trim())
    {
        return format!(
            "Not sent: FRIDAY has not sent anything to {host} before, and its first request is shown \
             to you first (friday feature first-send-preview). Ask it yourself at the desktop or a \
             terminal, or turn that switch off."
        );
    }
    let r = raw.to_ascii_lowercase();
    let has = |needles: &[&str]| needles.iter().any(|n| r.contains(n));
    if has(&[
        "none of your ai providers",
        "private mode is on",
        "private mode is turning on",
        "monthly ai limit is reached",
    ]) {
        // Already written for people (the screen-route refusal or private mode).
        return raw.to_string();
    }
    if has(&["no eligible providers"]) {
        // Every provider failed recently (their circuits are open) or none
        // fits the request. Free ones that refused for their rate limit open
        // their circuits too, so this isn't only "no internet".
        return "None of your AI providers can answer right now: free ones may be busy \
                (wait a minute and try again), or this computer can't reach them (check \
                your internet connection or your local model server). You can also choose \
                another provider with `friday setup-ai` (on Windows: AI provider in the \
                tray menu)."
            .to_string();
    }
    if has(&["no model registered", "not registered"]) {
        return "No AI provider is available. Choose one with `friday setup-ai` \
                (on Windows: AI provider in the tray menu)."
            .to_string();
    }
    if has(&[
        " 429",
        "too many requests",
        "rate limit",
        "rate_limit",
        "quota",
        "free limit",
        "free_limit",
    ]) {
        if r.contains("kilo") {
            return "Kilo's free models are busy right now. Wait a minute and try again, \
                    or add a key with `friday setup-ai` (on Windows: AI provider in the tray menu)."
                .to_string();
        }
        return "Your AI provider says there have been too many requests. Wait a minute and \
                try again, or choose another provider with `friday setup-ai` (on Windows: AI \
                provider in the tray menu)."
            .to_string();
    }
    if has(&["timed out", "timeout"]) {
        return "Your AI provider didn't answer in time. Try again in a moment.".to_string();
    }
    if has(&[
        " 401",
        " 403",
        "unauthorized",
        "invalid api key",
        "invalid_api_key",
    ]) {
        return "Your AI provider turned the key down. Check it with `friday setup-ai` \
                (on Windows: AI provider in the tray menu)."
            .to_string();
    }
    // Only a local model server was left to try (the free providers had just
    // refused for their limits), and it isn't running: "check your internet"
    // would send the person the wrong way.
    if has(&["localhost", "127.0.0.1"]) && has(&["connection refused", "actively refused"]) {
        return "Couldn't reach your local model server, and no other AI provider could \
                answer just now: free ones may be busy (wait a minute and try again), or \
                start your local server (Ollama or llama.cpp), or choose another provider \
                with `friday setup-ai` (on Windows: AI provider in the tray menu)."
            .to_string();
    }
    if has(&[
        "error sending request",
        "connection refused",
        "actively refused",
        "dns error",
        "failed to lookup",
        "tcp connect",
        "network is unreachable",
        "connection reset",
    ]) {
        return format!(
            "Couldn't reach your AI provider. If you are online, free providers may be \
             resting or busy (wait a minute; `{}` shows which). Otherwise \
             check your internet connection or that your local model server is running.",
            if cfg!(windows) {
                "friday-ctl providers"
            } else {
                "friday providers"
            }
        );
    }
    let short: String = raw.chars().take(160).collect();
    format!("Your AI provider couldn't answer ({short}).")
}

/// `plain_model_error`, but in private mode a failed connection means no local model
/// answered (hosted ones are never tried): say that, not "check your provider".
pub fn plain_model_error_in(raw: &str, private: bool) -> String {
    let r = raw.to_ascii_lowercase();
    let unreachable = [
        "error sending request",
        "connection refused",
        "actively refused",
        "dns error",
        "failed to lookup",
        "tcp connect",
        "network is unreachable",
        "connection reset",
    ]
    .iter()
    .any(|n| r.contains(n));
    if private && unreachable {
        return private_no_local_model().to_string();
    }
    plain_model_error(raw)
}

fn private_no_local_model() -> &'static str {
    if cfg!(windows) {
        "Private mode is on, so only a local model may answer, and none did. Set one up in \
         Settings, Local AI, or turn private mode off in Settings, Privacy (or `friday-ctl private off`)."
    } else {
        "Private mode is on, so only a local model may answer, and none did. Start your local \
         model (Ollama or llama.cpp), or turn private mode off with `friday private off`."
    }
}

/// Say why a screen ask gave no answer.
pub fn plain_screen_error(e: &ContextReadError) -> String {
    // What still works when the screen can't be used: select the text and
    // ask about the selection, which never needs a screenshot.
    let select = if cfg!(windows) {
        "Select the text you mean and press Win+Alt+Y to ask about it."
    } else {
        "Select the text you mean and press Super+Alt+Y to ask about it."
    };
    match e {
        ContextReadError::Capture(m) => {
            let m = m.to_ascii_lowercase();
            if m.contains("no such file") || m.contains("not found") || m.contains("cannot find") {
                format!(
                    "Couldn't take a screenshot: the screenshot tool isn't installed \
                     (grim on Linux; on Windows, reinstall FRIDAY). {select}"
                )
            } else {
                format!("Couldn't take a screenshot. Nothing was sent. {select}")
            }
        }
        ContextReadError::NotAuthorized { .. } => {
            format!("The screenshot needs your go-ahead each time; nothing was sent. {select}")
        }
        ContextReadError::EgressBlocked { reason } if reason.contains("key or password") => {
            "The screen shows what looks like a key or password, so no picture of it was sent. \
             Select the text you mean instead: keys in text are masked before it goes."
                .to_string()
        }
        ContextReadError::EgressBlocked { .. } => {
            format!("The screenshot looked like it held a secret, so it wasn't sent. {select}")
        }
        ContextReadError::InvalidPayload(_) => format!("Couldn't read the screenshot. {select}"),
        ContextReadError::Provider(raw) => plain_model_error(raw),
        ContextReadError::Refused(why) => why.clone(),
        ContextReadError::PrivateWindow => {
            "That's a private window, so FRIDAY doesn't read it or take a screenshot. \
             Nothing was sent. Ask without the screen, or select text and ask about it."
                .to_string()
        }
    }
}

/// Say why FRIDAY couldn't save to its state folder, without raw OS error codes.
pub fn plain_state_error(err: &std::io::Error) -> String {
    // ENOSPC on Unix (28) / Windows (112); EROFS on Unix (30).
    if err.raw_os_error() == Some(28) || err.raw_os_error() == Some(112) {
        return "FRIDAY can't save to its state folder because the disk is full. \
                Free some space, then try again."
            .to_string();
    }
    if err.kind() == std::io::ErrorKind::PermissionDenied || err.raw_os_error() == Some(30) {
        return "FRIDAY can't save to its state folder (it is read-only or doesn't allow writing). \
                Fix the folder's permissions, then try again."
            .to_string();
    }
    "FRIDAY can't save to its state folder (it is read-only or full). \
     Free some space or fix the folder's permissions, then try again."
        .to_string()
}

/// `friday fix-it`: what went wrong in a failed ask or agent run, in one
/// sentence, and the one thing to do next. Reads the daemon's raw error (or
/// the plain sentence made from it); runs nothing.
pub fn fix_it(raw: &str) -> (&'static str, &'static str) {
    let r = raw.to_ascii_lowercase();
    let has = |needles: &[&str]| needles.iter().any(|n| r.contains(n));
    if has(&["private mode is on", "private window"]) {
        return (
            "Private mode (or a private window) blocked this on purpose.",
            "Ask without the screen or the web, or turn private mode off with `friday private off`.",
        );
    }
    if has(&[
        "window is gone",
        "windownotfound",
        "no such window",
        "window closed",
    ]) {
        return (
            "The window FRIDAY was working in is gone.",
            "Open the window again and ask again.",
        );
    }
    if has(&["go-ahead", "not authorized", "permission", "screenshot"]) {
        return (
            "FRIDAY has no permission to look at the screen right now.",
            "Ask again and say yes to the screenshot, or select the text and press the ask-about-selection key.",
        );
    }
    if has(&[
        "no model registered",
        "not registered",
        "no ai provider is available",
        " 401",
        " 403",
        "unauthorized",
        "invalid api key",
        "invalid_api_key",
    ]) {
        return (
            "There is no working AI key or provider.",
            "Run `friday setup-ai` and choose a provider or paste a key.",
        );
    }
    if has(&[
        "too many requests",
        " 429",
        "rate limit",
        "rate_limit",
        "quota",
        "free limit",
        "freeusagelimit",
        "busy right now",
        "monthly ai limit",
    ]) {
        return (
            "The AI provider's limit was reached (free models share one).",
            "Wait a minute and ask again, or add your own key with `friday setup-ai`.",
        );
    }
    if has(&[
        "timed out",
        "timeout",
        "didn't answer in time",
        "after ten minutes",
    ]) {
        return (
            "The AI provider did not answer in time.",
            "Ask again in a moment; if it keeps happening, switch provider with `friday setup-ai`.",
        );
    }
    if has(&["local model server", "localhost", "127.0.0.1"]) {
        return (
            "The local model server is down.",
            "Start Ollama or llama.cpp, or choose another provider with `friday setup-ai`.",
        );
    }
    if has(&[
        "reach your ai provider",
        "error sending request",
        "connection refused",
        "dns error",
        "failed to lookup",
        "network is unreachable",
        "connection reset",
        "tcp connect",
        "offline",
        "no eligible providers",
        "none of your ai providers can answer",
    ]) {
        return (
            "FRIDAY could not reach the AI provider: the computer looks offline.",
            "Check your internet connection, then ask again.",
        );
    }
    if has(&["state folder", "read-only", "disk is full"]) {
        return (
            "FRIDAY could not save to its state folder.",
            "Free some disk space or fix the folder's permissions, then ask again.",
        );
    }
    (
        "The last ask failed for a reason FRIDAY has no plain name for.",
        "Run `friday why` to see what happened lately, then ask again.",
    )
}

#[cfg(test)]
mod tests {

    #[test]
    fn private_mode_refusal_says_private_mode_and_a_command_for_this_platform() {
        let raw = "error sending request for url (http://localhost:11434/v1/chat/completions): \
                   tcp connect error: connection refused";
        let said = plain_model_error_in(raw, true);
        assert!(said.starts_with("Private mode is on"), "{said}");
        assert!(said.contains("local model"), "{said}");
        assert!(
            !said.contains("friday providers") && !said.contains("AI provider"),
            "{said}"
        );
        if cfg!(windows) {
            assert!(
                said.contains("Settings") && said.contains("friday-ctl private off"),
                "{said}"
            );
            assert!(!said.contains("`friday private off`"), "{said}");
        } else {
            assert!(said.contains("`friday private off`"), "{said}");
        }
        // Not private: the old wording, with this platform's providers command.
        let plain = plain_model_error_in(raw, false);
        assert!(plain.starts_with("Couldn't reach"), "{plain}");
        let cmd = if cfg!(windows) {
            "friday-ctl providers"
        } else {
            "friday providers"
        };
        assert!(
            plain.contains(cmd) || plain.contains("local model server"),
            "{plain}"
        );
    }

    #[test]
    fn the_generic_unreachable_text_names_this_platforms_providers_command() {
        let said =
            plain_model_error("error sending request for url (https://api.example.com): dns error");
        let cmd = if cfg!(windows) {
            "`friday-ctl providers`"
        } else {
            "`friday providers`"
        };
        assert!(said.contains(cmd), "{said}");
    }
    use super::*;

    #[test]
    fn model_errors_become_one_plain_sentence() {
        let unreachable = "HTTP request failed: error sending request for url \
            (http://127.0.0.1:9/v1/chat/completions): tcp connect error: Connection refused";
        // A local server that is down, by itself, is said to be the local server.
        let local = plain_model_error(unreachable);
        assert!(
            local.starts_with("Couldn't reach your local model server"),
            "{local}"
        );
        // Both repro classifiers (bash and the tray) key on the word "reach".
        assert!(local.to_lowercase().contains("reach"));
        assert!(local.contains("free ones may be busy"));
        // A remote provider that can't be reached is still about the connection.
        let remote = "HTTP request failed: error sending request for url \
            (https://api.example.com/v1/chat/completions): dns error: failed to lookup address";
        assert!(plain_model_error(remote).starts_with("Couldn't reach your AI provider"));
        // Online with every free provider resting looks the same: it says so.
        assert!(plain_model_error(remote).contains("may be resting"));
        assert!(plain_model_error("request timed out: no answer for 15s")
            .contains("didn't answer in time"));
        assert!(plain_model_error("No eligible providers for this request.")
            .contains("free ones may be busy"));
        assert!(plain_model_error("provider gemini not registered")
            .contains("No AI provider is available"));
        assert!(
            plain_model_error("Provider groq returned error status 401 Unauthorized: x")
                .contains("turned the key down")
        );
        assert!(plain_model_error(
            "Provider groq returned error status 429 Too Many Requests: rate limit reached"
        )
        .contains("too many requests"));
        assert!(
            plain_model_error("Provider gemini returned error status 429: quota exceeded")
                .contains("too many requests")
        );
        let other = plain_model_error("something odd");
        assert_eq!(other, "Your AI provider couldn't answer (something odd).");
    }

    #[test]
    fn some_errors_pass_through() {
        let limit = "Provider opencode returned error status 429: FreeUsageLimitError";
        assert_eq!(plain_model_error(limit), limit);
        let refusal = "None of your AI providers (llamacpp) can see images, so ...";
        assert_eq!(plain_model_error(refusal), refusal);
    }

    #[test]
    fn a_first_request_nobody_looked_at_says_nothing_was_sent() {
        let raw = "All candidates failed (1 tried). opencode/m: not sent: the first request to api.example.com needs your look";
        let said = plain_model_error(raw);
        assert!(
            said.starts_with("Not sent: FRIDAY has not sent anything to api.example.com before")
        );
        assert!(said.contains("first-send-preview"));
    }

    #[test]
    fn kilo_429_explains_free_models_busy() {
        let err = "Provider kilo returned error status 429 Too Many Requests: rate limited";
        let plain = plain_model_error(err);
        assert!(plain.contains("free models are busy"));
        assert!(plain.contains("try again"));
        assert!(plain.contains("add a key"));
    }

    #[test]
    fn screen_errors_say_what_happened() {
        let missing = ContextReadError::Capture(
            "capture command failed for channel 'screen': spawn 'grim': No such file or directory"
                .into(),
        );
        assert!(plain_screen_error(&missing).contains("screenshot tool isn't installed"));
        let failed = ContextReadError::Capture("grim exited 1: no outputs".into());
        assert!(plain_screen_error(&failed)
            .starts_with("Couldn't take a screenshot. Nothing was sent."));
        // Each one says what still works.
        for e in [
            failed,
            missing,
            ContextReadError::NotAuthorized {
                reason: "no".into(),
                disclosure: None,
            },
            ContextReadError::EgressBlocked {
                reason: "secret".into(),
            },
            ContextReadError::InvalidPayload("x".into()),
        ] {
            let plain = plain_screen_error(&e);
            assert!(plain.contains("Select the text you mean"), "{plain}");
        }
        assert!(
            plain_screen_error(&ContextReadError::PrivateWindow).contains("Ask without the screen")
        );
        let provider = ContextReadError::Provider("request timed out: no answer for 15s".into());
        assert!(plain_screen_error(&provider).contains("didn't answer in time"));
    }

    #[test]
    fn every_known_failure_has_a_cause_and_one_step() {
        let cases = [
            (
                "None of your AI providers (x) can see images. Private mode is on",
                "Private mode",
            ),
            (
                "That's a private window, so FRIDAY doesn't read it",
                "Private mode",
            ),
            ("that window is gone", "window"),
            ("The screenshot needs your go-ahead each time", "permission"),
            ("provider gemini not registered", "no working AI key"),
            (
                "Provider groq returned error status 401 Unauthorized",
                "no working AI key",
            ),
            (
                "Provider groq returned error status 429 Too Many Requests",
                "limit",
            ),
            ("FreeUsageLimitError", "limit"),
            ("request timed out: no answer for 15s", "did not answer"),
            (
                "tcp connect error: Connection refused (http://127.0.0.1:9)",
                "local model server",
            ),
            ("dns error: failed to lookup address", "offline"),
            ("something odd", "no plain name"),
        ];
        for (raw, cause) in cases {
            let (c, step) = fix_it(raw);
            assert!(c.contains(cause), "{raw}: {c}");
            assert!(step.ends_with('.') && !step.contains("  "), "{raw}: {step}");
        }
    }

    #[test]
    fn state_errors_say_what_happened_without_raw_os_codes() {
        let ro = std::io::Error::new(std::io::ErrorKind::PermissionDenied, "os error 13");
        let ro_msg = plain_state_error(&ro);
        assert!(ro_msg.contains("state folder"), "{ro_msg}");
        assert!(ro_msg.contains("read-only"), "{ro_msg}");
        assert!(ro_msg.contains("permissions"), "{ro_msg}");
        assert!(!ro_msg.contains("os error"), "{ro_msg}");

        let full_code = if cfg!(windows) { 112 } else { 28 };
        let full = std::io::Error::from_raw_os_error(full_code);
        let full_msg = plain_state_error(&full);
        assert!(full_msg.contains("state folder"), "{full_msg}");
        assert!(full_msg.contains("full"), "{full_msg}");
        assert!(full_msg.contains("Free some space"), "{full_msg}");
        assert!(!full_msg.contains("os error"), "{full_msg}");

        let other = std::io::Error::other("disk i/o error");
        let other_msg = plain_state_error(&other);
        assert!(other_msg.contains("state folder"), "{other_msg}");
        assert!(!other_msg.contains("disk i/o error"), "{other_msg}");
    }
}
