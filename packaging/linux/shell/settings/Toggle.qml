import QtQuick
import QtQuick.Layouts
import qs.common
import qs.components

// A switch whose state comes from a `friday ... status` command and which
// turns things on and off with the matching commands. `onText` is what the
// status says when it is on.
ColumnLayout {
  id: root

  property string title: ""
  property string detail: ""
  property var statusArgs: []
  property var onArgs: []
  property var offArgs: []
  property string onText: ""
  property var isOn: null
  property bool checked: false
  // True: `checked` was given right, so nothing is asked when the switch is built.
  property bool known: false
  property string statusOutput: ""
  // Set: turning it on first shows this text with "Turn on" / "Cancel".
  property string confirmText: ""
  property bool asking: false
  // Set: what the on/off command printed stays under the switch.
  property bool showResult: false
  property string changeOutput: ""
  // Set: turning it on opens a terminal running `friday <these>` instead, for a
  // command only a person at a terminal may run. Turning it off still runs offArgs.
  property var terminalOnArgs: []

  spacing: 4
  Layout.fillWidth: true

  function refresh() { status.run(); }
  function flip() {
    if (!root.enabled) return;
    if (!root.checked && root.terminalOnArgs.length > 0) { term.run(root.title, root.terminalOnArgs); return; }
    if (!root.checked && root.confirmText !== "" && !root.asking) { root.asking = true; return; }
    root.asking = false;
    change.args = root.checked ? root.offArgs : root.onArgs;
    change.run();
  }
  Component.onCompleted: if (!root.known) refresh()

  Terminal { id: term }
  Cmd {
    id: status
    args: root.statusArgs
    onFinished: output => {
      root.statusOutput = output;
      root.checked = typeof root.isOn === "function"
        ? root.isOn(output)
        : output.indexOf(root.onText) !== -1;
    }
  }
  Cmd {
    id: change
    onFinished: output => { root.changeOutput = output; root.refresh(); }
  }

  RowLayout {
    Layout.fillWidth: true
    spacing: 12
    opacity: root.enabled ? 1 : 0.6
    Rectangle {
      id: track
      implicitWidth: 40
      implicitHeight: 22
      radius: 11
      color: root.checked ? Theme.accent : Theme.overlay
      border.width: activeFocus ? Theme.focusWidth : 0
      border.color: Theme.text
      activeFocusOnTab: root.enabled
      Accessible.role: Accessible.CheckBox
      Accessible.checkable: true
      Accessible.checked: root.checked
      Accessible.name: root.title
      Accessible.description: root.detail
      Accessible.onToggleAction: root.flip()
      Accessible.onPressAction: root.flip()
      Keys.onReturnPressed: root.flip()
      Keys.onEnterPressed: root.flip()
      Keys.onSpacePressed: root.flip()
      Behavior on color { ColorAnimation { duration: Theme.fast } }
      Rectangle {
        width: 16
        height: 16
        radius: 8
        y: 3
        x: root.checked ? parent.width - width - 3 : 3
        color: root.checked ? Theme.onAccent : Theme.text
        Behavior on x { NumberAnimation { duration: Theme.fast } }
      }
      MouseArea {
        anchors.fill: parent
        cursorShape: root.enabled ? Qt.PointingHandCursor : Qt.ArrowCursor
        onClicked: root.flip()
      }
    }
    Label {
      Layout.fillWidth: true
      text: root.title
      font.weight: Font.DemiBold
    }
  }
  Label {
    Layout.fillWidth: true
    Layout.leftMargin: 52
    text: root.detail
    wrapMode: Text.Wrap
    elide: Text.ElideNone
    color: Theme.subtext
    font.pixelSize: Theme.fontS + 1
  }
  Rectangle {
    visible: root.asking
    Layout.fillWidth: true
    Layout.leftMargin: 52
    implicitHeight: confirmBody.implicitHeight + 24
    radius: Theme.radiusS
    color: Theme.surface
    border.width: 1
    border.color: Theme.warn
    ColumnLayout {
      id: confirmBody
      anchors.fill: parent
      anchors.margins: 12
      spacing: 10
      Label { Layout.fillWidth: true; text: root.confirmText; wrapMode: Text.Wrap; elide: Text.ElideNone }
      Row {
        spacing: 8
        Chip { primary: true; text: "Turn on"; onClicked: root.flip() }
        Chip { text: "Cancel"; onClicked: root.asking = false }
      }
    }
  }
  Output {
    Layout.leftMargin: 52
    text: root.showResult ? root.changeOutput : ""
  }
}
