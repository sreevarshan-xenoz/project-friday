//! The stale-plan guard. When the model has chosen a click, a typed text or a
//! key press, the screen may have changed while it was thinking (a dialog,
//! another window in front, a page that moved on), and the step would land on
//! the wrong thing. So a cheap fingerprint of what the step depends on is
//! taken when the model is asked, and again just before the step runs; if it
//! moved in a way that matters, the step is not done.
//!
//! The fingerprint is the window in front (app, title) and the window's named
//! controls (role, name): the same data "show me where" reads, never a
//! screenshot, pixels or a value, with passwords, card fields, list items,
//! documents and text fields left out as there. It lives in memory for one
//! step and is never sent anywhere. Switch `stale-plan-guard` (on by default:
//! it only ever stops an action, never does one). Without a control source
//! (no accessibility tree to read) the guard is silently off.
//!
//! What counts: a different app or window title (letters only, so a clock, a
//! counter or a progress percent in the title is not a change), the control
//! the step names gone or changed, a dialog's buttons appearing, or more than
//! half of the controls different. A clock, a progress bar, a tooltip or one
//! label changing is cosmetic and passes.

use std::collections::HashSet;

use crate::show_me::{capture_all, clean, ControlSource, Snapshot};

/// Roles that change by themselves while nobody touches anything.
const NOISY_ROLES: &[&str] = &[
    "progress", "spinner", "timer", "tooltip", "tool tip", "status", "clock",
];

/// Names a dialog's buttons carry. Two of them appearing at once is a dialog.
const DIALOG_WORDS: &[&str] = &[
    "ok",
    "cancel",
    "yes",
    "no",
    "allow",
    "block",
    "accept",
    "decline",
    "dismiss",
    "discard",
    "dont save",
    "not now",
];

/// The longest a window title or control name is in a sentence, in characters.
const SHOWN: usize = 60;

/// The text of a title or a name that matters: its letters, lowercase, single
/// spaces. Digits and punctuation (times, counts, percents) don't count.
fn plain(text: &str) -> String {
    text.to_lowercase()
        .chars()
        .map(|c| if c.is_alphabetic() { c } else { ' ' })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// A control's name as compared: its letters, or, when it has none ("10:30",
/// "2026"), its letters and digits, so such a control is still watched.
fn name_key(text: &str) -> String {
    let letters = plain(text);
    if !letters.is_empty() {
        return letters;
    }
    text.to_lowercase()
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct Entry {
    path: String,
    role: String,
    name: String,
}

impl Entry {
    fn same_control(&self, other: &Entry) -> bool {
        self.role == other.role && self.name == other.name
    }
}

/// What a step acts on, from its parameters (`path` and/or `name`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Target {
    pub path: Option<String>,
    pub name: Option<String>,
    /// The control's role, when the step knows it (the fast path does): a name
    /// found twice is told apart by it.
    pub role: Option<String>,
}

impl Target {
    pub fn from_params(params: &serde_json::Value) -> Self {
        let text = |k: &str| {
            params
                .get(k)
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
        };
        Target {
            path: text("path"),
            name: text("name").or_else(|| text("label")),
            role: None,
        }
    }
}

/// How the screen moved.
#[derive(Debug, Clone, PartialEq)]
pub enum Change {
    /// Another app or window is in front: `(was, now)`, as titles.
    Window(String, String),
    /// The control the step names is gone or is another one now.
    Control,
    /// A dialog's buttons appeared.
    Dialog,
    /// More than half of the controls are different.
    Contents,
}

impl Change {
    /// One plain sentence for the person. `doing` is "clicking", "typing" or
    /// "pressing a key"; `private` leaves titles out (a private window's title
    /// is its own business).
    pub fn sentence(&self, doing: &str, private: bool) -> String {
        let what = match self {
            Change::Window(was, now) if !private && !was.is_empty() && !now.is_empty() => {
                format!("The window changed since I planned this (it was '{was}', now '{now}')")
            }
            Change::Window(..) => "The window changed since I planned this".to_string(),
            Change::Control => {
                "The control I meant to use is gone or has changed since I planned this".to_string()
            }
            Change::Dialog => "A dialog appeared since I planned this".to_string(),
            Change::Contents => "The window's contents changed since I planned this".to_string(),
        };
        format!("{what}, so I stopped before {doing}.")
    }

    /// A short label with no title in it, for the action log.
    pub fn kind(&self) -> &'static str {
        match self {
            Change::Window(..) => "window changed",
            Change::Control => "control gone or changed",
            Change::Dialog => "dialog appeared",
            Change::Contents => "contents changed",
        }
    }
}

/// What to do about a step that was stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Next {
    /// Tell the model, which plans again from the new state.
    Replan,
    /// Ask the person (the same question card as any other step).
    Ask,
    /// End the task with the sentence.
    Stop,
}

/// Re-plan once when the person's level lets FRIDAY go on by itself; where
/// every step asks (`ask-all`, text from outside the request) it asks; a
/// standing task has nobody to ask, and a second stop in one task ends it.
pub fn next(asks_everything: bool, scheduled: bool, replanned: bool) -> Next {
    if scheduled {
        Next::Stop
    } else if asks_everything {
        Next::Ask
    } else if replanned {
        Next::Stop
    } else {
        Next::Replan
    }
}

/// The verb in the sentence: "before clicking".
pub fn doing(verb: &str) -> &'static str {
    match verb {
        "ui_type_text" | "type_text" => "typing",
        "key" => "pressing a key",
        _ => "clicking",
    }
}

#[derive(Debug, Clone)]
pub struct Fingerprint {
    app: String,
    title: String,
    /// The title as shown to the person: masked, one line, cut.
    shown: String,
    entries: Vec<Entry>,
}

impl Fingerprint {
    /// Reads the window in front now. `None` when the source has nothing to
    /// read (no accessibility tree): the guard is off for that step.
    pub async fn take(source: &dyn ControlSource) -> Option<Fingerprint> {
        source.snapshot().await.map(Fingerprint::from_snapshot)
    }

    pub fn from_snapshot(s: Snapshot) -> Fingerprint {
        let kept = capture_all(s.controls).listed;
        let entries = kept
            .into_iter()
            .map(|l| l.control)
            .filter(|c| {
                let role = c.role.to_lowercase().replace(['_', '-'], " ");
                !NOISY_ROLES.iter().any(|n| role.contains(n))
            })
            .filter_map(|c| {
                let name = name_key(&c.name);
                (!name.is_empty()).then(|| Entry {
                    path: c.path,
                    role: c.role.to_lowercase(),
                    name,
                })
            })
            .collect();
        let shown = clean(&s.title).0.chars().take(SHOWN).collect();
        Fingerprint {
            app: s.app.to_lowercase(),
            title: plain(&s.title),
            shown,
            entries,
        }
    }

    /// The app whose window this was, for a card to be bound to (K8): the window title is
    /// left out on purpose, it changes by itself (an unread count, a page loading).
    pub fn target_app(&self) -> Option<String> {
        (!self.app.is_empty()).then(|| self.app.clone())
    }

    fn has_window(&self) -> bool {
        !self.app.is_empty() || !self.title.is_empty()
    }

    fn shown_window(&self) -> String {
        if self.shown.is_empty() {
            self.app.clone()
        } else {
            self.shown.clone()
        }
    }

    /// How `now` differs from this fingerprint in a way that matters to a step
    /// acting on `target`, or `None` when it is still safe to act.
    pub fn moved(&self, now: &Fingerprint, target: &Target) -> Option<Change> {
        if self.has_window() && now.has_window() && (self.app != now.app || self.title != now.title)
        {
            return Some(Change::Window(self.shown_window(), now.shown_window()));
        }
        if self.target_changed(now, target) {
            return Some(Change::Control);
        }
        let before: HashSet<(&str, &str)> = self
            .entries
            .iter()
            .map(|e| (e.role.as_str(), e.name.as_str()))
            .collect();
        let after: HashSet<(&str, &str)> = now
            .entries
            .iter()
            .map(|e| (e.role.as_str(), e.name.as_str()))
            .collect();
        let new = || after.difference(&before);
        if new().filter(|(_, n)| DIALOG_WORDS.contains(n)).count() >= 2 {
            return Some(Change::Dialog);
        }
        let changed = new().count() + before.difference(&after).count();
        if changed >= 4 && changed * 2 > before.len() {
            return Some(Change::Contents);
        }
        None
    }

    /// The control the step names was listed when it was planned and is no
    /// longer there (at that path, when a path was given), or is another now.
    fn target_changed(&self, now: &Fingerprint, target: &Target) -> bool {
        // By its place when that place was in the plan's list, else by its name: an
        // engine that works by refs ("@s1:e5") names a place the list never had.
        let by_path = target
            .path
            .as_ref()
            .filter(|p| self.entries.iter().any(|e| &e.path == *p));
        let planned = match by_path {
            Some(p) => self.entries.iter().find(|e| &e.path == p),
            // By name only when that picks one control: two with the name (or one of
            // another role) cannot say which the step meant, so it is not watched.
            None => target
                .name
                .as_deref()
                .map(name_key)
                .filter(|n| !n.is_empty())
                .and_then(|n| {
                    let role = target.role.as_deref().map(str::to_lowercase);
                    let mut same = self
                        .entries
                        .iter()
                        .filter(|e| e.name == n && role.as_ref().is_none_or(|r| &e.role == r));
                    let one = same.next()?;
                    same.next().is_none().then_some(one)
                }),
        };
        // It was not in what the plan saw: nothing to compare.
        let Some(planned) = planned else { return false };
        let still = match by_path {
            Some(p) => now.entries.iter().find(|e| &e.path == p),
            None => now.entries.iter().find(|e| e.same_control(planned)),
        };
        !still.is_some_and(|e| e.same_control(planned))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::show_me::{Bounds, Control};
    use async_trait::async_trait;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn ctl(path: &str, role: &str, name: &str) -> Control {
        Control {
            path: path.into(),
            role: role.into(),
            name: name.into(),
            parent: "Toolbar".into(),
            parent_window: false,
            app: "app".into(),
        }
    }

    fn fp(app: &str, title: &str, controls: Vec<Control>) -> Fingerprint {
        Fingerprint::from_snapshot(Snapshot {
            app: app.into(),
            title: title.into(),
            controls,
            ..Default::default()
        })
    }

    fn editor() -> Vec<Control> {
        vec![
            ctl("0/0", "MenuItem", "File"),
            ctl("0/1", "MenuItem", "Edit"),
            ctl("0/2", "Button", "Save"),
            ctl("0/3", "Button", "Open"),
            ctl("0/4", "Button", "Undo"),
            ctl("0/5", "Button", "Redo"),
        ]
    }

    fn click(path: &str, name: &str) -> Target {
        Target {
            path: Some(path.into()),
            name: Some(name.into()),
            role: None,
        }
    }

    #[test]
    fn the_same_screen_passes() {
        let a = fp("gedit", "notes.txt - Gedit", editor());
        let b = fp("gedit", "notes.txt - Gedit", editor());
        assert_eq!(a.moved(&b, &click("0/2", "Save")), None);
    }

    #[test]
    fn another_window_in_front_stops_and_names_both() {
        let a = fp("gedit", "notes.txt - Gedit", editor());
        let b = fp("gedit", "Save As", editor());
        let c = a.moved(&b, &click("0/2", "Save")).unwrap();
        assert_eq!(
            c,
            Change::Window("notes.txt - Gedit".into(), "Save As".into())
        );
        assert_eq!(
            c.sentence("clicking", false),
            "The window changed since I planned this (it was 'notes.txt - Gedit', now 'Save As'), so I stopped before clicking."
        );
        // Another app with the same title is another window too.
        let d = fp("firefox", "notes.txt - Gedit", editor());
        assert!(matches!(
            a.moved(&d, &Target::default()),
            Some(Change::Window(..))
        ));
    }

    #[test]
    fn a_private_window_s_title_is_not_in_the_sentence() {
        let c = Change::Window("Bank".into(), "Other".into());
        let s = c.sentence("typing", true);
        assert_eq!(
            s,
            "The window changed since I planned this, so I stopped before typing."
        );
    }

    #[test]
    fn a_clock_a_counter_or_a_percent_in_the_title_passes() {
        let a = fp("mail", "Inbox (3) - 12:03", editor());
        let b = fp("mail", "Inbox (4) - 12:04", editor());
        assert_eq!(a.moved(&b, &click("0/2", "Save")), None);
        let a = fp("get", "Downloading 41%", editor());
        let b = fp("get", "Downloading 42%", editor());
        assert_eq!(a.moved(&b, &Target::default()), None);
    }

    #[test]
    fn the_target_gone_or_another_control_at_its_path_stops() {
        let a = fp("gedit", "t", editor());
        let mut gone = editor();
        gone.remove(2);
        let b = fp("gedit", "t", gone);
        assert_eq!(
            a.moved(&b, &click("0/2", "Save")),
            Some(Change::Control),
            "the path now holds another control"
        );
        // A banner shifted everything by one: the same path is another control.
        let mut shifted = vec![ctl("0/0", "Button", "Dismiss")];
        for (i, c) in editor().into_iter().enumerate() {
            shifted.push(Control {
                path: format!("0/{}", i + 1),
                ..c
            });
        }
        let b = fp("gedit", "t", shifted);
        assert_eq!(a.moved(&b, &click("0/2", "Save")), Some(Change::Control));
        // By name only: the name is gone.
        let named = Target {
            path: None,
            name: Some("Save".into()),
            role: None,
        };
        let mut no_save = editor();
        no_save.remove(2);
        assert_eq!(
            a.moved(&fp("gedit", "t", no_save), &named),
            Some(Change::Control)
        );
        // A step on something that was not listed has nothing to compare.
        assert_eq!(
            a.moved(&b, &click("9/9", "Not listed")),
            None,
            "a target the plan never saw is not a stale one"
        );
    }

    #[test]
    fn a_control_that_moved_but_is_still_there_passes() {
        let a = fp("gedit", "t", editor());
        let b = fp("gedit", "t", editor());
        assert_eq!(a.moved(&b, &click("0/3", "Open")), None);
    }

    #[test]
    fn a_dialog_s_buttons_appearing_stops() {
        let a = fp("page", "Shop", editor());
        let mut with_dialog = editor();
        with_dialog.push(ctl("1/0", "Button", "Cancel"));
        with_dialog.push(ctl("1/1", "Button", "OK"));
        let b = fp("page", "Shop", with_dialog);
        assert_eq!(a.moved(&b, &click("0/2", "Save")), Some(Change::Dialog));
        // One new button alone (a "Close" on a banner) is not a dialog.
        let mut one = editor();
        one.push(ctl("1/0", "Button", "OK"));
        assert_eq!(
            a.moved(&fp("page", "Shop", one), &click("0/2", "Save")),
            None
        );
    }

    #[test]
    fn most_of_the_controls_changing_stops_but_one_label_does_not() {
        let a = fp("app", "t", editor());
        // One control renamed (a hover, a toggle label): cosmetic.
        let mut one = editor();
        one[3] = ctl("0/3", "Button", "Open recent");
        assert_eq!(a.moved(&fp("app", "t", one), &click("0/2", "Save")), None);
        // Another page: every control is new.
        let other = vec![
            ctl("0/0", "Button", "Pay"),
            ctl("0/1", "Button", "Back"),
            ctl("0/2", "Button", "Save"),
            ctl("0/3", "Button", "Apply"),
            ctl("0/4", "Button", "Next"),
            ctl("0/5", "Button", "Help"),
        ];
        assert_eq!(
            a.moved(&fp("app", "t", other), &click("0/2", "Save")),
            Some(Change::Contents)
        );
    }

    #[test]
    fn a_progress_bar_a_spinner_and_a_tooltip_are_not_in_the_fingerprint() {
        let mut with = editor();
        with.push(ctl("2/0", "ProgressBar", "Downloading"));
        with.push(ctl("2/1", "Spinner", "Working"));
        with.push(ctl("2/2", "ToolTip", "Save the file"));
        let a = fp("app", "t", with);
        let b = fp("app", "t", editor());
        assert_eq!(a.moved(&b, &click("0/2", "Save")), None);
        assert_eq!(a.entries.len(), 6);
    }

    #[test]
    fn a_password_field_never_enters_the_fingerprint() {
        let mut with = editor();
        with.push(ctl("3/0", "PasswordText", "Master password"));
        with.push(ctl("3/1", "Button", "Card number"));
        with.push(ctl("3/2", "Entry", "Search"));
        with.push(ctl("3/3", "ListItem", "Payroll.xlsx"));
        let a = fp("app", "t", with);
        assert_eq!(a.entries.len(), 6, "only the editor's own controls");
        let dump = format!("{a:?}").to_lowercase();
        for secret in ["password", "card", "payroll"] {
            assert!(!dump.contains(secret), "{secret} is in the fingerprint");
        }
    }

    #[test]
    fn no_window_names_means_no_window_rule() {
        // A source that can't name the window (both empty) never trips it.
        let a = fp("", "", editor());
        let b = fp("gedit", "Save As", editor());
        assert_eq!(a.moved(&b, &click("0/2", "Save")), None);
    }

    #[test]
    fn what_to_do_follows_the_level() {
        assert_eq!(next(false, false, false), Next::Replan);
        assert_eq!(next(false, false, true), Next::Stop, "once");
        assert_eq!(next(true, false, false), Next::Ask, "ask-all and quoted");
        assert_eq!(next(true, false, true), Next::Ask);
        assert_eq!(next(false, true, false), Next::Stop, "nobody to ask");
        assert_eq!(next(true, true, false), Next::Stop);
    }

    #[test]
    fn the_sentence_says_what_was_about_to_happen() {
        for (verb, word) in [
            ("ui_click", "clicking"),
            ("click", "clicking"),
            ("ui_type_text", "typing"),
            ("type_text", "typing"),
            ("key", "pressing a key"),
        ] {
            assert_eq!(doing(verb), word);
        }
        let s = Change::Dialog.sentence(doing("key"), false);
        assert_eq!(
            s,
            "A dialog appeared since I planned this, so I stopped before pressing a key."
        );
    }

    #[test]
    fn the_target_is_read_from_the_step_s_parameters() {
        let t =
            Target::from_params(&serde_json::json!({"app": "x", "path": "0/1", "label": "Save"}));
        assert_eq!(t, click("0/1", "Save"));
        let t = Target::from_params(&serde_json::json!({"app": "x", "name": " Search "}));
        assert_eq!(
            t,
            Target {
                path: None,
                name: Some("Search".into()),
                role: None,
            }
        );
        assert_eq!(
            Target::from_params(&serde_json::json!({})),
            Target::default()
        );
    }

    /// A source with one snapshot (or none), counting its reads.
    struct Fake {
        reads: AtomicUsize,
        shot: Option<Snapshot>,
    }

    #[async_trait]
    impl ControlSource for Fake {
        async fn controls(&self) -> Option<Vec<Control>> {
            self.snapshot().await.map(|s| s.controls)
        }
        async fn locate(&self, _: &Control) -> Result<Bounds, String> {
            Err("unused".into())
        }
        async fn snapshot(&self) -> Option<Snapshot> {
            self.reads.fetch_add(1, Ordering::SeqCst);
            self.shot.clone()
        }
    }

    #[test]
    fn a_target_named_by_an_engine_ref_is_still_watched_by_its_name() {
        let before = fp("app", "t", editor());
        let target = Target {
            path: Some("@s1:e5".into()),
            name: Some("Save".into()),
            role: None,
        };
        assert_eq!(before.moved(&fp("app", "t", editor()), &target), None);
        let without_save: Vec<Control> =
            editor().into_iter().filter(|c| c.name != "Save").collect();
        assert_eq!(
            before.moved(&fp("app", "t", without_save), &target),
            Some(Change::Control)
        );
    }

    #[test]
    fn a_name_found_twice_is_not_guessed_when_the_path_is_not_in_the_plan() {
        let ref_target = |role: Option<&str>| Target {
            path: Some("@s1:e5".into()),
            name: Some("Save".into()),
            role: role.map(str::to_string),
        };
        // Two controls with the name: the second one vanishes. Which one the step
        // meant is unknown, so nothing is claimed (no false "unchanged" by the first).
        let two = || vec![ctl("0/1", "MenuItem", "Save"), ctl("0/2", "Button", "Save")];
        let before = fp("app", "t", two());
        let one_gone = fp("app", "t", vec![ctl("0/1", "MenuItem", "Save")]);
        assert_eq!(before.moved(&one_gone, &ref_target(None)), None);
        // With the role known, the right one is watched: the Button goes, stopped;
        // the MenuItem closing does not stop a click on the Button.
        assert_eq!(
            before.moved(&one_gone, &ref_target(Some("Button"))),
            Some(Change::Control)
        );
        let menu_closed = fp("app", "t", vec![ctl("0/2", "Button", "Save")]);
        assert_eq!(
            before.moved(&menu_closed, &ref_target(Some("Button"))),
            None
        );
        // A name that is only on a control of another role is not watched.
        let only_menu = fp("app", "t", vec![ctl("0/1", "MenuItem", "Save")]);
        let gone = fp("app", "t", vec![]);
        assert_eq!(only_menu.moved(&gone, &ref_target(Some("Button"))), None);
    }

    #[test]
    fn a_digits_only_control_is_watched() {
        let mk = |label: &str| vec![ctl("0/5", "Button", label), ctl("0/6", "Button", "Other")];
        let before = fp("app", "t", mk("10:30"));
        let target = Target {
            path: Some("0/5".into()),
            name: Some("10:30".into()),
            role: None,
        };
        assert_eq!(before.moved(&fp("app", "t", mk("10:30")), &target), None);
        assert_eq!(
            before.moved(&fp("app", "t", mk("11:00")), &target),
            Some(Change::Control)
        );
    }

    #[test]
    fn a_control_past_the_eightieth_is_watched_too() {
        let many = |skip: Option<usize>| -> Vec<Control> {
            (0..120)
                .filter(|i| Some(*i) != skip)
                .map(|i| ctl(&format!("0/{i}"), "Button", &format!("Control {i}")))
                .collect()
        };
        let before = fp("app", "t", many(None));
        // Unchanged: the 101st is where it was, so the step may go on.
        assert_eq!(
            before.moved(&fp("app", "t", many(None)), &click("0/100", "Control 100")),
            None
        );
        // Gone: stopped, though it is far past where a list for a model is cut.
        assert_eq!(
            before.moved(
                &fp("app", "t", many(Some(100))),
                &click("0/100", "Control 100")
            ),
            Some(Change::Control)
        );
    }

    #[tokio::test]
    async fn a_fingerprint_is_taken_from_a_control_source() {
        let src = Fake {
            reads: AtomicUsize::new(0),
            shot: Some(Snapshot {
                app: "gedit".into(),
                title: "t".into(),
                controls: editor(),
                ..Default::default()
            }),
        };
        let f = Fingerprint::take(&src).await.unwrap();
        assert_eq!(f.entries.len(), 6);
        // A source with nothing to read: no fingerprint, the guard is off.
        let none = Fake {
            reads: AtomicUsize::new(0),
            shot: None,
        };
        assert!(Fingerprint::take(&none).await.is_none());
    }
}
