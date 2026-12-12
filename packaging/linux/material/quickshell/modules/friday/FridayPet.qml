import QtQuick
import Quickshell
import Quickshell.Io
import Quickshell.Services.UPower
import Quickshell.Wayland
import qs
import qs.services
import qs.modules.common
import qs.modules.common.widgets
import qs.modules.friday.link

// The desktop pet in FRIDAY Material: FRIDAY Shell's desktop/Pet.qml with Material's
// colours (FridayTheme) and the same behaviour, switches and sprite sheets (shell.json
// "pet": "cookie" and the others; "off" hides it; switch: desktop-pet; the pet-life,
// pet-agents, pet-reactions, pet-tint switches work as there). Loaded by FridayHost only
// while it is on, so it costs nothing otherwise. A small creature in the bottom-right corner that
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
// Light by design: it has no window of its own. It is an Item drawn inside a window
// that is always there anyway (FridayPetWindow.qml's own small one only as a fallback,
// see ScreenCorners.qml: Material's one click-through corner window hosts it), and
// the host's input region lets only the pet's square (and its bubble and den, while
// shown) take the pointer. Between moves it shows one still 160 px frame (a clipped
// load: the sheet is not kept); a move is a six-second sprite sheet at 8 frames a
// second (a breath about once a minute at rest) that is loaded for the move and
// let go after it. While it is hidden (a screen share, do-not-disturb, a fullscreen
// window) or the screen has been idle for two minutes, its timers stop and nothing
// is loaded.
// Drops (switch: pet-drop, opt-in), as in FRIDAY Shell's pet. With it off, a file dropped on
// the pet is asked about at once. With it on a drop (files, text or a web link) only stages:
// nothing is read or sent, and the link's PetDropCard (the card, the same wording and the
// same `friday ask` calls as FRIDAY Shell's) shows what it caught and waits for a click.
// Private mode, panic and a pet that steps aside refuse a drop. Private mode (with
// pet-etiquette on, as there) shows a still, dimmed pose with its eyes closed and a small
// lock: no moves, no bubbles, no life events, no asks.
// Approvals (switch: pet-approvals, opt-in), as in FRIDAY Shell's pet. While FRIDAY waits for your OK
// on a hard stop (spending money, sending as you, deleting or overwriting, installing or sudo) the pet
// stops and holds an envelope; a click on it opens the link's PetApprovalCard (the card, the same
// wording and the same two commands as FRIDAY Shell's): the action as FRIDAY gave it, Deny, and Yes,
// which approves only after a one-second unbroken press with a ring that fills (a click, Enter or Space
// never approves). It watches the one file `confirm-pending` (no polling). Private mode, panic and a
// pet that steps aside hide it. FRIDAY's own notification card for the same question (Run, Cancel) is
// the first thing you see; the envelope is only a second way in, and answering in either one empties the
// file, so the other goes. The notification is not changed.
// Private menu (private mode with pet-etiquette on, as in FRIDAY Shell's pet): a click on the inert pet opens
// the link's PetPrivateMenu, two lines, Private off (`friday private off`) and Panic (`friday panic`); nothing runs
// until a line is clicked. It is not shown after panic or while the pet steps aside.
// Progress (switch: pet-progress, opt-in), as in FRIDAY Shell's pet: while a goal runs, the link's PetProgress shows
// three pips above the pet for the daemon's published phase (thinking, working, checking) and, when a goal
// completes, a parcel whose click opens the last answer. No timer of its own (the idle tick ends an old parcel);
// private mode, panic, a pet that steps aside and a held approval hide both.
// A failure's why and a right-click ring (switch: pet-ring, opt-in), as in FRIDAY Shell's pet. After an ask or goal fails
// (state.json, through the link's Friday singleton: no poll, no timer) the pet holds a still "!" until clicked; a click
// opens the link's PetWhyCard (the plain reason, what `friday fix-it` says, never the raw error, with Retry and Close).
// A right click opens the link's PetRingCard, one line per existing command (What's on screen, Summarise selection, Quiet
// the pet for an hour, Private on or off, Panic, Poke), each run only by a click on its line (opening it runs nothing).
// A new ask or a good answer clears the mark; a cancel is not a failure. Private mode (its own menu stays), panic, a pet
// that steps aside and a held approval show neither; with the switch off a right click pokes as before. One card at a time.
// An anchored ask and hold-to-talk (switch: pet-bubble, opt-in), as in FRIDAY Shell's pet. A plain left click opens the link's
// PetAskBox, a small box beside the pet with one text field: Enter runs `friday ask "<text>"` (one argument), Esc or a click
// away closes it and sends nothing. Pressing and holding the pet for about 0.4 s (the pet's one press timer, which exists
// only while the pointer is down) listens through `friday hold start`; letting go sends the words through `friday hold end`.
// Every other way out (Esc, the pointer leaving, losing focus, hiding, private mode, panic, full screen, a held approval, the
// switch going off, the pet going away) also runs `friday hold end`, and `friday hold` stops a recording after 30 s. Without
// voice set up the hold only says so. With the switch on the ring has a Poke line and the long press talks; with it off, with
// pet-ring on, a press of about 0.6 s pokes (as in Shell) and the ring has no Poke line. Nothing shows or listens in private
// mode, after panic, while the pet steps aside or while an approval is held; with the switch off nothing changes.
Item {
  id: pet

  // Set by the host: the screen's name (for a bottom bar's height), whether a
  // fullscreen window is up there, and how far in from the window's right and bottom
  // edge the pet sits (the host's window is the whole screen, or only the pet's box).
  property string screenName: ""
  property bool fullscreen: false
  property real insetRight: 0
  property real insetBottom: 0
  // Where the pet should sit: the gap and a bottom bar's height are left clear.
  readonly property real marginRight: Appearance.sizes.hyprlandGapsOut + 8
  readonly property real marginBottom: Appearance.sizes.hyprlandGapsOut + 8 + pet.bottomBar
  // Room above and left of the pet for a bubble and the stones.
  // (The drop card, while it is open, needs more room beside the pet than a bubble.)
  readonly property real boxWidth: approvalCard.open ? Math.max(size + 330, size + approvalCard.gap + approvalCard.width + 16)
    : dropCard.open ? Math.max(size + 330, size + dropCard.gap + dropCard.width + 16)
    : askBox.open ? Math.max(size + 330, size + askBox.gap + askBox.card.width + 16) : size + 330
  readonly property real boxHeight: approvalCard.open ? Math.max(size + 140, approvalCard.height + 16)
    : dropCard.open ? Math.max(size + 140, dropCard.height + 16)
    : whyCard.open ? Math.max(size + 140, whyCard.height + 16)
    : ringCard.open ? Math.max(size + 140, ringCard.height + 16) : size + 140
  // A card (drop, approval, why or ring) or the ask box is open: the pet's window takes keys (Esc, typing) only then.
  readonly property bool cardOpen: dropCard.open || approvalCard.open || whyCard.open || ringCard.open || askBox.open
  // What takes the pointer: the pet's square, its bubble and its den while they show.
  readonly property var maskHit: pet.present ? hit : null
  readonly property var maskBubble: pet.present ? (bubble.visible ? bubble : hit) : null
  // (The why card and the ring join them: they close each other and the den, and show neither in private mode.)
  // The den, the drop card, the approval card, the private menu and the result parcel never show together (one
  // opens the other shut, the drop card is refused while a question waits, the menu is private mode only and
  // the parcel is hidden in private mode and while a card or the den is open), so the den's slot carries them
  // all and the hosts' input regions need no new line.
  readonly property var maskDen: pet.present ? (denCard.visible ? denCard : dropCard.visible ? dropCard : approvalCard.visible ? approvalCard : whyCard.visible ? whyCard : ringCard.visible ? ringCard : askBox.card.visible ? askBox.card : privMenu.visible ? privMenu : progress.parcelItem.visible ? progress.parcelItem : hit) : null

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
  readonly property bool lives: FridayFeatures.on("pet-life")
  // A pet you added is shown as picked, its sheets from your data folder
  // (friday shell pet add); FRIDAY's own come with the shell.
  readonly property bool custom: FridayPetPick.pet !== "off" && !FridayPetPick.builtIn.includes(FridayPetPick.pet)
  readonly property string species: custom ? FridayPetPick.pet : (lives && lifeSpecies !== "" ? lifeSpecies : FridayPetPick.pet)
  readonly property string dir: custom ? "file://" + FridayPetPick.dataDir + "/pets/" + species + "/" : FridayPetPick.builtInDir + species + "/"

  // What it plays: "think" while FRIDAY works, "happy" once when an answer
  // comes, "idle" now and then, else nothing (a still frame).
  property string move: Friday.working ? "think" : ""
  property bool cheered: true

  // Steps aside during a screen share, a camera, do-not-disturb and `friday quiet`
  // (the link's Etiquette: the first of FRIDAY's extras in this look that it holds
  // back) and while a fullscreen window is up. Hidden, it draws and ticks nothing.
  readonly property bool present: !Etiquette.hidden && !pet.fullscreen
  visible: pet.present
  // Private mode (pet-etiquette on, as in FRIDAY Shell): a still, dimmed pose with its eyes
  // closed (the sheet's closed frame where it has one) and a small lock. It stops every move
  // and timer (they run only while calm), says nothing, writes no life event, asks nothing.
  readonly property bool priv: FridayFeatures.petEtiquette && Friday.privateMode
  readonly property var closedFrame: ({ cookie: 20, ferro: 13, bolt: 8 })
  readonly property int stillFrame: pet.priv ? (pet.closedFrame[pet.species] || 0) : 0
  property bool refused: false
  onPrivChanged: {
    if (pet.priv) { pet.move = ""; pet.line = ""; pet.denOpen = false; flinch.stop(); eggSway.stop(); ritual.stop(); bubbleHide.stop(); visitEnd.stop(); }
    else pet.refused = false;
  }
  // What a drop is refused for (the same list as FRIDAY Shell's).
  readonly property bool dropBlocked: pet.priv || Friday.privateMode || Friday.panicked || Etiquette.hidden || pet.fullscreen
  // Two minutes without input (a screen left alone, locked or off): it stops moving.
  // Idle inhibitors (a video playing) count as input.
  readonly property bool calm: pet.present && !pet.priv && !approvalCard.holding && !stillMonitor.isIdle
  IdleMonitor {
    id: stillMonitor
    timeout: 120
    enabled: pet.present
  }
  // A move that could not play (hidden or idle) is dropped, except FRIDAY thinking.
  onCalmChanged: if (!pet.calm && pet.move !== "think") pet.move = ""

  // A bottom bar's height is left clear; a side or top bar does not touch the corner.
  readonly property real bottomBar: (Config.options.bar.bottom ?? false) && !(Config.options.bar.vertical ?? false) && GlobalStates.barOpen
    ? GlobalStates.horizontalBarVisibleHeightFor(pet.screenName) : 0
  implicitWidth: boxWidth
  implicitHeight: boxHeight

  Connections {
    target: Friday
    function onWorkingChanged() {
      if (Friday.working) { pet.cheered = false; pet.move = "think"; }
      else if (!pet.cheered && !Friday.lastFailed) { pet.cheered = true; pet.move = "happy"; pet.life(["touch", "ask"]); }
      else pet.move = "";
    }
  }

  // Coding agents FRIDAY runs (switch: pet-agents): a run waiting for your
  // OK shows a badge and says so; a run that ends says so once. Two small
  // files the daemon keeps beside its state, watched (no polling).
  readonly property string stateDir: (Quickshell.env("XDG_STATE_HOME") || Quickshell.env("HOME") + "/.local/state") + "/friday"
  readonly property bool watchesAgents: FridayFeatures.on("pet-agents")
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
    if (j.off || !j.active || pet.priv) return;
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
    running: pet.lives && !pet.priv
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
    enabled: pet.lives && !pet.priv
    onIsIdleChanged: if (!isIdle) pet.life(["wake"])
  }
  // It notices the machine, not you or your content (switch: pet-reactions):
  // the charger plugged in (a happy hop), unplugged or the network dropped
  // (a small stir). Events only, never while another move plays, and at most
  // once in five minutes.
  property double lastReact: 0
  function react(move) {
    if (!pet.lives || !FridayFeatures.on("pet-reactions") || pet.egg || pet.hatchHold || pet.move !== "") return;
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
    function onWifiChanged() { if (!Network.wifi && !Network.ethernet) pet.react("idle"); }
    function onEthernetChanged() { if (!Network.wifi && !Network.ethernet) pet.react("idle"); }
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
  function toggleDen() { if (pet.priv || approvalCard.open) return; dropCard.unstage(); ringCard.close(); whyCard.close(); askBox.close(); pet.denOpen = !pet.denOpen; if (pet.denOpen) denCmd.running = true; }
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
    NumberAnimation { target: body; property: "x"; to: -6; duration: 50 * FridayTheme.speedScale }
    NumberAnimation { target: body; property: "x"; to: 6; duration: 50 * FridayTheme.speedScale }
    NumberAnimation { target: body; property: "x"; to: 0; duration: 50 * FridayTheme.speedScale }
  }

  // Now and then, when nothing else is on, it breathes and blinks.
  Timer {
    interval: 45000
    repeat: true
    running: pet.move === "" && FridayTheme.motion && pet.calm
    onTriggered: { progress.tick(); pet.move = "idle"; }
  }

  // The frame shown, stepped 8 times a second only while a move plays; a
  // move plays once (think loops while FRIDAY works).
  property int frame: 0
  onMoveChanged: frame = 0
  Timer {
    interval: Math.round(12500 / pet.tempo)
    repeat: true
    running: pet.move !== "" && FridayTheme.motion && pet.calm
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
    anchors { right: parent.right; bottom: parent.bottom; rightMargin: pet.insetRight; bottomMargin: pet.insetBottom }
  }
  Item {
    id: body
    width: pet.size
    height: pet.size
    anchors { right: hit.right; bottom: hit.bottom }
    clip: true
    visible: !pet.egg && !pet.hatchHold
    // A touch of the theme's accent over the sprite (switch: pet-tint), so
    // the pet grows up in your rice. One small texture, redrawn only when
    // the frame steps.
    layer.enabled: FridayFeatures.on("pet-tint")
    layer.effect: ShaderEffect {
      fragmentShader: Qt.resolvedUrl("shaders/petTint.frag.qsb")
      property color tint: FridayTheme.accent
      property real amount: 0.14
    }
    opacity: pet.priv ? 0.55 : askBox.talking ? 0.6 : Friday.mode === "offline" ? 0.55 : pet.mood === "sleepy" ? 0.8 : 1
    scale: tap.pressed ? 0.94 : drop.containsDrag && !pet.priv ? 1.08 : 1
    Behavior on scale { NumberAnimation { duration: FridayTheme.fast } }
    // At rest: only the first idle frame, loaded as a 160 px clip of the sheet (the
    // texture is one frame, not the sheet). During a move (and not hidden or idle): the
    // whole sheet for that move, scaled once to the size it is shown at (not kept after).
    readonly property bool sheetOn: pet.move !== "" && pet.calm && pet.species !== "off" && !pet.egg && !pet.hatchHold
    Image {
      visible: !body.sheetOn
      source: pet.species === "off" || pet.egg || pet.hatchHold || !pet.present ? "" : pet.dir + "idle.png"
      sourceClipRect: Qt.rect((pet.stillFrame % 8) * pet.cell, Math.floor(pet.stillFrame / 8) * pet.cell, pet.cell, pet.cell)
      width: pet.size
      height: pet.size
      smooth: true
      mipmap: true
    }
    Image {
      visible: body.sheetOn
      source: body.sheetOn ? pet.dir + pet.move + ".png" : ""
      cache: false
      width: pet.size * 8
      height: pet.size * pet.frames / 8
      sourceSize.width: Math.min(pet.cell * 8, Math.ceil(pet.size * 8 * Screen.devicePixelRatio))
      x: -(pet.frame % 8) * pet.size
      y: -Math.floor(pet.frame / 8) * pet.size
      smooth: true
    }
  }

  // A run waiting for your OK: a small badge on the pet.
  Rectangle {
    visible: pet.waitingAgent !== "" && !pet.egg && !pet.priv
    width: 18
    height: 18
    radius: 9
    anchors { right: hit.right; top: hit.top; margins: 8 }
    color: FridayTheme.warn
    StyledText {
      anchors.centerIn: parent
      text: "!"
      font.bold: true
      font.pixelSize: 12
      color: FridayTheme.bg
    }
  }

  // A question waits for your OK (pet-approvals): the pet holds an envelope; a click opens the card.
  PetEnvelope {
    card: approvalCard
    surfaceColor: FridayTheme.surface
    warnColor: FridayTheme.warn
    anchors { left: hit.left; bottom: hit.bottom; leftMargin: 4; bottomMargin: 16 }
  }

  // An ask or goal failed (pet-ring): the pet holds a still "!"; a click opens the why card.
  PetFailMark {
    card: whyCard
    errorColor: FridayTheme.error
    glyphColor: FridayTheme.bg
    fontFamily: FridayTheme.sans
    anchors { left: hit.left; top: hit.top; margins: 8 }
  }

  // Private mode: a small lock on the still, dimmed pet (drawn here, no sheet).
  Item {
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
      border.color: FridayTheme.text
    }
    Rectangle {
      width: 18
      height: 12
      radius: 3
      anchors { horizontalCenter: parent.horizontalCenter; bottom: parent.bottom }
      color: FridayTheme.text
    }
  }

  // Private mode: the only two things the pet does, each the CLI's own command; a click on the pet opens
  // them. The menu is the link's; panic and a hidden pet close it.
  PetPrivateMenu {
    id: privMenu
    active: pet.priv && !Friday.panicked && pet.present
    surfaceColor: FridayTheme.surface
    accentColor: FridayTheme.accent
    warnColor: FridayTheme.warn
    fontFamily: FridayTheme.sans
    fontS: FridayTheme.fontS
    cornerRadius: FridayTheme.radius
    anchors { right: hit.right; bottom: hit.top; bottomMargin: bubble.visible ? bubble.height + 8 : 8 }
  }

  // Progress (switch: pet-progress). The pips above the pet and the parcel left of it are the link's; the
  // pet hands over the switch, where the pointer is, and when they must stay hidden.
  PetProgress {
    id: progress
    anchors.fill: hit
    switchOn: FridayFeatures.petProgress
    blocked: pet.dropBlocked || approvalCard.holding
    cardsOpen: pet.denOpen || dropCard.open || whyCard.open || ringCard.open || askBox.open
    hovered: tap.containsMouse
    surfaceColor: FridayTheme.surface
    textColor: FridayTheme.text
    subtextColor: FridayTheme.subtext
    accentColor: FridayTheme.accent
    overlayColor: FridayTheme.overlay
    fontFamily: FridayTheme.sans
    cornerRadius: FridayTheme.radiusS
  }

  // An egg until it hatches: still, drawn here (no sheet to load).
  Rectangle {
    visible: pet.egg || pet.hatchHold
    width: 46
    height: 60
    anchors { horizontalCenter: hit.horizontalCenter; bottom: hit.bottom; bottomMargin: 10 }
    radius: 23
    color: FridayTheme.accent
    opacity: 0.85
    id: eggShape
    transformOrigin: Item.Bottom
    // Warms as hatching nears (a binding, no timer).
    border.width: 2
    border.color: Qt.rgba(1, 1, 1, Math.max(0, Math.min(0.7, 1 - (pet.hatchAt - Date.now() / 1000) / 259200)))
    SequentialAnimation on rotation {
      id: eggSway
      running: false
      NumberAnimation { to: -5; duration: 90 * FridayTheme.speedScale }
      NumberAnimation { to: 5; duration: 90 * FridayTheme.speedScale }
      NumberAnimation { to: 0; duration: 90 * FridayTheme.speedScale }
    }
    Rectangle { x: 12; y: 16; width: 8; height: 8; radius: 4; color: FridayTheme.bg; opacity: 0.5 }
    Rectangle { x: 26; y: 32; width: 6; height: 6; radius: 3; color: FridayTheme.bg; opacity: 0.5 }
  }

  // Its little project: one stone per step, a row beside it.
  Row {
    visible: pet.shown > 0 && !pet.egg
    anchors { right: hit.left; bottom: hit.bottom; bottomMargin: 6 }
    spacing: 2
    Repeater {
      model: pet.shown
      Rectangle { width: 6; height: 6; radius: 3; color: FridayTheme.subtext; opacity: 0.6 }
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
      source: pet.visitor === "" ? "" : FridayPetPick.builtInDir + pet.visitor + "/idle.png"
      sourceClipRect: Qt.rect(0, 0, pet.cell, pet.cell)
      width: 72
      height: 72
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
    radius: FridayTheme.round(height > 100 ? 18 : height)
    color: FridayTheme.surface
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
              source: FridayPetPick.builtInDir + slot.modelData.species + "/idle.png"
              sourceClipRect: Qt.rect(0, 0, pet.cell, pet.cell)
              width: 56
              height: 56
              smooth: true
              mipmap: true
            }
            Rectangle {
              visible: slot.modelData.egg
              width: 30
              height: 40
              radius: 15
              anchors.centerIn: parent
              color: FridayTheme.accent
              opacity: 0.8
            }
            MouseArea {
              anchors.fill: parent
              enabled: !slot.modelData.egg && !slot.modelData.active
              cursorShape: Qt.PointingHandCursor
              onClicked: { switchCmd.command = ["friday-ctl", "pet", "switch", slot.modelData.species]; switchCmd.running = true; }
            }
          }
          StyledText {
            anchors.horizontalCenter: parent.horizontalCenter
            text: slot.modelData.egg ? "egg" : slot.modelData.species + (slot.modelData.active ? " •" : "")
            color: FridayTheme.text
            font.pixelSize: FridayTheme.fontS
          }
          Row {
            visible: slot.modelData.egg
            anchors.horizontalCenter: parent.horizontalCenter
            spacing: 6
            StyledText {
              text: slot.modelData.dormant ? "take out" : "later"
              color: FridayTheme.accent
              font.pixelSize: FridayTheme.fontS
              MouseArea {
                anchors.fill: parent
                cursorShape: Qt.PointingHandCursor
                onClicked: { eggCmd.command = ["friday-ctl", "pet", "egg", slot.modelData.dormant ? "out" : "later", slot.modelData.species]; eggCmd.running = true; }
              }
            }
            StyledText {
              visible: slot.modelData.can_turn
              text: "turn"
              color: FridayTheme.accent
              font.pixelSize: FridayTheme.fontS
              MouseArea {
                anchors.fill: parent
                cursorShape: Qt.PointingHandCursor
                onClicked: { eggCmd.command = ["friday-ctl", "pet", "egg", "turn", slot.modelData.species]; eggCmd.running = true; }
              }
            }
          }
          StyledText {
            anchors.horizontalCenter: parent.horizontalCenter
            visible: !slot.modelData.egg
            text: slot.modelData.stones + " stones"
            color: FridayTheme.subtext
            font.pixelSize: FridayTheme.fontS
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
    width: Math.min(bubbleText.implicitWidth + 20, pet.boxWidth)
    height: bubbleText.implicitHeight + 14
    radius: FridayTheme.round(height)
    color: FridayTheme.surface
    StyledText {
      id: bubbleText
      anchors.centerIn: parent
      text: pet.line
      color: FridayTheme.text
      font.pixelSize: FridayTheme.fontS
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
    // pet-bubble and pet-ring: where a press began, whether it moved, and whether it was
    // already a long press (a hold or a poke), so its release opens and asks nothing.
    property real pressX: 0
    property real pressY: 0
    property bool moved: false
    property bool longDone: false
    // Which press it is, so a late answer never starts a hold for a later one.
    property int pressSeq: 0
    onPressed: m => { pressX = m.x; pressY = m.y; moved = false; longDone = false; pressSeq++; }
    onReleased: askBox.stopTalk()
    onCanceled: askBox.stopTalk()
    Keys.onEscapePressed: askBox.stopTalk()
    Window.onActiveChanged: if (!Window.active) askBox.stopTalk()
    onPositionChanged: m => {
      if (pressed && Math.abs(m.x - pressX) + Math.abs(m.y - pressY) > 8) moved = true;
      // A held press that is dragged off the pet ends the hold (no exit event comes while a button is down).
      if (pressed && (m.x < 0 || m.y < 0 || m.x > width || m.y > height)) askBox.stopTalk();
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
    onExited: { lastX = -1; askBox.stopTalk(); }
    onClicked: m => {
      if (pet.priv) { privMenu.toggle(); return; }
      // A question waits: a left click opens its card (nothing is approved by a click).
      if (approvalCard.holding && m.button === Qt.LeftButton) { approvalCard.toggle(m.x); return; }
      // The release of a long press (a hold or a poke) asks and opens nothing.
      if (tap.longDone) { tap.longDone = false; return; }
      // A failure's mark: a left click opens its card (pet-ring).
      if (whyCard.markShown && m.button === Qt.LeftButton) { whyCard.toggle(); return; }
      if (pet.egg) eggSway.start();
      if (m.button === Qt.MiddleButton) { pet.toggleDen(); return; }
      // A right click opens the ring with pet-ring on, else pokes as before.
      if (m.button === Qt.RightButton) { if (ringCard.switchOn) ringCard.toggle(); else pet.life(["touch", "poke"]); }
      // With pet-bubble on a left click opens the ask box (and does nothing while it is blocked); else the usual ask.
      else if (askBox.switchOn) { if (!askBox.blocked) askBox.toggle(m.x); }
      else Quickshell.execDetached(["friday", "ask"]);
    }
  }

  // The long press (pet-bubble, pet-ring): pressed on the pet without moving. With pet-bubble it listens after about
  // 0.4 s; without it, with pet-ring, it pokes after about 0.6 s (the ring has no Poke line then). It exists only
  // while the pointer is down and still, and nothing starts in private mode, after panic, while the pet steps aside
  // or while an approval is held.
  Timer {
    id: pressTimer
    interval: askBox.switchOn ? 400 : 600
    repeat: false
    running: (askBox.switchOn ? !askBox.blocked : ringCard.switchOn) && tap.pressed && tap.pressedButtons === Qt.LeftButton && !tap.moved && !pet.dropBlocked && !approvalCard.holding
    onTriggered: {
      tap.longDone = true;
      if (askBox.switchOn) askBox.startTalk(tap.pressSeq);
      else pet.life(["touch", "poke"]);
    }
  }

  // A file dropped on it: with pet-drop on, a file, text or link is only staged (see the
  // drop card); with it off, the file is asked about at once, as before. Private mode, panic
  // and a pet that steps aside refuse it.
  DropArea {
    id: drop
    anchors.fill: hit
    keys: FridayFeatures.petDrop ? ["text/uri-list", "text/plain"] : ["text/uri-list"]
    // Private mode takes nothing: it says so once and refuses the drop.
    onEntered: d => {
      if (!pet.dropBlocked) return;
      d.accepted = false;
      if (pet.priv && !pet.refused) { pet.refused = true; pet.line = "Private mode is on: I take nothing. Private off first."; bubbleHide.restart(); }
    }
    onDropped: d => {
      if (pet.dropBlocked) return;
      if (FridayFeatures.petDrop) { if (dropCard.caught(d)) d.acceptProposedAction(); return; }
      const u = d.urls.length ? String(d.urls[0]) : "";
      if (!u.startsWith("file://")) return;
      const path = decodeURIComponent(u.slice(7));
      Quickshell.execDetached(["friday", "ask", "@file \"" + path + "\" What is this, in short?"]);
      d.acceptProposedAction();
    }
  }

  // Drops (switch: pet-drop). A drop only stages what it caught; the card shows it and
  // nothing has been read or sent. A button click runs the ask. The card is the link's.
  PetDropCard {
    id: dropCard
    switchOn: FridayFeatures.petDrop
    blocked: pet.dropBlocked || approvalCard.holding
    surfaceColor: FridayTheme.surface
    textColor: FridayTheme.text
    subtextColor: FridayTheme.subtext
    accentColor: FridayTheme.accent
    chipColor: FridayTheme.raised
    chipTextColor: FridayTheme.text
    fontFamily: FridayTheme.sans
    fontS: FridayTheme.fontS
    cornerRadius: FridayTheme.radius
    anchors { right: hit.left; rightMargin: dropCard.gap; bottom: hit.bottom }
    onOpenChanged: if (dropCard.open) { pet.denOpen = false; ringCard.close(); whyCard.close(); askBox.close(); }
    onRefused: why => pet.say(why)
  }

  // Approvals (switch: pet-approvals). The card, the watch on `confirm-pending` and the two commands
  // (friday confirm approve <token> after a one-second hold, friday confirm deny) are the link's.
  // Private mode, panic and a pet that steps aside hide it; with a card open the pet's window takes
  // keys, and the den and the drop card give way.
  PetApprovalCard {
    id: approvalCard
    switchOn: FridayFeatures.petApprovals
    blocked: pet.dropBlocked
    surfaceColor: FridayTheme.surface
    textColor: FridayTheme.text
    subtextColor: FridayTheme.subtext
    warnColor: FridayTheme.warn
    raisedColor: FridayTheme.raised
    overlayColor: FridayTheme.overlay
    fontFamily: FridayTheme.sans
    fontS: FridayTheme.fontS
    cornerRadius: FridayTheme.radius
    anchors { right: hit.left; rightMargin: approvalCard.gap; bottom: hit.bottom }
    onOpenChanged: if (approvalCard.open) { pet.denOpen = false; ringCard.close(); whyCard.close(); askBox.close(); }
    onSaid: line => pet.say(line)
  }

  // A failure's why (switch: pet-ring). The card, the "!" it belongs to, the watch on state.json (through the
  // link's Friday singleton) and `friday fix-it` (read when the card opens) are the link's. Private mode, panic,
  // a pet that steps aside and a held approval hide it; the den, the ring and the cards give way to it.
  PetWhyCard {
    id: whyCard
    switchOn: FridayFeatures.petRing
    blocked: pet.dropBlocked || approvalCard.holding
    surfaceColor: FridayTheme.surface
    textColor: FridayTheme.text
    subtextColor: FridayTheme.subtext
    accentColor: FridayTheme.accent
    errorColor: FridayTheme.error
    chipColor: FridayTheme.raised
    chipTextColor: FridayTheme.text
    fontFamily: FridayTheme.sans
    fontS: FridayTheme.fontS
    cornerRadius: FridayTheme.radius
    anchors { right: hit.left; rightMargin: 12; bottom: hit.bottom }
    onOpenChanged: if (whyCard.open) { pet.denOpen = false; ringCard.close(); dropCard.unstage(); askBox.close(); }
  }

  // The right-click ring (switch: pet-ring): the link's PetRingCard, each line one existing command run only by a
  // click on it (friday ask --screen, friday ask --selection, friday mute pet --for 1h, friday private on|off,
  // friday panic) and Poke, the pet's own.
  PetRingCard {
    id: ringCard
    switchOn: FridayFeatures.petRing
    showPoke: askBox.switchOn
    blocked: pet.dropBlocked || approvalCard.holding
    surfaceColor: FridayTheme.surface
    textColor: FridayTheme.text
    subtextColor: FridayTheme.subtext
    warnColor: FridayTheme.warn
    overlayColor: FridayTheme.overlay
    outlineColor: FridayTheme.overlay
    fontFamily: FridayTheme.sans
    fontS: FridayTheme.fontS
    cornerRadius: FridayTheme.radius
    anchors { right: hit.left; rightMargin: 12; bottom: hit.bottom }
    onOpenChanged: if (ringCard.open) { pet.denOpen = false; whyCard.close(); dropCard.unstage(); askBox.close(); }
    onPoked: pet.life(["touch", "poke"])
  }

  // The anchored ask and hold-to-talk (switch: pet-bubble). The box, the microphone, `friday voice status`, `friday hold`
  // and `friday ask` are the link's; the pet hands over the switch, when it must stay shut or silent, and the press it
  // follows (the long press itself is the pet's one press timer above).
  PetAskBox {
    id: askBox
    anchors.fill: hit
    switchOn: FridayFeatures.petBubble
    blocked: pet.dropBlocked || approvalCard.holding
    pressed: tap.pressed
    pressSeq: tap.pressSeq
    moved: tap.moved
    surfaceColor: FridayTheme.surface
    textColor: FridayTheme.text
    subtextColor: FridayTheme.faint
    accentColor: FridayTheme.accent
    wellColor: FridayTheme.raised
    outlineColor: FridayTheme.outline
    fontFamily: FridayTheme.sans
    fontS: FridayTheme.fontS
    cornerRadius: FridayTheme.radius
    onOpenChanged: if (askBox.open) { pet.denOpen = false; ringCard.close(); whyCard.close(); dropCard.unstage(); }
    onSaid: line => { pet.line = line; bubbleHide.restart(); }
    onTalkStarted: tap.forceActiveFocus()
  }
}
