import QtQuick
import QtQuick.Layouts
import Quickshell
import qs.modules.common
import qs.modules.common.widgets
import qs.modules.friday
import qs.modules.friday.pages

// What FRIDAY did, what went wrong and what it found out, from the same
// commands a terminal would use. They only read. The page of FRIDAY Shell's
// settings/ActivityPage.qml. New in FRIDAY Material.
ContentPage {
  id: page
  forceWidth: false

  // One command at a time, so the box always shows the last one asked.
  FridayCmd { id: view }
  FridayCmd { id: lookInto; args: ["look-into"]; onFinished: topic.text = "" }

  ContentSection {
    icon: "history"
    title: "What FRIDAY did"

    FridayLabel {
      Layout.fillWidth: true
      text: "What FRIDAY did on its own, what went wrong lately, and what it looked into for you. The lists only read; looking into something only reads the web."
      wrapMode: Text.Wrap
      elide: Text.ElideNone
      color: FridayTheme.subtext
    }

    Flow {
      Layout.fillWidth: true
      Layout.topMargin: 6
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
        FridayChip {
          required property var modelData
          text: modelData.label
          primary: view.args === modelData.args
          onClicked: { view.args = modelData.args; view.run(); }
        }
      }
    }
    FridayOutput {
      maxHeight: 300
      text: view.running ? "…" : view.output
    }
  }

  ContentSection {
    icon: "travel_explore"
    title: "Look into something"

    FridayLabel {
      Layout.fillWidth: true
      text: "FRIDAY looks in the background and leaves one report in Research reports. Nothing pops up."
      wrapMode: Text.Wrap
      elide: Text.ElideNone
      color: FridayTheme.subtext
    }
    RowLayout {
      Layout.fillWidth: true
      Layout.topMargin: 6
      spacing: 8
      FridayField {
        id: topic
        placeholder: "A topic, for example: rust async runtimes"
        onAccepted: go.clicked()
      }
      FridayChip {
        id: go
        primary: true
        text: lookInto.running ? "Starting…" : "Look into it"
        onClicked: if (topic.text.trim() !== "") lookInto.run([topic.text.trim()])
      }
    }
    FridayOutput { text: lookInto.output }
  }
}
