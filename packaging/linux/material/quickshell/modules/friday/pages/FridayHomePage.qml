import QtQuick
import QtQuick.Layouts
import Quickshell
import qs.modules.common
import qs.modules.common.widgets
import qs.modules.friday
import qs.modules.friday.pages
import qs.modules.friday.link

// FRIDAY Settings > Home: what FRIDAY is doing, and the three things to try.
// The page of FRIDAY Shell's settings/HomePage.qml, in Material's page parts.
// New in FRIDAY Material.
ContentPage {
  forceWidth: false

  ContentSection {
    icon: "home"
    title: "FRIDAY"

    RowLayout {
      Layout.fillWidth: true
      spacing: 14
      FridayOrb {
        size: 44
        cutout: Appearance.colors.colLayer0
        mode: Friday.panicked ? "stopped" : Answer.state === "listening" ? "listening" : Friday.speaking ? "speaking" : Friday.mode
      }
      ColumnLayout {
        spacing: 2
        StyledText {
          text: "FRIDAY"
          font.family: Appearance.font.family.title
          font.pixelSize: Appearance.font.pixelSize.huge
          font.weight: Font.DemiBold
          font.letterSpacing: 4
          color: FridayTheme.text
        }
        FridayLabel {
          text: Friday.headline
          color: Friday.mode === "ready" || Friday.mode === "working" ? FridayTheme.subtext : FridayTheme.warn
        }
      }
    }

    FridayLabel {
      Layout.fillWidth: true
      Layout.topMargin: 4
      text: "Press Super+Y any time and ask FRIDAY anything. Super+Alt+Y asks about the text you selected, Super+Ctrl+Y about your screen."
      wrapMode: Text.Wrap
      elide: Text.ElideNone
      color: FridayTheme.subtext
    }

    Flow {
      Layout.fillWidth: true
      Layout.topMargin: 4
      spacing: 8
      FridayChip { primary: true; text: "Ask FRIDAY something"; onClicked: Quickshell.execDetached(["friday", "ask"]) }
      FridayChip { text: "How is my computer doing?"; onClicked: Quickshell.execDetached(["friday", "ask", "How is my computer doing?"]) }
      FridayChip { text: "Show the tour"; onClicked: Quickshell.execDetached(["friday", "tour"]) }
      FridayChip { visible: Friday.mode === "offline" || Friday.mode === "stopped"; text: "Start FRIDAY"; onClicked: Friday.startDaemon() }
    }
  }
}
