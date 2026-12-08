import QtQuick
import QtQuick.Shapes
import qs.common

// A gauge drawn as the blades of an iris (the aperture style's CPU and memory
// rings on the desktop; switch blade-gauges). Eight blades of FRIDAY's logo,
// shut at idle and drawn out and turned as the load rises, so the opening
// shows it like a camera's; the percentage stands in the middle. It is set
// from `value` (0 to 1) at once: nothing runs between readings, and nothing
// is animated, so it is fine with motion off and on the low performance tier.
Item {
  id: root

  property real value: 0
  property string label: ""
  property color tint: Theme.accent
  property real size: 92

  readonly property int count: 8
  readonly property real shown: Math.max(0, Math.min(1, value))
  Accessible.role: Accessible.ProgressBar
  Accessible.name: root.label + " " + Math.round(100 * root.shown) + " percent"

  implicitWidth: size
  implicitHeight: size + caption.implicitHeight

  // One blade of n on a 100 x 100 box, the same as bar/ApertureRing.qml.
  function bladePath(i, n) {
    const step = 360 / n, a = i * step;
    const p = (r, k) => {
      const t = (a + k * step) * Math.PI / 180;
      return (50 + r * Math.sin(t)).toFixed(2) + " " + (50 - r * Math.cos(t)).toFixed(2);
    };
    return "M" + p(44, 0) + " A44 44 0 0 1 " + p(44, 0.667) + " Q" + p(33, 1.2) + " " + p(17, 1.55)
      + " Q" + p(27, 0.867) + " " + p(44, 0) + " Z";
  }

  Item {
    x: (root.width - width) / 2
    y: (root.size - height) / 2
    width: 100; height: 100
    scale: root.size / 100

    Repeater {
      model: root.count
      Shape {
        id: blade
        required property int index
        anchors.fill: parent
        preferredRendererType: Shape.CurveRenderer
        // Shut: the blades overlap the hub. Open: each slides out along its
        // own direction and the whole iris turns, leaving the hub clear.
        opacity: 0.55 + 0.45 * root.shown
        transform: [
          Translate {
            readonly property real t: (blade.index + 0.6) * 2 * Math.PI / root.count
            x: Math.sin(t) * 8 * root.shown
            y: -Math.cos(t) * 8 * root.shown
          },
          Rotation { origin.x: 50; origin.y: 50; angle: 40 * root.shown }
        ]
        ShapePath {
          fillColor: root.tint
          strokeColor: "transparent"
          PathSvg { path: root.bladePath(blade.index, root.count) }
        }
      }
    }
  }

  // The hub, so the number reads over the blades however far they are open.
  Rectangle {
    x: (root.width - width) / 2
    y: (root.size - height) / 2
    width: root.size * 0.54; height: width; radius: width / 2
    color: Theme.glassSolid
  }
  Text {
    x: (root.width - width) / 2
    y: (root.size - height) / 2
    text: Math.round(100 * root.shown) + "%"
    font.family: Theme.mono
    font.pixelSize: Theme.fontL
    font.weight: Font.DemiBold
    color: Theme.text
  }
  Text {
    id: caption
    x: (root.width - width) / 2
    y: root.size
    text: root.label
    font.family: Theme.sans
    font.pixelSize: Theme.fontS
    color: Theme.faint
  }
}
