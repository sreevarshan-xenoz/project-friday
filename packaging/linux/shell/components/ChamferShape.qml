import QtQuick
import QtQuick.Shapes
import qs.common

// One surface in the aperture style's shape language: a glass panel with its
// corners cut at an angle, like the logo's blades (the bar's capsules, the
// ask card, the drawers, notifications, the tour and the OSD all use it).
// A filled polygon with a hairline edge; no blur, no animation of its own.
//   cut           how far every corner is cut, in px (Theme.chamfer for a
//                 surface; cutTL/TR/BR/BL override one corner)
//   slant         the left edge runs on a slant instead (the power block)
//   radius        what the cut becomes when it is 0, in every other style:
//                 a plain rounded rectangle, so callers look as they did
//   highlight     a thin light along the top edge (not in high contrast or
//                 on solid surfaces)
//   accentCorner  "tl" "tr" "br" "bl": a short run of the accent colour on
//                 that corner's cut, a restrained red edge; "" for none
Item {
  id: root

  property real cut: Theme.chamfer
  property real cutTL: cut
  property real cutTR: cut
  property real cutBR: cut
  property real cutBL: cut
  property bool slant: false
  property real radius: 0
  property color fill: Theme.glass
  property color edge: Theme.glassEdge
  property real borderWidth: 1
  property bool highlight: false
  property string accentCorner: ""

  // A cut can't be more than half the shorter side (a drawer is height 0
  // while it opens).
  readonly property real limit: Math.max(0, Math.min(width, height) / 2)
  function clamp(v) { return Math.max(0, Math.min(v, root.limit)); }
  readonly property real tl: clamp(cutTL)
  readonly property real tr: clamp(cutTR)
  readonly property real br: clamp(cutBR)
  readonly property real bl: clamp(cutBL)
  readonly property bool chamfered: tl + tr + br + bl > 0 || slant

  readonly property var points: {
    const o = root.borderWidth / 2, w = root.width - o, h = root.height - o;
    const p = root.slant
      ? [[root.tl + 4, o], [w - root.tr, o], [w, root.tr], [w, h - root.br], [w - root.br, h], [o, h]]
      : [[root.tl, o], [w - root.tr, o], [w, root.tr], [w, h - root.br], [w - root.br, h],
         [root.bl, h], [o, h - root.bl], [o, root.tl]];
    return p.concat([p[0]]).map(q => Qt.point(q[0], q[1]));
  }

  // The accent: the cut itself and a short run of each edge beside it.
  readonly property var accentPoints: {
    const o = root.borderWidth / 2, w = root.width - o, h = root.height - o, a = 10;
    const c = root.accentCorner;
    const q = c === "tr" ? [[w - root.tr - a, o], [w - root.tr, o], [w, root.tr], [w, root.tr + a]]
      : c === "tl" ? [[root.tl + a, o], [root.tl, o], [o, root.tl], [o, root.tl + a]]
      : c === "br" ? [[w, h - root.br - a], [w, h - root.br], [w - root.br, h], [w - root.br - a, h]]
      : c === "bl" ? [[root.bl + a, h], [root.bl, h], [o, h - root.bl], [o, h - root.bl - a]]
      : [];
    return q.map(r => Qt.point(r[0], r[1]));
  }

  // Not chamfered (every style but aperture): the plain rounded rectangle.
  Rectangle {
    anchors.fill: parent
    visible: !root.chamfered
    radius: root.radius
    color: root.fill
    border.width: root.edge.a > 0 ? root.borderWidth : 0
    border.color: root.edge
  }

  Shape {
    anchors.fill: parent
    visible: root.chamfered
    preferredRendererType: Shape.CurveRenderer
    ShapePath {
      fillColor: root.fill
      strokeColor: root.edge
      strokeWidth: root.edge.a > 0 ? root.borderWidth : -1
      joinStyle: ShapePath.MiterJoin
      PathPolyline { path: root.points }
    }
    ShapePath {
      readonly property bool on: root.highlight && !Theme.solidGlass
      fillColor: "transparent"
      strokeColor: on ? Theme.light ? Qt.rgba(1, 1, 1, 0.5) : Theme.alpha(Theme.text, 0.16) : "transparent"
      strokeWidth: on ? 1 : -1
      startX: root.tl + 2; startY: 1.5
      PathLine { x: root.width - root.tr - 2; y: 1.5 }
    }
    ShapePath {
      readonly property bool on: root.accentCorner !== "" && root.accentPoints.length > 0
      fillColor: "transparent"
      strokeColor: on ? Theme.accent : "transparent"
      strokeWidth: on ? 2 : -1
      joinStyle: ShapePath.MiterJoin
      PathPolyline { path: root.accentPoints }
    }
  }
}
