import QtQuick
import QtQuick.Layouts
import Quickshell
import qs.common
import qs.components

// What FRIDAY remembers about you: each fact, with Forget. The same file
// `friday memory` reads (memory.md); forgetting also clears the copies.
ColumnLayout {
  id: page
  spacing: 12

  Label {
    Layout.fillWidth: true
    text: "Every ask carries these. Forget one and FRIDAY drops it everywhere it kept a copy."
    wrapMode: Text.Wrap
    elide: Text.ElideNone
    color: Theme.subtext
  }

  property var facts: []
  function parse(out) {
    // The "- " lines before "No longer true:" are the facts in use.
    var head = out.split("\nNo longer true:")[0];
    page.facts = head.split("\n").filter(function (l) { return l.indexOf("- ") === 0; }).map(function (l) { return l.substring(2); });
  }

  Cmd { id: list; args: ["memory", "list"]; onFinished: output => page.parse(output) }
  Cmd { id: forget; args: ["memory", "forget", "--exact"]; onFinished: list.run() }
  Component.onCompleted: list.run()

  Label {
    visible: page.facts.length === 0
    Layout.fillWidth: true
    text: "FRIDAY remembers nothing about you yet. Say \"remember that I use fish\" in an ask."
    wrapMode: Text.Wrap
    elide: Text.ElideNone
    color: Theme.text
  }
  Repeater {
    model: page.facts
    RowLayout {
      required property string modelData
      Layout.fillWidth: true
      spacing: 8
      Label { Layout.fillWidth: true; text: parent.modelData; wrapMode: Text.Wrap; elide: Text.ElideNone; color: Theme.text }
      Chip { text: forget.running ? "…" : "Forget"; onClicked: forget.run([parent.modelData]) }
    }
  }
  Output { text: forget.output }
}
