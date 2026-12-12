import QtQuick
import Quickshell
import qs.modules.common
import qs.modules.common.widgets

// A FRIDAY button in FRIDAY Pop's own language: a keycap (outline, cream ring, fill, a hard
// shadow straight down) that sinks into its shadow when pressed and springs back, the same
// block as the chips in the shell's own cards. New in FRIDAY Pop; not part of upstream.
//
//   FridayKey { text: "Copy"; icon: "content_copy"; onClicked: ... }
//
// `lit` fills it with the theme's accent gradient (the one the card is asking for), `danger`
// with the warning pink, `compact` makes a smaller one.
Item {
  id: key

  // This monitor's theme: Theme.of() gives the shell's own unless the monitor has one.
  readonly property var mt: Theme.of(QsWindow.window)

  property string text: ""
  property string icon: ""
  property bool lit: false
  property bool danger: false
  property bool compact: false
  signal clicked()

  implicitWidth: pill.implicitWidth
  implicitHeight: (compact ? 30 : 36) + 3
  opacity: enabled ? 1 : 0.5
  Accessible.role: Accessible.Button
  Accessible.name: key.text
  Accessible.onPressAction: key.clicked()

  Pill {
    id: pill
    anchors.fill: parent
    shadowDy: 3
    ringWidth: 4
    cornerRadius: key.compact ? 12 : 14
    pressed: area.pressed
    fillColor: key.danger ? "#FF9EB8" : key.mt.chipFill
    fillGradient: key.lit ? litGradient : null
    implicitWidth: row.implicitWidth + (key.compact ? 18 : 26)

    Gradient {
      id: litGradient
      GradientStop { position: 0.0; color: key.mt.accentMint }
      GradientStop { position: 1.0; color: key.mt.accentCyan }
    }

    Row {
      id: row
      anchors.centerIn: parent
      spacing: 6
      MaterialIcon {
        visible: key.icon !== ""
        anchors.verticalCenter: parent.verticalCenter
        name: key.icon
        size: key.compact ? 14 : 16
        weight: 600
        color: (key.lit || key.danger) ? key.mt.colBorder : key.mt.chipInk
      }
      Text {
        visible: key.text !== ""
        anchors.verticalCenter: parent.verticalCenter
        text: key.text
        color: (key.lit || key.danger) ? key.mt.colBorder : key.mt.chipInk
        font.family: key.mt.fontFamily
        font.pixelSize: key.compact ? 11 : 12
        font.weight: Font.ExtraBold
        font.styleName: key.mt.fontStyleBold
      }
    }
  }

  MouseArea {
    id: area
    anchors.fill: parent
    cursorShape: Qt.PointingHandCursor
    onClicked: key.clicked()
  }
}
