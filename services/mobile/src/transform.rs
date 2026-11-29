//! Quick transforms on a selection, with no model and nothing sent anywhere:
//! a JWT, a Unix timestamp, a hex colour, base64, JSON, a percent-encoded
//! string or a cron line is read and explained on this computer, in
//! microseconds. `friday ask --selection` offers it as the first quick action
//! when the selection is one of these (switch: quick-transforms).

use base64::{engine::general_purpose, Engine};
use chrono::{DateTime, Local, TimeZone, Utc};

/// What was recognised and what it says.
#[derive(Debug, Clone, PartialEq)]
pub struct Transform {
    pub kind: &'static str,
    pub text: String,
}

/// Most characters looked at: a selection longer than this is not one of these.
const MAX_CHARS: usize = 20_000;

type Reader = fn(&str) -> Option<String>;

pub fn detect(input: &str) -> Option<Transform> {
    let s = input.trim();
    if s.is_empty() || s.chars().count() > MAX_CHARS {
        return None;
    }
    let attempts: [(&'static str, Reader); 7] = [
        ("JWT", jwt),
        ("Unix time", unix_time),
        ("Colour", hex_color),
        ("Cron", cron),
        ("JSON", json),
        ("Percent-encoded", percent),
        ("Base64", base64_text),
    ];
    attempts
        .iter()
        .find_map(|(kind, f)| f(s).map(|text| Transform { kind, text }))
}

fn b64_decode(part: &str) -> Option<Vec<u8>> {
    let p = part.trim_end_matches('=');
    general_purpose::URL_SAFE_NO_PAD
        .decode(p)
        .or_else(|_| general_purpose::STANDARD_NO_PAD.decode(p))
        .ok()
}

fn pretty(bytes: &[u8]) -> Option<String> {
    let v: serde_json::Value = serde_json::from_slice(bytes).ok()?;
    serde_json::to_string_pretty(&v).ok()
}

/// header.payload.signature: the first two are read, nothing is verified.
fn jwt(s: &str) -> Option<String> {
    let parts: Vec<&str> = s.split('.').collect();
    if parts.len() != 3
        || parts
            .iter()
            .any(|p| p.is_empty() || p.contains(char::is_whitespace))
    {
        return None;
    }
    let header = pretty(&b64_decode(parts[0])?)?;
    let payload_raw = b64_decode(parts[1])?;
    let payload = pretty(&payload_raw)?;
    let mut out = format!("Header\n{header}\n\nPayload\n{payload}");
    let v: serde_json::Value = serde_json::from_slice(&payload_raw).ok()?;
    for (k, label) in [("iat", "Issued"), ("nbf", "Not before"), ("exp", "Expires")] {
        if let Some(t) = v.get(k).and_then(|x| x.as_i64()) {
            if let Some(d) = Utc.timestamp_opt(t, 0).single() {
                out.push_str(&format!("\n{label}: {}", d.format("%Y-%m-%d %H:%M:%S UTC")));
            }
        }
    }
    out.push_str("\n\nThe signature was not checked.");
    Some(out)
}

/// 10 digits (seconds) or 13 (milliseconds), between 2000 and 2100.
fn unix_time(s: &str) -> Option<String> {
    if !s.chars().all(|c| c.is_ascii_digit()) || !(s.len() == 10 || s.len() == 13) {
        return None;
    }
    let n: i64 = s.parse().ok()?;
    let secs = if s.len() == 13 { n / 1000 } else { n };
    if !(946_684_800..4_102_444_800).contains(&secs) {
        return None;
    }
    let utc: DateTime<Utc> = Utc.timestamp_opt(secs, 0).single()?;
    let local = utc.with_timezone(&Local);
    Some(format!(
        "{}\n{} (local)",
        utc.format("%Y-%m-%d %H:%M:%S UTC"),
        local.format("%Y-%m-%d %H:%M:%S %Z")
    ))
}

/// #rgb or #rrggbb: as rgb() and hsl().
fn hex_color(s: &str) -> Option<String> {
    let h = s.strip_prefix('#')?;
    if !h.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let (r, g, b) = match h.len() {
        3 => {
            let v: Vec<u8> = h
                .chars()
                .map(|c| u8::from_str_radix(&format!("{c}{c}"), 16))
                .collect::<Result<_, _>>()
                .ok()?;
            (v[0], v[1], v[2])
        }
        6 => (
            u8::from_str_radix(&h[0..2], 16).ok()?,
            u8::from_str_radix(&h[2..4], 16).ok()?,
            u8::from_str_radix(&h[4..6], 16).ok()?,
        ),
        _ => return None,
    };
    let (rf, gf, bf) = (
        f64::from(r) / 255.0,
        f64::from(g) / 255.0,
        f64::from(b) / 255.0,
    );
    let (mx, mn) = (rf.max(gf).max(bf), rf.min(gf).min(bf));
    let l = (mx + mn) / 2.0;
    let d = mx - mn;
    let (hue, sat) = if d == 0.0 {
        (0.0, 0.0)
    } else {
        let sat = d / (1.0 - (2.0 * l - 1.0).abs());
        let hue = if mx == rf {
            ((gf - bf) / d).rem_euclid(6.0)
        } else if mx == gf {
            (bf - rf) / d + 2.0
        } else {
            (rf - gf) / d + 4.0
        } * 60.0;
        (hue, sat)
    };
    Some(format!(
        "rgb({r}, {g}, {b})\nhsl({:.0}, {:.0}%, {:.0}%)",
        hue,
        sat * 100.0,
        l * 100.0
    ))
}

fn weekday(n: &str) -> Option<&'static str> {
    Some(match n {
        "0" | "7" => "Sunday",
        "1" => "Monday",
        "2" => "Tuesday",
        "3" => "Wednesday",
        "4" => "Thursday",
        "5" => "Friday",
        "6" => "Saturday",
        _ => return None,
    })
}

/// Five fields, the common shapes only; anything else is left to the model.
fn cron(s: &str) -> Option<String> {
    let f: Vec<&str> = s.split_whitespace().collect();
    if f.len() != 5 || s.contains('\n') {
        return None;
    }
    let num = |x: &str| x.chars().all(|c| c.is_ascii_digit()) && !x.is_empty();
    let (m, h, dom, mon, dow) = (f[0], f[1], f[2], f[3], f[4]);
    if dom != "*" || mon != "*" {
        return None;
    }
    if m == "*" && h == "*" && dow == "*" {
        return Some("Every minute".into());
    }
    if let Some(n) = m.strip_prefix("*/").filter(|n| num(n)) {
        if h == "*" && dow == "*" {
            return Some(format!("Every {n} minutes"));
        }
    }
    if num(m) && h == "*" && dow == "*" {
        return Some(format!("At minute {m} of every hour"));
    }
    if num(m) && num(h) {
        let (hh, mm): (u32, u32) = (h.parse().ok()?, m.parse().ok()?);
        if hh > 23 || mm > 59 {
            return None;
        }
        let at = format!("{hh:02}:{mm:02}");
        return match dow {
            "*" => Some(format!("Every day at {at}")),
            "1-5" => Some(format!("Every weekday at {at}")),
            d => Some(format!("Every {} at {at}", weekday(d)?)),
        };
    }
    None
}

fn json(s: &str) -> Option<String> {
    if !(s.starts_with('{') || s.starts_with('[')) {
        return None;
    }
    let p = pretty(s.as_bytes())?;
    (p != s).then_some(p)
}

fn percent(s: &str) -> Option<String> {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let (mut i, mut found) = (0, false);
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && bytes[i + 1..i + 3].iter().all(u8::is_ascii_hexdigit)
        {
            let v = u8::from_str_radix(std::str::from_utf8(&bytes[i + 1..i + 3]).ok()?, 16).ok()?;
            out.push(v);
            i += 3;
            found = true;
        } else {
            out.push(if bytes[i] == b'+' { b' ' } else { bytes[i] });
            i += 1;
        }
    }
    if !found {
        return None;
    }
    String::from_utf8(out).ok().filter(|d| d != s)
}

/// Long enough, base64 characters only, decodes to mostly readable text.
fn base64_text(s: &str) -> Option<String> {
    if s.len() < 16
        || s.contains(char::is_whitespace)
        || !s
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "+/=-_".contains(c))
    {
        return None;
    }
    let text = String::from_utf8(b64_decode(s)?).ok()?;
    let printable = text
        .chars()
        .filter(|c| !c.is_control() || c.is_whitespace())
        .count();
    (!text.is_empty() && printable * 100 >= text.chars().count() * 95).then_some(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kind(s: &str) -> Option<&'static str> {
        detect(s).map(|t| t.kind)
    }

    #[test]
    fn a_jwt_is_read_and_its_dates_shown() {
        let t = detect(
            "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiIxMjM0NSIsImV4cCI6MTc5NjAwMDAwMH0.c2ln",
        )
        .unwrap();
        assert_eq!(t.kind, "JWT");
        assert!(t.text.contains("\"alg\": \"HS256\"") && t.text.contains("\"sub\": \"12345\""));
        assert!(t.text.contains("Expires: 2026-"), "{}", t.text);
        assert!(t.text.contains("not checked"));
        assert_eq!(kind("a.b.c"), None);
    }

    #[test]
    fn a_unix_time_is_a_date_but_other_numbers_are_not() {
        let t = detect("1700000000").unwrap();
        assert!(t.text.starts_with("2023-11-14 22:13:20 UTC"));
        assert_eq!(kind("1700000000000"), Some("Unix time"));
        assert_eq!(kind("123"), None);
        assert_eq!(kind("9999999999"), None, "after 2100");
        assert_eq!(kind("12345678901"), None, "eleven digits");
    }

    #[test]
    fn a_hex_colour_is_rgb_and_hsl() {
        assert_eq!(
            detect("#D42D51").unwrap().text,
            "rgb(212, 45, 81)\nhsl(347, 66%, 50%)"
        );
        assert_eq!(
            detect("#fff").unwrap().text,
            "rgb(255, 255, 255)\nhsl(0, 0%, 100%)"
        );
        assert_eq!(kind("#12345"), None);
        assert_eq!(kind("#gggggg"), None);
    }

    #[test]
    fn cron_lines_in_the_common_shapes() {
        assert_eq!(detect("*/15 * * * *").unwrap().text, "Every 15 minutes");
        assert_eq!(
            detect("0 9 * * 1-5").unwrap().text,
            "Every weekday at 09:00"
        );
        assert_eq!(detect("30 22 * * 0").unwrap().text, "Every Sunday at 22:30");
        assert_eq!(
            detect("5 * * * *").unwrap().text,
            "At minute 5 of every hour"
        );
        assert_eq!(
            kind("0 9 1 * *"),
            None,
            "a day of the month is left to the model"
        );
        assert_eq!(kind("0 61 * * *"), None);
    }

    #[test]
    fn json_is_made_readable_but_pretty_json_is_left_alone() {
        assert_eq!(detect("{\"a\":1,\"b\":[2,3]}").unwrap().kind, "JSON");
        let pretty_already = "{\n  \"a\": 1\n}";
        assert_eq!(kind(pretty_already), None);
        assert_eq!(kind("{not json}"), None);
    }

    #[test]
    fn percent_encoding_and_base64() {
        assert_eq!(detect("hello%20world%21").unwrap().text, "hello world!");
        assert_eq!(kind("100%"), None);
        assert_eq!(
            detect("SGVsbG8sIEZSSURBWSBmcmllbmQh").unwrap().text,
            "Hello, FRIDAY friend!"
        );
        assert_eq!(kind("deadbeefdeadbeefdeadbeef"), None, "hex is not text");
        assert_eq!(kind("justSomeLongCamelCaseWordHere"), None);
        assert_eq!(kind("short"), None);
    }

    #[test]
    fn nothing_for_empty_or_huge_input() {
        assert_eq!(kind(""), None);
        assert_eq!(kind("   "), None);
        assert_eq!(kind(&"A".repeat(30_000)), None);
    }
}
