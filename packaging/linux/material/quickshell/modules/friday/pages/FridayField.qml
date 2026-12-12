import QtQuick
import QtQuick.Layouts
import qs.modules.common
import qs.modules.common.widgets
import qs.modules.friday
import qs.modules.friday.pages

// A one-line text box with a placeholder (a key to paste, a topic, a search).
// New in FRIDAY Material.
Rectangle {
  id: root

  property string placeholder: ""
  property int echoMode: TextInput.Normal
  readonly property alias input: field
  property alias text: field.text
  signal accepted()

  Layout.fillWidth: true
  implicitHeight: 38
  radius: Appearance.rounding.small
  color: Appearance.colors.colLayer1
  border.width: field.activeFocus ? 2 : 1
  border.color: field.activeFocus ? Appearance.colors.colPrimary : Appearance.colors.colOutlineVariant

  StyledTextInput {
    id: field
    anchors.fill: parent
    anchors.margins: 10
    echoMode: root.echoMode
    clip: true
    verticalAlignment: TextInput.AlignVCenter
    Accessible.role: Accessible.EditableText
    Accessible.name: root.placeholder
    onAccepted: root.accepted()
    StyledText {
      visible: field.text === "" && !field.activeFocus
      anchors.verticalCenter: parent.verticalCenter
      text: root.placeholder
      color: FridayTheme.faint
    }
  }
}
