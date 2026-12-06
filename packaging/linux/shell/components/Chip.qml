import QtQuick
import QtQuick.Layouts
import qs.common

// A pill-shaped button with an optional glyph and a label.
Rectangle {
  id: root

  property string icon: ""
  property string text: ""
  property bool primary: false
  signal clicked()

  implicitHeight: Math.max(Theme.px(32), row.implicitHeight + Theme.px(10))
  implicitWidth: row.implicitWidth + 24
  radius: Theme.round(height)
  color: primary ? (mouse.containsMouse ? Qt.lighter(Theme.accent, 1.08) : Theme.accent)
    : (mouse.containsMouse ? Theme.overlay : Theme.raised)
  Behavior on color { ColorAnimation { duration: Theme.fast } }
  border.width: activeFocus ? Theme.focusWidth : Theme.highContrast ? Theme.borderWidth : 0
  border.color: Theme.text
  opacity: root.enabled ? 1 : 0.6
  activeFocusOnTab: root.enabled
  // What a screen reader says, and pressing it from one.
  Accessible.role: Accessible.Button
  Accessible.name: root.text
  Accessible.onPressAction: root.clicked()
  Keys.onReturnPressed: root.clicked()
  Keys.onEnterPressed: root.clicked()
  Keys.onSpacePressed: root.clicked()

  RowLayout {
    id: row
    anchors.centerIn: parent
    spacing: 6
    Glyph {
      visible: root.icon !== ""
      text: root.icon
      size: Theme.px(15)
      color: root.primary ? Theme.onAccent : Theme.text
    }
    Label {
      text: root.text
      font.pixelSize: Theme.fontS + 1
      font.weight: Font.Medium
      color: root.primary ? Theme.onAccent : Theme.text
    }
  }

  MouseArea {
    id: mouse
    anchors.fill: parent
    hoverEnabled: true
    cursorShape: root.enabled ? Qt.PointingHandCursor : Qt.ArrowCursor
    onClicked: root.clicked()
  }
}
