import QtQuick
import Quickshell
import Quickshell.Wayland
import Quickshell.Hyprland
import qs.modules.common
import qs.modules.common.widgets
import qs.modules.friday.link

// Live captions (`friday captions`): the last lines of what was heard, in a
// Material card low on the focused screen, above the dock. Clicks pass through
// it. Loaded by FridayHost only while captions show. New in FRIDAY Material.
PanelWindow {
  id: overlay

  screen: Quickshell.screens.find(s => s.name === Hyprland.focusedMonitor?.name) ?? Quickshell.screens[0] ?? null
  visible: Captions.shown || bar.opacity > 0.01

  anchors { bottom: true; left: true; right: true }
  margins.bottom: 96
  implicitHeight: bar.height
  exclusionMode: ExclusionMode.Ignore
  color: "transparent"
  WlrLayershell.namespace: "quickshell:fridayCaptions"
  WlrLayershell.layer: WlrLayer.Overlay
  mask: Region {}

  Rectangle {
    id: bar
    anchors.horizontalCenter: parent.horizontalCenter
    width: Math.min(parent.width * 0.7, words.implicitWidth + 48)
    height: words.implicitHeight + 24
    radius: Appearance.rounding.large
    color: Appearance.colors.colLayer0
    border.width: 1
    border.color: Appearance.colors.colOutlineVariant
    opacity: Captions.shown ? 1 : 0
    Behavior on opacity { animation: Appearance.animation.elementMoveFast.numberAnimation.createObject(this) }

    StyledText {
      id: words
      anchors.centerIn: parent
      width: Math.min(overlay.width * 0.7 - 48, implicitWidth)
      text: Captions.text
      wrapMode: Text.Wrap
      horizontalAlignment: Text.AlignHCenter
      font.pixelSize: Appearance.font.pixelSize.larger
      color: Appearance.colors.colOnLayer0
    }
  }
}
