import QtQuick
import qs.modules.common
import qs.modules.common.widgets

// A tonal button in Material 3 Expressive's shape: a full pill that squares off
// a little while pressed. `primary` is the filled one. New in FRIDAY Material.
RippleButton {
  id: root

  // `text:` (a Button's own) works too, so a page can say either.
  property string label: root.text
  property string symbol: ""
  property bool primary: false
  // Smaller, for a row inside a list.
  property bool compact: false

  implicitHeight: compact ? 28 : 34
  horizontalPadding: compact ? 10 : 14
  verticalPadding: 0
  buttonRadius: Appearance.rounding.full
  buttonRadiusPressed: Appearance.rounding.small
  colBackground: primary ? Appearance.colors.colPrimary : Appearance.colors.colSecondaryContainer
  colBackgroundHover: primary ? Appearance.colors.colPrimaryHover : Appearance.colors.colSecondaryContainerHover
  colRipple: primary ? Appearance.colors.colPrimaryActive : Appearance.colors.colSecondaryContainerActive
  readonly property color fg: primary ? Appearance.colors.colOnPrimary : Appearance.colors.colOnSecondaryContainer

  Accessible.name: label

  contentItem: Row {
    spacing: 6
    MaterialSymbol {
      visible: root.symbol !== ""
      anchors.verticalCenter: parent.verticalCenter
      text: root.symbol
      iconSize: Appearance.font.pixelSize.larger
      fill: 1
      color: root.fg
    }
    StyledText {
      visible: root.label !== ""
      anchors.verticalCenter: parent.verticalCenter
      text: root.label
      font.pixelSize: root.compact ? Appearance.font.pixelSize.smaller : Appearance.font.pixelSize.small
      font.weight: Font.DemiBold
      color: root.fg
    }
  }
}
