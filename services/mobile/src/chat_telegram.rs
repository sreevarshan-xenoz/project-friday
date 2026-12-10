//! The Telegram provider for the chat bridge, written against the official
//! Bot API (`getUpdates`, `sendMessage`, `sendChatAction`, `getMe`) with
//! `reqwest`: no Telegram library. It is only the five calls of
//! [`Channel`]; who may do what is decided in `chat_bridge`.
//!
//! The bot token is in every request URL, so no error here is ever built
//! from a `reqwest` error's text (it holds the URL): errors are one of a few
//! fixed phrases. Replies go as plain text with link previews off. Only
//! messages in one-to-one chats are read; a group or channel update is
//! reported as a message from a chat that is not the owner's, and the core
//! ignores it.

use std::time::Duration;

use async_trait::async_trait;
use serde_json::{json, Value};

use crate::chat_bridge::{Batch, Channel, ChannelError, Inbound, Limits};

/// The one host the bridge talks to.
pub const API: &str = "https://api.telegram.org";
/// A test may point the bridge at a fake on this machine and nowhere else.
pub const API_ENV: &str = "FRIDAY_TELEGRAM_API";

/// Whether `base` is a plain-http address on this machine.
fn is_loopback(base: &str) -> bool {
    url::Url::parse(base).is_ok_and(|u| {
        u.scheme() == "http"
            && match u.host() {
                Some(url::Host::Domain(d)) => d == "localhost",
                Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
                Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
                None => false,
            }
    })
}

/// The API address: Telegram's, unless [`API_ENV`] names a loopback one (so a
/// stray variable can never send the token anywhere else).
pub fn base_from_env() -> String {
    match std::env::var(API_ENV) {
        Ok(v) if is_loopback(v.trim().trim_end_matches('/')) => {
            v.trim().trim_end_matches('/').to_string()
        }
        _ => API.to_string(),
    }
}

pub struct Telegram {
    http: reqwest::Client,
    base: String,
    token: String,
}

impl std::fmt::Debug for Telegram {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Telegram")
            .field("base", &self.base)
            .finish_non_exhaustive()
    }
}

impl Telegram {
    pub fn new(token: &str) -> Self {
        Self::with_base(token, &base_from_env()).unwrap_or_else(|_| Self::build(token, API))
    }

    /// Telegram's address or a loopback one; anything else is refused.
    pub fn with_base(token: &str, base: &str) -> Result<Self, String> {
        let base = base.trim().trim_end_matches('/');
        if base != API && !is_loopback(base) {
            return Err("the Bot API address must be api.telegram.org".into());
        }
        Ok(Self::build(token, base))
    }

    fn build(token: &str, base: &str) -> Self {
        let mut b = reqwest::Client::builder()
            // A redirect would carry the token in its URL to another host.
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(45));
        if is_loopback(base) {
            b = b.no_proxy();
        }
        Telegram {
            http: b.build().unwrap_or_default(),
            base: base.to_string(),
            token: token.to_string(),
        }
    }

    async fn call(
        &self,
        method: &str,
        body: &Value,
        timeout: Duration,
    ) -> Result<Value, ChannelError> {
        let url = format!("{}/bot{}/{}", self.base, self.token, method);
        let resp = self
            .http
            .post(url)
            .timeout(timeout)
            .json(body)
            .send()
            .await
            .map_err(|e| ChannelError::Other(net_words(&e).into()))?;
        let status = resp.status();
        let text = resp
            .text()
            .await
            .map_err(|e| ChannelError::Other(net_words(&e).into()))?;
        let v: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
        if status.is_success() && v["ok"] == true {
            return Ok(v["result"].clone());
        }
        let code = v["error_code"]
            .as_i64()
            .unwrap_or(i64::from(status.as_u16()));
        Err(match code {
            401 | 404 => ChannelError::Unauthorized,
            429 => ChannelError::RateLimited(v["parameters"]["retry_after"].as_u64().unwrap_or(5)),
            409 => ChannelError::Other(
                "another program or a webhook is reading this bot's messages".into(),
            ),
            n => ChannelError::Other(format!("Telegram answered {n}")),
        })
    }

    /// The bot's public username, which also proves the token works.
    pub async fn get_me(&self) -> Result<String, ChannelError> {
        let v = self
            .call("getMe", &json!({}), Duration::from_secs(20))
            .await?;
        Ok(v["username"].as_str().unwrap_or("").to_string())
    }
}

/// Why a request failed, in words that hold no URL.
fn net_words(e: &reqwest::Error) -> &'static str {
    if e.is_timeout() {
        "the request timed out"
    } else if e.is_connect() {
        "could not connect"
    } else {
        "a network error"
    }
}

/// The messages in a `getUpdates` result. Only plain messages are read (the
/// request asks for nothing else); every update moves the cursor on.
pub fn parse_updates(result: &Value, cursor: i64) -> Batch {
    let mut next = cursor;
    let mut messages = Vec::new();
    for u in result.as_array().map(Vec::as_slice).unwrap_or_default() {
        if let Some(id) = u["update_id"].as_i64() {
            next = next.max(id + 1);
        }
        let m = &u["message"];
        let (Some(chat_id), Some(sender_id)) = (m["chat"]["id"].as_i64(), m["from"]["id"].as_i64())
        else {
            continue;
        };
        if m["from"]["is_bot"] == true {
            continue;
        }
        let Some(text) = m["text"].as_str() else {
            continue;
        };
        let forwarded = [
            "forward_origin",
            "forward_from",
            "forward_from_chat",
            "forward_date",
            "forward_sender_name",
            "via_bot",
            "sender_chat",
        ]
        .iter()
        .any(|k| !m[*k].is_null())
            || m["is_automatic_forward"] == true;
        messages.push(Inbound {
            chat_id,
            sender_id,
            text: text.to_string(),
            date: m["date"].as_i64().unwrap_or(0),
            forwarded,
            private_chat: m["chat"]["type"] == "private",
        });
    }
    Batch { messages, next }
}

#[async_trait]
impl Channel for Telegram {
    fn name(&self) -> &'static str {
        "telegram"
    }

    fn host(&self) -> String {
        url::Url::parse(&self.base)
            .ok()
            .and_then(|u| u.host_str().map(str::to_string))
            .unwrap_or_default()
    }

    fn limits(&self) -> Limits {
        // Telegram's own limit is 4096.
        Limits { max_chars: 4000 }
    }

    async fn receive(&self, cursor: i64, wait_secs: u64) -> Result<Batch, ChannelError> {
        let mut body = json!({ "timeout": wait_secs, "allowed_updates": ["message"] });
        if cursor > 0 {
            body["offset"] = json!(cursor);
        }
        let v = self
            .call("getUpdates", &body, Duration::from_secs(wait_secs + 15))
            .await?;
        Ok(parse_updates(&v, cursor))
    }

    async fn send(&self, chat_id: i64, text: &str) -> Result<(), ChannelError> {
        // No parse_mode: the text is shown as it is, never as markup.
        let body = json!({
            "chat_id": chat_id,
            "text": text,
            "link_preview_options": { "is_disabled": true },
        });
        self.call("sendMessage", &body, Duration::from_secs(20))
            .await
            .map(|_| ())
    }

    async fn typing(&self, chat_id: i64) -> Result<(), ChannelError> {
        let body = json!({ "chat_id": chat_id, "action": "typing" });
        self.call("sendChatAction", &body, Duration::from_secs(10))
            .await
            .map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_telegram_or_this_machine_is_a_base() {
        let t = format!("0:{}", "x".repeat(10));
        assert!(Telegram::with_base(&t, API).is_ok());
        assert!(Telegram::with_base(&t, "http://127.0.0.1:9").is_ok());
        assert!(Telegram::with_base(&t, "http://localhost:9/").is_ok());
        assert!(Telegram::with_base(&t, "http://[::1]:9").is_ok());
        assert!(Telegram::with_base(&t, "https://api.telegram.org.evil.example").is_err());
        assert!(Telegram::with_base(&t, "http://192.0.2.1").is_err());
        assert!(Telegram::with_base(&t, "https://127.0.0.1").is_err());
        assert!(!format!("{:?}", Telegram::with_base(&t, API).unwrap()).contains(&t));
    }

    #[test]
    fn updates_become_messages_and_move_the_cursor() {
        let r = json!([
            {"update_id": 7, "message": {"date": 5, "chat": {"id": 1, "type": "private"}, "from": {"id": 1}, "text": "hi"}},
            {"update_id": 8, "edited_message": {"text": "x"}},
            {"update_id": 9, "message": {"date": 6, "chat": {"id": -5, "type": "supergroup"}, "from": {"id": 1}, "text": "g"}},
            {"update_id": 10, "message": {"date": 6, "chat": {"id": 1, "type": "private"}, "from": {"id": 1}, "text": "f", "forward_origin": {"type": "user"}}},
            {"update_id": 11, "message": {"date": 6, "chat": {"id": 1, "type": "private"}, "from": {"id": 2, "is_bot": true}, "text": "b"}},
            {"update_id": 12, "message": {"date": 6, "chat": {"id": 1, "type": "private"}, "from": {"id": 1}, "photo": []}}
        ]);
        let b = parse_updates(&r, 3);
        assert_eq!(b.next, 13);
        assert_eq!(b.messages.len(), 3);
        assert!(b.messages[0].private_chat && !b.messages[0].forwarded);
        assert!(!b.messages[1].private_chat);
        assert!(b.messages[2].forwarded);
        assert_eq!(parse_updates(&json!([]), 3).next, 3);
    }
}
