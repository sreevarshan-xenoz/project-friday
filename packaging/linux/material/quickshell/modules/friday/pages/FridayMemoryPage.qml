import QtQuick
import QtQuick.Layouts
import Quickshell
import qs.modules.common
import qs.modules.common.widgets
import qs.modules.friday
import qs.modules.friday.pages

// What FRIDAY remembers about you: each fact, with Forget. The same file
// `friday memory` reads (memory.md); forgetting also clears the copies. The
// page of FRIDAY Shell's settings/MemoryPage.qml. New in FRIDAY Material.
ContentPage {
  id: page
  forceWidth: false

  property var facts: []
  function parse(out) {
    // The "- " lines before "No longer true:" are the facts in use;
    // a "    added ..." line right after a fact is its provenance.
    var head = out.split("\nNo longer true:")[0];
    var items = [];
    for (const l of head.split("\n")) {
      if (l.indexOf("- ") === 0) {
        items.push({ fact: l.substring(2), meta: "" });
      } else if (l.indexOf("    added ") === 0 && items.length > 0) {
        items[items.length - 1].meta = l.trim();
      }
    }
    page.facts = items;
  }

  FridayCmd { id: list; args: ["memory", "list"]; onFinished: output => page.parse(output) }
  FridayCmd { id: forget; args: ["memory", "forget", "--exact"]; onFinished: list.run() }
  Component.onCompleted: list.run()

  ContentSection {
    icon: "psychology"
    title: "Memory"

    FridayLabel {
      Layout.fillWidth: true
      text: "Every ask carries these. Forget one and FRIDAY drops it everywhere it kept a copy."
      wrapMode: Text.Wrap
      elide: Text.ElideNone
      color: FridayTheme.subtext
    }

    FridayLabel {
      visible: page.facts.length === 0
      Layout.fillWidth: true
      text: "FRIDAY remembers nothing about you yet. Say \"remember that I use fish\" in an ask."
      wrapMode: Text.Wrap
      elide: Text.ElideNone
    }
    Repeater {
      model: page.facts
      RowLayout {
        id: row
        required property var modelData
        Layout.fillWidth: true
        spacing: 8
        ColumnLayout {
          Layout.fillWidth: true
          spacing: 2
          FridayLabel { Layout.fillWidth: true; text: row.modelData.fact; wrapMode: Text.Wrap; elide: Text.ElideNone }
          FridayLabel {
            visible: row.modelData.meta !== ""
            Layout.fillWidth: true
            text: row.modelData.meta
            wrapMode: Text.Wrap
            elide: Text.ElideNone
            color: FridayTheme.subtext
            font.pixelSize: Appearance.font.pixelSize.smaller
          }
        }
        FridayChip { compact: true; text: forget.running ? "…" : "Forget"; onClicked: forget.run([row.modelData.fact]) }
      }
    }
    FridayOutput { text: forget.output }
  }
}
