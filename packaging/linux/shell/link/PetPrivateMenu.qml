import QtQuick
import Quickshell

// The pet's private-mode menu, the same two lines FRIDAY Shell's desktop/Pet.qml shows
// (the pet is inert in private mode; a click on it opens this): Private off and Panic,
// each the CLI's own command. Nothing here runs until a line is clicked: opening the menu
// runs nothing, and it has no timer, no file read and no key route. It shows only while
// `active` (the pet's private pose, not after panic, not while the pet steps aside) and
// closes the moment that stops. Used by the pets of FRIDAY Material and FRIDAY Pop (one
// source, three equal copies); the link reads no desktop's Config and imports no desktop's
// theme, so the colours come in as properties.
//
// The pet sets `active`, the colours, where the menu sits (anchors), and calls `toggle()`
// from a click on the pet.
Rectangle {
  id: menu

  property bool active: false
  property bool open: false
  property color surfaceColor: "#202020"
  property color accentColor: "#d42d51"
  property color warnColor: "#e0a030"
  property string fontFamily: ""
  property int fontS: 12
  property real cornerRadius: 16

  function toggle() { if (menu.active) menu.open = !menu.open; }
  onActiveChanged: if (!menu.active) menu.open = false

  visible: menu.active && menu.open
  width: col.implicitWidth + 24
  height: col.implicitHeight + 16
  radius: menu.cornerRadius
  color: menu.surfaceColor
  Accessible.role: Accessible.PopupMenu
  Accessible.name: "Private mode"
  Column {
    id: col
    anchors.centerIn: parent
    spacing: 8
    Text {
      text: "Private off"
      color: menu.accentColor
      font.pixelSize: menu.fontS
      font.family: menu.fontFamily
      Accessible.role: Accessible.Button
      Accessible.name: text
      MouseArea {
        anchors.fill: parent
        cursorShape: Qt.PointingHandCursor
        onClicked: { menu.open = false; Quickshell.execDetached(["friday", "private", "off"]); }
      }
    }
    Text {
      text: "Panic"
      color: menu.warnColor
      font.pixelSize: menu.fontS
      font.family: menu.fontFamily
      Accessible.role: Accessible.Button
      Accessible.name: text
      MouseArea {
        anchors.fill: parent
        cursorShape: Qt.PointingHandCursor
        onClicked: { menu.open = false; Quickshell.execDetached(["friday", "panic"]); }
      }
    }
  }
}
