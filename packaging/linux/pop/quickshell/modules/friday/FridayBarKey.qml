import QtQuick
import Quickshell
import qs.modules.common
import qs.modules.common.widgets
import qs.modules.sekai.bar
import qs.modules.friday.link

// FRIDAY on the bar: its mark on a round keycap that shows what FRIDAY is doing (idle, working,
// listening, speaking, stopped, offline: FridayMark), and beside it a chip while the panic
// switch or private mode is on ("Panic" in amber, "Private" in lavender), which takes no room
// while neither is. Pressing it opens FRIDAY's panel (FridayShow). The hover tag says what it
// is. A module of the bar like the others (Settings > Bar > Modules, Edit Desktop). Pure UI,
// fed by the link. New in FRIDAY Pop; not part of upstream.
Item {
  id: root

  readonly property var mt: Theme.of(QsWindow.window)

  // Which edge the bar is on, so the hover tag opens towards the screen.
  property string barPosition: "top"

  readonly property string chip: Friday.panicked ? "Panic" : Friday.privateMode ? "Private" : ""
  readonly property string tipText: Friday.panicked ? "FRIDAY is stopped (panic is on). Click to open FRIDAY"
    : "FRIDAY: " + Friday.headline + (Friday.privateMode ? " (private)" : "") + ". Click to ask"

  implicitWidth: markKey.implicitWidth + (chipPill.visible ? chipPill.implicitWidth + 6 : 0)
  implicitHeight: mt.pillHeight + mt.shadowOffset

  FridayMark {
    id: markKey
    anchors.verticalCenter: parent.verticalCenter
    size: mt.pillHeight - 2
    pressed: area.pressed
  }

  Pill {
    id: chipPill
    visible: root.chip !== ""
    x: markKey.implicitWidth + 6
    anchors.verticalCenter: parent.verticalCenter
    height: mt.pillHeight - 6 + 3
    cornerRadius: mt.radiusBadge
    ringWidth: 4
    shadowDy: 3
    fillColor: Friday.panicked ? "#FFB020" : "#D9CCF5"
    implicitWidth: chipText.implicitWidth + 24
    width: implicitWidth
    pressed: area.pressed

    Text {
      id: chipText
      anchors.centerIn: parent
      text: root.chip
      color: mt.colBorder
      font.family: mt.fontFamily
      font.pixelSize: mt.fontSizeInfo
      font.weight: Font.ExtraBold
      font.styleName: mt.fontStyleBold
    }
  }

  MouseArea {
    id: area
    anchors.fill: parent
    hoverEnabled: true
    cursorShape: Qt.PointingHandCursor
    onClicked: FridayShow.toggle()
    Accessible.role: Accessible.Button
    Accessible.name: "FRIDAY"
  }

  BarTip {
    shown: area.containsMouse
    pressed: area.pressed
    text: root.tipText
    barPosition: root.barPosition
  }
}
