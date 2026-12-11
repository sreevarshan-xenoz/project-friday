import QtQuick
import QtQuick.Layouts
import qs.modules.common
import qs.modules.common.widgets
import qs.modules.friday
import qs.modules.friday.pages

// A switch whose state comes from a `friday ... status` command and which turns
// things on and off with the matching commands, as FRIDAY Shell's settings/
// Toggle.qml does (same properties). `onText` is what the status says when it
// is on. Material's own switch row. New in FRIDAY Material.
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
  property string statusOutput: ""
  // Set: turning it on first shows this text with "Turn on" / "Cancel".
  property string confirmText: ""
  property bool asking: false
  // Set: what the on/off command printed stays under the switch.
  property bool showResult: false
  property string changeOutput: ""
  // Ask the status command when the switch appears. A list that already says
  // each state (the Features page) turns it off: one command per switch is
  // a hundred processes.
  property bool checkOnLoad: true

  spacing: 4
  Layout.fillWidth: true

  function refresh() { status.run(); }
  function flip() {
    if (!root.enabled) return;
    if (!root.checked && root.confirmText !== "" && !root.asking) { root.asking = true; Qt.callLater(root.sync); return; }
    root.asking = false;
    change.args = root.checked ? root.offArgs : root.onArgs;
    change.run();
  }
  // The row flips itself when pressed; put it back on what the command says.
  function sync() { row.checked = root.checked; }
  Component.onCompleted: { if (root.checkOnLoad) refresh(); else root.sync(); }

  FridayCmd {
    id: status
    args: root.statusArgs
    onFinished: output => {
      root.statusOutput = output;
      root.checked = typeof root.isOn === "function"
        ? root.isOn(output)
        : output.indexOf(root.onText) !== -1;
      root.sync();
    }
  }
  FridayCmd {
    id: change
    onFinished: output => { root.changeOutput = output; root.refresh(); }
  }

  ConfigSwitch {
    id: row
    text: root.title
    description: root.detail
    checked: false
    enabled: root.enabled
    onClicked: root.flip()
  }
  FridayAsk {
    visible: root.asking
    Layout.leftMargin: 16
    text: root.confirmText
    FridayChip { primary: true; label: "Turn on"; onClicked: root.flip() }
    FridayChip { label: "Cancel"; onClicked: { root.asking = false; } }
  }
  FridayOutput {
    Layout.leftMargin: 16
    text: root.showResult ? root.changeOutput : ""
  }
}
