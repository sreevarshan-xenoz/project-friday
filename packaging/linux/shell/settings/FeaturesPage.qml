import QtQuick
import QtQuick.Layouts
import qs.common
import qs.components

// Every feature that can be switched off on its own (`friday feature`): one
// switch each, from `friday feature list`, so a new feature shows up here
// without touching this page.
ColumnLayout {
  id: page
  spacing: 16

  Label {
    Layout.fillWidth: true
    text: "Switch any of these on or off. Most are on to start with; a change takes effect from the next ask."
    wrapMode: Text.Wrap
    elide: Text.ElideNone
    color: Theme.subtext
  }

  // [{ on, name, what }] from the list's lines: "on|off  <name>  <what it does>".
  property var features: []
  Cmd {
    id: list
    args: ["feature", "list"]
    onFinished: output => {
      const out = [];
      for (const line of output.split("\n")) {
        const m = line.match(/^(on|off)\s+([a-z-]+)\s+(.+)$/);
        if (m) out.push({ on: m[1] === "on", name: m[2], what: m[3] });
      }
      page.features = out;
    }
  }
  Component.onCompleted: list.run()

  property string query: ""
  Rectangle {
    Layout.fillWidth: true
    implicitHeight: 38
    radius: Theme.radiusS
    color: Theme.surface
    border.width: 1
    border.color: find.activeFocus ? Theme.accent : Theme.outline
    TextInput {
      id: find
      anchors.fill: parent
      anchors.margins: 10
      color: Theme.text
      font.family: Theme.sans
      font.pixelSize: Theme.fontM
      clip: true
      onTextChanged: page.query = text.trim().toLowerCase()
      Text {
        visible: find.text === "" && !find.activeFocus
        text: "Search the switches"
        color: Theme.faint
        font: find.font
      }
    }
  }

  Repeater {
    model: page.features
    Toggle {
      required property var modelData
      // Hidden, not rebuilt. The list already said the state: over two hundred switches each
      // asking for their own froze the whole shell for 8 s.
      known: true
      visible: page.query === "" || modelData.name.indexOf(page.query) >= 0 || modelData.what.toLowerCase().indexOf(page.query) >= 0
      title: modelData.what
      detail: "friday feature " + modelData.name + " on|off"
      statusArgs: ["feature", modelData.name, "status"]
      // agent-control writes into other tools' settings: it asks first, then runs with --yes.
      onArgs: modelData.name === "agent-control" ? ["feature", modelData.name, "on", "--yes"] : ["feature", modelData.name, "on"]
      confirmText: modelData.name === "agent-control" ? "Turning this on writes FRIDAY's hook lines into ~/.claude/settings.json (Claude Code) and ~/.gemini/config/hooks.json (agy), and FRIDAY follows opencode's background service (its files are only read). Everything else in those files stays as it is, and turning it off removes only FRIDAY's own lines." : ""
      offArgs: ["feature", modelData.name, "off"]
      onText: modelData.name + ": on"
      checked: modelData.on
    }
  }
}
