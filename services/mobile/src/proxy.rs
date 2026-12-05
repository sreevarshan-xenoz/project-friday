//! The proxy URL rules shared by `friday proxy` (Linux), the Windows tray's
//! Proxy setting and this crate's tests. FRIDAY's own requests read
//! `HTTPS_PROXY` from friday.env; reqwest picks it up by itself, so nothing
//! else here builds a client. Credentials never leave this module unmasked.

/// http://, https:// or socks5:// with a host, no spaces and none of the
/// characters that friday.env parsers disagree on (quotes, backslash, `$`,
/// backtick). Percent-encode a password that needs them.
pub fn valid_proxy_url(s: &str) -> bool {
    let s = s.trim();
    if s.chars()
        .any(|c| c.is_whitespace() || c.is_control() || matches!(c, '"' | '\'' | '\\' | '$' | '`'))
    {
        return false;
    }
    let Some((scheme, rest)) = s.split_once("://") else {
        return false;
    };
    if !matches!(
        scheme.to_ascii_lowercase().as_str(),
        "http" | "https" | "socks5"
    ) {
        return false;
    }
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
    if host.starts_with('[') {
        return host.contains(']') && !host.starts_with("[]");
    }
    !host.is_empty() && !host.starts_with(':')
}

/// The URL with any `user:password@` replaced by `***@`. Text that is not a
/// URL at all comes back as `***`, never echoed.
pub fn mask_proxy_url(s: &str) -> String {
    let s = s.trim();
    let Some((scheme, rest)) = s.split_once("://") else {
        return "***".to_string();
    };
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (authority, tail) = rest.split_at(end);
    match authority.rsplit_once('@') {
        Some((_, host)) => format!("{scheme}://***@{host}{tail}"),
        None => format!("{scheme}://{authority}{tail}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_the_three_schemes() {
        assert!(valid_proxy_url("http://proxy.example.com:8080"));
        assert!(valid_proxy_url("https://proxy.example.com"));
        assert!(valid_proxy_url("socks5://127.0.0.1:1080"));
        assert!(valid_proxy_url("http://[2001:db8::1]:3128"));
    }

    #[test]
    fn refuses_bad_ones() {
        for bad in [
            "",
            "proxy.example.com:8080",
            "ftp://proxy.example.com",
            "socks4://proxy.example.com",
            "http://",
            "http://:8080",
            "http://user@",
            "http://[]:1",
            "http://[2001:db8::1",
            "http://proxy.example.com bad",
            "http://proxy.example.com\"x",
            "http://a$b.example.com",
            "\u{0}\u{1}garbage://",
        ] {
            assert!(!valid_proxy_url(bad), "{bad:?}");
        }
    }

    #[test]
    fn masks_credentials_and_keeps_host() {
        let url = format!("http://{}:{}@proxy.example.com:8080", "alice", "pw1");
        let m = mask_proxy_url(&url);
        assert_eq!(m, "http://***@proxy.example.com:8080");
        assert!(!m.contains("alice") && !m.contains("pw1"));
        assert_eq!(
            mask_proxy_url("http://proxy.example.com:8080"),
            "http://proxy.example.com:8080"
        );
    }

    #[test]
    fn masks_with_ipv6_and_odd_passwords() {
        let url = "socks5://u:p@w@[2001:db8::1]:1080/x".to_string();
        assert_eq!(mask_proxy_url(&url), "socks5://***@[2001:db8::1]:1080/x");
    }

    #[test]
    fn garbage_does_not_panic_or_leak() {
        assert_eq!(mask_proxy_url("not a url secret"), "***");
        assert_eq!(mask_proxy_url(""), "***");
        let _ = mask_proxy_url("://");
        let _ = valid_proxy_url("://@@@");
    }
}
