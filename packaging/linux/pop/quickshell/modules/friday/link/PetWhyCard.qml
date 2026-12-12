import QtQuick
import Quickshell
import Quickshell.Hyprland
import Quickshell.Io

// The pet's failure mark and why card (switch: pet-ring), the same ones FRIDAY Shell's
// desktop/Pet.qml draws, for the pets of FRIDAY Material and FRIDAY Pop. After an ask or goal
// fails (the daemon's state.json, read by the link's Friday singleton: no poll, no timer of
// its own) the pet holds a still "!" until it is clicked; a click opens this card with the
// plain reason, which is what `friday fix-it` says (a cause and one step, never the raw model
// or provider error: output that is not FRIDAY's own "What went wrong" text is replaced by a
// fixed line), and Retry (the answer pill's Ask again) or Close. `friday fix-it` runs when the
// card opens and at no other time. A new ask clears the mark; an ask that ends well clears it;
// a cancel is not a failure; a failure from before the shell started is not news. Private
// mode, panic, a hidden or full-screen pet and a held approval hide the mark and the card.
// Esc or a click away closes the card. The wording and the logic are FRIDAY Shell's (the static
// checks compare them).
//
// The pet sets `switchOn` (FridayFeatures.petRing), `blocked`, the colours and where the card
// sits (anchors), draws the mark with PetFailMark, and opens the card with `toggle()` from a
// click on the pet. The link reads no desktop's Config and imports no desktop's theme, so the
// colours come in as properties.
Rectangle {
  id: card

  property bool switchOn: false
  property bool blocked: false
  // The window the card lives in, for the click-away grab (Hyprland only).
  property var hostWindow: QsWindow.window
  property color surfaceColor: "#202020"
  property color textColor: "#f0f0f0"
  property color subtextColor: "#b0b0b0"
  property color accentColor: "#d42d51"
  property color errorColor: "#e0436b"
  property color chipColor: "#303030"
  property color chipTextColor: "#f0f0f0"
  property string fontFamily: ""
  property int fontS: 12
  property real cornerRadius: 16

  property bool failMark: false
  property bool whyOpen: false
  property string whyText: ""
  readonly property bool markShown: card.switchOn && card.failMark && !card.blocked
  readonly property bool open: card.whyOpen && card.markShown

  visible: card.open
  width: 300
  height: whyCol.implicitHeight + 28
  radius: card.cornerRadius
  color: card.surfaceColor
  border.width: 2
  border.color: card.errorColor
  Accessible.role: Accessible.Dialog
  Accessible.name: "Why that didn't finish"
  Keys.onEscapePressed: card.whyOpen = false

  onSwitchOnChanged: if (!card.switchOn) { card.failMark = false; card.whyOpen = false; }
  onBlockedChanged: if (card.blocked) card.whyOpen = false

  // A new ask clears the mark; one that ends (even too fast for `working` to be seen) sets it
  // when it failed (not a cancel) and clears it when it did not. Told apart by when it ended
  // (state.json last_goal.completed_ms); a failure from before the shell started is not news.
  property double failSeen: -1
  Connections {
    target: Friday
    function onWorkingChanged() {
      if (Friday.working) { card.failMark = false; card.whyOpen = false; }
    }
    function onParsedChanged() {
      if (!card.switchOn || !Friday.present) return;
      const d = Friday.last ? Number(Friday.last.completed_ms || 0) : 0;
      if (card.failSeen < 0) { card.failSeen = d; return; }
      if (d === card.failSeen) return;
      card.failSeen = d;
      card.failMark = !Friday.privateMode && Friday.lastFailed && !/cancel/i.test(Friday.lastOutcome);
      if (!card.failMark) card.whyOpen = false;
    }
    function onPrivateModeChanged() { if (Friday.privateMode) { card.failMark = false; card.whyOpen = false; } }
  }

  // The plain reason is what `friday fix-it` says (a cause and one step, never the raw
  // error), read when the card opens.
  Process {
    id: whyCmd
    command: ["friday", "fix-it"]
    stdout: StdioCollector {
      onStreamFinished: {
        const t = text.trim();
        card.whyText = t.startsWith("What went wrong") ? t : "That didn't finish, and there is nothing more to say about why. Try again.";
      }
    }
  }
  function toggle() {
    if (card.whyOpen) { card.whyOpen = false; return; }
    if (!card.markShown) return;
    card.whyText = "";
    card.whyOpen = true;
    if (!whyCmd.running) whyCmd.running = true;
    whyClose.forceActiveFocus();
  }
  // Shut by another card taking the slot: the mark stays.
  function close() { card.whyOpen = false; }
  function whyClosed() { card.whyOpen = false; card.failMark = false; }
  // Retry is the answer pill's Ask again (the same ask, the same way); with no answer
  // remembered it asks the last question plainly.
  function whyRetry() {
    card.whyClosed();
    if (Answer.goal !== "") Answer.askAgain();
    else if (Friday.lastGoal !== "") Friday.ask(Friday.lastGoal);
  }

  // A click away closes it, asking nothing.
  HyprlandFocusGrab {
    windows: card.hostWindow ? [card.hostWindow] : []
    active: card.open && card.hostWindow !== null && !!Quickshell.env("HYPRLAND_INSTANCE_SIGNATURE")
    onCleared: card.whyOpen = false
  }

  component WhyChip: Rectangle {
    id: chip
    property string label: ""
    property bool primary: false
    signal clicked()
    implicitWidth: chipLabel.implicitWidth + 28
    implicitHeight: chipLabel.implicitHeight + 14
    radius: height / 2
    color: chip.activeFocus || chipMouse.containsMouse || chip.primary ? card.accentColor : card.chipColor
    activeFocusOnTab: true
    Accessible.role: Accessible.Button
    Accessible.name: chip.label
    Accessible.onPressAction: chip.clicked()
    Keys.onReturnPressed: chip.clicked()
    Keys.onEnterPressed: chip.clicked()
    Text {
      id: chipLabel
      anchors.centerIn: parent
      text: chip.label
      font.family: card.fontFamily
      font.pixelSize: card.fontS
      font.bold: true
      color: chip.activeFocus || chipMouse.containsMouse || chip.primary ? card.surfaceColor : card.chipTextColor
    }
    MouseArea {
      id: chipMouse
      anchors.fill: parent
      hoverEnabled: true
      cursorShape: Qt.PointingHandCursor
      onClicked: chip.clicked()
    }
  }

  Column {
    id: whyCol
    x: 14
    y: 14
    width: parent.width - 28
    spacing: 10
    Text {
      text: "That didn't finish"
      font.family: card.fontFamily
      font.bold: true
      font.pixelSize: card.fontS + 1
      color: card.textColor
    }
    Text {
      width: parent.width
      text: card.whyText !== "" ? card.whyText : "Looking…"
      wrapMode: Text.WordWrap
      elide: Text.ElideNone
      verticalAlignment: Text.AlignTop
      maximumLineCount: 8
      color: card.textColor
      font.family: card.fontFamily
      font.pixelSize: card.fontS
    }
    Row {
      spacing: 12
      WhyChip { label: "Retry"; primary: true; onClicked: card.whyRetry() }
      WhyChip { id: whyClose; label: "Close"; focus: true; onClicked: card.whyClosed() }
    }
  }
}
