import QtQuick
import Quickshell.Widgets

// A picture with rounded corners on a plain fill (a cover, a notification's image). Quickshell's
// ClippingRectangle draws through a shader, which the software renderer (FRIDAY_SHELL_RENDER=software, a
// virtual machine's graphics, or after two crashes: friday shell_supervise) does not run: the picture and its
// fill vanished. There, and until the window says which renderer it has, the picture is drawn plain, with square
// corners. sourceSize is left alone unless it has a width (an explicit 0 x 0 spoils a notification's image).
Item {
  id: root
  property url source: ""
  property size sourceSize: Qt.size(0, 0)
  property real radius: 0
  property color color: "transparent"
  readonly property int status: plain ? flat.status : round.status
  readonly property bool plain: GraphicsInfo.api === GraphicsInfo.Software || GraphicsInfo.api === GraphicsInfo.Unknown

  ClippingRectangle {
    anchors.fill: parent
    radius: root.radius
    color: root.color
    visible: !root.plain
    Image {
      id: round
      anchors.fill: parent
      source: root.plain ? "" : root.source
      fillMode: Image.PreserveAspectCrop
      asynchronous: true
    }
    Binding { target: round; property: "sourceSize"; value: root.sourceSize; when: root.sourceSize.width > 0 }
  }
  Rectangle {
    anchors.fill: parent
    color: root.color
    visible: root.plain
    Image {
      id: flat
      anchors.fill: parent
      source: root.plain ? root.source : ""
      fillMode: Image.PreserveAspectCrop
      asynchronous: true
    }
    Binding { target: flat; property: "sourceSize"; value: root.sourceSize; when: root.sourceSize.width > 0 }
  }
}
