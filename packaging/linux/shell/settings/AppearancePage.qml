import QtQuick
import QtQuick.Layouts
import qs.common
import qs.components

// Text size and high contrast for FRIDAY Shell (shell.json textSize and
// highContrast; the same settings as friday shell text-size and high-contrast).
ColumnLayout {
  id: page
  spacing: 16

  readonly property bool skwdMissing: /skwd-wall-v2:\s*no/i.test(wallpaperToggle.statusOutput)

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

  Label { text: "Desktop widgets"; color: Theme.text }
  Label {
    Layout.fillWidth: true
    text: "CPU and memory rings on the desktop. The bar already shows both, so they are off to start with."
    wrapMode: Text.Wrap
    elide: Text.ElideNone
    color: Theme.subtext
  }
  Chip {
    text: Config.systemWidget ? "CPU and memory rings: on" : "CPU and memory rings: off"
    primary: Config.systemWidget
    Accessible.name: "CPU and memory rings on the desktop, " + (Config.systemWidget ? "on" : "off")
    onClicked: Config.set("systemWidget", !Config.systemWidget)
  }

  Label { text: "Wallpaper engine"; color: Theme.text }
  Toggle {
    id: wallpaperToggle
    enabled: !page.skwdMissing
    title: "Use Skwd-wall (beta)"
    detail: {
      if (page.skwdMissing) {
        return (wallpaperToggle.statusOutput !== "" ? wallpaperToggle.statusOutput + " · " : "")
          + "Install skwd-wall-v2-bin and skwd-lens-bin from the AUR (yay -S skwd-wall-v2-bin skwd-lens-bin) to enable.";
      }
      return wallpaperToggle.statusOutput !== ""
        ? wallpaperToggle.statusOutput
        : "Checking current wallpaper engine…";
    }
    statusArgs: ["wallpaper", "engine", "status"]
    onArgs: ["wallpaper", "engine", "skwd"]
    offArgs: ["wallpaper", "engine", "swaybg"]
    isOn: function(out) {
      const line = out.split("\n")[0].trim();
      return !/(?:not installed|missing|unavailable)/i.test(line)
        && /^(?:(?:current\s+)?(?:wallpaper\s+)?engine:\s*|using\s+)?skwd(?:-wall)?(?:\s|$|\()/i.test(line);
    }
  }
  Cmd { id: pickWallpaper; args: ["wallpaper", "pick"] }
  Chip {
    visible: wallpaperToggle.checked
    Layout.leftMargin: 52
    text: "Open the wallpaper picker"
    onClicked: pickWallpaper.run()
  }
}
