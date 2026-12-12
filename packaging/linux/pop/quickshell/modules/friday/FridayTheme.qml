pragma Singleton

import QtQuick
import Quickshell
import qs.services
import qs.modules.common

// FRIDAY's Theme.* names, answered by FRIDAY Pop's own tokens (its Theme: the cream ring, the
// ink, the accent pair), so a piece of FRIDAY Shell's QML (the mark in FridayOrb.qml, the pet)
// runs here with only `Theme.` renamed to `FridayTheme.` and wears the shell's theme. Only the
// names such pieces use are here. New in FRIDAY Pop; not part of upstream.
Singleton {
  id: root

  // Colours
  readonly property color bg: Theme.surface
  readonly property color surface: Theme.surface
  readonly property color raised: Theme.surfaceHover
  readonly property color overlay: Theme.surfaceHover
  readonly property color outline: Theme.line
  readonly property color text: Theme.ink
  readonly property color subtext: Theme.inkSub
  readonly property color faint: Theme.colSubText
  // The accent against a light card has to carry: the theme's cyan, a little deeper.
  readonly property color accent: Qt.darker(Theme.accentCyan, Theme.dark ? 1.0 : 1.45)
  readonly property color onAccent: Theme.colBorder
  readonly property color signal: Theme.accentMint
  readonly property color error: "#e0436b"
  readonly property color warn: Theme.warnFill
  readonly property color ok: Qt.darker(Theme.accentMint, 1.3)
  readonly property bool light: !Theme.dark
  function alpha(col, a) { return Qt.rgba(col.r, col.g, col.b, a); }

  // Shape and type
  readonly property int radius: 20
  readonly property int radiusS: 12
  function round(h) { return h / 2; }
  readonly property string sans: Theme.fontFamily
  readonly property int fontS: 12
  readonly property int fontM: 14
  readonly property int fontL: 17

  // Motion: Pop's own pace (its pop-in is 340 ms, OutBack; its swallow 170 ms, InCubic),
  // nothing when its low-end mode is on.
  readonly property bool motion: !SettingsService.flag("perf.lowEnd")
  readonly property int fast: 120
  readonly property int medium: 220
  readonly property int slow: 340
  readonly property int easing: Easing.OutCubic
  readonly property int spring: motion ? Easing.OutBack : Easing.OutCubic
  // 1 normally, 0 in low-end mode (the pet's small hops use it).
  readonly property real speedScale: motion ? 1 : 0
}
