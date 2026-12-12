import QtQuick
import QtQuick.Layouts
import qs.modules.common
import qs.modules.common.widgets
import qs.modules.friday
import qs.modules.friday.pages

// The "are you sure" card: the words, then the buttons put inside it. Shown by
// `visible`. New in FRIDAY Material.
Rectangle {
  id: root

  property string text: ""
  default property alias buttons: row.data

  Layout.fillWidth: true
  implicitHeight: body.implicitHeight + 24
  radius: Appearance.rounding.small
  color: Appearance.colors.colLayer1
  border.width: 1
  border.color: FridayTheme.warn

  ColumnLayout {
    id: body
    anchors.fill: parent
    anchors.margins: 12
    spacing: 10
    FridayLabel { Layout.fillWidth: true; text: root.text; wrapMode: Text.Wrap; elide: Text.ElideNone }
    Row { id: row; spacing: 8 }
  }
}
