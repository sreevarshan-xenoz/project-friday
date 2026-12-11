pragma Singleton

import QtQuick
import Quickshell
import Quickshell.Wayland
import Quickshell.Services.Pipewire
import qs.common
import qs.services

// What you are doing, in three coarse states (switch: presence): working in an
// app, on a call, or away. Three facts, all from events: the focused app's
// class (never a title), five minutes without input, and an open microphone
// stream (the kind only, never audio). They go to `friday-ctl presence set`
// when one changes, plus a heartbeat so a report never goes stale while
// nothing changes. Nothing runs while nothing happens.
//
// Each report also says why FRIDAY should not interrupt right now (`--holds`):
// a video stream being read (a screen share or a camera: the kind only, as in
// Etiquette), a fullscreen window, do-not-disturb, and input in the last 20
// seconds. Never an app name, a title or what is typed. The break nudge reads
// it (switch: break-nudge); a change of the first three sends a report, the
// last only rides on the next one.
Singleton {
  id: root

  readonly property bool on: Config.featureOn("presence")
  readonly property string app: {
    const t = ToplevelManager.activeToplevel;
    return t && t.appId ? String(t.appId) : "";
  }

  readonly property var inputs: Pipewire.nodes.values.filter(n => n.isStream)
  PwObjectTracker { objects: root.inputs }
  readonly property bool mic: inputs.some(n => {
    const c = n.properties["media.class"];
    return c !== undefined && String(c) === "Stream/Input/Audio";
  })

  IdleMonitor {
    id: idle
    timeout: 300
    enabled: root.on
  }
  readonly property bool away: idle.isIdle

  IdleMonitor {
    id: typing
    timeout: 20
    enabled: root.on
  }
  readonly property bool busy: !typing.isIdle

  readonly property bool video: inputs.some(n => {
    const c = n.properties["media.class"];
    return c !== undefined && String(c) === "Stream/Input/Video";
  })
  readonly property bool full: {
    const t = ToplevelManager.activeToplevel;
    return t ? t.fullscreen === true : false;
  }
  readonly property bool dnd: Notifs.dnd
  readonly property string holds: [video ? "video" : "", full ? "full" : "", dnd ? "dnd" : "", busy ? "busy" : ""].filter(x => x !== "").join(",")

  function send() {
    if (!root.on) return;
    Quickshell.execDetached(["friday-ctl", "presence", "set",
      "--app", root.app, "--away", root.away ? "1" : "0", "--mic", root.mic ? "1" : "0",
      "--holds", root.holds]);
  }

  // Facts change in bursts (a window switch fires twice): send once, after a
  // short pause.
  Timer { id: settle; interval: 2000; onTriggered: root.send() }
  onAppChanged: if (on) settle.restart()
  onAwayChanged: if (on) settle.restart()
  onMicChanged: if (on) settle.restart()
  onVideoChanged: if (on) settle.restart()
  onFullChanged: if (on) settle.restart()
  onDndChanged: if (on) settle.restart()
  onOnChanged: if (on) settle.restart()
  Timer { interval: 300000; running: root.on; repeat: true; onTriggered: root.send() }
}
