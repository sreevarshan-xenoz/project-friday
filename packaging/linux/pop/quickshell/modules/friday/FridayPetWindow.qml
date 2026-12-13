import QtQuick
import Quickshell
import Quickshell.Wayland
import Quickshell.Hyprland
import qs.modules.friday.link

// The pet's window: the pet's box (a square, room for its bubble and den) in the bottom-right
// corner, on the Top layer (Hyprland draws a fullscreen window over it), and only the pet's
// square (and its bubble and den while shown) takes the pointer. This shell has no always-up
// full-screen click-through window to host the pet (FRIDAY Material draws it inside one), so it
// has this small one, the size of the pet's box and not of the screen. Loaded by FridayHost
// only while the pet is shown. New in FRIDAY Pop; not part of upstream.
PanelWindow {
  id: win

  screen: Quickshell.screens[0] ?? null
  anchors { bottom: true; right: true }
  // Quickshell drops a margin that changes between the window being made and the compositor's first
  // configure, and the pet-living flag loads in that gap (the window then kept its old 13 px margin until
  // the switch was toggled): the margin follows the pet's only once the window has been up a moment.
  property bool settled: false
  Timer { running: true; interval: 500; onTriggered: win.settled = true }
  margins.right: win.settled ? pet.winRight : pet.marginRight
  margins.bottom: win.settled ? pet.winBottom : pet.marginBottom
  implicitWidth: pet.boxWidth
  implicitHeight: pet.boxHeight
  mask: Region { item: pet.maskHit; Region { item: pet.maskBubble } Region { item: pet.maskDen } }
  exclusionMode: ExclusionMode.Ignore
  color: "transparent"
  visible: pet.present
  WlrLayershell.namespace: "sekaipop-friday-pet"
  WlrLayershell.layer: WlrLayer.Top
  // Keys (Esc on the drop and approval cards) only while a card is open; the drop card opens on a drop and the
  // approval card on a click on the pet, so no focus is taken from what you are typing.
  WlrLayershell.keyboardFocus: pet.cardOpen ? WlrKeyboardFocus.OnDemand : WlrKeyboardFocus.None

  // A fullscreen window on the focused workspace: the pet stops (its timers and sprites) while it is up.
  readonly property var focusedWorkspace: Hyprland.focusedMonitor ? Hyprland.focusedMonitor.activeWorkspace : null
  readonly property bool fullscreenNow: !!(win.focusedWorkspace && win.focusedWorkspace.lastIpcObject
                                           && win.focusedWorkspace.lastIpcObject.hasfullscreen)
  // Hyprland says "fullscreen" when a window goes in or out of it; the 150 ms beat collapses a burst.
  Connections {
    target: Hyprland
    function onRawEvent(event) {
      if (event.name === "fullscreen" || event.name === "workspace" || event.name === "workspacev2"
          || event.name === "focusedmon" || event.name === "focusedmonv2" || event.name === "openwindow"
          || event.name === "closewindow" || event.name === "movewindow" || event.name === "movewindowv2")
        fullscreenWatch.restart()
    }
  }
  Timer { id: fullscreenWatch; interval: 150; onTriggered: Hyprland.refreshWorkspaces() }

  FridayPet {
    id: pet
    anchors.fill: parent
    boxed: true
    screenName: win.screen?.name ?? ""
    fullscreen: win.fullscreenNow
  }
}
