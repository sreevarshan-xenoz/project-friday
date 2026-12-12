import QtQuick
import Quickshell
import qs.modules.common
import qs.modules.common.widgets

// The ask box, as a Pop block: a pill with the cream ring and a send key. Enter sends, Esc
// says escaped(). New in FRIDAY Pop; not part of upstream.
Item {
  id: root

  readonly property var mt: Theme.of(QsWindow.window)

  property string placeholder: "Ask FRIDAY…"
  property alias text: field.text
  property alias input: field
  signal accepted(string text)
  signal escaped()

  implicitHeight: 46 + 3
  implicitWidth: 320

  function send() {
    const t = field.text.trim();
    if (t === "") return;
    root.accepted(t);
    field.text = "";
  }

  Pill {
    anchors.fill: parent
    shadowDy: 3
    ringWidth: 4
    cornerRadius: 17
    fillColor: root.mt.paper

    TextInput {
      id: field
      anchors.left: parent.left
      anchors.right: sendKey.left
      anchors.verticalCenter: parent.verticalCenter
      anchors.leftMargin: 18
      anchors.rightMargin: 8
      clip: true
      color: root.mt.ink
      selectionColor: root.mt.accentCyan
      selectedTextColor: root.mt.colBorder
      font.family: root.mt.fontFamily
      font.pixelSize: 15
      font.weight: Font.DemiBold
      Keys.onReturnPressed: root.send()
      Keys.onEnterPressed: root.send()
      Keys.onEscapePressed: root.escaped()
      Accessible.role: Accessible.EditableText
      Accessible.name: root.placeholder

      Text {
        visible: field.text === "" && !field.preeditText
        anchors.verticalCenter: parent.verticalCenter
        text: root.placeholder
        color: root.mt.inkSub
        font: field.font
      }
    }

    FridayKey {
      id: sendKey
      anchors.right: parent.right
      anchors.rightMargin: 7
      anchors.verticalCenter: parent.verticalCenter
      compact: true
      lit: true
      icon: "arrow_upward"
      Accessible.name: "Ask"
      onClicked: root.send()
    }
  }
}
