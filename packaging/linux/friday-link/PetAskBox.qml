import QtQuick
import Quickshell
import Quickshell.Hyprland
import Quickshell.Io

// The pet's anchored ask (always there) and hold-to-talk (switch: pet-bubble), the same ones FRIDAY Shell's
// desktop/Pet.qml has, for the pets of FRIDAY Material and FRIDAY Pop. A plain left click on
// the pet opens a small box beside it with one text field: Enter runs `friday ask "<text>"`
// (the text is one argument, never joined into a shell line) and closes it; empty text sends
// nothing; Esc, the close button or a click away closes it and sends nothing. Pressing and holding the pet for
// about 0.4 s listens through `friday hold start` and letting go sends the words through
// `friday hold end`, like Super+Y; a small microphone shows while it listens. The microphone
// opens only for a press that is still held, with voice known to be set up (`friday voice
// status`); every other way out (the release, Esc, the pointer leaving the pet, losing focus,
// the pet hidden, private mode, panic, full screen, a held approval, the switch going off, the
// pet going away) goes through stopTalk and runs `friday hold end`, and `friday hold` itself
// stops a recording after 30 s. Without voice set up the hold only says so. The wording and
// the commands are FRIDAY Shell's (the static checks compare them).
//
// No timer of its own: the 0.4 s press is the pet's one press timer (it runs only while the
// pointer is down) and calls startTalk. The pet sets `switchOn` (FridayFeatures.petBubble: hold-to-talk only),
// `blocked`, the colours, the press it is following (`pressed`, `pressSeq`, `moved`) and fills
// the pet's square with this item; it opens the box with `toggle(px)` from a left click and
// calls `stopTalk()` when the pointer leaves, a press ends or the window loses focus. The
// link reads no desktop's Config and imports no desktop's theme, so the colours come in as
// properties.
Item {
  id: box

  property bool switchOn: false
  property bool blocked: false
  // The window the box lives in, for the click-away grab (Hyprland only).
  property var hostWindow: QsWindow.window
  // The press the pet follows: down now, which one it is (a late answer never starts a hold
  // for a later press) and whether it moved.
  property bool pressed: false
  property int pressSeq: 0
  property bool moved: false
  property color surfaceColor: "#202020"
  property color textColor: "#f0f0f0"
  property color subtextColor: "#b0b0b0"
  property color accentColor: "#d42d51"
  property color wellColor: "#303030"
  property color outlineColor: "#404040"
  property string fontFamily: ""
  property int fontS: 12
  property real cornerRadius: 16
  // The pet says why when voice is not set up.
  signal said(string line)
  // The hold began: the pet takes the keys for Esc.
  signal talkStarted()

  property bool askOpen: false
  // Far enough left of the pet that the pointer (on the pet at the click) is
  // never under the box: the same rule as the cards.
  property real gap: 12
  readonly property bool open: box.askOpen && !box.blocked
  readonly property Item card: askCard
  // Only Hyprland hands the box the keys at once (the focus grab); elsewhere a
  // click opens it with the switch on.
  readonly property bool hypr: !!Quickshell.env("HYPRLAND_INSTANCE_SIGNATURE")
  readonly property bool clickOpens: box.switchOn || box.hypr
  // True only between `friday hold start` and `friday hold end`.
  property bool talking: false
  property bool endPending: false
  property int talkSeq: 0

  onBlockedChanged: if (box.blocked) { box.stopTalk(); box.askOpen = false; }
  onSwitchOnChanged: if (!box.switchOn) box.stopTalk()
  onVisibleChanged: if (!box.visible) box.stopTalk()
  Component.onDestruction: box.stopTalk()

  function toggle(px) {
    if (box.askOpen) { box.askOpen = false; return; }
    if (box.blocked) return;
    box.gap = Math.max(12, 200 - px);
    askField.text = "";
    box.askOpen = true;
    askField.forceActiveFocus();
  }
  // Shut by another card taking the slot.
  function close() { box.askOpen = false; }
  // The text is one argument. A leading dash would be read as an option, so
  // such a text gets a space first.
  function sendAsk(t) {
    const q = t.trim();
    if (q === "" || !box.open) return;
    box.askOpen = false;
    Launch.run(["friday", "ask", q.startsWith("-") ? " " + q : q]);
  }
  // The microphone opens only for a press that is still held when voice is
  // known to be set up; every stop goes through stopTalk.
  function startTalk(seq) {
    if (!box.switchOn || box.blocked || box.talking) return;
    box.talkSeq = seq;
    voiceCmd.running = true;
  }
  function stopTalk() {
    if (!box.talking) return;
    box.talking = false;
    // After `hold start` has returned, so the end cannot overtake the start.
    if (holdStart.running) box.endPending = true;
    else Launch.run(["friday", "hold", "end", "--pet"]);
  }
  Process {
    id: voiceCmd
    command: ["friday", "voice", "status"]
    stdout: StdioCollector {
      onStreamFinished: {
        if (box.blocked || !box.switchOn) return;
        if (!/^Voice: on/.test(text)) { box.said("Voice is off: friday voice setup"); return; }
        if (!box.pressed || box.pressSeq !== box.talkSeq || box.moved) return;
        box.talking = true;
        box.talkStarted();
        holdStart.running = true;
      }
    }
  }
  // No delay of its own: the pet's 0.4 s press is the hold, and a release
  // before the recorder starts would otherwise open the ask box.
  Process {
    id: holdStart
    command: ["friday", "hold", "start", "--pet"]
    environment: ({ FRIDAY_HOLD_DELAY: "0" })
    onExited: {
      if (box.endPending) { box.endPending = false; Launch.run(["friday", "hold", "end", "--pet"]); }
    }
  }

  // The listening look: a small microphone, still.
  Item {
    id: micMark
    visible: box.talking
    width: 22
    height: 28
    anchors { horizontalCenter: parent.horizontalCenter; top: parent.top; topMargin: 6 }
    Accessible.role: Accessible.Graphic
    Accessible.name: "Listening"
    Rectangle { anchors.fill: parent; radius: 11; color: box.surfaceColor; border.width: 2; border.color: box.accentColor }
    Rectangle { x: 7; y: 4; width: 8; height: 12; radius: 4; color: box.textColor }
    Rectangle { x: 10; y: 17; width: 2; height: 4; color: box.textColor }
    Rectangle { x: 6; y: 21; width: 10; height: 2; color: box.textColor }
  }

  Rectangle {
    id: askCard
    visible: box.open
    anchors { right: parent.left; rightMargin: box.gap; bottom: parent.bottom }
    width: 320
    height: 64
    radius: box.cornerRadius
    color: box.surfaceColor
    border.width: 2
    border.color: box.accentColor
    Accessible.role: Accessible.Dialog
    Accessible.name: "Ask FRIDAY"
    Keys.onEscapePressed: box.askOpen = false
    Rectangle {
      x: 12
      y: 12
      width: parent.width - 24 - askClose.width - 4
      height: 40
      radius: height / 2
      color: box.wellColor
      border.width: askField.activeFocus ? 2 : 1
      border.color: askField.activeFocus ? box.accentColor : box.outlineColor
      TextInput {
        id: askField
        anchors.fill: parent
        anchors.leftMargin: 16
        anchors.rightMargin: 16
        verticalAlignment: TextInput.AlignVCenter
        color: box.textColor
        font.family: box.fontFamily
        font.pixelSize: box.fontS + 1
        clip: true
        Accessible.role: Accessible.EditableText
        Accessible.name: "Ask FRIDAY"
        Accessible.description: "Press Enter to ask, Escape to close"
        onAccepted: box.sendAsk(text)
        Keys.onEscapePressed: box.askOpen = false
        Text {
          anchors.fill: parent
          visible: askField.text === ""
          verticalAlignment: Text.AlignVCenter
          text: "Ask FRIDAY…"
          font.family: box.fontFamily
          font.pixelSize: box.fontS + 1
          color: box.subtextColor
        }
      }
    }
    // The way out you can see: Esc and a click away do the same.
    Item {
      id: askClose
      anchors { right: parent.right; rightMargin: 12; verticalCenter: parent.verticalCenter }
      width: 32
      height: 32
      Accessible.role: Accessible.Button
      Accessible.name: "Close"
      Accessible.onPressAction: box.askOpen = false
      Text { anchors.centerIn: parent; text: "✕"; font.family: box.fontFamily; font.pixelSize: box.fontS + 1; color: closeTap.containsMouse ? box.textColor : box.subtextColor }
      MouseArea { id: closeTap; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor; onClicked: box.askOpen = false }
    }
  }

  // A click away closes the box, sending nothing, and ends a hold. The grab is
  // also what gives the pet the keys (Esc) while it listens.
  HyprlandFocusGrab {
    windows: box.hostWindow ? [box.hostWindow] : []
    active: (box.open || box.talking) && box.hostWindow !== null && box.hypr
    onCleared: { box.askOpen = false; box.stopTalk(); }
  }
}
