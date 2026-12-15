pragma Singleton

import QtQuick
import Quickshell
import Quickshell.Io

// What the answer pill shows. It wakes up on its own while FRIDAY works on a
// goal (state.json, via Friday), streaming the answer as it arrives; `friday
// ask` then hands it the finished answer over IPC, with the same wording the
// notification would have had:
//   qs ipc call answer present <ok> <goal> <answer> <meta> <mode> <served>
//   (`served` is the provider/model that answered; "" when unknown)
//   qs ipc call answer anchor <x> <y> <width> <height>
//   (a point ask: the control it was about, in global pixels; the pill sits
//   next to it for the next receipt or answer only, see `anchored`)
// (not `show`: the qs CLI reads that as its own `ipc show`)
// `friday ask` falls back to a notification when nothing answers that call.
//
// This file is part of the FRIDAY link (packaging/linux/friday-link): it holds
// the state and the IPC; the look draws it (FRIDAY Shell: the pill; FRIDAY
// Material: a notification) from `presented` and `receipted`.
Singleton {
  id: root

  // `answer present` / `answer receipt` arrived over IPC (not the daemon's own
  // streaming), for a look that draws them some other way than the pill.
  signal presented(bool ok, string goal, string body, string meta, string mode, string served)
  signal receipted(string goal, string text)

  // idle | listening | working | answer
  property string state: "idle"
  property bool ok: true
  property string goal: ""
  property string body: ""
  property string meta: ""
  // How it was asked (`--selection`, `--screen`, `--region`, or ""), so Ask
  // again asks the same way.
  property string mode: ""
  // The provider/model that gave this answer, so Try another model skips it.
  property string served: ""
  // Bumped on every new answer, so the pill restarts its timers.
  property int serial: 0
  // What went to the model with the question, shown while it works
  // ("firefox · the window's text, 2.1k chars"); "" when nothing did.
  property string receipt: ""

  // Where the control a point ask was about is (global pixels; width 0: none).
  // `anchor` applies to the next `sent`/`show` only, so an ask that has no
  // place never inherits the last one's: friday sends it again with each.
  property rect anchorRect: Qt.rect(0, 0, 0, 0)
  property bool _anchorFresh: false
  readonly property bool anchored: anchorRect.width > 0 && anchorRect.height > 0
  function anchor(x, y, width, height) {
    root.anchorRect = Qt.rect(x, y, Math.max(width, 1), Math.max(height, 1));
    root._anchorFresh = true;
  }
  // Called as an ask starts or ends: a fresh anchor is kept once, a stale one goes.
  function _useAnchor() {
    if (root._anchorFresh) root._anchorFresh = false;
    else root.anchorRect = Qt.rect(0, 0, 0, 0);
  }

  // Memory facts that shaped the last answer.
  property var memories: []

  // One earlier answer kept in memory for the current card when retried
  // ("Ask again" / "Try another model"). Never written to disk, and never
  // kept in private mode or for private/local-only answers.
  property var _newer: null
  property var _earlier: null
  property bool showingEarlier: false
  readonly property bool hasEarlier: _earlier !== null && _newer !== null
    && FridayFeatures.on("keep-earlier-answer") && !Friday.privateMode
  property var _retrySnapshot: null
  property bool _retryPending: false
  property bool _keepOnDismiss: false

  readonly property string memoriesFile: (Quickshell.env("XDG_STATE_HOME") || Quickshell.env("HOME") + "/.local/state")
    + "/friday/last-memories"

  FileView {
    id: memoriesView
    path: root.memoriesFile
    watchChanges: true
    printErrors: false
    onFileChanged: reload()
    onLoaded: {
      const raw = text().trim();
      if (!raw) {
        root.memories = [];
        return;
      }
      const lines = raw.split("\n").map(l => l.trim()).filter(l => l.length > 0);
      root.memories = lines;
    }
    onLoadFailed: root.memories = []
  }

  Connections {
    target: root
    function onSerialChanged() {
      memoriesView.reload();
    }
  }

  function forgetMemory(index) {
    if (index >= 0 && index < root.memories.length) {
      Quickshell.execDetached(["friday", "memory", "used", "forget", String(index + 1), root.memories[index]]);
      const copy = root.memories.slice();
      copy.splice(index, 1);
      root.memories = copy;
    }
  }

  function isPrivateOrLocal(meta) {
    if (Friday.privateMode)
      return true;
    const m = String(meta || "");
    return m.indexOf("Private ·") !== -1
      || m === "Private"
      || m.indexOf("On this computer · nothing was sent") !== -1;
  }

  function snapshotCurrent() {
    return {
      ok: root.ok,
      goal: root.goal,
      body: root.body,
      meta: root.meta,
      mode: root.mode,
      served: root.served
    };
  }

  function applySnapshot(snap) {
    root.mode = snap.mode || "";
    root.served = snap.served || "";
    root.ok = snap.ok;
    root.goal = snap.goal;
    root.body = snap.body;
    root.meta = snap.meta;
  }

  function clearEarlier(resetRetry) {
    if (root.showingEarlier && root._newer)
      root.applySnapshot(root._newer);
    root._earlier = null;
    root._newer = null;
    root.showingEarlier = false;
    if (resetRetry) {
      root._retryPending = false;
      root._retrySnapshot = null;
      root._keepOnDismiss = false;
    }
  }

  function toggleEarlier() {
    if (!root.hasEarlier)
      return;
    root.showingEarlier = !root.showingEarlier;
    root.applySnapshot(root.showingEarlier ? root._earlier : root._newer);
  }

  function prepareRetry() {
    root._keepOnDismiss = false;
    root._retryPending = false;
    root._retrySnapshot = null;
    if (!FridayFeatures.on("keep-earlier-answer") || !root.ok || root.goal === ""
        || root.body === "" || root.isPrivateOrLocal(root.meta)) {
      root.clearEarlier(false);
      return;
    }
    if (root._earlier && root.isPrivateOrLocal(root._earlier.meta))
      root._earlier = null;
    root._retrySnapshot = {
      displayed: root.snapshotCurrent(),
      newer: root._newer || root.snapshotCurrent(),
      earlier: root._earlier,
      showingEarlier: root.showingEarlier
    };
    root._retryPending = true;
    root._keepOnDismiss = true;
  }

  readonly property bool visible: state !== "idle"

  // A goal FRIDAY starts from anywhere (Super+Y, the drawer, the CLI) opens the
  // pill; the streamed text follows state.json's partial answer.
  Connections {
    target: Friday
    function onWorkingChanged() {
      if (Friday.working) {
        root._keepOnDismiss = false;
        if (root._retryPending && root._retrySnapshot && Friday.goal !== "" && Friday.goal !== root._retrySnapshot.displayed.goal)
          root.clearEarlier(true);
        else if (!root._retryPending)
          root.clearEarlier(false);
        root.anchorRect = Qt.rect(0, 0, 0, 0);
        root._anchorFresh = false;
        root.state = "working";
        root.goal = Friday.goal;
        root.body = Friday.partial;
        root.meta = "";
        root.receipt = "";
        root.serial++;
      } else if (root.state === "working") {
        settle.restart();
      }
    }
    function onGoalChanged() {
      if (root.state === "working" && Friday.goal) {
        if (root._retryPending && root._retrySnapshot && Friday.goal !== root._retrySnapshot.displayed.goal)
          root.clearEarlier(true);
        root.goal = Friday.goal;
      }
    }
    function onPartialChanged() { if (root.state === "working" && Friday.partial) root.body = Friday.partial; }
    function onPrivateModeChanged() {
      if (Friday.privateMode)
        root.clearEarlier(true);
    }
  }

  Connections {
    target: FridayFeatures
    function onOffChanged() {
      if (!FridayFeatures.on("keep-earlier-answer"))
        root.clearEarlier(true);
    }
  }

  // `friday ask` hands over the answer right after the goal ends; a goal
  // started elsewhere (the FRIDAY drawer) doesn't, so show how it ended.
  Timer {
    id: settle
    interval: 2500
    onTriggered: {
      if (root.state !== "working" || Friday.working)
        return;
      const ok = !Friday.lastFailed;
      root.show(ok, Friday.lastGoal || root.goal, Friday.lastDetail || root.body || (ok ? "Done." : "That didn't finish."), "");
    }
  }

  function show(ok, goal, body, meta, mode, served) {
    settle.stop();
    root._useAnchor();
    root._keepOnDismiss = false;
    const snap = root._retryPending ? root._retrySnapshot : null;
    root._retryPending = false;
    root._retrySnapshot = null;

    if (snap && goal === snap.displayed.goal) {
      if (!ok) {
        // Retry failed or was cancelled: keep the original answer as it was.
        root._newer = snap.earlier ? snap.newer : null;
        root._earlier = snap.earlier;
        root.showingEarlier = snap.showingEarlier;
        root.applySnapshot(snap.displayed);
        root.state = "answer";
        root.serial++;
        return;
      }
      if (FridayFeatures.on("keep-earlier-answer")
          && !root.isPrivateOrLocal(meta)
          && !root.isPrivateOrLocal(snap.displayed.meta)) {
        root._newer = {
          ok: ok,
          goal: goal,
          body: body,
          meta: meta || "",
          mode: mode || "",
          served: served || ""
        };
        root._earlier = snap.displayed;
        root.showingEarlier = false;
      } else {
        root._newer = null;
        root._earlier = null;
        root.showingEarlier = false;
      }
    } else {
      root._newer = null;
      root._earlier = null;
      root.showingEarlier = false;
    }

    root.mode = mode || "";
    root.served = served || "";
    root.ok = ok;
    root.goal = goal;
    root.body = body;
    root.meta = meta;
    root.state = "answer";
    root.serial++;
  }

  // `friday ask` says what it sent, before the first word: the pill shows it
  // working on `goal` (a screen ask has no goal in state.json to wake it).
  // A screen ask has no goal in state.json: if no answer comes after its
  // receipt (the ask timed out, FRIDAY stopped), the pill doesn't stay.
  Timer {
    id: sentGiveUp
    interval: 250000
    onTriggered: if (root.state === "working" && !Friday.working) root.dismiss();
  }

  function sent(goal, text) {
    root._useAnchor();
    root._keepOnDismiss = false;
    if (root._retryPending && root._retrySnapshot && goal && goal !== root._retrySnapshot.displayed.goal)
      root.clearEarlier(true);
    else if (!root._retryPending)
      root.clearEarlier(false);
    sentGiveUp.restart();
    if (root.state !== "working") {
      settle.stop();
      root.ok = true;
      root.body = "";
      root.meta = "";
      root.state = "working";
      root.serial++;
    }
    if (goal)
      root.goal = goal;
    root.receipt = text;
  }

  function dismiss() {
    root.anchorRect = Qt.rect(0, 0, 0, 0);
    root._anchorFresh = false;
    if (root._keepOnDismiss) {
      root._keepOnDismiss = false;
      root.state = "idle";
      return;
    }
    root.clearEarlier(true);
    root.state = "idle";
  }
  // Put away by the person (Esc, the close button): the reading stops too.
  function close() {
    root._keepOnDismiss = false;
    root.dismiss();
    Quickshell.execDetached(["friday", "say", "--stop"]);
  }

  // What the pill says to do when the key is let go.
  property string listenHint: "let go of Super+Y to ask"

  // Super+Y held with voice on: shown until the words are asked. Super+Shift+Y
  // (voice typing): shown until the words are typed.
  function listening(typing) {
    root.clearEarlier(true);
    root.listenHint = typing === true ? "let go of Super+Shift+Y to type" : "let go of Super+Y to ask";
    settle.stop();
    root.anchorRect = Qt.rect(0, 0, 0, 0);
    root._anchorFresh = false;
    root.ok = true;
    root.goal = "";
    root.body = "";
    root.meta = "";
    root.state = "listening";
    root.serial++;
  }

  function copy() { Quickshell.execDetached(["wl-copy", "--", root.body]); }

  // The answer's code blocks (``` fences), at most three, each copied on its own.
  readonly property var codeBlocks: {
    if (!FridayFeatures.on("answer-cards"))
      return [];
    const out = [];
    const re = /```[^\n]*\n([\s\S]*?)```/g;
    let m;
    while ((m = re.exec(root.body)) !== null && out.length < 3) {
      const code = m[1].replace(/\n$/, "");
      if (code.trim() !== "")
        out.push(code);
    }
    return out;
  }
  function copyCode(i) {
    if (i >= 0 && i < root.codeBlocks.length)
      Quickshell.execDetached(["wl-copy", "--", root.codeBlocks[i]]);
  }
  // Types the answer into the window that had focus, replacing a selection
  // there; the short wait lets focus go back to it first. Line breaks become
  // spaces: typed, each one is an Enter (a terminal would run every line).
  function typeIt() {
    const text = root.body.replace(/\s*\n\s*/g, " ").trim();
    root.dismiss();
    Quickshell.execDetached(["sh", "-c", "sleep 0.35; exec wtype -- \"$1\"", "sh", text]);
  }
  function followUp(question) {
    const q = String(question || "").trim();
    if (q) Quickshell.execDetached(["friday", "ask", "--follow-up", q]);
  }
  function askAgain() {
    root.prepareRetry();
    const args = ["friday", "ask"];
    if (["--selection", "--screen", "--region"].indexOf(root.mode) !== -1)
      args.push(root.mode);
    args.push(root.goal);
    Quickshell.execDetached(args);
  }
  // Whether another model can be asked: a question about text (not a
  // screenshot or picked control), and never in private mode or for a
  // local-only answer.
  readonly property bool canTryAnother: root.goal !== ""
    && root.mode !== "--screen"
    && root.mode !== "--region"
    && root.mode !== "--point"
    && !root.isPrivateOrLocal(root.meta)
  // Whether the screen answer came from the window's text rather than a picture.
  // From this answer's own "Used:" line, never an earlier ask's receipt.
  readonly property bool usedWindowText: root.meta.indexOf("the window's text") !== -1
  // Ask the same question again with a fresh screenshot of the window.
  function lookAgain() {
    root.dismiss();
    Quickshell.execDetached(["friday", "ask", "--screen", "--picture", root.goal]);
  }
  // The same question again, answered with more care by a different model.
  function tryAnother() {
    root.prepareRetry();
    const args = ["friday", "ask"];
    if (root.mode === "--selection") args.push("--selection");
    args.push("--another", root.served || "none/none", root.goal);
    Quickshell.execDetached(args);
  }
  // A repro of this answer, no question or answer text (friday wrong).
  function markWrong() { Quickshell.execDetached(["friday", "wrong"]); }
  function openFull() { Quickshell.execDetached(["foot", "-H", "-T", "FRIDAY · " + root.goal, "friday", "answers", "--last"]); }

  IpcHandler {
    target: "answer"
    function present(ok: bool, goal: string, body: string, meta: string, mode: string, served: string): void { root.show(ok, goal, body, meta, mode, served); root.presented(ok, goal, body, meta, mode, served); }
    function dismiss(): void { root.dismiss(); }
    function anchor(x: int, y: int, width: int, height: int): void { root.anchor(x, y, width, height); }
    function receipt(goal: string, text: string): void { root.sent(goal, text); root.receipted(goal, text); }
    function codeCount(): int { return root.codeBlocks.length; }
    function listening(): void { root.listening(false); }
    function dictating(): void { root.listening(true); }
    function dictatingLatched(): void { root.listening(true); root.listenHint = "press Super+Shift+Y again to type it"; }
    function state(): string { return root.state; }
    function body(): string { return root.body; }
    function hasEarlier(): bool { return root.hasEarlier; }
    function showingEarlier(): bool { return root.showingEarlier; }
    function toggleEarlier(): void { root.toggleEarlier(); }
    function retry(): void { root.askAgain(); root.dismiss(); }
    function retryAnother(): void { root.tryAnother(); root.dismiss(); }
  }
}
