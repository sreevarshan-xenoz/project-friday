import QtQuick
import QtQuick.Layouts
import Quickshell
import qs.modules.common
import qs.modules.common.widgets
import qs.modules.friday
import qs.modules.friday.pages

// FRIDAY Settings > Health: the same commands as FRIDAY Shell's settings/
// HealthPage.qml. New in FRIDAY Material.
ContentPage {
  id: page
  forceWidth: false
  // What the last command printed.
  property string shown: ""

  FridayCmd { id: check; args: ["doctor"]; onFinished: out => page.shown = out }
  FridayCmd { id: report; args: ["report"]; onFinished: out => page.shown = out }
  FridayCmd { id: restart; args: ["daemon", "restart"]; onFinished: out => page.shown = out }
  FridayCmd { id: slow; args: ["slow"]; onFinished: out => page.shown = out }
  FridayCmd { id: net; args: ["net"]; onFinished: out => page.shown = out }
  FridayCmd { id: panicDrill; args: ["panic", "drill"]; onFinished: out => page.shown = out }

  ContentSection {
    icon: "monitor_heart"
    title: "Health"

    FridayLabel {
      Layout.fillWidth: true
      text: "Something not working? Let FRIDAY look. It only looks; it never fixes anything unless you ask."
      wrapMode: Text.Wrap
      elide: Text.ElideNone
      color: FridayTheme.subtext
    }

    Flow {
      Layout.fillWidth: true
      Layout.topMargin: 6
      spacing: 8
      FridayChip { primary: true; text: "How is my computer doing?"; onClicked: Quickshell.execDetached(["friday", "ask", "How is my computer doing?"]) }
      FridayChip { text: net.running ? "Checking…" : "My internet doesn't work"; onClicked: net.run() }
      FridayChip { text: slow.running ? "Looking…" : "Why is it slow?"; onClicked: slow.run() }
      FridayChip { text: check.running ? "Checking…" : "Check FRIDAY itself"; onClicked: check.run() }
      FridayChip { text: restart.running ? "Restarting…" : "Restart FRIDAY"; onClicked: restart.run() }
      FridayChip { text: report.running ? "Saving…" : "Save a report to share"; onClicked: report.run() }
      FridayChip { text: panicDrill.running ? "Testing…" : "Test the kill switch"; onClicked: panicDrill.run() }
    }
    FridayOutput { text: page.shown }
  }
}
