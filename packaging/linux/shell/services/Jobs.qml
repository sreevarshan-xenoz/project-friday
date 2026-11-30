pragma Singleton

import QtQuick
import Quickshell
import Quickshell.Io
import qs.common

// The coding-agent runs going or waiting now (switch: look-in), for the card
// in FRIDAY's drawer: who, what they were asked, their state, and the step
// waiting for you. The daemon rewrites agents-live.json when a run starts,
// waits, is answered or ends; this only reads it. Nothing is polled.
Singleton {
  id: root

  property var runs: []
  readonly property bool on: Config.featureOn("look-in")
  // What the card shows: nothing while the switch is off.
  readonly property var shown: on ? runs : []

  function answer(id, allow) {
    Quickshell.execDetached(["friday", "agents", allow ? "allow" : "deny", id]);
  }

  FileView {
    path: (Quickshell.env("XDG_STATE_HOME") || Quickshell.env("HOME") + "/.local/state") + "/friday/agents-live.json"
    watchChanges: true
    printErrors: false
    onFileChanged: reload()
    onLoaded: {
      try {
        const list = JSON.parse(text());
        root.runs = Array.isArray(list) ? list : [];
      }
      catch (e) { root.runs = []; }
    }
    onLoadFailed: root.runs = []
  }
}
