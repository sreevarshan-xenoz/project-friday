pragma Singleton

import QtQuick
import Quickshell
import qs.common
import qs.link

// What FRIDAY is doing, as one word for the aperture ring's edge
// (bar/ApertureRing.qml). It adds nothing of its own: every state is read
// from what the shell already knows (state.json via Friday, the voice via
// Answer), and nothing here polls or keeps a timer running while at rest.
//   idle       nothing to show
//   listening  a spoken ask is being heard (Answer)
//   thinking   a goal is running, before its execute phase (Friday)
//   acting     a goal is in its execute or verify phase
//   waiting    the last goal stopped for your OK (state.json needs_confirmation:
//              a hard stop or a quoted-text ask) and nothing runs since
//   error      the daemon reports an error, panic is on, or the goal that just
//              ran failed (shown for 20 s)
// Private mode is not a state but a steady marker next to any of them. The
// switch living-aperture (friday feature living-aperture off) turns all of it
// off; the ring stays a plain workspace ring.
Singleton {
  id: root

  readonly property bool on: Config.featureOn("living-aperture")

  // A goal that just failed: the edge says so for a little while, not for
  // as long as the failure stays the last one.
  property bool failedNow: false
  property string prevMode: Friday.mode
  Connections {
    target: Friday
    function onModeChanged() {
      if (root.prevMode === "working" && Friday.mode === "ready" && Friday.lastFailed
          && !/cancel|abort/i.test(Friday.lastOutcome)) {
        root.failedNow = true;
        failedTimer.restart();
      } else if (Friday.mode === "working") {
        root.failedNow = false;
      }
      root.prevMode = Friday.mode;
    }
  }
  Timer { id: failedTimer; interval: 20000; onTriggered: root.failedNow = false }

  readonly property bool confirming: Friday.mode === "ready" && Friday.last !== null
    && Friday.last.needs_confirmation !== undefined && Friday.last.needs_confirmation !== null

  readonly property string state: !on ? "idle"
    : (Friday.status === "error" || Friday.panicked || failedNow) ? "error"
    : Answer.state === "listening" ? "listening"
    : confirming ? "waiting"
    : Friday.mode === "working" ? (Friday.phase === "execute" || Friday.phase === "verify" ? "acting" : "thinking")
    : "idle"

  readonly property bool privateMode: on && Friday.privateMode
  // The slow turn: only with motion on, and not on the low performance tier.
  readonly property bool animate: Theme.motion && Perf.tier !== "low"
}
