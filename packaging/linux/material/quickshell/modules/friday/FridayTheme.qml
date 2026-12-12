pragma Singleton

import QtQuick
import Quickshell
import qs.modules.common

// FRIDAY's Theme.* names, answered by Material's own tokens (Appearance.m3colors,
// its rounding, type and animation durations), so a piece of FRIDAY Shell's QML
// (the mark in FridayOrb.qml is one) runs here with only `Theme.` renamed to
// `FridayTheme.` and takes the wallpaper's colours. Only the names such pieces
// use are here; add one when a port needs it. New in FRIDAY Material.
Singleton {
  id: root

  // Colours
  readonly property color bg: Appearance.m3colors.m3surfaceContainer
  readonly property color surface: Appearance.m3colors.m3surfaceContainerLow
  readonly property color raised: Appearance.m3colors.m3surfaceContainerHigh
  readonly property color overlay: Appearance.m3colors.m3surfaceContainerHighest
  readonly property color outline: Appearance.m3colors.m3outlineVariant
  readonly property color text: Appearance.m3colors.m3onSurface
  readonly property color subtext: Appearance.m3colors.m3onSurfaceVariant
  readonly property color faint: Appearance.m3colors.m3outline
  readonly property color accent: Appearance.m3colors.m3primary
  readonly property color onAccent: Appearance.m3colors.m3onPrimary
  readonly property color signal: Appearance.m3colors.m3tertiary
  readonly property color error: Appearance.m3colors.m3error
  readonly property color warn: Appearance.m3colors.m3tertiary
  readonly property color ok: Appearance.m3colors.m3success
  readonly property bool light: !Appearance.m3colors.darkmode
  function alpha(col, a) { return Qt.rgba(col.r, col.g, col.b, a); }

  // Shape and type
  readonly property int radius: Appearance.rounding.large
  readonly property int radiusS: Appearance.rounding.small
  function round(h) { return h / 2; }
  readonly property string sans: Appearance.font.family.main
  readonly property int fontS: Appearance.font.pixelSize.smaller
  readonly property int fontM: Appearance.font.pixelSize.small
  readonly property int fontL: Appearance.font.pixelSize.larger

  // Motion: Material's own durations, nothing when its animations are off.
  readonly property bool motion: !Appearance.reducedMotion
  readonly property int fast: Appearance.animation.elementMoveFast.duration
  readonly property int medium: Appearance.animation.elementMoveSmall.duration
  readonly property int slow: Appearance.animation.elementMove.duration
  readonly property int easing: Easing.OutCubic
  readonly property int spring: motion ? Easing.OutBack : Easing.OutCubic
  // 1 normally, 0 when the person turned animations off (the pet's small hops use it).
  readonly property real speedScale: motion ? 1 : 0
}
