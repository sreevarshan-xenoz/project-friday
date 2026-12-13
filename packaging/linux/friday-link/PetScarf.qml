import QtQuick
import QtQuick.Shapes

// The living Cookie's red scarf (switch: pet-living), for the pets of FRIDAY Material and
// FRIDAY Pop: FRIDAY Shell's desktop/Pet.qml draws the same shape inline (a static check keeps
// the two drawings equal). A soft band that follows the neck, a little narrower at the sides, in
// FRIDAY's red with a darker underside line, one short tail with a round end at the front left
// and a small knot. Drawn once (a Shape, in cell units scaled by k): no timer, animation or
// texture. The pet places it (x, y) and says when it shows; it is mirrored when the pet faces left.
Item {
  id: scarf

  property real k: 112 / 160
  property bool flip: false

  width: 56 * scarf.k
  height: 34 * scarf.k
  Accessible.role: Accessible.Graphic
  Accessible.name: "A red scarf"
  transform: Scale { origin.x: scarf.width / 2; xScale: scarf.flip ? -1 : 1 }
  Item {
    width: 56
    height: 34
    scale: scarf.k
    transformOrigin: Item.TopLeft
    Shape {
      anchors.fill: parent
      preferredRendererType: Shape.CurveRenderer
      // The tail, under the band.
      ShapePath {
        fillColor: "#bf2646"
        strokeColor: "#8e1b34"
        strokeWidth: 0.8
        joinStyle: ShapePath.RoundJoin
        startX: 8; startY: 10
        PathLine { x: 19; y: 11 }
        PathLine { x: 16.5; y: 25 }
        PathQuad { x: 7.5; y: 24; controlX: 11.5; controlY: 31 }
        PathLine { x: 8; y: 10 }
      }
      // The band: a smile curve, 4 thick at the ends and 7 in the middle.
      ShapePath {
        fillColor: "#d42d51"
        strokeColor: "#8e1b34"
        strokeWidth: 0.8
        joinStyle: ShapePath.RoundJoin
        capStyle: ShapePath.RoundCap
        startX: 1; startY: 3
        PathQuad { x: 55; y: 3; controlX: 28; controlY: 15 }
        PathLine { x: 54; y: 7 }
        PathQuad { x: 2; y: 7; controlX: 28; controlY: 23 }
        PathLine { x: 1; y: 3 }
      }
      // The darker underside line.
      ShapePath {
        fillColor: "transparent"
        strokeColor: "#9d2040"
        strokeWidth: 1.4
        capStyle: ShapePath.RoundCap
        startX: 4; startY: 7.2
        PathQuad { x: 52; y: 7.2; controlX: 28; controlY: 21.5 }
      }
      // The knot.
      ShapePath {
        fillColor: "#e23a5c"
        strokeColor: "#8e1b34"
        strokeWidth: 0.8
        startX: 8.5; startY: 8.5
        PathArc { x: 19.5; y: 8.5; radiusX: 5.5; radiusY: 4; direction: PathArc.Clockwise }
        PathArc { x: 8.5; y: 8.5; radiusX: 5.5; radiusY: 4; direction: PathArc.Clockwise }
      }
    }
  }
}
