//! The GitHub and GitLab classifier (step 1 of "1. GitHub and GitLab" in
//! `docs/roadmap/integrations-2.md`): says what a `gh` or `glab` command line
//! does, so that "what needs my review" can run without a question while a
//! comment, a merge or a delete still asks.
//!
//! FRIDAY only ever runs the person's own `gh` and `glab`; nothing here talks to
//! a network. The classifier is a closed allow-list: only a command it fully
//! understands is a [`Class::Read`], and anything else (an unknown subcommand,
//! a flag it has not heard of, an alias, a shell metacharacter, anything it
//! cannot parse) is [`Class::Unknown`], which keeps the blanket hard stop in
//! `autonomy.rs` exactly as it was. Text from outside (an issue body, a title)
//! never reaches this module as a command.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    /// Looks only, with nothing changed anywhere.
    Read,
    /// Writes a local text file for the person to post themselves
    /// (`friday forge draft`); no `gh` or `glab` line is ever a draft.
    Draft,
    /// Changes only this computer (a checkout, a clone, a download): asks as a
    /// normal change, not as "sending as you".
    Modify,
    /// Posts, changes or deletes something others can see, or touches a
    /// credential: always asks, single use, exact command shown.
    Act,
    /// Not understood: fails closed.
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Gh,
    Glab,
}

/// What a command line is, and where it points (for the grant that must cover it).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cmd {
    pub class: Class,
    pub tool: Option<Tool>,
    /// Lower-case host the command talks to (the tool's default when none is named).
    pub host: String,
    /// `owner/repo` when the command names one.
    pub repo: Option<String>,
}

impl Cmd {
    fn unknown() -> Cmd {
        Cmd {
            class: Class::Unknown,
            tool: None,
            host: String::new(),
            repo: None,
        }
    }
}

/// The class of one argv (`argv[0]` is `gh` or `glab`).
pub fn classify(argv: &[&str]) -> Class {
    parse(argv, &[]).class
}

/// The class of a shell command line, parsed here (never run). Anything the
/// parser cannot be sure of is [`Class::Unknown`].
pub fn classify_line(line: &str) -> Class {
    parse_line(line).class
}

pub fn parse_line(line: &str) -> Cmd {
    let Some(words) = split_line(line) else {
        return Cmd::unknown();
    };
    let mut env: Vec<(&str, &str)> = Vec::new();
    let mut i = 0;
    while let Some((k, v)) = words.get(i).and_then(|w| w.split_once('=')) {
        if !matches!(
            k,
            "GH_HOST" | "GH_REPO" | "GLAB_HOST" | "GITLAB_HOST" | "NO_COLOR"
        ) || !is_word(k)
        {
            return Cmd::unknown();
        }
        env.push((k, v));
        i += 1;
    }
    let argv: Vec<&str> = words[i..].iter().map(String::as_str).collect();
    parse(&argv, &env)
}

// ---- reading a command line the way a shell would, without running it ----

/// Splits a line into words, or `None` when anything in it is more than plain
/// words and quotes: an unquoted `; & | < > ( ) $ ` \ * ? [ ] { } ! # ~`, a
/// substitution inside double quotes, a newline, an unclosed quote.
fn split_line(line: &str) -> Option<Vec<String>> {
    let mut words = Vec::new();
    let mut cur = String::new();
    let mut have = false;
    let mut quote: Option<char> = None;
    for c in line.chars() {
        if c.is_control() {
            return None;
        }
        match quote {
            Some('\'') => {
                if c == '\'' {
                    quote = None;
                } else {
                    cur.push(c);
                }
            }
            Some(_) => match c {
                '"' => quote = None,
                '$' | '`' | '\\' | '!' => return None,
                _ => cur.push(c),
            },
            None => match c {
                '\'' | '"' => {
                    quote = Some(c);
                    have = true;
                }
                ' ' | '\t' => {
                    if have {
                        words.push(std::mem::take(&mut cur));
                        have = false;
                    }
                }
                ';' | '&' | '|' | '<' | '>' | '(' | ')' | '$' | '`' | '\\' | '*' | '?' | '['
                | ']' | '{' | '}' | '!' | '#' | '~' => return None,
                _ => {
                    cur.push(c);
                    have = true;
                }
            },
        }
    }
    if quote.is_some() {
        return None;
    }
    if have {
        words.push(cur);
    }
    Some(words)
}

fn is_word(s: &str) -> bool {
    !s.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
}

/// An argument is data for the CLI, never something a shell or the CLI would
/// run: no control characters, no substitution syntax, not absurdly long.
fn plain_arg(a: &str) -> bool {
    a.len() <= 4096
        && !a.chars().any(|c| c.is_control())
        && !a.contains("$(")
        && !a.contains("${")
        && !a.contains('`')
}

// ---- the tables ----

// Flags a read may carry (anything else is Unknown). Value flags take the next
// word or `=value`; bool flags take none. Short flags that mean different things
// to different commands (`-a`, `-w`) are left out on purpose.
const GH_VALUE: &[&str] = &[
    "-R",
    "--repo",
    "--hostname",
    "--json",
    "--jq",
    "-q",
    "--template",
    "-t",
    "--limit",
    "-L",
    "--state",
    "-s",
    "--author",
    "-A",
    "--assignee",
    "--label",
    "-l",
    "--search",
    "-S",
    "--base",
    "-B",
    "--head",
    "-H",
    "--app",
    "--milestone",
    "--branch",
    "--workflow",
    "--event",
    "--user",
    "--status",
    "--commit",
    "--sort",
    "--order",
    "--color",
    "--job",
    "-j",
    "--attempt",
    "--org",
    "-o",
    "--exclude",
    "-e",
    "--owner",
    "--language",
    "--review-requested",
    "--reviewed-by",
    "--involves",
    "--mentions",
    "--match",
    "--created",
    "--updated",
    "--merged-at",
    "--closed-at",
    "--checks",
    "--review",
    "--topic",
    "--stars",
    "--forks",
    "--visibility",
    "--size",
    "--comments-count",
];
const GH_BOOL: &[&str] = &[
    "--comments",
    "-c",
    "--patch",
    "--name-only",
    "--log",
    "--log-failed",
    "--verbose",
    "-v",
    "--exit-status",
    "--required",
    "--fail-fast",
    "--draft",
    "--archived",
    "--conflict-status",
    "--merged",
    "--include-forks",
];
const GLAB_VALUE: &[&str] = &[
    "-R",
    "--repo",
    "-F",
    "--output",
    "-P",
    "--per-page",
    "-p",
    "--page",
    "--assignee",
    "--author",
    "--reviewer",
    "--label",
    "-l",
    "--milestone",
    "--source-branch",
    "--target-branch",
    "--search",
    "--branch",
    "-b",
    "--sort",
    "--order-by",
    "--state",
];
const GLAB_BOOL: &[&str] = &[
    "--comments",
    "-c",
    "--draft",
    "--merged",
    "--closed",
    "--all",
    "-A",
    "--system-logs",
];

/// `api` flags: value flags and bool flags. `-X`, `-f`, `-F`, `--input` and
/// `-H` are looked at one by one.
const API_VALUE: &[&str] = &[
    "-X",
    "--method",
    "-f",
    "--raw-field",
    "-F",
    "--field",
    "--input",
    "-H",
    "--header",
    "--jq",
    "-q",
    "--template",
    "-t",
    "--hostname",
    "--cache",
    "-p",
    "--preview",
];
const API_BOOL: &[&str] = &[
    "--paginate",
    "--slurp",
    "--silent",
    "-i",
    "--include",
    "--verbose",
];

const GH_GROUPS_READ: &[(&str, &[&str])] = &[
    ("pr", &["list", "view", "status", "checks", "diff"]),
    ("issue", &["list", "view", "status"]),
    ("run", &["list", "view"]),
    ("repo", &["view", "list"]),
];
const GLAB_GROUPS_READ: &[(&str, &[&str])] = &[
    ("mr", &["list", "view", "diff", "checks"]),
    ("issue", &["list", "view"]),
    ("ci", &["status", "list", "view"]),
    ("repo", &["view", "list"]),
];

/// Local-file changes: asked as a normal change, not as sending as you.
const MODIFY: &[(&str, &str)] = &[
    ("pr", "checkout"),
    ("mr", "checkout"),
    ("repo", "clone"),
    ("repo", "set-default"),
    ("run", "download"),
];

/// Verbs that post or change something others can see.
const GH_ACT: &[(&str, &[&str])] = &[
    (
        "pr",
        &[
            "create",
            "edit",
            "comment",
            "review",
            "merge",
            "close",
            "reopen",
            "ready",
            "update-branch",
            "lock",
            "unlock",
            "revert",
        ],
    ),
    (
        "issue",
        &[
            "create", "edit", "comment", "close", "reopen", "delete", "transfer", "pin", "unpin",
            "lock", "unlock", "develop",
        ],
    ),
    ("run", &["rerun", "cancel", "delete"]),
    (
        "repo",
        &[
            "create",
            "fork",
            "delete",
            "edit",
            "rename",
            "archive",
            "unarchive",
            "sync",
            "star",
            "unstar",
            "deploy-key",
        ],
    ),
    (
        "release",
        &["create", "edit", "delete", "upload", "delete-asset"],
    ),
    ("workflow", &["run", "enable", "disable"]),
    ("label", &["create", "edit", "delete", "clone"]),
    ("gist", &["create", "edit", "delete", "rename"]),
    ("cache", &["delete"]),
];
const GLAB_ACT: &[(&str, &[&str])] = &[
    (
        "mr",
        &[
            "create",
            "update",
            "merge",
            "approve",
            "unapprove",
            "close",
            "reopen",
            "note",
            "delete",
            "rebase",
            "subscribe",
            "unsubscribe",
            "todo",
        ],
    ),
    (
        "issue",
        &[
            "create",
            "update",
            "close",
            "reopen",
            "note",
            "delete",
            "subscribe",
            "unsubscribe",
        ],
    ),
    ("ci", &["run", "retry", "cancel", "delete", "trigger"]),
    (
        "repo",
        &[
            "fork", "create", "delete", "archive", "update", "transfer", "mirror",
        ],
    ),
];

/// Groups that are credentials or tool settings: any verb is an Act.
const GH_ACT_GROUPS: &[&str] = &[
    "auth",
    "extension",
    "extensions",
    "alias",
    "secret",
    "variable",
    "ssh-key",
    "gpg-key",
    "config",
    "codespace",
];
const GLAB_ACT_GROUPS: &[&str] = &[
    "auth",
    "config",
    "ssh-key",
    "gpg-key",
    "variable",
    "alias",
    "token",
    "deploy-key",
];

/// A GET path that would show or touch a credential is not a read.
const CREDENTIAL_WORDS: &[&str] = &[
    "token",
    "secret",
    "password",
    "credential",
    "ssh_key",
    "gpg_key",
    "deploy_key",
    "authorization",
    "variables",
    "applications",
    "hooks",
    "/keys",
    "emails",
];

// ---- the parser ----

fn alias(tool: Tool, group: &str) -> &str {
    match (tool, group) {
        (Tool::Glab, "merge-request") => "mr",
        (_, g) => g,
    }
}

struct Target {
    host: Option<String>,
    repo: Option<String>,
}

/// `[HOST/]OWNER/REPO` from `-R`.
fn repo_spec(spec: &str, t: &mut Target) -> bool {
    let parts: Vec<&str> = spec.split('/').collect();
    let (host, owner, name) = match parts.as_slice() {
        [o, n] => (None, *o, *n),
        [h, o, n] if h.contains('.') => (Some(*h), *o, *n),
        _ => return false,
    };
    if !is_word(owner) || !is_word(name) || host.is_some_and(|h| !is_word(h)) {
        return false;
    }
    if let Some(h) = host {
        t.host = Some(h.to_ascii_lowercase());
    }
    t.repo = Some(format!("{owner}/{name}"));
    true
}

/// An `https://host/owner/repo/...` argument names its host and repo.
fn url_target(arg: &str, t: &mut Target) -> bool {
    let Some(rest) = arg.strip_prefix("https://") else {
        return false;
    };
    let mut p = rest.split('/');
    let host = p.next().unwrap_or("");
    if !is_word(host) {
        return false;
    }
    t.host = Some(host.to_ascii_lowercase());
    if let (Some(o), Some(n)) = (p.next(), p.next()) {
        if is_word(o) && is_word(n) {
            t.repo = Some(format!("{o}/{n}"));
        }
    }
    true
}

pub fn parse(argv: &[&str], env: &[(&str, &str)]) -> Cmd {
    let unknown = Cmd::unknown;
    let Some((&prog, rest)) = argv.split_first() else {
        return unknown();
    };
    // `friday forge draft` only writes a local file.
    if prog == "friday" {
        let class = match rest {
            ["forge", "draft", ..] | ["forge", "drafts"] => Class::Draft,
            _ => Class::Unknown,
        };
        return Cmd { class, ..unknown() };
    }
    let tool = match prog {
        "gh" => Tool::Gh,
        "glab" => Tool::Glab,
        _ => return unknown(),
    };
    if !rest.iter().all(|a| plain_arg(a)) {
        return unknown();
    }
    let mut target = Target {
        host: None,
        repo: None,
    };
    for (k, v) in env {
        let ok = match *k {
            "GH_HOST" | "GLAB_HOST" | "GITLAB_HOST" => {
                target.host = Some(v.to_ascii_lowercase());
                is_word(v)
            }
            "GH_REPO" => repo_spec(v, &mut target),
            _ => true,
        };
        if !ok {
            return unknown();
        }
    }
    // Flags before the subcommand: only where the command points.
    let mut i = 0;
    while let Some(&a) = rest.get(i) {
        if !a.starts_with('-') || a == "--" {
            break;
        }
        let (name, inline) = match a.split_once('=') {
            Some((n, v)) => (n, Some(v)),
            None => (a, None),
        };
        if !matches!(name, "-R" | "--repo" | "--hostname") {
            return unknown();
        }
        let Some(v) = inline.or_else(|| {
            i += 1;
            rest.get(i).copied()
        }) else {
            return unknown();
        };
        let ok = if name == "--hostname" {
            is_word(v) && {
                target.host = Some(v.to_ascii_lowercase());
                true
            }
        } else {
            repo_spec(v, &mut target)
        };
        if !ok {
            return unknown();
        }
        i += 1;
    }
    let Some(&group) = rest.get(i) else {
        return unknown();
    };
    let args = &rest[i + 1..];
    let group = alias(tool, group);

    let class = match (tool, group) {
        (Tool::Gh, "api") | (Tool::Glab, "api") => api_class(args, &mut target),
        (Tool::Gh, "search") => match args.first() {
            Some(&("prs" | "issues" | "repos" | "commits" | "code")) => {
                read_if_flags(tool, &args[1..], &mut target)
            }
            _ => Class::Unknown,
        },
        (Tool::Gh, "status") => read_if_flags(tool, args, &mut target),
        _ => {
            let (act_groups, act, read) = match tool {
                Tool::Gh => (GH_ACT_GROUPS, GH_ACT, GH_GROUPS_READ),
                Tool::Glab => (GLAB_ACT_GROUPS, GLAB_ACT, GLAB_GROUPS_READ),
            };
            if act_groups.contains(&group) {
                Class::Act
            } else {
                match args.first().copied() {
                    None => Class::Unknown,
                    Some(verb) => {
                        let listed = |t: &[(&str, &[&str])]| {
                            t.iter().any(|(g, v)| *g == group && v.contains(&verb))
                        };
                        if MODIFY.contains(&(group, verb)) {
                            Class::Modify
                        } else if listed(act) {
                            Class::Act
                        } else if listed(read) {
                            read_if_flags(tool, &args[1..], &mut target)
                        } else {
                            Class::Unknown
                        }
                    }
                }
            }
        }
    };
    let default_host = match tool {
        Tool::Gh => "github.com",
        Tool::Glab => "gitlab.com",
    };
    Cmd {
        class,
        tool: Some(tool),
        host: target.host.unwrap_or_else(|| default_host.to_string()),
        repo: target.repo,
    }
}

/// Flags (name and value) and words, in order.
type Scanned<'a> = (Vec<(&'a str, Option<&'a str>)>, Vec<&'a str>);

/// Splits `args` into flags and words by the allow-list; `None` when a flag is
/// not on it or lacks its value. `--` ends the flags.
fn scan<'a>(args: &[&'a str], value: &[&str], boolean: &[&str]) -> Option<Scanned<'a>> {
    let (mut flags, mut words) = (Vec::new(), Vec::new());
    let mut i = 0;
    while i < args.len() {
        let a = args[i];
        i += 1;
        if a == "--" {
            words.extend_from_slice(&args[i..]);
            break;
        }
        if !a.starts_with('-') || a == "-" {
            words.push(a);
            continue;
        }
        let (name, inline) = match a.split_once('=') {
            Some((n, v)) if n.starts_with("--") => (n, Some(v)),
            _ => (a, None),
        };
        if value.contains(&name) {
            let v = match inline {
                Some(v) => v,
                None => {
                    let v = *args.get(i)?;
                    i += 1;
                    v
                }
            };
            flags.push((name, Some(v)));
        } else if boolean.contains(&name) {
            flags.push((name, inline));
        } else {
            return None;
        }
    }
    Some((flags, words))
}

/// A listed read verb is a Read only when every flag is one reads may carry.
fn read_if_flags(tool: Tool, args: &[&str], t: &mut Target) -> Class {
    let (value, boolean) = match tool {
        Tool::Gh => (GH_VALUE, GH_BOOL),
        Tool::Glab => (GLAB_VALUE, GLAB_BOOL),
    };
    let Some((flags, words)) = scan(args, value, boolean) else {
        return Class::Unknown;
    };
    for (name, v) in &flags {
        let v = v.unwrap_or("");
        let ok = match *name {
            "-R" | "--repo" => repo_spec(v, t),
            "--hostname" => {
                is_word(v) && {
                    t.host = Some(v.to_ascii_lowercase());
                    true
                }
            }
            _ => true,
        };
        if !ok {
            return Class::Unknown;
        }
    }
    for w in words {
        if w.starts_with("http://") || w.starts_with("git@") {
            return Class::Unknown;
        }
        if w.starts_with("https://") && !url_target(w, t) {
            return Class::Unknown;
        }
    }
    Class::Read
}

/// `gh api` and `glab api`: a GET of a path with no body is a read; any other
/// method, a body, or a mutation in a GraphQL query is an act.
fn api_class(args: &[&str], t: &mut Target) -> Class {
    let Some((flags, words)) = scan(args, API_VALUE, API_BOOL) else {
        return Class::Unknown;
    };
    let [endpoint] = words.as_slice() else {
        return Class::Unknown;
    };
    let mut method: Option<String> = None;
    let mut body = false;
    let mut query: Option<&str> = None;
    let mut reads_file = false;
    for (name, v) in &flags {
        let v = v.unwrap_or("");
        match *name {
            "-X" | "--method" => method = Some(v.to_ascii_uppercase()),
            "-f" | "--raw-field" | "-F" | "--field" => {
                body = true;
                let Some((k, val)) = v.split_once('=') else {
                    return Class::Unknown;
                };
                if matches!(*name, "-F" | "--field") && val.starts_with('@') {
                    reads_file = true;
                }
                if k == "query" && matches!(*name, "-f" | "--raw-field") {
                    query = Some(val);
                }
            }
            "--input" => return Class::Act,
            "-H" | "--header" => {
                if !v.to_ascii_lowercase().starts_with("accept:") {
                    return Class::Unknown;
                }
            }
            "--hostname" => {
                if !is_word(v) {
                    return Class::Unknown;
                }
                t.host = Some(v.to_ascii_lowercase());
            }
            _ => {}
        }
    }
    let path = endpoint.trim_start_matches('/');
    if path.starts_with("http") || path.is_empty() || path.starts_with('-') {
        return Class::Unknown;
    }
    let lower = path.to_ascii_lowercase();
    if CREDENTIAL_WORDS.iter().any(|w| lower.contains(w)) {
        return Class::Act;
    }
    // `-X` we do not know is not guessed at.
    if let Some(m) = &method {
        if !matches!(m.as_str(), "GET" | "POST" | "PUT" | "PATCH" | "DELETE") {
            return Class::Unknown;
        }
    }
    if lower.split('?').next() == Some("graphql") {
        if reads_file || !matches!(method.as_deref(), None | Some("POST") | Some("GET")) {
            return Class::Act;
        }
        let Some(q) = query else {
            return Class::Unknown;
        };
        let q = q.to_ascii_lowercase();
        if q.contains("mutation") {
            return Class::Act;
        }
        let head = q.trim_start();
        return if head.starts_with("query") || head.starts_with('{') {
            Class::Read
        } else {
            Class::Unknown
        };
    }
    match method.as_deref() {
        None | Some("GET") if !body => Class::Read,
        _ => Class::Act,
    }
}

/// Whether the terminal line `cmd` is a forge read that is let through the
/// blanket stop: the line is a [`Class::Read`], the switch is on, private mode
/// is off, and a read grant made by the person covers its host (and repo).
/// Anything else is `false`, which leaves the existing stop as it is.
pub fn read_ok(cmd: &str) -> bool {
    if parse_line(cmd).class != Class::Read
        || !crate::features::opt_in_on(crate::forge_caps::SWITCH)
    {
        return false;
    }
    let state = crate::shell_state::ShellState::default_path();
    let private = crate::decision_cards::is_private_mode(state.parent().unwrap_or(".".as_ref()));
    let grants = crate::forge_caps::load_in(&crate::features::config_dir()).unwrap_or_default();
    read_ok_with(
        cmd,
        true,
        private,
        &grants,
        chrono::Local::now().timestamp(),
    )
}

/// [`read_ok`] with everything it looks up passed in.
pub fn read_ok_with(
    cmd: &str,
    on: bool,
    private_mode: bool,
    grants: &crate::forge_caps::Grants,
    now: i64,
) -> bool {
    let c = parse_line(cmd);
    c.class == Class::Read
        && crate::forge_caps::decide(
            crate::forge_caps::Cap::Read,
            &crate::forge_caps::Ctx {
                grants,
                now,
                on,
                role: crate::forge_caps::Role::Main,
                private_mode,
                host: &c.host,
                repo: c.repo.as_deref(),
            },
        )
        .is_allow()
}

#[cfg(test)]
mod tests {
    use super::Class::{self, Act, Draft, Modify, Read, Unknown};
    use super::*;

    const LINES: &[(&str, Class)] = &[
        // ---- gh reads ----
        ("gh pr list", Read),
        ("gh pr list --state open", Read),
        ("gh pr list --state=open --limit 5", Read),
        ("gh pr list -L 20 -s merged", Read),
        ("gh pr list --author @me --json number,title", Read),
        ("gh pr list --search 'is:open review-requested:@me'", Read),
        ("gh pr list --search \"label:bug sort:updated\"", Read),
        ("gh pr view 12", Read),
        ("gh pr view 1 --json title", Read),
        ("gh pr view 12 --json title,body --jq .title", Read),
        ("gh pr view 12 --comments", Read),
        ("gh pr view https://github.com/example-org/demo/pull/9", Read),
        ("gh pr status", Read),
        ("gh pr checks 12", Read),
        ("gh pr checks 12 --required", Read),
        ("gh pr diff 12", Read),
        ("gh pr diff 12 --name-only", Read),
        ("gh pr diff 12 --patch", Read),
        ("gh -R example-org/demo pr list", Read),
        ("gh --repo example-org/demo pr view 3", Read),
        ("gh --hostname ghe.example.com pr list", Read),
        ("gh pr list -R example-org/demo", Read),
        ("gh pr list --repo=example-org/demo", Read),
        ("GH_HOST=ghe.example.com gh pr list", Read),
        ("GH_REPO=example-org/demo gh pr view 4", Read),
        ("NO_COLOR=1 gh pr list", Read),
        ("gh pr list -- feature", Read),
        ("gh issue list", Read),
        ("gh issue list --assignee @me --state open", Read),
        ("gh issue list --label 'good first issue'", Read),
        ("gh issue view 7", Read),
        ("gh issue view 7 --comments", Read),
        ("gh issue status", Read),
        ("gh run list", Read),
        ("gh run list --workflow ci.yml --limit 3", Read),
        ("gh run list --branch main --status failure", Read),
        ("gh run view 123456", Read),
        ("gh run view 123456 --log-failed", Read),
        ("gh run view 123456 --job 99", Read),
        ("gh repo view", Read),
        ("gh repo view example-org/demo", Read),
        ("gh repo view example-org/demo --json name,description", Read),
        ("gh repo list example-org --limit 10", Read),
        ("gh search prs --review-requested=@me --state=open", Read),
        ("gh search prs --author @me --state open --limit 30", Read),
        ("gh search issues --assignee=@me --state=open", Read),
        ("gh search repos rust --language rust", Read),
        ("gh search commits fix --repo example-org/demo", Read),
        ("gh search code 'fn main' --owner example-org", Read),
        ("gh search issues -- -label:bug", Read),
        ("gh status", Read),
        ("gh status --org example-org", Read),
        ("gh api repos/example-org/demo", Read),
        ("gh api repos/example-org/demo/pulls --method GET", Read),
        ("gh api --method GET repos/example-org/demo/issues", Read),
        ("gh api -X GET repos/example-org/demo/issues", Read),
        ("gh api -X get repos/example-org/demo/issues", Read),
        ("gh api /user", Read),
        ("gh api notifications", Read),
        ("gh api notifications --jq '.[].subject.title'", Read),
        ("gh api 'repos/example-org/demo/pulls?state=open'", Read),
        ("gh api repos/example-org/demo/pulls --paginate", Read),
        ("gh api repos/example-org/demo -H 'Accept: application/vnd.github+json'", Read),
        ("gh api graphql -f query='query{viewer{login}}'", Read),
        ("gh api graphql -f query='{ viewer { login } }'", Read),
        (
            "gh api graphql -f query='query($n:Int!){viewer{id}}' -F n=3",
            Read,
        ),
        // ---- gh local changes ----
        ("gh pr checkout 12", Modify),
        ("gh pr checkout 12 --branch fix", Modify),
        ("gh repo clone example-org/demo", Modify),
        ("gh repo set-default example-org/demo", Modify),
        ("gh run download 123456", Modify),
        // ---- gh acts ----
        ("gh pr merge 12", Act),
        ("gh pr merge 12 --admin --squash", Act),
        ("gh pr comment 12 --body hi", Act),
        ("gh pr comment 12 --body 'looks good to me'", Act),
        ("gh pr review 12 --approve", Act),
        ("gh pr review 12 --request-changes -b no", Act),
        ("gh pr create --title x --body y", Act),
        ("gh pr edit 12 --add-label bug", Act),
        ("gh pr edit 12 --add-reviewer someone", Act),
        ("gh pr close 12", Act),
        ("gh pr reopen 12", Act),
        ("gh pr ready 12", Act),
        ("gh pr update-branch 12", Act),
        ("gh issue create --title x --body y", Act),
        ("gh issue comment 3 -b hi", Act),
        ("gh issue close 3", Act),
        ("gh issue reopen 3", Act),
        ("gh issue edit 3 --add-assignee someone", Act),
        ("gh issue delete 3 --yes", Act),
        ("gh issue transfer 3 example-org/other", Act),
        ("gh run rerun 123456", Act),
        ("gh run cancel 123456", Act),
        ("gh run delete 123456", Act),
        ("gh repo delete example-org/demo --yes", Act),
        ("gh repo fork example-org/demo", Act),
        ("gh repo create demo --public", Act),
        ("gh repo edit --visibility private", Act),
        ("gh repo rename new-name", Act),
        ("gh repo archive example-org/demo", Act),
        ("gh repo sync", Act),
        ("gh repo star example-org/demo", Act),
        ("gh release create v1.0.0", Act),
        ("gh release delete v1.0.0", Act),
        ("gh release upload v1.0.0 a.zip", Act),
        ("gh workflow run ci.yml", Act),
        ("gh workflow disable ci.yml", Act),
        ("gh label create bug", Act),
        ("gh label delete bug", Act),
        ("gh gist create a.txt", Act),
        ("gh secret set TOKEN", Act),
        ("gh secret list", Act),
        ("gh variable set X --body 1", Act),
        ("gh ssh-key add key.pub", Act),
        ("gh ssh-key list", Act),
        ("gh gpg-key add key.gpg", Act),
        ("gh auth status", Act),
        ("gh auth token", Act),
        ("gh auth login", Act),
        ("gh auth refresh -s repo", Act),
        ("gh extension install example-org/gh-thing", Act),
        ("gh extension list", Act),
        ("gh alias set co 'pr checkout'", Act),
        ("gh config set editor vim", Act),
        ("gh codespace create", Act),
        ("gh api repos/example-org/demo -X DELETE", Act),
        ("gh api -X DELETE repos/example-org/demo", Act),
        ("gh api repos/example-org/demo --method PATCH -f name=x", Act),
        ("gh api repos/example-org/demo/issues -f title=x", Act),
        ("gh api repos/example-org/demo/issues -F title=x", Act),
        ("gh api repos/example-org/demo/issues --input body.json", Act),
        ("gh api -X POST repos/example-org/demo/issues", Act),
        ("gh api -X PUT user/starred/example-org/demo", Act),
        ("gh api -X GET repos/example-org/demo/issues -f state=all", Act),
        ("gh api user/keys", Act),
        ("gh api repos/example-org/demo/actions/secrets", Act),
        ("gh api repos/example-org/demo/hooks", Act),
        ("gh api user/emails", Act),
        (
            "gh api graphql -f query='mutation{addStar(input:{starrableId:\"x\"}){clientMutationId}}'",
            Act,
        ),
        (
            "gh api graphql -f query='MUTATION { x }'",
            Act,
        ),
        ("gh api graphql -F query=@q.graphql", Act),
        ("gh api graphql --input q.json", Act),
        // ---- gh unknown: fails closed ----
        ("gh", Unknown),
        ("gh pr", Unknown),
        ("gh pr frobnicate 1", Unknown),
        ("gh frobnicate", Unknown),
        ("gh co 12", Unknown),
        ("gh browse", Unknown),
        ("gh release list", Unknown),
        ("gh workflow list", Unknown),
        ("gh pr list --web", Unknown),
        ("gh pr list -w", Unknown),
        ("gh pr list --new-flag x", Unknown),
        ("gh pr view 12 --web", Unknown),
        ("gh pr checks 12 --watch", Unknown),
        ("gh pr view 12 --template", Unknown),
        ("gh pr list --repo", Unknown),
        ("gh -x pr list", Unknown),
        ("gh --version", Unknown),
        ("gh pr list --repo notarepo", Unknown),
        ("gh pr view http://github.com/example-org/demo/pull/1", Unknown),
        ("gh pr view git@github.com:example-org/demo.git", Unknown),
        ("gh search issues --web", Unknown),
        ("gh search users x", Unknown),
        ("gh api", Unknown),
        ("gh api a b", Unknown),
        ("gh api https://api.github.com/user", Unknown),
        ("gh api -X TRACE user", Unknown),
        ("gh api user -H 'X-HTTP-Method-Override: DELETE'", Unknown),
        ("gh api graphql", Unknown),
        ("gh api graphql -f query='subscription{x}'", Unknown),
        ("gh api graphql -f query", Unknown),
        ("/tmp/gh pr list", Unknown),
        ("env gh pr list", Unknown),
        ("GH_PAGER=less gh pr list", Unknown),
        ("GH_TOKEN=abc gh pr list", Unknown),
        ("FOO=1 gh pr list", Unknown),
        ("hub pr list", Unknown),
        ("", Unknown),
        // ---- shell tricks: never a read ----
        ("gh pr list; rm -rf x", Unknown),
        ("gh pr list && gh pr merge 1", Unknown),
        ("gh pr list || true", Unknown),
        ("gh pr list | cat", Unknown),
        ("gh pr list | sh", Unknown),
        ("gh pr list > out.txt", Unknown),
        ("gh pr list < in.txt", Unknown),
        ("gh pr list &", Unknown),
        ("gh pr view `gh repo delete x --yes`", Unknown),
        ("gh pr view $(gh repo delete x --yes)", Unknown),
        ("gh pr view \"$(gh repo delete x --yes)\"", Unknown),
        ("gh pr view '$(gh repo delete x --yes)'", Unknown),
        ("gh pr view \"`id`\"", Unknown),
        ("gh pr view ${HOME}", Unknown),
        ("gh pr view $HOME", Unknown),
        ("gh pr list --search *", Unknown),
        ("gh pr list --search ?", Unknown),
        ("gh pr list --search {a,b}", Unknown),
        ("gh pr view ~/x", Unknown),
        ("gh pr view 1 # note", Unknown),
        ("gh pr view 1\nrm x", Unknown),
        ("gh pr view \\1", Unknown),
        ("gh pr list --search \"a!b\"", Unknown),
        ("gh pr list --search 'unterminated", Unknown),
        ("(gh pr list)", Unknown),
        // ---- glab reads ----
        ("glab mr list", Read),
        ("glab mr list --assignee=@me", Read),
        ("glab mr list -R example-group/demo", Read),
        ("glab mr list --output json", Read),
        ("glab mr view 5", Read),
        ("glab mr view 5 --comments", Read),
        ("glab mr diff 5", Read),
        ("glab mr checks 5", Read),
        ("glab merge-request list", Read),
        ("glab issue list", Read),
        ("glab issue list --assignee @me", Read),
        ("glab issue view 8", Read),
        ("glab ci status", Read),
        ("glab ci status --branch main", Read),
        ("glab ci list", Read),
        ("glab ci view", Read),
        ("glab repo view", Read),
        ("glab repo view example-group/demo", Read),
        ("glab -R example-group/demo mr list", Read),
        ("GITLAB_HOST=gitlab.example.com glab mr list", Read),
        ("glab api projects", Read),
        ("glab api 'merge_requests?scope=assigned_to_me&state=opened'", Read),
        ("glab api todos --method GET", Read),
        ("glab api graphql -f query='query{currentUser{name}}'", Read),
        // ---- glab local, act and unknown ----
        ("glab mr checkout 5", Modify),
        ("glab repo clone example-group/demo", Modify),
        ("glab mr merge 5", Act),
        ("glab mr approve 5", Act),
        ("glab mr note 5 -m hi", Act),
        ("glab mr create --title x", Act),
        ("glab mr close 5", Act),
        ("glab mr update 5 --label bug", Act),
        ("glab issue create --title x", Act),
        ("glab issue note 8 -m hi", Act),
        ("glab issue close 8", Act),
        ("glab ci run", Act),
        ("glab ci retry 1", Act),
        ("glab ci cancel pipeline 1", Act),
        ("glab repo delete example-group/demo", Act),
        ("glab repo fork", Act),
        ("glab auth login", Act),
        ("glab auth status", Act),
        ("glab config set x y", Act),
        ("glab variable set X 1", Act),
        ("glab ssh-key add key.pub", Act),
        ("glab token list", Act),
        ("glab api -X POST projects/1/issues", Act),
        ("glab api projects/1/issues -f title=x", Act),
        ("glab api -X DELETE projects/1", Act),
        ("glab api projects/1/variables", Act),
        ("glab api graphql -f query='mutation{x}'", Act),
        ("glab release list", Unknown),
        ("glab frobnicate", Unknown),
        ("glab mr list --web", Unknown),
        ("glab mr list --new-flag", Unknown),
        ("glab mr", Unknown),
        ("glab mr list; rm x", Unknown),
        ("glab mr view $(id)", Unknown),
        // ---- local drafts ----
        ("friday forge draft comment 'example-org/demo#3'", Draft),
        ("friday forge drafts", Draft),
        ("friday forge status", Unknown),
        ("friday forge grant read github.com", Unknown),
    ];

    #[test]
    fn the_table_is_big_and_covers_every_class() {
        assert!(LINES.len() >= 120, "{} lines", LINES.len());
        for c in [Read, Draft, Modify, Act, Unknown] {
            assert!(LINES.iter().any(|l| l.1 == c), "{c:?}");
        }
    }

    #[test]
    fn every_line_gets_its_class() {
        for (line, want) in LINES {
            assert_eq!(classify_line(line), *want, "{line}");
        }
    }

    #[test]
    fn argv_and_line_agree_for_plain_lines() {
        for (line, _) in LINES {
            let Some(words) = split_line(line) else {
                continue;
            };
            if words.first().is_some_and(|w| w.contains('=')) {
                continue;
            }
            let argv: Vec<&str> = words.iter().map(String::as_str).collect();
            assert_eq!(classify(&argv), classify_line(line), "{line}");
        }
    }

    #[test]
    fn a_line_with_a_metacharacter_outside_quotes_is_never_a_read() {
        let metas = [
            ";", "&", "&&", "|", "||", "<", ">", ">>", "(", ")", "$", "`", "\\", "*", "?", "[",
            "]", "{", "}", "!", "#", "~", "\n",
        ];
        let bases = LINES.iter().filter(|l| l.1 == Read).map(|l| l.0);
        let mut n = 0;
        for base in bases {
            for m in metas {
                // Added at the end, in the middle and in front of the command.
                let variants = [
                    format!("{base} {m}"),
                    format!("{base}{m}x"),
                    format!("{m} {base}"),
                    format!("{base} {m} id"),
                ];
                // In the middle: only where no quote could be around it.
                let mid = base.len() / 2;
                let variants = variants.into_iter().chain(
                    (!base.contains(['\'', '"']))
                        .then(|| format!("{}{m}{}", &base[..mid], &base[mid..])),
                );
                for v in variants {
                    n += 1;
                    assert_ne!(classify_line(&v), Read, "{v:?}");
                }
            }
        }
        assert!(n > 3000, "{n}");
    }

    #[test]
    fn only_quoted_metacharacters_survive_and_substitution_never_does() {
        assert_eq!(classify_line("gh pr list --search 'a;b|c'"), Read);
        assert_eq!(classify_line("gh pr list --search \"a;b|c\""), Read);
        for s in ["'$(id)'", "\"$(id)\"", "'`id`'", "'${x}'", "\"$x\""] {
            assert_ne!(
                classify_line(&format!("gh pr list --search {s}")),
                Read,
                "{s}"
            );
        }
    }

    #[test]
    fn a_read_names_its_host_and_repo() {
        let c = parse_line("gh pr list");
        assert_eq!((c.host.as_str(), c.repo.as_deref()), ("github.com", None));
        let c = parse_line("gh -R example-org/demo pr list");
        assert_eq!(c.repo.as_deref(), Some("example-org/demo"));
        let c = parse_line("gh pr list -R ghe.example.com/example-org/demo");
        assert_eq!(c.host, "ghe.example.com");
        assert_eq!(c.repo.as_deref(), Some("example-org/demo"));
        let c = parse_line("GH_HOST=GHE.example.com gh pr list");
        assert_eq!(c.host, "ghe.example.com");
        let c = parse_line("gh pr view https://ghe.example.com/example-org/demo/pull/4");
        assert_eq!(c.host, "ghe.example.com");
        assert_eq!(c.repo.as_deref(), Some("example-org/demo"));
        let c = parse_line("glab mr list");
        assert_eq!(c.host, "gitlab.com");
        assert_eq!(c.tool, Some(Tool::Glab));
        let c = parse_line("gh api --hostname ghe.example.com user");
        assert_eq!(c.host, "ghe.example.com");
    }

    #[test]
    fn only_a_listed_flag_or_verb_can_ever_be_a_read() {
        // Every verb of every act or local table is not a read.
        for (g, verbs) in GH_ACT {
            for v in *verbs {
                let c = classify_line(&format!("gh {g} {v} 1"));
                assert!(matches!(c, Act | Modify), "gh {g} {v}");
            }
        }
        for (g, verbs) in GLAB_ACT {
            for v in *verbs {
                let c = classify_line(&format!("glab {g} {v} 1"));
                assert!(matches!(c, Act | Modify), "glab {g} {v}");
            }
        }
        for g in GH_ACT_GROUPS {
            assert_eq!(classify_line(&format!("gh {g} list")), Act, "{g}");
        }
        for g in GLAB_ACT_GROUPS {
            assert_eq!(classify_line(&format!("glab {g} list")), Act, "{g}");
        }
        // Control characters and substitution syntax in an argument are Unknown.
        assert_eq!(classify(&["gh", "pr", "view", "a\u{7}b"]), Unknown);
        assert_eq!(classify(&["gh", "pr", "view", "$(x)"]), Unknown);
        assert_eq!(classify(&["gh", "pr", "view", "`x`"]), Unknown);
        assert_eq!(classify(&["gh", "pr", "view", "12"]), Read);
        assert_eq!(classify(&["gh", "pr", "merge", "12"]), Act);
    }

    fn grants(hosts: &[(&str, &str)]) -> crate::forge_caps::Grants {
        crate::forge_caps::Grants {
            version: 1,
            grants: hosts
                .iter()
                .map(|(h, r)| crate::forge_caps::Grant {
                    cap: "forge.read".into(),
                    by: "person".into(),
                    host: (*h).into(),
                    repo: (*r).into(),
                    created: 1,
                    expires: 0,
                })
                .collect(),
        }
    }

    fn forge_lines() -> impl Iterator<Item = &'static str> {
        LINES
            .iter()
            .map(|l| l.0)
            .filter(|l| l.contains("gh ") || l.contains("glab "))
            .filter(|l| !l.starts_with("friday"))
    }

    #[test]
    fn with_the_switch_off_or_no_grant_nothing_is_let_through() {
        let all = grants(&[
            ("github.com", ""),
            ("gitlab.com", ""),
            ("ghe.example.com", ""),
            ("gitlab.example.com", ""),
        ]);
        let mut reads = 0;
        for line in forge_lines() {
            let read = classify_line(line) == Read;
            assert!(!read_ok_with(line, false, false, &all, 5), "off: {line}");
            assert!(
                !read_ok_with(line, true, false, &grants(&[]), 5),
                "no grant: {line}"
            );
            assert!(!read_ok_with(line, true, true, &all, 5), "private: {line}");
            assert!(
                !read_ok_with(
                    line,
                    true,
                    false,
                    &grants(&[("github.com", "other/repo")]),
                    5
                ),
                "other repo: {line}"
            );
            // Only a Read with a grant for its host goes through; nothing else, ever.
            assert_eq!(read_ok_with(line, true, false, &all, 5), read, "{line}");
            reads += read as usize;
        }
        assert!(reads > 60, "{reads}");
    }

    #[test]
    fn today_every_forge_line_is_still_a_hard_stop() {
        // The switch is off in a test, so the blanket stop is what answers.
        for line in forge_lines() {
            assert!(
                crate::autonomy::hard_stop("terminal", line).is_some(),
                "{line}"
            );
        }
    }

    #[test]
    fn a_repo_grant_covers_only_that_repo() {
        let g = grants(&[("github.com", "example-org/demo")]);
        assert!(read_ok_with(
            "gh -R example-org/demo pr list",
            true,
            false,
            &g,
            5
        ));
        assert!(!read_ok_with(
            "gh -R example-org/other pr list",
            true,
            false,
            &g,
            5
        ));
        assert!(!read_ok_with("gh pr list", true, false, &g, 5));
    }
}
