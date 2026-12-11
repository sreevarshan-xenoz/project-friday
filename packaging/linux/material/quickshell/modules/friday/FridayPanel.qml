pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Layouts
import Quickshell
import qs
import qs.modules.common
import qs.modules.common.widgets
import qs.modules.ii.overview

// FRIDAY's quick commands as a Search panel (registered in SearchPanelRegistry:
// type "friday", or pick "FRIDAY" in the list): mute, battery, timer, captions,
// the tour and the rest of what FRIDAY does on this computer by itself. What
// is typed after opening it filters the list; Enter runs the selected command
// and nothing runs before that. Same panel interface as the other hosted
// panels (CommandsPanel.qml is the model). New in FRIDAY Material.
Item {
  id: root

  property string searchQuery: ""
  property int selectedIndex: 0

  readonly property var rows: FridayLauncher.match(root.searchQuery)
  readonly property var selectedCommand: root.selectedIndex >= 0 && root.selectedIndex < root.rows.length ? root.rows[root.selectedIndex] : null

  implicitWidth: 720
  implicitHeight: scaffold.implicitHeight

  function navigateUp(): bool {
    if (root.selectedIndex <= 0) return false;
    root.selectedIndex--;
    list.positionViewAtIndex(root.selectedIndex, ListView.Contain);
    return true;
  }
  function navigateDown(): bool {
    if (root.selectedIndex < 0 || root.selectedIndex >= root.rows.length - 1) return false;
    root.selectedIndex++;
    list.positionViewAtIndex(root.selectedIndex, ListView.Contain);
    return true;
  }
  function run(command) {
    if (!command) return false;
    Quickshell.execDetached(command.run);
    GlobalStates.closeOverview();
    return true;
  }
  function activateSelected(): bool { return root.run(root.selectedCommand); }
  function secondaryActivateSelected(): bool { return root.run(root.selectedCommand); }
  function focusInput(): bool { return false; }

  onRowsChanged: root.selectedIndex = root.rows.length === 0 ? -1 : Math.max(0, Math.min(root.selectedIndex, root.rows.length - 1))
  onSearchQueryChanged: root.selectedIndex = 0

  SearchPanelScaffold {
    id: scaffold
    anchors.fill: parent
    title: "FRIDAY"
    icon: "assistant"
    accent: true
    showStatus: true
    statusText: root.selectedCommand ? root.selectedCommand.hint : root.rows.length + " commands"
    primaryHint: ({ label: "Run", actionId: "activate", keys: ["↵"] })

    ListView {
      id: list
      anchors.fill: parent
      clip: true
      spacing: Appearance.sizes.elevationMargin / 2
      model: root.rows

      delegate: RippleButton {
        required property int index
        required property var modelData
        readonly property bool current: root.selectedIndex === index
        width: list.width
        implicitHeight: row.implicitHeight + Appearance.sizes.elevationMargin * 2
        buttonRadius: Appearance.rounding.normal
        colBackground: current ? Appearance.colors.colPrimaryContainer : Appearance.colors.colSurfaceContainerHigh
        colBackgroundHover: current ? Appearance.colors.colPrimaryContainerHover : Appearance.colors.colSurfaceContainerHighestHover
        colRipple: current ? Appearance.colors.colPrimaryContainerActive : Appearance.colors.colSurfaceContainerHighestActive
        onClicked: { root.selectedIndex = index; root.run(modelData); }

        RowLayout {
          id: row
          anchors.fill: parent
          anchors.margins: Appearance.sizes.elevationMargin
          spacing: Appearance.sizes.elevationMargin

          MaterialSymbol {
            text: "assistant"
            iconSize: Appearance.font.pixelSize.normal
            color: current ? Appearance.colors.colOnPrimaryContainer : Appearance.colors.colOnSurface
          }
          ColumnLayout {
            Layout.fillWidth: true
            spacing: 0
            StyledText {
              Layout.fillWidth: true
              text: modelData.name
              elide: Text.ElideRight
              color: current ? Appearance.colors.colOnPrimaryContainer : Appearance.colors.colOnSurface
            }
            StyledText {
              Layout.fillWidth: true
              text: modelData.hint
              elide: Text.ElideRight
              font.pixelSize: Appearance.font.pixelSize.smaller
              color: current ? Appearance.colors.colOnPrimaryContainer : Appearance.colors.colSubtext
            }
          }
        }
      }

      StyledText {
        anchors.centerIn: parent
        visible: root.rows.length === 0
        text: "No command matches"
        color: Appearance.colors.colSubtext
      }
    }
  }
}
