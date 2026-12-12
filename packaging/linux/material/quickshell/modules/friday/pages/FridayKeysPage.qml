import QtQuick
import QtQuick.Layouts
import qs.modules.common
import qs.modules.common.widgets
import qs.modules.friday
import qs.modules.friday.pages

// Every key and what it does, read from Hyprland itself (`friday keys list`),
// so the sheet shows the keys you really have. Super+K opens this page. The
// page of FRIDAY Shell's settings/KeysPage.qml. New in FRIDAY Material.
ContentPage {
  forceWidth: false

  FridayCmd { id: keys; args: ["keys", "list"] }
  Component.onCompleted: keys.run()

  ContentSection {
    icon: "keyboard"
    title: "Keys"

    FridayLabel {
      Layout.fillWidth: true
      text: "Every key on this desktop and what it does. Super+K opens this page; Super+I opens Settings."
      wrapMode: Text.Wrap
      elide: Text.ElideNone
      color: FridayTheme.subtext
    }
    FridayOutput { maxHeight: 520; text: keys.output }
  }
}
