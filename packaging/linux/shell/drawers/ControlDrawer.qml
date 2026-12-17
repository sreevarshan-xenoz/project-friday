import QtQuick
import QtQuick.Layouts
import Quickshell
import Quickshell.Bluetooth
import Quickshell.Io
import Quickshell.Services.Mpris
import qs.common
import qs.components
import qs.services

// Quick settings and the notification history. Tiles toggle (right click on
// Wi-Fi opens network settings); sliders drag or scroll.
FocusScope {
  id: root

  signal done()

  implicitWidth: 380
  implicitHeight: column.implicitHeight

  // What `friday shell pet` said when the pick did not take (a pet that has not hatched).
  property string petNote: ""
  readonly property var adapter: Bluetooth.defaultAdapter
  readonly property var player: Mpris.players.values.find(p => p.isPlaying) || Mpris.players.values[0] || null

  Flickable {
    id: flick
    anchors.fill: parent
    contentWidth: width
    contentHeight: column.implicitHeight
    clip: true
    boundsBehavior: Flickable.StopAtBounds
    flickableDirection: Flickable.VerticalFlick
    interactive: contentHeight > height
    onContentHeightChanged: {
      const maxY = Math.max(0, contentHeight - height);
      if (contentY > maxY) contentY = maxY;
    }
    onHeightChanged: {
      const maxY = Math.max(0, contentHeight - height);
      if (contentY > maxY) contentY = maxY;
    }

    ColumnLayout {
      id: column
      width: flick.width
      spacing: 12

      GridLayout {
        Layout.fillWidth: true
        columns: 2
        rowSpacing: 8
        columnSpacing: 8

        Tile {
          Layout.fillWidth: true
          visible: Network.ready
          icon: Network.icon()
          title: Network.kind === "ethernet" ? "Wired" : "Wi-Fi"
          status: Network.connected ? Network.name : Network.wifiEnabled ? "Not connected" : "Off"
          on: Network.kind === "ethernet" || Network.wifiEnabled
          onClicked: if (Network.kind !== "ethernet") Network.setWifi(!Network.wifiEnabled)
          onSecondaryClicked: { Network.settings(); root.done(); }
        }
        Tile {
          Layout.fillWidth: true
          visible: root.adapter !== null
          icon: root.adapter && root.adapter.enabled ? Icons.bluetooth : Icons.bluetoothOff
          title: "Bluetooth"
          status: {
            if (!root.adapter || !root.adapter.enabled)
              return "Off";
            const c = root.adapter.devices.values.filter(d => d.connected);
            return c.length === 0 ? "On" : c.length === 1 ? (c[0].name || c[0].deviceName) : c.length + " devices";
          }
          on: root.adapter !== null && root.adapter.enabled
          onClicked: if (root.adapter) root.adapter.enabled = !root.adapter.enabled
        }
        Tile {
          Layout.fillWidth: true
          icon: Notifs.dnd ? Icons.bellOff : Icons.bell
          title: "Do not disturb"
          status: Notifs.dnd ? "On" : "Off"
          on: Notifs.dnd
          onClicked: Notifs.dnd = !Notifs.dnd
        }
        Tile {
          Layout.fillWidth: true
          visible: Audio.micReady
          icon: Audio.micMuted ? Icons.micOff : Icons.mic
          title: "Microphone"
          status: Audio.micMuted ? "Muted" : "On"
          on: !Audio.micMuted
          onClicked: Audio.toggleMic()
        }
      }

      Slider {
        Layout.fillWidth: true
        visible: Audio.ready
        icon: Audio.icon()
        label: Audio.muted ? "Volume, muted" : "Volume"
        value: Audio.volume
        fill: Audio.muted ? Theme.faint : Theme.accent
        onMoved: v => Audio.setVolume(v)
        onIconClicked: Audio.toggleMute()
      }
      Slider {
        Layout.fillWidth: true
        visible: Brightness.ready
        icon: Icons.brightness
        label: "Brightness"
        value: Brightness.value
        fill: Theme.signal
        onMoved: v => Brightness.set(v)
      }

      // Look: the shell's style and palette, applied live (shell.json).
      ColumnLayout {
        Layout.fillWidth: true
        spacing: 6
        Label {
          text: "Look"
          font.pixelSize: Theme.fontS
          font.weight: Font.DemiBold
          color: Theme.subtext
        }
        // Two rows under their own names: "Ember" is both a bar style and a
        // palette, and the labels keep them apart.
        // A style and palette together; either can be changed after.
        Label { text: "Presets"; font.pixelSize: Theme.fontS; color: Theme.faint }
        Flow {
          Layout.fillWidth: true
          spacing: 6
          Repeater {
            model: Config.presets
            Chip {
              required property var modelData
              text: modelData.name.charAt(0).toUpperCase() + modelData.name.slice(1)
              primary: Config.style === modelData.style && Config.palette === modelData.palette
              implicitHeight: 28
              // At once here; the CLI also matches Hyprland's window look.
              onClicked: {
                Config.set("style", modelData.style);
                Config.set("palette", modelData.palette);
                Quickshell.execDetached(["friday", "shell", "preset", modelData.name]);
              }
            }
          }
        }
        Label { Layout.topMargin: 4; text: "Bar style"; font.pixelSize: Theme.fontS; color: Theme.faint }
        Flow {
          Layout.fillWidth: true
          spacing: 6
          Repeater {
            model: Config.styles
            Chip {
              required property string modelData
              text: modelData.charAt(0).toUpperCase() + modelData.slice(1)
              primary: Config.style === modelData
              implicitHeight: 28
              // At once here; `friday shell style` also matches Hyprland's
              // window gaps, rounding and borders to it.
              onClicked: {
                Config.set("style", modelData);
                Quickshell.execDetached(["friday", "shell", "style", modelData]);
              }
            }
          }
        }
        Label { Layout.topMargin: 4; text: "Workspace icons"; font.pixelSize: Theme.fontS; color: Theme.faint }
        Flow {
          Layout.fillWidth: true
          spacing: 6
          Repeater {
            model: [false, true]
            Chip {
              required property bool modelData
              text: modelData ? "On" : "Off"
              primary: Config.workspaceIcons === modelData
              implicitHeight: 28
              onClicked: Config.set("workspaceIcons", modelData)
            }
          }
        }
        Label { Layout.topMargin: 4; text: "Dock"; font.pixelSize: Theme.fontS; color: Theme.faint }
        Flow {
          Layout.fillWidth: true
          spacing: 6
          Repeater {
            model: [false, true]
            Chip {
              required property bool modelData
              text: modelData ? "On" : "Off"
              primary: Config.dock === modelData
              implicitHeight: 28
              onClicked: Config.set("dock", modelData)
            }
          }
        }
        Label { Layout.topMargin: 4; text: "Shelf (right edge)"; font.pixelSize: Theme.fontS; color: Theme.faint }
        Flow {
          Layout.fillWidth: true
          spacing: 6
          Repeater {
            model: [false, true]
            Chip {
              required property bool modelData
              text: modelData ? "On" : "Off"
              primary: Config.shelf === modelData
              implicitHeight: 28
              onClicked: Config.set("shelf", modelData)
            }
          }
        }
        Label { Layout.topMargin: 4; text: "Desktop pet"; font.pixelSize: Theme.fontS; color: Theme.faint }
        Flow {
          Layout.fillWidth: true
          spacing: 6
          Repeater {
            model: ["off"].concat(Config.pets)
            Chip {
              required property string modelData
              text: modelData.charAt(0).toUpperCase() + modelData.slice(1)
              primary: Config.pet === modelData
              implicitHeight: 28
              // Through the CLI: with the living pet on, only a pet that has
              // hatched comes out, and it says so when this one has not.
              onClicked: { root.petNote = ""; petCmd.command = ["friday", "shell", "pet", modelData]; petCmd.running = true; }
            }
          }
        }
        Label {
          Layout.fillWidth: true
          visible: root.petNote !== ""
          text: root.petNote
          wrapMode: Text.Wrap
          font.pixelSize: Theme.fontS
          color: Theme.faint
        }
        Process {
          id: petCmd
          stderr: StdioCollector { onStreamFinished: root.petNote = text.trim() }
        }
        // The bar's switches: lit when on, a click flips one.
        Label { Layout.topMargin: 4; text: "Bar"; font.pixelSize: Theme.fontS; color: Theme.faint }
        Flow {
          Layout.fillWidth: true
          spacing: 6
          Repeater {
            model: [
              { key: "barAutoHide", text: "Auto-hide", on: Config.barAutoHide },
              { key: "barCorners", text: "Corners", on: Config.barCorners },
              { key: "barBackground", text: "Background", on: Config.barBackground }
            ]
            Chip {
              required property var modelData
              text: modelData.text
              primary: modelData.on
              implicitHeight: 28
              onClicked: Config.set(modelData.key, !modelData.on)
            }
          }
        }
        Label { Layout.topMargin: 4; text: "Colours"; font.pixelSize: Theme.fontS; color: Theme.faint }
        Flow {
          Layout.fillWidth: true
          spacing: 6
          Repeater {
            model: Config.palettes
            Chip {
              required property string modelData
              text: modelData.charAt(0).toUpperCase() + modelData.slice(1)
              primary: Config.palette === modelData
              implicitHeight: 28
              // At once here; `friday shell palette` also matches Hyprland's
              // window gaps, rounding and borders to it.
              onClicked: {
                Config.set("palette", modelData);
                Quickshell.execDetached(["friday", "shell", "palette", modelData]);
              }
            }
          }
        }
      }

      // Now playing.
      Rectangle {
        Layout.fillWidth: true
        visible: root.player !== null
        implicitHeight: 64
        radius: Theme.radiusS + 4
        color: Theme.glassWell

        RowLayout {
          anchors.fill: parent
          anchors.margins: 10
          spacing: 12
          RoundImage {
            implicitWidth: 44
            implicitHeight: 44
            radius: 8
            color: Theme.raised
            source: root.player ? root.player.trackArtUrl : ""
          }
          ColumnLayout {
            Layout.fillWidth: true
            spacing: 0
            Label { Layout.fillWidth: true; text: root.player ? root.player.trackTitle || "Unknown" : ""; font.weight: Font.Medium }
            Label {
              Layout.fillWidth: true
              text: root.player ? root.player.trackArtist || root.player.identity : ""
              font.pixelSize: Theme.fontS
              color: Theme.subtext
            }
          }
          IconButton { tooltip: "Previous track"; icon: Icons.previous; size: 30; onClicked: if (root.player) root.player.previous() }
          IconButton {
            tooltip: root.player && root.player.isPlaying ? "Pause" : "Play"
            icon: root.player && root.player.isPlaying ? Icons.pause : Icons.play
            size: 34
            active: true
            onClicked: if (root.player) root.player.togglePlaying()
          }
          IconButton { tooltip: "Next track"; icon: Icons.next; size: 30; onClicked: if (root.player) root.player.next() }
        }
      }

      // Notifications.
      RowLayout {
        Layout.fillWidth: true
        Layout.topMargin: 4
        Label {
          Layout.fillWidth: true
          text: Notifs.list.length > 0 ? "Notifications · " + Notifs.list.length : "No notifications"
          color: Theme.subtext
          font.pixelSize: Theme.fontS
          font.weight: Font.DemiBold
          font.letterSpacing: 1
        }
        IconButton {
          tooltip: "Clear all notifications"
          visible: Notifs.list.length > 0
          icon: Icons.clearAll
          size: 28
          iconSize: 15
          onClicked: Notifs.clearAll()
        }
      }

      Flickable {
        Layout.fillWidth: true
        visible: Notifs.list.length > 0
        implicitHeight: Math.min(notifList.implicitHeight, 340)
        contentHeight: notifList.implicitHeight
        clip: true
        boundsBehavior: Flickable.StopAtBounds
        flickableDirection: Flickable.VerticalFlick
        interactive: contentHeight > height

        ColumnLayout {
          id: notifList
          width: parent.width
          spacing: 8
          Repeater {
            model: Notifs.list.slice().reverse()
            NotificationCard {
              required property var modelData
              Layout.fillWidth: true
              notification: modelData
              compact: true
            }
          }
        }
      }
    }
  }
}
