import QtQuick
import Quickshell
import Quickshell.Wayland
import Quickshell.Hyprland
import qs.modules.common
import qs.modules.common.widgets
import qs.modules.friday.link

// "Show me": a ring around a spot on the screen with a short label (`friday show` sends it as
// `ring point`), on the screen that holds the spot. A Pop block: a navy outline, a cream ring,
// the accent colour and a hard shadow, and the label a keycap. It pops in with the shell's
// pop-in (340 ms OutBack) and is swallowed (170 ms InCubic) when it goes. The whole layer lets
// clicks through. Loaded by FridayHost only while the ring shows. New in FRIDAY Pop.
PanelWindow {
  id: overlay

  readonly property var mt: Theme.of(overlay)

  // The screen that holds the spot (the focused one when it holds none).
  readonly property var holder: Quickshell.screens.find(s => Ring.x >= s.x && Ring.x < s.x + s.width
    && Ring.y >= s.y && Ring.y < s.y + s.height)
  screen: holder ?? Quickshell.screens.find(s => s.name === Hyprland.focusedMonitor?.name) ?? Quickshell.screens[0] ?? null

  // The spot in this screen's own coordinates.
  readonly property int rx: Ring.x - (screen?.x ?? 0)
  readonly property int ry: Ring.y - (screen?.y ?? 0)

  property real pop: 0
  Connections {
    target: Ring
    function onShownChanged() {
      if (Ring.shown) { swallow.stop(); if (FridayTheme.motion) popIn.restart(); else overlay.pop = 1; }
      else { popIn.stop(); if (FridayTheme.motion) swallow.restart(); else overlay.pop = 0; }
    }
  }
  Component.onCompleted: if (Ring.shown) popIn.restart()
  NumberAnimation { id: popIn; target: overlay; property: "pop"; to: 1; duration: 340; easing.type: Easing.OutBack; easing.overshoot: 1.3 }
  NumberAnimation { id: swallow; target: overlay; property: "pop"; to: 0; duration: 170; easing.type: Easing.InCubic }

  visible: Ring.shown || overlay.pop > 0.01
  anchors { top: true; bottom: true; left: true; right: true }
  exclusionMode: ExclusionMode.Ignore
  color: "transparent"
  WlrLayershell.namespace: "sekaipop-friday-ring"
  WlrLayershell.layer: WlrLayer.Overlay
  mask: Region {}

  Item {
    id: ring
    readonly property int pad: 8
    x: overlay.rx - pad
    y: overlay.ry - pad
    width: Ring.width + pad * 2
    height: Ring.height + pad * 2
    opacity: Math.min(1, overlay.pop * 6)
    transform: Scale { origin.x: ring.width / 2; origin.y: ring.height / 2; xScale: Math.max(0, overlay.pop); yScale: Math.max(0, overlay.pop) }

    // The hard shadow, then the outline, the cream ring and the accent, like every Pop block.
    Rectangle { x: 3; y: 4; width: parent.width; height: parent.height; radius: 18; color: mt.lineShadow; opacity: 0.6 }
    Rectangle {
      anchors.fill: parent
      radius: 18
      color: "transparent"
      border.width: 6
      border.color: mt.colBorder
      Rectangle {
        anchors.fill: parent
        anchors.margins: 3
        radius: 15
        color: "transparent"
        border.width: 2
        border.color: "#ffffff"
        Rectangle {
          anchors.fill: parent
          anchors.margins: 2
          radius: 13
          color: Qt.rgba(mt.accentCyan.r, mt.accentCyan.g, mt.accentCyan.b, 0.14)
          border.width: 3
          border.color: mt.accentCyan
        }
      }
    }
  }

  // The label sits under the ring (above it near the bottom edge): a keycap.
  Item {
    id: tag
    visible: Ring.label !== ""
    opacity: ring.opacity
    readonly property bool above: ring.y + ring.height + height + 12 > overlay.height
    x: Math.max(4, Math.min(ring.x, overlay.width - width - 4))
    y: above ? ring.y - height - 10 : ring.y + ring.height + 10
    width: label.width
    height: label.height
    FridayKey { id: label; text: Ring.label; lit: true; enabled: false; opacity: 1 }
  }
}
