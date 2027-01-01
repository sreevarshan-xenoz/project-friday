import QtQuick
import QtQuick.Layouts
import Quickshell
import Quickshell.Services.UPower
import Quickshell.Wayland
import qs.common
import qs.components
import qs.services
import qs.link

// The eclipse style's bar (Theme.eclipse): one quiet line of small monospace
// text along the bottom. Left: the workspaces as numbers and the window;
// right: what FRIDAY is doing (click: open it), sound, network, battery and
// the time (click: the controls; the calendar). No glass, no blocks of
// colour and no motion: only what needs you is in the accent.
PanelWindow {
  id: line

  required property ShellScreen modelData
  screen: modelData

  anchors { bottom: true; left: true; right: true }
  implicitHeight: Theme.barHeight
  exclusiveZone: Theme.barHeight
  color: Theme.bg
  WlrLayershell.namespace: "friday-bar"
  WlrLayershell.layer: WlrLayer.Top

  component Word: Text {
    id: word
    signal act()
    Layout.fillHeight: true
    verticalAlignment: Text.AlignVCenter
    color: area.containsMouse ? Theme.text : Theme.subtext
    font.family: Theme.mono
    font.pixelSize: Theme.fontM
    Accessible.role: Accessible.Button
    Accessible.name: text
    Accessible.onPressAction: word.act()
    MouseArea {
      id: area
      anchors { fill: parent; leftMargin: -8; rightMargin: -8 }
      hoverEnabled: true
      cursorShape: Qt.PointingHandCursor
      onClicked: word.act()
    }
  }

  RowLayout {
    // The title takes what the right side leaves, so the two never meet.
    anchors { left: parent.left; leftMargin: Theme.gap; right: right.left; rightMargin: 20; top: parent.top; bottom: parent.bottom }
    spacing: Theme.pad
    Workspaces { numbers: true; Layout.alignment: Qt.AlignVCenter; screen: line.modelData }
    WindowTitle { Layout.fillWidth: true; Layout.minimumWidth: 0; Layout.alignment: Qt.AlignVCenter }
  }

  RowLayout {
    id: right
    anchors { right: parent.right; rightMargin: Theme.pad; top: parent.top; bottom: parent.bottom }
    spacing: 20
    Word {
      text: "friday " + Friday.mode
      color: Friday.mode === "ready" ? Theme.subtext : Friday.mode === "working" ? Theme.text : Theme.error
      onAct: Shell.toggle("friday", line.modelData.name)
    }
    // On a narrow screen with large text these two wait in the controls.
    Word {
      visible: line.width > Theme.px(900)
      text: Audio.muted ? "muted" : "vol " + Math.round(Audio.volume * 100) + "%"
      onAct: Shell.toggle("control", line.modelData.name)
    }
    Word {
      visible: line.width > Theme.px(900)
      text: Network.connected ? Network.name || Network.kind : "offline"
      textFormat: Text.PlainText
      elide: Text.ElideRight
      Layout.maximumWidth: Theme.px(160)
      onAct: Shell.toggle("control", line.modelData.name)
    }
    Word {
      visible: Perf.hasBattery
      text: (UPower.onBattery ? "bat " : "charging ") + Perf.pct + "%"
      color: UPower.onBattery && Perf.pct < 20 ? Theme.error : Theme.subtext
      onAct: Shell.toggle("control", line.modelData.name)
    }
    Word {
      SystemClock { id: time; precision: SystemClock.Minutes }
      text: Qt.formatDateTime(time.date, Config.clock24h ? "ddd d  HH:mm" : "ddd d  h:mm ap")
      color: Theme.text
      font.weight: Font.Bold
      onAct: Shell.toggle("calendar", line.modelData.name)
    }
  }
}
