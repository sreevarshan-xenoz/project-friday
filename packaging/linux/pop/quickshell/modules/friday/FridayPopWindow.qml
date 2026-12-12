import QtQuick
import Quickshell
import Quickshell.Wayland
import Quickshell.Hyprland
import qs.services
import qs.modules.common
import qs.modules.common.widgets

// The window FRIDAY's cards live in, with FRIDAY Pop's own open and close motion: the card
// pops out of a point just beyond its edge (a little overshoot) and, on the way out, is
// swallowed back into it, the way the bar's popups and the phone panels are. The curves and
// the timings are SekaiPopup's (modules/sekai/bar/SekaiPopup.qml): pop-in 340 ms OutBack
// (overshoot 1.3), swallow 170 ms InCubic, and the window stays mapped, showing nothing, for
// 80 ms after the card has gone so the compositor's last picture of it is an empty one (it
// would otherwise fade a frozen copy). New in FRIDAY Pop; not part of upstream.
//
//   FridayPopWindow {
//     open: Answer.visible
//     contentWidth: 460
//     FridayPopCard { ... }          // anything: it lands in `body`, in design pixels
//   }
//
// The window is as tall as `roomHeight` design pixels (more than any card) and only the card
// takes the pointer (the mask), so a card that grows as an answer streams in never resizes the
// surface. Everything is drawn in design pixels inside a ScaleHost, so it follows the monitor's
// scale like the bar's cards do.
PanelWindow {
  id: win

  // "top": under the bar at the top of the screen, growing out of the top edge;
  // "bottom": above the dock or the bar at the bottom, growing out of the bottom edge.
  property string edge: "top"
  property bool open: false
  // Anchored to the right edge instead of the middle (the notification cards).
  property bool alignRight: false
  property real contentWidth: 460
  // The card's own height (design pixels): the content sets it, the pop scales it.
  property real contentHeight: 120
  // The room the window gives the card (design pixels): a card may grow to this.
  readonly property real roomHeight: Math.round(((win.screen ? win.screen.height : 900) * 0.72) / win.uiScale)
  property string windowNamespace: "sekaipop-friday"
  property bool takesKeyboard: false
  default property alias content: body.data
  readonly property alias card: stage
  readonly property real reveal: win.reveal_

  property real reveal_: 0
  property bool settling: false
  readonly property real bleed: 18

  screen: Quickshell.screens.find(s => s.name === Hyprland.focusedMonitor?.name) ?? Quickshell.screens[0] ?? null
  readonly property real uiScale: ShellScale.forScreen(win.screen)
  readonly property string barPosition: BarPositionService.position
  readonly property real barOffset: Math.round((BarPositionService.thickness + 14) * win.uiScale)
  readonly property real edgeGap: Math.round(16 * win.uiScale)
  // The dock at the bottom edge is cleared too.
  readonly property real dockGap: SettingsService.flag("dock.visible") && SettingsService.get("dock.position") === "bottom" ? Math.round(104 * win.uiScale) : win.edgeGap

  visible: win.open || win.reveal_ > 0.001 || win.settling
  color: "transparent"
  exclusionMode: ExclusionMode.Ignore
  WlrLayershell.namespace: win.windowNamespace
  WlrLayershell.layer: WlrLayer.Overlay
  WlrLayershell.keyboardFocus: win.takesKeyboard ? WlrKeyboardFocus.OnDemand : WlrKeyboardFocus.None

  anchors {
    top: win.edge === "top"
    bottom: win.edge === "bottom"
    right: win.alignRight
  }
  margins {
    right: win.alignRight ? win.edgeGap : 0
    top: win.edge === "top" ? (win.barPosition === "top" ? win.barOffset : win.edgeGap) : 0
    bottom: win.edge === "bottom" ? (win.barPosition === "bottom" ? win.barOffset : win.dockGap) : 0
  }

  implicitWidth: Math.ceil((win.contentWidth + 2 * win.bleed) * win.uiScale)
  implicitHeight: Math.ceil((win.roomHeight + 2 * win.bleed) * win.uiScale)

  // Only the card takes the pointer, in real window pixels (the card is drawn scaled by
  // uiScale and, while it pops, by the pop).
  mask: Region { item: hit }
  Item {
    id: hit
    x: Math.round(win.bleed * win.uiScale)
    y: win.edge === "top" ? Math.round(win.bleed * win.uiScale) : win.height - height - Math.round(win.bleed * win.uiScale)
    width: Math.ceil(win.contentWidth * win.uiScale)
    height: win.open ? Math.max(1, Math.ceil(win.contentHeight * win.uiScale)) : 1
  }

  // 0 = away, 1 = shown; overshoots past 1 while popping in. Two fixed animations started from
  // the change of `open`, both from wherever `reveal_` is, so asking again halfway turns it round.
  onOpenChanged: {
    if (win.open) {
      swallow.stop(); settleTimer.stop(); win.settling = false;
      if (FridayTheme.motion) popIn.restart(); else win.reveal_ = 1;
    } else {
      popIn.stop();
      if (FridayTheme.motion) swallow.restart(); else { win.reveal_ = 0; win.settle(); }
    }
  }
  function settle() { win.settling = true; settleTimer.restart(); }
  Timer { id: settleTimer; interval: 80; onTriggered: win.settling = false }
  NumberAnimation { id: popIn; target: win; property: "reveal_"; to: 1; duration: 340; easing.type: Easing.OutBack; easing.overshoot: 1.3 }
  NumberAnimation { id: swallow; target: win; property: "reveal_"; to: 0; duration: 170; easing.type: Easing.InCubic; onFinished: win.settle() }

  ScaleHost {
    anchors.fill: parent
    factor: win.uiScale
    // Nothing is clickable while the card is being swallowed.
    enabled: win.open

    Item {
      id: stage
      x: win.bleed
      y: win.edge === "top" ? win.bleed : win.roomHeight + win.bleed - win.contentHeight
      width: win.contentWidth
      height: win.contentHeight
      // Grows out of its edge from nothing and shrinks back into it. It fades in a touch as it
      // starts but never out: it is whole until it has gone into the edge.
      opacity: win.open ? Math.min(1, win.reveal_ * 8) : 1
      transform: Scale {
        origin.x: win.contentWidth / 2
        origin.y: win.edge === "top" ? -10 : win.contentHeight + 10
        xScale: Math.max(0, win.reveal_)
        yScale: Math.max(0, win.reveal_)
      }
      Item { id: body; anchors.fill: parent }
    }
  }
}
