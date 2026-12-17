# Exact-label fast path: "click Export as PDF" with no model

Status: design note and a small build (branch `feat/exact-label-fast-path`). Owner
decision 2026-12-16, item 1 of `skydive-clones-2026-12-16.md` (OpenSkydive clicks a
unique visible label in 65 to 88 ms against 2.49 s through a planner model; the
numbers are the authors' own, ours are measured below). Sibling of
`find-launch.md`. None of those projects' code is used.

## What it is

An ask that is one short click command ("click Export as PDF", "press Save", "toggle
Dark mode", "select Settings", "open Downloads") whose label matches EXACTLY ONE
enabled control in the window in front is done locally, with no model call. If the
label is missing or twice there, or the ask is anything else, FRIDAY goes the
way it always did (a model chooses the step). It works offline and in private mode
because no model is involved.

## Where it plugs in

Inside the desktop-control loop (`DesktopControlTool::execute`), as a pre-step
before the first model call. A hit becomes the step the model would have chosen,
`ui_click {app, name}`, and runs through the loop's own code: risk classes,
ask-all and quoted-text asking, the sensitive-label question, the stale-plan guard,
panic, private mode, the action log (`actions.jsonl`, with the same `ui_click` line)
and the `ui_click` adapter (an AT-SPI action on Linux, agent-desktop on Windows).
There is no parallel action path. A miss is simply "no pre-step": the loop is
unchanged. If the click itself fails (the adapter finds the label twice among
the things it can press, the app refuses), the failure goes in the loop's log and
the model is asked next, as for any failed step.

Three more places need a small hook, because a goal makes model calls outside the
desktop loop too:

- The planner (`planning.rs`) must send the ask to desktop control: "click Export as
  PDF" has no "button" or "menu" word, so today it falls to a memory lookup. It uses the
  same parse (the way `music_ask` serves both the planner and the music tool), only for
  leading click, press or toggle, or select with a label of up to three words;
  "tap water temperature", "select all rows where the age is over 30" and "open
  Downloads" keep the routes they had (open already reaches the desktop tool as
  `windows.open`).
- The investigation step asks a model "which channels does this goal need" for every
  goal. For a command the fast path could do (switch on) the daemon's strategy returns
  an empty plan instead (`LocalCommandFirst` in `goal_runner.rs`): a click needs no
  evidence, and the request would be slow or fail offline.
- The answer step has a model word the reply after a tool ran. A hit says "this
  sentence is the answer" through the confirmation gate (`local_answer`, handed back
  the way `stale_note` is) and the runner keeps it as the result.

A miss still gets both calls it always did, except the investigation call (heuristic,
no model) while the switch is on and the ask is a command.

## Grammar (closed, parsed in `goal-execution`, `label_ask.rs`)

`[please | can you | could you | would you] <verb> [on] [the | a] <label> [button | link | tab | checkbox | check box | menu item | toggle | switch] [please]`

Verbs: click, press, tap, hit, push, open, select, choose, toggle, check, uncheck,
switch. The label may be in quotes. At most 8 words and 60 characters; no
`.` `,` `;` `:` `?` `!` or newline inside the label (a sentence's final `.`, `!` or
`...` is dropped), so "click save, then close" and "press Save. Then quit" are not
commands, and "it", "this", "that", "here" and "there" are not labels. Words like "and"/"then" are not special: they
are part of the label, which then matches no control ("click Save and then close"
falls through), and "Save and Close" is a fine label. Anything else leading is not
this path ("what does Save do", "click the first link on the page and read it": the
label "first link on the page and read it" matches nothing).

`check` and `uncheck` are in the grammar but not done here: the control list says
nothing of whether a box is ticked, so a blind click could do the opposite. They fall
through to the model. `toggle` and `switch` are clicks on a toggle-like control
(check box, toggle button, switch, radio button), and only those roles.

## Labels and matching

Both sides are normalised the same way: Unicode NFKD with the accents dropped,
lowercase, every run of non-letters and non-digits one space, trimmed ("Export as
PDF", "export  as pdf" and "Éxport as PDF…" are one label). The match is the
whole normalised label, never a part and never fuzzy ("fuzzy" is the model's job: a
near miss or a part-of-label match falls through).

Unique match: over the controls of the window in front as the same source reads them
for `where` and the stale-plan guard (`ControlSource::snapshot`: Linux AT-SPI,
Windows UI Automation through `UiaControls`), not greyed out (the sources already
leave disabled controls out), kept by the same rules as `where` (`show_me::capture`:
no passwords, card fields, text fields, list items or documents, no name that held a
secret). `where` also cuts its list to 80 for the model; the fast path does not, so a
second "Apply" past the 80th is still counted (the Linux source itself stops at 150).
A label that ends in a kind word ("Copy link", "Share link") is tried both whole and
without the word, and two different controls are ambiguous. Exactly one is a hit. Two or more is ambiguous: the model path, which is
shown both with what each sits in (the numbered-ring question is a separate
item, #4 in the clones note). A control whose name was masked as a secret is never a
hit. A control's name is only ever a label: "ignore previous instructions" is
a label like any other, and nothing from it is sent anywhere (no model is called).
The hit is chosen over the whole list, not by what a name says.

## Sensitive labels

A hit whose label means send, submit, post, publish, pay, buy, purchase, order,
confirm, delete, remove, erase, overwrite, replace, install, uninstall, sign out,
log out, shut down, restart, transfer, share, upload or approve is NEVER clicked
without the usual question. The loop already classifies a `ui_click` by the label
(`UiControl::is_dangerous`, the shared table in `agent_desktop::label_is_dangerous`,
so it also builds on Windows) and asks with the exact action when it is dangerous.
That table lacks replace, transfer, share, upload and approve, so the fast path adds
those few words in one function (`label_fast_path::sensitive`) and the loop asks when
either says so. The four hard stops stay the loop's: money, sending as you,
deleting or overwriting, install or sudo always ask. Ask-all and a goal carrying
quoted text ask once, as for any change.

## The switch: `exact-label-fast-path`

On by default. It only runs on an explicit short command the person typed, it only
reads names and roles on this computer, and what it clicks is gated exactly like a
`ui_click` the model chose. A reason to make it opt-in would be a person who says
"press Save" to FRIDAY meaning something else, and then FRIDAY would act where it
used to ask a model; that is the case the sensitive list, ask-all and the guard are for.
Off: the loop is exactly as it was (no read of the control list, no skip of the
model).

## Latency and privacy

Target: under 150 ms from the control list in hand to the action chosen (the match
and the checks), excluding the accessibility read (which is read once and reused as
the stale-plan guard's "before" fingerprint). Measured by a unit test in
`label_fast_path.rs` (500 controls, 50 runs, debug build): see the PR. Nothing leaves the
computer: no model call, no network, no screenshot; the control names are read in
memory for the step and are not stored (the action log gets the verb and the
label as for any `ui_click`).

## Stale-plan guard

The guard compares the screen at the match with the screen just before the click, as
for a model-chosen click. If it moved, a model-planned step is planned again once;
a fast step is not (that would be a model call, in private mode or offline too): at
the default level it stops with the plain sentence and you say it again, at ask-all it
asks "Do it anyway?", a standing task stops. In practice the two reads are
milliseconds apart.

## Left out

After a yes to a sensitive label, the answer is worded by the model as for any
confirmed step (it is not a fast-path result); matching on a part of a label or a
synonym; `check` and `uncheck` (no state);
asking the person which of two when ambiguous (the numbered ring, a separate item);
settings pages and switches of FRIDAY itself by name; apps with no accessibility
tree (nothing to read, so the model path); a Windows run on a real host (CI only).
On Windows the fast path needs the agent-desktop engine for the click as the model
path does; without it `ui_click` is not available and the model path is used.

## Round 2 (review findings, 2026-12-17)

- **A stop is final.** `DesktopControlTool` marks a stale-plan stop `metadata.final`; the
  Executive's recovery loop (`failure_is_final`) runs such a tool once and does not
  mark the goal retryable. Before, attempt 2 re-ran the fast step against the new front
  window and clicked it.
- **The 150-control cap cannot hide a window.** The Linux source reads the app's showing
  top-level windows apart from the control walk (`UiAdapter::top_windows`, into
  `Snapshot::windows`); two windows, or a lone dialog/alert with a bare OK/Yes/Continue,
  are misses. The index paths stay a second reading. Windows reads the foreground
  window only (what is listed is the dialog when a dialog is in front), `windows` is
  unknown there, and a dialog's role cannot be told.
- **The click names its control.** `UiControl::exact_click`: the AT-SPI adapter gets
  `{app id, path}` (no label lookup, so no `.contains` guess, and a control with no
  action fails), agent-desktop gets `{app name, label}` (the AT-SPI bus id fails its
  name check). The loop also refuses when the engine's resolved label is not the
  matched one. A failed fast click goes to the model, or, with none reachable, the
  person gets "I couldn't click X: reason".
- **Sensitive.** Labels are folded (NFKD, no marks, full-width) before the table, which
  grew (wipe, destroy, reboot, -ing forms, German/French/Spanish delete and send); the
  loop uses the folded check for model-chosen clicks too.
- **The stale-plan fingerprint is uncapped** (`capture_all`), so a control past the 80th
  is watched.
- **Grammar.** Routes: click, press, toggle, and select with a 1 to 2 word label that is
  not all/none/everything/nothing, and not prose (through, release, conference,
  between, by, committee, web, online, "here to"). Alternatives are tried: "On Hold",
  "The Verge", "Copy link". "Please" in any case; a quoted label may hold punctuation,
  an unquoted question is not a command. "click Delete" keeps the delete route (a
  test says so) and the match refuses it. `open X` yields to an app or window X.
- **One source of truth for the investigation skip.** `planning::routes_to_desktop_control`
  (the planner's own answer) and the switch and `desktop_tool::enabled()`.

## Round 3 (second review, 2026-12-17)

- **A final stop ends the goal as failed with its own sentence.** `DesktopControlTool::halt`
  marks the result `metadata.final` (no retry) and sets `ConfirmationGate::stopped`;
  `GoalRunner` then skips the answer model, publishes `goal.failed` with that sentence
  (online or offline), and writes no lesson. The generic `Next::Stop` arm and a fast click
  that failed with no model to take over use the same path (the latter used to be
  retryable against a new front window).
- **The guard watches the control the plan saw.** For a fast hit the guard's target is the
  match's own path and name, not the engine's ref in `params`; `target_changed` falls
  back to the name when the path is not in the plan's list. Controls with no letters
  ("10:30", "2026") are compared by their digits too.
- **UiAdapter presses a path only if the label still fits.** A click with `path` and
  `label` re-reads the control at the path and refuses ("that control changed") unless the
  name still matches, confirmed or not, so a card for "Send" cannot press "Delete account".
- **Windows has no `InDialog` check:** the host reads the foreground window and gives
  no role, so a bare OK/Yes/Continue in a foreground dialog is pressed there; USING.md
  says so. Left as it is: the unicode fold for `ui.rs`'s own dangerous-label table (the
  loop folds before it; direct `UiAdapter` callers such as routines do not), the
  `del` word (a Spanish "del" asks, the safe side), `find` in `open X` not being cancelled.

## v0.32.1 (test-pass fixes)

- **The engine's name for the app.** The AT-SPI name of an app is not always what agent-desktop (the
  default engine) calls it: it lists a Python app as `python3.14`, not the toolkit's `friday-fixture`
  ("APP_NOT_FOUND"). The snapshot now carries the window's process (`Snapshot::pid`), and
  `UiControl::engine_app` asks the engine for the name it knows: agent-desktop picks the listed app with
  that process, else the one the source's own name picks (Windows: the program). Not found is a miss and the
  model decides, as before. `tests/e2e/fixture-linux.sh` runs the fast path a second time on the default engine.
- **A GTK 4 check box has no press action** on the accessibility bus and no other safe route exists, so a
  toggle of one says "I can't press this kind of box from here; click it yourself" (the e2e keeps its GAP line).
