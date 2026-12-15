import QtQuick
import Quickshell
import Quickshell.Hyprland
import Quickshell.Wayland
import qs.common
import qs.components
import qs.services
import qs.link

// The "Show me" ring (link/Ring.qml) on this screen, if the spot is on it,
// with its label and the one-line reason. The whole layer lets clicks through
// (the mask is empty): the ring only points, so it goes away by the timer in
// Ring, by a new ring, private mode, `friday panic`, or another window taking
// the focus (the compositor's own event, below).
PanelWindow {
  id: overlay

  required property ShellScreen modelData
  screen: modelData

  // The spot in this screen's own coordinates.
  readonly property int rx: Ring.x - modelData.x
  readonly property int ry: Ring.y - modelData.y
  readonly property bool here: rx + Ring.width > 0 && ry + Ring.height > 0
                               && rx < modelData.width && ry < modelData.height

  visible: (Ring.shown && here) || ring.opacity > 0.01
  anchors { top: true; bottom: true; left: true; right: true }
  exclusionMode: ExclusionMode.Ignore
  color: "transparent"
  WlrLayershell.namespace: "friday-ring"
  WlrLayershell.layer: WlrLayer.Overlay
  mask: Region {}

  // The focused window changed: Ring decides whether that puts the ring away.
  Connections {
    target: Hyprland
    function onRawEvent(event) { if (event.name === "activewindowv2") Ring.focusChanged(); }
  }

  Rectangle {
    id: ring
    readonly property int pad: 6
    x: overlay.rx - pad
    y: overlay.ry - pad
    width: Ring.width + pad * 2
    height: Ring.height + pad * 2
    radius: Theme.radiusS + pad
    color: "transparent"
    border.width: 3
    border.color: Theme.accent
    opacity: Ring.shown && overlay.here ? 1 : 0
    Behavior on opacity { NumberAnimation { duration: Theme.medium } }

    // A slow pulse, so the eye finds it.
    SequentialAnimation on scale {
      running: ring.opacity > 0 && Theme.motion
      loops: Animation.Infinite
      NumberAnimation { from: 1.0; to: 1.08; duration: 650; easing.type: Easing.InOutQuad }
      NumberAnimation { from: 1.08; to: 1.0; duration: 650; easing.type: Easing.InOutQuad }
    }
  }

  // The label and the reason sit under the ring, label first (above it, the
  // reason first, near the bottom edge).
  readonly property real stack: (Ring.label !== "" ? labelBox.height + 6 : 0)
                                + (Ring.reason !== "" ? reasonBox.height + 6 : 0)
  readonly property bool above: ring.y + ring.height + stack + 8 > overlay.height

  Rectangle {
    id: labelBox
    visible: Ring.label !== ""
    opacity: ring.opacity
    x: Math.max(4, Math.min(ring.x, overlay.width - width - 4))
    y: overlay.above ? ring.y - height - 8 : ring.y + ring.height + 8
    width: text.implicitWidth + 20
    height: text.implicitHeight + 10
    radius: Theme.round(height)
    color: Theme.glass
    border.width: 1
    border.color: Theme.glassEdge
    Label {
      id: text
      anchors.centerIn: parent
      text: Ring.label
    }
  }

  // Why this control, in one line.
  Rectangle {
    id: reasonBox
    visible: Ring.reason !== ""
    opacity: ring.opacity
    readonly property real taken: Ring.label !== "" ? labelBox.height + 6 : 0
    x: Math.max(4, Math.min(ring.x, overlay.width - width - 4))
    y: overlay.above ? ring.y - taken - height - 8 : ring.y + ring.height + 8 + taken
    width: Math.min(reasonText.implicitWidth + 20, overlay.width - 8)
    height: reasonText.implicitHeight + 10
    radius: Theme.round(height)
    color: Theme.glass
    border.width: 1
    border.color: Theme.glassEdge
    Label {
      id: reasonText
      anchors.centerIn: parent
      width: parent.width - 20
      maximumLineCount: 1
      text: Ring.reason
    }
  }
}
