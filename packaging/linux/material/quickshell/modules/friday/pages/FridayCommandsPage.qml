import QtQuick
import QtQuick.Layouts
import qs.modules.common
import qs.modules.common.widgets
import qs.modules.friday
import qs.modules.friday.pages

// Every friday command with one line on what it does (`friday help`). The page
// of FRIDAY Shell's settings/CommandsPage.qml. New in FRIDAY Material.
ContentPage {
  forceWidth: false

  FridayCmd { id: help; args: ["help"] }
  Component.onCompleted: help.run()

  ContentSection {
    icon: "terminal"
    title: "Commands"

    FridayLabel {
      Layout.fillWidth: true
      text: "Everything FRIDAY can do from a terminal. Most of it is also on the other pages here."
      wrapMode: Text.Wrap
      elide: Text.ElideNone
      color: FridayTheme.subtext
    }
    FridayOutput { maxHeight: 520; text: help.output }
  }
}
