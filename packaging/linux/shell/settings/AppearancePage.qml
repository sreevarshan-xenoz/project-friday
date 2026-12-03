import QtQuick
import QtQuick.Layouts
import qs.common
import qs.components

// Text size and high contrast for FRIDAY Shell (shell.json textSize and
// highContrast; the same settings as friday shell text-size and high-contrast).
ColumnLayout {
  spacing: 16

  Label {
    Layout.fillWidth: true
    text: "Make FRIDAY Shell easier to read. Both are off to start with."
    wrapMode: Text.Wrap
    elide: Text.ElideNone
    color: Theme.subtext
  }

  Label { text: "Text size"; color: Theme.text }
  RowLayout {
    spacing: 6
    Accessible.role: Accessible.Grouping
    Accessible.name: "Text size"
    Repeater {
      model: [
        { step: 1, text: "Normal" },
        { step: 2, text: "Large" },
        { step: 3, text: "Larger" },
        { step: 4, text: "Largest" }
      ]
      Chip {
        required property var modelData
        text: modelData.text
        primary: Config.textSize === modelData.step
        Accessible.name: "Text size " + modelData.text + (Config.textSize === modelData.step ? ", selected" : "")
        onClicked: Config.set("textSize", modelData.step)
      }
    }
  }

  Label { text: "High contrast"; color: Theme.text }
  Label {
    Layout.fillWidth: true
    text: "The strongest text on the background, thick opaque edges, a thick focus ring, no see-through glass."
    wrapMode: Text.Wrap
    elide: Text.ElideNone
    color: Theme.subtext
  }
  Chip {
    text: Config.highContrast ? "High contrast: on" : "High contrast: off"
    primary: Config.highContrast
    Accessible.name: "High contrast, " + (Config.highContrast ? "on" : "off")
    onClicked: Config.set("highContrast", !Config.highContrast)
  }
}
