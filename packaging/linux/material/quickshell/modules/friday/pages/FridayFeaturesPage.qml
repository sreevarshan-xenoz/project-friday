import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import qs.modules.common
import qs.modules.common.widgets
import qs.modules.friday
import qs.modules.friday.pages

// Every feature that can be switched off on its own (`friday feature`): one
// switch each, from `friday feature list`, so a new feature shows up here
// without touching this page. The page of FRIDAY Shell's settings/
// FeaturesPage.qml, as a list that only builds the rows on screen (there are
// over two hundred, and a Material switch row costs about half a megabyte).
// New in FRIDAY Material.
Item {
  id: page
  anchors.fill: parent

  // [{ on, name, what }] from the list's lines: "on|off  <name>  <what it does>".
  property var features: []
  FridayCmd {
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
  readonly property var shown: page.query === "" ? page.features
    : page.features.filter(f => f.name.indexOf(page.query) >= 0 || f.what.toLowerCase().indexOf(page.query) >= 0)
  // What a switch was last set to, for a row that is built again after scrolling away.
  property var chosen: ({})

  // The heading and the search box stay where they are while the list scrolls (and keep the
  // keyboard while the list under them changes).
  ColumnLayout {
    anchors.fill: parent
    spacing: 8

    RowLayout {
      Layout.fillWidth: true
      spacing: 8
      MaterialSymbol {
        text: "toggle_on"
        iconSize: Appearance.font.pixelSize.huge
        color: Appearance.colors.colOnLayer1
      }
      StyledText {
        text: "Features"
        font.pixelSize: Appearance.font.pixelSize.huge
        font.weight: Font.DemiBold
        font.variableAxes: Appearance.font.variableAxes.titleRounded
        color: Appearance.colors.colOnLayer1
      }
    }
    FridayLabel {
      Layout.fillWidth: true
      text: "Switch any of these off if you don't want it. They're all on to start with; turning one off takes effect from the next ask."
      wrapMode: Text.Wrap
      elide: Text.ElideNone
      color: FridayTheme.subtext
    }
    FridayField {
      placeholder: "Search the switches"
      onTextChanged: page.query = text.trim().toLowerCase()
    }

    ListView {
      id: view
      Layout.fillWidth: true
      Layout.fillHeight: true
      clip: true
      spacing: 4
      model: page.shown
      boundsBehavior: Flickable.StopAtBounds
      cacheBuffer: 200
      bottomMargin: 40
      ScrollBar.vertical: StyledScrollBar {}

      delegate: FridayToggle {
        required property var modelData
        width: view.width
        title: modelData.what
        detail: "friday feature " + modelData.name + " on|off"
        statusArgs: ["feature", modelData.name, "status"]
        // agent-control writes into other tools' settings: it asks first, then runs with --yes.
        onArgs: modelData.name === "agent-control" ? ["feature", modelData.name, "on", "--yes"] : ["feature", modelData.name, "on"]
        confirmText: modelData.name === "agent-control" ? "Turning this on writes FRIDAY's hook lines into ~/.claude/settings.json (Claude Code) and ~/.gemini/config/hooks.json (agy), and FRIDAY follows opencode's background service (its files are only read). Everything else in those files stays as it is, and turning it off removes only FRIDAY's own lines." : ""
        offArgs: ["feature", modelData.name, "off"]
        onText: modelData.name + ": on"
        // The list above already says which are on, and what was set since.
        checked: page.chosen[modelData.name] !== undefined ? page.chosen[modelData.name] : modelData.on
        checkOnLoad: false
        onCheckedChanged: page.chosen[modelData.name] = checked
      }
    }
  }
}
