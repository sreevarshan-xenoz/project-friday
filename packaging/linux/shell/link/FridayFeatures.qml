pragma Singleton

import QtQuick
import Quickshell
import Quickshell.Io

// The `friday feature <name> off` switches: one name per line in
// ~/.config/friday/features-off. `on(name)` is true unless the name is listed.
// pet-etiquette is an opt-in switch (off until `friday feature pet-etiquette on`
// writes its flag file, ~/.config/friday/pet-etiquette), read here because the
// link's Etiquette needs it in both desktops.
Singleton {
  id: root

  property var off: []
  function on(name) { return !root.off.includes(name); }

  property bool petEtiquetteFlag: false
  readonly property bool petEtiquette: petEtiquetteFlag && on("pet-etiquette")

  FileView {
    id: offFile
    path: (Quickshell.env("XDG_CONFIG_HOME") || Quickshell.env("HOME") + "/.config") + "/friday/features-off"
    watchChanges: true
    printErrors: false
    onFileChanged: reload()
    onLoaded: root.off = text().split("\n").map(l => l.trim()).filter(l => l !== "")
    onLoadFailed: root.off = []
  }

  FileView {
    id: etiquetteFile
    path: (Quickshell.env("XDG_CONFIG_HOME") || Quickshell.env("HOME") + "/.config") + "/friday/pet-etiquette"
    watchChanges: true
    printErrors: false
    onFileChanged: reload()
    onLoaded: root.petEtiquetteFlag = true
    onLoadFailed: root.petEtiquetteFlag = false
  }

  // A watch on a file that doesn't exist yet never fires when it appears, and
  // an atomic replace can drop it: re-read now and then.
  Timer {
    interval: 2000
    running: true
    repeat: true
    onTriggered: { offFile.reload(); etiquetteFile.reload(); }
  }
}
