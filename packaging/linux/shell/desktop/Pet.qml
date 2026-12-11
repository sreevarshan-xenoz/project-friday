import QtQuick
import QtQuick.Effects
import QtQuick.Shapes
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
//
// Held approvals (switch: pet-approvals, opt-in). While FRIDAY waits for your
// OK (the file `confirm-pending`, written by `friday` when it asks), the pet
// stops and holds an envelope. A click on it opens a card: the kind of action
// (a word, never only a colour), the action exactly as FRIDAY gave it, Deny
// (the one that has focus) and Yes. Yes is greyed for 600 ms after the card
// opens, then approves only after an unbroken one-second press with a ring
// that fills; letting go, leaving the button or losing focus starts it over;
// Enter and Space never approve, and a click alone does nothing. It approves
// the exact question the card showed (a token from the file, checked again by
// `friday confirm approve`); if the file changes under the card the hold and
// the arming start over. Esc or a click away closes the card and decides
// nothing. The card offers no spoken answer and no standing permission; the
// notification, the phone and a typed yes still work as before. The card is
// not shown in private mode or after panic, and closes when the question is
// answered elsewhere or runs out. It reads the one file, watched, no polling;
// the only timer is the 600 ms arming one, running only while the card is open.
//
// Drops (switch: pet-drop, opt-in). With it off, a file dropped on the pet is
// asked about at once. With it on a drop (files, text or a web link) only
// stages: nothing is read or sent, and a small card beside the pet shows what
// it caught (file names, the first 80 characters, or a link's host and path)
// with Summarise, Explain, Ask... and Cancel (a file also What is this?).
// Only a click on one asks, through `friday ask`; the card then closes, as it
// does on Cancel, Esc or a click away. Private mode, panic and a full-screen
// window refuse a drop. No timer: the card exists only while it is open.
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
  implicitWidth: pet.cardOpen ? Math.max(size + 330, size + pet.cardGap + approvalCard.width + 16)
    : pet.stageOpen ? Math.max(size + 330, size + pet.stageGap + stageCard.width + 16) : size + 330
  implicitHeight: pet.cardOpen ? Math.max(size + 140, approvalCard.height + 16)
    : pet.stageOpen ? Math.max(size + 140, stageCard.height + 16) : size + 140
  mask: pet.away ? noInput : taking
  Region { id: noInput }
  Region {
    id: taking
    item: hit
    Region { item: bubble.visible ? bubble : hit }
    Region { item: denCard.visible ? denCard : hit }
    Region { item: privMenu.visible ? privMenu : hit }
    Region { item: approvalCard.visible ? approvalCard : hit }
    Region { item: stageCard.visible ? stageCard : hit }
  }
  exclusionMode: ExclusionMode.Ignore
  color: "transparent"
  WlrLayershell.namespace: "friday-pet"
  WlrLayershell.layer: WlrLayer.Top
  // Keys only while the approval card is open (it opens on a click, so no
  // focus is taken from what you are typing).
  WlrLayershell.keyboardFocus: pet.cardOpen || pet.stageOpen ? WlrKeyboardFocus.OnDemand : WlrKeyboardFocus.None

  Connections {
    target: Friday
    function onWorkingChanged() {
      if (pet.away || pet.priv || pet.holding) return;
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

  // Held approvals (switch: pet-approvals). `confirm-pending` holds the wait
  // folder, the action (as many lines as it has), who waits and the kind of
  // hard stop (spend, send, delete, install, or empty); `friday` empties it
  // however the question ends, so a watch on it sees every one.
  property string approvalDir: ""
  property string approvalAction: ""
  property string approvalKind: ""
  property string approvalToken: ""
  // A card whose answer was already gone when Deny was pressed (a stale file
  // from a killed ask): hidden until the file changes.
  property string dismissedDir: ""
  property bool cardOpen: false
  // How far left of the pet the card sits: the pointer is on the pet when it
  // opens, so the card starts at least 200 px from it.
  property real cardGap: 12
  readonly property bool holding: Config.petApprovals && pet.approvalDir !== "" && pet.approvalDir !== pet.dismissedDir
    && !Friday.privateMode && !Friday.panicked && !Etiquette.hidden && !pet.fullscreen
  readonly property var kindLabels: ({ spend: "Spend", send: "Send as you", delete: "Delete or overwrite", install: "Install or sudo" })
  readonly property string kindText: pet.kindLabels[pet.approvalKind] || "Asks first"
  onHoldingChanged: {
    if (holding) pet.move = "";
    else pet.cardOpen = false;
  }
  // Yes can be held only once the card has been open for 600 ms (a click that
  // carried over from opening it cannot approve), and starts over whenever the
  // question under the card changes or the card closes.
  property bool armed: false
  // A safety, not decoration: one second of real time, whatever the motion setting.
  readonly property int holdMs: 1000
  function rearm() {
    holdAnim.stop();
    yesBtn.fill = 0;
    pet.armed = false;
    armTimer.stop();
    if (pet.cardOpen && pet.holding) armTimer.start();
  }
  function rearmHold() { holdAnim.stop(); yesBtn.fill = 0; }
  onCardOpenChanged: pet.rearm()
  onApprovalTokenChanged: pet.rearm()
  onApprovalDirChanged: pet.rearm()
  onApprovalActionChanged: pet.rearm()
  onApprovalKindChanged: pet.rearm()
  Timer {
    id: armTimer
    interval: 600
    repeat: false
    onTriggered: pet.armed = true
  }
  // lines: wait folder, the action (as many lines as it has), who waits, the
  // kind of hard stop (or empty) and the token that binds an approval to this
  // exact question.
  function readApproval(txt) {
    const l = txt.split("\n");
    if (l.length && l[l.length - 1] === "") l.pop();
    if (l.length < 5 || l[0].trim() === "" || !/^[0-9a-f]{32}$/.test(l[l.length - 1].trim())) {
      pet.approvalDir = ""; pet.approvalAction = ""; pet.approvalKind = ""; pet.approvalToken = "";
      return;
    }
    pet.approvalDir = l[0].trim();
    pet.approvalToken = l[l.length - 1].trim();
    pet.approvalKind = l[l.length - 2].trim();
    pet.approvalAction = l.slice(1, l.length - 3).join("\n");
  }
  FileView {
    path: pet.stateDir + "/confirm-pending"
    watchChanges: true
    printErrors: false
    onFileChanged: reload()
    onLoaded: pet.readApproval(text())
    onLoadFailed: pet.readApproval("")
  }
  function toggleCard(px) {
    if (pet.cardOpen) { pet.cardOpen = false; return; }
    pet.cardGap = Math.max(12, 200 - px);
    pet.cardOpen = true;
    denyChip.forceActiveFocus();
  }
  // Deny is `friday confirm deny`, the same cancel as a typed "cancel".
  Process {
    id: denyCmd
    command: ["friday", "confirm", "deny"]
    onExited: code => { if (code !== 0) pet.say("that one was already answered"); }
  }
  function deny() {
    pet.dismissedDir = pet.approvalDir;
    pet.cardOpen = false;
    denyCmd.running = true;
  }
  // Yes is `friday confirm approve <token>`: the same run a typed yes gives,
  // for the exact question the card showed; it refuses (exit 3) when that
  // changed, and the envelope then holds the new one.
  Process {
    id: approveCmd
    onExited: code => {
      if (code === 3) { pet.dismissedDir = ""; pet.say("that action changed; look again"); }
      else if (code !== 0) pet.say("that one was already answered");
    }
  }
  function approve() {
    if (!pet.holding || !pet.cardOpen || !pet.armed || pet.approvalToken === "") return;
    approveCmd.command = ["friday", "confirm", "approve", pet.approvalToken];
    pet.dismissedDir = pet.approvalDir;
    pet.cardOpen = false;
    approveCmd.running = true;
  }
  // A click away closes the card, deciding nothing.
  HyprlandFocusGrab {
    windows: [pet]
    active: pet.cardOpen && pet.hmon !== null
    onCleared: pet.cardOpen = false
  }

  // Ask the life engine (a few milliseconds, no model) and show the answer.
  function life(args) {
    if (!pet.lives || pet.priv) return;
    lifeCmd.command = ["friday-ctl", "pet"].concat(args);
    lifeCmd.running = true;
  }
  function say(text) { if (pet.priv) return; pet.line = text; bubbleHide.restart(); if (!pet.egg && !pet.holding) pet.move = "happy"; }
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
    running: pet.move === "" && Theme.motion && !pet.away && !pet.priv && !pet.holding
    onTriggered: pet.move = "idle"
  }

  // The frame shown, stepped 8 times a second only while a move plays; a
  // move plays once (think loops while FRIDAY works).
  property int frame: 0
  onMoveChanged: frame = 0
  Timer {
    interval: Math.round(12500 / pet.tempo)
    repeat: true
    running: pet.move !== "" && Theme.motion && !pet.away && !pet.priv && !pet.holding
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

  // A confirmation waiting for you: the pet holds an envelope. A click on
  // the pet (or the envelope) opens the card.
  Item {
    id: envelope
    visible: pet.holding
    width: 34
    height: 24
    anchors { left: hit.left; bottom: hit.bottom; leftMargin: 4; bottomMargin: 16 }
    Accessible.role: Accessible.Button
    Accessible.name: "FRIDAY is waiting for your OK: " + pet.kindText + ". Open the card"
    Accessible.onPressAction: pet.toggleCard(0)
    Rectangle {
      anchors.fill: parent
      radius: 4
      color: Theme.surface
      border.width: 2
      border.color: Theme.warn
    }
    // The flap: two lines meeting in the middle.
    Rectangle { x: 2; y: 6; width: 18; height: 2; rotation: 28; color: Theme.warn; transformOrigin: Item.Left }
    Rectangle { x: 32; y: 6; width: 18; height: 2; rotation: 152; color: Theme.warn; transformOrigin: Item.Left }
  }

  // The card: solid, beside the pet and away from the pointer, nothing but
  // what FRIDAY will run and one way to say no.
  Rectangle {
    id: approvalCard
    visible: pet.cardOpen && pet.holding
    anchors { right: hit.left; rightMargin: pet.cardGap; bottom: hit.bottom }
    width: 380
    height: cardCol.implicitHeight + 28
    radius: Theme.round(16)
    color: Theme.surface
    border.width: 2
    border.color: Theme.warn
    Accessible.role: Accessible.Dialog
    Accessible.name: "Approval waiting: " + pet.kindText
    // Esc closes it, deciding nothing (keys arrive only while it is open).
    Keys.onEscapePressed: pet.cardOpen = false
    // Losing focus, like letting go, starts the hold over.
    Window.onActiveChanged: if (!Window.active) pet.rearmHold()
    Column {
      id: cardCol
      x: 14
      y: 14
      width: parent.width - 28
      spacing: 10
      Rectangle {
        width: kindLabel.implicitWidth + 20
        height: kindLabel.implicitHeight + 8
        radius: height / 2
        color: "transparent"
        border.width: 2
        border.color: Theme.warn
        Label {
          id: kindLabel
          anchors.centerIn: parent
          text: pet.kindText
          font.bold: true
          font.pixelSize: Theme.fontS
          color: Theme.text
        }
      }
      Label {
        text: "FRIDAY wants to run:"
        color: Theme.subtext
        font.pixelSize: Theme.fontS
      }
      // The action exactly as FRIDAY gave it; long ones scroll, and say so.
      Flickable {
        id: actionFlick
        width: parent.width
        height: Math.min(actionText.implicitHeight, 150)
        contentHeight: actionText.implicitHeight
        clip: true
        boundsBehavior: Flickable.StopAtBounds
        Label {
          id: actionText
          width: parent.width
          text: pet.approvalAction
          wrapMode: Text.WrapAnywhere
          elide: Text.ElideNone
          verticalAlignment: Text.AlignTop
          font.family: Theme.mono
          font.pixelSize: Theme.fontS
        }
      }
      Label {
        visible: actionFlick.contentHeight > actionFlick.height
        text: "More below: scroll to read all of it"
        color: Theme.warn
        font.pixelSize: Theme.fontS
      }
      Row {
        spacing: 12
        Chip {
          id: denyChip
          text: "Deny"
          focus: true
          onClicked: pet.deny()
        }
        // Yes: greyed for 600 ms, then a one-second press with a ring that
        // fills. Not a Tab stop, and no key presses it.
        Rectangle {
          id: yesBtn
          property real fill: 0
          width: yesRow.implicitWidth + 28
          height: Math.max(Theme.px(32), yesRow.implicitHeight + Theme.px(10))
          radius: Theme.round(height)
          color: Theme.raised
          opacity: pet.armed ? 1 : 0.45
          border.width: 2
          border.color: pet.armed ? Theme.warn : Theme.subtext
          Accessible.role: Accessible.Button
          Accessible.name: "Hold for one second to approve"
          Rectangle {
            x: 0
            y: 0
            width: parent.width * yesBtn.fill
            height: parent.height
            radius: parent.radius
            color: Theme.warn
            opacity: 0.35
          }
          Row {
            id: yesRow
            anchors.centerIn: parent
            spacing: 8
            Shape {
              width: 22
              height: 22
              anchors.verticalCenter: parent.verticalCenter
              preferredRendererType: Shape.CurveRenderer
              ShapePath {
                strokeColor: Theme.overlay
                strokeWidth: 3
                fillColor: "transparent"
                PathAngleArc { centerX: 11; centerY: 11; radiusX: 8; radiusY: 8; startAngle: 0; sweepAngle: 360 }
              }
              ShapePath {
                strokeColor: Theme.warn
                strokeWidth: 3
                fillColor: "transparent"
                capStyle: ShapePath.RoundCap
                PathAngleArc { centerX: 11; centerY: 11; radiusX: 8; radiusY: 8; startAngle: -90; sweepAngle: 360 * yesBtn.fill }
              }
            }
            Label {
              anchors.verticalCenter: parent.verticalCenter
              text: "Yes"
              font.bold: true
              font.pixelSize: Theme.fontS + 1
              color: Theme.text
            }
            Label {
              anchors.verticalCenter: parent.verticalCenter
              text: "hold to approve"
              font.pixelSize: Theme.fontS
              color: Theme.subtext
            }
          }
          // Only a press that starts after arming counts; it runs only while
          // the button is held, and every other way out starts it over.
          NumberAnimation {
            id: holdAnim
            target: yesBtn
            property: "fill"
            from: 0
            to: 1
            duration: pet.holdMs
            onFinished: pet.approve()
          }
          MouseArea {
            id: yesMouse
            anchors.fill: parent
            hoverEnabled: true
            cursorShape: pet.armed ? Qt.PointingHandCursor : Qt.ForbiddenCursor
            onPressed: { if (pet.armed && pet.cardOpen && pet.holding) holdAnim.restart(); }
            onReleased: pet.rearmHold()
            onCanceled: pet.rearmHold()
            onExited: pet.rearmHold()
          }
        }
      }
      Label {
        width: parent.width
        text: "Hold Yes for one second to approve. Esc closes this and decides nothing."
        wrapMode: Text.WordWrap
        elide: Text.ElideNone
        verticalAlignment: Text.AlignTop
        color: Theme.subtext
        font.pixelSize: Theme.fontS
      }
    }
  }
  // end of the approval card

  // Drops (switch: pet-drop). A drop only stages what it caught; the card
  // shows it and nothing has been read or sent. A chip click runs the ask.
  property string stageKind: ""
  property var stageFiles: []
  property int stagePick: 0
  property string stageText: ""
  property string stageUrl: ""
  // Far enough left of the pet that the pointer (on the pet at the drop) is
  // never under the card: the same rule as the approval card.
  property real stageGap: 12
  readonly property bool dropBlocked: pet.priv || Friday.privateMode || Friday.panicked || Etiquette.hidden || pet.fullscreen
  readonly property bool stageOpen: pet.stageKind !== "" && Config.petDrop && !pet.dropBlocked
  readonly property string stagePath: pet.stageFiles.length ? pet.stageFiles[pet.stagePick] : ""
  // What the card says it caught, and only that.
  readonly property string stageHead: pet.stageKind === "files" ? (pet.stageFiles.length === 1 ? "1 file" : pet.stageFiles.length + " files")
    : pet.stageKind === "text" ? "Text, " + pet.stageText.length + " characters" : "A web link"
  readonly property string stageShown: pet.stageKind === "text" ? pet.stageText.replace(/\s+/g, " ").trim().slice(0, 80) + (pet.stageText.replace(/\s+/g, " ").trim().length > 80 ? "..." : "")
    : pet.stageKind === "url" ? pet.stageUrl.replace(/^https?:\/\//, "").replace(/[?#].*$/, "") : ""
  onDropBlockedChanged: if (pet.dropBlocked) pet.unstage()
  Connections {
    target: Config
    function onPetDropChanged() { if (!Config.petDrop) pet.unstage(); }
  }
  function unstage() {
    pet.stageKind = ""; pet.stageFiles = []; pet.stageText = ""; pet.stageUrl = ""; pet.stagePick = 0;
  }
  // kind: files (value: a list of paths), text or url (value: a string); px is
  // where the pointer was on the pet. Nothing is read here.
  function stageDrop(kind, value, px) {
    if (!Config.petDrop || pet.dropBlocked || pet.holding) return false;
    // A web address, never one with a login in it.
    if (kind === "url" && (!/^https?:\/\/[^\s"]+$/.test(value) || value.replace(/^https?:\/\//, "").split(/[\/?#]/)[0].includes("@"))) { pet.say("I won't take that link"); return false; }
    pet.stagePick = 0;
    pet.stageFiles = kind === "files" ? value : [];
    pet.stageText = kind === "text" ? value : "";
    pet.stageUrl = kind === "url" ? value : "";
    pet.stageGap = Math.max(12, 200 - px);
    pet.stageKind = kind;
    cancelChip.forceActiveFocus();
    return true;
  }
  function preview(kind, value) {
    pet.stageDrop(kind, kind === "files" ? value.split("\n").filter(l => l !== "") : value, 0);
  }
  function caught(d) {
    const urls = (d.urls || []).map(String);
    const files = urls.filter(u => u.startsWith("file://")).map(u => decodeURIComponent(u.slice(7)));
    const text = d.hasText ? String(d.text).trim() : "";
    const link = urls.find(u => /^https?:\/\//.test(u)) || (/^https?:\/\/\S+$/.test(text) ? text : "");
    if (files.length) return pet.stageDrop("files", files.slice(0, 20), d.x);
    if (link !== "") return pet.stageDrop("url", link, d.x);
    if (text !== "") return pet.stageDrop("text", text.slice(0, 4000), d.x);
    return false;
  }
  // Each button is one `friday ask`: a file or link through --about, text
  // through --text (the text itself, not the clipboard). The ask box takes the
  // question for Ask...
  function stagedAsk(verb) {
    const q = { summarise: "Summarize this", explain: "Explain this simply", what: "What is this, in short?" };
    const k = pet.stageKind;
    const what = k === "text" ? ["--text", pet.stageText] : ["--about", k === "url" ? pet.stageUrl : pet.stagePath];
    const cmd = ["friday", "ask"].concat(what);
    if (verb !== "ask") cmd.push(q[verb]);
    pet.unstage();
    Quickshell.execDetached(cmd);
  }
  // The card: beside the pet, away from the pointer, nothing but what was
  // caught and what can be done with it.
  Rectangle {
    id: stageCard
    visible: pet.stageOpen
    anchors { right: hit.left; rightMargin: pet.stageGap; bottom: hit.bottom }
    width: 340
    height: stageCol.implicitHeight + 28
    radius: Theme.round(16)
    color: Theme.surface
    border.width: 2
    border.color: Theme.accent
    Accessible.role: Accessible.Dialog
    Accessible.name: "Caught: " + pet.stageHead
    Keys.onEscapePressed: pet.unstage()
    Column {
      id: stageCol
      x: 14
      y: 14
      width: parent.width - 28
      spacing: 8
      Label {
        text: "Caught: " + pet.stageHead
        font.bold: true
        font.pixelSize: Theme.fontS + 1
        color: Theme.text
      }
      Label {
        visible: pet.stageKind !== "files"
        width: parent.width
        text: pet.stageShown
        wrapMode: Text.WrapAnywhere
        elide: Text.ElideNone
        font.family: Theme.mono
        font.pixelSize: Theme.fontS
        color: Theme.text
      }
      // Files: their names; FRIDAY reads one at a time, so click the one you mean.
      Repeater {
        model: pet.stageKind === "files" ? pet.stageFiles.slice(0, 5) : []
        Label {
          id: nameRow
          required property string modelData
          required property int index
          width: stageCol.width
          text: (nameRow.index === pet.stagePick ? "> " : "  ") + nameRow.modelData.split("/").pop()
          elide: Text.ElideMiddle
          font.family: Theme.mono
          font.pixelSize: Theme.fontS
          font.bold: nameRow.index === pet.stagePick
          color: Theme.text
          Accessible.role: Accessible.Button
          Accessible.name: "Use " + nameRow.modelData.split("/").pop()
          MouseArea {
            anchors.fill: parent
            cursorShape: Qt.PointingHandCursor
            onClicked: pet.stagePick = nameRow.index
          }
        }
      }
      Label {
        visible: pet.stageKind === "files" && pet.stageFiles.length > 5
        text: "and " + (pet.stageFiles.length - 5) + " more"
        color: Theme.subtext
        font.pixelSize: Theme.fontS
      }
      Label {
        visible: pet.stageKind === "files" && pet.stageFiles.length > 1
        width: parent.width
        text: "FRIDAY reads one file at a time: the one marked >. Click a name to change it."
        wrapMode: Text.WordWrap
        elide: Text.ElideNone
        color: Theme.subtext
        font.pixelSize: Theme.fontS
      }
      Label {
        width: parent.width
        text: "Nothing has been read or sent yet."
        wrapMode: Text.WordWrap
        elide: Text.ElideNone
        color: Theme.subtext
        font.pixelSize: Theme.fontS
      }
      Flow {
        width: parent.width
        spacing: 8
        Chip { text: "Summarise"; onClicked: pet.stagedAsk("summarise") }
        Chip { visible: pet.stageKind !== "url"; text: "Explain"; onClicked: pet.stagedAsk("explain") }
        Chip { visible: pet.stageKind === "files"; text: "What is this?"; onClicked: pet.stagedAsk("what") }
        Chip { text: "Ask..."; onClicked: pet.stagedAsk("ask") }
        Chip { id: cancelChip; text: "Cancel"; focus: true; onClicked: pet.unstage() }
      }
    }
  }
  // A click away closes it, asking nothing.
  HyprlandFocusGrab {
    windows: [pet]
    active: pet.stageOpen && pet.hmon !== null
    onCleared: pet.unstage()
  }
  // Preview only (PetDropPreview.qml): shows the card as if this had been
  // dropped (files one per line). It asks nothing; the card needs a click.
  PetDropPreview { onStaged: (kind, value) => pet.preview(kind, value) }
  // end of the drop card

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
      if (pet.holding && m.button === Qt.LeftButton) { pet.toggleCard(m.x); return; }
      if (pet.egg) eggSway.start();
      if (m.button === Qt.MiddleButton) { pet.toggleDen(); return; }
      if (m.button === Qt.RightButton) pet.life(["touch", "poke"]);
      else Quickshell.execDetached(["friday", "ask"]);
    }
  }

  // A file dropped on it: ask about that file (with pet-drop on, a file, text
  // or link is only staged: see the drop card).
  DropArea {
    id: drop
    anchors.fill: hit
    keys: Config.petDrop ? ["text/uri-list", "text/plain"] : ["text/uri-list"]
    // Private mode takes nothing: it says so once and refuses the drop.
    onEntered: d => {
      if (!pet.priv && !(Config.petDrop && pet.dropBlocked)) return;
      d.accepted = false;
      if (pet.priv && !pet.refused) { pet.refused = true; pet.line = "Private mode is on: I take nothing. Private off first."; bubbleHide.restart(); }
    }
    onDropped: d => {
      if (pet.priv) return;
      if (Config.petDrop) { if (pet.caught(d)) d.acceptProposedAction(); return; }
      const u = d.urls.length ? String(d.urls[0]) : "";
      if (!u.startsWith("file://")) return;
      const path = decodeURIComponent(u.slice(7));
      Quickshell.execDetached(["friday", "ask", "@file \"" + path + "\" What is this, in short?"]);
      d.acceptProposedAction();
    }
  }
}
