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
    text: "What FRIDAY did on its own, what went wrong lately, and what it looked into for you. The lists only read; looking into something only reads the web."
    wrapMode: Text.Wrap
    elide: Text.ElideNone
    color: Theme.subtext
  }

  // One command at a time, so the box always shows the last one asked.
  Cmd { id: view }
  Cmd { id: lookInto; args: ["look-into"]; onFinished: topic.text = "" }

  Flow {
    Layout.fillWidth: true
    spacing: 8
    Repeater {
      model: [
        { label: "About me", args: ["self"] },
        { label: "What I did without asking", args: ["ledger"] },
        { label: "What I earned", args: ["trust"] },
        { label: "Services that failed", args: ["incidents"] },
        { label: "What went wrong lately", args: ["why"] },
        { label: "Research reports", args: ["research", "inbox"] },
        { label: "What I could use", args: ["wishes"] }
      ]
      Chip {
        required property var modelData
        text: modelData.label
        primary: view.args === modelData.args
        onClicked: { view.args = modelData.args; view.run(); }
      }
    }
  }
  Output {
    maxHeight: 300
    text: view.running ? "…" : view.output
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
