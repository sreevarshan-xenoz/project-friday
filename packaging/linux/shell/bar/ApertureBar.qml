import QtQuick
import QtQuick.Layouts
import QtQuick.Shapes
import Quickshell
import Quickshell.Wayland
import qs.common
import qs.components
import qs.services

// The aperture style's bar (Theme.aperture, the default): not a bar across
// the screen but a few floating pieces, cut at angles like the logo's blades.
//   middle   a glass capsule: the workspaces as the blades of FRIDAY's logo
//            (bar/ApertureRing.qml, via Workspaces), the clock and the date.
//            It is the aperture island too (bar/Island.qml): listening,
//            working, an answer ready and the player grow out of it, and the
//            player drops below it.
//   left     the apps button, FRIDAY's mark (click: open FRIDAY), CPU/memory
//   right    the tools, tray, player chip and status, then the power block
//            in the accent, slanted like a blade
// The glass, the palette, text size, high contrast and reduced motion are
// the shell's own (Theme); nothing here runs unless something changes.
PanelWindow {
  id: bar

  required property ShellScreen modelData
  screen: modelData

  anchors { top: true; left: true; right: true }
  // Room for the island to open below the capsule (masked, so clicks pass).
  implicitHeight: Theme.barReach + 40
  exclusionMode: ExclusionMode.Normal
  exclusiveZone: Theme.barReach
  color: "transparent"
  WlrLayershell.namespace: "friday-bar"
  WlrLayershell.layer: WlrLayer.Top

  // Only the pieces take input.
  mask: Region {
    Region { item: leftBlock }
    Region { item: capsule }
    Region { item: centre.capsule }
    Region { item: rightBlock }
    Region { item: powerBlock }
  }

  // A piece of the bar: a polygon with angled cuts, filled with glass and
  // edged by a hairline. Its children sit in a row inside.
  component Block: Item {
    id: blk
    default property alias content: row.data
    property color fill: Theme.glass
    property color edge: Theme.glassEdge
    // How far the corners are cut, and whether the left edge is slanted
    // (the power block) instead.
    property real cut: 10
    property bool slant: false
    property int padL: 12
    property int padR: 12
    property alias spacing: row.spacing

    implicitWidth: row.implicitWidth + padL + padR
    implicitHeight: 36
    readonly property var points: {
      const w = width - 0.5, h = height - 0.5, c = cut, o = 0.5;
      const p = slant
        ? [[c + 4, o], [w - c, o], [w, c], [w, h - c], [w - c, h], [o, h]]
        : [[c, o], [w - c, o], [w, c], [w, h - c], [w - c, h], [c, h], [o, h - c], [o, c]];
      return p.concat([p[0]]).map(q => Qt.point(q[0], q[1]));
    }

    Shape {
      anchors.fill: parent
      preferredRendererType: Shape.CurveRenderer
      ShapePath {
        fillColor: blk.fill
        strokeColor: Config.barBackground ? blk.edge : "transparent"
        strokeWidth: 1
        joinStyle: ShapePath.MiterJoin
        PathPolyline { path: blk.points }
      }
    }
    RowLayout {
      id: row
      anchors.verticalCenter: parent.verticalCenter
      x: blk.padL
      spacing: 8
    }
  }

  // Left: apps, FRIDAY, CPU and memory.
  Block {
    id: leftBlock
    x: Theme.barInset
    y: Theme.barInset + 4
    cut: 9
    padL: 10
    padR: 14
    spacing: 8
    IconButton {
      tooltip: "Apps"
      icon: Icons.apps
      size: 26
      iconSize: 16
      active: Shell.isOpen("launcher", bar.modelData.name)
      onClicked: Shell.toggle("launcher", bar.modelData.name)
    }
    Item {
      implicitWidth: 22; implicitHeight: 22
      Accessible.role: Accessible.Button
      Accessible.name: "FRIDAY"
      Orb { anchors.centerIn: parent; size: 22 }
      MouseArea {
        anchors.fill: parent; anchors.margins: -4
        cursorShape: Qt.PointingHandCursor
        onClicked: Shell.toggle("friday", bar.modelData.name)
      }
    }
    ResourcesChip {}
  }

  // Middle: the capsule, with the workspace ring and the island.
  Block {
    id: capsule
    x: Math.round((bar.width - width) / 2)
    y: Theme.barInset
    cut: 14
    padL: 14
    padR: 6
    spacing: 8
    implicitHeight: Theme.barHeight
    Workspaces { screen: bar.modelData; ring: true }
    // A fine line between the ring and the time.
    Rectangle { implicitWidth: 1; implicitHeight: 20; color: Theme.glassEdge }
    Island {
      id: centre
      screenName: bar.modelData.name
      compact: true
    }
  }

  // Right: tools, tray, player, status.
  Block {
    id: rightBlock
    x: powerBlock.x - 6 - width
    y: Theme.barInset + 4
    cut: 9
    padL: 14
    padR: 10
    spacing: 10
    ToolButtons {}
    Tray {}
    MediaChip {}
    StatusCluster {
      onClicked: Shell.toggle("control", bar.modelData.name)
    }
  }

  // The power block: the accent, slanted on its left edge.
  Block {
    id: powerBlock
    x: bar.width - Theme.barInset - width
    y: Theme.barInset + 4
    cut: 9
    slant: true
    padL: 20
    padR: 12
    fill: powerMouse.containsMouse || Shell.isOpen("session", bar.modelData.name)
      ? Qt.lighter(Theme.accent, 1.15) : Theme.accent
    edge: "transparent"
    Behavior on fill { ColorAnimation { duration: Theme.fast } }
    Glyph {
      text: Icons.power
      size: 16
      color: Theme.onAccent
    }
    Accessible.role: Accessible.Button
    Accessible.name: "Power and session"
    MouseArea {
      id: powerMouse
      anchors.fill: parent
      hoverEnabled: true
      cursorShape: Qt.PointingHandCursor
      onClicked: Shell.toggle("session", bar.modelData.name)
    }
  }
}
