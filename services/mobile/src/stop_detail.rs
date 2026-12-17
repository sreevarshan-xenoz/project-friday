//! Structured detail and secret masking for hard-stop phone approvals.
//!
//! When FRIDAY asks the paired phone (`friday-mobile ask`) to confirm one of
//! the four hard stops (`spend`, `send`, `delete`, `install`), it attaches a
//! compact [`StopDetail`] (`--stop <kind> --detail <line>...`): at most
//! [`MAX_DETAIL_LINES`] lines, each capped at [`MAX_DETAIL_CHARS`] characters,
//! with all secrets masked on this side before anything leaves the computer.
//! Actions that are not one of the four hard stops carry no `StopDetail` and
//! stay plain Yes/No approvals.

use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::agent_policy::{Kind, Step};

/// Most detail lines sent on a hard-stop card.
pub const MAX_DETAIL_LINES: usize = 4;

/// Most characters kept in a single detail line.
pub const MAX_DETAIL_CHARS: usize = 120;

/// Minimum length of a bare unlabelled token-like run to mask as `***`.
const BARE_TOKEN_MIN_LEN: usize = 32;

/// Which of the four hard stops an approval request touches.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StopKind {
    Spend,
    Send,
    Delete,
    Install,
}

impl StopKind {
    pub fn as_str(self) -> &'static str {
        match self {
            StopKind::Spend => "spend",
            StopKind::Send => "send",
            StopKind::Delete => "delete",
            StopKind::Install => "install",
        }
    }
}

/// Optional structured card for a hard-stop approval request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StopDetail {
    pub kind: StopKind,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub details: Vec<String>,
}

impl StopDetail {
    /// Builds a cleaned, secret-masked, length-capped hard-stop card.
    pub fn new(kind: StopKind, lines: impl IntoIterator<Item = impl AsRef<str>>) -> Self {
        let mut details = Vec::new();
        for item in lines {
            for raw in item.as_ref().split('\n') {
                let raw = raw.strip_suffix('\r').unwrap_or(raw);
                if let Some(clean) = clean_and_cap_line(raw) {
                    details.push(clean);
                    if details.len() >= MAX_DETAIL_LINES {
                        return Self { kind, details };
                    }
                }
            }
        }
        Self { kind, details }
    }
}

/// Extra context an edit/write step can supply to show a diff on overwrite.
#[derive(Debug, Clone, Default)]
pub struct EditContext {
    pub old_text: Option<String>,
    pub new_text: Option<String>,
    pub content: Option<String>,
}

impl EditContext {
    pub fn replace(old: impl Into<String>, new: impl Into<String>) -> Self {
        Self {
            old_text: Some(old.into()),
            new_text: Some(new.into()),
            content: None,
        }
    }

    pub fn content(content: impl Into<String>) -> Self {
        Self {
            old_text: None,
            new_text: None,
            content: Some(content.into()),
        }
    }
}

/// Masks any bare token-like run (32+ chars of ASCII letters, digits, `-` or
/// `_` containing at least one letter and at least one digit) as `***`.
pub fn mask_bare_tokens(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if is_token_byte(b) {
            let start = i;
            while i < bytes.len() && is_token_byte(bytes[i]) {
                i += 1;
            }
            let run = &text[start..i];
            if run.len() >= BARE_TOKEN_MIN_LEN
                && run.bytes().any(|c| c.is_ascii_alphabetic())
                && run.bytes().any(|c| c.is_ascii_digit())
            {
                out.push_str("***");
            } else {
                out.push_str(run);
            }
        } else {
            let ch = text[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}

fn is_token_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'-' || b == b'_'
}

/// Masks labelled secrets via FRIDAY's existing masker and any remaining bare
/// token-like runs as `***`.
pub fn mask_stop_text(text: &str) -> String {
    let (masked, _) = friday_goal_execution::mask_secrets(text);
    mask_bare_tokens(&masked)
}

/// Strips ANSI CSI escapes and control characters, masks secrets, and caps a
/// detail line to [`MAX_DETAIL_CHARS`] characters.
pub fn clean_and_cap_line(line: &str) -> Option<String> {
    let mut stripped = String::with_capacity(line.len());
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' && chars.peek() == Some(&'[') {
            chars.next();
            for next in chars.by_ref() {
                if next.is_ascii_alphabetic() {
                    break;
                }
            }
        } else if c == '\t' {
            stripped.push(' ');
        } else if !c.is_control() && !is_bidi_control(c) {
            stripped.push(c);
        }
    }
    let trimmed = stripped.trim_end();
    if trimmed.trim().is_empty() {
        return None;
    }
    let masked = mask_stop_text(trimmed);
    if masked.chars().count() <= MAX_DETAIL_CHARS {
        return Some(masked);
    }
    let kept: String = masked.chars().take(MAX_DETAIL_CHARS - 1).collect();
    Some(format!("{}…", kept.trim_end()))
}

fn is_bidi_control(c: char) -> bool {
    matches!(
        c,
        '\u{061C}' | '\u{200E}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}'
    )
}

/// Builds a [`StopDetail`] for a gated daemon tool action (`tool`, `exact_action`),
/// returning `None` when the action is not one of the four hard stops.
pub fn for_tool_action(tool: &str, exact_action: &str) -> Option<StopDetail> {
    if crate::mail_caps::mail_send_intent(tool, exact_action) {
        return Some(StopDetail::new(StopKind::Send, ["Sends mail as you"]));
    }
    if crate::chat_caps::chat_post_intent(tool, exact_action) {
        // The channel (when the step names one) and the exact step, so the card shows what would be said and where.
        return Some(StopDetail::new(
            StopKind::Send,
            [
                "Posts in a chat as you or as a bot".to_string(),
                format!("Channel: {}", chat_channel(exact_action)),
                format!("Step: {exact_action}"),
            ],
        ));
    }
    if crate::caldav_caps::invite_intent(tool, exact_action) {
        return Some(StopDetail::new(
            StopKind::Send,
            ["Sends a calendar invitation as you"],
        ));
    }
    if crate::caldav_caps::delete_intent(tool, exact_action) {
        return Some(StopDetail::new(
            StopKind::Delete,
            ["Deletes a calendar event"],
        ));
    }
    match tool {
        "system" => for_system_action(exact_action),
        "filesystem.write" => {
            let path = exact_action
                .strip_prefix("write ")
                .unwrap_or(exact_action)
                .trim();
            for_write_with_content(path, None)
        }
        "terminal" => for_command(exact_action, None),
        "desktop" => for_desktop_action(exact_action),
        "browser" => for_browser_action(exact_action),
        "mcp" => for_mcp_action(exact_action),
        _ => None,
    }
}

/// The channel a chat-posting step names (`channel=C1`, `/channels/123/messages`), or "see the step".
fn chat_channel(exact: &str) -> String {
    let after = |key: &str| {
        exact.find(key).map(|i| {
            exact[i + key.len()..]
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || "_-.#".contains(*c))
                .collect::<String>()
        })
    };
    after("channel=")
        .or_else(|| after("/channels/"))
        .or_else(|| after("\"channel\":\""))
        .filter(|c| !c.is_empty())
        .unwrap_or_else(|| "see the step".into())
}

/// Builds a [`StopDetail`] for a `filesystem.write` action when the proposed
/// file content is known (showing the first 3 lines of the diff on overwrite,
/// or path and size if diffing isn't possible).
pub fn for_write_with_content(path: &str, content: Option<&str>) -> Option<StopDetail> {
    let p = Path::new(path);
    if p.exists() {
        return Some(overwrite_detail(path, p, None, content));
    }
    if crate::autonomy::runs_at_login(path) {
        return Some(StopDetail::new(
            StopKind::Install,
            [format!("Path: {path}")],
        ));
    }
    None
}

/// Builds a [`StopDetail`] for a coding-agent step in `workdir`.
pub fn for_agent_step(
    step: &Step,
    workdir: &Path,
    edit_ctx: Option<&EditContext>,
) -> Option<StopDetail> {
    match step.kind {
        Kind::Delete | Kind::Move => {
            let mut lines = Vec::new();
            for p in &step.paths {
                lines.push(format!("Path: {p}"));
                let resolved = resolve_path(workdir, p);
                if let Some(sz) = path_size_line(&resolved) {
                    lines.push(sz);
                }
                if lines.len() >= MAX_DETAIL_LINES {
                    break;
                }
            }
            if lines.is_empty() {
                if let Some(cmd) = &step.command {
                    lines.push(format!("Command: {cmd}"));
                }
            }
            Some(StopDetail::new(StopKind::Delete, lines))
        }
        Kind::Edit => {
            let path = step.paths.first()?;
            let resolved = resolve_path(workdir, path);
            if resolved.exists() {
                return Some(overwrite_detail(
                    path,
                    &resolved,
                    edit_ctx.and_then(|e| e.old_text.as_deref().zip(e.new_text.as_deref())),
                    edit_ctx.and_then(|e| e.content.as_deref()),
                ));
            }
            if crate::autonomy::runs_at_login(path) {
                return Some(StopDetail::new(
                    StopKind::Install,
                    [format!("Path: {path}")],
                ));
            }
            None
        }
        Kind::Execute => step
            .command
            .as_deref()
            .and_then(|cmd| for_command(cmd, Some(workdir))),
        Kind::Read | Kind::Search | Kind::Think | Kind::Fetch | Kind::Other => None,
    }
}

fn resolve_path(workdir: &Path, path: &str) -> std::path::PathBuf {
    let p = Path::new(path);
    if p.is_absolute() {
        p.to_path_buf()
    } else {
        workdir.join(p)
    }
}

fn path_size_line(path: &Path) -> Option<String> {
    let meta = std::fs::metadata(path).ok()?;
    if meta.is_dir() {
        Some("Size: directory".to_string())
    } else {
        Some(format!("Size: {} bytes", meta.len()))
    }
}

fn overwrite_detail(
    display_path: &str,
    disk_path: &Path,
    replace_pair: Option<(&str, &str)>,
    new_content: Option<&str>,
) -> StopDetail {
    let mut lines = vec![format!("Path: {display_path}")];

    if let Some((old_text, new_text)) = replace_pair {
        let diff = first_diff_lines(old_text, new_text, 3);
        if !diff.is_empty() {
            lines.extend(diff);
            return StopDetail::new(StopKind::Delete, lines);
        }
    }

    let meta = std::fs::metadata(disk_path).ok();
    if let (Some(new_text), Some(m)) = (new_content, meta.as_ref()) {
        if m.is_file()
            && m.len() <= 512 * 1024
            && crate::autonomy::is_secret_path(disk_path).is_none()
        {
            if let Ok(old_text) = std::fs::read_to_string(disk_path) {
                let diff = first_diff_lines(&old_text, new_text, 3);
                if !diff.is_empty() {
                    lines.extend(diff);
                    return StopDetail::new(StopKind::Delete, lines);
                }
            }
        }
    }

    match (meta, new_content.map(str::len)) {
        (Some(m), Some(new_len)) if m.is_file() => {
            lines.push(format!("Size: {} bytes -> {} bytes", m.len(), new_len));
        }
        (Some(m), None) if m.is_file() => {
            lines.push(format!("Size: {} bytes", m.len()));
        }
        (Some(m), _) if m.is_dir() => {
            lines.push("Size: directory".to_string());
        }
        (None, Some(new_len)) => {
            lines.push(format!("Size: {new_len} bytes"));
        }
        _ => {}
    }

    StopDetail::new(StopKind::Delete, lines)
}

/// Computes up to `limit` changed lines (`-old` / `+new`) between `old` and `new`.
fn first_diff_lines(old: &str, new: &str, limit: usize) -> Vec<String> {
    if old == new || limit == 0 {
        return Vec::new();
    }
    let old_lines: Vec<&str> = old.lines().collect();
    let new_lines: Vec<&str> = new.lines().collect();

    let mut prefix = 0;
    while prefix < old_lines.len()
        && prefix < new_lines.len()
        && old_lines[prefix] == new_lines[prefix]
    {
        prefix += 1;
    }

    let mut old_end = old_lines.len();
    let mut new_end = new_lines.len();
    while old_end > prefix && new_end > prefix && old_lines[old_end - 1] == new_lines[new_end - 1] {
        old_end -= 1;
        new_end -= 1;
    }

    let old_mid = &old_lines[prefix..old_end];
    let new_mid = &new_lines[prefix..new_end];

    let mut out = Vec::new();
    if old_mid.len() <= 120 && new_mid.len() <= 120 {
        // LCS on the changed slice so moved/inserted lines produce an accurate diff.
        let m = old_mid.len();
        let n = new_mid.len();
        let mut dp = vec![vec![0usize; n + 1]; m + 1];
        for i in (0..m).rev() {
            for j in (0..n).rev() {
                dp[i][j] = if old_mid[i] == new_mid[j] {
                    1 + dp[i + 1][j + 1]
                } else {
                    dp[i + 1][j].max(dp[i][j + 1])
                };
            }
        }
        let (mut i, mut j) = (0, 0);
        while (i < m || j < n) && out.len() < limit {
            if i < m && j < n && old_mid[i] == new_mid[j] {
                i += 1;
                j += 1;
            } else if i < m && (j == n || dp[i + 1][j] >= dp[i][j + 1]) {
                out.push(format!("-{}", old_mid[i]));
                i += 1;
            } else {
                out.push(format!("+{}", new_mid[j]));
                j += 1;
            }
        }
    } else {
        for line in old_mid {
            if out.len() >= limit {
                break;
            }
            out.push(format!("-{line}"));
        }
        for line in new_mid {
            if out.len() >= limit {
                break;
            }
            out.push(format!("+{line}"));
        }
    }
    out
}

fn for_system_action(exact_action: &str) -> Option<StopDetail> {
    let trimmed = exact_action.trim();
    if let Some(op) = crate::system_tool::SysOp::parse(trimmed) {
        return Some(match op {
            crate::system_tool::SysOp::Update => {
                StopDetail::new(StopKind::Install, ["Command: pacman -Syu"])
            }
            crate::system_tool::SysOp::Install(pkg) => StopDetail::new(
                StopKind::Install,
                [
                    format!("Package: {pkg}"),
                    format!("Command: pacman -S --needed {pkg}"),
                ],
            ),
            crate::system_tool::SysOp::Remove(pkg) => StopDetail::new(
                StopKind::Delete,
                [
                    format!("Package: {pkg}"),
                    format!("Command: pacman -R {pkg}"),
                ],
            ),
        });
    }
    // Fallback for generic system actions like "install firefox".
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("remove ") || lower.starts_with("uninstall ") {
        let pkg = trimmed.split_whitespace().nth(1);
        let mut lines = Vec::new();
        if let Some(p) = pkg {
            lines.push(format!("Package: {p}"));
        }
        lines.push(format!("Command: {trimmed}"));
        Some(StopDetail::new(StopKind::Delete, lines))
    } else {
        let pkg = trimmed.split_whitespace().nth(1);
        let mut lines = Vec::new();
        if let Some(p) = pkg.filter(|_| lower.starts_with("install ")) {
            lines.push(format!("Package: {p}"));
        }
        lines.push(format!("Command: {trimmed}"));
        Some(StopDetail::new(StopKind::Install, lines))
    }
}

fn for_desktop_action(exact_action: &str) -> Option<StopDetail> {
    let rest = exact_action
        .strip_prefix("desktop ")
        .unwrap_or(exact_action)
        .trim();
    if let Some(after) = rest.strip_prefix("ui_click") {
        let after = after.trim();
        if let Ok(val) = serde_json::from_str::<Value>(after) {
            let label = val["name"]
                .as_str()
                .or_else(|| val["label"].as_str())
                .unwrap_or("")
                .trim();
            let app = val["app"].as_str().unwrap_or("").trim();
            let kind = classify_verb_text(label)?;
            let mut lines = build_ui_lines(kind, &val, label, app);
            if lines.is_empty() {
                lines.push(format!("Action: {exact_action}"));
            }
            return Some(StopDetail::new(kind, lines));
        }
        let kind = classify_verb_text(after)?;
        return Some(StopDetail::new(kind, [format!("Action: {after}")]));
    }
    if let Some(after) = rest
        .strip_prefix("ui_type_text")
        .or_else(|| rest.strip_prefix("type_text"))
    {
        let lower = after.to_ascii_lowercase();
        if lower.contains("mail") || lower.contains("chat") || lower.contains("message") {
            return Some(StopDetail::new(
                StopKind::Send,
                [format!("Action: {}", rest.trim())],
            ));
        }
    }
    None
}

fn for_browser_action(exact_action: &str) -> Option<StopDetail> {
    let kind = classify_verb_text(exact_action)?;
    let mut lines = Vec::new();
    if kind == StopKind::Spend {
        if let Some(amt) = extract_amount(exact_action) {
            lines.push(format!("Amount: {amt}"));
        }
    }
    lines.push(format!("Action: {exact_action}"));
    Some(StopDetail::new(kind, lines))
}

fn for_mcp_action(exact_action: &str) -> Option<StopDetail> {
    let trimmed = exact_action
        .strip_prefix("mcp ")
        .unwrap_or(exact_action)
        .trim();
    let (name, args_str) = match trimmed.split_once(' ') {
        Some((n, a)) => (n.trim(), a.trim()),
        None => (trimmed, "{}"),
    };
    let kind = classify_mcp_tool(name)?;
    let args: Value = serde_json::from_str(args_str).unwrap_or(Value::Null);
    let mut lines = Vec::new();
    match kind {
        StopKind::Spend => {
            if let Some(amt) = json_str(&args, &["amount", "total", "price", "cost", "value"]) {
                let cur = json_str(&args, &["currency"]);
                let formatted = match cur {
                    Some(c) if !amt.contains(&c) => format!("{amt} {c}"),
                    _ => amt,
                };
                lines.push(format!("Amount: {formatted}"));
            }
            if let Some(payee) = json_str(
                &args,
                &["payee", "merchant", "vendor", "recipient", "to", "account"],
            ) {
                lines.push(format!("Payee: {payee}"));
            }
        }
        StopKind::Send => {
            if let Some(to) = json_str(
                &args,
                &[
                    "recipient",
                    "recipients",
                    "to",
                    "email",
                    "channel",
                    "target",
                    "user",
                ],
            ) {
                lines.push(format!("Recipient: {to}"));
            }
            if let Some(subj) = json_str(&args, &["subject", "title", "topic", "summary"]) {
                lines.push(format!("Subject: {subj}"));
            }
        }
        StopKind::Delete => {
            if let Some(path) = json_str(&args, &["path", "file", "file_path", "target"]) {
                lines.push(format!("Path: {path}"));
                if let Some(sz) = path_size_line(Path::new(&path)) {
                    lines.push(sz);
                }
            }
        }
        StopKind::Install => {
            if let Some(pkg) = json_str(&args, &["package", "pkg", "name"]) {
                lines.push(format!("Package: {pkg}"));
            }
            if let Some(cmd) = json_str(&args, &["command", "cmd"]) {
                lines.push(format!("Command: {cmd}"));
            }
        }
    }
    if lines.is_empty() {
        lines.push(format!("Action: {name}"));
    }
    Some(StopDetail::new(kind, lines))
}

fn json_str(val: &Value, keys: &[&str]) -> Option<String> {
    for k in keys {
        if let Some(v) = val.get(*k) {
            match v {
                Value::String(s) if !s.trim().is_empty() => return Some(s.trim().to_string()),
                Value::Number(n) => return Some(n.to_string()),
                Value::Array(arr) => {
                    let joined: Vec<&str> = arr
                        .iter()
                        .filter_map(Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .collect();
                    if !joined.is_empty() {
                        return Some(joined.join(", "));
                    }
                }
                _ => {}
            }
        }
    }
    None
}

fn build_ui_lines(kind: StopKind, val: &Value, label: &str, app: &str) -> Vec<String> {
    let mut lines = Vec::new();
    match kind {
        StopKind::Spend => {
            if let Some(amt) =
                json_str(val, &["amount", "total", "price"]).or_else(|| extract_amount(label))
            {
                lines.push(format!("Amount: {amt}"));
            }
            if let Some(payee) = json_str(val, &["payee", "merchant", "to"]) {
                lines.push(format!("Payee: {payee}"));
            } else if !app.is_empty() {
                lines.push(format!("Payee: {app}"));
            }
        }
        StopKind::Send => {
            if let Some(to) = json_str(val, &["recipient", "to", "email", "target"]) {
                lines.push(format!("Recipient: {to}"));
            }
            if let Some(subj) = json_str(val, &["subject", "title"]) {
                lines.push(format!("Subject: {subj}"));
            }
            if !app.is_empty() {
                lines.push(format!("App: {app}"));
            }
        }
        StopKind::Delete | StopKind::Install => {
            if !app.is_empty() {
                lines.push(format!("App: {app}"));
            }
        }
    }
    if !label.is_empty() {
        lines.push(format!("Action: {label}"));
    }
    lines
}

fn classify_verb_text(text: &str) -> Option<StopKind> {
    let lower = text.to_ascii_lowercase();
    let words: Vec<&str> = lower
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    if words.iter().any(|w| {
        matches!(
            *w,
            "pay"
                | "buy"
                | "purchase"
                | "order"
                | "checkout"
                | "donate"
                | "subscribe"
                | "tip"
                | "card"
        )
    }) {
        return Some(StopKind::Spend);
    }
    if words.iter().any(|w| {
        matches!(
            *w,
            "send" | "post" | "publish" | "reply" | "submit" | "email" | "mail"
        )
    }) {
        return Some(StopKind::Send);
    }
    if words.iter().any(|w| {
        matches!(
            *w,
            "delete"
                | "trash"
                | "discard"
                | "overwrite"
                | "format"
                | "remove"
                | "uninstall"
                | "erase"
                | "clear"
                | "reset"
        )
    }) {
        return Some(StopKind::Delete);
    }
    if words
        .iter()
        .any(|w| matches!(*w, "install" | "sudo" | "upgrade"))
    {
        return Some(StopKind::Install);
    }
    None
}

fn classify_mcp_tool(name: &str) -> Option<StopKind> {
    let lower = name.to_ascii_lowercase();
    let parts: Vec<&str> = lower
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    if parts.iter().any(|w| {
        matches!(
            *w,
            "pay"
                | "charge"
                | "purchase"
                | "buy"
                | "checkout"
                | "transfer"
                | "invoice"
                | "billing"
                | "stripe"
                | "paypal"
        )
    }) {
        return Some(StopKind::Spend);
    }
    if parts.iter().any(|w| {
        matches!(
            *w,
            "send"
                | "mail"
                | "email"
                | "message"
                | "post"
                | "publish"
                | "reply"
                | "comment"
                | "slack"
                | "discord"
                | "tweet"
        )
    }) {
        return Some(StopKind::Send);
    }
    if parts.iter().any(|w| {
        matches!(
            *w,
            "delete" | "remove" | "rm" | "drop" | "truncate" | "overwrite" | "erase"
        )
    }) {
        return Some(StopKind::Delete);
    }
    if parts
        .iter()
        .any(|w| matches!(*w, "install" | "sudo" | "upgrade" | "deploy"))
    {
        return Some(StopKind::Install);
    }
    None
}

fn extract_amount(text: &str) -> Option<String> {
    for tok in text.split_whitespace() {
        let clean = tok.trim_matches(|c: char| matches!(c, ',' | ';' | '(' | ')' | '"' | '\''));
        if let Some(rest) = clean
            .strip_prefix('$')
            .or_else(|| clean.strip_prefix('€'))
            .or_else(|| clean.strip_prefix('£'))
        {
            if !rest.is_empty() && rest.chars().any(|c| c.is_ascii_digit()) {
                return Some(clean.to_string());
            }
        }
    }
    None
}

/// Builds a [`StopDetail`] for a shell command, returning `None` if the
/// command is not clearly one of the four hard stops.
pub fn for_command(cmd: &str, workdir: Option<&Path>) -> Option<StopDetail> {
    let trimmed = cmd.trim();
    if trimmed.is_empty() {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();

    // Pipe-to-shell remote installers (`curl ... | sh`, `wget ... | bash`, `iex`).
    if is_pipe_to_shell(&lower) {
        return Some(StopDetail::new(
            StopKind::Install,
            [format!("Command: {trimmed}")],
        ));
    }

    let segments: Vec<&str> = trimmed
        .split(['|', ';', '\n'])
        .flat_map(|s| s.split("&&"))
        .flat_map(|s| s.split("||"))
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();

    // 1. Sudo / privilege escalation / system service changes take precedence.
    for seg in &segments {
        let words = split_shell_words(seg);
        let (prog, rest) = unwrap_env_and_sudo(&words);
        if words.iter().any(|w| {
            let p = base_prog(w);
            matches!(
                p.as_str(),
                "sudo" | "su" | "doas" | "pkexec" | "run0" | "runas"
            )
        }) || matches!(prog.as_str(), "systemctl" | "crontab" | "schtasks")
        {
            let mut lines = Vec::new();
            if let Some(pkgs) = install_packages(&prog, rest) {
                lines.push(format!("Package: {pkgs}"));
            }
            lines.push(format!("Command: {trimmed}"));
            return Some(StopDetail::new(StopKind::Install, lines));
        }
    }

    // 2. Package installation / upgrade.
    for seg in &segments {
        let words = split_shell_words(seg);
        let (prog, rest) = unwrap_env(&words);
        if let Some(pkgs) = install_packages(&prog, rest) {
            let mut lines = Vec::new();
            if !pkgs.is_empty() {
                lines.push(format!("Package: {pkgs}"));
            }
            lines.push(format!("Command: {trimmed}"));
            return Some(StopDetail::new(StopKind::Install, lines));
        }
        if is_package_install_without_named_pkg(&prog, rest) {
            return Some(StopDetail::new(
                StopKind::Install,
                [format!("Command: {trimmed}")],
            ));
        }
    }

    // 3. Delete or overwrite.
    for seg in &segments {
        let words = split_shell_words(seg);
        let (prog, rest) = unwrap_env(&words);
        if let Some(lines) = delete_command_lines(trimmed, &prog, rest, seg, workdir) {
            return Some(StopDetail::new(StopKind::Delete, lines));
        }
    }

    // 4. Send as you.
    for seg in &segments {
        let words = split_shell_words(seg);
        let (prog, rest) = unwrap_env(&words);
        if let Some(lines) = send_command_lines(trimmed, &prog, rest) {
            return Some(StopDetail::new(StopKind::Send, lines));
        }
    }

    // 5. Spend money.
    for seg in &segments {
        let words = split_shell_words(seg);
        let (prog, rest) = unwrap_env(&words);
        if let Some(lines) = spend_command_lines(trimmed, &prog, rest) {
            return Some(StopDetail::new(StopKind::Spend, lines));
        }
    }

    None
}

fn is_pipe_to_shell(lower: &str) -> bool {
    let has_fetcher = lower.contains("curl ") || lower.contains("wget ");
    let pipes_shell = lower.contains("| sh")
        || lower.contains("| bash")
        || lower.contains("| zsh")
        || lower.contains("|sh")
        || lower.contains("|bash");
    (has_fetcher && pipes_shell) || lower.contains("iex (irm") || lower.contains("iex(irm")
}

fn split_shell_words(seg: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    let mut chars = seg.chars().peekable();
    while let Some(c) = chars.next() {
        match quote {
            Some(q) => {
                if c == q {
                    quote = None;
                } else if c == '\\' && q == '"' {
                    if let Some(next) = chars.next() {
                        cur.push(next);
                    }
                } else {
                    cur.push(c);
                }
            }
            None => {
                if c == '\'' || c == '"' {
                    quote = Some(c);
                } else if c.is_whitespace() {
                    if !cur.is_empty() {
                        words.push(std::mem::take(&mut cur));
                    }
                } else {
                    cur.push(c);
                }
            }
        }
    }
    if !cur.is_empty() {
        words.push(cur);
    }
    words
}

fn base_prog(word: &str) -> String {
    word.rsplit(['/', '\\'])
        .next()
        .unwrap_or(word)
        .trim_end_matches(".exe")
        .to_ascii_lowercase()
}

fn unwrap_env(words: &[String]) -> (String, &[String]) {
    let mut idx = 0;
    while idx < words.len() {
        let w = &words[idx];
        if base_prog(w) == "env" || w.contains('=') {
            idx += 1;
            continue;
        }
        return (base_prog(w), &words[idx + 1..]);
    }
    (String::new(), &[])
}

fn unwrap_env_and_sudo(words: &[String]) -> (String, &[String]) {
    let mut idx = 0;
    while idx < words.len() {
        let w = &words[idx];
        let p = base_prog(w);
        if p == "env" || w.contains('=') {
            idx += 1;
            continue;
        }
        if matches!(p.as_str(), "sudo" | "doas" | "pkexec" | "run0") {
            idx += 1;
            while idx < words.len() && words[idx].starts_with('-') {
                idx += 1;
            }
            continue;
        }
        return (p, &words[idx + 1..]);
    }
    (String::new(), &[])
}

fn install_packages(prog: &str, rest: &[String]) -> Option<String> {
    let mut pkgs: Vec<&str> = Vec::new();
    match prog {
        "pacman" | "yay" | "paru" => {
            let is_install = rest.iter().any(|a| {
                (a.starts_with('-') && !a.starts_with("--") && (a.contains('S') || a.contains('U')))
                    || a == "--sync"
                    || a == "--upgrade"
            });
            if !is_install {
                return None;
            }
            for a in rest {
                if !a.starts_with('-') {
                    pkgs.push(a);
                }
            }
            if pkgs.is_empty() {
                return None;
            }
        }
        "apt" | "apt-get" | "dnf" | "zypper" | "flatpak" | "snap" | "brew" | "pip" | "pip3"
        | "pipx" | "gem" | "winget" | "choco" | "cargo" | "go" => {
            let sub = rest.first().map(|s| s.to_ascii_lowercase())?;
            if !matches!(sub.as_str(), "install" | "add") {
                return None;
            }
            collect_non_flags(&rest[1..], &mut pkgs);
        }
        "npm" | "pnpm" | "yarn" => {
            let sub = rest.first().map(|s| s.to_ascii_lowercase())?;
            if !matches!(sub.as_str(), "i" | "install" | "add") {
                return None;
            }
            collect_non_flags(&rest[1..], &mut pkgs);
        }
        _ => return None,
    }
    if pkgs.is_empty() {
        None
    } else {
        Some(pkgs.join(" "))
    }
}

fn is_package_install_without_named_pkg(prog: &str, rest: &[String]) -> bool {
    let sub = rest.first().map(|s| s.to_ascii_lowercase());
    match prog {
        "pacman" | "yay" | "paru" => rest.iter().any(|a| {
            (a.starts_with('-') && !a.starts_with("--") && (a.contains('S') || a.contains('U')))
                || matches!(a.as_str(), "--sync" | "--upgrade")
        }),
        "apt" | "apt-get" | "dnf" | "zypper" | "brew" | "snap" | "flatpak" | "winget" | "choco"
        | "npm" | "pnpm" | "yarn" | "pip" | "pip3" | "pipx" | "gem" | "cargo" | "go" => {
            matches!(
                sub.as_deref(),
                Some("install" | "i" | "add" | "upgrade" | "dist-upgrade" | "update" | "refresh")
            )
        }
        _ => false,
    }
}

fn collect_non_flags<'a>(args: &'a [String], out: &mut Vec<&'a str>) {
    let mut skip_next = false;
    for a in args {
        if skip_next {
            skip_next = false;
            continue;
        }
        if matches!(
            a.as_str(),
            "-r" | "--requirement" | "-c" | "--constraint" | "-t" | "--target" | "--prefix"
        ) {
            skip_next = true;
            continue;
        }
        if !a.starts_with('-') {
            out.push(a);
        }
    }
}

fn delete_command_lines(
    full_cmd: &str,
    prog: &str,
    rest: &[String],
    seg: &str,
    workdir: Option<&Path>,
) -> Option<Vec<String>> {
    let mut targets: Vec<String> = Vec::new();
    let is_delete = match prog {
        "rm" | "shred" | "unlink" | "mv" | "cp" | "truncate" | "ln" => {
            for a in rest {
                if !a.starts_with('-') {
                    targets.push(a.clone());
                }
            }
            true
        }
        // cmd.exe's delete commands: their switches are `/s /q /f`, not targets.
        "del" | "erase" | "rmdir" => {
            for a in rest {
                if !a.starts_with('-') && !(a.starts_with('/') && a.len() == 2) {
                    targets.push(a.clone());
                }
            }
            true
        }
        "dd" => {
            for a in rest {
                if let Some(p) = a.strip_prefix("of=") {
                    targets.push(p.to_string());
                }
            }
            true
        }
        "tee" => {
            for a in rest {
                if !a.starts_with('-') {
                    targets.push(a.clone());
                }
            }
            true
        }
        "sed" => {
            let in_place = rest.iter().any(|a| a == "-i" || a.starts_with("-i"));
            if in_place {
                if let Some(last) = rest.last().filter(|a| !a.starts_with('-')) {
                    targets.push(last.clone());
                }
            }
            in_place
        }
        p if p.starts_with("mkfs") => {
            for a in rest {
                if !a.starts_with('-') {
                    targets.push(a.clone());
                }
            }
            true
        }
        "git" => {
            let sub = rest.first().map(|s| s.to_ascii_lowercase());
            match sub.as_deref() {
                Some("clean") => true,
                Some("reset") => rest.iter().any(|a| a == "--hard"),
                Some("checkout") => rest.iter().any(|a| a == "--"),
                Some("branch") => rest
                    .iter()
                    .any(|a| a == "-D" || a == "-d" || a == "--delete"),
                Some("stash") => rest.get(1).is_some_and(|s| s == "drop" || s == "clear"),
                _ => false,
            }
        }
        "find" => rest
            .iter()
            .any(|a| a == "-delete" || a.starts_with("-fprint")),
        _ => false,
    };

    let redirect_target = if !is_delete {
        extract_redirect_target(seg)
    } else {
        None
    };

    if !is_delete && redirect_target.is_none() {
        return None;
    }

    if let Some(rt) = redirect_target {
        targets.push(rt);
    }

    let mut lines = Vec::new();
    if let Some(target) = targets.first() {
        lines.push(format!("Path: {target}"));
        let disk = workdir.map_or_else(
            || std::path::PathBuf::from(target),
            |w| resolve_path(w, target),
        );
        if let Some(sz) = path_size_line(&disk) {
            lines.push(sz);
        }
    }
    lines.push(format!("Command: {full_cmd}"));
    Some(lines)
}

fn extract_redirect_target(seg: &str) -> Option<String> {
    let idx = seg.find('>')?;
    let after = seg[idx + 1..].trim_start_matches('>').trim_start();
    if after.starts_with('&') {
        return None;
    }
    let target = after.split_whitespace().next()?;
    if target == "/dev/null" || target.is_empty() {
        None
    } else {
        Some(target.trim_matches(|c| c == '\'' || c == '"').to_string())
    }
}

fn send_command_lines(full_cmd: &str, prog: &str, rest: &[String]) -> Option<Vec<String>> {
    match prog {
        "git" => {
            if rest.first().map(|s| s.to_ascii_lowercase()).as_deref() != Some("push") {
                return None;
            }
            let pos: Vec<&str> = rest[1..]
                .iter()
                .filter(|a| !a.starts_with('-'))
                .map(String::as_str)
                .collect();
            let mut lines = Vec::new();
            if !pos.is_empty() {
                lines.push(format!("Recipient: {}", pos.join(" ")));
            }
            lines.push(format!("Command: {full_cmd}"));
            Some(lines)
        }
        "mail" | "sendmail" | "msmtp" | "mutt" | "swaks" => {
            let mut recipient: Option<String> = None;
            let mut subject: Option<String> = None;
            let mut i = 0;
            while i < rest.len() {
                let a = &rest[i];
                if (a == "-s" || a == "--subject") && i + 1 < rest.len() {
                    subject = Some(rest[i + 1].clone());
                    i += 2;
                    continue;
                }
                if let Some(s) = a.strip_prefix("--subject=") {
                    subject = Some(s.to_string());
                } else if (a == "-t" || a == "--to") && i + 1 < rest.len() {
                    recipient = Some(rest[i + 1].clone());
                    i += 2;
                    continue;
                } else if !a.starts_with('-') && recipient.is_none() {
                    recipient = Some(a.clone());
                }
                i += 1;
            }
            let mut lines = Vec::new();
            if let Some(r) = recipient {
                lines.push(format!("Recipient: {r}"));
            }
            if let Some(s) = subject {
                lines.push(format!("Subject: {s}"));
            }
            lines.push(format!("Command: {full_cmd}"));
            Some(lines)
        }
        "ssh" | "scp" | "rsync" => {
            let dest = rest
                .iter()
                .filter(|a| !a.starts_with('-'))
                .find(|a| a.contains('@') || a.contains(':'))
                .or_else(|| rest.iter().find(|a| !a.starts_with('-')));
            let mut lines = Vec::new();
            if let Some(d) = dest {
                lines.push(format!("Recipient: {d}"));
            }
            lines.push(format!("Command: {full_cmd}"));
            Some(lines)
        }
        "curl" | "wget" => {
            let url = rest
                .iter()
                .find(|a| a.starts_with("http://") || a.starts_with("https://"))
                .or_else(|| rest.iter().find(|a| !a.starts_with('-')));
            let mut lines = Vec::new();
            if let Some(u) = url {
                lines.push(format!("Recipient: {u}"));
            }
            lines.push(format!("Command: {full_cmd}"));
            Some(lines)
        }
        "gh" => {
            let sub = rest.first().map(|s| s.to_ascii_lowercase());
            let sub2 = rest.get(1).map(|s| s.to_ascii_lowercase());
            let is_send = matches!(
                (sub.as_deref(), sub2.as_deref()),
                (Some("pr"), Some("create" | "merge" | "comment" | "close"))
                    | (Some("issue"), Some("create" | "comment" | "close"))
                    | (Some("release"), Some("create" | "upload"))
            );
            if !is_send {
                return None;
            }
            let mut subject: Option<String> = None;
            let mut i = 0;
            while i < rest.len() {
                if (rest[i] == "-t" || rest[i] == "--title") && i + 1 < rest.len() {
                    subject = Some(rest[i + 1].clone());
                    i += 2;
                    continue;
                }
                if let Some(t) = rest[i].strip_prefix("--title=") {
                    subject = Some(t.to_string());
                }
                i += 1;
            }
            let mut lines = Vec::new();
            if let Some(s) = subject {
                lines.push(format!("Subject: {s}"));
            }
            lines.push(format!("Command: {full_cmd}"));
            Some(lines)
        }
        _ => None,
    }
}

fn spend_command_lines(full_cmd: &str, prog: &str, rest: &[String]) -> Option<Vec<String>> {
    let is_spend_prog = matches!(prog, "stripe" | "paypal" | "venmo");
    let has_pay_word = rest.iter().any(|a| {
        matches!(
            a.to_ascii_lowercase().as_str(),
            "pay" | "charge" | "transfer" | "purchase" | "checkout"
        )
    });
    if !is_spend_prog || !has_pay_word {
        return None;
    }
    let mut lines = Vec::new();
    if let Some(amt) = flag_value(rest, &["--amount", "-a"]).or_else(|| extract_amount(full_cmd)) {
        lines.push(format!("Amount: {amt}"));
    }
    if let Some(payee) = flag_value(rest, &["--payee", "--to", "--recipient", "--merchant"]) {
        lines.push(format!("Payee: {payee}"));
    }
    lines.push(format!("Command: {full_cmd}"));
    Some(lines)
}

fn flag_value(args: &[String], flags: &[&str]) -> Option<String> {
    for (i, a) in args.iter().enumerate() {
        for f in flags {
            if a == f {
                if let Some(v) = args.get(i + 1) {
                    return Some(v.clone());
                }
            }
            if let Some(v) = a.strip_prefix(&format!("{f}=")) {
                return Some(v.to_string());
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn runtime_bare_token() -> String {
        [
            "tok", "Live", "0123", "4567", "abcd", "efgh", "8901", "ijkl",
        ]
        .join("_")
    }

    #[test]
    fn a_chat_post_card_shows_the_channel_and_the_exact_step() {
        let d = for_tool_action(
            "terminal",
            "curl -X POST https://slack.com/api/chat.postMessage -d channel=C1 -d text=hi",
        )
        .unwrap();
        assert_eq!(d.kind, StopKind::Send);
        assert_eq!(d.details[0], "Posts in a chat as you or as a bot");
        assert_eq!(d.details[1], "Channel: C1");
        assert!(
            d.details[2].starts_with("Step: curl -X POST https://slack.com/api/chat.postMessage")
        );
        let d = for_tool_action(
            "terminal",
            "curl -X POST https://discord.com/api/v10/channels/5001/messages -d content=hi",
        )
        .unwrap();
        assert_eq!(d.details[1], "Channel: 5001");
        assert_eq!(
            for_tool_action("mcp", "mcp slack.post_message")
                .unwrap()
                .details[1],
            "Channel: see the step"
        );
    }

    #[test]
    fn masks_labelled_and_bare_tokens() {
        let bare = runtime_bare_token();
        assert!(bare.len() >= 32);

        let labelled = format!("{}={} --next", ["api", "key"].join("_"), bare);
        let detail = StopDetail::new(StopKind::Send, [labelled]);
        assert_eq!(detail.details.len(), 1);
        assert!(!detail.details[0].contains(&bare), "{}", detail.details[0]);
        assert!(detail.details[0].contains("[secret masked]"));

        let bearer_line = format!("Authorization: {} {bare}", "Bearer");
        let detail_b = StopDetail::new(StopKind::Send, [bearer_line]);
        assert!(!detail_b.details[0].contains(&bare));
        assert!(detail_b.details[0].contains("[secret masked]"));

        let unlabelled = format!("Command: curl https://example.com/hook/{bare}");
        let detail_u = StopDetail::new(StopKind::Send, [unlabelled]);
        assert!(
            !detail_u.details[0].contains(&bare),
            "{}",
            detail_u.details[0]
        );
        assert_eq!(
            detail_u.details[0],
            "Command: curl https://example.com/hook/***"
        );
    }

    #[test]
    fn bare_token_rule_requires_len_letter_and_digit() {
        // 32 letters only -> kept
        let letters_only = "a".repeat(32);
        assert_eq!(mask_bare_tokens(&letters_only), letters_only);

        // 32 digits only -> kept
        let digits_only = "1".repeat(32);
        assert_eq!(mask_bare_tokens(&digits_only), digits_only);

        // 31 mixed chars -> kept
        let short_mixed = format!("{}1", "a".repeat(30));
        assert_eq!(short_mixed.len(), 31);
        assert_eq!(mask_bare_tokens(&short_mixed), short_mixed);

        // 32 mixed chars with - and _ -> masked
        let mixed_32 = format!("{}-_{}", "a".repeat(15), "9".repeat(15));
        assert_eq!(mixed_32.len(), 32);
        assert_eq!(mask_bare_tokens(&mixed_32), "***");
    }

    #[test]
    fn caps_lines_at_4_and_chars_at_120() {
        let long = format!("Command: {}", "word".repeat(40));
        let detail = StopDetail::new(
            StopKind::Install,
            [
                long.as_str(),
                "line 2",
                "line 3",
                "line 4",
                "line 5 must be dropped",
            ],
        );
        assert_eq!(detail.details.len(), 4);
        assert_eq!(detail.details[0].chars().count(), 120);
        assert!(detail.details[0].ends_with('…'));
        assert!(!detail.details.iter().any(|l| l.contains("line 5")));
    }

    #[test]
    fn overwrite_shows_diff_or_size() {
        let dir = std::env::temp_dir().join(format!("friday-stop-diff-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("config.txt");
        std::fs::write(&file, "line1\nold_line\nline3\nline4\n").unwrap();

        let with_diff = for_write_with_content(
            file.to_str().unwrap(),
            Some("line1\nnew_line\nline3\nline4\n"),
        )
        .expect("existing file overwrite is a hard stop");
        assert_eq!(with_diff.kind, StopKind::Delete);
        assert!(with_diff.details[0].starts_with("Path: "));
        assert!(with_diff.details.iter().any(|l| l == "-old_line"));
        assert!(with_diff.details.iter().any(|l| l == "+new_line"));

        let without_content =
            for_write_with_content(file.to_str().unwrap(), None).expect("overwrite is a stop");
        assert_eq!(without_content.kind, StopKind::Delete);
        assert!(without_content
            .details
            .iter()
            .any(|l| l.contains("Size: 27 bytes")));

        let fresh = dir.join("brand_new.txt");
        assert_eq!(
            for_write_with_content(fresh.to_str().unwrap(), Some("hi")),
            None
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn classifies_all_four_hard_stops_and_leaves_safe_commands_none() {
        let spend = for_tool_action(
            "mcp",
            r#"stripe.charge {"amount":"$49.00","payee":"Acme Corp"}"#,
        )
        .unwrap();
        assert_eq!(spend.kind, StopKind::Spend);
        assert!(spend.details.contains(&"Amount: $49.00".to_string()));
        assert!(spend.details.contains(&"Payee: Acme Corp".to_string()));

        let send = for_command("mail -s 'Status update' alice@example.com", None).unwrap();
        assert_eq!(send.kind, StopKind::Send);
        assert!(send
            .details
            .contains(&"Recipient: alice@example.com".to_string()));
        assert!(send.details.contains(&"Subject: Status update".to_string()));

        let del = for_command("rm -rf build", None).unwrap();
        assert_eq!(del.kind, StopKind::Delete);
        assert!(del.details.contains(&"Path: build".to_string()));
        // cmd.exe's delete commands are Delete cards too; /s /q /f are switches, not paths.
        for cmd in [
            "del /f /q C:/data/old.txt",
            "rmdir /s /q C:/data/old",
            "erase /q C:/data/old.txt",
        ] {
            let w = for_command(cmd, None).unwrap();
            assert_eq!(w.kind, StopKind::Delete, "{cmd}");
        }
        for (cmd, path) in [
            ("del /f /q C:/data/old.txt", "C:/data/old.txt"),
            ("rmdir /s /q C:/data/old", "C:/data/old"),
            ("erase /q C:/data/old.txt", "C:/data/old.txt"),
        ] {
            let w = for_command(cmd, None).unwrap();
            assert!(
                w.details.contains(&format!("Path: {path}")),
                "{cmd}: {:?}",
                w.details
            );
        }

        let inst = for_command("sudo pacman -S jq", None).unwrap();
        assert_eq!(inst.kind, StopKind::Install);
        assert!(inst.details.contains(&"Package: jq".to_string()));
        assert!(inst
            .details
            .contains(&"Command: sudo pacman -S jq".to_string()));

        assert_eq!(for_tool_action("terminal", "git status"), None);
        assert_eq!(for_tool_action("windows.open", "notepad.exe"), None);
        assert_eq!(for_command("cargo test --quiet", None), None);
    }

    #[test]
    fn agent_step_and_desktop_and_system_stops() {
        let dir = std::env::temp_dir().join(format!("friday-stop-agent-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("app.rs"), "fn main() {}\n").unwrap();

        let edit_step = Step {
            kind: Kind::Edit,
            command: None,
            paths: vec!["app.rs".into()],
        };
        let edit_ctx = EditContext::replace("fn main() {}\n", "fn main() { println!(\"hi\"); }\n");
        let edit_stop = for_agent_step(&edit_step, &dir, Some(&edit_ctx)).unwrap();
        assert_eq!(edit_stop.kind, StopKind::Delete);
        assert_eq!(edit_stop.details[0], "Path: app.rs");
        assert!(edit_stop.details.iter().any(|l| l.starts_with('-')));
        assert!(edit_stop.details.iter().any(|l| l.starts_with('+')));

        let read_step = Step {
            kind: Kind::Read,
            command: None,
            paths: vec!["app.rs".into()],
        };
        assert_eq!(for_agent_step(&read_step, &dir, None), None);

        let sys_install =
            for_tool_action("system", "system install jq (pacman -S --needed jq)").unwrap();
        assert_eq!(sys_install.kind, StopKind::Install);
        assert!(sys_install.details.contains(&"Package: jq".to_string()));

        let ui_pay = for_tool_action(
            "desktop",
            r#"desktop ui_click {"app":"Shop","name":"Pay now $19.99"}"#,
        )
        .unwrap();
        assert_eq!(ui_pay.kind, StopKind::Spend);
        assert!(ui_pay.details.contains(&"Amount: $19.99".to_string()));
        assert!(ui_pay.details.contains(&"Payee: Shop".to_string()));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
