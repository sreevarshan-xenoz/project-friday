import QtQuick
import QtQuick.Layouts
import Quickshell
import Quickshell.Wayland
import Quickshell.Hyprland
import qs
import qs.services
import qs.modules.common
import qs.modules.common.widgets
import qs.modules.friday.link

// FRIDAY's first-login tour as a Material card: the same steps as FRIDAY Shell's
// tour/TourCard.qml (they come from the link's Tour), at the bottom middle of the
// focused screen. It never takes the keyboard: the tour asks you to press FRIDAY's
// keys in whatever app you are in, and moves on by itself when an answer arrives.
// Loaded by FridayHost only while the tour is on. Material's own Welcome stays in
// its Settings (About). New in FRIDAY Material.
PanelWindow {
  id: win

  screen: Quickshell.screens.find(s => s.name === Hyprland.focusedMonitor?.name) ?? Quickshell.screens[0] ?? null
  visible: Tour.active

  readonly property string screenName: win.screen?.name ?? ""
  readonly property real bottomInset: Appearance.sizes.hyprlandGapsOut + 24
    + ((Config.options.bar.bottom ?? false) && !(Config.options.bar.vertical ?? false) && GlobalStates.barOpen
      ? GlobalStates.horizontalBarVisibleHeightFor(win.screenName) : 0)
  readonly property int shadowPad: Appearance.sizes.elevationMargin * 2

  anchors.bottom: true
  margins.bottom: win.bottomInset
  implicitWidth: 560 + win.shadowPad * 2
  implicitHeight: card.implicitHeight + win.shadowPad * 2
  exclusionMode: ExclusionMode.Ignore
  color: "transparent"
  WlrLayershell.namespace: "quickshell:fridayTour"
  WlrLayershell.layer: WlrLayer.Overlay
  WlrLayershell.keyboardFocus: WlrKeyboardFocus.None
  mask: Region { item: card }

  StyledRectangularShadow { target: card }

  Rectangle {
    id: card
    anchors.horizontalCenter: parent.horizontalCenter
    anchors.verticalCenter: parent.verticalCenter
    width: 560
    implicitHeight: content.implicitHeight + 2 * pad
    readonly property real pad: 18
    radius: Appearance.rounding.large
    color: Appearance.colors.colLayer0
    border.width: 1
    border.color: Appearance.colors.colOutlineVariant

    Accessible.role: Accessible.Dialog
    Accessible.name: "FRIDAY tour: " + Tour.current.title

    ColumnLayout {
      id: content
      x: card.pad
      y: card.pad
      width: card.width - 2 * card.pad
      spacing: 10

      RowLayout {
        Layout.fillWidth: true
        spacing: 10
        FridayOrb { size: 26; cutout: card.color; mode: "ready" }
        StyledText {
          Layout.fillWidth: true
          text: Tour.current.title
          wrapMode: Text.Wrap
          font.pixelSize: Appearance.font.pixelSize.large
          font.weight: Font.DemiBold
          color: Appearance.colors.colOnLayer0
        }
        // Where you are in the tour.
        Row {
          spacing: 5
          Repeater {
            model: Tour.steps.length
            Rectangle {
              required property int index
              anchors.verticalCenter: parent.verticalCenter
              width: index === Tour.step ? 18 : 7
              height: 7
              radius: 3.5
              color: index <= Tour.step ? Appearance.colors.colPrimary : Appearance.colors.colSurfaceContainerHighest
              Behavior on width { animation: Appearance.animation.elementMoveFast.numberAnimation.createObject(this) }
            }
          }
        }
      }

      // The keys, drawn as keycaps.
      Row {
        visible: Tour.current.keys !== ""
        spacing: 6
        Repeater {
          model: Tour.current.keys.split("+")
          Rectangle {
            required property string modelData
            width: keyLabel.implicitWidth + 20
            height: 30
            radius: Appearance.rounding.small
            color: Appearance.colors.colSecondaryContainer
            border.width: 1
            border.color: Appearance.colors.colOutlineVariant
            StyledText {
              id: keyLabel
              anchors.centerIn: parent
              text: parent.modelData.trim()
              font.pixelSize: Appearance.font.pixelSize.small
              font.weight: Font.DemiBold
              color: Appearance.colors.colOnSecondaryContainer
            }
          }
        }
      }

      StyledText {
        Layout.fillWidth: true
        text: Tour.current.body
        wrapMode: Text.Wrap
        color: Appearance.colors.colSubtext
      }

      // This step's ask failed (it stays on it); say where to look.
      StyledText {
        Layout.fillWidth: true
        visible: Tour.failedStep === Tour.step
        text: "That one didn't work. friday doctor (in a terminal) checks why, or skip this step."
        wrapMode: Text.Wrap
        color: Appearance.colors.colError
      }

      StyledText {
        Layout.fillWidth: true
        visible: Tour.last && Tour.freeModels
        text: "You're on free models (OpenCode Zen, then Kilo or OVHcloud), which may keep what you send. For private work, connect your own account or key."
        wrapMode: Text.Wrap
        color: Appearance.colors.colTertiary
        font.pixelSize: Appearance.font.pixelSize.smaller
      }

      RowLayout {
        Layout.fillWidth: true
        spacing: 8
        FridayChip {
          visible: Tour.last && Tour.freeModels
          symbol: "key"
          label: "Connect an account"
          onClicked: Quickshell.execDetached(["foot", "-T", "FRIDAY · connect an account", "bash", "-c",
            "friday connect; echo; read -rsn1 -p 'Press any key to close.'"])
        }
        FridayChip {
          visible: Tour.current.action !== undefined
          symbol: "play_arrow"
          label: Tour.current.action ? Tour.current.action.label : ""
          onClicked: Quickshell.execDetached(["foot", "-T", "FRIDAY · " + Tour.current.action.label, "bash", "-c",
            Tour.current.action.command + "; echo; read -rsn1 -p 'Press any key to close.'"])
        }
        Item { Layout.fillWidth: true }
        FridayChip { visible: Tour.step > 0; label: "Back"; onClicked: Tour.back() }
        FridayChip { visible: !Tour.last; label: "Skip tour"; onClicked: Tour.finish() }
        FridayChip {
          primary: true
          label: Tour.last ? "Done" : (Tour.current.waits ? "Skip this step" : "Next")
          onClicked: Tour.next()
        }
      }
    }
  }
}
