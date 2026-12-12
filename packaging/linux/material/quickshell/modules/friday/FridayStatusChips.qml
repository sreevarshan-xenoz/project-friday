pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Layouts
import qs
import qs.modules.common
import qs.modules.common.widgets
import qs.modules.friday.link

// FRIDAY's two safety states on the bar, as Material 3 Expressive pills: a red
// "Panic" one while the panic switch is on, and a tonal "Private" one while
// private mode keeps every ask on this computer. Neither takes any room when it
// is off (the bar slot is 0 wide), like Material's own mode and record
// indicators, which this is built like. Pressing one opens the page that has
// its switch (Permissions for panic, AI for private mode); it changes nothing
// by itself. Fed by the link (Friday.panicked, Friday.privateMode: the panic file
// and state.json). A bar widget (id friday_status_indicator), new in FRIDAY
// Material.
MouseArea {
  id: indicator
  property bool vertical: false

  readonly property bool panic: Friday.panicked
  readonly property bool priv: Friday.privateMode
  readonly property bool active: panic || priv
  // Edit Mode has to be able to reach a widget that is showing nothing: while it
  // is on, the pills are drawn as though something were active.
  readonly property bool shown: indicator.active || GlobalStates.editMode

  cursorShape: Qt.PointingHandCursor
  implicitWidth: shown ? (vertical ? Appearance.sizes.verticalBarWidth : row.implicitWidth) : 0
  implicitHeight: shown ? (vertical ? column.implicitHeight : Appearance.sizes.baseBarHeight) : 0
  visible: shown

  Component.onCompleted: indicator.reconcile()
  onActiveChanged: indicator.reconcile()
  function reconcile() {
    rootItem.toggleVisible(indicator.active);
    rootItem.toggleHighlight(false);
  }

  onClicked: GlobalStates.openSettingsPage(indicator.panic ? "friday-permissions" : "friday-ai")

  Accessible.role: Accessible.Button
  Accessible.name: (indicator.panic ? "FRIDAY is stopped (panic)" : "") + (indicator.panic && indicator.priv ? ", " : "") + (indicator.priv ? "Private mode: answers stay on this computer" : "")

  RowLayout {
    id: row
    visible: !indicator.vertical
    anchors.centerIn: parent
    spacing: 6
    FridayStatusPill {
      visible: indicator.panic
      symbol: "stop_circle"
      label: "Panic"
      fill: Appearance.colors.colErrorContainer
      ink: Appearance.colors.colOnErrorContainer
    }
    FridayStatusPill {
      visible: indicator.priv || (GlobalStates.editMode && !indicator.panic)
      symbol: "lock"
      label: "Private"
    }
  }

  ColumnLayout {
    id: column
    visible: indicator.vertical
    anchors.centerIn: parent
    spacing: 6
    FridayStatusPill {
      Layout.alignment: Qt.AlignHCenter
      wide: false
      visible: indicator.panic
      symbol: "stop_circle"
      fill: Appearance.colors.colErrorContainer
      ink: Appearance.colors.colOnErrorContainer
    }
    FridayStatusPill {
      Layout.alignment: Qt.AlignHCenter
      wide: false
      visible: indicator.priv || (GlobalStates.editMode && !indicator.panic)
      symbol: "lock"
    }
  }
}
