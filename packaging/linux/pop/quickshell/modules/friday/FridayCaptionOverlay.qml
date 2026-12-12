import QtQuick
import Quickshell
import Quickshell.Wayland
import Quickshell.Hyprland
import qs.modules.common
import qs.modules.common.widgets
import qs.modules.friday.link

// Live captions (`friday captions`): the last lines of what was heard, in a Pop card low on
// the focused screen, above the dock, popping up and swallowed like the shell's own cards.
// Clicks pass through it. Loaded by FridayHost only while captions show. New in FRIDAY Pop.
PanelWindow {
  id: overlay

  readonly property var mt: Theme.of(overlay)

  screen: Quickshell.screens.find(s => s.name === Hyprland.focusedMonitor?.name) ?? Quickshell.screens[0] ?? null

  property real pop: 0
  Connections {
    target: Captions
    function onShownChanged() {
      if (Captions.shown) { swallow.stop(); if (FridayTheme.motion) popIn.restart(); else overlay.pop = 1; }
      else { popIn.stop(); if (FridayTheme.motion) swallow.restart(); else overlay.pop = 0; }
    }
  }
  Component.onCompleted: if (Captions.shown) popIn.restart()
  NumberAnimation { id: popIn; target: overlay; property: "pop"; to: 1; duration: 340; easing.type: Easing.OutBack; easing.overshoot: 1.3 }
  NumberAnimation { id: swallow; target: overlay; property: "pop"; to: 0; duration: 170; easing.type: Easing.InCubic }

  visible: Captions.shown || overlay.pop > 0.01
  anchors { bottom: true; left: true; right: true }
  margins.bottom: 96
  implicitHeight: bar.height + 40
  exclusionMode: ExclusionMode.Ignore
  color: "transparent"
  WlrLayershell.namespace: "sekaipop-friday-captions"
  WlrLayershell.layer: WlrLayer.Overlay
  mask: Region {}

  Pill {
    id: bar
    anchors.horizontalCenter: parent.horizontalCenter
    y: 12
    width: Math.min(parent.width * 0.7, words.implicitWidth + 56)
    height: words.implicitHeight + 34 + mt.shadowOffset
    cornerRadius: mt.radiusOuter + 6
    ringWidth: mt.borderWidth
    innerRing: mt.cardRing
    fillColor: mt.surface
    opacity: Math.min(1, overlay.pop * 6)
    transform: Scale { origin.x: bar.width / 2; origin.y: bar.height + 10; xScale: Math.max(0, overlay.pop); yScale: Math.max(0, overlay.pop) }

    Text {
      id: words
      anchors.centerIn: parent
      anchors.verticalCenterOffset: -mt.shadowOffset / 2
      width: Math.min(overlay.width * 0.7 - 56, implicitWidth)
      text: Captions.text
      wrapMode: Text.Wrap
      horizontalAlignment: Text.AlignHCenter
      color: mt.ink
      font.family: mt.fontFamily
      font.pixelSize: 20
      font.weight: Font.ExtraBold
      font.styleName: mt.fontStyleBold
    }
  }
}
