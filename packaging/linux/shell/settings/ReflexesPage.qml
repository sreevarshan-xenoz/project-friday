import QtQuick
import QtQuick.Layouts
import qs.common
import qs.components

// Reflexes: your own rules that react to events without a model, and the
// morning digest. A button here only ever NARROWS what FRIDAY does (pause, turn
// off, remove a source). Everything that WIDENS it (turn a rule or a switch on,
// remove a rule, add a source) opens a terminal, because those commands need a
// person at one by design: this page never runs them itself. Loaded when the
// page opens and again after each button; nothing polls.
ColumnLayout {
  id: page
  spacing: 16

  Label {
    Layout.fillWidth: true
    text: "A reflex is a rule you wrote: when something happens (a mail that needs you, a calendar event, a failing check), FRIDAY reacts the way you said, with no model in the middle. Buttons that turn things down work here; turning something on opens a terminal, so it is always you."
    wrapMode: Text.Wrap
    elide: Text.ElideNone
    color: Theme.subtext
  }
  Chip { text: "Check again"; onClicked: page.reload() }

  Toggle {
    id: reflexesSwitch
    title: "Reflexes"
    detail: "Your rules react to events and tell you or prepare something on this computer. They never send, spend, delete or install, private mode silences them, and the panic switch stops them until you turn them on again."
    statusArgs: ["reflex", "list", "--json"]
    terminalOnArgs: ["reflex", "on"]
    offArgs: ["reflex", "off"]
    isOn: out => { try { const j = JSON.parse(out); return j.on && !j.stopped; } catch (e) { return false; } }
  }
  Toggle {
    id: goalsSwitch
    title: "Let a rule start a goal"
    detail: "A rule may hand FRIDAY a goal to work on, with a standing task's limits: reads and reversible steps run, everything else is refused and logged. Off, rules still tell and prepare. It never sends, spends, deletes or installs."
    statusArgs: ["reflex", "list", "--json"]
    terminalOnArgs: ["reflex", "goals", "on"]
    onArgs: []
    offArgs: ["reflex", "goals", "off"]
    isOn: out => { try { return JSON.parse(out).goals === true; } catch (e) { return false; } }
  }
  Toggle {
    id: digestSwitch
    title: "Morning digest"
    detail: "One card a day with what needs you today, built on this computer from FRIDAY's own records. It never goes online, never asks a model, and shows nothing in private mode."
    statusArgs: ["digest", "status"]
    terminalOnArgs: ["digest", "on"]
    offArgs: ["digest", "off"]
    onText: "Morning digest: on"
  }
  Label {
    visible: digestSwitch.checked
    Layout.fillWidth: true
    text: digestSwitch.statusOutput.split("\n")[0]
    wrapMode: Text.Wrap
    elide: Text.ElideNone
    color: Theme.subtext
    font.pixelSize: Theme.fontS + 1
  }
  RowLayout {
    visible: digestSwitch.checked
    Layout.fillWidth: true
    spacing: 8
    Rectangle {
      Layout.preferredWidth: 90
      implicitHeight: 38
      radius: Theme.radiusS
      color: Theme.surface
      border.width: 1
      border.color: digestTime.activeFocus ? Theme.accent : Theme.outline
      TextInput {
        id: digestTime
        anchors.fill: parent
        anchors.margins: 10
        color: Theme.text
        font.family: Theme.sans
        font.pixelSize: Theme.fontM
        clip: true
        maximumLength: 5
        Accessible.name: "Digest time, like 08:30"
        Text {
          visible: digestTime.text === "" && !digestTime.activeFocus
          text: "08:30"
          color: Theme.faint
          font: digestTime.font
        }
      }
    }
    Chip { text: "Set the time"; onClicked: { act.args = ["digest", "at", digestTime.text.trim()]; act.run(); } }
    Chip { text: "At my first activity"; onClicked: { act.args = ["digest", "at", "first-activity"]; act.run(); } }
  }

  // [{ id, when, then, level, state, state_text, fired, accept_pct, last_fired_text }]
  property var rules: []
  property string problem: ""
  property var sources: ({ forge_every_minutes: null, folders: [], problems: [] })
  property string note: ""

  function reload() {
    rulesCmd.run(); sourcesCmd.run(); eventsCmd.run(); pausesCmd.run();
    reflexesSwitch.refresh(); goalsSwitch.refresh(); digestSwitch.refresh();
  }
  Component.onCompleted: { rulesCmd.run(); sourcesCmd.run(); eventsCmd.run(); pausesCmd.run(); }

  Terminal { id: term }
  Cmd {
    id: rulesCmd
    args: ["reflex", "list", "--json"]
    onFinished: output => {
      try {
        const j = JSON.parse(output);
        page.rules = j.rules;
        page.problem = j.problem ? j.problem : "";
      } catch (e) { page.rules = []; page.problem = ""; }
    }
  }
  Cmd {
    id: sourcesCmd
    args: ["reflex", "source", "list", "--json"]
    onFinished: output => {
      try { page.sources = JSON.parse(output); } catch (e) { page.sources = { forge_every_minutes: null, folders: [], problems: [] }; }
    }
  }
  Cmd { id: eventsCmd; args: ["reflex", "events"] }
  Cmd { id: pausesCmd; args: ["reflex", "pauses"] }
  Cmd {
    id: act
    onFinished: output => { page.note = output; page.reload(); }
  }

  Label { text: "Your rules"; font.weight: Font.DemiBold }
  Label {
    Layout.fillWidth: true
    text: "A new rule asks you once before it acts, or watches in shadow for a week and then asks with the numbers. Add one in a terminal: friday reflex add"
    wrapMode: Text.Wrap
    elide: Text.ElideNone
    color: Theme.subtext
    font.pixelSize: Theme.fontS + 1
  }
  Label {
    visible: page.problem !== ""
    Layout.fillWidth: true
    text: "The rules file has a problem: " + page.problem
    wrapMode: Text.Wrap
    elide: Text.ElideNone
    color: Theme.warn
  }
  Label {
    visible: page.rules.length === 0 && page.problem === ""
    text: "No rules yet."
    color: Theme.subtext
  }
  Repeater {
    model: page.rules
    Rectangle {
      required property var modelData
      Layout.fillWidth: true
      implicitHeight: ruleBody.implicitHeight + 24
      radius: Theme.radiusS
      color: Theme.surface
      ColumnLayout {
        id: ruleBody
        anchors.fill: parent
        anchors.margins: 12
        spacing: 6
        RowLayout {
          Layout.fillWidth: true
          Text {
            Layout.fillWidth: true
            text: modelData.id
            elide: Text.ElideRight
            color: Theme.text
            font.family: Theme.mono
            font.pixelSize: Theme.fontS + 1
            font.weight: Font.DemiBold
          }
          Label { text: modelData.state_text; color: modelData.state === "on" ? Theme.accent : Theme.subtext; font.pixelSize: Theme.fontS + 1 }
        }
        Label {
          Layout.fillWidth: true
          text: "When " + modelData.when + ", " + modelData.then + "."
          wrapMode: Text.Wrap
          elide: Text.ElideNone
        }
        Label {
          Layout.fillWidth: true
          text: (modelData.level === "auto" ? "Automatic" : "Suggests first")
            + " · fired " + modelData.fired
            + " · accepted " + (modelData.accept_pct === null ? "-" : modelData.accept_pct + "%")
            + " · last fired " + modelData.last_fired_text
          wrapMode: Text.Wrap
          elide: Text.ElideNone
          color: Theme.subtext
          font.pixelSize: Theme.fontS + 1
        }
        Flow {
          Layout.fillWidth: true
          spacing: 8
          // Narrowing: these run right here.
          Chip {
            visible: modelData.state !== "off" && modelData.state !== "never"
            text: "Pause 1 day"
            onClicked: { act.args = ["reflex", "pause", modelData.id, "1d"]; act.run(); }
          }
          Chip {
            visible: modelData.state !== "off"
            text: "Turn off"
            onClicked: { act.args = ["reflex", "disable", modelData.id]; act.run(); }
          }
          Chip { text: "Why"; onClicked: { act.args = ["reflex", "why", modelData.id]; act.run(); } }
          Chip { text: "Shadow report"; onClicked: { act.args = ["reflex", "shadow-report", modelData.id]; act.run(); } }
          // Widening: these open a terminal, where you type it yourself.
          Chip {
            visible: modelData.state !== "on"
            text: "Turn on (terminal)"
            onClicked: term.run("turn on " + modelData.id, ["reflex", "enable", modelData.id])
          }
          Chip { text: "Remove (terminal)"; onClicked: term.run("remove " + modelData.id, ["reflex", "remove", modelData.id]) }
        }
      }
    }
  }
  Output { text: page.note }

  Label { text: "Where events come from"; font.weight: Font.DemiBold }
  Label {
    Layout.fillWidth: true
    text: "Mail and calendar events follow their own switches. System events (a unit that failed, a crash, memory or disk pressure) have no setting. The forge and folders below are off until you add them, and only run while reflexes are on."
    wrapMode: Text.Wrap
    elide: Text.ElideNone
    color: Theme.subtext
    font.pixelSize: Theme.fontS + 1
  }
  Rectangle {
    Layout.fillWidth: true
    implicitHeight: forgeRow.implicitHeight + 20
    radius: Theme.radiusS
    color: Theme.surface
    RowLayout {
      id: forgeRow
      anchors.fill: parent
      anchors.margins: 10
      spacing: 8
      Label {
        Layout.fillWidth: true
        text: page.sources.forge_every_minutes === null
          ? "Forge (review requests, failing checks): off"
          : "Forge (review requests, failing checks): every " + page.sources.forge_every_minutes + " minutes"
        wrapMode: Text.Wrap
        elide: Text.ElideNone
      }
      Chip {
        visible: page.sources.forge_every_minutes !== null
        text: "Turn off"
        onClicked: { act.args = ["reflex", "source", "forge", "off"]; act.run(); }
      }
      Chip {
        visible: page.sources.forge_every_minutes === null
        text: "Look every 15 minutes (terminal)"
        onClicked: term.run("forge source", ["reflex", "source", "forge", "every", "15m"])
      }
    }
  }
  Repeater {
    model: page.sources.folders
    Rectangle {
      required property var modelData
      Layout.fillWidth: true
      implicitHeight: folderRow.implicitHeight + 20
      radius: Theme.radiusS
      color: Theme.surface
      RowLayout {
        id: folderRow
        anchors.fill: parent
        anchors.margins: 10
        spacing: 8
        Text {
          Layout.fillWidth: true
          text: "New files in " + modelData.path
          wrapMode: Text.WrapAnywhere
          color: Theme.text
          font.family: Theme.mono
          font.pixelSize: Theme.fontS + 1
        }
        Chip {
          text: "Stop watching"
          onClicked: { act.args = ["reflex", "source", "files", "remove", modelData.id]; act.run(); }
        }
      }
    }
  }
  Label {
    visible: page.sources.folders.length === 0
    text: "No folder is watched."
    color: Theme.subtext
  }
  RowLayout {
    Layout.fillWidth: true
    spacing: 8
    Rectangle {
      Layout.fillWidth: true
      implicitHeight: 38
      radius: Theme.radiusS
      color: Theme.surface
      border.width: 1
      border.color: folderPath.activeFocus ? Theme.accent : Theme.outline
      TextInput {
        id: folderPath
        anchors.fill: parent
        anchors.margins: 10
        color: Theme.text
        font.family: Theme.sans
        font.pixelSize: Theme.fontM
        clip: true
        Accessible.name: "A folder to watch for new files"
        Text {
          visible: folderPath.text === "" && !folderPath.activeFocus
          text: "A folder to watch for new files"
          color: Theme.faint
          font: folderPath.font
        }
      }
    }
    Chip {
      text: "Watch it (terminal)"
      onClicked: { if (folderPath.text.trim() !== "") term.run("watch a folder", ["reflex", "source", "files", "add", folderPath.text.trim()]); }
    }
  }
  Repeater {
    model: page.sources.problems
    Label { required property string modelData; Layout.fillWidth: true; text: "Problem: " + modelData; wrapMode: Text.Wrap; elide: Text.ElideNone; color: Theme.warn }
  }

  Label { text: "Ends by itself"; font.weight: Font.DemiBold }
  Output { text: pausesCmd.output; maxHeight: 160 }

  Label { text: "Recent events"; font.weight: Font.DemiBold }
  Label {
    Layout.fillWidth: true
    text: "The last 20 events FRIDAY saw and which rule, if any, matched. Secrets are masked."
    wrapMode: Text.Wrap
    elide: Text.ElideNone
    color: Theme.subtext
    font.pixelSize: Theme.fontS + 1
  }
  Output { text: eventsCmd.output; maxHeight: 260 }
}
