pragma Singleton

import QtQuick
import Quickshell
import Quickshell.Io
import qs.common
import qs.link

// The coding-agent runs going or waiting now (switch: look-in), for the card
// in FRIDAY's drawer: who, what they were asked, their state, the step
// waiting for you, last_output, and files_changed. The daemon rewrites
// agents-live.json when a run starts, progresses, waits, is answered or ends;
// this only reads it. Nothing is polled.
Singleton {
  id: root

  property var runs: []
  readonly property bool on: Config.featureOn("look-in")
  // What the card shows: nothing while the switch is off.
  readonly property var shown: on ? runs : []

  function answer(id, allow) {
    Launch.run(["friday", "agents", allow ? "allow" : "deny", id]);
  }

  function filesText(files) {
    if (!Array.isArray(files) || files.length === 0)
      return "";
    const shown = files.slice(0, 4).join(", ");
    return files.length > 4
      ? "files: " + shown + " (+" + (files.length - 4) + " more)"
      : "files: " + shown;
  }

  FileView {
    path: (Quickshell.env("XDG_STATE_HOME") || Quickshell.env("HOME") + "/.local/state") + "/friday/agents-live.json"
    watchChanges: true
    printErrors: false
    onFileChanged: reload()
    onLoaded: {
      try {
        const list = JSON.parse(text());
        root.runs = Array.isArray(list) ? list.filter(r => r && typeof r === "object").map(r => Object.assign({}, r, {
          last_output: typeof r.last_output === "string" ? r.last_output : "",
          files_changed: Array.isArray(r.files_changed) ? r.files_changed : []
        })) : [];
      }
      catch (e) { root.runs = []; }
    }
    onLoadFailed: root.runs = []
  }
}
