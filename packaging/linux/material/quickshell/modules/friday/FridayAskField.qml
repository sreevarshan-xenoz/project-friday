import QtQuick
import QtQuick.Layouts
import qs.modules.common
import qs.modules.common.widgets

// A one-line ask box: a Material search-bar pill with a send button. Typing
// sends nothing; `accepted(text)` fires on Enter or the button, with the text
// trimmed, and the box empties. New in FRIDAY Material.
Rectangle {
  id: root

  property string placeholder: "Ask FRIDAY anything…"
  readonly property alias input: field
  readonly property alias text: field.text
  signal accepted(string text)
  signal escaped()

  function send() {
    const q = field.text.trim();
    if (q === "") return;
    field.text = "";
    root.accepted(q);
  }

  implicitHeight: 48
  radius: height / 2
  color: Appearance.colors.colSurfaceContainerHigh
  border.width: field.activeFocus ? 2 : 1
  border.color: field.activeFocus ? Appearance.colors.colPrimary : Appearance.colors.colOutlineVariant

  RowLayout {
    anchors.fill: parent
    anchors.leftMargin: 18
    anchors.rightMargin: 6
    spacing: 8

    StyledTextInput {
      id: field
      Layout.fillWidth: true
      Layout.alignment: Qt.AlignVCenter
      color: Appearance.colors.colOnSurface
      font.pixelSize: Appearance.font.pixelSize.normal
      clip: true
      focus: true
      Accessible.role: Accessible.EditableText
      Accessible.name: root.placeholder
      Accessible.description: "Press Enter to ask"
      onAccepted: root.send()
      Keys.onEscapePressed: root.escaped()

      StyledText {
        anchors.verticalCenter: parent.verticalCenter
        visible: field.text === ""
        text: root.placeholder
        color: Appearance.colors.colSubtext
        font.pixelSize: Appearance.font.pixelSize.normal
      }
    }

    RippleButton {
      id: sendButton
      implicitWidth: 36
      implicitHeight: 36
      buttonRadius: Appearance.rounding.full
      buttonRadiusPressed: Appearance.rounding.small
      toggled: field.text.trim() !== ""
      colBackgroundToggled: Appearance.colors.colPrimary
      colBackgroundToggledHover: Appearance.colors.colPrimaryHover
      colRippleToggled: Appearance.colors.colPrimaryActive
      Accessible.name: "Ask"
      onClicked: root.send()
      contentItem: MaterialSymbol {
        horizontalAlignment: Text.AlignHCenter
        text: "arrow_upward"
        iconSize: Appearance.font.pixelSize.larger
        fill: 1
        color: sendButton.toggled ? Appearance.colors.colOnPrimary : Appearance.colors.colOnSurfaceVariant
      }
    }
  }
}
