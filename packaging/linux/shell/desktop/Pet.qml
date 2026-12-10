import QtQuick
import QtQuick.Effects
import Quickshell
import Quickshell.Hyprland
import Quickshell.Io
import Quickshell.Services.UPower
import Quickshell.Wayland
import qs.common
import qs.components
import qs.services

// The desktop pet (shell.json "pet": "cookie" and the others; "off" hides it;
// switch: desktop-pet). A small creature in the bottom-right corner that
// shows what FRIDAY is doing: it thinks while FRIDAY works and cheers when
// an answer is ready. A click opens the ask box; a file dropped on it is
// asked about. FRIDAY's own characters, animated once with Google Flow.
//
// With the pet-life switch on it also lives: `friday-ctl pet` keeps its mood,
// its little project (stones by the pet) and its family (the first pet is a
// random egg; a new egg comes as a gift after weeks of good care). Stroking
// it (move the pointer back and forth over it) pets it, a right click pokes
// it, and its bubbles (a few a day by mood and bond) are dismissed by a
// click. Nothing runs while it is quiet.
//
// Light by design: the window is just the pet's square; between moves it
// shows one still frame (no redraws); a move is a six-second sprite sheet
// at 8 frames a second (a breath about once a minute at rest), and only
// the sheet in use is loaded.
//
// Etiquette (switch: pet-etiquette, opt-in). While a window is full screen on
// its monitor it hides, takes no input and stops every timer (it asks
// Hyprland's workspace once, on the event, never by polling). In private mode
// it is inert: a still sleeping pose with a small lock, no drops, no asks, no
// journal writes, and a click opens a menu with only Private off and Panic.
PanelWindow {
  id: pet

  required property ShellScreen modelData
  screen: modelData

  // Each state is a sheet of 48 square 160 px frames, 8 to a row, in
  // pets/<name>/<state>.png: idle (breathe and blink), think, happy.
  readonly property int frames: 48
  readonly property int cell: 160
  readonly property int size: 112
  // The family's active pet when it has a life, else shell.json's pick.
  property string lifeSpecies: ""
  property bool egg: false
  property string line: ""
  property int stones: 0
  // The stones as shown: after a long absence they are placed one by one
  // (the return ritual) before the pet says anything.
  property int shown: 0
  // The den (middle click): a shelf of everyone, open on purpose.
  property bool denOpen: false
  property var denData: []
  // A rare sibling visit: its still pose beside the pet for a while.
  property string visitor: ""
  property var ritualSteps: []
  property string pendingLine: ""
  property string mood: "calm"
  property double hatchAt: 0
  property bool hatchHold: false
  // Its own tempo (percent of normal) and bubble patience, from the engine.
  property int tempo: 100
  property int persist: 7000
  readonly property var debut: ({ cookie: "…oh. hello.", ferro: "online.", iris: "so bright!", bolt: "ready!", kiri: "mm. hi.", nox: "…too bright." })
  readonly property bool lives: Config.featureOn("pet-life")
  // A pet you added is shown as picked, its sheets from your data folder
  // (friday shell pet add); FRIDAY's own come with the shell.
  readonly property bool custom: Config.pet !== "off" && !Config.builtInPets.includes(Config.pet)
  readonly property string species: custom ? Config.pet : (lives && lifeSpecies !== "" ? lifeSpecies : Config.pet)
  readonly property string dataDir: (Quickshell.env("XDG_DATA_HOME") || Quickshell.env("HOME") + "/.local/share") + "/friday"
  readonly property string dir: custom ? "file://" + dataDir + "/pets/" + species + "/" : Qt.resolvedUrl("../pets/" + species + "/")

  // Etiquette (pet-etiquette): full screen on this monitor hides it; private
  // mode makes it inert. Both stop its timers.
  readonly property bool etiquette: Config.petEtiquette
  readonly property HyprlandMonitor hmon: Quickshell.env("HYPRLAND_INSTANCE_SIGNATURE") ? Hyprland.monitorFor(modelData) : null
  readonly property bool fullscreen: etiquette && hmon !== null && hmon.activeWorkspace !== null && hmon.activeWorkspace.hasFullscreen
  readonly property bool away: etiquette && (fullscreen || Etiquette.hidden)
  readonly property bool priv: etiquette && Friday.privateMode
  // A frame with the eyes closed, for the pets whose sheet has one.
  readonly property var closedFrame: ({ cookie: 20, ferro: 13, bolt: 8 })
  property bool refused: false
  property bool menuOpen: false
  onAwayChanged: if (away) pet.still()
  onPrivChanged: {
    if (priv) { pet.still(); pet.line = ""; pet.denOpen = false; }
    else { pet.refused = false; pet.menuOpen = false; }
  }
  // Stop whatever is moving: a hidden or private pet draws nothing.
  function still() {
    pet.move = "";
    flinch.stop(); eggSway.stop(); ritual.stop(); bubbleHide.stop(); visitEnd.stop();
  }

  // What it plays: "think" while FRIDAY works, "happy" once when an answer
  // comes, "idle" now and then, else nothing (a still frame).
  property string move: Friday.working && !pet.away && !pet.priv ? "think" : ""
  property bool cheered: true

  // Steps aside during a screen share, a camera and do-not-disturb
  // (services/Etiquette.qml); a hidden window draws and ticks nothing.
  visible: !Etiquette.hidden && !pet.fullscreen

  anchors { bottom: true; right: true }
  margins.right: Theme.gap * 2
  margins.bottom: (Config.dock ? 24 : 0) + (Theme.barAtBottom ? Theme.barReach + Theme.gap : Theme.gap * 2)
  // Room above and left of the pet for a bubble and the stones; only the
  // pet's square (and the bubble while shown) takes the pointer.
  implicitWidth: size + 330
  implicitHeight: size + 140
  mask: pet.away ? noInput : taking
  Region { id: noInput }
  Region {
    id: taking
    item: hit
    Region { item: bubble.visible ? bubble : hit }
    Region { item: denCard.visible ? denCard : hit }
    Region { item: privMenu.visible ? privMenu : hit }
  }
  exclusionMode: ExclusionMode.Ignore
  color: "transparent"
  WlrLayershell.namespace: "friday-pet"
  WlrLayershell.layer: WlrLayer.Top

  Connections {
    target: Friday
    function onWorkingChanged() {
      if (pet.away || pet.priv) return;
      if (Friday.working) { pet.cheered = false; pet.move = "think"; }
      else if (!pet.cheered && !Friday.lastFailed) { pet.cheered = true; pet.move = "happy"; pet.life(["touch", "ask"]); }
      else pet.move = "";
    }
  }

  // Coding agents FRIDAY runs (switch: pet-agents): a run waiting for your
  // OK shows a badge and says so; a run that ends says so once. Two small
  // files the daemon keeps beside its state, watched (no polling).
  readonly property string stateDir: (Quickshell.env("XDG_STATE_HOME") || Quickshell.env("HOME") + "/.local/state") + "/friday"
  readonly property bool watchesAgents: Config.featureOn("pet-agents")
  property string waitingAgent: ""
  property bool doneSeen: false
  onWaitingAgentChanged: {
    if (pet.waitingAgent !== "" && !pet.egg && !pet.priv) { pet.line = pet.waitingAgent + " is waiting for you"; bubbleHide.restart(); }
  }
  FileView {
    path: pet.stateDir + "/agents-waiting"
    watchChanges: true
    printErrors: false
    onFileChanged: reload()
    onLoaded: pet.waitingAgent = pet.watchesAgents ? text().split("\n")[0].trim() : ""
    onLoadFailed: pet.waitingAgent = ""
  }
  FileView {
    path: pet.stateDir + "/agents-done"
    watchChanges: true
    printErrors: false
    onFileChanged: reload()
    onLoaded: {
      // The file is there from an earlier run: only a change after the shell
      // started is news.
      if (!pet.doneSeen) { pet.doneSeen = true; return; }
      const l = text().split("\n");
      if (!pet.watchesAgents || pet.egg || pet.priv || l[0].trim() === "") return;
      if (l[1] && l[1].trim() === "done") pet.say(l[0].trim() + " is done");
      else { pet.line = l[0].trim() + " stopped"; bubbleHide.restart(); }
    }
    onLoadFailed: pet.doneSeen = true
  }

  // Ask the life engine (a few milliseconds, no model) and show the answer.
  function life(args) {
    if (!pet.lives || pet.priv) return;
    lifeCmd.command = ["friday-ctl", "pet"].concat(args);
    lifeCmd.running = true;
  }
  function say(text) { if (pet.priv) return; pet.line = text; bubbleHide.restart(); if (!pet.egg) pet.move = "happy"; }
  // The ritual: from where the project was to where it is (a finished
  // project wraps to a new one), at most a dozen steps, about three seconds.
  function startRitual(l) {
    const steps = [];
    if (l.returned && !pet.egg) {
      let n = l.from_stones;
      if (l.finished > l.from_finished) { while (n < 12) steps.push(++n); n = 0; }
      while (n < l.stones) steps.push(++n);
    }
    pet.ritualSteps = steps.slice(-12);
    if (pet.ritualSteps.length === 0) { pet.shown = l.stones; return; }
    pet.shown = l.from_stones;
    ritual.interval = Math.max(120, Math.min(600, Math.round(3000 / pet.ritualSteps.length)));
    ritual.start();
  }
  function applyLife(j) {
    if (j.off || !j.active) return;
    if (j.visit && !pet.egg) { pet.visitor = j.visit; visitEnd.restart(); pet.say(j.visit + " came by."); }
    pet.lifeSpecies = j.active;
    const fam = (j.family || []).find(m => m.species === j.active);
    const wasEgg = pet.egg;
    pet.egg = !!(fam && fam.egg);
    // It hatches only while you are there. The ceremony: the egg rocks, then
    // two and a half seconds of nothing, then the pet and its first word.
    if (j.hatched && j.hatched === j.active) { pet.hatchHold = true; hatchBeat.restart(); eggSway.start(); }
    pet.hatchAt = fam ? fam.hatch_at : 0;
    // The hatching moment: the egg rocks, then the pet says its first word.
    if (wasEgg && !pet.egg && !pet.hatchHold) { pet.say(pet.debut[pet.species] || "hello."); }
    if (!j.life) return;
    pet.stones = j.life.stones;
    pet.startRitual(j.life);
    if (j.life.tempo) pet.tempo = j.life.tempo;
    if (j.life.persist_ms) pet.persist = j.life.persist_ms;
    pet.mood = j.life.mood;
    if (j.life.line) { if (ritual.running) pet.pendingLine = j.life.line; else pet.say(j.life.line); }
    else if (j.life.react === "purr" && pet.move === "") pet.move = "happy";
    if (j.life.react === "flinch") flinch.start();
    if (j.gift) { pet.line = "a gift! a new egg."; bubbleHide.restart(); }
  }
  Process {
    id: lifeCmd
    stdout: StdioCollector {
      onStreamFinished: { try { pet.applyLife(JSON.parse(text)); } catch (e) {} }
    }
  }
  // On start, then every half hour (it plays missing time forward only
  // after you were away; otherwise nothing changes).
  Timer {
    interval: 1800000
    repeat: true
    running: pet.lives && !pet.away && !pet.priv
    triggeredOnStart: true
    onTriggered: pet.life(["wake"])
  }
  Timer {
    id: ritual
    repeat: true
    onTriggered: {
      if (pet.ritualSteps.length) { pet.shown = pet.ritualSteps[0]; pet.ritualSteps = pet.ritualSteps.slice(1); }
      if (!pet.ritualSteps.length) {
        ritual.stop();
        pet.shown = pet.stones;
        if (pet.pendingLine !== "") { pet.say(pet.pendingLine); pet.pendingLine = ""; }
      }
    }
  }
  // Back after being away (ten minutes idle, then any input): ask once.
  // Event-driven: nothing runs while it is quiet.
  IdleMonitor {
    timeout: 600
    enabled: pet.lives && !pet.away && !pet.priv
    onIsIdleChanged: if (!isIdle) pet.life(["wake"])
  }
  // It notices the machine, not you or your content (switch: pet-reactions):
  // the charger plugged in (a happy hop), unplugged or the network dropped
  // (a small stir). Events only, never while another move plays, and at most
  // once in five minutes.
  property double lastReact: 0
  function react(move) {
    if (!pet.lives || !Config.featureOn("pet-reactions") || pet.egg || pet.hatchHold || pet.move !== "" || pet.away || pet.priv) return;
    const now = Date.now();
    if (now - pet.lastReact < 300000) return;
    pet.lastReact = now;
    pet.move = move;
  }
  Connections {
    target: UPower
    function onOnBatteryChanged() { pet.react(UPower.onBattery ? "idle" : "happy"); }
  }
  Connections {
    target: Network
    function onConnectedChanged() { if (!Network.connected) pet.react("idle"); }
  }
  Timer {
    id: hatchBeat
    interval: 2500
    onTriggered: { pet.hatchHold = false; pet.say(pet.debut[pet.species] || "hello."); }
  }
  Timer { id: visitEnd; interval: 45000; onTriggered: pet.visitor = "" }
  Process {
    id: denCmd
    command: ["friday-ctl", "pet", "den"]
    stdout: StdioCollector {
      onStreamFinished: { try { pet.denData = JSON.parse(text); } catch (e) {} }
    }
  }
  function toggleDen() { pet.denOpen = !pet.denOpen; if (pet.denOpen) denCmd.running = true; }
  Process {
    id: eggCmd
    stdout: StdioCollector {
      onStreamFinished: { pet.life(["wake"]); denCmd.running = true; }
    }
  }
  Process {
    id: switchCmd
    stdout: StdioCollector {
      onStreamFinished: { pet.life(["wake"]); denCmd.running = true; }
    }
  }
  Timer { id: bubbleHide; interval: pet.persist; onTriggered: pet.line = "" }
  SequentialAnimation {
    id: flinch
    NumberAnimation { target: body; property: "x"; to: -6; duration: 50 * Theme.speedScale }
    NumberAnimation { target: body; property: "x"; to: 6; duration: 50 * Theme.speedScale }
    NumberAnimation { target: body; property: "x"; to: 0; duration: 50 * Theme.speedScale }
  }

  // Now and then, when nothing else is on, it breathes and blinks.
  Timer {
    interval: 45000
    repeat: true
    running: pet.move === "" && Theme.motion && !pet.away && !pet.priv
    onTriggered: pet.move = "idle"
  }

  // The frame shown, stepped 8 times a second only while a move plays; a
  // move plays once (think loops while FRIDAY works).
  property int frame: 0
  onMoveChanged: frame = 0
  Timer {
    interval: Math.round(12500 / pet.tempo)
    repeat: true
    running: pet.move !== "" && Theme.motion && !pet.away && !pet.priv
    onTriggered: {
      if (pet.frame < pet.frames - 1) pet.frame++;
      else if (pet.move === "think") pet.frame = 0;
      else pet.move = "";
    }
  }

  // The whole sheet, moved under a clip so one frame shows: a step only
  // moves it, so nothing is decoded or redrawn between steps.
  Item {
    id: hit
    width: pet.size
    height: pet.size
    anchors { right: parent.right; bottom: parent.bottom }
  }
  Item {
    id: body
    width: pet.size
    height: pet.size
    anchors { right: parent.right; bottom: parent.bottom }
    clip: true
    visible: !pet.egg && !pet.hatchHold
    // A touch of the theme's accent over the sprite (switch: pet-tint), so
    // the pet grows up in your rice. One small texture, redrawn only when
    // the frame steps.
    layer.enabled: Config.featureOn("pet-tint")
    layer.effect: MultiEffect {
      colorization: 0.14
      colorizationColor: Theme.accent
    }
    opacity: pet.priv ? 0.55 : Friday.mode === "offline" ? 0.55 : pet.mood === "sleepy" ? 0.8 : 1
    scale: tap.pressed ? 0.94 : drop.containsDrag && !pet.priv ? 1.08 : 1
    Behavior on scale { NumberAnimation { duration: Theme.fast } }
    Image {
      source: pet.species === "off" ? "" : pet.dir + (pet.priv ? "idle" : (pet.move || "idle")) + ".png"
      width: pet.size * 8
      height: pet.size * pet.frames / 8
      sourceSize.width: pet.cell * 8
      readonly property int shown: pet.priv ? (pet.closedFrame[pet.species] || 0) : pet.frame
      x: -(shown % 8) * pet.size
      y: -Math.floor(shown / 8) * pet.size
      smooth: true
      mipmap: true
    }
  }

  // A run waiting for your OK: a small badge on the pet.
  Rectangle {
    visible: pet.waitingAgent !== "" && !pet.egg && !pet.priv
    width: 18
    height: 18
    radius: 9
    anchors { right: hit.right; top: hit.top; margins: 8 }
    color: Theme.warn
    Label {
      anchors.centerIn: parent
      text: "!"
      font.bold: true
      font.pixelSize: 12
      color: Theme.bg
    }
  }

  // Private mode: a small lock on the still, dimmed pet (drawn here, no sheet).
  Item {
    id: lock
    visible: pet.priv
    width: 18
    height: 22
    anchors { right: hit.right; bottom: hit.bottom; margins: 6 }
    Accessible.role: Accessible.Graphic
    Accessible.name: "Private mode is on"
    Rectangle {
      width: 10
      height: 12
      radius: 5
      anchors { horizontalCenter: parent.horizontalCenter; top: parent.top }
      color: "transparent"
      border.width: 2
      border.color: Theme.text
    }
    Rectangle {
      width: 18
      height: 12
      radius: 3
      anchors { horizontalCenter: parent.horizontalCenter; bottom: parent.bottom }
      color: Theme.text
    }
  }

  // Private mode: the only two things the pet does, each the CLI's own command.
  Rectangle {
    id: privMenu
    visible: pet.priv && pet.menuOpen
    anchors { right: hit.right; bottom: hit.top; bottomMargin: bubble.visible ? bubble.height + 8 : 8 }
    width: privCol.implicitWidth + 24
    height: privCol.implicitHeight + 16
    radius: Theme.round(14)
    color: Theme.surface
    Column {
      id: privCol
      anchors.centerIn: parent
      spacing: 8
      Label {
        text: "Private off"
        color: Theme.accent
        font.pixelSize: Theme.fontS
        Accessible.role: Accessible.Button
        Accessible.name: text
        MouseArea {
          anchors.fill: parent
          cursorShape: Qt.PointingHandCursor
          onClicked: { pet.menuOpen = false; Quickshell.execDetached(["friday", "private", "off"]); }
        }
      }
      Label {
        text: "Panic"
        color: Theme.warn
        font.pixelSize: Theme.fontS
        Accessible.role: Accessible.Button
        Accessible.name: text
        MouseArea {
          anchors.fill: parent
          cursorShape: Qt.PointingHandCursor
          onClicked: { pet.menuOpen = false; Quickshell.execDetached(["friday", "panic"]); }
        }
      }
    }
  }

  // An egg until it hatches: still, drawn here (no sheet to load).
  Rectangle {
    visible: pet.egg || pet.hatchHold
    width: 46
    height: 60
    anchors { horizontalCenter: hit.horizontalCenter; bottom: hit.bottom; bottomMargin: 10 }
    radius: 23
    color: Theme.accent
    opacity: 0.85
    id: eggShape
    transformOrigin: Item.Bottom
    // Warms as hatching nears (a binding, no timer).
    border.width: 2
    border.color: Qt.rgba(1, 1, 1, Math.max(0, Math.min(0.7, 1 - (pet.hatchAt - Date.now() / 1000) / 259200)))
    SequentialAnimation on rotation {
      id: eggSway
      running: false
      NumberAnimation { to: -5; duration: 90 * Theme.speedScale }
      NumberAnimation { to: 5; duration: 90 * Theme.speedScale }
      NumberAnimation { to: 0; duration: 90 * Theme.speedScale }
    }
    Rectangle { x: 12; y: 16; width: 8; height: 8; radius: 4; color: Theme.bg; opacity: 0.5 }
    Rectangle { x: 26; y: 32; width: 6; height: 6; radius: 3; color: Theme.bg; opacity: 0.5 }
  }

  // Its little project: one stone per step, a row beside it.
  Row {
    visible: pet.shown > 0 && !pet.egg
    anchors { right: hit.left; bottom: hit.bottom; bottomMargin: 6 }
    spacing: 2
    Repeater {
      model: pet.shown
      Rectangle { width: 6; height: 6; radius: 3; color: Theme.subtext; opacity: 0.6 }
    }
  }

  // The visitor, still: its idle pose, no animation.
  Item {
    visible: pet.visitor !== "" && !pet.egg
    width: 72
    height: 72
    clip: true
    anchors { right: hit.left; rightMargin: 10; bottom: hit.bottom }
    Image {
      source: pet.visitor === "" ? "" : Qt.resolvedUrl("../pets/" + pet.visitor + "/idle.png")
      width: 72 * 8
      height: 72 * pet.frames / 8
      sourceSize.width: pet.cell * 8
      smooth: true
      mipmap: true
    }
  }

  // The den: everyone on a shelf, as still poses (nothing animates while it
  // is open, nothing is loaded while it is shut). Click a hatched pet to
  // bring it out. Middle click on the pet opens and shuts it.
  Rectangle {
    id: denCard
    visible: pet.denOpen
    anchors { right: hit.right; bottom: hit.top; bottomMargin: bubble.visible ? bubble.height + 8 : 8 }
    width: denRow.implicitWidth + 24
    height: denRow.implicitHeight + 20
    radius: Theme.round(height > 100 ? 18 : height)
    color: Theme.surface
    Row {
      id: denRow
      anchors.centerIn: parent
      spacing: 10
      Repeater {
        model: pet.denData
        Column {
          id: slot
          required property var modelData
          spacing: 2
          opacity: modelData.active ? 1 : 0.85
          Item {
            width: 56
            height: 56
            clip: true
            Image {
              visible: !slot.modelData.egg
              source: Qt.resolvedUrl("../pets/" + slot.modelData.species + "/idle.png")
              width: 56 * 8
              height: 56 * pet.frames / 8
              sourceSize.width: pet.cell * 8
              smooth: true
              mipmap: true
            }
            Rectangle {
              visible: slot.modelData.egg
              width: 30
              height: 40
              radius: 15
              anchors.centerIn: parent
              color: Theme.accent
              opacity: 0.8
            }
            MouseArea {
              anchors.fill: parent
              enabled: !slot.modelData.egg && !slot.modelData.active
              cursorShape: Qt.PointingHandCursor
              onClicked: { switchCmd.command = ["friday-ctl", "pet", "switch", slot.modelData.species]; switchCmd.running = true; }
            }
          }
          Label {
            anchors.horizontalCenter: parent.horizontalCenter
            text: slot.modelData.egg ? "egg" : slot.modelData.species + (slot.modelData.active ? " •" : "")
            color: Theme.text
            font.pixelSize: Theme.fontS
          }
          Row {
            visible: slot.modelData.egg
            anchors.horizontalCenter: parent.horizontalCenter
            spacing: 6
            Label {
              text: slot.modelData.dormant ? "take out" : "later"
              color: Theme.accent
              font.pixelSize: Theme.fontS
              MouseArea {
                anchors.fill: parent
                cursorShape: Qt.PointingHandCursor
                onClicked: { eggCmd.command = ["friday-ctl", "pet", "egg", slot.modelData.dormant ? "out" : "later", slot.modelData.species]; eggCmd.running = true; }
              }
            }
            Label {
              visible: slot.modelData.can_turn
              text: "turn"
              color: Theme.accent
              font.pixelSize: Theme.fontS
              MouseArea {
                anchors.fill: parent
                cursorShape: Qt.PointingHandCursor
                onClicked: { eggCmd.command = ["friday-ctl", "pet", "egg", "turn", slot.modelData.species]; eggCmd.running = true; }
              }
            }
          }
          Label {
            anchors.horizontalCenter: parent.horizontalCenter
            visible: !slot.modelData.egg
            text: slot.modelData.stones + " stones"
            color: Theme.subtext
            font.pixelSize: Theme.fontS
          }
        }
      }
    }
  }

  // A bubble above it; a click dismisses it (it speaks less after that).
  Rectangle {
    id: bubble
    visible: pet.line !== ""
    anchors { right: hit.right; bottom: hit.top }
    width: Math.min(bubbleText.implicitWidth + 20, pet.implicitWidth)
    height: bubbleText.implicitHeight + 14
    radius: Theme.round(height)
    color: Theme.surface
    Label {
      id: bubbleText
      anchors.centerIn: parent
      text: pet.line
      color: Theme.text
      font.pixelSize: Theme.fontS
    }
    MouseArea {
      anchors.fill: parent
      onClicked: { pet.line = ""; pet.life(["touch", "shush"]); }
    }
  }

  // Stroking (pointer moved back and forth over it) pets it; a right click
  // pokes it; a left click opens the ask box.
  MouseArea {
    id: tap
    anchors.fill: hit
    hoverEnabled: true
    acceptedButtons: Qt.LeftButton | Qt.RightButton | Qt.MiddleButton
    cursorShape: Qt.PointingHandCursor
    property real lastX: -1
    property real path: 0
    property double since: 0
    property double lastPet: 0
    onPositionChanged: m => {
      if (pet.priv) return;
      const now = Date.now();
      if (now - since > 1500) { path = 0; since = now; }
      if (lastX >= 0) path += Math.abs(m.x - lastX);
      lastX = m.x;
      if (path > 260 && now - lastPet > 20000) {
        path = 0; lastPet = now;
        pet.life(["touch", "pet"]);
        if (pet.egg) eggSway.start();
      }
    }
    onExited: lastX = -1
    onClicked: m => {
      if (pet.priv) { pet.menuOpen = !pet.menuOpen; return; }
      if (pet.egg) eggSway.start();
      if (m.button === Qt.MiddleButton) { pet.toggleDen(); return; }
      if (m.button === Qt.RightButton) pet.life(["touch", "poke"]);
      else Quickshell.execDetached(["friday", "ask"]);
    }
  }

  // A file dropped on it: ask about that file.
  DropArea {
    id: drop
    anchors.fill: hit
    keys: ["text/uri-list"]
    // Private mode takes nothing: it says so once and refuses the drop.
    onEntered: d => {
      if (!pet.priv) return;
      d.accepted = false;
      if (!pet.refused) { pet.refused = true; pet.line = "Private mode is on: I take nothing. Private off first."; bubbleHide.restart(); }
    }
    onDropped: d => {
      if (pet.priv) return;
      const u = d.urls.length ? String(d.urls[0]) : "";
      if (!u.startsWith("file://")) return;
      const path = decodeURIComponent(u.slice(7));
      Quickshell.execDetached(["friday", "ask", "@file \"" + path + "\" What is this, in short?"]);
      d.acceptProposedAction();
    }
  }
}
