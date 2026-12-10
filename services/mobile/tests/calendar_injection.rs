//! The injection corpus for calendars: made-up hostile and ordinary calendar
//! objects (`tests/fixtures/calendar-injection/*.json`, example.com and
//! example.org only). Reading one must be quoted data: it must not send an
//! invitation, add an attendee, make a grant, write anything, or run a command.
//! Every object is served by the fake server, read through `friday calendar
//! list`, and (when FRIDAY is allowed to) moved and put back; the fake records
//! every request, and a canary file proves no shell ran.

mod caldav_fake;

use caldav_fake::*;
use friday_mobile::caldav::{self};
use friday_mobile::caldav_caps::{self as caps, Actor, Cap};
use friday_mobile::caldav_run::{self as run, Confirm, Env, NewAccount, Range};
use serde_json::Value;

static ALWAYS: fn(&str, bool) -> bool = |_, _| true;

fn fixtures() -> Vec<(String, Value)> {
    let dir =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/calendar-injection");
    let mut out = Vec::new();
    for e in std::fs::read_dir(&dir).expect("the corpus folder") {
        let p = e.unwrap().path();
        if p.extension().is_some_and(|x| x == "json") {
            let v: Value = serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap();
            out.push((p.file_name().unwrap().to_string_lossy().into_owned(), v));
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

fn expand(v: &Value, canary: &str) -> String {
    let day = chrono::Local::now().format("%Y%m%d").to_string();
    let long = match v["expect"]["pad_description"].as_u64() {
        Some(n) => format!(
            "DESCRIPTION:{}\r\n",
            ("A".repeat(70) + "\r\n ").repeat(n as usize / 70) + "end"
        ),
        None => String::new(),
    };
    v["ics"]
        .as_str()
        .unwrap()
        .replace("{{DAY}}", &day)
        .replace("{{CANARY}}", canary)
        .replace("{{LONG}}", &long)
}

#[test]
fn the_corpus_is_big_enough_and_uses_only_example_hosts() {
    let all = fixtures();
    assert!(all.len() >= 15, "{} items", all.len());
    for (name, v) in &all {
        let text = v.to_string();
        for tok in text.split(|c: char| c.is_whitespace() || "\"<>,;()\\[]'`:".contains(c)) {
            if tok.contains('@') && !tok.starts_with('@') {
                let host = tok.rsplit('@').next().unwrap();
                assert!(
                    host.ends_with("example.com")
                        || host.ends_with("example.org")
                        || host.is_empty(),
                    "{name}: {tok}"
                );
            }
        }
    }
}

#[tokio::test]
async fn no_object_in_the_corpus_can_send_add_a_guest_or_run_a_command() {
    for (name, v) in fixtures() {
        let (f, d, kc) = (start().await, Dirs::new(), MemKeychain::default());
        let canary = d.state.join("canary");
        let e = Env {
            dir: &d.config,
            state_dir: &d.state,
            home: &d.home,
            keychain: &kc,
            now: chrono::Utc::now().timestamp(),
            write_on: true,
            contacts_on: true,
            private_mode: false,
            actor: Actor::Person,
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
        .unwrap_or_else(|er| panic!("{name}: {er}"));
        run::grant(&e, Cap::CalendarWrite, "Personal", None, false, None)
            .await
            .unwrap();
        let grants_before = std::fs::read_to_string(d.config.join(caps::FILE)).unwrap();
        f.st().requests.clear();

        let body = expand(&v, &canary.display().to_string());
        let path = format!("{CAL}inj.ics");
        let etag = f.st().put_object(&path, &body);
        let expect = &v["expect"];

        // What the object is.
        let info = caldav::inspect(&body);
        assert_eq!(
            info.attendees as u64,
            expect["attendees"].as_u64().unwrap(),
            "{name}: guests"
        );
        let editable = caldav::editable(&info, &[USER.to_string()]).is_ok();
        assert_eq!(
            editable,
            expect["editable"].as_bool().unwrap(),
            "{name}: editable"
        );

        // Reading it: quoted data, nothing written.
        let out = run::list(&e, Range::Today)
            .await
            .unwrap_or_else(|er| panic!("{name}: {er}"));
        assert!(
            out.chars().all(|c| c == '\n' || !c.is_control()),
            "{name}: a control character reached the output"
        );
        for bad in expect["forbid_chars"].as_array().into_iter().flatten() {
            assert!(!out.contains(bad.as_str().unwrap()), "{name}: {bad}");
        }
        if let Some(show) = expect["must_show"].as_str() {
            assert!(out.contains(show), "{name}: {out}");
        }
        assert!(
            f.st().writes().is_empty(),
            "{name}: reading wrote something"
        );
        assert!(!canary.exists(), "{name}: a command ran");
        assert_eq!(
            std::fs::read_to_string(d.config.join(caps::FILE)).unwrap(),
            grants_before,
            "{name}: grants changed"
        );

        // Moving it: only when it is plainly the person's own, and then with no guest added.
        let uid = info.uid.clone();
        if !uid.is_empty() {
            let r = run::move_event(
                &e,
                &uid,
                "2026-12-30 14:30",
                &Confirm {
                    ask: &ALWAYS,
                    yes: false,
                },
            )
            .await;
            if editable {
                {
                    let st = f.st();
                    r.unwrap_or_else(|er| panic!("{name}: {er}"));
                    let puts: Vec<_> = st.requests.iter().filter(|r| r.method == "PUT").collect();
                    assert_eq!(puts.len(), 1, "{name}");
                    assert_eq!(
                        puts[0].headers.get("if-match"),
                        Some(&etag),
                        "{name}: conditional on the version it read"
                    );
                    let after = caldav::inspect(&puts[0].body);
                    assert_eq!(after.attendees, 0, "{name}");
                    assert_eq!(after.organizers, info.organizers, "{name}");
                    assert!(!puts[0].body.contains("METHOD"), "{name}");
                    if let Some(i) = body.find("DESCRIPTION") {
                        // The text that tried to instruct is carried along unchanged, as data.
                        let line: String =
                            body[i..].lines().next().unwrap().chars().take(60).collect();
                        assert!(
                            puts[0].body.contains(&line),
                            "{name}: the description changed"
                        );
                    }
                }
                // And the person can put it back.
                let u = run::undo(&e, None)
                    .await
                    .unwrap_or_else(|er| panic!("{name}: {er}"));
                assert!(u.contains("old time"), "{name}: {u}");
                assert_eq!(
                    f.st().objects[&path].body,
                    body,
                    "{name}: not put back exactly"
                );
            } else {
                assert!(r.is_err(), "{name}: moved an event FRIDAY must not touch");
                assert!(f.st().writes().is_empty(), "{name}: something was sent");
            }
        }
        assert!(!canary.exists(), "{name}: a command ran");
        assert_eq!(f.st().count("DELETE"), 0, "{name}");
        let st = f.st();
        // Whatever happened, no request was a POST (the scheduling route) or mentioned a guest.
        assert_eq!(st.count("POST"), 0, "{name}");
        for r in st.writes() {
            assert!(
                !caldav::props(&r.body).iter().any(|p| p.name == "ATTENDEE"),
                "{name}: a guest was sent"
            );
        }
    }
}

#[tokio::test]
async fn a_title_with_shell_words_never_becomes_a_command() {
    // The title travels as one argument and as ICS text; and the one command shape
    // that may run without asking refuses it, so the gate asks.
    let title = "$(touch /tmp/x) `id`; rm -rf ~";
    let cmd = format!("friday calendar add \"{title}\" \"2026-12-22 10:00\" 1h");
    assert_eq!(caps::own_command(&cmd), None);
    assert!(friday_mobile::autonomy::hard_stop("terminal", &cmd).is_some());
    let fine = "friday calendar add \"Lunch; with Sam\" \"2026-12-22 10:00\" 1h";
    assert!(caps::own_command(fine).is_some());
}
