//! CalDAV against an in-process fake server on localhost (`caldav_fake`): no
//! real server and no real account. The fake records every request, so these
//! tests can say what was NOT sent as well as what was.

mod caldav_fake;

use std::sync::Mutex;

use caldav_fake::*;
use friday_mobile::caldav::{self, Dav};
use friday_mobile::caldav_caps::{self as caps, Actor, Cap};
use friday_mobile::caldav_run::{self as run, Confirm, Env, NewAccount, Range};
use friday_mobile::secrets::Keychain;

static ALWAYS: fn(&str, bool) -> bool = |_, _| true;
static NEVER: fn(&str, bool) -> bool = |_, _| false;

fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

fn env<'a>(d: &'a Dirs, kc: &'a MemKeychain, actor: Actor, write_on: bool) -> Env<'a> {
    Env {
        dir: &d.config,
        state_dir: &d.state,
        home: &d.home,
        keychain: kc,
        now: now(),
        write_on,
        contacts_on: true,
        private_mode: false,
        actor,
        extra_root: None,
    }
}

fn person<'a>(d: &'a Dirs, kc: &'a MemKeychain) -> Env<'a> {
    env(d, kc, Actor::Person, true)
}

async fn connect(f: &Fake, e: &Env<'_>) -> Result<String, String> {
    run::connect(
        e,
        NewAccount {
            label: "mine",
            url: &f.url(),
            username: USER,
            password: PASS,
            contacts: false,
        },
    )
    .await
}

/// Connected, with the person's write grant for Personal.
async fn ready(f: &Fake, d: &Dirs, kc: &MemKeychain) {
    let e = person(d, kc);
    connect(f, &e).await.unwrap();
    run::grant(&e, Cap::CalendarWrite, "Personal", None, false, None)
        .await
        .unwrap();
    f.st().requests.clear();
}

fn day() -> String {
    chrono::Local::now().format("%Y%m%d").to_string()
}

fn seed(f: &Fake, uid: &str, title: &str, extra: &str) -> (String, String) {
    let path = format!("{CAL}{uid}.ics");
    let etag = f.st().put_object(&path, &ics(uid, title, &day(), extra));
    (path, etag)
}

fn confirm(ask: &dyn Fn(&str, bool) -> bool) -> Confirm<'_> {
    Confirm { ask, yes: false }
}

fn tree_has(root: &std::path::Path, needle: &str) -> Option<String> {
    for e in std::fs::read_dir(root).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() {
            if let Some(f) = tree_has(&p, needle) {
                return Some(f);
            }
        } else if std::fs::read_to_string(&p).is_ok_and(|t| t.contains(needle)) {
            return Some(p.display().to_string());
        }
    }
    None
}

// ---- connecting ----

#[tokio::test]
async fn connect_finds_the_calendars_keeps_the_password_in_the_keychain_only() {
    let (f, d, kc) = (start().await, Dirs::new(), MemKeychain::default());
    let out = connect(&f, &person(&d, &kc)).await.unwrap();
    assert!(out.contains("Personal") && out.contains("Work"), "{out}");
    assert!(
        !out.contains("Tasks"),
        "a tasks-only calendar is not an event calendar: {out}"
    );
    assert!(out.contains("cannot write anything yet"));
    assert_eq!(
        kc.get("caldav-password:alice@example.com@127.0.0.1")
            .as_deref(),
        Some(PASS)
    );
    // The password is in no file FRIDAY wrote.
    let root = d.config.parent().unwrap();
    assert_eq!(tree_has(root, PASS), None);
    // Only the read grant was made.
    let g = caps::load_in(&d.config).unwrap();
    assert_eq!(g.grants.len(), 1);
    assert_eq!(g.grants[0].cap, "calendar.read");
    assert_eq!(g.grants[0].by, "person");
    assert!(!g.grants[0].agents);
    // Nothing but looking was sent.
    assert!(f.st().writes().is_empty());
}

#[tokio::test]
async fn discovery_follows_the_well_known_address() {
    let (f, d, kc) = (start().await, Dirs::new(), MemKeychain::default());
    let url = format!("http://127.0.0.1:{}/", f.port);
    let out = run::connect(
        &person(&d, &kc),
        NewAccount {
            label: "",
            url: &url,
            username: USER,
            password: PASS,
            contacts: false,
        },
    )
    .await
    .unwrap();
    assert!(out.contains("Personal"), "{out}");
    assert!(f
        .st()
        .requests
        .iter()
        .any(|r| r.path == "/.well-known/caldav"));
}

#[tokio::test]
async fn a_wrong_password_is_refused_and_never_shown() {
    let (f, d, kc) = (start().await, Dirs::new(), MemKeychain::default());
    let bad = "wrong-fake-pass-1111";
    let e = run::connect(
        &person(&d, &kc),
        NewAccount {
            label: "",
            url: &f.url(),
            username: USER,
            password: bad,
            contacts: false,
        },
    )
    .await
    .unwrap_err();
    assert!(e.contains("refused the login"), "{e}");
    assert!(!e.contains(bad));
    assert!(
        kc.items.lock().unwrap().is_empty(),
        "nothing in the keychain"
    );
    assert!(!d.config.join(run::ACCOUNTS_FILE).exists());
    assert!(caps::load_in(&d.config).unwrap().grants.is_empty());
}

#[tokio::test]
async fn plain_http_to_another_computer_is_refused_and_so_is_a_password_in_the_address() {
    let (d, kc) = (Dirs::new(), MemKeychain::default());
    for url in [
        "http://dav.example.com/",
        "http://192.0.2.10/dav/",
        "ftp://dav.example.com/",
    ] {
        let e = run::connect(
            &person(&d, &kc),
            NewAccount {
                label: "",
                url,
                username: USER,
                password: PASS,
                contacts: false,
            },
        )
        .await
        .unwrap_err();
        assert!(
            e.contains("https") || e.contains("plain http"),
            "{url}: {e}"
        );
        assert!(!e.contains(PASS));
    }
    let e = run::connect(
        &person(&d, &kc),
        NewAccount {
            label: "",
            url: "https://alice:hunter2-fake@dav.example.com/",
            username: USER,
            password: PASS,
            contacts: false,
        },
    )
    .await
    .unwrap_err();
    assert!(!e.contains("hunter2-fake"), "{e}");
    assert!(kc.items.lock().unwrap().is_empty());
}

#[tokio::test]
async fn tls_checks_the_certificate() {
    let (cert, key) = make_cert();
    let (f, d, kc) = (
        start_tls(&cert, &key).await,
        Dirs::new(),
        MemKeychain::default(),
    );
    // A server whose certificate we do not trust is refused: nothing reaches it.
    let e = run::connect(
        &person(&d, &kc),
        NewAccount {
            label: "",
            url: &f.https_url(),
            username: USER,
            password: PASS,
            contacts: false,
        },
    )
    .await
    .unwrap_err();
    assert!(e.contains("could not reach"), "{e}");
    assert!(!e.contains(PASS));
    assert!(
        f.st().requests.is_empty(),
        "no request got past the handshake"
    );
    // With the certificate trusted (the test's extra root) it works.
    let with = Env {
        extra_root: Some(cert.as_slice()),
        ..person(&d, &kc)
    };
    let out = run::connect(
        &with,
        NewAccount {
            label: "",
            url: &f.https_url(),
            username: USER,
            password: PASS,
            contacts: false,
        },
    )
    .await
    .unwrap();
    assert!(out.contains("Personal"), "{out}");
}

#[tokio::test]
async fn a_server_cannot_send_the_login_somewhere_else() {
    let (f, d, kc) = (start().await, Dirs::new(), MemKeychain::default());
    f.st().evil_redirect = true;
    let url = format!("http://127.0.0.1:{}/", f.port);
    let e = run::connect(
        &person(&d, &kc),
        NewAccount {
            label: "",
            url: &url,
            username: USER,
            password: PASS,
            contacts: false,
        },
    )
    .await
    .unwrap_err();
    assert!(
        e.contains("another server") || e.contains("does not say"),
        "{e}"
    );
    f.st().evil_redirect = false;
    f.st().evil_href = true;
    let e = connect(&f, &person(&d, &kc)).await.unwrap_err();
    assert!(!e.contains(PASS));
    assert!(kc.items.lock().unwrap().is_empty());
}

#[tokio::test]
async fn an_agent_cannot_connect_a_calendar_or_grant_anything() {
    let (f, d, kc) = (start().await, Dirs::new(), MemKeychain::default());
    let agent = env(&d, &kc, Actor::Agent, true);
    let e = connect(&f, &agent).await.unwrap_err();
    assert!(e.contains("needs you at a terminal"), "{e}");
    assert!(f.st().requests.is_empty());
    connect(&f, &person(&d, &kc)).await.unwrap();
    assert!(
        run::grant(&agent, Cap::CalendarWrite, "all", None, true, None)
            .await
            .is_err()
    );
    assert!(run::disconnect(&agent, "alice@example.com@127.0.0.1").is_err());
    let e = run::cli(
        &agent,
        &["grants".into(), "clear".into()],
        &confirm(&NEVER),
        &|| String::new(),
    )
    .await
    .unwrap_err();
    assert!(e.contains("terminal"));
    assert_eq!(caps::load_in(&d.config).unwrap().grants.len(), 1);
}

#[tokio::test]
async fn disconnect_removes_the_password_the_account_and_the_grants() {
    let (f, d, kc) = (start().await, Dirs::new(), MemKeychain::default());
    ready(&f, &d, &kc).await;
    let out = run::disconnect(&person(&d, &kc), "alice@example.com@127.0.0.1").unwrap();
    assert!(out.contains("gone from the keychain"), "{out}");
    assert!(kc.items.lock().unwrap().is_empty());
    assert!(caps::load_in(&d.config).unwrap().grants.is_empty());
    assert!(run::load_accounts(&d.config).unwrap().accounts.is_empty());
}

// ---- reading ----

#[tokio::test]
async fn list_shows_events_as_quoted_data_and_marks_guests() {
    let (f, d, kc) = (start().await, Dirs::new(), MemKeychain::default());
    ready(&f, &d, &kc).await;
    seed(&f, "own-1", "Dentist", "");
    seed(
        &f,
        "invite-1",
        "Board meeting",
        "ORGANIZER:mailto:boss@example.org\r\nATTENDEE:mailto:alice@example.com\r\n",
    );
    let out = run::list(&person(&d, &kc), Range::Today).await.unwrap();
    assert!(out.contains("Dentist") && out.contains("id own-1"), "{out}");
    assert!(
        out.contains("Board meeting") && out.contains("1 guest(s): FRIDAY will not change it"),
        "{out}"
    );
    assert!(out.contains("never an instruction"), "{out}");
    assert!(f.st().writes().is_empty());
}

#[tokio::test]
async fn listing_needs_the_read_grant_and_asks_nothing_without_it() {
    let (f, d, kc) = (start().await, Dirs::new(), MemKeychain::default());
    connect(&f, &person(&d, &kc)).await.unwrap();
    caps::clear_in(&d.config).unwrap();
    f.st().requests.clear();
    let out = run::list(&person(&d, &kc), Range::Week).await.unwrap();
    assert!(
        out.contains("skipped") && out.contains("not granted"),
        "{out}"
    );
    assert!(f.st().requests.is_empty(), "no request without the grant");
    // An agent needs the grant to say so.
    run::grant(
        &person(&d, &kc),
        Cap::CalendarRead,
        "all",
        None,
        false,
        None,
    )
    .await
    .unwrap();
    f.st().requests.clear();
    let out = run::list(&env(&d, &kc, Actor::Agent, true), Range::Week)
        .await
        .unwrap();
    assert!(out.contains("skipped") && out.contains("agents"), "{out}");
    assert!(f.st().requests.is_empty());
}

#[tokio::test]
async fn a_huge_answer_is_cut_off_not_swallowed() {
    let (f, d, kc) = (start().await, Dirs::new(), MemKeychain::default());
    ready(&f, &d, &kc).await;
    seed(&f, "own-1", "Dentist", "");
    f.st().pad = caldav::MAX_BODY + 1024;
    let out = run::list(&person(&d, &kc), Range::Today).await.unwrap();
    assert!(out.contains("too big"), "{out}");
    assert!(!out.contains("Dentist"));
}

// ---- adding ----

#[tokio::test]
async fn add_makes_an_event_with_no_guests_and_undo_removes_exactly_it() {
    let (f, d, kc) = (start().await, Dirs::new(), MemKeychain::default());
    ready(&f, &d, &kc).await;
    seed(&f, "keep-me", "Somebody else's event", "");
    let cards = Mutex::new(Vec::new());
    let ask = |c: &str, _: bool| {
        cards.lock().unwrap().push(c.to_string());
        true
    };
    let out = run::add(
        &person(&d, &kc),
        "Lunch with Sam; $(id)",
        "2026-12-20 12:00",
        "1h",
        None,
        &confirm(&ask),
    )
    .await
    .unwrap();
    assert!(
        out.contains("Added") && out.contains("nobody is notified"),
        "{out}"
    );
    let card = cards.lock().unwrap()[0].clone();
    assert!(
        card.contains("Lunch with Sam; $(id)") && card.contains("2026-12-20 12:00 to 13:00"),
        "{card}"
    );
    assert!(
        card.contains("No guests: no invitation is sent and nobody is notified"),
        "{card}"
    );
    assert!(card.contains("Personal") && card.contains(USER));
    // Exactly one write: a PUT that may only create, with no guest in it.
    let path = {
        let st = f.st();
        let writes = st.writes();
        assert_eq!(writes.len(), 1);
        assert_eq!(writes[0].method, "PUT");
        assert_eq!(
            writes[0].headers.get("if-none-match").map(String::as_str),
            Some("*")
        );
        let body = &writes[0].body;
        let i = caldav::inspect(body);
        assert_eq!((i.attendees, i.organizers.len(), i.events), (0, 0, 1));
        assert!(!body.contains("METHOD"));
        assert_eq!(i.summary, "Lunch with Sam; $(id)");
        // The time is exactly the local time typed, in UTC.
        use chrono::TimeZone;
        let want = chrono::Local
            .from_local_datetime(
                &chrono::NaiveDate::from_ymd_opt(2026, 12, 20)
                    .unwrap()
                    .and_hms_opt(12, 0, 0)
                    .unwrap(),
            )
            .unwrap()
            .naive_utc();
        assert!(
            body.contains(&format!("DTSTART:{}Z", want.format("%Y%m%dT%H%M%S"))),
            "{body}"
        );
        writes[0].path.clone()
    };
    // The undo journal has a line for it.
    let journal = std::fs::read_to_string(d.state.join("undo.jsonl")).unwrap();
    assert!(journal.contains("\"kind\":\"calendar\""), "{journal}");
    // Undo deletes it, by the version FRIDAY wrote, and nothing else.
    let etag = f.st().objects[&path].etag.clone();
    let u = run::undo(&person(&d, &kc), None).await.unwrap();
    assert!(u.contains("removed again"), "{u}");
    {
        let st = f.st();
        let del: Vec<_> = st
            .requests
            .iter()
            .filter(|r| r.method == "DELETE")
            .collect();
        assert_eq!(del.len(), 1);
        assert_eq!(del[0].path, path);
        assert_eq!(del[0].headers.get("if-match"), Some(&etag));
        assert!(!st.objects.contains_key(&path));
        assert!(
            st.objects.contains_key(&format!("{CAL}keep-me.ics")),
            "somebody else's event is untouched"
        );
    }
    // The journal line is gone, and a second undo does nothing more.
    assert!(!std::fs::read_to_string(d.state.join("undo.jsonl"))
        .unwrap()
        .contains("calendar"));
    assert!(run::undo(&person(&d, &kc), None)
        .await
        .unwrap_err()
        .contains("no calendar change"));
    assert_eq!(f.st().count("DELETE"), 1);
    // And the password is in nothing FRIDAY wrote (records, journal, log).
    assert_eq!(tree_has(d.config.parent().unwrap(), PASS), None);
}

#[tokio::test]
async fn undo_leaves_an_event_alone_when_it_changed_since() {
    let (f, d, kc) = (start().await, Dirs::new(), MemKeychain::default());
    ready(&f, &d, &kc).await;
    run::add(
        &person(&d, &kc),
        "Gym",
        "2026-12-21 07:00",
        "45m",
        None,
        &confirm(&ALWAYS),
    )
    .await
    .unwrap();
    let path = f.st().writes()[0].path.clone();
    // Somebody edits it on another device.
    let edited = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:x\r\nDTSTART:20261221T070000Z\r\nSUMMARY:Gym (moved by me)\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
    f.st().put_object(&path, edited);
    let e = run::undo(&person(&d, &kc), None).await.unwrap_err();
    assert!(
        e.contains("Left as it is") && e.contains("changed on the server"),
        "{e}"
    );
    assert_eq!(
        f.st().objects[&path].body,
        edited,
        "their edit is still there"
    );
}

#[tokio::test]
async fn an_event_that_already_exists_is_never_overwritten_by_an_add() {
    let (f, d, kc) = (start().await, Dirs::new(), MemKeychain::default());
    ready(&f, &d, &kc).await;
    let dav = Dav::new(&f.url(), USER, PASS, None).unwrap();
    let (path, _) = seed(&f, "taken", "Mine", "");
    let url = format!("http://127.0.0.1:{}{path}", f.port);
    let e = dav
        .put_new(&url, &ics("taken", "Overwrite", &day(), ""))
        .await
        .unwrap_err();
    assert_eq!(e, caldav::CHANGED);
    assert!(f.st().objects[&path].body.contains("SUMMARY:Mine"));
}

#[tokio::test]
async fn declining_the_card_writes_nothing() {
    let (f, d, kc) = (start().await, Dirs::new(), MemKeychain::default());
    ready(&f, &d, &kc).await;
    let out = run::add(
        &person(&d, &kc),
        "Nope",
        "2026-12-22 10:00",
        "1h",
        None,
        &confirm(&NEVER),
    )
    .await
    .unwrap();
    assert!(out.contains("Not added"), "{out}");
    assert!(f.st().writes().is_empty());
    assert!(!d.state.join("undo.jsonl").exists());
}

#[tokio::test]
async fn nothing_is_asked_of_the_server_before_the_permission_is_there() {
    let (f, d, kc) = (start().await, Dirs::new(), MemKeychain::default());
    connect(&f, &person(&d, &kc)).await.unwrap();
    f.st().requests.clear();
    // No write grant.
    let e = run::add(
        &person(&d, &kc),
        "A",
        "2026-12-22 10:00",
        "1h",
        None,
        &confirm(&ALWAYS),
    )
    .await
    .unwrap_err();
    assert!(e.contains("not granted"), "{e}");
    // A grant, but the switch is off.
    run::grant(
        &person(&d, &kc),
        Cap::CalendarWrite,
        "Personal",
        None,
        false,
        None,
    )
    .await
    .unwrap();
    f.st().requests.clear();
    let e = run::add(
        &env(&d, &kc, Actor::Person, false),
        "A",
        "2026-12-22 10:00",
        "1h",
        None,
        &confirm(&ALWAYS),
    )
    .await
    .unwrap_err();
    assert!(e.contains("calendar-write is off"), "{e}");
    // An agent with a grant that does not say agents.
    let e = run::add(
        &env(&d, &kc, Actor::Agent, true),
        "A",
        "2026-12-22 10:00",
        "1h",
        None,
        &confirm(&ALWAYS),
    )
    .await
    .unwrap_err();
    assert!(e.contains("agents"), "{e}");
    assert!(
        f.st().requests.is_empty(),
        "no request was made for any of these"
    );
}

#[tokio::test]
async fn a_grant_that_expired_or_was_made_by_a_mission_counts_for_nothing() {
    let (f, d, kc) = (start().await, Dirs::new(), MemKeychain::default());
    connect(&f, &person(&d, &kc)).await.unwrap();
    let acct = "alice@example.com@127.0.0.1";
    let mk = |by: &str, expires: i64| caps::Grant {
        cap: "calendar.write".into(),
        by: by.into(),
        account: acct.into(),
        calendar: "Personal".into(),
        agents: true,
        created: 1,
        expires,
    };
    for g in [mk("mission-7", 0), mk("person", 5)] {
        caps::add_in(&d.config, g).unwrap();
        let e = run::add(
            &person(&d, &kc),
            "A",
            "2026-12-22 10:00",
            "1h",
            None,
            &confirm(&ALWAYS),
        )
        .await
        .unwrap_err();
        assert!(e.contains("not granted") || e.contains("granted"), "{e}");
        caps::clear_in(&d.config).unwrap();
    }
    // The invite capability cannot be granted, by hand-edit or by command.
    let g = caps::Grant {
        cap: "calendar.invite".into(),
        ..mk("person", 0)
    };
    assert!(caps::add_in(&d.config, g.clone()).is_err());
    std::fs::write(
        d.config.join(caps::FILE),
        serde_json::json!({"version": 1, "grants": [g]}).to_string(),
    )
    .unwrap();
    let grants = caps::load_in(&d.config).unwrap();
    let ctx = caps::Ctx {
        grants: &grants,
        now: now(),
        write_on: true,
        contacts_on: true,
        actor: Actor::Person,
        private_mode: false,
        account: acct,
        calendar: Some("Personal"),
    };
    assert!(!caps::decide(Cap::CalendarInvite, &ctx).is_allow());
    assert!(caps::list_in(&d.config, now()).contains("[ignored"));
    let e = run::cli(
        &person(&d, &kc),
        &["grant".into(), "invite".into(), "all".into()],
        &confirm(&NEVER),
        &|| String::new(),
    )
    .await
    .unwrap_err();
    assert!(e.contains("cannot be granted"));
}

#[tokio::test]
async fn an_agent_may_add_only_with_a_grant_that_says_so_and_never_in_private_mode() {
    let (f, d, kc) = (start().await, Dirs::new(), MemKeychain::default());
    connect(&f, &person(&d, &kc)).await.unwrap();
    run::grant(
        &person(&d, &kc),
        Cap::CalendarWrite,
        "Personal",
        Some(30),
        true,
        None,
    )
    .await
    .unwrap();
    f.st().requests.clear();
    let asked = Mutex::new(0);
    let ask = |_: &str, _: bool| {
        *asked.lock().unwrap() += 1;
        false
    };
    // The gate already asked (or did and told): the CLI does not ask again, and still writes an undo.
    let out = run::add(
        &env(&d, &kc, Actor::Agent, true),
        "Standup",
        "2026-12-23 09:00",
        "15m",
        None,
        &confirm(&ask),
    )
    .await
    .unwrap();
    assert!(out.contains("Added"), "{out}");
    assert_eq!(*asked.lock().unwrap(), 0);
    assert_eq!(f.st().count("PUT"), 1);
    assert!(std::fs::read_to_string(d.state.join("undo.jsonl"))
        .unwrap()
        .contains("calendar"));
    // Private mode: an agent gets nothing, the person still can.
    let private = Env {
        private_mode: true,
        ..env(&d, &kc, Actor::Agent, true)
    };
    let e = run::add(
        &private,
        "Standup 2",
        "2026-12-24 09:00",
        "15m",
        None,
        &confirm(&ALWAYS),
    )
    .await
    .unwrap_err();
    assert!(e.contains("private mode"), "{e}");
    assert_eq!(f.st().count("PUT"), 1);
}

// ---- moving ----

#[tokio::test]
async fn a_move_keeps_the_event_and_undo_puts_back_exactly_the_old_version() {
    let (f, d, kc) = (start().await, Dirs::new(), MemKeychain::default());
    ready(&f, &d, &kc).await;
    let (path, _) = seed(&f, "move-1", "Dentist", "DESCRIPTION:bring the form\r\n");
    let original = f.st().objects[&path].body.clone();
    let cards = Mutex::new(Vec::new());
    let ask = |c: &str, _: bool| {
        cards.lock().unwrap().push(c.to_string());
        true
    };
    let out = run::move_event(
        &person(&d, &kc),
        "move-1",
        "2026-12-30 14:30",
        &confirm(&ask),
    )
    .await
    .unwrap();
    assert!(out.contains("Moved \"Dentist\""), "{out}");
    let card = cards.lock().unwrap()[0].clone();
    assert!(
        card.contains("Dentist")
            && card.contains("From:")
            && card.contains("2026-12-30 14:30 to 15:30"),
        "{card}"
    );
    assert!(card.contains("nobody is notified"));
    let moved = f.st().objects[&path].body.clone();
    assert!(
        moved.contains("DTSTART:20261230T143000\r\n")
            && moved.contains("DTEND:20261230T153000\r\n"),
        "{moved}"
    );
    assert!(moved.contains("DESCRIPTION:bring the form") && moved.contains("UID:move-1"));
    {
        let st = f.st();
        let puts: Vec<_> = st.requests.iter().filter(|r| r.method == "PUT").collect();
        assert_eq!(puts.len(), 1);
        assert!(
            puts[0].headers.contains_key("if-match"),
            "a change is always conditional"
        );
        assert_eq!(caldav::inspect(&puts[0].body).attendees, 0);
    }
    let u = run::undo(&person(&d, &kc), None).await.unwrap();
    assert!(u.contains("back at its old time"), "{u}");
    assert_eq!(
        f.st().objects[&path].body,
        original,
        "the old version is back, byte for byte"
    );
    assert_eq!(f.st().count("DELETE"), 0, "undoing a move never deletes");
}

#[tokio::test]
async fn a_change_made_between_reading_and_writing_is_never_overwritten() {
    let (f, d, kc) = (start().await, Dirs::new(), MemKeychain::default());
    ready(&f, &d, &kc).await;
    let (path, _) = seed(&f, "race-1", "Dentist", "");
    let theirs = ics("race-1", "Dentist (edited elsewhere)", &day(), "");
    f.st().edit_after_get = Some((path.clone(), theirs.clone()));
    let e = run::move_event(
        &person(&d, &kc),
        "race-1",
        "2026-12-30 14:30",
        &confirm(&ALWAYS),
    )
    .await
    .unwrap_err();
    assert!(e.contains("changed on the server"), "{e}");
    assert_eq!(f.st().objects[&path].body, theirs, "the other edit stands");
    // And the old etag is no key: a direct conditional write with it is refused too.
    let dav = Dav::new(&f.url(), USER, PASS, None).unwrap();
    let url = format!("http://127.0.0.1:{}{path}", f.port);
    let e = dav
        .put_if_match(&url, &ics("race-1", "x", &day(), ""), "\"stale\"")
        .await
        .unwrap_err();
    assert_eq!(e, caldav::CHANGED);
}

#[tokio::test]
async fn events_with_guests_or_someone_elses_organizer_or_repeats_are_never_written() {
    let (f, d, kc) = (start().await, Dirs::new(), MemKeychain::default());
    ready(&f, &d, &kc).await;
    let cases = [
        (
            "g1",
            "ORGANIZER:mailto:boss@example.org\r\nATTENDEE:mailto:alice@example.com\r\n",
            "guests",
        ),
        ("g2", "ATTENDEE;CN=Sam:mailto:sam@example.com\r\n", "guests"),
        (
            "g3",
            "ORGANIZER:mailto:boss@example.org\r\n",
            "organised by someone else",
        ),
        ("g4", "RRULE:FREQ=WEEKLY\r\n", "repeats"),
        (
            "g5",
            "BEGIN:VALARM\r\nACTION:EMAIL\r\nATTENDEE:mailto:boss@example.org\r\nEND:VALARM\r\n",
            "guests",
        ),
    ];
    for (uid, extra, why) in cases {
        seed(&f, uid, "Not mine to move", extra);
        let e = run::move_event(&person(&d, &kc), uid, "2026-12-30 14:30", &confirm(&ALWAYS))
            .await
            .unwrap_err();
        assert!(e.contains(why), "{uid}: {e}");
    }
    assert!(
        f.st().writes().is_empty(),
        "nothing was written for any of them"
    );
    // The person's own address as organizer, and no guest, is theirs to move.
    seed(&f, "mine", "Mine", &format!("ORGANIZER:mailto:{USER}\r\n"));
    run::move_event(
        &person(&d, &kc),
        "mine",
        "2026-12-30 14:30",
        &confirm(&ALWAYS),
    )
    .await
    .unwrap();
    assert_eq!(f.st().count("PUT"), 1);
}

#[tokio::test]
async fn the_client_itself_never_puts_a_guest_or_an_invitation_method() {
    let (f, d, kc) = (start().await, Dirs::new(), MemKeychain::default());
    ready(&f, &d, &kc).await;
    let dav = Dav::new(&f.url(), USER, PASS, None).unwrap();
    let url = format!("http://127.0.0.1:{}{CAL}x.ics", f.port);
    for extra in [
        "ATTENDEE:mailto:boss@example.org\r\n",
        "attendee;CN=Boss:mailto:boss@example.org\r\n",
        "item1.ATTENDEE:mailto:boss@example.org\r\n",
    ] {
        let e = dav
            .put_new(&url, &ics("x", "Hi", &day(), extra))
            .await
            .unwrap_err();
        assert!(e.contains("never sends an invitation"), "{e}");
    }
    let method = ics("x", "Hi", &day(), "").replace("VERSION:2.0", "VERSION:2.0\r\nMETHOD:REQUEST");
    assert!(dav.put_new(&url, &method).await.is_err());
    assert!(dav.put_if_match(&url, &method, "\"e1\"").await.is_err());
    assert_eq!(f.st().count("PUT"), 0, "not one PUT reached the server");
}

#[tokio::test]
async fn a_move_without_a_version_tag_is_refused_rather_than_risked() {
    let (f, _d, _kc) = (start().await, Dirs::new(), MemKeychain::default());
    let dav = Dav::new(&f.url(), USER, PASS, None).unwrap();
    let url = format!("http://127.0.0.1:{}{CAL}y.ics", f.port);
    let e = dav
        .put_if_match(&url, &ics("y", "Hi", &day(), ""), "")
        .await
        .unwrap_err();
    assert!(e.contains("no version tag"), "{e}");
    assert!(dav.delete_if_match(&url, "").await.is_err());
    let puts = f.st().count("PUT");
    let deletes = f.st().count("DELETE");
    assert_eq!(puts + deletes, 0);
}

// ---- errors never hold the password ----

#[tokio::test]
async fn errors_never_hold_the_password() {
    let d = Dirs::new();
    // A server that is not there.
    let closed = {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        l.local_addr().unwrap().port()
    };
    let dav = Dav::new(&format!("http://127.0.0.1:{closed}/dav/"), USER, PASS, None).unwrap();
    let e = dav.discover().await.unwrap_err();
    assert!(!e.contains(PASS), "{e}");
    // A server that answers 500 and 401, a body that is not XML, and a refused login.
    let f = start().await;
    let dav = Dav::new(&f.url(), USER, "another-fake-pass", None).unwrap();
    let e = dav.discover().await.unwrap_err();
    assert!(
        e.contains("refused the login") && !e.contains("another-fake-pass"),
        "{e}"
    );
    let msg = caldav::multistatus("not xml at all <<<").unwrap_err();
    assert!(!msg.contains(PASS));
    let _ = d;
}

// ---- the command line words ----

#[tokio::test]
async fn the_command_line_takes_exactly_what_it_documents() {
    let (f, d, kc) = (start().await, Dirs::new(), MemKeychain::default());
    ready(&f, &d, &kc).await;
    let w = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    let e = person(&d, &kc);
    for bad in [
        w(&["add", "t", "2026-12-22 10:00"]),
        w(&[
            "add",
            "t",
            "2026-12-22 10:00",
            "1h",
            "--attendee",
            "x@example.org",
        ]),
        w(&["add", "t", "2026-12-22 10:00", "1h", "--calendar"]),
        w(&["move", "uid"]),
        w(&["list", "nextyear"]),
        w(&["frobnicate"]),
        w(&[]),
    ] {
        assert!(
            run::cli(&e, &bad, &confirm(&ALWAYS), &|| String::new())
                .await
                .is_err(),
            "{bad:?}"
        );
    }
    assert!(f.st().writes().is_empty());
    let ok = run::cli(
        &e,
        &w(&[
            "add",
            "Cli event",
            "2026-12-22 10:00",
            "90",
            "--calendar",
            "personal",
            "--yes",
        ]),
        &confirm(&NEVER),
        &|| String::new(),
    )
    .await;
    // `--yes` is not the person's answer here: the closure decides, and it says no.
    assert!(ok.unwrap().contains("Not added"));
    let ok = run::cli(
        &e,
        &w(&[
            "add",
            "Cli event",
            "2026-12-22 10:00",
            "90",
            "--calendar",
            "personal",
        ]),
        &confirm(&ALWAYS),
        &|| String::new(),
    )
    .await
    .unwrap();
    assert!(ok.contains("Added"));
    assert_eq!(run::parse_duration("1h30m").unwrap().num_minutes(), 90);
    assert!(
        run::parse_duration("0").is_err()
            && run::parse_duration("2x").is_err()
            && run::parse_duration("").is_err()
    );
    let today = chrono::NaiveDate::from_ymd_opt(2026, 12, 9).unwrap();
    assert_eq!(
        run::parse_start("tomorrow 15:00", today)
            .unwrap()
            .to_string(),
        "2026-12-10 15:00:00"
    );
    assert!(run::parse_start("next week", today).is_err());
}

#[tokio::test]
async fn a_title_longer_than_a_title_or_empty_is_refused_before_any_request() {
    let (f, d, kc) = (start().await, Dirs::new(), MemKeychain::default());
    ready(&f, &d, &kc).await;
    for t in ["", "   ", &"x".repeat(201)] {
        assert!(run::add(
            &person(&d, &kc),
            t,
            "2026-12-22 10:00",
            "1h",
            None,
            &confirm(&ALWAYS)
        )
        .await
        .is_err());
    }
    assert!(f.st().requests.is_empty());
}

#[tokio::test]
async fn every_calendar_request_is_a_line_in_friday_sent_without_a_title_or_a_name() {
    let (f, d, kc) = (start().await, Dirs::new(), MemKeychain::default());
    ready(&f, &d, &kc).await;
    seed(&f, "own-1", "Dentist-FAKE-TITLE", "");
    run::list(&person(&d, &kc), Range::Today).await.unwrap();
    run::add(
        &person(&d, &kc),
        "Lunch-FAKE-TITLE",
        "2026-12-20 12:00",
        "1h",
        None,
        &confirm(&ALWAYS),
    )
    .await
    .unwrap();
    let file = d.state.join("egress.jsonl");
    let log = std::fs::read_to_string(&file).unwrap();
    let lines: Vec<serde_json::Value> = log
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    let has = |kind: &str, switch: &str| {
        lines.iter().any(|v| {
            v["flow"] == "calendar"
                && v["provider"] == "caldav"
                && v["kinds"][0] == kind
                && v["switch"] == switch
                && v["host"] == "127.0.0.1"
                && v["outcome"] == "ok"
                && v["response_bytes"].is_u64()
        })
    };
    assert!(has("read", "setup command"), "connecting: {log}");
    assert!(has("read", "calendar grant"), "listing: {log}");
    assert!(has("write", "calendar-write"), "adding: {log}");
    for never in [
        "Dentist-FAKE-TITLE",
        "Lunch-FAKE-TITLE",
        "Personal",
        "personal",
        "alice",
        PASS,
        USER,
    ] {
        assert!(!log.contains(never), "{never} is in the egress log");
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            std::fs::metadata(&file).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
    // Refused before any request: nothing is sent, so nothing is logged.
    caps::clear_in(&d.config).unwrap();
    let n = lines.len();
    run::list(&person(&d, &kc), Range::Week).await.unwrap();
    assert_eq!(
        std::fs::read_to_string(&file).unwrap().lines().count(),
        n,
        "a refused read was logged"
    );
}
