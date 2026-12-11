import QtQuick
import QtQuick.Layouts
import qs.modules.common
import qs.modules.common.widgets
import qs.modules.friday
import qs.modules.friday.pages

// What a command printed, in a scrollable box. New in FRIDAY Material.
Rectangle {
  id: root

  property string text: ""
  // Longer output scrolls past this height.
  property int maxHeight: 190

  Layout.fillWidth: true
  // As tall as the text, up to maxHeight; longer output scrolls.
  Layout.preferredHeight: Math.min(root.maxHeight, body.implicitHeight + 20)
  radius: Appearance.rounding.small
  color: Appearance.colors.colLayer1
  visible: root.text !== ""
  clip: true

  Flickable {
    anchors.fill: parent
    anchors.margins: 10
    contentHeight: body.implicitHeight
    boundsBehavior: Flickable.StopAtBounds
    StyledText {
      id: body
      width: parent.width
      text: root.text
      wrapMode: Text.Wrap
      color: FridayTheme.subtext
      font.family: Appearance.font.family.monospace
      font.pixelSize: Appearance.font.pixelSize.smaller
    }
  }
}
