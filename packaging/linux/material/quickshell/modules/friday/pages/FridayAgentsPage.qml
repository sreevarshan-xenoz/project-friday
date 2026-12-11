import QtQuick
import QtQuick.Layouts
import qs.modules.common
import qs.modules.common.widgets
import qs.modules.friday
import qs.modules.friday.pages

// The agent firewall: what it holds, what it let through, and FRIDAY's help in
// your own Claude Code and agy sessions. Loaded when the page opens and again
// after each button; nothing polls. The page of FRIDAY Shell's settings/
// AgentsPage.qml. New in FRIDAY Material.
ContentPage {
  id: page
  forceWidth: false

  // [{ ts, agent, folder, command, why, keys, never }], newest first.
  property var held: []
  // [{ n, rule }]: the global rules, numbered as `friday agents allow --list` does.
  property var rules: []
  property string note: ""

  function reload() { heldCmd.run(); rulesCmd.run(); }
  Component.onCompleted: reload()

  FridayCmd {
    id: heldCmd
    args: ["agents", "held", "--json"]
    onFinished: output => {
      try { page.held = JSON.parse(output); } catch (e) { page.held = []; }
    }
  }
  FridayCmd {
    id: rulesCmd
    args: ["agents", "allow", "--list"]
    onFinished: output => {
      const out = [];
      for (const line of output.split("\n")) {
        const m = line.match(/^(\d+)\s+(.+)$/);
        if (m) out.push({ n: m[1], rule: m[2] });
      }
      page.rules = out;
    }
  }
  FridayCmd {
    id: act
    onFinished: output => { page.note = output; page.reload(); }
  }

  ContentSection {
    icon: "shield"
    title: "Agent firewall"

    FridayToggle {
      title: "Agent firewall"
      detail: "A coding agent running on its own still stops for you before something FRIDAY never runs, or anything that reads or sends your keys and passwords."
      statusArgs: ["feature", "agent-firewall", "status"]
      onArgs: ["feature", "agent-firewall", "on"]
      offArgs: ["feature", "agent-firewall", "off"]
      onText: "agent-firewall: on"
    }
    FridayToggle {
      title: "Strict mode"
      detail: "Also holds a command run as another user (sudo), a script piped in from the internet, and changes to your login files and to what an agent may do. Off by default."
      statusArgs: ["feature", "agent-firewall-strict", "status"]
      onArgs: ["feature", "agent-firewall-strict", "on"]
      offArgs: ["feature", "agent-firewall-strict", "off"]
      onText: "agent-firewall-strict: on"
    }
    FridayToggle {
      title: "Answer routine approvals in my own agent sessions"
      detail: "FRIDAY answers routine permissions in the Claude Code, agy and opencode sessions you start yourself; risky steps still wait for you."
      confirmText: "Turning this on adds FRIDAY's entry to Claude Code's settings file and agy's hooks file. Everything else in them stays as it is, and turning it off takes the entry out."
      showResult: true
      statusArgs: ["agents", "hooks", "status"]
      onArgs: ["agents", "hooks", "on"]
      offArgs: ["agents", "hooks", "off"]
      isOn: out => out.indexOf("Claude Code: FRIDAY answers") !== -1 || out.indexOf("agy: FRIDAY answers") !== -1
    }
  }

  ContentSection {
    icon: "front_hand"
    title: "Held lately"

    FridayLabel {
      Layout.fillWidth: true
      text: "Secrets are hidden. Only the newest step can be let through; the agent then tries it again."
      wrapMode: Text.Wrap
      elide: Text.ElideNone
      color: FridayTheme.subtext
      font.pixelSize: Appearance.font.pixelSize.smaller
    }
    FridayLabel {
      visible: page.held.length === 0
      text: "Nothing has been held lately."
      color: FridayTheme.subtext
    }
    Repeater {
      model: page.held
      Rectangle {
        required property var modelData
        required property int index
        Layout.fillWidth: true
        implicitHeight: row.implicitHeight + 24
        radius: Appearance.rounding.small
        color: Appearance.colors.colLayer1
        ColumnLayout {
          id: row
          anchors.fill: parent
          anchors.margins: 12
          spacing: 6
          StyledText {
            Layout.fillWidth: true
            text: modelData.command !== "" ? modelData.command : "(not a command)"
            wrapMode: Text.WrapAnywhere
            maximumLineCount: 3
            elide: Text.ElideRight
            color: FridayTheme.text
            font.family: Appearance.font.family.monospace
            font.pixelSize: Appearance.font.pixelSize.smaller
          }
          FridayLabel {
            Layout.fillWidth: true
            text: modelData.agent + " · " + new Date(modelData.ts * 1000).toLocaleString(Qt.locale(), Locale.ShortFormat) + " · it " + modelData.why
            wrapMode: Text.Wrap
            elide: Text.ElideNone
            color: FridayTheme.subtext
            font.pixelSize: Appearance.font.pixelSize.smaller
          }
          Row {
            visible: index === 0 && !modelData.never && modelData.command !== ""
            spacing: 8
            FridayChip { text: "Allow once"; onClicked: { act.args = ["agents", "allow"]; act.run(); } }
            FridayChip { text: "Always allow"; onClicked: { act.args = ["agents", "allow", "--always"]; act.run(); } }
          }
          FridayLabel {
            visible: modelData.never
            text: "FRIDAY never runs this, so it can't be allowed."
            color: FridayTheme.subtext
            font.pixelSize: Appearance.font.pixelSize.smaller
          }
        }
      }
    }
  }

  ContentSection {
    icon: "check_circle"
    title: "Always allowed"

    FridayLabel {
      visible: page.rules.length === 0
      text: "No rules yet."
      color: FridayTheme.subtext
    }
    Repeater {
      model: page.rules
      Rectangle {
        required property var modelData
        Layout.fillWidth: true
        implicitHeight: ruleRow.implicitHeight + 20
        radius: Appearance.rounding.small
        color: Appearance.colors.colLayer1
        RowLayout {
          id: ruleRow
          anchors.fill: parent
          anchors.margins: 10
          spacing: 8
          StyledText {
            Layout.fillWidth: true
            text: modelData.rule
            wrapMode: Text.WrapAnywhere
            color: FridayTheme.text
            font.family: Appearance.font.family.monospace
            font.pixelSize: Appearance.font.pixelSize.smaller
          }
          FridayChip { compact: true; text: "Remove"; onClicked: { act.args = ["agents", "allow", "--remove", modelData.n]; act.run(); } }
        }
      }
    }
    FridayOutput { text: page.note }
  }
}
