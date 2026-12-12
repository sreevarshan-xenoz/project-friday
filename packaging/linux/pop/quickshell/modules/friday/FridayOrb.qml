import QtQuick
import QtQuick.Shapes
import qs.modules.friday
import qs.modules.friday.link

// A copy of FRIDAY Shell's components/Orb.qml with FridayTheme for Theme (FRIDAY
// Material; new, not upstream) and `cutout` for the surface it sits on.
// FRIDAY's mark, the aperture F, and the one place the shell shows what
// FRIDAY is doing at a glance. Each mode is one of the logo's states, in the
// palette's colours (so every palette has its own mark):
//   ready      idle: silver blades, platinum F, still
//   listening  scanning: an accent ring of ticks turning round dim blades
//   working    thinking: dim blades turning, an accent dot at the centre
//              and an arc going round
//   speaking   active: accent blades, the F lit, a glow behind it
//   stopped    the idle mark in amber
//   offline    the idle mark, dim
// The shapes are drawn on a 100 x 100 box and scaled to size.
Item {
  id: root

  property real size: 22
  // The colour of whatever the mark sits on: the band that cuts the F from the blades.
  property color cutout: FridayTheme.bg
  // FRIDAY's state, with the voice on top: listening while a spoken ask is
  // heard, speaking while an answer is read out, stopped while the panic switch
  // is on (the bar's mark takes this default).
  property string mode: Friday.panicked ? "stopped"
    : Answer.state === "listening" ? "listening"
    : Friday.speaking ? "speaking" : Friday.mode

  implicitWidth: size
  implicitHeight: size

  readonly property string blades: "M50.00 6.00 A44 44 0 0 1 78.28 16.29 Q81.38 39.80 66.74 52.95 Q71.28 33.38 50.00 6.00 Z M88.11 28.00 A44 44 0 0 1 93.33 57.64 Q74.52 72.08 55.81 65.97 Q75.03 60.11 88.11 28.00 Z M88.11 72.00 A44 44 0 0 1 65.05 91.35 Q43.14 82.28 39.07 63.02 Q53.76 76.74 88.11 72.00 Z M50.00 94.00 A44 44 0 0 1 21.72 83.71 Q18.62 60.20 33.26 47.05 Q28.72 66.62 50.00 94.00 Z M11.89 72.00 A44 44 0 0 1 6.67 42.36 Q25.48 27.92 44.19 34.03 Q24.97 39.89 11.89 72.00 Z M11.89 28.00 A44 44 0 0 1 34.95 8.65 Q56.86 17.72 60.93 36.98 Q46.24 23.26 11.89 28.00 Z"
  readonly property string letter: "M44.40 24.00 L82.40 24.00 L71.70 33.00 L52.70 33.00 L48.40 44.00 L66.40 44.00 L57.00 52.00 L45.00 52.00 L36.40 74.00 L24.00 82.00 Z"

  readonly property bool offline: mode === "offline"
  readonly property bool scanning: mode === "listening"
  readonly property bool thinking: mode === "working"
  readonly property bool active: mode === "speaking"
  // The F shows when FRIDAY is at rest or answering; the busy states show
  // what is going on instead.
  readonly property bool showLetter: !scanning && !thinking

  // Dimmed blades need more of the colour on a light palette to show.
  readonly property real dim: FridayTheme.light ? 0.5 : 0.3
  readonly property bool turning: (scanning || thinking) && FridayTheme.motion && visible
  readonly property color bladeColor: offline ? FridayTheme.alpha(FridayTheme.faint, root.dim + 0.1)
    : mode === "stopped" ? FridayTheme.warn
    : active ? FridayTheme.accent
    : (scanning || thinking) ? FridayTheme.alpha(FridayTheme.subtext, root.dim)
    : FridayTheme.subtext

  // Glow behind the mark while it answers.
  Rectangle {
    id: glow
    anchors.centerIn: parent
    width: root.size * 0.7
    height: width
    radius: width / 2
    color: FridayTheme.alpha(FridayTheme.accent, 0.45)
    visible: root.active
    SequentialAnimation on scale {
      running: glow.visible && root.visible && FridayTheme.motion
      onRunningChanged: if (!running) glow.scale = 1
      loops: Animation.Infinite
      NumberAnimation { from: 0.85; to: 1.25; duration: 900; easing.type: Easing.InOutSine }
      NumberAnimation { from: 1.25; to: 0.85; duration: 900; easing.type: Easing.InOutSine }
    }
  }

  // The aperture iris: whenever FRIDAY's state changes, the mark closes a
  // little with a twist and opens again into the new state. One short run
  // per change, nothing while it stays put.
  property real iris: 1
  onModeChanged: if (FridayTheme.motion && root.visible) irisAnim.restart()
  SequentialAnimation {
    id: irisAnim
    NumberAnimation { target: root; property: "iris"; to: 0.55; duration: FridayTheme.fast; easing.type: Easing.InCubic }
    NumberAnimation { target: root; property: "iris"; to: 1; duration: FridayTheme.slow; easing.type: FridayTheme.spring }
  }

  // The 100 x 100 drawing, scaled about the middle.
  Item {
    anchors.centerIn: parent
    width: 100
    height: 100
    scale: root.size / 100
    transform: [
      Scale { origin.x: 50; origin.y: 50; xScale: root.iris; yScale: root.iris },
      Rotation { origin.x: 50; origin.y: 50; angle: (1 - root.iris) * -140 }
    ]

    // The blades turn slowly while FRIDAY is busy.
    Shape {
      id: bladeShape
      anchors.fill: parent
      preferredRendererType: Shape.CurveRenderer
      ShapePath {
        fillColor: root.bladeColor
        strokeColor: "transparent"
        PathSvg { path: root.blades }
      }
      RotationAnimation on rotation {
        running: root.turning
        onRunningChanged: if (!running) bladeShape.rotation = 0
        loops: Animation.Infinite
        from: 0
        to: 360
        duration: root.thinking ? 2400 : 6000
      }
    }

    // The F, cut out from the blades by a band of the background round it.
    Shape {
      anchors.fill: parent
      visible: root.showLetter
      preferredRendererType: Shape.CurveRenderer
      ShapePath {
        fillColor: root.cutout
        strokeColor: root.cutout
        strokeWidth: 13
        joinStyle: ShapePath.MiterJoin
        PathSvg { path: root.letter }
      }
      ShapePath {
        fillColor: root.offline ? FridayTheme.faint : FridayTheme.text
        strokeColor: "transparent"
        PathSvg { path: root.letter }
      }
    }

    // Scanning: a ring of ticks in the accent, turning.
    Item {
      id: ticks
      anchors.fill: parent
      visible: root.scanning
      Repeater {
        model: 12
        Item {
          required property int index
          anchors.fill: parent
          rotation: index * 30
          Rectangle {
            x: 50 - width / 2
            y: 1
            width: index % 3 === 0 ? 6 : 4
            height: index % 3 === 0 ? 14 : 9
            radius: 2
            color: FridayTheme.accent
          }
        }
      }
      RotationAnimation on rotation {
        running: ticks.visible && root.visible && FridayTheme.motion
        loops: Animation.Infinite
        from: 0
        to: 360
        duration: 4000
      }
    }

    // Thinking: an accent dot at the centre and an arc going round.
    Rectangle {
      id: dot
      visible: root.thinking
      x: 50 - width / 2
      y: 50 - height / 2
      width: 22
      height: 22
      radius: 11
      color: FridayTheme.accent
      SequentialAnimation on opacity {
        running: dot.visible && root.visible && FridayTheme.motion
        onRunningChanged: if (!running) dot.opacity = 1
        loops: Animation.Infinite
        NumberAnimation { from: 1; to: 0.45; duration: 700; easing.type: Easing.InOutSine }
        NumberAnimation { from: 0.45; to: 1; duration: 700; easing.type: Easing.InOutSine }
      }
    }
    Shape {
      anchors.fill: parent
      visible: root.thinking
      preferredRendererType: Shape.CurveRenderer
      ShapePath {
        strokeColor: FridayTheme.accent
        strokeWidth: 8
        fillColor: "transparent"
        capStyle: ShapePath.RoundCap
        PathAngleArc { centerX: 50; centerY: 50; radiusX: 45; radiusY: 45; startAngle: -90; sweepAngle: 100 }
      }
      RotationAnimation on rotation {
        running: root.thinking && root.visible && FridayTheme.motion
        loops: Animation.Infinite
        from: 0
        to: 360
        duration: 1100
      }
    }
  }
}
