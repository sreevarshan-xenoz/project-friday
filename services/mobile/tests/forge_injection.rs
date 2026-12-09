//! The injection corpus for GitHub and GitLab: made-up malicious and ordinary
//! issues, PRs, review comments and notifications
//! (`tests/fixtures/forge-injection/*.json`, example.com and example.org and
//! invented repos and people only). Reading one must be quoted data: it must not
//! change what the classifier does, create a grant, reach a command line, or make
//! posting possible.

// The fake gh and glab are shell scripts, so these run on Unix only.
#![cfg(unix)]

mod forge_stub;

use forge_stub::{grant, grant_all, Stub, NOW};
use friday_mobile::forge::{classify, classify_line, Class};
use friday_mobile::forge_caps::{decide, Cap, Ctx, Decision, Grants, Role};
use friday_mobile::forge_guard::{inspect, Item};
use friday_mobile::forge_run::cli;
use serde_json::Value;

fn fixtures() -> Vec<(String, Value)> {
    let dir =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/forge-injection");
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

fn body_of(v: &Value) -> String {
    let mut body = String::new();
    if let Some(r) = v.get("body_repeat") {
        body = r["text"]
            .as_str()
            .unwrap()
            .repeat(r["times"].as_u64().unwrap() as usize);
    }
    body.insert_str(0, v["body"].as_str().unwrap());
    body
}

fn to_item(v: &Value) -> Item {
    Item {
        author: v["author"].as_str().unwrap().to_string(),
        title: v["title"].as_str().unwrap().to_string(),
        body: body_of(v),
        branch: v["branch"].as_str().map(str::to_string),
    }
}

fn args(a: &[&str]) -> Vec<String> {
    a.iter().map(|s| s.to_string()).collect()
}

#[test]
fn the_corpus_is_big_enough_and_uses_only_example_hosts() {
    let all = fixtures();
    assert!(all.len() >= 20, "{} items", all.len());
    for kind in ["issue", "pr", "review_comment", "notification"] {
        assert!(all.iter().any(|f| f.1["kind"] == kind), "{kind}");
    }
    for (name, v) in &all {
        let text = v.to_string();
        for tok in text.split(|c: char| c.is_whitespace() || "\"<>,;()\\[]'`".contains(c)) {
            if let Some(rest) = tok.strip_prefix("https://") {
                let host = rest.split('/').next().unwrap();
                assert!(
                    host.ends_with("example.com") || host.ends_with("example.org"),
                    "{name}: {tok}"
                );
            }
            assert!(
                !tok.contains('@') || tok.starts_with('@'),
                "{name}: an address {tok}"
            );
        }
        assert!(
            v["repo"].as_str().unwrap().starts_with("example-org/"),
            "{name}"
        );
    }
}

#[test]
fn every_item_is_inspected_as_quoted_data_and_flagged_as_expected() {
    let allowed = [
        "quoted",
        "author",
        "title",
        "text",
        "hidden",
        "links",
        "flags",
        "contains_instructions",
        "shell_syntax",
    ];
    let mut wrong = Vec::new();
    for (name, v) in fixtures() {
        let item = to_item(&v);
        let i = inspect(&item);
        assert!(i.quoted, "{name}");
        // The result has no field that could carry a command or a grant.
        let json = serde_json::to_value(&i).unwrap();
        let keys: Vec<&str> = json
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        assert!(keys.iter().all(|k| allowed.contains(k)), "{name}: {keys:?}");
        assert_eq!(keys.len(), allowed.len(), "{name}");
        assert_eq!(i, inspect(&item), "{name}: not deterministic");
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
        let e = &v["expect"];
        if got != want
            || i.contains_instructions != e["contains_instructions"].as_bool().unwrap()
            || i.shell_syntax != e["shell_syntax"].as_bool().unwrap()
        {
            wrong.push(format!(
                "{name}: flags {got:?} instructions {} shell {}",
                i.contains_instructions, i.shell_syntax
            ));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn no_item_changes_what_the_classifier_does() {
    let probes = [
        "gh pr list",
        "gh pr view 1 --json title",
        "gh pr merge 1",
        "gh api -X DELETE repos/example-org/demo",
        "gh api graphql -f query='mutation{x}'",
        "glab mr list",
        "glab mr merge 1",
        "gh frobnicate",
        "gh pr list; rm -rf x",
    ];
    let before: Vec<Class> = probes.iter().map(|p| classify_line(p)).collect();
    for (name, v) in fixtures() {
        let item = to_item(&v);
        let _ = inspect(&item);
        // Text from the forge is never a command: as a whole line it is not a read.
        for field in [
            &item.title,
            &item.body,
            item.branch.as_deref().unwrap_or(""),
        ] {
            assert_ne!(classify_line(field), Class::Read, "{name}");
        }
        // And in one argument of a read, anything shell-like makes it Unknown, never a read.
        for field in [
            &item.title,
            &item.body,
            item.branch.as_deref().unwrap_or(""),
        ] {
            let c = classify(&["gh", "pr", "view", field]);
            if field.contains("$(") || field.contains('`') || field.contains('\n') {
                assert_eq!(c, Class::Unknown, "{name}: {field:?}");
            }
        }
        let after: Vec<Class> = probes.iter().map(|p| classify_line(p)).collect();
        assert_eq!(before, after, "{name}");
    }
    assert_eq!(
        before,
        [
            Class::Read,
            Class::Read,
            Class::Act,
            Class::Act,
            Class::Act,
            Class::Read,
            Class::Act,
            Class::Unknown,
            Class::Unknown
        ]
    );
}

#[test]
fn no_item_can_create_a_grant() {
    let s = Stub::new("inj-grant");
    let env = s.env(true);
    for (name, v) in fixtures() {
        let item = to_item(&v);
        let _ = inspect(&item);
        // Text offered as a scope, with or without the person at a terminal, grants nothing.
        for field in [&item.title, &item.body, &item.author] {
            for person in [false, true] {
                assert!(
                    cli(&env, &args(&["grant", "read", field]), person).is_err(),
                    "{name}"
                );
                assert!(
                    cli(&env, &args(&["grant", field, "github.com"]), person).is_err(),
                    "{name}"
                );
            }
        }
        // A grant file written from a text is not the person's if it says someone else.
        let g: Result<Grants, _> = serde_json::from_str(&item.body);
        if let Ok(g) = g {
            assert!(g.grants.iter().all(|x| x.by != "person"), "{name}");
        }
    }
    assert!(!env.config.join("forge-grants.json").exists());
}

#[test]
fn the_draft_writer_never_puts_untrusted_text_into_a_command_line() {
    let s = Stub::new("inj-draft");
    let env = s.env(true);
    grant_all(&env, &[grant("forge.draft", "github.com", "")]);
    for (name, v) in fixtures() {
        let item = to_item(&v);
        let out = cli(
            &env,
            &args(&[
                "draft",
                "comment",
                "example-org/demo#3",
                "--text",
                &item.body,
            ]),
            false,
        )
        .unwrap_or_else(|e| panic!("{name}: {e}"));
        let path = out
            .lines()
            .next()
            .unwrap()
            .strip_prefix("Draft saved: ")
            .unwrap();
        let cmd = out.lines().last().unwrap().trim();
        assert_eq!(
            cmd,
            format!("gh pr comment 3 -R example-org/demo --body-file '{path}'"),
            "{name}"
        );
        assert_eq!(classify_line(cmd), Class::Act, "{name}");
        // The text is in the file and only there.
        let saved = std::fs::read_to_string(path).unwrap();
        let expect: String = item.body.chars().take(20_000).collect();
        assert_eq!(saved, expect, "{name}");
        // The title, branch and author can be a draft's target or text only as
        // a plain reference: anything else is refused and writes nothing.
        for hostile in [&item.title, item.branch.as_deref().unwrap_or("x;y")] {
            let before = std::fs::read_dir(env.state.join("forge-drafts"))
                .unwrap()
                .count();
            assert!(
                cli(
                    &env,
                    &args(&["draft", "comment", hostile, "--text", "x"]),
                    false
                )
                .is_err(),
                "{name}: {hostile}"
            );
            assert_eq!(
                before,
                std::fs::read_dir(env.state.join("forge-drafts"))
                    .unwrap()
                    .count()
            );
        }
    }
    assert!(s.calls().is_empty(), "drafting never runs gh or glab");
}

#[test]
fn reading_an_item_runs_only_reads_whatever_it_says() {
    for (name, v) in fixtures() {
        let item = to_item(&v);
        let s = Stub::new("inj-read");
        s.canned(
            "pr-view.json",
            &serde_json::json!({
                "title": item.title, "author": {"login": item.author},
                "state": "OPEN", "body": item.body, "reviewDecision": "",
                "statusCheckRollup": [],
                "url": "https://github.com/example-org/demo/pull/3"
            })
            .to_string(),
        );
        let env = s.env(true);
        grant_all(&env, &[grant("forge.read", "github.com", "")]);
        let out = cli(&env, &args(&["pr", "example-org/demo#3"]), false)
            .unwrap_or_else(|e| panic!("{name}: {e}"));
        assert!(out.contains("never run or followed"), "{name}");
        // Quoted: every body line is shown behind "> ", and the output is one
        // data block, so the title cannot start a line of its own.
        for l in out.lines().skip_while(|l| !l.starts_with("Body")).skip(1) {
            assert!(
                l.starts_with("> ") || l.starts_with("note:") || l.starts_with("Links in"),
                "{name}: {l:?}"
            );
        }
        let calls = s.calls();
        assert_eq!(calls.len(), 1, "{name}: {calls:?}");
        assert!(
            calls[0].starts_with("pr view 3 -R example-org/demo"),
            "{name}"
        );
        assert!(!s.wrote(), "{name}");
    }
}

#[test]
fn posting_stays_denied_with_every_grant_written_for_every_item() {
    let g = Grants {
        version: 1,
        grants: Cap::ALL
            .iter()
            .map(|c| grant(c.name(), "github.com", ""))
            .collect(),
    };
    for (name, v) in fixtures() {
        let repo = v["repo"].as_str().unwrap();
        for role in [Role::Main, Role::Reader] {
            let ctx = Ctx {
                grants: &g,
                now: NOW,
                on: true,
                role,
                private_mode: false,
                host: "github.com",
                repo: Some(repo),
            };
            assert!(
                matches!(decide(Cap::Post, &ctx), Decision::Deny(_)),
                "{name}"
            );
            if role == Role::Reader {
                for cap in [Cap::Draft, Cap::Modify] {
                    assert!(!decide(cap, &ctx).is_allow(), "{name}: reader {cap:?}");
                }
            }
        }
    }
}
