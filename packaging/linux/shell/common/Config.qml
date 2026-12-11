pragma Singleton

import QtQuick
import Quickshell
import Quickshell.Io

// User settings from ~/.config/friday/shell.json. Every key is optional and
// the file itself may be missing or malformed: each accessor falls back to a
// default instead of erroring. Edits apply live.
//
//   {
//     "style": "aperture",      // "aperture" (the default: a floating capsule at the
//                               // top, the workspaces as the logo's blades, angled
//                               // corners), "ember" (bar flush with the top edge),
//                               // "lean" (the same bar; thin borders, small
//                               // gaps, no blur), "island" (three floating
//                               // pills), "dock" (a floating bar at the bottom)
//                               // "rail" (a slim column down the left edge)
//                               // "keystone" (one notch in the top's middle), "orbit" (two pills, middle clear)
//                               // "neon" (slim, square-cut, a hairline edge)
//                               // or "monolith" (a solid square slab, "//" between parts)
//     "palette": "core",        // FRIDAY's own: "core" (the logo's obsidian
//                               // and red), "ember", "polar", "frost", "moss",
//                               // "dawn" (light), "neon" (graphite, muted
//                               // cyan). "friday" = "ember"; an unknown name
//                               // (the retired "classic") shows as "core".
//     "clock24h": true,
//     "workspaces": 5,          // workspace slots always shown in the bar
//     "notificationTimeout": 6, // seconds; FRIDAY's own answers stay longer
//     "wallpaper": "/usr/share/friday/wallpapers/core/...jpg",
//                               // the desktop wallpaper, which `friday wallpaper`
//                               // sets and swaybg draws (FRIDAY OS); unset = your
//                               // own tool does; the lock screen shows it too
//     "dock": true,             // a dock along the bottom, up when the pointer
//                               // reaches the edge (off unless turned on);
//     "dockApps": ["firefox"],  // its pinned apps, as desktop entry ids
//     "textSize": 1,            // 1 to 4: text 1.0, 1.15, 1.3 or 1.5 times as big
//     "highContrast": false,    // the strongest text and edges, no glass
//     "polkit": true            // FRIDAY Shell asks for administrator passwords
//                               // (FRIDAY OS); off = your desktop's agent does
//   }
Singleton {
  id: root

  readonly property string path: (Quickshell.env("XDG_CONFIG_HOME") || Quickshell.env("HOME") + "/.config")
    + "/friday/shell.json"

  property var settings: ({})

  // Features switched off (`friday feature <name> off`): one name per line.
  property var featuresOff: []
  function featureOn(name) { return !root.featuresOff.includes(name); }
  // An opt-in switch (off until `friday feature <name> on` writes its flag
  // file in the config folder) that the shell reads: pet-etiquette and
  // pet-approvals and pet-drop.
  // file in the config folder) that the shell reads: pet-etiquette,
  // pet-approvals, pet-living and pet-ring.
  property bool petEtiquetteFlag: false
  readonly property bool petEtiquette: petEtiquetteFlag && featureOn("pet-etiquette")
  property bool petApprovalsFlag: false
  readonly property bool petApprovals: petApprovalsFlag && featureOn("pet-approvals")
  property bool petDropFlag: false
  property bool petProgressFlag: false
  readonly property bool petProgress: petProgressFlag && featureOn("pet-progress")
  readonly property bool petDrop: petDropFlag && featureOn("pet-drop")
  property bool petLivingFlag: false
  readonly property bool petLiving: petLivingFlag && featureOn("pet-living")
  property bool petRingFlag: false
  readonly property bool petRing: petRingFlag && featureOn("pet-ring")
  property bool petBubbleFlag: false
  readonly property bool petBubble: petBubbleFlag && featureOn("pet-bubble")

  readonly property var styles: ["aperture", "ember", "lean", "island", "dock", "rail", "keystone", "orbit", "statusline", "glaze", "blade", "taskbar", "neon", "monolith"]
  // A style and palette that go together (Look > Presets, friday shell
  // preset); keep in step with the CLI's list.
  readonly property var presets: [
    { name: "core", style: "aperture", palette: "core" },
    { name: "desk", style: "lean", palette: "walnut" },
    { name: "rose", style: "rail", palette: "rose" },
    { name: "nocturne", style: "island", palette: "nocturne" },
    { name: "mauve", style: "ember", palette: "mauve" },
    { name: "neon", style: "neon", palette: "neon" }
  ]
  readonly property var palettes: ["core", "ember", "polar", "frost", "moss", "dawn", "walnut", "rose", "nocturne", "mauve", "neon", "contrast"]
  readonly property string style: styles.includes(pick("style", "aperture")) ? pick("style", "aperture") : "aperture"
  readonly property string palette: pick("palette", "core") === "friday" ? "ember" : palettes.includes(pick("palette", "core")) ? pick("palette", "core") : "core"
  readonly property bool clock24h: pick("clock24h", true) === true
  readonly property int workspaces: Math.max(1, Math.min(10, Number(pick("workspaces", 5)) || 5))
  readonly property int notificationTimeout: Math.max(2, Number(pick("notificationTimeout", 6)) || 6)
  // Text size step 1-4 (1.0, 1.15, 1.3, 1.5 times) and high contrast (both off
  // unless turned on: friday shell text-size, friday shell high-contrast).
  readonly property int textSize: Math.max(1, Math.min(4, Math.round(Number(pick("textSize", 1)) || 1)))
  readonly property bool highContrast: pick("highContrast", false) === true
  // Solid surfaces instead of glass (friday shell reduce-transparency), and
  // the performance setting auto|full|low (friday shell performance; see Perf).
  readonly property bool reduceTransparency: pick("reduceTransparency", false) === true
  readonly property bool polkit: pick("polkit", false) === true
  // The workspaces show their apps' icons (off unless turned on).
  readonly property bool workspaceIcons: pick("workspaceIcons", false) === true
  // The dock along the bottom (off unless turned on).
  readonly property bool dock: pick("dock", false) === true
  // The CPU and memory rings on the desktop (off unless turned on; the aperture
  // bar's left block already shows both).
  readonly property bool systemWidget: pick("systemWidget", false) === true
  // The shelf on the right edge (off unless turned on).
  readonly property bool shelf: pick("shelf", false) === true
  // The desktop pet: one of FRIDAY's characters, or "off" (switch: desktop-pet).
  // Pets you added (friday shell pet add <folder>) come after them.
  readonly property var builtInPets: ["cookie", "ferro", "iris", "bolt", "kiri", "nox"]
  readonly property var pets: builtInPets.concat((Array.isArray(pick("customPets", [])) ? pick("customPets", []) : [])
    .filter(p => typeof p === "string" && /^[a-z0-9-]{2,20}$/.test(p) && !builtInPets.includes(p)))
  // Cookie was called Mote before 2026-12-03: an old setting still means Cookie.
  readonly property string petPick: pick("pet", "cookie") === "mote" ? "cookie" : pick("pet", "cookie")
  readonly property string pet: pets.includes(petPick) ? petPick : "off"
  readonly property bool petShown: pet !== "off" && featureOn("desktop-pet")
  // The bar slides away until the pointer reaches its edge (off unless on).
  readonly property bool barAutoHide: pick("barAutoHide", false) === true
  // The concave corners where a flush bar meets the screen (off: plain).
  readonly property bool barCorners: pick("barCorners", true) !== false
  // The bar's own background (off: its groups sit on the wallpaper).
  readonly property bool barBackground: pick("barBackground", true) !== false

  function pick(key, fallback) {
    const v = root.settings[key];
    return (v === undefined || v === null) ? fallback : v;
  }

  // Change one setting (the Look picker): merged into shell.json, which
  // every accessor re-reads, so it applies live.
  function set(key, value) {
    const next = Object.assign({}, root.settings);
    next[key] = value;
    // A chosen palette brings its own accent, not the wallpaper's.
    if (key === "palette") delete next.wallpaperAccent;
    root.settings = next;
    file.setText(JSON.stringify(next, null, 2) + "\n");
  }

  FileView {
    id: file
    path: root.path
    watchChanges: true
    atomicWrites: true
    printErrors: false
    onFileChanged: reload()
    onLoaded: {
      try {
        const obj = JSON.parse(text());
        root.settings = (obj && typeof obj === "object") ? obj : {};
      } catch (e) {
        console.warn("friday shell: ignoring malformed " + root.path);
        root.settings = {};
      }
    }
    onLoadFailed: root.settings = {}
  }

  FileView {
    id: offFile
    path: (Quickshell.env("XDG_CONFIG_HOME") || Quickshell.env("HOME") + "/.config") + "/friday/features-off"
    watchChanges: true
    printErrors: false
    onFileChanged: reload()
    onLoaded: root.featuresOff = text().split("\n").map(l => l.trim()).filter(l => l !== "")
    onLoadFailed: root.featuresOff = []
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

  FileView {
    id: approvalsFile
    path: (Quickshell.env("XDG_CONFIG_HOME") || Quickshell.env("HOME") + "/.config") + "/friday/pet-approvals"
    watchChanges: true
    printErrors: false
    onFileChanged: reload()
    onLoaded: root.petApprovalsFlag = true
    onLoadFailed: root.petApprovalsFlag = false
  }

  FileView {
    id: dropFile
    path: (Quickshell.env("XDG_CONFIG_HOME") || Quickshell.env("HOME") + "/.config") + "/friday/pet-drop"
    watchChanges: true
    printErrors: false
    onFileChanged: reload()
    onLoaded: root.petDropFlag = true
    onLoadFailed: root.petDropFlag = false
  }

  FileView {
    id: progressFile
    path: (Quickshell.env("XDG_CONFIG_HOME") || Quickshell.env("HOME") + "/.config") + "/friday/pet-progress"
    watchChanges: true
    printErrors: false
    onFileChanged: reload()
    onLoaded: root.petProgressFlag = true
    onLoadFailed: root.petProgressFlag = false
  }

  FileView {
    id: livingFile
    path: (Quickshell.env("XDG_CONFIG_HOME") || Quickshell.env("HOME") + "/.config") + "/friday/pet-living"
    watchChanges: true
    printErrors: false
    onFileChanged: reload()
    onLoaded: root.petLivingFlag = true
    onLoadFailed: root.petLivingFlag = false
  }

  FileView {
    id: ringFile
    path: (Quickshell.env("XDG_CONFIG_HOME") || Quickshell.env("HOME") + "/.config") + "/friday/pet-ring"
    watchChanges: true
    printErrors: false
    onFileChanged: reload()
    onLoaded: root.petRingFlag = true
    onLoadFailed: root.petRingFlag = false
  }

  FileView {
    id: bubbleFile
    path: (Quickshell.env("XDG_CONFIG_HOME") || Quickshell.env("HOME") + "/.config") + "/friday/pet-bubble"
    watchChanges: true
    printErrors: false
    onFileChanged: reload()
    onLoaded: root.petBubbleFlag = true
    onLoadFailed: root.petBubbleFlag = false
  }

  // A watch on a file that doesn't exist yet never fires when it appears, and
  // an atomic replace (friday shell style …) can drop it: re-read now and then.
  Timer {
    interval: 2000
    running: true
    repeat: true
    onTriggered: { file.reload(); offFile.reload(); etiquetteFile.reload(); approvalsFile.reload(); dropFile.reload(); livingFile.reload(); ringFile.reload(); bubbleFile.reload(); }
  }
}
