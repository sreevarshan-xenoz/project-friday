//! "My internet doesn't work" (`friday net`, switch: `net-ladder`): five
//! checks in order, the first one that fails named with the plain thing to
//! try. Link up, the router answers, the internet answers by address, names
//! resolve, a secure page loads. Each is one quick read-only command; the
//! only traffic is one ping to the router, one to a public address, one name
//! lookup and one request to example.com. Nothing is changed.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Link,
    Router,
    Internet,
    Names,
    Secure,
}

impl Step {
    pub const ALL: [Step; 5] = [
        Step::Link,
        Step::Router,
        Step::Internet,
        Step::Names,
        Step::Secure,
    ];

    fn name(self) -> &'static str {
        match self {
            Step::Link => "Connected to a network",
            Step::Router => "The router answers",
            Step::Internet => "The internet answers (by address)",
            Step::Names => "Website names resolve",
            Step::Secure => "A secure page loads",
        }
    }

    /// What to try when this is the first step that fails.
    fn fix(self) -> &'static str {
        match self {
            Step::Link => "No network is connected. Check the Wi-Fi switch or the cable, then reconnect (nmcli device wifi list; nmcli device wifi connect <name>).",
            Step::Router => "You are connected but the router does not answer. Restart the router, move closer, or reconnect (nmcli connection down <name>; nmcli connection up <name>).",
            Step::Internet => "The router answers but nothing beyond it does: the problem is the router's connection or your provider. Restart the router; if it stays, call the provider.",
            Step::Names => "The internet answers but names do not resolve: the DNS server is the problem. Try another one for this connection (nmcli connection modify <name> ipv4.dns 1.1.1.1; nmcli connection up <name>), or restart systemd-resolved.",
            Step::Secure => "Names resolve but a secure page does not load: a captive portal (open a plain page like http://neverssl.com to sign in), a wrong clock (timedatectl), or a proxy or VPN in the way.",
        }
    }
}

/// The report from each step's result (`None` = could not be checked here).
pub fn render(results: &[(Step, Option<bool>)]) -> String {
    let mut out = Vec::new();
    let mut first_fail = None;
    for (step, r) in results {
        let mark = match r {
            Some(true) => "ok  ",
            Some(false) => "FAIL",
            None => "skip",
        };
        out.push(format!("{mark}  {}", step.name()));
        if *r == Some(false) {
            first_fail = Some(*step);
            // The steps after a failed one say little.
            break;
        }
    }
    match first_fail {
        Some(s) => out.push(format!("\n{}", s.fix())),
        None => out.push("\nEverything I can check works. If one site fails, the problem is that site or its address.".to_string()),
    }
    out.join("\n")
}

#[cfg(target_os = "linux")]
fn quick(program: &str, args: &[&str]) -> Option<bool> {
    use std::process::{Command, Stdio};
    Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .ok()
}

#[cfg(target_os = "linux")]
pub fn gateway_of(route: &str) -> Option<String> {
    let line = route.lines().find(|l| l.starts_with("default "))?;
    let mut w = line.split_whitespace();
    w.find(|x| *x == "via")?;
    w.next().map(str::to_string)
}

#[cfg(target_os = "linux")]
pub fn run() -> String {
    // The link: any non-loopback interface with a carrier.
    let link = std::fs::read_dir("/sys/class/net").ok().map(|rd| {
        rd.flatten().any(|e| {
            let n = e.file_name().to_string_lossy().into_owned();
            n != "lo"
                && std::fs::read_to_string(e.path().join("carrier")).is_ok_and(|c| c.trim() == "1")
        })
    });
    let route = std::process::Command::new("ip")
        .args(["route", "show", "default"])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default();
    let router = match gateway_of(&route) {
        Some(gw) => quick("ping", &["-c", "1", "-W", "2", &gw]),
        None => Some(false),
    };
    let internet = quick("ping", &["-c", "1", "-W", "3", "1.1.1.1"]);
    let names = quick("getent", &["hosts", "example.com"]);
    let secure = quick(
        "curl",
        &[
            "-sS",
            "-o",
            "/dev/null",
            "--max-time",
            "8",
            "https://example.com",
        ],
    );
    render(&[
        (Step::Link, link),
        (Step::Router, router),
        (Step::Internet, internet),
        (Step::Names, names),
        (Step::Secure, secure),
    ])
}

#[cfg(not(target_os = "linux"))]
pub fn run() -> String {
    "friday net is for Linux; on Windows use the Network troubleshooter (Settings > System > Troubleshoot).".to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(ok: [Option<bool>; 5]) -> Vec<(Step, Option<bool>)> {
        Step::ALL.iter().copied().zip(ok).collect()
    }

    #[test]
    fn the_first_failing_step_is_named_with_its_fix_and_later_steps_are_left_out() {
        let r = render(&all([
            Some(true),
            Some(true),
            Some(true),
            Some(false),
            Some(false),
        ]));
        assert!(
            r.contains("FAIL  Website names resolve") && r.contains("DNS server"),
            "{r}"
        );
        assert!(!r.contains("A secure page loads"), "{r}");
        let r = render(&all([Some(false), None, None, None, None]));
        assert!(r.contains("Wi-Fi switch"), "{r}");
    }

    #[test]
    fn all_well_says_so_and_a_skipped_step_is_not_a_failure() {
        let r = render(&all([Some(true), None, Some(true), Some(true), Some(true)]));
        assert!(
            r.contains("skip  The router") && r.contains("Everything I can check works"),
            "{r}"
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn the_router_is_the_default_route_gateway() {
        assert_eq!(
            gateway_of("default via 192.0.2.1 dev wlan0 proto dhcp metric 600\n").as_deref(),
            Some("192.0.2.1")
        );
        assert!(gateway_of("").is_none());
    }
}
