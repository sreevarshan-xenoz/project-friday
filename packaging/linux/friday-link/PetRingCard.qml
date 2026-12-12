import QtQuick
import Quickshell
import Quickshell.Hyprland

// The pet's right-click ring (switch: pet-ring), the same lines FRIDAY Shell's
// desktop/Pet.qml draws, for the pets of FRIDAY Material and FRIDAY Pop. A right click on the
// pet opens a small card beside it; each line is the name of what it does and the one existing
// command it runs: What's on screen (`friday ask --screen`, with its usual consent), Summarise
// selection (`friday ask --selection`), Quiet the pet for an hour (`friday mute pet --for 1h`),
// Private on or off (`friday private on|off`), Panic (`friday panic`) and Poke (the pet's own
// poke, `friday-ctl pet touch poke`, which needs pet-life; this line is there only with
// pet-bubble on, as in Shell: without it a press of about 0.6 s on the pet pokes). Opening
// the card runs nothing: only a click on a line runs its command, and the card then closes.
// Esc or a click away closes it.
// With the switch off a right click pokes as before. Private mode (which keeps its own two-line
// menu), panic, a hidden or full-screen pet and a held approval show no ring. No timer and no
// file read: it exists only while open. The wording and the commands are FRIDAY Shell's (the
// static checks compare them).
//
// The pet sets `switchOn` (FridayFeatures.petRing), `blocked`, the colours and where the card
// sits (anchors), opens it with `toggle()` from a right click on the pet and answers `poked`.
// The link reads no desktop's Config and imports no desktop's theme, so the colours come in
// as properties.
Rectangle {
  id: ring

  property bool switchOn: false
  property bool blocked: false
  // The Poke line: only with pet-bubble on (the pet sets it), as in FRIDAY Shell; without
  // it a long press on the pet pokes, so the ring does not offer it twice.
  property bool showPoke: false
  // The window the card lives in, for the click-away grab (Hyprland only).
  property var hostWindow: QsWindow.window
  property color surfaceColor: "#202020"
  property color textColor: "#f0f0f0"
  property color subtextColor: "#b0b0b0"
  property color warnColor: "#e0a030"
  property color overlayColor: "#404040"
  property color outlineColor: "#404040"
  property string fontFamily: ""
  property int fontS: 12
  property real cornerRadius: 16
  // The pet's own poke (Shell: pet.life(["touch", "poke"])).
  signal poked()

  property bool ringOpen: false
  readonly property bool open: ring.ringOpen && ring.switchOn && !ring.blocked
  // Each line names the command it runs (`friday ask --screen`, ...).
  readonly property var ringPoke: ({ id: "poke", label: "Poke", hint: "friday-ctl pet touch poke" })
  readonly property var ringItems: [
    { id: "screen", label: "What's on screen", hint: "friday ask --screen" },
    { id: "selection", label: "Summarise selection", hint: "friday ask --selection" },
    { id: "mute", label: "Quiet the pet for an hour", hint: "friday mute pet --for 1h" },
    { id: "private", label: Friday.privateMode ? "Private off" : "Private on", hint: Friday.privateMode ? "friday private off" : "friday private on" },
    { id: "panic", label: "Panic", hint: "friday panic" }
  ].concat(ring.showPoke ? [ring.ringPoke] : [])

  visible: ring.open
  width: 250
  height: ringCol.implicitHeight + 16
  radius: ring.cornerRadius
  color: ring.surfaceColor
  border.width: 1
  border.color: ring.outlineColor
  focus: true
  Accessible.role: Accessible.Dialog
  Accessible.name: "Pet actions"
  Keys.onEscapePressed: ring.ringOpen = false

  onSwitchOnChanged: if (!ring.switchOn) ring.ringOpen = false
  onBlockedChanged: if (ring.blocked) ring.ringOpen = false

  function toggle() {
    if (ring.ringOpen) { ring.ringOpen = false; return; }
    if (!ring.switchOn || ring.blocked) return;
    ring.ringOpen = true;
    ring.forceActiveFocus();
  }
  // Shut by another card taking the slot.
  function close() { ring.ringOpen = false; }
  function ringRun(id) {
    ring.ringOpen = false;
    if (id === "screen") Quickshell.execDetached(["friday", "ask", "--screen", "What is on my screen, in short?"]);
    else if (id === "selection") Quickshell.execDetached(["friday", "ask", "--selection", "Summarise this in a few sentences."]);
    else if (id === "mute") Quickshell.execDetached(["friday", "mute", "pet", "--for", "1h"]);
    else if (id === "private") Quickshell.execDetached(["friday", "private", Friday.privateMode ? "off" : "on"]);
    else if (id === "panic") Quickshell.execDetached(["friday", "panic"]);
    else if (id === "poke") ring.poked();
  }

  // A click away closes it, running nothing.
  HyprlandFocusGrab {
    windows: ring.hostWindow ? [ring.hostWindow] : []
    active: ring.open && ring.hostWindow !== null && !!Quickshell.env("HYPRLAND_INSTANCE_SIGNATURE")
    onCleared: ring.ringOpen = false
  }

  Column {
    id: ringCol
    x: 8
    y: 8
    width: parent.width - 16
    spacing: 2
    Repeater {
      model: ring.ringItems
      Rectangle {
        id: ringRow
        required property var modelData
        width: parent.width
        height: 40
        radius: 10
        color: rowMouse.containsMouse ? ring.overlayColor : "transparent"
        Accessible.role: Accessible.Button
        Accessible.name: ringRow.modelData.label + " (" + ringRow.modelData.hint + ")"
        Accessible.onPressAction: ring.ringRun(ringRow.modelData.id)
        Column {
          anchors { left: parent.left; leftMargin: 10; verticalCenter: parent.verticalCenter }
          Text {
            text: ringRow.modelData.label
            font.family: ring.fontFamily
            font.pixelSize: ring.fontS + 1
            color: ringRow.modelData.id === "panic" ? ring.warnColor : ring.textColor
          }
          Text {
            text: ringRow.modelData.hint
            font.family: "monospace"
            font.pixelSize: ring.fontS - 1
            color: ring.subtextColor
          }
        }
        MouseArea {
          id: rowMouse
          anchors.fill: parent
          hoverEnabled: true
          cursorShape: Qt.PointingHandCursor
          onClicked: ring.ringRun(ringRow.modelData.id)
        }
      }
    }
  }
}
