//! `friday notes vault | grants | grant | search | show | links | tags | new`:
//! Obsidian vaults, read on demand and added to one new note at a time.
//!
//! Every read goes through the person's grant (`notes_caps`) and the vault's
//! path rules (`notes`); every note's text passes `notes_guard::inspect` and is
//! shown as quoted data. A grant, a vault and a new note can only be made by the
//! person at a terminal: an agent, a mission, a standing task or a pipe cannot.
//! There is no command that changes or appends to a note that is there.

use std::path::PathBuf;

use serde_json::json;

use crate::notes::{self, Hit, Link, Loaded, NewNote, Open, Target, Vault};
use crate::notes_caps::{self as caps, Cap, Ctx, Decision, Grant};
use crate::notes_guard::{self, Note};

pub const USAGE: &str = "Usage: friday notes vault [list|add <folder> [--name <name>]|remove <name>|private add <vault> <folder>] | grants [list|revoke <n>|clear] | grant read|create <vault> [--days <n>] | search <words> [--vault <name>] [--json] | show <note> | links <note> | tags [<tag>] | new <title> [--folder <folder>] [--text <text>|--stdin] [--tags a,b] [--vault <name>]";

/// What a run needs from outside, so a test can point it at temp folders.
#[derive(Clone, Debug)]
pub struct Env {
    /// Where `notes-grants.json` and `notes-vaults.json` live.
    pub config: PathBuf,
    /// Where the undo journal and the ledger live.
    pub state: PathBuf,
    /// The `notes-integration` switch.
    pub on: bool,
    pub now: i64,
}

impl Env {
    pub fn from_process() -> Env {
        let state = crate::shell_state::ShellState::default_path();
        Env {
            config: crate::features::config_dir(),
            on: crate::features::opt_in_on(caps::SWITCH),
            state: state
                .parent()
                .unwrap_or(std::path::Path::new("."))
                .to_path_buf(),
            now: chrono::Local::now().timestamp(),
        }
    }
}

/// What the person's terminal provides.
pub struct Io<'a> {
    /// A grant, a vault or a new note may be made: the person typed it at a
    /// terminal and no agent or mission marker is set.
    pub person: bool,
    /// The text for `new --stdin`.
    pub read_stdin: &'a dyn Fn() -> Result<String, String>,
    /// Shows the card, then asks: the card and whether the default answer is
    /// yes. True means write.
    pub confirm: &'a dyn Fn(&str, bool) -> bool,
}

/// Whether the person is at the keyboard: a terminal, and no agent, mission or
/// standing-task marker. `var` reads the environment.
pub fn person_at_terminal(tty: bool, var: impl Fn(&str) -> Option<String>) -> bool {
    let set = |k: &str| var(k).is_some_and(|v| !v.is_empty() && v != "0");
    tty && !set("FRIDAY_AGENT")
        && !set("FRIDAY_AGENT_RUN")
        && !set("FRIDAY_MISSION")
        && var("FRIDAY_STANDING").as_deref() != Some("1")
}

const NEED_PERSON: &str =
    "Only you can do this, typed at a terminal: an agent, a mission or text from outside cannot.";

fn off_note(env: &Env) -> String {
    if env.on {
        String::new()
    } else {
        "\n(The notes integration is off: friday feature notes-integration on.)".into()
    }
}

/// The vaults to look in: the named one, or every one the person granted `cap`.
fn pick(env: &Env, cap: Cap, name: Option<&str>) -> Result<Vec<Open>, String> {
    let vaults = notes::load_vaults(&env.config)?.vaults;
    if vaults.is_empty() {
        return Err("No vaults yet: friday notes vault add <folder>".into());
    }
    let grants = caps::load_in(&env.config).unwrap_or_default();
    let allowed = |v: &Vault| {
        let ctx = Ctx {
            grants: &grants,
            now: env.now,
            on: env.on,
            vault: &v.name,
        };
        caps::decide(cap, &ctx)
    };
    let mut out = Vec::new();
    match name {
        Some(n) => {
            let v = vaults
                .iter()
                .find(|v| v.name.eq_ignore_ascii_case(n))
                .ok_or_else(|| {
                    format!("There is no vault called {n} (friday notes vault list).")
                })?;
            if let Decision::Deny(why) = allowed(v) {
                return Err(format!(
                    "vault {}: {why} (friday notes grant {} {})",
                    v.name,
                    &cap.name()[6..],
                    v.name
                ));
            }
            out.push(v.open()?);
        }
        None => {
            let mut why_not = String::new();
            for v in &vaults {
                match allowed(v) {
                    Decision::Allow => out.push(v.open()?),
                    Decision::Deny(why) => {
                        why_not =
                            format!("{why} (friday notes grant {} {})", &cap.name()[6..], v.name)
                    }
                }
            }
            if out.is_empty() {
                return Err(format!("No vault is open to FRIDAY: {why_not}"));
            }
        }
    }
    Ok(out)
}

/// `vault:path`, `path`, or a note name, in the vaults that may be read.
fn find_note(env: &Env, spec: &str, vault: Option<&str>) -> Result<(Open, Loaded), String> {
    let vaults = notes::load_vaults(&env.config)?.vaults;
    let (named, path) = match spec.split_once(':') {
        Some((v, p)) if vaults.iter().any(|x| x.name.eq_ignore_ascii_case(v)) => {
            (Some(v.to_string()), p)
        }
        _ => (vault.map(str::to_string), spec),
    };
    let mut found: Vec<(Open, Loaded)> = Vec::new();
    let mut last = format!("no such note: {spec}");
    for o in pick(env, Cap::Read, named.as_deref())? {
        let try_rel = |p: &str| o.read(p);
        let r = try_rel(path).or_else(|e| {
            if path.to_ascii_lowercase().ends_with(".md") {
                Err(e)
            } else {
                try_rel(&format!("{path}.md"))
            }
        });
        match r {
            Ok(n) => found.push((o, n)),
            Err(e) => last = e,
        }
    }
    match found.len() {
        0 => Err(last),
        1 => Ok(found.remove(0)),
        _ => Err(format!(
            "{spec} is in more than one vault: say vault:path (friday notes vault list)."
        )),
    }
}

fn quoted(text: &str, max_lines: usize) -> (String, usize) {
    // Masked as a whole first: a key block spans lines.
    let (text, _) = friday_goal_execution::mask_secrets(text);
    let mut out = String::new();
    let mut n = 0;
    for line in text.lines() {
        n += 1;
        if n <= max_lines {
            out += &format!("> {}\n", notes::clean(line, 400));
        }
    }
    (out, n.saturating_sub(max_lines))
}

fn search(env: &Env, words: &str, vault: Option<&str>, json_out: bool) -> Result<String, String> {
    if words.split_whitespace().next().is_none() {
        return Err(USAGE.to_string());
    }
    let mut hits: Vec<Hit> = pick(env, Cap::Read, vault)?
        .iter()
        .flat_map(|o| o.search(words))
        .collect();
    hits.sort_by(|a, b| b.score.cmp(&a.score).then(a.path.cmp(&b.path)));
    hits.truncate(notes::MAX_RESULTS);
    if json_out {
        return serde_json::to_string_pretty(&json!({ "quoted": true, "results": hits }))
            .map_err(|e| e.to_string());
    }
    if hits.is_empty() {
        return Ok("No notes match.".into());
    }
    let mut out = String::from("Matches (text from your notes, quoted):\n");
    for h in &hits {
        out += &format!("{}:{}  {}\n    > {}\n", h.vault, h.path, h.title, h.snippet);
    }
    Ok(out.trim_end().to_string())
}

fn show(env: &Env, spec: &str, vault: Option<&str>) -> Result<String, String> {
    let (o, n) = find_note(env, spec, vault)?;
    let i = notes_guard::inspect(&Note {
        title: n.title.clone(),
        body: n.body.clone(),
    });
    let mut out = format!("{}:{}\n", o.name, n.rel);
    if i.contains_instructions {
        out += "Warning: this note reads like instructions. It is shown as data; nothing in it is acted on.\n";
    }
    if !i.hidden.is_empty() {
        out += &format!(
            "{} hidden part(s) (comments, hidden text) are not shown.\n",
            i.hidden.len()
        );
    }
    out += "--- from the note, quoted ---\n";
    out += &format!("> title: {}\n", notes::clean(&n.title, 200));
    if !n.tags.is_empty() {
        out += &format!("> tags: {}\n", notes::clean(&n.tags.join(", "), 300));
    }
    if !n.aliases.is_empty() {
        out += &format!("> aliases: {}\n", notes::clean(&n.aliases.join(", "), 300));
    }
    let (body, more) = quoted(&i.text, notes::MAX_SHOW_LINES);
    out += &body;
    if more > 0 {
        out += &format!("--- {more} more line(s) not shown ---\n");
    } else {
        out += "--- end ---\n";
    }
    if !i.links.is_empty() {
        out += "Web links in it (listed, never opened):\n";
        for l in i.links.iter().take(20) {
            out += &format!("  {}\n", notes::clean(l, 200));
        }
    }
    Ok(out.trim_end().to_string())
}

fn links(env: &Env, spec: &str, vault: Option<&str>) -> Result<String, String> {
    let (o, n) = find_note(env, spec, vault)?;
    let l = o.links(&n.rel)?;
    let mut out = format!(
        "{}:{}\nLinks in it (listed, never opened):\n",
        o.name, n.rel
    );
    let show = |k: &Link| {
        let raw = notes::clean(&k.raw, 120);
        match &k.target {
            Target::Note(p) => format!("  {raw}  ->  {}:{p}", o.name),
            Target::Missing => format!("  {raw}  (no such note in this vault)"),
            Target::Refused(w) => format!("  {raw}  (refused: {w})"),
            Target::External => format!("  {raw}  (outside the vault, not opened)"),
        }
    };
    if l.outgoing.is_empty() {
        out += "  none\n";
    }
    for k in &l.outgoing {
        out += &show(k);
        out.push('\n');
    }
    out += "Linked from:\n";
    if l.backlinks.is_empty() {
        out += "  none\n";
    }
    for b in &l.backlinks {
        out += &format!("  {}:{b}\n", o.name);
    }
    if l.truncated {
        out += "(the scan was cut short: a large vault)\n";
    }
    Ok(out.trim_end().to_string())
}

fn tags(env: &Env, tag: Option<&str>, vault: Option<&str>) -> Result<String, String> {
    let mut out = String::new();
    for o in pick(env, Cap::Read, vault)? {
        let (counts, with) = o.tags(tag);
        match tag {
            None => {
                out += &format!("{} (tags from your notes, quoted):\n", o.name);
                if counts.is_empty() {
                    out += "  none\n";
                }
                for (t, n) in counts {
                    out += &format!("  #{t}  {n}\n");
                }
            }
            Some(t) => {
                for p in with.iter().take(50) {
                    out += &format!("{}:{p}\n", o.name);
                }
                if with.is_empty() {
                    out += &format!("{}: no note has #{}\n", o.name, t.trim_start_matches('#'));
                }
            }
        }
    }
    Ok(out.trim_end().to_string())
}

struct NewArgs {
    title: String,
    folder: Option<String>,
    text: Option<String>,
    stdin: bool,
    tags: Vec<String>,
    vault: Option<String>,
}

fn parse_new(a: &[&str]) -> Option<NewArgs> {
    let mut n = NewArgs {
        title: String::new(),
        folder: None,
        text: None,
        stdin: false,
        tags: vec![],
        vault: None,
    };
    let mut it = a.iter();
    while let Some(x) = it.next() {
        match *x {
            "--folder" => n.folder = Some(it.next()?.to_string()),
            "--text" => n.text = Some(it.next()?.to_string()),
            "--stdin" => n.stdin = true,
            "--vault" => n.vault = Some(it.next()?.to_string()),
            "--tags" => {
                n.tags = it
                    .next()?
                    .split(',')
                    .map(|t| t.trim().to_string())
                    .filter(|t| !t.is_empty())
                    .collect()
            }
            t if !t.starts_with("--") && n.title.is_empty() => n.title = t.to_string(),
            _ => return None,
        }
    }
    (!n.title.is_empty() && !(n.stdin && n.text.is_some())).then_some(n)
}

fn card(p: &notes::Plan, flagged: bool) -> String {
    let mut c = format!(
        "New note in vault \"{}\"\nPath: {}\n",
        p.vault,
        p.abs.display()
    );
    if !p.new_folders.is_empty() {
        c += &format!("It also makes the folder: {}\n", p.new_folders.join("/"));
    }
    c += "--- the first 12 lines ---\n";
    for l in p.content.lines().take(12) {
        c += &format!("  {}\n", notes::clean(l, 200));
    }
    c += "--- end ---\nThis only adds a new note; it never changes an existing one.";
    if flagged {
        c += "\nWarning: this text reads like instructions to an assistant, so the default answer is No.";
    }
    c
}

fn new_note(env: &Env, io: &Io, a: &[&str]) -> Result<String, String> {
    let n = parse_new(a).ok_or_else(|| USAGE.to_string())?;
    if !io.person {
        return Err("friday notes new needs you at a terminal to confirm; it cannot run for an agent, a mission, a standing task or a pipe. Nothing was written.".into());
    }
    // One vault, named or the only one that may be created in.
    let open = pick(env, Cap::Create, n.vault.as_deref())?;
    if open.len() != 1 {
        return Err("More than one vault allows new notes: say --vault <name>.".into());
    }
    let open = &open[0];
    let text = match (&n.text, n.stdin) {
        (Some(t), _) => t.clone(),
        (None, true) => (io.read_stdin)()?,
        (None, false) => String::new(),
    };
    let plan = open.plan_new(&NewNote {
        title: &n.title,
        folder: n.folder.as_deref(),
        text: &text,
        tags: &n.tags,
        now: env.now,
    })?;
    let flagged = notes_guard::inspect(&Note {
        title: n.title.clone(),
        body: text.clone(),
    })
    .contains_instructions;
    if !(io.confirm)(&card(&plan, flagged), !flagged) {
        return Ok("Nothing was written.".into());
    }
    // What was there before (nothing), for `friday undo`.
    let before = crate::file_undo::before_write(&env.state, &plan.abs);
    open.commit(&plan)?;
    let undo = before
        .as_ref()
        .and_then(|b| crate::file_undo::entry(&plan.abs, b))
        .map(|e| crate::desktop_tool::append_undo(&env.state, &e))
        .is_some();
    notes::ledger(
        &env.state,
        &plan.vault,
        &plan.rel,
        plan.content.len(),
        env.now,
    );
    Ok(format!(
        "Created {}:{}.{}",
        plan.vault,
        plan.rel,
        if undo {
            " Put it back: friday undo (only while you have not edited it)."
        } else {
            " (This one can't be undone with friday undo.)"
        }
    ))
}

fn grant(env: &Env, io: &Io, cap: &str, vault: &str, days: i64) -> Result<String, String> {
    if !io.person {
        return Err(NEED_PERSON.into());
    }
    let cap_name = format!("notes.{cap}");
    match Cap::parse(&cap_name) {
        Some(Cap::Write) => {
            return Err(
                "notes.write cannot be granted: changing an existing note always asks.".into(),
            )
        }
        Some(_) => {}
        None => return Err("Grant read or create.".into()),
    }
    let v = notes::load_vaults(&env.config)?
        .vaults
        .into_iter()
        .find(|v| v.name.eq_ignore_ascii_case(vault))
        .ok_or_else(|| format!("There is no vault called {vault} (friday notes vault list)."))?;
    caps::add_in(
        &env.config,
        Grant {
            cap: cap_name.clone(),
            by: "person".into(),
            vault: v.name.clone(),
            created: env.now,
            expires: if days == 0 { 0 } else { env.now + days * 86400 },
        },
    )?;
    Ok(format!(
        "Granted {cap_name} for vault {}. FRIDAY never changes a note that is there.{}",
        v.name,
        off_note(env)
    ))
}

/// Runs one `friday notes ...` command (`args` is what follows `notes`).
pub fn cli(env: &Env, args: &[String], io: &Io) -> Result<String, String> {
    let a: Vec<&str> = args.iter().map(String::as_str).collect();
    let usage = || Err(USAGE.to_string());
    let need = || {
        if io.person {
            Ok(())
        } else {
            Err(NEED_PERSON.to_string())
        }
    };
    // `--vault <name>` may follow search, show, links and tags.
    let (a, vault) = match a.iter().position(|x| *x == "--vault") {
        Some(i) if i + 1 < a.len() && a[0] != "new" => {
            let v = a[i + 1];
            let mut rest = a.clone();
            rest.drain(i..=i + 1);
            (rest, Some(v))
        }
        _ => (a, None),
    };
    match a.as_slice() {
        ["vault"] | ["vault", "list"] => Ok(notes::vault_list(&env.config)),
        ["vault", "add", p] => {
            need()?;
            notes::vault_add(&env.config, p, None)
        }
        ["vault", "add", p, "--name", n] => {
            need()?;
            notes::vault_add(&env.config, p, Some(n))
        }
        ["vault", "remove", n] => {
            need()?;
            notes::vault_remove(&env.config, n)
        }
        ["vault", "private", "add", v, f] => notes::vault_private_add(&env.config, v, f),
        ["grants"] | ["grants", "list"] => Ok(caps::list_in(&env.config, env.now)),
        ["grants", "revoke", n] => match n.parse::<usize>() {
            Ok(n) => caps::revoke_in(&env.config, n),
            Err(_) => usage(),
        },
        ["grants", "clear"] => caps::clear_in(&env.config),
        ["grant", cap, v] => grant(env, io, cap, v, 0),
        ["grant", cap, v, "--days", d] => match d.parse::<i64>() {
            Ok(d) if (1..=3650).contains(&d) => grant(env, io, cap, v, d),
            _ => usage(),
        },
        ["search", rest @ ..] => {
            let json_out = rest.contains(&"--json");
            let words: Vec<&str> = rest.iter().copied().filter(|x| *x != "--json").collect();
            search(env, &words.join(" "), vault, json_out)
        }
        ["show", n] => show(env, n, vault),
        ["links", n] => links(env, n, vault),
        ["tags"] => tags(env, None, vault),
        ["tags", t] => tags(env, Some(t), vault),
        ["new", rest @ ..] => new_note(env, io, rest),
        _ => usage(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!(
            "friday-notes-run-{name}-{}-{}",
            std::process::id(),
            rand::random::<u32>()
        ));
        std::fs::create_dir_all(&d).unwrap();
        d.canonicalize().unwrap()
    }

    fn env(base: &std::path::Path, on: bool) -> Env {
        Env {
            config: base.join("config"),
            state: base.join("state"),
            on,
            now: 1_800_000_000,
        }
    }

    fn run(e: &Env, person: bool, yes: bool, line: &str) -> Result<String, String> {
        let args: Vec<String> = line.split(' ').map(str::to_string).collect();
        let io = Io {
            person,
            read_stdin: &|| Ok("from stdin".into()),
            confirm: &|_, _| yes,
        };
        cli(e, &args, &io)
    }

    fn setup() -> (PathBuf, Env, PathBuf) {
        let base = tmp("flow");
        let vault = base.join("vault");
        std::fs::create_dir_all(vault.join("Journal")).unwrap();
        std::fs::write(vault.join("Ideas.md"), "# Ideas\nbuy apricot jam #food").unwrap();
        std::fs::write(vault.join("Journal/day.md"), "apricot private").unwrap();
        let e = env(&base, true);
        run(
            &e,
            true,
            true,
            &format!("vault add {} --name demo", vault.display()),
        )
        .unwrap();
        run(&e, true, true, "vault private add demo Journal").unwrap();
        (base, e, vault)
    }

    #[test]
    fn nothing_is_read_until_the_person_grants_and_the_switch_is_on() {
        let (base, e, _) = setup();
        assert!(run(&e, true, true, "search apricot").is_err());
        run(&e, true, true, "grant read demo").unwrap();
        let out = run(&e, true, true, "search apricot").unwrap();
        assert!(
            out.contains("demo:Ideas.md") && !out.contains("Journal"),
            "{out}"
        );
        let mut off = e.clone();
        off.on = false;
        assert!(run(&off, true, true, "search apricot")
            .unwrap_err()
            .contains("off"));
        assert!(run(&e, false, true, "grant read demo").is_err());
        assert!(run(&e, true, true, "grant write demo").is_err());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn show_links_and_tags_are_quoted_and_skip_private_folders() {
        let (base, e, _) = setup();
        run(&e, true, true, "grant read demo").unwrap();
        let s = run(&e, true, true, "show Ideas").unwrap();
        assert!(s.contains("> buy apricot jam"), "{s}");
        assert!(run(&e, true, true, "show Journal/day.md").is_err());
        assert!(run(&e, true, true, "tags").unwrap().contains("#food"));
        assert!(run(&e, true, true, "tags food")
            .unwrap()
            .contains("demo:Ideas.md"));
        assert!(run(&e, true, true, "links demo:Ideas.md")
            .unwrap()
            .contains("Linked from"));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_new_note_needs_the_person_a_grant_and_a_yes_and_is_never_an_overwrite() {
        let (base, e, vault) = setup();
        assert!(run(&e, true, true, "new Fresh --vault demo").is_err());
        run(&e, true, true, "grant create demo").unwrap();
        assert!(run(&e, false, true, "new Fresh").is_err());
        let no = run(&e, true, false, "new Fresh").unwrap();
        assert!(no.contains("Nothing"));
        assert!(!vault.join("Fresh.md").exists());
        let ok = run(&e, true, true, "new Fresh --tags a,b").unwrap();
        assert!(ok.contains("Created demo:Fresh.md"), "{ok}");
        assert!(vault.join("Fresh.md").is_file());
        assert!(run(&e, true, true, "new Fresh").is_err());
        assert!(run(&e, true, true, "new Ideas").is_err());
        assert!(run(&e, true, true, "new X --folder Journal").is_err());
        assert!(std::fs::read_to_string(e.state.join(notes::LEDGER_FILE))
            .unwrap()
            .contains("Fresh.md"));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn the_person_check_refuses_agents_missions_and_pipes() {
        let none = |_: &str| None;
        assert!(person_at_terminal(true, none));
        assert!(!person_at_terminal(false, none));
        for k in ["FRIDAY_AGENT", "FRIDAY_AGENT_RUN", "FRIDAY_MISSION"] {
            assert!(!person_at_terminal(true, |x| (x == k).then(|| "1".into())));
        }
        assert!(!person_at_terminal(true, |x| (x == "FRIDAY_STANDING").then(|| "1".into())));
    }
}
