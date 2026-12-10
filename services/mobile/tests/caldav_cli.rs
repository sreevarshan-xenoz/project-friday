//! The real `friday-ctl` binary against the fake CalDAV server, with a stand-in
//! `secret-tool` (a folder of files) and a temp HOME: the command line as a
//! script or an agent meets it. Nothing real is read or written.
#![cfg(unix)]

mod caldav_fake;

use caldav_fake::*;
use friday_mobile::caldav_caps::Cap;
use friday_mobile::caldav_run::{self as run, NewAccount};
use std::os::unix::fs::PermissionsExt;

struct Out {
    ok: bool,
    text: String,
}

async fn ctl(d: &Dirs, args: &[&str], extra_env: &[(&str, &str)]) -> Out {
    let root = d.root();
    let bin = root.join("bin");
    let mut c = tokio::process::Command::new(env!("CARGO_BIN_EXE_friday-ctl"));
    c.args(args)
        .env_clear()
        .env("HOME", &d.home)
        .env("XDG_CONFIG_HOME", root.join("cfg"))
        .env("XDG_STATE_HOME", root.join("st"))
        .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
        .stdin(std::process::Stdio::null())
        .kill_on_drop(true);
    for (k, v) in extra_env {
        c.env(k, v);
    }
    let o = c.output().await.unwrap();
    Out {
        ok: o.status.success(),
        text: format!(
            "{}{}",
            String::from_utf8_lossy(&o.stdout),
            String::from_utf8_lossy(&o.stderr)
        ),
    }
}

/// A `secret-tool` that keeps values in `<root>/kr/<name>`.
fn stub_secret_tool(d: &Dirs) {
    let root = d.root();
    std::fs::create_dir_all(root.join("bin")).unwrap();
    std::fs::create_dir_all(root.join("kr")).unwrap();
    let script = format!(
        "#!/bin/sh\nKR={kr}\ncase \"$1\" in\n lookup) [ -f \"$KR/$5\" ] && {{ cat \"$KR/$5\"; exit 0; }}; exit 1 ;;\n store) cat >\"$KR/$7\"; exit 0 ;;\n clear) rm -f \"$KR/$5\"; exit 0 ;;\nesac\nexit 1\n",
        kr = root.join("kr").display()
    );
    let p = root.join("bin/secret-tool");
    std::fs::write(&p, script).unwrap();
    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn the_real_command_line_for_an_agent_and_for_a_pipe() {
    let (f, d, kc) = (start().await, Dirs::xdg(), MemKeychain::default());
    stub_secret_tool(&d);
    // The person connected and granted (in process, with a stand-in keychain), then
    // the password is put where the stand-in secret-tool finds it.
    let e = friday_mobile::caldav_run::Env {
        dir: &d.config,
        state_dir: &d.state,
        home: &d.home,
        keychain: &kc,
        now: chrono::Utc::now().timestamp(),
        write_on: true,
        contacts_on: true,
        private_mode: false,
        actor: friday_mobile::caldav_caps::Actor::Person,
        extra_root: None,
    };
    run::connect(
        &e,
        NewAccount {
            label: "",
            url: &f.url(),
            username: USER,
            password: PASS,
            contacts: false,
        },
    )
    .await
    .unwrap();
    let acct = "alice@example.com@127.0.0.1";
    std::fs::write(
        d.root().join("kr").join(format!("caldav-password:{acct}")),
        PASS,
    )
    .unwrap();
    f.st().requests.clear();

    // A pipe is not the person: it cannot connect, grant or disconnect.
    for args in [
        vec!["caldav", "connect", "x", "https://dav.example.com/", "me"],
        vec!["caldav", "grant", "write", "all", "--agents"],
        vec!["caldav", "disconnect", acct],
        vec!["caldav", "grants", "clear"],
    ] {
        let o = ctl(&d, &args, &[]).await;
        assert!(!o.ok && o.text.contains("terminal"), "{args:?}: {}", o.text);
        assert!(!o.text.contains(PASS));
    }
    assert!(
        f.st().requests.is_empty(),
        "nothing was asked of the server"
    );

    // An agent with only the read grant the person made: no agents flag, so nothing is read.
    let o = ctl(&d, &["caldav", "list"], &[]).await;
    assert!(
        o.ok && o.text.contains("skipped") && o.text.contains("agents"),
        "{}",
        o.text
    );
    assert!(f.st().requests.is_empty());

    // Writing: the person grants it to agents and turns the switch on.
    run::grant(&e, Cap::CalendarWrite, "Personal", None, true, None)
        .await
        .unwrap();
    f.st().requests.clear();
    // Without the switch file the command line refuses before any request.
    let o = ctl(
        &d,
        &["caldav", "add", "Standup", "2026-12-23 09:00", "15m"],
        &[],
    )
    .await;
    assert!(
        !o.ok && o.text.contains("calendar-write is off"),
        "{}",
        o.text
    );
    assert!(f.st().requests.is_empty());
    std::fs::write(d.config.join("calendar-write"), "").unwrap();
    let o = ctl(
        &d,
        &["caldav", "add", "Standup $(id)", "2026-12-23 09:00", "15m"],
        &[("FRIDAY_AGENT", "1")],
    )
    .await;
    assert!(
        o.ok && o.text.contains("Added") && o.text.contains("nobody is notified"),
        "{}",
        o.text
    );
    assert!(!o.text.contains(PASS));
    {
        let st = f.st();
        let w = st.writes();
        assert_eq!(w.len(), 1);
        assert_eq!(w[0].method, "PUT");
        assert!(w[0].headers.contains_key("if-none-match"));
        assert!(w[0].body.contains("SUMMARY:Standup $(id)"));
        // The password went only in the Authorization header.
        assert!(!w[0].body.contains(PASS));
    }
    let journal = std::fs::read_to_string(d.state.join("undo.jsonl")).unwrap();
    assert!(journal.contains("\"kind\":\"calendar\""), "{journal}");
    // `friday undo` hands the record id to `calendar undo`: the real binary removes it.
    let id = serde_json::from_str::<serde_json::Value>(journal.lines().last().unwrap()).unwrap()
        ["args"][0]
        .as_str()
        .unwrap()
        .to_string();
    let o = ctl(&d, &["caldav", "undo", &id], &[]).await;
    assert!(o.ok && o.text.contains("removed again"), "{}", o.text);
    assert_eq!(f.st().count("DELETE"), 1);
    assert!(
        f.st().objects.keys().all(|k| !k.contains("friday")),
        "the event is gone"
    );
    let again = ctl(&d, &["caldav", "undo", &id], &[]).await;
    assert!(again.text.contains("already undone"), "{}", again.text);
    // An id that is not a record id is not even looked up.
    let o = ctl(&d, &["caldav", "undo", "../../etc/passwd"], &[]).await;
    assert!(!o.ok && o.text.contains("nothing to undo"), "{}", o.text);
    // Usage mistakes.
    for args in [
        vec![
            "caldav",
            "add",
            "x",
            "2026-12-23 09:00",
            "15m",
            "--attendee",
            "boss@example.org",
        ],
        vec!["caldav", "frobnicate"],
        vec!["contacts"],
    ] {
        assert!(!ctl(&d, &args, &[]).await.ok, "{args:?}");
    }
    // The password is in no file under the temp folders but the stand-in keyring.
    for dir in [&d.config, &d.state, &d.home] {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            if e.path().is_file() {
                assert!(
                    !std::fs::read_to_string(e.path())
                        .unwrap_or_default()
                        .contains(PASS),
                    "{:?}",
                    e.path()
                );
            }
        }
    }
}
