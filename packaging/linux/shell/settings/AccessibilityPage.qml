import QtQuick
import QtQuick.Layouts
import qs.common
import qs.components

// Accessibility choices in one place: text size, high contrast, reduce
// transparency, reduce motion and performance. They are the same settings as
// the ISO installer and `friday shell ...` use (shell.json textSize,
// highContrast, reduceTransparency, performance; the `motion` feature switch).
ColumnLayout {
  spacing: 16

  Label {
    Layout.fillWidth: true
    text: "Make FRIDAY Shell easier to see and use. Everything is off or normal to start with."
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

  Label { text: "Reduce transparency"; color: Theme.text }
  Label {
    Layout.fillWidth: true
    text: "Panels and cards are solid instead of see-through."
    wrapMode: Text.Wrap
    elide: Text.ElideNone
    color: Theme.subtext
  }
  Chip {
    text: Config.reduceTransparency ? "Reduce transparency: on" : "Reduce transparency: off"
    primary: Config.reduceTransparency
    Accessible.name: "Reduce transparency, " + (Config.reduceTransparency ? "on" : "off")
    onClicked: Config.set("reduceTransparency", !Config.reduceTransparency)
  }

  // On means the `motion` feature switch is off (friday feature motion off).
  Toggle {
    title: "Reduce motion"
    detail: "Everything changes at once: no sliding, fading or pulsing. Same as friday feature motion off."
    statusArgs: ["feature", "motion", "status"]
    onArgs: ["feature", "motion", "off"]
    offArgs: ["feature", "motion", "on"]
    onText: "motion: off"
  }

  Label { text: "Performance"; color: Theme.text }
  Label {
    Layout.fillWidth: true
    text: "Auto picks by battery and how busy the machine is. Low turns off blur and extras on slow machines."
    wrapMode: Text.Wrap
    elide: Text.ElideNone
    color: Theme.subtext
  }
  RowLayout {
    spacing: 6
    Accessible.role: Accessible.Grouping
    Accessible.name: "Performance"
    Repeater {
      model: [
        { mode: "auto", text: "Auto" },
        { mode: "full", text: "Full" },
        { mode: "low", text: "Low" }
      ]
      Chip {
        required property var modelData
        text: modelData.text
        primary: Perf.mode === modelData.mode
        Accessible.name: "Performance " + modelData.text + (Perf.mode === modelData.mode ? ", selected" : "")
        onClicked: Config.set("performance", modelData.mode)
      }
    }
  }

  Label { text: "Screen readers"; color: Theme.text }
  Label {
    Layout.fillWidth: true
    text: "Screen readers such as Orca have partial support. Buttons, switches and pages are labelled; some parts of the shell are not read yet."
    wrapMode: Text.Wrap
    elide: Text.ElideNone
    color: Theme.subtext
  }
}
