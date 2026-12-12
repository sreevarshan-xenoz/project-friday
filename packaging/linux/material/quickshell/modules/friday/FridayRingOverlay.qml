import QtQuick
import Quickshell
import Quickshell.Wayland
import Quickshell.Hyprland
import qs.modules.common
import qs.modules.common.widgets
import qs.modules.friday.link

// "Show me": a ring around a spot on the screen with a short label (`friday
// show` sends it as `ring point`), on the screen that holds the spot. It is a
// Material shape: a primary-coloured outline that breathes on the expressive
// spatial curve, and a label pill in the tonal surface colours. The whole
// layer lets clicks through. Loaded by FridayHost only while the ring shows.
// New in FRIDAY Material.
PanelWindow {
  id: overlay

  // The screen that holds the spot (the focused one when it holds none).
  readonly property var holder: Quickshell.screens.find(s => Ring.x >= s.x && Ring.x < s.x + s.width
    && Ring.y >= s.y && Ring.y < s.y + s.height)
  screen: holder ?? Quickshell.screens.find(s => s.name === Hyprland.focusedMonitor?.name) ?? Quickshell.screens[0] ?? null

  // The spot in this screen's own coordinates.
  readonly property int rx: Ring.x - (screen?.x ?? 0)
  readonly property int ry: Ring.y - (screen?.y ?? 0)

  visible: Ring.shown || ring.opacity > 0.01
  anchors { top: true; bottom: true; left: true; right: true }
  exclusionMode: ExclusionMode.Ignore
  color: "transparent"
  WlrLayershell.namespace: "quickshell:fridayRing"
  WlrLayershell.layer: WlrLayer.Overlay
  mask: Region {}

  Rectangle {
    id: ring
    readonly property int pad: 8
    x: overlay.rx - pad
    y: overlay.ry - pad
    width: Ring.width + pad * 2
    height: Ring.height + pad * 2
    radius: Appearance.rounding.small + pad
    color: Qt.alpha(Appearance.colors.colPrimary, 0.12)
    border.width: 3
    border.color: Appearance.colors.colPrimary
    opacity: Ring.shown ? 1 : 0
    Behavior on opacity { animation: Appearance.animation.elementMoveFast.numberAnimation.createObject(this) }

    // A slow breath, so the eye finds it; still when animations are off.
    SequentialAnimation on scale {
      running: ring.opacity > 0 && !Appearance.reducedMotion
      loops: Animation.Infinite
      NumberAnimation { from: 1.0; to: 1.06; duration: Appearance.animationCurves.expressiveSlowSpatialDuration; easing.type: Easing.InOutSine }
      NumberAnimation { from: 1.06; to: 1.0; duration: Appearance.animationCurves.expressiveSlowSpatialDuration; easing.type: Easing.InOutSine }
    }
  }

  // The label sits under the ring (above it near the bottom edge).
  Rectangle {
    visible: Ring.label !== ""
    opacity: ring.opacity
    readonly property bool above: ring.y + ring.height + height + 8 > overlay.height
    x: Math.max(4, Math.min(ring.x, overlay.width - width - 4))
    y: above ? ring.y - height - 8 : ring.y + ring.height + 8
    width: labelText.implicitWidth + 24
    height: labelText.implicitHeight + 12
    radius: height / 2
    color: Appearance.colors.colPrimaryContainer
    StyledText {
      id: labelText
      anchors.centerIn: parent
      text: Ring.label
      font.weight: Font.DemiBold
      color: Appearance.colors.colOnPrimaryContainer
    }
  }
}
