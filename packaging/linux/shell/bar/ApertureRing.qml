import QtQuick
import QtQuick.Shapes
import qs.common
import qs.components

// The aperture style's workspaces: the blades of FRIDAY's logo, one per
// workspace, in a small ring. The active blade is the accent and its number
// stands in the middle, workspaces in use are silver, empty ones dim. Click a
// blade to go there (the Workspaces item handles the scroll); Shift+click
// sends the focused window there, Ctrl+Shift+click sends it and goes too
// (services/BladeMove.qml, the switch blade-move). Past eight
// workspaces the blades get too thin to tell apart, so small numerals take
// over. Colours change with a short fade, only when a workspace changes.
//
// The ring's edge also shows what FRIDAY is doing (services/Living.qml, the
// switch living-aperture): a thin arc outside the blades, one look per state,
// a steady dot at the bottom in private mode. The arc turns slowly only while
// FRIDAY works, only when you can see it and motion and performance allow;
// every other state is still, and nothing runs at rest.
Item {
  id: root

  // One {active, used} per workspace, in order.
  property var slots: []
  property real size: 40
  // FRIDAY's state for the edge (Living.state), private mode, and whether the
  // slow turn may run.
  property string living: "idle"
  property bool privateMode: false
  property bool animate: false
  // Whether Shift+click may move the focused window (the switch is on, on
  // Hyprland, a window has focus); when it may, the hover note says so.
  property bool canMove: false
  signal picked(int index)
  signal moved(int index, bool follow)

  readonly property int count: slots.length
  readonly property bool numerals: count > 8
  // The active workspace (1-based; 0 when none), and what a screen reader or
  // the hover note says: "Workspace 2 of 5, 3 windows".
  readonly property int activeNumber: {
    for (let i = 0; i < slots.length; i++)
      if (slots[i].active)
        return i + 1;
    return 0;
  }
  readonly property string summary: {
    const s = root.slots[root.activeNumber - 1];
    const k = s && s.windows !== undefined ? s.windows : -1;
    return "Workspace " + root.activeNumber + " of " + root.count
      + (k >= 0 ? ", " + k + (k === 1 ? " window" : " windows") : "");
  }
  // A click on slot i: with Shift, move the window (and follow with Ctrl) when
  // that is allowed; otherwise switch to it as always.
  function clicked(i, mods) {
    if (root.canMove && (mods & Qt.ShiftModifier))
      root.moved(i, (mods & Qt.ControlModifier) !== 0);
    else
      root.picked(i);
  }
  Accessible.role: Accessible.List
  Accessible.name: root.summary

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
    return s.active ? Theme.accent : s.used ? Theme.subtext : Theme.alpha(Theme.faint, Theme.light ? 0.5 : 0.4);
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
          strokeColor: "transparent"
          Behavior on fillColor { ColorAnimation { duration: Theme.fast } }
          PathSvg { path: root.bladePath(blade.index, root.count) }
        }
      }
    }
  }

  // The active workspace's number, in the middle.
  Text {
    visible: !root.numerals && root.activeNumber > 0
    anchors.centerIn: parent
    text: root.activeNumber
    font.family: Theme.mono
    font.pixelSize: Math.round(root.size * 0.3)
    font.weight: Font.Bold
    color: Theme.text
  }

  // FRIDAY's state on the ring's edge. Idle: nothing. Listening: a full
  // ring. Thinking and acting: an arc that turns slowly (working only).
  // Waiting for your OK: a dashed ring in the warning colour. Error: a full
  // ring in the error colour. Private mode: a steady dot at the bottom,
  // whatever else shows.
  Item {
    id: edge
    visible: !root.numerals
    anchors.centerIn: parent
    width: 100; height: 100
    scale: root.size / 100

    readonly property string st: root.living
    readonly property bool arc: st === "thinking" || st === "acting"
    readonly property color tone: st === "error" ? Theme.error : st === "waiting" ? Theme.warn : Theme.accent

    Shape {
      id: edgeShape
      anchors.fill: parent
      visible: edge.st !== "idle"
      preferredRendererType: Shape.CurveRenderer
      ShapePath {
        strokeColor: edge.tone
        strokeWidth: 4
        fillColor: "transparent"
        capStyle: ShapePath.RoundCap
        strokeStyle: edge.st === "waiting" ? ShapePath.DashLine : ShapePath.SolidLine
        dashPattern: [5, 5.4]
        Behavior on strokeColor { ColorAnimation { duration: Theme.fast } }
        PathAngleArc {
          centerX: 50; centerY: 50; radiusX: 48.5; radiusY: 48.5
          startAngle: -90
          sweepAngle: edge.st === "thinking" ? 100 : edge.st === "acting" ? 250 : 360
        }
      }
      RotationAnimation on rotation {
        running: edge.arc && root.animate && root.visible
        onRunningChanged: if (!running) edgeShape.rotation = 0
        loops: Animation.Infinite
        from: 0
        to: 360
        duration: edge.st === "thinking" ? 3200 : 6400
      }
    }

    Rectangle {
      visible: root.privateMode
      x: 50 - width / 2
      y: 95 - height / 2
      width: 10; height: 10; radius: 5
      color: Theme.text
    }
  }

  // Hover: a short note under the ring ("Workspace 2 of 5, 3 windows").
  Timer { id: tipDelay; interval: 450; onTriggered: tip.shown = true }
  HoverHandler {
    id: hover
    onHoveredChanged: { tip.shown = false; if (hovered) tipDelay.restart(); else tipDelay.stop(); }
  }
  Rectangle {
    id: tip
    property bool shown: false
    visible: shown
    x: Math.round((root.width - width) / 2)
    y: root.height + 14
    width: tipText.implicitWidth + 16
    height: tipText.implicitHeight + 10
    radius: Theme.round(20)
    color: Theme.glassSolid
    border.width: 1
    border.color: Theme.glassEdge
    z: 10
    Text {
      id: tipText
      anchors.centerIn: parent
      text: root.summary + (root.canMove ? "\nShift+click: move the window here\nCtrl+Shift+click: move it and follow" : "")
      font.family: Theme.sans
      font.pixelSize: Theme.fontS
      color: Theme.text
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
      root.clicked(Math.round((deg - step * 0.33 + 360) % 360 / step) % root.count, m.modifiers);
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
          onClicked: m => root.clicked(num.index, m.modifiers)
        }
      }
    }
  }
}
