import QtQuick
import qs.modules.common
import qs.modules.common.widgets

// One pill of FridayStatusChips: its colours, a symbol and (in a horizontal
// bar) a word. New in FRIDAY Material.
Rectangle {
  id: pill

  property string symbol: ""
  property string label: ""
  property color fill: Appearance.colors.colTertiaryContainer
  property color ink: Appearance.colors.colOnTertiaryContainer
  // False in a vertical bar: the symbol alone.
  property bool wide: true

  implicitHeight: 28
  implicitWidth: wide ? content.implicitWidth + 20 : 28
  radius: Appearance.rounding.full
  color: fill
  Behavior on color { ColorAnimation { duration: 150 } }

  Row {
    id: content
    anchors.centerIn: parent
    spacing: 4
    MaterialSymbol {
      anchors.verticalCenter: parent.verticalCenter
      text: pill.symbol
      iconSize: 16
      fill: 1
      color: pill.ink
    }
    StyledText {
      visible: pill.wide
      anchors.verticalCenter: parent.verticalCenter
      text: pill.label
      font.pixelSize: Appearance.font.pixelSize.smaller
      font.weight: Font.Bold
      color: pill.ink
    }
  }
}
