import QtQuick
import qs.modules.common
import qs.modules.common.widgets
import qs.modules.friday
import qs.modules.friday.pages

// Body text of a FRIDAY page, in Material's type. New in FRIDAY Material.
StyledText {
  color: FridayTheme.text
  font.pixelSize: Appearance.font.pixelSize.small
  elide: Text.ElideRight
}
