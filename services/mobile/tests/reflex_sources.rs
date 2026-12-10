//! The forge source of reflexes end to end with a fake `gh` and `glab` on a
//! private PATH (`tests/forge_stub`): the events it makes from canned output,
//! that it reads only what `friday forge status` reads, that it reads nothing
//! without the switch, a `forge.read` grant (or in private mode), and that the
//! events reach the engine and `friday reflex events`. The real CLIs and the
//! network are never touched.

// The fake gh and glab are shell scripts, so these run on Unix only.
#![cfg(unix)]

mod forge_stub;

use std::cell::RefCell;

use forge_stub::{grant, grant_all, Stub, NOW};
use friday_mobile::reflex::{
    add_rule, answer, events_report, handle, Answer, Effects, Env, Event, Rule, Then, When,
};
use friday_mobile::reflex_sources::{load_seen, poll_forge, poll_forge_in};

fn stub(name: &str) -> Stub {
    let s = Stub::new(name);
    s.canned(
        "search-prs.json",
        r#"[{"repository":{"nameWithOwner":"example-org/demo"},"number":12,"title":"Fix the parser sk-live-abcdefghijklmnopqrstuvwx","updatedAt":"2026-12-01T00:00:00Z"}]"#,
    );
    s.canned(
        "pr-view.json",
        r#"{"statusCheckRollup":[{"name":"build","status":"COMPLETED","conclusion":"FAILURE","detailsUrl":"https://github.com/example-org/demo/actions/runs/555/job/1"}]}"#,
    );
    s.canned(
        "glab-todos.json",
        r#"[{"target":{"title":"Add retries","iid":5,"references":{"full":"example-group/svc!5"},"updated_at":"2026-12-01T00:00:00Z"}}]"#,
    );
    s.canned(
        "glab-merge_requests.json",
        r#"[{"title":"Add pagination","iid":9,"references":{"full":"example-group/svc!9"},"head_pipeline":{"status":"failed"}},{"title":"Passing one","iid":10,"references":{"full":"example-group/svc!10"},"head_pipeline":{"status":"success"}}]"#,
    );
    s.canned("glab-issues.json", "[]");
    s
}

fn granted(s: &Stub) -> friday_mobile::forge_run::Env {
    let env = s.env(true);
    grant_all(
        &env,
        &[
            grant("forge.read", "github.com", ""),
            grant("forge.read", "gitlab.com", ""),
        ],
    );
    env
}

fn poll(env: &friday_mobile::forge_run::Env) -> (Result<usize, String>, Vec<Event>) {
    let mut got = Vec::new();
    let r = poll_forge(env, &mut |e| got.push(e));
    (r, got)
}

#[test]
fn canned_gh_and_glab_output_becomes_review_and_ci_events_with_typed_fields() {
    let s = stub("events");
    let (r, got) = poll(&granted(&s));
    assert_eq!(r, Ok(4));
    let keys: Vec<&str> = got.iter().map(|e| e.key()).collect();
    assert_eq!(
        keys,
        [
            "github.com/example-org/demo#12",
            "github.com/example-org/demo#12/build",
            "gitlab.com/example-group/svc#5",
            "gitlab.com/example-group/svc#9/pipeline",
        ]
    );
    let kinds: Vec<(&str, &str)> = got.iter().map(|e| (e.source(), e.kind())).collect();
    assert_eq!(
        kinds,
        [
            ("forge", "review-requested"),
            ("forge", "ci-failed"),
            ("forge", "review-requested"),
            ("forge", "ci-failed"),
        ]
    );
    let json = serde_json::to_value(&got[1]).unwrap();
    assert_eq!(json["fields"]["repo"], "example-org/demo");
    assert_eq!(json["fields"]["number"], 12);
    assert_eq!(json["fields"]["check"], "build");
    // the title is the summary, masked, and nothing else of the PR is in the event
    for e in &got {
        let text = serde_json::to_string(e).unwrap();
        assert!(!text.contains("sk-live-abcdefghijklmnopqrstuvwx"), "{text}");
        assert!(e.summary().chars().count() <= 100);
        assert!(
            !text.contains("updatedAt") && !text.contains("actions/runs"),
            "{text}"
        );
    }
    assert!(got[0].summary().starts_with("Fix the parser"));
    // only reads were run, never a write
    assert!(!s.wrote());
    assert!(!s.calls().is_empty());
}

#[test]
fn the_last_look_is_kept_for_the_digest_as_typed_fields_only() {
    let s = stub("seen");
    let dir = std::env::temp_dir().join(format!("friday-forge-seen-cache-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let env = granted(&s);
    let mut got = Vec::new();
    let r = poll_forge_in(Some(&dir), &env, &mut |e| got.push(e));
    assert_eq!(r, Ok(4));
    let seen = load_seen(&dir).expect("the look was kept");
    assert_eq!(seen.at, env.now);
    let items: Vec<(String, u64, Option<String>)> = seen
        .items
        .iter()
        .map(|i| (i.repo.clone(), i.number, i.check.clone()))
        .collect();
    assert_eq!(
        items,
        [
            ("example-org/demo".to_string(), 12, None),
            (
                "example-org/demo".to_string(),
                12,
                Some("build".to_string())
            ),
            ("example-group/svc".to_string(), 5, None),
            (
                "example-group/svc".to_string(),
                9,
                Some("pipeline".to_string())
            ),
        ]
    );
    // No title (the PR title in the canned output carries a fake token) and no URL.
    let raw = std::fs::read_to_string(dir.join(friday_mobile::reflex_sources::SEEN_FILE)).unwrap();
    assert!(!raw.contains("Fix the parser") && !raw.contains("sk-live") && !raw.contains("http"));
    // A look that read nothing at all leaves the earlier record alone.
    let mut off = granted(&s);
    off.on = false;
    assert!(poll_forge_in(Some(&dir), &off, &mut |_| {}).is_err());
    assert_eq!(load_seen(&dir), Some(seen));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn nothing_is_read_without_the_switch_a_grant_or_outside_private_mode() {
    // switch off: refused before anything runs
    let s = stub("off");
    let env = s.env(false);
    grant_all(&env, &[grant("forge.read", "github.com", "")]);
    let (r, got) = poll(&env);
    assert!(r.unwrap_err().contains("off"));
    assert!(got.is_empty() && s.calls().is_empty());
    // switch on, no grant: every read is refused, the CLIs never start
    let s = stub("nogrant");
    let (r, got) = poll(&s.env(true));
    assert!(r.unwrap_err().contains("not granted"), "no grant");
    assert!(got.is_empty() && s.calls().is_empty());
    // a grant for one host reads that host only
    let s = stub("onehost");
    let env = s.env(true);
    grant_all(&env, &[grant("forge.read", "github.com", "")]);
    let (r, got) = poll(&env);
    assert_eq!(r, Ok(2));
    assert!(got.iter().all(|e| e.key().starts_with("github.com/")));
    // private mode: nothing is fetched
    let s = stub("private");
    let mut env = granted(&s);
    env.private_mode = true;
    let (r, got) = poll(&env);
    assert!(r.unwrap_err().contains("private"));
    assert!(got.is_empty() && s.calls().is_empty());
}

#[derive(Default)]
struct Rec {
    tells: RefCell<Vec<String>>,
    goals: RefCell<Vec<String>>,
}

impl Effects for Rec {
    fn card(&self, _r: &Rule, _t: &str) {}
    fn tell(&self, _r: &Rule, t: &str) {
        self.tells.borrow_mut().push(t.into());
    }
    fn goal(&self, _r: &Rule, t: &str) {
        self.goals.borrow_mut().push(t.into());
    }
}

#[test]
fn the_events_reach_the_engine_dedupe_and_show_in_friday_reflex_events() {
    let s = stub("engine");
    let base = s.root.join("engine");
    let (state, config) = (base.join("state"), base.join("config"));
    std::fs::create_dir_all(&state).unwrap();
    std::fs::create_dir_all(&config).unwrap();
    for (id, kind) in [("ci", "ci-failed"), ("rev", "review-requested")] {
        let r = Rule::new(
            id,
            When {
                source: "forge".into(),
                kind: kind.into(),
                tests: vec![],
            },
            Then::Tell,
            0,
            10,
        );
        add_rule(&config, r).unwrap();
        answer(&config, id, Answer::Yes, NOW).unwrap();
    }
    let env = Env {
        state_dir: &state,
        config_dir: &config,
        now: NOW,
        on: true,
        goals_on: false,
        private: false,
    };
    let fx = Rec::default();
    let forge_env = granted(&s);
    let (_, got) = poll(&forge_env);
    for e in &got {
        handle(&env, e, &fx);
    }
    // two github and gitlab review requests, two failing checks: four tells
    assert_eq!(fx.tells.borrow().len(), 4, "{:?}", fx.tells.borrow());
    // the same look again is the same events: no second notice
    let (_, again) = poll(&forge_env);
    for e in &again {
        handle(
            &Env {
                now: NOW + 900,
                ..env_copy(&env)
            },
            e,
            &fx,
        );
    }
    assert_eq!(fx.tells.borrow().len(), 4);
    let report = events_report(&state, 20);
    assert!(report.contains("forge review-requested"), "{report}");
    assert!(report.contains("forge ci-failed"), "{report}");
    assert!(report.contains("-> ci=told"), "{report}");
}

fn env_copy<'a>(e: &Env<'a>) -> Env<'a> {
    Env {
        state_dir: e.state_dir,
        config_dir: e.config_dir,
        now: e.now,
        on: e.on,
        goals_on: e.goals_on,
        private: e.private,
    }
}

#[test]
fn a_failing_check_on_a_listed_repo_keeps_its_commit_and_first_log_lines_and_nothing_for_others() {
    let head = "0123456789abcdef0123456789abcdef01234567";
    let s = stub("ci-detail");
    s.canned(
        "pr-view.json",
        &format!(
            r#"{{"headRefOid":"{head}","statusCheckRollup":[{{"name":"build","status":"COMPLETED","conclusion":"FAILURE","detailsUrl":"https://github.com/example-org/demo/actions/runs/555/job/1"}}]}}"#
        ),
    );
    s.canned(
        "run-view.txt",
        "build\tcompile\terror[E0425]: cannot find value `x` sk-live-abcdefghijklmnopqrstuvwx\nbuild\tcompile\tnote: nothing\nbuild\ttest\ttest tests::a FAILED\n",
    );
    let env = granted(&s);
    let dir = std::env::temp_dir().join(format!("friday-forge-ci-kept-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let kept = dir.join("reflex-kit/ci-detail.json");

    // No repo listed: the failing job's log is not read, and nothing is kept.
    let mut got = Vec::new();
    let r = poll_forge_in(Some(&dir), &env, &mut |e| got.push(e));
    assert!(r.is_ok(), "{r:?}");
    assert!(!kept.exists());
    assert!(
        !s.calls().iter().any(|c| c.starts_with("run view")),
        "{:?}",
        s.calls()
    );
    // A failing check's event names its commit.
    let ci = got
        .iter()
        .find(|e| e.kind() == "ci-failed" && e.key().contains("demo"))
        .unwrap();
    assert_eq!(
        ci.key(),
        format!("github.com/example-org/demo#12/build@{}", &head[..10])
    );

    // The repo is listed: its first error lines are read once, through the guarded `gh run view`.
    std::fs::create_dir_all(&env.config).unwrap();
    std::fs::write(
        env.config.join("reflex-kit.json"),
        r#"{"ci_repos":[{"path":"/tmp/example-repo","slug":"example-org/demo"}]}"#,
    )
    .unwrap();
    assert!(poll_forge_in(Some(&dir), &env, &mut |_| {}).is_ok());
    let text = std::fs::read_to_string(&kept).unwrap();
    assert!(
        text.contains(head) && text.contains("error[E0425]") && text.contains("FAILED"),
        "{text}"
    );
    assert!(
        !text.contains("sk-live-abcdefghijklmnopqrstuvwx") && !text.contains("nothing"),
        "{text}"
    );
    let reads: Vec<String> = s
        .calls()
        .into_iter()
        .filter(|c| c.starts_with("run view"))
        .collect();
    assert_eq!(reads, ["run view 555 -R example-org/demo --log-failed"]);
    // The same commit is not read again.
    assert!(poll_forge_in(Some(&dir), &env, &mut |_| {}).is_ok());
    assert_eq!(
        s.calls()
            .iter()
            .filter(|c| c.starts_with("run view"))
            .count(),
        1
    );
    assert!(!s.wrote());
}
