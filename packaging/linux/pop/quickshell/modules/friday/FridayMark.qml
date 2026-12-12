import QtQuick
import QtQuick.Shapes
import Quickshell
import qs.modules.common
import qs.modules.common.widgets
import qs.modules.friday.link

// FRIDAY's mark, the aperture F, as a Pop block: the logo on a round keycap (outline, cream
// ring, hard shadow), with FRIDAY's state drawn on the ring around it:
//   ready      still, nothing on the ring
//   working    an accent arc turning round it
//   listening  an accent ring breathing
//   speaking   a steady accent ring
//   stopped    an amber ring (the panic switch is on)
//   offline    the whole mark dim
// `mode` follows the link (Friday, Answer); a caller may set it. New in FRIDAY Pop.
Item {
  id: root

  readonly property var mt: Theme.of(QsWindow.window)

  property real size: 34
  property string mode: Friday.panicked ? "stopped"
    : Answer.state === "listening" ? "listening"
    : Friday.speaking ? "speaking" : Friday.mode
  property bool pressed: false

  readonly property color stateColor: mode === "stopped" ? "#FFB020" : mt.accentCyan
  readonly property bool turning: mode === "working" && FridayTheme.motion && root.visible

  implicitWidth: size + 2
  implicitHeight: size + 3
  opacity: mode === "offline" ? 0.5 : 1

  Pill {
    id: disc
    anchors.fill: parent
    cornerRadius: width / 2
    ringWidth: Math.max(3, Math.round(root.size / 9))
    shadowDy: 3
    pressed: root.pressed
    fillColor: "#111318"

    Image {
      anchors.fill: parent
      anchors.margins: -2
      source: Qt.resolvedUrl(Directories.asset("images/friday.svg"))
      sourceSize: Qt.size(Math.ceil(root.size * 2), Math.ceil(root.size * 2))
      fillMode: Image.PreserveAspectFit
      smooth: true
    }
  }

  // The state on the ring: nothing at rest.
  Item {
    id: halo
    x: 0
    y: disc.pressed ? 3 : 0
    width: root.size
    height: root.size
    visible: root.mode === "working" || root.mode === "listening" || root.mode === "speaking" || root.mode === "stopped"

    Shape {
      anchors.fill: parent
      layer.enabled: true
      layer.samples: 4
      visible: root.mode === "working"
      rotation: 0
      RotationAnimator on rotation { from: 0; to: 360; duration: 1100; loops: Animation.Infinite; running: root.turning }
      ShapePath {
        strokeColor: root.stateColor
        strokeWidth: 3
        fillColor: "transparent"
        capStyle: ShapePath.RoundCap
        PathAngleArc { centerX: root.size / 2; centerY: root.size / 2; radiusX: root.size / 2 - 1.5; radiusY: root.size / 2 - 1.5; startAngle: -90; sweepAngle: 110 }
      }
    }
    Rectangle {
      anchors.fill: parent
      visible: root.mode !== "working"
      radius: width / 2
      color: "transparent"
      border.width: 3
      border.color: root.stateColor
      opacity: root.mode === "listening" ? breathe : 1
      property real breathe: 1
      SequentialAnimation on breathe {
        running: root.mode === "listening" && FridayTheme.motion && root.visible
        loops: Animation.Infinite
        NumberAnimation { to: 0.25; duration: 520; easing.type: Easing.InOutSine }
        NumberAnimation { to: 1; duration: 520; easing.type: Easing.InOutSine }
      }
    }
  }
}
