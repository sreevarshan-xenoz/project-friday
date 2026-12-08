import QtQuick
import QtQuick.Shapes
import qs.common
import qs.components

// The aperture style's workspaces: the blades of FRIDAY's logo, one per
// workspace, in a small ring. The active blade is the accent with a soft
// glow, workspaces in use are lighter, empty ones dim. Click a blade to go
// there (the Workspaces item handles the scroll). Past eight workspaces the
// blades get too thin to tell apart, so small numerals take over. Colours
// change with a short fade, only when a workspace changes; nothing else
// moves.
Item {
  id: root

  // One {active, used} per workspace, in order.
  property var slots: []
  property real size: 34
  signal picked(int index)

  readonly property int count: slots.length
  readonly property bool numerals: count > 8

  implicitWidth: numerals ? numRow.implicitWidth : size
  implicitHeight: numerals ? numRow.implicitHeight : size

  // One blade of n, the logo's blade (drawn on a 100 x 100 box) turned to
  // slot i: the outer arc, then back in along a curve to the hub.
  function bladePath(i, n) {
    const step = 360 / n, a = i * step;
    const p = (r, k) => {
      const t = (a + k * step) * Math.PI / 180;
      return (50 + r * Math.sin(t)).toFixed(2) + " " + (50 - r * Math.cos(t)).toFixed(2);
    };
    return "M" + p(44, 0) + " A44 44 0 0 1 " + p(44, 0.667) + " Q" + p(33, 1.2) + " " + p(17, 1.55)
      + " Q" + p(27, 0.867) + " " + p(44, 0) + " Z";
  }
  function colourOf(s) {
    return s.active ? Theme.accent : s.used ? Theme.subtext : Theme.alpha(Theme.faint, Theme.light ? 0.55 : 0.5);
  }

  // The blades.
  Item {
    id: ring
    visible: !root.numerals
    anchors.centerIn: parent
    width: 100; height: 100
    scale: root.size / 100

    Repeater {
      model: root.numerals ? 0 : root.count
      Shape {
        id: blade
        required property int index
        readonly property var s: root.slots[index] || ({ active: false, used: false })
        anchors.fill: parent
        // The active one on top, so its glow isn't cut by the next blade.
        z: s.active ? 1 : 0
        preferredRendererType: Shape.CurveRenderer
        ShapePath {
          fillColor: root.colourOf(blade.s)
          strokeColor: blade.s.active ? Theme.alpha(Theme.accent, 0.4) : "transparent"
          strokeWidth: blade.s.active ? 9 : 0
          joinStyle: ShapePath.RoundJoin
          Behavior on fillColor { ColorAnimation { duration: Theme.medium } }
          Behavior on strokeColor { ColorAnimation { duration: Theme.medium } }
          PathSvg { path: root.bladePath(blade.index, root.count) }
        }
      }
    }
  }

  // The click: which blade, from the angle round the hub.
  MouseArea {
    anchors.fill: parent
    visible: !root.numerals
    cursorShape: Qt.PointingHandCursor
    onClicked: m => {
      const dx = m.x - width / 2, dy = m.y - height / 2;
      if (root.count < 1 || dx * dx + dy * dy < 9)
        return;
      // From the top, clockwise; a blade's body is centred a third of a step past its start.
      const deg = (Math.atan2(dx, -dy) * 180 / Math.PI + 360) % 360;
      const step = 360 / root.count;
      root.picked(Math.round((deg - step * 0.33 + 360) % 360 / step) % root.count);
    }
  }

  // Numerals, for nine and ten workspaces.
  Row {
    id: numRow
    visible: root.numerals
    anchors.centerIn: parent
    spacing: 7
    Repeater {
      model: root.numerals ? root.count : 0
      Item {
        id: num
        required property int index
        readonly property var s: root.slots[index] || ({ active: false, used: false })
        implicitWidth: label.implicitWidth
        implicitHeight: label.implicitHeight
        Text {
          id: label
          text: num.index + 1
          font.family: Theme.mono
          font.pixelSize: Theme.fontS
          font.weight: num.s.active ? Font.Bold : Font.Medium
          color: num.s.active ? Theme.accent : num.s.used ? Theme.subtext : Theme.faint
          Behavior on color { ColorAnimation { duration: Theme.medium } }
        }
        MouseArea {
          anchors.fill: parent
          anchors.margins: -3
          cursorShape: Qt.PointingHandCursor
          onClicked: root.picked(num.index)
        }
      }
    }
  }
}
