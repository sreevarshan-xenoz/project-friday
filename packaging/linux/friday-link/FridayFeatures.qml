pragma Singleton

import QtQuick
import Quickshell
import Quickshell.Io

// The `friday feature <name> off` switches: one name per line in
// ~/.config/friday/features-off. `on(name)` is true unless the name is listed.
// pet-etiquette is an opt-in switch (off until `friday feature pet-etiquette on`
// writes its flag file, ~/.config/friday/pet-etiquette), read here because the
// link's Etiquette needs it in both desktops. pet-drop is the same kind of switch
// (~/.config/friday/pet-drop), read here because the link's PetDropCard needs it
// in the Material and Pop pets. pet-approvals is the same kind of switch
// (~/.config/friday/pet-approvals), read here because the link's PetApprovalCard needs it
// in the Material and Pop pets. pet-progress is the same kind of switch
// (~/.config/friday/pet-progress), read here because the link's PetProgress needs it
// in the Material and Pop pets. pet-ring is the same kind of switch
// (~/.config/friday/pet-ring), read here because the link's PetWhyCard and PetRingCard need it
// in the Material and Pop pets. pet-bubble is the same kind of switch
// (~/.config/friday/pet-bubble), read here because the link's PetAskBox needs it
// in the Material and Pop pets. pet-living is the same kind of switch
// (~/.config/friday/pet-living), read here because the Material and Pop pets live
// (baby and teen stages, sleep, walks) as FRIDAY Shell's does. pet-gaze is the same kind of switch
// (~/.config/friday/pet-gaze), read here because the Material and Pop pets lean toward the
// pointer over them as FRIDAY Shell's does.
Singleton {
  id: root

  property var off: []
  function on(name) { return !root.off.includes(name); }

  property bool petEtiquetteFlag: false
  readonly property bool petEtiquette: petEtiquetteFlag && on("pet-etiquette")

  property bool petDropFlag: false
  readonly property bool petDrop: petDropFlag && on("pet-drop")

  property bool petApprovalsFlag: false
  readonly property bool petApprovals: petApprovalsFlag && on("pet-approvals")

  property bool petProgressFlag: false
  readonly property bool petProgress: petProgressFlag && on("pet-progress")

  property bool petRingFlag: false
  readonly property bool petRing: petRingFlag && on("pet-ring")

  property bool petBubbleFlag: false
  readonly property bool petBubble: petBubbleFlag && on("pet-bubble")

  property bool petLivingFlag: false
  readonly property bool petLiving: petLivingFlag && on("pet-living")

  property bool petGazeFlag: false
  readonly property bool petGaze: petGazeFlag && on("pet-gaze")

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
    id: approvalsFile
    path: (Quickshell.env("XDG_CONFIG_HOME") || Quickshell.env("HOME") + "/.config") + "/friday/pet-approvals"
    watchChanges: true
    printErrors: false
    onFileChanged: reload()
    onLoaded: root.petApprovalsFlag = true
    onLoadFailed: root.petApprovalsFlag = false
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
    id: gazeFile
    path: (Quickshell.env("XDG_CONFIG_HOME") || Quickshell.env("HOME") + "/.config") + "/friday/pet-gaze"
    watchChanges: true
    printErrors: false
    onFileChanged: reload()
    onLoaded: root.petGazeFlag = true
    onLoadFailed: root.petGazeFlag = false
  }

  // A watch on a file that doesn't exist yet never fires when it appears, and
  // an atomic replace can drop it: re-read now and then.
  Timer {
    interval: 2000
    running: true
    repeat: true
    onTriggered: { offFile.reload(); etiquetteFile.reload(); dropFile.reload(); approvalsFile.reload(); progressFile.reload(); ringFile.reload(); bubbleFile.reload(); livingFile.reload(); gazeFile.reload(); }
  }
}
