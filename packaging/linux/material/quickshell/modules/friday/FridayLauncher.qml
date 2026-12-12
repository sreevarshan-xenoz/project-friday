pragma Singleton

import QtQuick
import Quickshell
import qs
import qs.modules.common

// FRIDAY in Material's launcher (Search): the "Ask FRIDAY" row that leads the
// list, and FRIDAY's quick commands, which FridayPanel.qml lists as a search
// panel. Typing sends nothing anywhere: only Enter on a row runs it, and a
// typed question is sent only by Enter on the "Ask FRIDAY" row. The commands
// are the ones FRIDAY Shell's launcher offers (`friday ask` answers them on
// this computer; see friday_local_command in packaging/linux/friday).
// New in FRIDAY Material.
Singleton {
  id: root

  // [{ name, hint, words, run }]: `words` are extra things a person might type.
  readonly property var commands: [
    { name: "Mute", hint: "Silence the sound", words: "sound audio volume off", run: ["friday", "ask", "mute"] },
    { name: "Unmute", hint: "Bring the sound back", words: "sound audio volume on", run: ["friday", "ask", "unmute"] },
    { name: "Do not disturb: on", hint: "Silence notifications", words: "dnd notifications quiet", run: ["friday", "ask", "dnd on"] },
    { name: "Do not disturb: off", hint: "Show notifications again", words: "dnd notifications", run: ["friday", "ask", "dnd off"] },
    { name: "Battery", hint: "How much is left", words: "power charge", run: ["friday", "ask", "battery"] },
    { name: "Timer: 5 minutes", hint: "A notification when it's up", words: "alarm countdown", run: ["friday", "ask", "timer 5 min"] },
    { name: "Live captions", hint: "Words on screen for what you hear (again to stop)", words: "subtitles transcribe audio speech", run: ["friday", "captions", "toggle"] },
    { name: "Watch an area", hint: "Told when it changes, or stops changing", words: "watch screen progress download notify", run: ["friday", "watch", "region"] },
    { name: "Wi-Fi and Bluetooth", hint: "Open the controls", words: "wifi network internet bluetooth sound", run: ["friday", "ask", "wifi settings"] },
    { name: "FRIDAY Settings", hint: "AI, voice, permissions, privacy", words: "preferences options configure", run: ["friday", "app"] },
    { name: "How is my computer doing?", hint: "A read-only health look", words: "health slow disk memory", run: ["friday", "ask", "How is my computer doing?"] },
    { name: "Take the tour", hint: "The keys, one at a time", words: "help tutorial welcome", run: ["friday", "tour"] }
  ]

  // The commands a query asks for, best first; every command for an empty
  // query. (From a query of at least two letters, so a stray "a" lists nothing.)
  function match(query) {
    const q = String(query || "").trim().toLowerCase();
    if (q === "") return root.commands;
    if (q.length < 2) return [];
    const scored = [];
    for (const c of root.commands) {
      const name = c.name.toLowerCase();
      const extra = (c.hint + " " + c.words).toLowerCase();
      let s = 0;
      if (name.startsWith(q)) s = 4;
      else if (name.split(/[\s:\-_.?]+/).some(w => w.startsWith(q))) s = 3;
      else if (name.includes(q)) s = 2;
      else if (extra.includes(q)) s = 1;
      if (s > 0) scored.push({ c, s });
    }
    scored.sort((a, b) => b.s - a.s);
    return scored.map(x => x.c);
  }

  // Opens the FRIDAY tab of the left sidebar.
  function openTab() {
    // Switched off, the ask box is what is left of it.
    if ((Config.options.policies.friday ?? 1) === 0) {
      Quickshell.execDetached(["friday", "ask"]);
      return;
    }
    GlobalStates.policiesRequestTabIcon = "assistant";
    GlobalStates.openLeftSidebar();
  }

  // The rows to put first in Search: "Ask FRIDAY" with the typed words (Enter
  // asks), or, with nothing typed, "Ask FRIDAY" opening the FRIDAY tab. None
  // while a prefix mode (clipboard, files, ...) owns the list, or with the
  // FRIDAY tab switched off. `make` and `iconMaterial` are the launcher's own
  // result builder and icon type.
  function rows(query, prefixed, make, iconMaterial) {
    if (prefixed || (Config.options.policies.friday ?? 1) === 0)
      return [];
    const q = String(query || "").trim();
    return [make.createObject(null, {
      key: "friday:ask",
      name: "Ask FRIDAY",
      type: "FRIDAY",
      verb: q === "" ? "Open" : "Ask",
      comment: q === "" ? "Open FRIDAY and ask" : q,
      iconName: "assistant",
      iconType: iconMaterial,
      execute: () => { if (q === "") root.openTab(); else Quickshell.execDetached(["friday", "ask", q]); }
    })];
  }
}
