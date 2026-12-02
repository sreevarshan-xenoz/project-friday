import QtQuick
import QtQuick.Layouts
import Quickshell
import qs.common
import qs.components

// What FRIDAY did, what went wrong and what it found out, from the same
// commands a terminal would use. They only read.
ColumnLayout {
  id: page
  spacing: 16

  Label {
    Layout.fillWidth: true
    text: "What FRIDAY did on its own, what went wrong lately, and what it looked into for you. These only read; nothing here changes anything."
    wrapMode: Text.Wrap
    elide: Text.ElideNone
    color: Theme.subtext
  }

  Cmd { id: self; args: ["self"] }
  Cmd { id: ledger; args: ["ledger"] }
  Cmd { id: incidents; args: ["incidents"] }
  Cmd { id: why; args: ["why"] }
  Cmd { id: inbox; args: ["research", "inbox"] }
  Cmd { id: lookInto; args: ["look-into"]; onFinished: topic.text = "" }

  Flow {
    Layout.fillWidth: true
    spacing: 8
    Chip { primary: true; text: self.running ? "…" : "About me"; onClicked: self.run() }
    Chip { text: ledger.running ? "…" : "What I did without asking"; onClicked: ledger.run() }
    Chip { text: incidents.running ? "…" : "Services that failed"; onClicked: incidents.run() }
    Chip { text: why.running ? "…" : "What went wrong lately"; onClicked: why.run() }
    Chip { text: inbox.running ? "…" : "Research reports"; onClicked: inbox.run() }
  }
  Output {
    maxHeight: 300
    text: self.output !== "" ? self.output : ledger.output !== "" ? ledger.output : incidents.output !== "" ? incidents.output : why.output !== "" ? why.output : inbox.output
  }

  Label { text: "Look into something"; color: Theme.text; font.pixelSize: Theme.fontM }
  Label {
    Layout.fillWidth: true
    text: "FRIDAY looks in the background and leaves one report in Research reports. Nothing pops up."
    wrapMode: Text.Wrap
    elide: Text.ElideNone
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
      border.color: topic.activeFocus ? Theme.accent : Theme.outline
      TextInput {
        id: topic
        anchors.fill: parent
        anchors.margins: 10
        color: Theme.text
        font.family: Theme.sans
        font.pixelSize: Theme.fontM
        clip: true
        onAccepted: go.clicked()
        Text {
          visible: topic.text === "" && !topic.activeFocus
          text: "A topic, for example: rust async runtimes"
          color: Theme.faint
          font: topic.font
        }
      }
    }
    Chip {
      id: go
      primary: true
      text: lookInto.running ? "Starting…" : "Look into it"
      onClicked: if (topic.text.trim() !== "") lookInto.run([topic.text.trim()])
    }
  }
  Output { text: lookInto.output }
}
