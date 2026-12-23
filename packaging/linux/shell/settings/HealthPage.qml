import QtQuick
import QtQuick.Layouts
import Quickshell
import qs.common
import qs.components
import qs.link

ColumnLayout {
  id: page
  spacing: 16
  // What the last command printed.
  property string shown: ""

  Label {
    Layout.fillWidth: true
    text: "Something not working? Let FRIDAY look. It only looks; it never fixes anything unless you ask."
    wrapMode: Text.Wrap
    elide: Text.ElideNone
    color: Theme.subtext
  }

  Cmd { id: check; args: ["doctor"]; onFinished: out => page.shown = out }
  Cmd { id: report; args: ["report"]; onFinished: out => page.shown = out }
  Cmd { id: restart; args: ["daemon", "restart"]; onFinished: out => page.shown = out }
  Cmd { id: slow; args: ["slow"]; onFinished: out => page.shown = out }
  Cmd { id: net; args: ["net"]; onFinished: out => page.shown = out }
  Cmd { id: panicDrill; args: ["panic", "drill"]; onFinished: out => page.shown = out }

  Flow {
    Layout.fillWidth: true
    spacing: 8
    Chip { primary: true; text: "How is my computer doing?"; onClicked: Launch.run(["friday", "ask", "How is my computer doing?"]) }
    Chip { text: net.running ? "Checking…" : "My internet doesn't work"; onClicked: net.run() }
    Chip { text: slow.running ? "Looking…" : "Why is it slow?"; onClicked: slow.run() }
    Chip { text: check.running ? "Checking…" : "Check FRIDAY itself"; onClicked: check.run() }
    Chip { text: restart.running ? "Restarting…" : "Restart FRIDAY"; onClicked: restart.run() }
    Chip { text: report.running ? "Saving…" : "Save a report to share"; onClicked: report.run() }
    Chip { text: panicDrill.running ? "Testing…" : "Test the kill switch"; onClicked: panicDrill.run() }
  }
  Output { text: page.shown }
}
