import QtQuick
import Quickshell
import Quickshell.Wayland
import qs.modules.friday.link

// The pet's own small window: only the fallback, for a Material set up without the one
// click-through corner window that hosts the pet (ScreenCorners.qml: it is not there
// when "fake screen rounding" is off or the hot corners are on). It is the pet's box
// in the bottom-right corner on the Top layer (Hyprland draws a fullscreen window over
// it), and only the pet's square (and its bubble and den while shown) takes the
// pointer. New in FRIDAY Material.
PanelWindow {
  id: win

  screen: Quickshell.screens[0] ?? null
  anchors { bottom: true; right: true }
  margins.right: pet.marginRight
  margins.bottom: pet.marginBottom
  implicitWidth: pet.boxWidth
  implicitHeight: pet.boxHeight
  mask: Region { item: pet.maskHit; Region { item: pet.maskBubble } Region { item: pet.maskDen } }
  exclusionMode: ExclusionMode.Ignore
  color: "transparent"
  visible: pet.present
  WlrLayershell.namespace: "friday-pet"
  WlrLayershell.layer: WlrLayer.Top
  // Keys (Esc on the drop card) only while the card is open; it opens on a drop, so no focus is taken from what you are typing.
  WlrLayershell.keyboardFocus: pet.dropOpen ? WlrKeyboardFocus.OnDemand : WlrKeyboardFocus.None

  FridayPet {
    id: pet
    anchors.fill: parent
    screenName: win.screen?.name ?? ""
  }
}
