import QtQuick

// The pet's progress pips and result parcel (switch: pet-progress), the same ones FRIDAY
// Shell's desktop/Pet.qml draws, for the pets of FRIDAY Material and FRIDAY Pop. While a goal
// runs, three pips above the pet show the stage of the phase the daemon publishes (thinking:
// observe, attend, investigate; working: plan, simulate, execute; checking: verify, reflect,
// consolidate, learn) and nothing else: never a percentage, they move on a phase change only,
// never go back within a goal, and are gone when it ends. A goal that completes leaves a
// parcel beside the pet whose click opens the last answer (Answer.openFull, `friday answers
// --last`); it goes on a click, on your next ask, or when the pet's existing idle tick finds
// it a minute old (the pet calls `tick()`). Nothing here has a timer, a file read or a
// process: the phase comes from the link's Friday singleton (state.json, read once for the
// whole shell). The mapping, the wording and the states are FRIDAY Shell's (the static checks
// compare them).
//
// Fill the pet's square (`anchors.fill: hit`): the pips sit above it, the parcel left of it.
// The pet sets `switchOn` (FridayFeatures.petProgress), `blocked` (private mode, panic, a
// hidden, full-screen or approval-holding pet), `cardsOpen`, `hovered` (the pointer is on the
// pet: the tooltip), and the colours. The link reads no desktop's Config and imports no
// desktop's theme, so the colours come in as properties.
Item {
  id: prog

  property bool switchOn: false
  property bool blocked: false
  property bool cardsOpen: false
  property bool hovered: false
  property color surfaceColor: "#202020"
  property color textColor: "#f0f0f0"
  property color subtextColor: "#b0b0b0"
  property color accentColor: "#d42d51"
  property color overlayColor: "#404040"
  property string fontFamily: ""
  property real cornerRadius: 8
  // The parcel is the one thing here that takes the pointer: the pet puts it in an input region.
  readonly property Item parcelItem: parcelBox

  readonly property var pipStages: ({ observe: 1, attend: 1, investigate: 1, plan: 2, simulate: 2, execute: 2,
    verify: 3, reflect: 3, consolidate: 3, learn: 3 })
  readonly property var pipNames: ["", "thinking", "working", "checking"]
  readonly property string goalId: Friday.current ? String(Friday.current.id || "") : ""
  property int pipStage: 0
  property bool parcel: false
  property double parcelAt: 0
  readonly property bool progressOk: prog.switchOn && !prog.blocked
  function pipSync() {
    const n = Friday.working ? (prog.pipStages[Friday.phase] || 0) : 0;
    prog.pipStage = Friday.working ? Math.max(prog.pipStage, n) : 0;
    if (Friday.working) prog.parcel = false;
  }
  Connections {
    target: Friday
    function onPhaseChanged() { prog.pipSync(); }
    function onWorkingChanged() {
      prog.pipSync();
      // After the daemon's whole state has been read, so the outcome is this goal's.
      if (!Friday.working) Qt.callLater(prog.parcelCheck);
    }
  }
  onGoalIdChanged: { prog.pipStage = 0; prog.pipSync(); }
  onSwitchOnChanged: { prog.pipSync(); if (!prog.switchOn) prog.parcel = false; }
  function parcelCheck() {
    if (!Friday.working && prog.switchOn && !Friday.privateMode && !Friday.panicked && /^completed$/i.test(Friday.lastOutcome)) { prog.parcel = true; prog.parcelAt = Date.now(); }
  }
  function openParcel() { prog.parcel = false; Answer.openFull(); }
  // The pet's own idle tick calls this (no timer of its own).
  function tick() {
    if (prog.parcel && Date.now() - prog.parcelAt > 60000) prog.parcel = false;
  }

  Item {
    id: pips
    visible: prog.progressOk && prog.pipStage > 0
    width: 43
    height: 11
    anchors { horizontalCenter: parent.horizontalCenter; bottom: parent.top; bottomMargin: 2 }
    Accessible.role: Accessible.StaticText
    Accessible.name: "Working: " + (prog.pipNames[prog.pipStage] || "")
    Repeater {
      model: 3
      Rectangle {
        x: index * 16
        width: 11; height: 11; radius: 6
        color: index < prog.pipStage ? prog.accentColor : prog.surfaceColor
        border.width: 2
        border.color: index < prog.pipStage ? prog.accentColor : prog.subtextColor
      }
    }
  }
  Rectangle {
    visible: pips.visible && prog.hovered
    anchors { horizontalCenter: pips.horizontalCenter; bottom: pips.top; bottomMargin: 4 }
    width: pipTip.implicitWidth + 16
    height: pipTip.implicitHeight + 8
    radius: prog.cornerRadius
    color: prog.surfaceColor
    border.width: 1
    border.color: prog.overlayColor
    Text { id: pipTip; anchors.centerIn: parent; text: "Working: " + Friday.phase; color: prog.textColor; font.pixelSize: 12; font.family: prog.fontFamily }
  }
  Item {
    id: parcelBox
    z: 5
    // Not while a pet card, the den or a menu is open: it would sit on their corner.
    visible: prog.progressOk && prog.parcel && !prog.cardsOpen
    width: 26
    height: 22
    anchors { right: parent.left; bottom: parent.bottom; rightMargin: 6; bottomMargin: 16 }
    Accessible.role: Accessible.Button
    Accessible.name: "FRIDAY finished: open the answer"
    Accessible.onPressAction: prog.openParcel()
    Rectangle { anchors.fill: parent; radius: 4; color: prog.surfaceColor; border.width: 2; border.color: prog.accentColor }
    Rectangle { x: 11; y: 0; width: 4; height: 22; color: prog.accentColor }
    Rectangle { x: 0; y: 9; width: 26; height: 4; color: prog.accentColor }
    MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: prog.openParcel() }
  }
}
