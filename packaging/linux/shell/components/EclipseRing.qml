import QtQuick
import qs.common
import qs.services
import qs.link

// The eclipse style's lit ring, in the answer panel: your pet inside it (a
// still frame of its sheet: no timer, nothing animated), or FRIDAY's mark when
// no pet is showing (none picked, an egg, one you added, private mode, a call).
Item {
  id: root

  property real size: Theme.px(112)

  implicitWidth: size + Theme.px(28)
  implicitHeight: size + Theme.px(28)

  // The glow: a few wider, fainter rings (no blur, so it costs nothing and
  // looks the same on the software renderer).
  Repeater {
    model: 7
    Rectangle {
      required property int index
      anchors.centerIn: parent
      width: root.size + 4 * index
      height: width
      radius: width / 2
      color: "transparent"
      border.width: 3
      border.color: Theme.alpha(Theme.accent, 0.34 * (1 - index / 7))
    }
  }
  Rectangle {
    anchors.centerIn: parent
    width: root.size
    height: width
    radius: width / 2
    color: Theme.bg
    border.width: 2
    border.color: Theme.text
  }
  Image {
    visible: Shell.petShown !== ""
    anchors.centerIn: parent
    width: root.size * 0.95
    height: width
    source: visible ? Qt.resolvedUrl("../pets/" + Shell.petShown + "/" + (Answer.state === "working" ? "think" : "idle") + ".png") : ""
    sourceClipRect: Qt.rect(0, 0, 160, 160)
    smooth: true
    mipmap: true
  }
  Orb {
    visible: Shell.petShown === ""
    anchors.centerIn: parent
    size: root.size * 0.5
  }
}
