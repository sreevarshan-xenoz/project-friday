pragma Singleton

import QtQuick
import Quickshell
import Quickshell.Io
import qs.modules.friday.link

// Which pet to show, the way FRIDAY Shell decides it (its common/Config.qml):
// shell.json "pet" (cookie, ferro, iris, bolt, kiri, nox, a pet you added, or
// "off"), the switch `desktop-pet`, and where the sprite sheets are (FRIDAY
// Shell's pets/ folder: one set of characters for both desktops). Read-only;
// `friday shell pet` writes the choice. New in FRIDAY Material.
Singleton {
  id: root

  readonly property var builtIn: ["cookie", "ferro", "iris", "bolt", "kiri", "nox"]
  property var settings: ({})

  function pick(key, fallback) {
    const v = root.settings[key];
    return (v === undefined || v === null) ? fallback : v;
  }

  readonly property var pets: builtIn.concat((Array.isArray(pick("customPets", [])) ? pick("customPets", []) : [])
    .filter(p => typeof p === "string" && /^[a-z0-9-]{2,20}$/.test(p) && !builtIn.includes(p)))
  // Cookie was called Mote before 2026-12-03: an old setting still means Cookie.
  readonly property string petPick: pick("pet", "cookie") === "mote" ? "cookie" : pick("pet", "cookie")
  readonly property string pet: pets.includes(petPick) ? petPick : "off"
  readonly property bool shown: pet !== "off" && FridayFeatures.on("desktop-pet")
  // True while Material's corner window (ScreenCorners.qml) is there and draws the pet
  // itself; then no window of its own is made for it (FridayHost.qml).
  property bool hosted: false

  readonly property string shareDir: (Quickshell.env("FRIDAY_SHARE_DIR") || "/usr/share/friday")
  readonly property string builtInDir: "file://" + shareDir + "/shell/pets/"
  readonly property string dataDir: (Quickshell.env("XDG_DATA_HOME") || Quickshell.env("HOME") + "/.local/share") + "/friday"

  FileView {
    id: file
    path: (Quickshell.env("XDG_CONFIG_HOME") || Quickshell.env("HOME") + "/.config") + "/friday/shell.json"
    watchChanges: true
    printErrors: false
    onFileChanged: reload()
    onLoaded: {
      try {
        const obj = JSON.parse(text());
        root.settings = (obj && typeof obj === "object") ? obj : {};
      } catch (e) {
        root.settings = {};
      }
    }
    onLoadFailed: root.settings = {}
  }
}
