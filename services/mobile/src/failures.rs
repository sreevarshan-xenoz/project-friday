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
    let r = raw.to_ascii_lowercase();
    let has = |needles: &[&str]| needles.iter().any(|n| r.contains(n));
    if has(&[
        "none of your ai providers",
        "private mode is on",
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
        return "Couldn't reach your AI provider. Check your internet connection \
                (or that your local model server is running)."
            .to_string();
    }
    let short: String = raw.chars().take(160).collect();
    format!("Your AI provider couldn't answer ({short}).")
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
        ContextReadError::PrivateWindow => {
            "That's a private window, so FRIDAY doesn't read it or take a screenshot. \
             Nothing was sent. Questions that don't need the screen still work."
                .to_string()
        }
    }
}

#[cfg(test)]
mod tests {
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
        assert!(plain_screen_error(&ContextReadError::PrivateWindow).contains("still work"));
        let provider = ContextReadError::Provider("request timed out: no answer for 15s".into());
        assert!(plain_screen_error(&provider).contains("didn't answer in time"));
    }
}
