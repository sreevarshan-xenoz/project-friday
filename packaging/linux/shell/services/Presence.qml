pragma Singleton

import QtQuick
import Quickshell
import Quickshell.Wayland
import Quickshell.Services.Pipewire
import qs.common

// What you are doing, in three coarse states (switch: presence): working in an
// app, on a call, or away. Three facts, all from events: the focused app's
// class (never a title), five minutes without input, and an open microphone
// stream (the kind only, never audio). They go to `friday-ctl presence set`
// when one changes, plus a heartbeat so a report never goes stale while
// nothing changes. Nothing runs while nothing happens.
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

  function send() {
    if (!root.on) return;
    Quickshell.execDetached(["friday-ctl", "presence", "set",
      "--app", root.app, "--away", root.away ? "1" : "0", "--mic", root.mic ? "1" : "0"]);
  }

  // Facts change in bursts (a window switch fires twice): send once, after a
  // short pause.
  Timer { id: settle; interval: 2000; onTriggered: root.send() }
  onAppChanged: if (on) settle.restart()
  onAwayChanged: if (on) settle.restart()
  onMicChanged: if (on) settle.restart()
  onOnChanged: if (on) settle.restart()
  Timer { interval: 300000; running: root.on; repeat: true; onTriggered: root.send() }
}
