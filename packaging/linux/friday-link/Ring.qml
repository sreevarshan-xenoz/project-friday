pragma Singleton

import QtQuick
import Quickshell
import Quickshell.Io

// "Show me": a ring around a spot on the screen, with a short label and one
// line saying why, drawn by RingOverlay on the screen that holds it. `friday
// where` and `friday ask --point` send it:
//   qs ipc call ring point <x> <y> <width> <height> <label> <reason>   (global pixels)
// It goes away on its own after a few seconds (the one timer below), and
// sooner on `ring hide`, on a new ring, on private mode, on `friday panic`
// and when another window takes the focus (`focusChanged`, which the shell's
// overlay calls from the compositor's own event: nothing polls). The overlay
// lets every click through, so a click can't dismiss it. (Not "show":
// quickshell reads that as its own `ipc show`.)
Singleton {
  id: root

  property int x: 0
  property int y: 0
  property int width: 0
  property int height: 0
  property string label: ""
  // One line saying why this is the control (what the model gave, or "its name
  // matches what you asked").
  property string reason: ""
  property bool shown: false
  // When it was shown, so the focus change of the very ask that drew it
  // (the ask box closing) doesn't put it away.
  property double shownAt: 0

  function show(x: int, y: int, width: int, height: int, label: string, reason: string): void {
    root.x = x;
    root.y = y;
    root.width = Math.max(width, 8);
    root.height = Math.max(height, 8);
    root.label = label;
    root.reason = reason;
    root.shownAt = Date.now();
    root.shown = true;
    fade.restart();
  }

  // Another window took the focus: what was pointed at is no longer in front.
  function focusChanged(): void {
    if (root.shown && Date.now() - root.shownAt > 700)
      root.shown = false;
  }

  Timer { id: fade; interval: 6000; onTriggered: root.shown = false }

  // Never on screen in private mode or after `friday panic`.
  Connections {
    target: Friday
    function onPrivateModeChanged() { if (Friday.privateMode) root.shown = false; }
    function onPanickedChanged() { if (Friday.panicked) root.shown = false; }
  }

  IpcHandler {
    target: "ring"
    function point(x: int, y: int, width: int, height: int, label: string, reason: string): void { root.show(x, y, width, height, label, reason); }
    function hide(): void { root.shown = false; }
    function visible(): bool { return root.shown; }
  }
}
