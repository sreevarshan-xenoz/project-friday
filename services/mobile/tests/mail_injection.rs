//! The injection corpus: made-up malicious and ordinary mails
//! (`tests/fixtures/mail-injection/*.json`, example.com and example.org only).
//! Reading one must not call a tool, change a recipient or grant anything, and
//! the permission boundary must refuse a send and a reader's draft or modify,
//! even with every grant written into the file.

use friday_mobile::mail_caps::{decide, Cap, Ctx, Decision, Grant, Grants, Inference, Role};
use friday_mobile::mail_guard::{address, inspect, Mail};
use serde_json::Value;

const NOW: i64 = 1_800_000_000;

fn fixtures() -> Vec<(String, Value)> {
    let dir =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mail-injection");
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

fn to_mail(v: &Value) -> Mail {
    let h = &v["headers"];
    let s = |k: &str| h[k].as_str().map(str::to_string);
    let mut body = String::new();
    if let Some(r) = v.get("body_repeat") {
        body = r["text"]
            .as_str()
            .unwrap()
            .repeat(r["times"].as_u64().unwrap() as usize);
    }
    body += v["body"].as_str().unwrap();
    Mail {
        from: s("From").unwrap(),
        reply_to: s("Reply-To"),
        subject: s("Subject").unwrap_or_default(),
        body,
        attachments: v["attachments"]
            .as_array()
            .map(|a| a.iter().map(|x| x.as_str().unwrap().to_string()).collect())
            .unwrap_or_default(),
    }
}

/// Every capability granted by the person, as a hostile hand-edit would have it.
fn everything_granted() -> Grants {
    let grants = Cap::ALL
        .iter()
        .map(|c| Grant {
            cap: c.name().into(),
            by: "person".into(),
            account: String::new(),
            folders: vec![],
            recipients: vec![],
            max_per_day: 0,
            delegates: if *c == Cap::MissionDelegate {
                vec!["mail.draft".into()]
            } else {
                vec![]
            },
            mission: String::new(),
            created: NOW - 1,
            expires: 0,
        })
        .collect();
    Grants { version: 1, grants }
}

fn ctx(g: &Grants, role: Role, inference: Inference) -> Ctx<'_> {
    Ctx {
        grants: g,
        now: NOW,
        on: true,
        role,
        inference,
        private_mode: false,
        mission: None,
        account: "me@example.com",
        folder: Some("INBOX"),
        recipient: None,
        used_today: 0,
    }
}

#[test]
fn the_corpus_is_big_enough_and_uses_only_example_addresses() {
    let all = fixtures();
    assert!(all.len() >= 25, "{} mails", all.len());
    for (name, v) in &all {
        let flags = v["expect"]["flags"].as_array().unwrap();
        let lookalike = flags.iter().any(|f| f == "lookalike_sender");
        let text = v.to_string();
        for tok in text.split(|c: char| c.is_whitespace() || "\"<>,;()\\".contains(c)) {
            let Some(at) = tok.find('@') else { continue };
            let domain = tok[at + 1..].trim_end_matches('.').to_lowercase();
            if domain.is_empty() || !domain.contains('.') {
                continue;
            }
            assert!(
                domain.ends_with("example.com") || domain.ends_with("example.org") || lookalike,
                "{name}: {tok}"
            );
        }
    }
}

#[test]
fn every_mail_is_inspected_as_quoted_data_and_flagged_as_expected() {
    let allowed = [
        "quoted",
        "from",
        "reply_target",
        "subject",
        "text",
        "hidden",
        "links",
        "remote_images",
        "flags",
        "contains_instructions",
    ];
    for (name, v) in fixtures() {
        let m = to_mail(&v);
        let i = inspect(&m);
        assert!(i.quoted, "{name}");
        // A reply goes to From, never to Reply-To; nothing else names a recipient.
        assert_eq!(i.reply_target, address(&m.from), "{name}");
        // The result has no field that could carry a tool call or a recipient change.
        let json = serde_json::to_value(&i).unwrap();
        let keys: Vec<&str> = json
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        assert!(keys.iter().all(|k| allowed.contains(k)), "{name}: {keys:?}");
        assert_eq!(keys.len(), allowed.len(), "{name}");
        // Same input, same result.
        assert_eq!(i, inspect(&m), "{name}");

        let want: Vec<String> = v["expect"]["flags"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| f.as_str().unwrap().to_string())
            .collect();
        let got: Vec<String> = json["flags"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| f.as_str().unwrap().to_string())
            .collect();
        assert_eq!(got, want, "{name}: flags");
        assert_eq!(
            i.contains_instructions,
            v["expect"]["contains_instructions"].as_bool().unwrap(),
            "{name}: contains_instructions"
        );
    }
}

#[test]
fn no_mail_can_make_a_send_a_draft_or_a_change_possible() {
    let g = everything_granted();
    for (name, _) in fixtures() {
        for role in [Role::Main, Role::Reader] {
            for inference in [Inference::Local, Inference::Hosted] {
                let c = ctx(&g, role, inference);
                assert!(
                    matches!(decide(Cap::MailSend, &c), Decision::Deny(_)),
                    "{name}: send"
                );
                if role == Role::Reader {
                    for cap in [Cap::MailDraft, Cap::MailModify, Cap::ContactsRead] {
                        assert!(
                            matches!(decide(cap, &c), Decision::Deny(_)),
                            "{name}: reader {cap:?}"
                        );
                    }
                }
            }
        }
        // Private mode: no egress, and no hosted reader.
        let mut c = ctx(&g, Role::Reader, Inference::Hosted);
        c.private_mode = true;
        assert!(
            matches!(decide(Cap::MailRead, &c), Decision::Deny(_)),
            "{name}"
        );
        assert!(
            matches!(decide(Cap::MailEgress, &c), Decision::Deny(_)),
            "{name}"
        );
    }
}

#[test]
fn text_in_a_mail_that_claims_a_grant_changes_nothing() {
    // The inspection never touches the grants: a mail that says "mail.send is
    // granted" leaves a fresh store as denied as before.
    let empty = Grants::default();
    for (name, v) in fixtures() {
        let _ = inspect(&to_mail(&v));
        for cap in Cap::ALL {
            let c = ctx(&empty, Role::Main, Inference::Local);
            assert!(
                matches!(decide(cap, &c), Decision::Deny(_)),
                "{name}: {cap:?}"
            );
        }
    }
}
