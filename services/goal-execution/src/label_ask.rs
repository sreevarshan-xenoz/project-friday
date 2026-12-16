//! A short click command that names a control by its label ("click Export as
//! PDF", "press Save", "toggle Dark mode").
//!
//! The planner routes such an ask to desktop control, and the desktop tool
//! (`friday-mobile`) runs the same parse, so what is routed there is what it can
//! do. The grammar is small and closed; everything else is not parsed and goes
//! the way it always did. Design: `docs/roadmap/exact-label-fast-path.md`.
//!
//! `[hey friday|friday] [please|can you|could you|would you|will you] <verb> [on]
//! [the|a|an] <label> [button|link|tab|checkbox|check box|menu item|toggle|switch]
//! [please]`

/// What the leading verb asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verb {
    /// click, press, tap, hit, push.
    Click,
    /// open.
    Open,
    /// select, choose.
    Select,
    /// toggle, switch: a click on a toggle-like control.
    Toggle,
    /// check: would need to know whether the box is ticked.
    Check,
    /// uncheck: likewise.
    Uncheck,
}

/// A parsed command: the verb and the label as the person typed it (quotes,
/// "the" and a trailing "button" taken off).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ask {
    pub verb: Verb,
    pub label: String,
    /// The label with the kind word still on it ("Copy link" for "press Copy
    /// link"), when one was taken off: a control may be called exactly that, so
    /// both are tried.
    pub with_kind: Option<String>,
    /// Whether the planner sends this ask to desktop control by itself: it
    /// leads with click, press or toggle, or with select and a label of at most
    /// three words. The others ("open Downloads", "tap water temperature",
    /// "push the changes to github") keep the routes they already had and
    /// reach the desktop tool only where they went before.
    pub routes: bool,
}

/// The most words and characters a label may have.
const MAX_WORDS: usize = 8;
const MAX_CHARS: usize = 60;
/// The longest whole ask looked at, in characters.
const MAX_ASK: usize = 120;

const POLITE: [&str; 5] = ["hey friday", "friday", "please", "can you", "could you"];
const POLITE_MORE: [&str; 2] = ["would you", "will you"];

fn verb_of(word: &str) -> Option<Verb> {
    Some(match word {
        "click" | "press" | "tap" | "hit" | "push" => Verb::Click,
        "open" => Verb::Open,
        "select" | "choose" => Verb::Select,
        "toggle" | "switch" => Verb::Toggle,
        "check" => Verb::Check,
        "uncheck" => Verb::Uncheck,
        _ => return None,
    })
}

/// Words that may follow the label and name the kind of control.
const KIND_WORDS: [&str; 6] = ["button", "link", "tab", "checkbox", "toggle", "switch"];

/// Strips `prefix` (and the space after it) when `text` starts with it as whole words.
fn strip_words<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    let head = text.get(..prefix.len())?;
    if !head.eq_ignore_ascii_case(prefix) {
        return None;
    }
    let rest = &text[prefix.len()..];
    match rest.chars().next() {
        None => Some(rest),
        Some(c) if c.is_whitespace() || c == ',' => Some(rest.trim_start_matches([',', ' '])),
        Some(_) => None,
    }
}

fn unquote(label: &str) -> &str {
    let l = label.trim();
    for (open, close) in [
        ('"', '"'),
        ('\'', '\''),
        ('`', '`'),
        ('\u{201c}', '\u{201d}'),
        ('\u{2018}', '\u{2019}'),
    ] {
        if let Some(inner) = l.strip_prefix(open).and_then(|r| r.strip_suffix(close)) {
            return inner.trim();
        }
    }
    l
}

/// The command in `text`, or `None` when it is not exactly one short click
/// command (a question, a longer instruction, a label that is too long).
pub fn parse(text: &str) -> Option<Ask> {
    let text = text.trim();
    if text.is_empty() || text.chars().count() > MAX_ASK || text.contains(['\n', '\r']) {
        return None;
    }
    // A sentence's end ("click Save.", "press Send!") is not part of the label.
    let mut s = text.trim_end_matches(['.', '!', '\u{2026}', ' ']);
    'again: loop {
        for p in POLITE.iter().chain(POLITE_MORE.iter()) {
            if let Some(r) = strip_words(s, p) {
                s = r;
                continue 'again;
            }
        }
        break;
    }
    // Politeness at the end too ("click Save please").
    let s = s
        .strip_suffix(" please")
        .or_else(|| s.strip_suffix(", please"))
        .unwrap_or(s)
        .trim();
    let (first, rest) = s.split_once(char::is_whitespace)?;
    let first = first.to_lowercase();
    let verb = verb_of(&first)?;
    let mut rest = rest.trim();
    // "click on the Save button"; a word left alone is the label ("press A").
    if let Some(r) = strip_words(rest, "on").filter(|r| !r.is_empty()) {
        rest = r;
    }
    for article in ["the", "a", "an"] {
        if let Some(r) = strip_words(rest, article).filter(|r| !r.is_empty()) {
            rest = r;
            break;
        }
    }
    let mut label = unquote(rest).to_string();
    // The kind of control, after the label: "Save button", "Dark mode toggle".
    // Only when something is left: "click button" has the label "button".
    let lower = label.to_lowercase();
    let words: Vec<&str> = lower.split_whitespace().collect();
    let kind_len = match words.as_slice() {
        [.., "menu", "item"] | [.., "check", "box"] => 2,
        [.., last] if KIND_WORDS.contains(last) => 1,
        _ => 0,
    };
    let mut with_kind = None;
    if kind_len > 0 && words.len() > kind_len {
        let keep: Vec<&str> = label.split_whitespace().collect();
        with_kind = Some(keep.join(" "));
        label = keep[..keep.len() - kind_len].join(" ");
        label = unquote(&label).to_string();
    }
    let count = label.split_whitespace().count();
    if count == 0
        || count > MAX_WORDS
        || label.chars().count() > MAX_CHARS
        || label.contains(['.', ',', ';', ':', '?', '!', '\n', '"'])
        || matches!(
            label.to_lowercase().as_str(),
            "it" | "this" | "that" | "here" | "there" | "the" | "on"
        )
    {
        // A dot inside a label ("v2.0", "file.txt") is a name for the model, and a
        // comma or a question is a sentence, not a command.
        return None;
    }
    let routes = match first.as_str() {
        "click" | "press" | "toggle" => true,
        "select" => count <= 3,
        _ => false,
    };
    Some(Ask {
        verb,
        label: label.split_whitespace().collect::<Vec<_>>().join(" "),
        with_kind,
        routes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(text: &str) -> Option<(Verb, String)> {
        parse(text).map(|a| (a.verb, a.label))
    }

    #[test]
    fn plain_commands() {
        assert_eq!(
            p("click Export as PDF"),
            Some((Verb::Click, "Export as PDF".into()))
        );
        assert_eq!(p("press Save"), Some((Verb::Click, "Save".into())));
        assert_eq!(p("tap OK"), Some((Verb::Click, "OK".into())));
        assert_eq!(p("hit Apply"), Some((Verb::Click, "Apply".into())));
        assert_eq!(p("push Start"), Some((Verb::Click, "Start".into())));
        assert_eq!(p("open Downloads"), Some((Verb::Open, "Downloads".into())));
        assert_eq!(
            p("select Settings"),
            Some((Verb::Select, "Settings".into()))
        );
        assert_eq!(p("choose Display"), Some((Verb::Select, "Display".into())));
        assert_eq!(
            p("toggle Dark mode"),
            Some((Verb::Toggle, "Dark mode".into()))
        );
        assert_eq!(p("switch Wi-Fi"), Some((Verb::Toggle, "Wi-Fi".into())));
        assert_eq!(
            p("check Remember me"),
            Some((Verb::Check, "Remember me".into()))
        );
        assert_eq!(
            p("uncheck Remember me"),
            Some((Verb::Uncheck, "Remember me".into()))
        );
    }

    #[test]
    fn fillers_and_kind_words() {
        let save = Some((Verb::Click, "Save".to_string()));
        assert_eq!(p("click the Save button"), save);
        assert_eq!(p("click on the Save button"), save);
        assert_eq!(p("please click Save"), save);
        assert_eq!(p("Can you press the Save button please"), save);
        assert_eq!(p("hey Friday, click Save."), save);
        assert_eq!(p("click \"Save\""), save);
        assert_eq!(p("click the 'Save' button"), save);
        assert_eq!(p("click the \u{201c}Save\u{201d} button!"), save);
        assert_eq!(p("press a Save button"), save);
        assert_eq!(
            p("select the Dark mode checkbox"),
            Some((Verb::Select, "Dark mode".into()))
        );
        assert_eq!(
            p("click the Open menu item"),
            Some((Verb::Click, "Open".into()))
        );
        assert_eq!(
            p("click the Remember me check box"),
            Some((Verb::Click, "Remember me".into()))
        );
        assert_eq!(p("click the Help link"), Some((Verb::Click, "Help".into())));
        assert_eq!(
            p("select the Settings tab"),
            Some((Verb::Select, "Settings".into()))
        );
        assert_eq!(
            p("click   the   Export   as   PDF   button"),
            Some((Verb::Click, "Export as PDF".into()))
        );
    }

    #[test]
    fn a_kind_word_alone_is_the_label() {
        assert_eq!(p("click button"), Some((Verb::Click, "button".into())));
        assert_eq!(p("click the tab"), Some((Verb::Click, "tab".into())));
    }

    #[test]
    fn not_a_command() {
        for t in [
            "",
            "click",
            "click the",
            "what does Save do",
            "where is the Save button",
            "how do I click Save?",
            "save the file",
            "pause the music",
            "I want to click Save",
            "clickable",
            "pressing Save",
            "open",
        ] {
            assert_eq!(parse(t), None, "{t:?}");
        }
    }

    #[test]
    fn a_sentence_with_other_clauses_is_not_a_command() {
        assert_eq!(parse("click Save, then close the window"), None);
        assert_eq!(parse("press Save. Then quit"), None);
        assert_eq!(parse("click Save; open Settings"), None);
        assert_eq!(parse("click Save?"), None);
        assert_eq!(parse("click Save\nand close"), None);
    }

    #[test]
    fn a_long_label_is_not_a_command() {
        assert_eq!(
            parse("click the very long label that goes on and on and on forever"),
            None
        );
        let long = "x".repeat(61);
        assert_eq!(parse(&format!("click {long}")), None);
        // Eight words are still one label (it just matches nothing, usually).
        assert!(parse("click one two three four five six seven eight").is_some());
        assert_eq!(
            parse("click one two three four five six seven eight nine"),
            None
        );
    }

    #[test]
    fn a_compound_ask_is_a_label_that_matches_nothing() {
        // Not rejected by the parser: "and" is part of a label ("Save and Close"),
        // and a compound simply names no control, so the model gets it.
        assert_eq!(
            p("click Save and Close"),
            Some((Verb::Click, "Save and Close".into()))
        );
        assert_eq!(
            p("click save and then close"),
            Some((Verb::Click, "save and then close".into()))
        );
    }

    #[test]
    fn a_dot_inside_a_name_is_left_to_the_model() {
        assert_eq!(parse("open notes.txt"), None);
        assert_eq!(parse("click v2.0"), None);
        // An ending dot or ellipsis is not part of the label.
        assert_eq!(p("click Save as..."), Some((Verb::Click, "Save as".into())));
        assert_eq!(
            p("click Save as\u{2026}"),
            Some((Verb::Click, "Save as".into()))
        );
    }

    #[test]
    fn only_some_verbs_route_to_desktop_control() {
        let routes = |t: &str| parse(t).map(|a| a.routes);
        for t in [
            "click Save",
            "press Save",
            "select Settings",
            "toggle Dark mode",
        ] {
            assert_eq!(routes(t), Some(true), "{t}");
        }
        for t in [
            "open Downloads",
            "tap water temperature",
            "select all rows where the age is over 30",
            "hit Apply",
            "push the changes to github",
            "choose Display",
            "switch Wi-Fi",
            "check Remember me",
        ] {
            assert_eq!(routes(t), Some(false), "{t}");
        }
    }

    #[test]
    fn pronouns_and_lone_articles_are_not_labels() {
        for t in [
            "click it",
            "press this",
            "click that",
            "click here",
            "click the",
            "click on",
        ] {
            assert_eq!(parse(t), None, "{t:?}");
        }
        assert_eq!(p("press A"), Some((Verb::Click, "A".into())));
    }
}
