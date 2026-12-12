pragma Singleton

import QtQuick
import Quickshell
import Quickshell.Io
import qs.modules.friday.link

// What the FRIDAY tab shows, read from the files the daemon and `friday ask`
// keep (the same ones FRIDAY Shell's drawer reads; FRIDAY Shell's
// services/Jobs.qml, History.qml and Tasks.qml are the model for each part):
//   runs      coding-agent runs going or waiting (agents-live.json), with the
//             Allow and Deny a waiting step needs (`friday agents allow|deny`)
//   history   past answers, newest first (answers.md)
//   tasks     standing tasks (standing.json); changes go through `friday tasks`
// Nothing is polled; a file's own changes reload it. The singleton, and so the
// watches, exist only once the tab (or the launcher's panel) first asks for
// them. Read-only apart from those explicit commands. New in FRIDAY Material.
Singleton {
  id: root

  readonly property string stateDir: (Quickshell.env("XDG_STATE_HOME") || Quickshell.env("HOME") + "/.local/state") + "/friday"

  // ---- agent runs (switch: look-in) ----
  property var runs: []
  readonly property var shownRuns: FridayFeatures.on("look-in") ? runs : []
  function answerRun(id, allow) { Quickshell.execDetached(["friday", "agents", allow ? "allow" : "deny", id]); }
  // (Array.from: a list handed on by a delegate is not always a plain Array.)
  function filesText(files) {
    const list = Array.from(files || []);
    if (list.length === 0) return "";
    const shown = list.slice(0, 4).join(", ");
    return list.length > 4 ? "files: " + shown + " (+" + (list.length - 4) + " more)" : "files: " + shown;
  }

  FileView {
    path: root.stateDir + "/agents-live.json"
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
      } catch (e) { root.runs = []; }
    }
    onLoadFailed: root.runs = []
  }

  // ---- past answers ----
  // [{ goal, when, body }], newest first, the last 300.
  property var history: []
  function parseHistory(text) {
    const out = [];
    const all = String(text || "");
    // Entries open with a marker line, so a "---" inside an answer is kept;
    // entries written before the marker (the head of the file) split on "---".
    let blocks = all.split(/^<!-- friday answer -->\n/m);
    blocks = blocks[0].split(/\n---\n/).concat(blocks.slice(1));
    for (let i = blocks.length - 1; i >= 0 && out.length < 300; i--) {
      const lines = blocks[i].trim().split("\n");
      if (lines.length < 1 || !lines[0].startsWith("# ")) continue;
      let k = 1;
      while (k < lines.length && lines[k].trim() === "") k++;
      let when = "";
      const m = k < lines.length ? lines[k].match(/^_(.+)_$/) : null;
      if (m) { when = m[1]; k++; }
      while (k < lines.length && (lines[k].trim() === "" || lines[k].startsWith("> "))) k++;
      let body = lines.slice(k).join("\n");
      const details = body.indexOf("\n<details>");
      if (details !== -1) body = body.slice(0, details);
      body = body.replace(/\n---\s*$/, "");
      out.push({ goal: lines[0].slice(2), when: when, body: body.trim() });
    }
    return out;
  }
  FileView {
    path: root.stateDir + "/answers.md"
    watchChanges: true
    printErrors: false
    onFileChanged: reload()
    onLoaded: root.history = root.parseHistory(text())
    onLoadFailed: root.history = []
  }

  // ---- standing tasks ----
  // [{ id, goal, when, paused }], in the order they were made.
  property var tasks: []
  function pad(n) { return (n < 10 ? "0" : "") + n; }
  function describe(t) {
    if (t.kind === "daily") return "every " + (t.weekdays_only ? "weekday" : "day") + " at " + pad(t.hour) + ":" + pad(t.minute);
    if (t.kind === "every") return t.minutes % 60 === 0 ? "every " + (t.minutes / 60) + " h" : "every " + t.minutes + " min";
    if (t.kind === "battery_below") return "battery under " + t.percent + "%";
    if (t.kind === "download_done") return "when a download finishes";
    if (t.kind === "file_changed") return "when " + t.path + " changes";
    if (t.kind === "app_opens") return "when " + t.app + " opens";
    if (t.kind === "check_fails") return "when " + t.command + " starts failing";
    if (t.kind === "once") {
      const d = new Date(t.at * 1000);
      return "once at " + pad(d.getHours()) + ":" + pad(d.getMinutes()) + " on " + d.toLocaleDateString(Qt.locale(), "d MMM");
    }
    return "";
  }
  function parseTasks(text) {
    try {
      const list = (JSON.parse(String(text || "{}")).tasks) || [];
      return list.filter(t => t && typeof t.id === "string" && typeof t.goal === "string" && t.trigger)
        .map(t => ({ id: t.id, goal: t.goal, when: root.describe(t.trigger), paused: t.paused === true }));
    } catch (e) { return []; }
  }
  function setTaskPaused(id, paused) { Quickshell.execDetached(["friday", "tasks", paused ? "pause" : "resume", id]); }
  function removeTask(id) { Quickshell.execDetached(["friday", "tasks", "delete", id]); }
  FileView {
    path: root.stateDir + "/standing.json"
    watchChanges: true
    printErrors: false
    onFileChanged: reload()
    onLoaded: root.tasks = root.parseTasks(text())
    onLoadFailed: root.tasks = []
  }
}
