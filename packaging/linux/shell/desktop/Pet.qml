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
import qs.link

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
// (with or without that switch: private mode always wins) it is inert: a still
// sleeping pose with a small lock, no drops, no asks, no journal writes, and a
// click opens a menu with only Private off and Panic.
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
// Progress (switch: pet-progress, opt-in). While a goal runs, three pips above
// the pet show the stage of the daemon's published phase (never a percentage;
// they move on a phase change only); a goal that completes leaves a parcel
// whose click opens the last answer. No timer of its own.
//
// Drops (switch: pet-drop, opt-in). With it off, a file dropped on the pet is
// asked about at once. With it on a drop (files, text or a web link) only
// stages: nothing is read or sent, and a small card beside the pet shows what
// it caught (file names, the first 80 characters, or a link's host and path)
// with Summarise, Explain, Ask... and Cancel (a file also What is this?).
// Only a click on one asks, through `friday ask`; the card then closes, as it
// does on Cancel, Esc or a click away. Private mode, panic and a full-screen
// window refuse a drop. No timer: the card exists only while it is open.
//
// A living Cookie (switch: pet-living, opt-in; only Cookie has the sheets).
// It starts as a baby (one sheet for every state) and grows into the teen,
// today's Cookie, once its bond and a finished project say so; the engine
// (`friday-ctl pet`) decides, the tricks it has learned come with the answer.
// It sleeps at night (23:00 to 07:00), when you have been away, or when it is
// tired: a still curled frame, one breath (the sleep sheet, once) on each of
// the existing 45 second idle ticks, and on waking a stretch, then idle. While
// awake the same tick sometimes plays with a spark or dances (the engine rolls
// and caps them per hour), and now and then it walks a short way along the
// bottom of its own window and sits there. Sitting is the idle pose. It adds
// no timer of its own: every move is the frame timer's, started by an event or
// the idle tick, and a move plays once and stops on a still frame. Reduced
// motion (no motion) plays none of them: sleep and growth show as still frames.
// Private mode, full screen, a hidden pet and a held approval always win.
//
// A failure's why and a right-click ring (switch: pet-ring, opt-in). After an
// ask or goal fails the pet holds a still "!" until clicked; a click opens a card
// with the plain reason (`friday fix-it`, which says it without the raw error)
// and Retry (the answer pill's Ask again) or Close. A right click opens a small
// ring beside the pet, each line one existing command and named on its line:
// What's on screen, Summarise selection, Quiet the pet for an hour, Private on or
// off, Panic. Poking moves to pressing the pet for about 0.6 s without moving.
// Esc or a click away closes either card. Private mode keeps its own two-line
// menu (the ring is not offered in the private pose). With the switch off nothing
// changes. The only timer it adds is the press one, running only while pressed.
//
// An anchored ask (switch: pet-bubble, opt-in). A plain left click opens a small
// box beside the pet with one text field; Enter runs `friday ask "<text>"` (one
// argument) and closes it, Esc or a click away closes it and sends nothing. The
// answer lands in the answer pill as ever. Pressing and holding the pet for about
// 0.4 s (the same press timer, no new one) listens through `friday hold start`
// and letting go sends the words through `friday hold end`, like Super+Y; the
// pet then shows a small microphone and a dimmed pose. Every other way out
// (Esc, the pointer leaving, losing focus, hiding, private mode, panic, full
// screen, the switch going off, the shell reloading) also runs `friday hold end`,
// and `friday hold` itself stops a recording after 30 s. Without voice set up
// the hold only says so. With pet-ring also on, the long press talks and the
// ring has a Poke line. Private mode, panic, a hidden pet and a held approval
// show no box and never listen. With the switch off a click still opens the
// box (on Hyprland; elsewhere the usual ask box) and nothing listens.
//
// A lean toward the pointer (switch: pet-gaze, opt-in). The pets are flat pictures
// with no separate head, so the "head turn" is the whole picture leaning up to 7
// degrees about its feet toward the side the pointer is on, eased, and upright again
// when the pointer leaves (the link's PetGaze is the rule). It uses only the pointer
// positions the pet's own input region already gets, so it sees the pointer over the
// pet and nowhere else, and it adds no timer, no poll and no input region. Never
// while private, asleep, an egg, walking or doing a trick, holding an approval,
// listening or pressed, a hidden pet, or with animations off. With the switch off
// nothing changes.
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
  // pet-living (opt-in), Cookie only: growth, sleep, activities, walks.
  readonly property bool lively: lives && Config.petLiving && !custom && species === "cookie"
  // What the engine says: "baby" or "teen", the tricks it has learned (in the
  // order it learns them), the scarf. Until it answers, it is the teen it was.
  property string stage: "teen"
  property var tricks: []
  property bool scarf: false
  // A preview (friday shell ipc pet show ...) overrides the engine.
  property string stageShow: ""
  property bool scarfShow: false
  readonly property bool baby: lively && (stageShow !== "" ? stageShow === "baby" : stage === "baby")
  readonly property bool wearsScarf: lively && !baby && (scarf || scarfShow)
  property bool asleep: false
  // Switched off (or the pet changed): it is home, awake and facing right again.
  onLivelyChanged: if (!lively) { walkAnim.stop(); walkX = 0; facingLeft = false; asleep = false; stageShow = ""; scarfShow = false; }
  property double awakeUntil: 0
  property real walkX: 0
  property bool facingLeft: false
  readonly property real walkMax: 130
  // A pet you added is shown as picked, its sheets from your data folder
  // (friday shell pet add); FRIDAY's own come with the shell.
  readonly property bool custom: Config.pet !== "off" && !Config.builtInPets.includes(Config.pet)
  readonly property string species: custom ? Config.pet : (lives && lifeSpecies !== "" ? lifeSpecies : Config.pet)
  readonly property string dataDir: (Quickshell.env("XDG_DATA_HOME") || Quickshell.env("HOME") + "/.local/share") + "/friday"
  readonly property string dir: custom ? "file://" + dataDir + "/pets/" + species + "/" : Qt.resolvedUrl("../pets/" + species + "/")

  // Cookie's life sheets are 8x6 of 48 frames like the others, but each has the
  // cell its clip needs (the stretch reaches well outside the 160 px square):
  // w and h in sheet pixels, ox and oy where the cell's top left lies in the
  // idle cell's pixels. Same scale and baseline for all (pets/make-strips-life.sh
  // prints these); drawn at size/cell of that.
  readonly property var std: ({ w: 160, h: 160, ox: 0, oy: 0 })
  readonly property var geoms: ({
    "walk": { w: 157, h: 151, ox: 24, oy: -1 },
    "dance": { w: 175, h: 151, ox: -6, oy: -4 },
    "stretch": { w: 261, h: 205, ox: -31, oy: -38 },
    "play": { w: 228, h: 172, ox: -40, oy: 7 },
    "sleep": { w: 168, h: 158, ox: 19, oy: 6 },
    "baby/idle": { w: 201, h: 156, ox: 6, oy: 3 }
  })
  // The sheet in use: only it is loaded. A baby has its idle sheet for every
  // state; a sleeping teen shows the sleep sheet (still, or a breath).
  readonly property string sheet: species === "off" ? "" : lively && baby ? "baby/idle"
    : pet.priv ? "idle"
    : lively && asleep && (move === "" || move === "sleep") ? "sleep" : (move || "idle")
  readonly property var g: lively ? (geoms[sheet] || std) : std
  readonly property real k: size / cell
  // Room beside and below the pet's square for the stretch and the sleeper
  // (they reach past it); the pet itself sits where it did.
  readonly property int padR: lively ? 48 : 0
  readonly property int walkRoom: lively ? walkMax : 0
  readonly property int baseBottom: (Config.dock ? 24 : 0) + (Theme.barAtBottom ? Theme.barReach + Theme.gap : Theme.gap * 2)
  readonly property int winBottom: lively ? Math.max(0, baseBottom - 16) : baseBottom
  readonly property int padB: baseBottom - winBottom
  // Facing left (after a walk that way): the sheet is mirrored about the cat's
  // own centre (x 93 of the idle cell).
  readonly property bool flip: lively && facingLeft
  // A baby's frame with the eyes closed (asleep or private).
  readonly property int babyClosed: 44
  // How big the baby is drawn, against the teen (see body's transform).
  readonly property real babyK: 0.72

  // Etiquette (pet-etiquette, opt-in): full screen on this monitor and a call
  // hide it. Private mode makes it inert whatever that switch says (a still
  // pose, its timers stopped): private mode always wins.
  readonly property bool etiquette: Config.petEtiquette
  readonly property HyprlandMonitor hmon: Quickshell.env("HYPRLAND_INSTANCE_SIGNATURE") ? Hyprland.monitorFor(modelData) : null
  readonly property bool fullscreen: etiquette && hmon !== null && hmon.activeWorkspace !== null && hmon.activeWorkspace.hasFullscreen
  readonly property bool away: etiquette && (fullscreen || Etiquette.hidden)
  readonly property bool priv: Friday.privateMode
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
    flinch.stop(); shakeX = 0; eggSway.stop(); ritual.stop(); bubbleHide.stop(); visitEnd.stop(); walkAnim.stop();
  }

  // What it plays: "think" while FRIDAY works, "happy" once when an answer
  // comes, "idle" now and then, else nothing (a still frame).
  property string move: Friday.working && !pet.away && !pet.priv ? "think" : ""
  property bool cheered: true

  // Steps aside during a screen share, a camera and do-not-disturb
  // (services/Etiquette.qml); a hidden window draws and ticks nothing.
  visible: !Etiquette.hidden && !pet.fullscreen
  // The eclipse answer panel shows it in its ring.
  Binding {
    target: Shell
    property: "petShown"
    value: pet.egg || pet.hatchHold || pet.priv || pet.custom || Etiquette.hidden || pet.fullscreen ? "" : pet.species
    restoreMode: Binding.RestoreBindingOrValue
  }

  anchors { bottom: true; right: true }
  margins.right: lively ? 0 : Theme.gap * 2
  margins.bottom: winBottom
  // Room above and left of the pet for a bubble and the stones; only the
  // pet's square (and the bubble while shown) takes the pointer.
  // A walk takes the pet (and its cards, which sit left of it) up to walkMax
  // further left, so the window has that much room too.
  implicitWidth: walkRoom + (pet.cardOpen ? Math.max(size + 330 + padR, size + pet.cardGap + approvalCard.width + 16 + padR)
    : pet.stageOpen ? Math.max(size + 330 + padR, size + pet.stageGap + stageCard.width + 16 + padR)
    : pet.askShown ? Math.max(size + 330 + padR, size + pet.askGap + askCard.width + 16 + padR) : size + 330 + padR)
  implicitHeight: pet.cardOpen ? Math.max(size + 140 + padB, approvalCard.height + 16 + padB)
    : pet.stageOpen ? Math.max(size + 140 + padB, stageCard.height + 16 + padB)
    : pet.ringShown ? Math.max(size + 140 + padB, ringCard.height + 16 + padB) : size + 140 + padB
  mask: pet.away ? noInput : taking
  Region { id: noInput }
  Region {
    id: taking
    item: hit
    Region { item: bubble.visible ? bubble : hit }
    Region { item: denCard.visible ? denCard : hit }
    Region { item: privMenu.visible ? privMenu : hit }
    Region { item: approvalCard.visible ? approvalCard : hit }
    Region { item: ringCard.visible ? ringCard : hit }
    Region { item: whyCard.visible ? whyCard : hit }
    Region { item: stageCard.visible ? stageCard : hit }
    Region { item: askCard.visible ? askCard : hit }
    Region { item: parcelItem.visible ? parcelItem : hit }
    Region { item: pips.visible ? pips : hit }
  }
  exclusionMode: ExclusionMode.Ignore
  color: "transparent"
  WlrLayershell.namespace: "friday-pet"
  WlrLayershell.layer: WlrLayer.Top
  // Keys only while the approval card is open (it opens on a click, so no
  // focus is taken from what you are typing).
  WlrLayershell.keyboardFocus: pet.cardOpen || pet.stageOpen || pet.ringShown || pet.whyShown || pet.askShown || pet.talking ? WlrKeyboardFocus.OnDemand : WlrKeyboardFocus.None

  Connections {
    target: Friday
    function onWorkingChanged() {
      if (pet.away || pet.priv || pet.holding) return;
      if (Friday.working) { pet.rouse(true); pet.cheered = false; pet.move = "think"; }
      // A good answer: the cheer, which for a teen with a high bond is
      // sometimes a dance (the engine's answer replaces the first frames).
      else if (!pet.cheered && !Friday.lastFailed) { pet.cheered = true; pet.move = "happy"; pet.life(["touch", pet.lively ? "cheer" : "ask"]); }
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
  function say(text) { if (pet.priv) return; pet.rouse(true); pet.line = text; bubbleHide.restart(); if (!pet.egg && !pet.holding) pet.move = "happy"; }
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
    pet.stage = j.life.stage || "teen";
    pet.tricks = j.life.tricks || [];
    pet.scarf = !!j.life.scarf;
    if (j.life.cheer === "dance" && pet.lively && Theme.motion && pet.move === "happy" && pet.frame < 8 && !pet.baby) pet.move = "dance";
    pet.stones = j.life.stones;
    pet.startRitual(j.life);
    if (j.life.tempo) pet.tempo = j.life.tempo;
    if (j.life.persist_ms) pet.persist = j.life.persist_ms;
    pet.mood = j.life.mood;
    if (j.life.line) { if (ritual.running) pet.pendingLine = j.life.line; else pet.say(j.life.line); }
    else if (j.life.react === "purr" && pet.move === "") pet.move = "happy";
    if (j.life.react === "flinch") flinch.start();
    if (j.gift) { pet.line = "a gift! a new egg."; bubbleHide.restart(); }
    pet.napIfDrowsy();
  }
  Process {
    id: lifeCmd
    stdout: StdioCollector {
      onStreamFinished: { try { pet.applyLife(JSON.parse(text)); } catch (e) {} }
    }
  }
  // The pick changed (`friday-ctl pet switch`, the den, `friday shell pet`: each
  // saves it in shell.json, which the shell already watches): ask the engine
  // now, so the pet on screen follows at once and not at the next half hour.
  Connections {
    target: Config
    function onPetChanged() { pet.life(["wake"]); }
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
    onIsIdleChanged: {
      // Away ten minutes: it dozes off. Back: it wakes (and stretches).
      if (isIdle) pet.nap();
      else { pet.rouse(false); pet.life(["wake"]); }
    }
  }
  // It notices the machine, not you or your content (switch: pet-reactions):
  // the charger plugged in (a happy hop), unplugged or the network dropped
  // (a small stir), the network back after a drop it saw (a happy hop). Events
  // only, never while another move plays, and at most once in five minutes
  // (the return has its own five, so a drop's stir never swallows its hop).
  property double lastReact: 0
  property double lastReactBack: 0
  property double droppedAt: 0
  function react(move) {
    if (!pet.lives || !Config.featureOn("pet-reactions") || pet.egg || pet.hatchHold || pet.move !== "" || pet.away || pet.priv) return;
    const now = Date.now();
    if (now - pet.lastReact < 300000) return;
    pet.lastReact = now;
    pet.move = move;
  }
  // The network came back: a hop, only after a drop this pet saw (not at
  // start, not for a link that flaps within 3 s). A refused return is dropped.
  function reactBack() {
    const now = Date.now();
    if (pet.droppedAt === 0 || now - pet.droppedAt < 3000) return;
    if (!pet.lives || !Config.featureOn("pet-reactions") || pet.egg || pet.hatchHold || pet.move !== "" || pet.away || pet.priv) return;
    if (now - pet.lastReactBack < 300000) return;
    pet.lastReactBack = now;
    pet.droppedAt = 0;
    pet.move = "happy";
  }
  Connections {
    target: UPower
    function onOnBatteryChanged() { pet.react(UPower.onBattery ? "idle" : "happy"); }
  }
  Connections {
    target: Network
    function onConnectedChanged() {
      if (Network.connected) pet.reactBack();
      else { if (pet.lives && Config.featureOn("pet-reactions")) pet.droppedAt = Date.now(); pet.react("idle"); }
    }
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
  // One card at a time: the den shuts the ring and the why card (and back).
  function toggleDen() {
    pet.denOpen = !pet.denOpen;
    if (pet.denOpen) { pet.ringOpen = false; pet.whyOpen = false; pet.askOpen = false; denCmd.running = true; }
  }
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
  // The flinch moves only this small offset: body and scarf stay bound to
  // `hit`, so nothing else (a walk, a card) ever leaves the drawn pet behind.
  // (An animation on body.x itself left it at the window's left edge.)
  property real shakeX: 0
  SequentialAnimation {
    id: flinch
    NumberAnimation { target: pet; property: "shakeX"; to: -6; duration: 50 * Theme.speedScale }
    NumberAnimation { target: pet; property: "shakeX"; to: 6; duration: 50 * Theme.speedScale }
    NumberAnimation { target: pet; property: "shakeX"; to: 0; duration: 50 * Theme.speedScale }
  }

  // Now and then, when nothing else is on, it breathes and blinks. This one
  // tick is all a living pet adds to: asleep it breathes once (the sleep
  // sheet); awake the engine rolls (a few milliseconds, no model) whether it
  // plays, dances, walks or just breathes.
  Timer {
    interval: 45000
    repeat: true
    running: pet.move === "" && Theme.motion && !pet.away && !pet.priv && !pet.holding
    onTriggered: pet.tick()
  }
  function tick() {
    if (pet.parcel && Date.now() - pet.parcelAt > 60000) pet.parcel = false;
    if (!pet.lively) { pet.move = "idle"; return; }
    if (!pet.asleep) pet.napIfDrowsy();
    // A baby only breathes; a sleeper breathes in its sleep sheet.
    if (pet.asleep) { pet.move = pet.baby ? "idle" : "sleep"; return; }
    if (pet.baby) { pet.move = "idle"; return; }
    actCmd.command = ["friday-ctl", "pet", "act"].concat(pet.canWalk ? ["walk"] : []);
    actCmd.running = true;
  }
  Process {
    id: actCmd
    stdout: StdioCollector {
      onStreamFinished: { let m = "idle"; try { m = JSON.parse(text).move || "idle"; } catch (e) {} pet.doAct(m); }
    }
    onExited: code => { if (code !== 0) pet.doAct("idle"); }
  }
  // Something else may have started while the engine answered.
  function doAct(m) {
    if (pet.move !== "" || pet.asleep || pet.away || pet.priv || pet.holding || Friday.working || !Theme.motion) return;
    if (m === "walk" && pet.canWalk) pet.startWalk();
    else pet.move = (m === "play" || m === "dance") ? m : "idle";
  }

  // Sleep: night, a tired pet or you away. Waking (you come back, a click, a
  // FRIDAY event) stays awake half an hour unless you go away again.
  function napIfDrowsy() {
    const h = new Date().getHours();
    if ((h >= 23 || h < 7 || pet.mood === "sleepy") && Date.now() > pet.awakeUntil) pet.nap();
  }
  function nap() {
    if (!pet.lively || pet.asleep || pet.egg || pet.hatchHold || pet.away || pet.priv || pet.holding || Friday.working) return;
    pet.asleep = true;
    pet.move = "";
    walkAnim.stop();
  }
  // quiet: no stretch (a say or a working change takes over the move itself).
  function rouse(quiet) {
    if (!pet.asleep) return;
    pet.asleep = false;
    pet.awakeUntil = Date.now() + 1800000;
    if (quiet || !Theme.motion || pet.away || pet.priv || pet.holding) { pet.move = ""; return; }
    pet.move = (!pet.baby && pet.tricks.includes("stretch")) ? "stretch" : "idle";
  }

  // A walk: along the bottom of its own window, the sheet played once while
  // the whole pet slides (the sheet mirrored when it goes left, and it sits
  // facing that way); the next walk brings it back. Never while FRIDAY works,
  // under the pointer, with a bubble, card or den open, or in the way.
  readonly property bool canWalk: Theme.motion && !Friday.working && !tap.containsMouse && !pet.egg && !pet.hatchHold
    && pet.line === "" && !pet.denOpen && !pet.menuOpen && pet.visitor === "" && !pet.asleep
  function startWalk() {
    const left = pet.walkX < 1;
    pet.facingLeft = left;
    walkAnim.to = left ? pet.walkMax : 0;
    // The sheet's own length at this pet's tempo, so it ends as the move does.
    walkAnim.duration = (pet.frames - 1) * Math.round(12500 / pet.tempo);
    pet.move = "walk";
    walkAnim.restart();
  }
  NumberAnimation {
    id: walkAnim
    target: pet
    property: "walkX"
    easing.type: Easing.InOutSine
  }
  // The pointer arriving under it stops it where it is.
  Connections {
    target: tap
    function onContainsMouseChanged() { if (tap.containsMouse && pet.move === "walk") pet.move = ""; }
  }

  // A preview for testing: friday shell ipc pet preview <words> (any of: idle
  // think happy walk dance stretch play sleep wake baby teen scarf noscarf
  // reset, flinch). Only with pet-living on; private, full screen and a held approval
  // still win. Not what the engine decided, nothing saved.
  IpcHandler {
    target: "pet"
    function preview(words: string): string { return pet.preview(words); }
  }
  function preview(words) {
    if (!pet.lively) return "off";
    for (const w of words.split(" ")) {
      if (w === "baby" || w === "teen") pet.stageShow = w;
      else if (w === "scarf") pet.scarfShow = true;
      else if (w === "noscarf") pet.scarfShow = false;
      else if (w === "reset") { pet.stageShow = ""; pet.scarfShow = false; pet.asleep = false; pet.walkX = 0; pet.facingLeft = false; pet.move = ""; }
      else if (w === "sleep") { pet.asleep = true; pet.move = ""; }
      else if (w === "wake") pet.rouse(false);
      else if (w === "flinch") flinch.start();
      else if (pet.away || pet.priv || pet.holding || !Theme.motion) continue;
      else if (w === "walk") { pet.asleep = false; pet.startWalk(); }
      else if (["idle", "think", "happy", "dance", "stretch", "play"].includes(w)) { pet.asleep = false; pet.move = w; }
    }
    return "ok";
  }

  // The frame shown, stepped 8 times a second only while a move plays; a
  // move plays once (think loops while FRIDAY works).
  property int frame: 0
  onMoveChanged: { frame = 0; if (move !== "walk") walkAnim.stop(); }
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
    anchors { right: parent.right; bottom: parent.bottom; rightMargin: pet.padR + pet.walkX; bottomMargin: pet.padB }
  }
  // The lean toward the pointer over the pet (switch: pet-gaze): the degrees the
  // last position under the pointer asked for (0 once it leaves), and the degrees
  // shown, which are 0 whenever the pet is not sitting still and awake.
  PetGaze { id: gazeRule }
  property int gazeTo: 0
  readonly property int lean: Config.petGaze && Theme.motion && !pet.priv && !pet.away && !pet.egg && !pet.hatchHold && !pet.asleep
    && !pet.holding && !pet.talking && !tap.pressed && (pet.move === "" || pet.move === "idle" || pet.move === "think" || pet.move === "happy") ? pet.gazeTo : 0
  // The pet's own sheet cell, drawn where it lies against the 160 px square
  // (the square itself for the three first sheets; mirrored about the cat's
  // centre when it faces left).
  Item {
    id: body
    x: hit.x + (pet.flip ? 186 - pet.g.ox - pet.g.w : pet.g.ox) * pet.k + pet.shakeX
    y: hit.y + pet.g.oy * pet.k
    width: pet.g.w * pet.k
    height: pet.g.h * pet.k
    clip: true
    visible: !pet.egg && !pet.hatchHold
    // A touch of the theme's accent over the sprite (switch: pet-tint), so
    // the pet grows up in your rice. One small texture, redrawn only when
    // the frame steps. Not on the software renderer (FRIDAY_SHELL_RENDER=software, a virtual machine's
    // graphics, or after two crashes: friday shell_supervise): it draws no effect, so the whole layer, the
    // sprite with it, came up empty. It waits for the window to say which renderer it has.
    layer.enabled: Config.featureOn("pet-tint") && GraphicsInfo.api !== GraphicsInfo.Software && GraphicsInfo.api !== GraphicsInfo.Unknown
    layer.effect: MultiEffect {
      colorization: 0.14
      colorizationColor: Theme.accent
    }
    opacity: pet.priv ? 0.55 : pet.talking ? 0.6 : Friday.mode === "offline" ? 0.55 : pet.baby && pet.asleep ? 0.6 : pet.mood === "sleepy" ? 0.8 : 1
    scale: tap.pressed ? 0.94 : drop.containsDrag && !pet.priv ? 1.08 : 1
    Behavior on scale { NumberAnimation { duration: Theme.fast } }
    // A baby reads smaller than the teen: its sheet is cut at the teen's scale
    // but the kitten is chunkier, so it is drawn at babyK about its feet (the
    // idle baseline, row 142) and moved so its middle (x 95.7 of the baby's
    // frame) stands where the teen's does (x 86.8).
    transform: [
      Scale {
        origin.x: ((pet.flip ? 186 - 95.7 : 95.7) - (pet.flip ? 186 - pet.g.ox - pet.g.w : pet.g.ox)) * pet.k
        origin.y: (142 - pet.g.oy) * pet.k
        xScale: pet.baby ? pet.babyK : 1
        yScale: pet.baby ? pet.babyK : 1
      },
      Translate { x: pet.baby ? (pet.flip ? 8.9 : -8.9) * pet.k : 0 },
      // The lean toward the pointer (pet-gaze), about the pet's feet; eased, 0 at rest.
      Rotation {
        origin.x: body.width / 2
        origin.y: (142 - pet.g.oy) * pet.k
        angle: body.leanShown
      }
    ]
    property real leanShown: pet.lean
    Behavior on leanShown { NumberAnimation { duration: Theme.fast; easing.type: Easing.OutCubic } }
    Image {
      source: pet.sheet === "" ? "" : pet.dir + pet.sheet + ".png"
      width: pet.g.w * pet.k * 8
      height: pet.g.h * pet.k * pet.frames / 8
      sourceSize.width: pet.g.w * 8
      // A baby shown still (asleep or private) has its eyes closed.
      readonly property int shown: pet.baby && pet.move === "" && (pet.asleep || pet.priv) ? pet.babyClosed
        : pet.priv ? (pet.closedFrame[pet.species] || 0) : pet.frame
      mirror: pet.flip
      x: -(pet.flip ? 7 - shown % 8 : shown % 8) * pet.g.w * pet.k
      y: -Math.floor(shown / 8) * pet.g.h * pet.k
      smooth: true
      mipmap: true
    }
  }

  // The scarf (a high bond): a soft band that follows the neck, a little
  // narrower at the sides, in FRIDAY's red with a darker underside line, one
  // short tail with a round end at the front left and a small knot. Drawn once
  // (a Shape, in cell units scaled by k) over the sitting poses only (idle,
  // think, happy); no timer, animation or texture.
  Item {
    id: scarfItem
    visible: pet.wearsScarf && !pet.egg && !pet.hatchHold && !pet.priv && !pet.asleep && (pet.sheet === "idle" || pet.sheet === "think" || pet.sheet === "happy")
    x: hit.x + (pet.flip ? 186 - 110 : 54) * pet.k + pet.shakeX
    y: hit.y + 88 * pet.k
    width: 56 * pet.k
    height: 34 * pet.k
    Accessible.role: Accessible.Graphic
    Accessible.name: "A red scarf"
    transform: Scale { origin.x: scarfItem.width / 2; xScale: pet.flip ? -1 : 1 }
    Item {
      width: 56
      height: 34
      scale: pet.k
      transformOrigin: Item.TopLeft
      Shape {
        anchors.fill: parent
        preferredRendererType: Shape.CurveRenderer
        // The tail, under the band.
        ShapePath {
          fillColor: "#bf2646"
          strokeColor: "#8e1b34"
          strokeWidth: 0.8
          joinStyle: ShapePath.RoundJoin
          startX: 8; startY: 10
          PathLine { x: 19; y: 11 }
          PathLine { x: 16.5; y: 25 }
          PathQuad { x: 7.5; y: 24; controlX: 11.5; controlY: 31 }
          PathLine { x: 8; y: 10 }
        }
        // The band: a smile curve, 4 thick at the ends and 7 in the middle.
        ShapePath {
          fillColor: "#d42d51"
          strokeColor: "#8e1b34"
          strokeWidth: 0.8
          joinStyle: ShapePath.RoundJoin
          capStyle: ShapePath.RoundCap
          startX: 1; startY: 3
          PathQuad { x: 55; y: 3; controlX: 28; controlY: 15 }
          PathLine { x: 54; y: 7 }
          PathQuad { x: 2; y: 7; controlX: 28; controlY: 23 }
          PathLine { x: 1; y: 3 }
        }
        // The darker underside line.
        ShapePath {
          fillColor: "transparent"
          strokeColor: "#9d2040"
          strokeWidth: 1.4
          capStyle: ShapePath.RoundCap
          startX: 4; startY: 7.2
          PathQuad { x: 52; y: 7.2; controlX: 28; controlY: 21.5 }
        }
        // The knot.
        ShapePath {
          fillColor: "#e23a5c"
          strokeColor: "#8e1b34"
          strokeWidth: 0.8
          startX: 8.5; startY: 8.5
          PathArc { x: 19.5; y: 8.5; radiusX: 5.5; radiusY: 4; direction: PathArc.Clockwise }
          PathArc { x: 8.5; y: 8.5; radiusX: 5.5; radiusY: 4; direction: PathArc.Clockwise }
        }
      }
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

  // The song that plays (switch: now-playing). When a track starts or changes
  // the pet nods once and a small bubble names it ("♪ Title · Artist"), at
  // most once in five minutes and not in the first five after the shell
  // starts. It follows the desktop's MPRIS players (services/Media.qml), so it
  // works for riff and any other player; it is driven by their change signals
  // (nothing is polled and riff's socket is not read). Never spoken, never sent
  // anywhere. Silent in private mode (with or without pet-etiquette) and after
  // panic, while the pet is hidden, away, asleep, an egg, holding an approval,
  // listening or showing any card or the answer, and with animations off. Two
  // minutes without input also counts as away (the screen locks at five and
  // covers the pet, and nobody sees a bubble then): the shell cannot see the
  // lock itself, so this stands in for it.
  readonly property string song: Media.playing && Media.player
    ? [Media.player.trackTitle, Media.player.trackArtist].filter(s => s).join(" \u00b7 ") : ""
  property double lastSong: Date.now()
  IdleMonitor { id: songIdle; timeout: 120; enabled: Config.featureOn("now-playing") }
  // The player sets the title and the artist one after the other: callLater
  // runs once, after both.
  onSongChanged: if (pet.song !== "") Qt.callLater(pet.noteSong)
  function noteSong() {
    if (pet.song === "" || !Config.featureOn("now-playing") || !Theme.motion) return;
    if (pet.priv || Friday.privateMode || Friday.panicked || Friday.working || pet.away || pet.asleep || pet.egg
        || pet.hatchHold || pet.holding || pet.move !== "" || pet.talking || pet.askShown || pet.cardOpen
        || pet.stageOpen || pet.ringShown || pet.whyShown || pet.denOpen || songIdle.isIdle || Answer.visible || Answer.state === "listening") return;
    const now = Date.now();
    if (now - pet.lastSong < 300000) return;
    pet.lastSong = now;
    pet.say("\u266a " + (pet.song.length > 44 ? pet.song.slice(0, 43) + "\u2026" : pet.song));
  }

  // A failure's why and the right-click ring (switch: pet-ring). Everything it
  // does is one existing command; its only timer is the press one, running only
  // while the pet is pressed.
  readonly property bool ringOn: Config.petRing
  property bool failMark: false
  property bool whyOpen: false
  property bool ringOpen: false
  property string whyText: ""
  // Not shown in the private pose, while hidden or while it holds an approval.
  readonly property bool ringBusy: pet.priv || pet.away || pet.holding
  readonly property bool failShown: pet.ringOn && pet.failMark && !pet.ringBusy
  readonly property bool whyShown: pet.whyOpen && pet.failShown
  readonly property bool ringShown: pet.ringOpen && pet.ringOn && !pet.ringBusy
  // Each line names the command it runs (`friday ask --screen`, ...).
  readonly property var ringPoke: ({ id: "poke", label: "Poke", hint: "friday-ctl pet touch poke" })
  readonly property var ringItems: [
    { id: "screen", label: "What's on screen", hint: "friday ask --screen" },
    { id: "selection", label: "Summarise selection", hint: "friday ask --selection" },
    { id: "mute", label: "Quiet the pet for an hour", hint: "friday mute pet --for 1h" },
    { id: "private", label: Friday.privateMode ? "Private off" : "Private on", hint: Friday.privateMode ? "friday private off" : "friday private on" },
    { id: "panic", label: "Panic", hint: "friday panic" }
  ].concat(Config.petBubble ? [pet.ringPoke] : [])
  onRingOnChanged: if (!ringOn) { pet.failMark = false; pet.whyOpen = false; pet.ringOpen = false; }
  // A new ask clears the mark; one that ends (even too fast for `working` to
  // be seen) sets it when it failed (not a cancel) and clears it when it did not.
  // Told apart by when it ended (state.json last_goal.completed_ms); a failure
  // from before the shell started is not news.
  property double failSeen: -1
  Connections {
    target: Friday
    function onWorkingChanged() {
      if (Friday.working) { pet.failMark = false; pet.whyOpen = false; }
    }
    function onParsedChanged() {
      if (!pet.ringOn || !Friday.present) return;
      const d = Friday.last ? Number(Friday.last.completed_ms || 0) : 0;
      if (pet.failSeen < 0) { pet.failSeen = d; return; }
      if (d === pet.failSeen) return;
      pet.failSeen = d;
      pet.failMark = !pet.priv && Friday.lastFailed && !/cancel/i.test(Friday.lastOutcome);
      if (!pet.failMark) pet.whyOpen = false;
    }
  }
  Connections {
    target: pet
    function onPrivChanged() { if (pet.priv) { pet.failMark = false; pet.whyOpen = false; pet.ringOpen = false; } }
  }
  // The plain reason is what `friday fix-it` says (a cause and one step, never
  // the raw error), read when the card opens.
  Process {
    id: whyCmd
    command: ["friday", "fix-it"]
    stdout: StdioCollector {
      onStreamFinished: {
        const t = text.trim();
        pet.whyText = t.startsWith("What went wrong") ? t : "That didn't finish, and there is nothing more to say about why. Try again.";
      }
    }
  }
  function toggleWhy() {
    if (pet.whyOpen) { pet.whyOpen = false; return; }
    pet.ringOpen = false;
    pet.denOpen = false;
    pet.askOpen = false;
    pet.whyText = "";
    pet.whyOpen = true;
    if (!whyCmd.running) whyCmd.running = true;
    whyClose.forceActiveFocus();
  }
  function whyClosed() { pet.whyOpen = false; pet.failMark = false; }
  // Retry is the answer pill's Ask again (the same ask, the same way); with no
  // answer remembered it asks the last question plainly.
  function whyRetry() {
    pet.whyClosed();
    if (Answer.goal !== "") Answer.askAgain();
    else if (Friday.lastGoal !== "") Friday.ask(Friday.lastGoal);
  }
  function toggleRing() {
    if (pet.ringOpen) { pet.ringOpen = false; return; }
    pet.whyOpen = false;
    pet.denOpen = false;
    pet.askOpen = false;
    pet.ringOpen = true;
    ringCard.forceActiveFocus();
  }
  function ringRun(id) {
    pet.ringOpen = false;
    if (id === "screen") Launch.run(["friday", "ask", "--screen", "What is on my screen, in short?"]);
    else if (id === "selection") Launch.run(["friday", "ask", "--selection", "Summarise this in a few sentences."]);
    else if (id === "mute") Launch.run(["friday", "mute", "pet", "--for", "1h"]);
    else if (id === "private") Launch.run(["friday", "private", Friday.privateMode ? "off" : "on"]);
    else if (id === "panic") Launch.run(["friday", "panic"]);
    else if (id === "poke") { pet.rouse(false); pet.life(["touch", "poke"]); }
  }
  // A click away closes either card.
  HyprlandFocusGrab {
    windows: [pet]
    active: (pet.ringShown || pet.whyShown) && pet.hmon !== null
    onCleared: { pet.ringOpen = false; pet.whyOpen = false; }
  }
  // The long press: pressed on the pet without moving. With pet-ring it pokes
  // after about 0.6 s (the switch's replacement for the right click); with
  // pet-bubble it talks after about 0.4 s (and the ring has a Poke line).
  // Runs only while pressed.
  Timer {
    id: pokeTimer
    interval: pet.bubbleOn ? 400 : 600
    repeat: false
    running: (pet.bubbleOn ? !pet.bubbleBlocked : pet.ringOn) && tap.pressed && tap.pressedButtons === Qt.LeftButton && !tap.moved && !pet.ringBusy
    onTriggered: {
      tap.longDone = true;
      if (pet.bubbleOn) pet.startTalk(tap.pressSeq);
      else { pet.rouse(false); pet.life(["touch", "poke"]); }
    }
  }

  // The still mark after a failure: a "!" (a shape, no colour alone), no animation.
  Rectangle {
    id: failMarkItem
    visible: pet.failShown
    width: 20
    height: 20
    radius: 10
    anchors { left: hit.left; top: hit.top; margins: 8 }
    color: Theme.error
    Accessible.role: Accessible.Button
    Accessible.name: "That didn't finish. Click to see why"
    Accessible.onPressAction: pet.toggleWhy()
    Label {
      anchors.centerIn: parent
      text: "!"
      font.bold: true
      font.pixelSize: 13
      color: Theme.bg
    }
  }

  Rectangle {
    id: whyCard
    visible: pet.whyShown
    anchors { right: hit.left; rightMargin: 12; bottom: hit.bottom }
    width: 300
    height: whyCol.implicitHeight + 28
    radius: Theme.round(16)
    color: Theme.surface
    border.width: 2
    border.color: Theme.error
    Accessible.role: Accessible.Dialog
    Accessible.name: "Why that didn't finish"
    Keys.onEscapePressed: pet.whyOpen = false
    Column {
      id: whyCol
      x: 14
      y: 14
      width: parent.width - 28
      spacing: 10
      Label {
        text: "That didn't finish"
        font.bold: true
        font.pixelSize: Theme.fontS + 1
        color: Theme.text
      }
      Label {
        width: parent.width
        text: pet.whyText !== "" ? pet.whyText : "Looking…"
        wrapMode: Text.WordWrap
        elide: Text.ElideNone
        verticalAlignment: Text.AlignTop
        maximumLineCount: 8
        color: Theme.text
        font.pixelSize: Theme.fontS
      }
      Row {
        spacing: 12
        Chip {
          id: whyRetryChip
          text: "Retry"
          primary: true
          onClicked: pet.whyRetry()
        }
        Chip {
          id: whyClose
          text: "Close"
          focus: true
          onClicked: pet.whyClosed()
        }
      }
    }
  }

  // The ring: five lines beside the pet, each the name of what it does and the
  // command it runs. Esc or a click away closes it.
  Rectangle {
    id: ringCard
    visible: pet.ringShown
    anchors { right: hit.left; rightMargin: 12; bottom: hit.bottom }
    width: 250
    height: ringCol.implicitHeight + 16
    radius: Theme.round(16)
    color: Theme.surface
    border.width: 1
    border.color: Theme.overlay
    focus: true
    Accessible.role: Accessible.Dialog
    Accessible.name: "Pet actions"
    Keys.onEscapePressed: pet.ringOpen = false
    Column {
      id: ringCol
      x: 8
      y: 8
      width: parent.width - 16
      spacing: 2
      Repeater {
        model: pet.ringItems
        Rectangle {
          id: ringRow
          required property var modelData
          width: parent.width
          height: 40
          radius: Theme.round(10)
          color: rowMouse.containsMouse ? Theme.overlay : "transparent"
          Accessible.role: Accessible.Button
          Accessible.name: ringRow.modelData.label + " (" + ringRow.modelData.hint + ")"
          Accessible.onPressAction: pet.ringRun(ringRow.modelData.id)
          Column {
            anchors { left: parent.left; leftMargin: 10; verticalCenter: parent.verticalCenter }
            Label {
              text: ringRow.modelData.label
              font.pixelSize: Theme.fontS + 1
              color: ringRow.modelData.id === "panic" ? Theme.warn : Theme.text
            }
            Label {
              text: ringRow.modelData.hint
              font.family: Theme.mono
              font.pixelSize: Theme.fontS - 1
              color: Theme.subtext
            }
          }
          MouseArea {
            id: rowMouse
            anchors.fill: parent
            hoverEnabled: true
            cursorShape: Qt.PointingHandCursor
            onClicked: pet.ringRun(ringRow.modelData.id)
          }
        }
      }
    }
  }
  // end of the ring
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
    pet.askOpen = false;
    pet.stageKind = kind;
    cancelChip.forceActiveFocus();
    return true;
  }
  function previewDrop(kind, value) {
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
    Launch.run(cmd);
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
  PetDropPreview { onStaged: (kind, value) => pet.previewDrop(kind, value) }
  // end of the drop card

  // Progress (switch: pet-progress). Three pips above the pet show the stage
  // of the goal in flight, from the phase the daemon publishes and nothing
  // else: they move on a phase change only, never go back within a goal, and
  // are gone when it ends. A finished goal leaves a parcel; a click opens the
  // last answer. No timer: the parcel's age is checked by the idle tick.
  readonly property var pipStages: ({ observe: 1, attend: 1, investigate: 1, plan: 2, simulate: 2, execute: 2,
    verify: 3, reflect: 3, consolidate: 3, learn: 3 })
  readonly property var pipNames: ["", "thinking", "working", "checking"]
  readonly property string goalId: Friday.current ? String(Friday.current.id || "") : ""
  property int pipStage: 0
  property bool parcel: false
  property double parcelAt: 0
  readonly property bool progressOk: Config.petProgress && !pet.away && !pet.priv && !pet.holding && !Friday.privateMode && !Friday.panicked
  function pipSync() {
    const n = Friday.working ? (pet.pipStages[Friday.phase] || 0) : 0;
    pet.pipStage = Friday.working ? Math.max(pet.pipStage, n) : 0;
    if (Friday.working) pet.parcel = false;
  }
  Connections {
    target: Friday
    function onPhaseChanged() { pet.pipSync(); }
    function onWorkingChanged() {
      pet.pipSync();
      // After the daemon's whole state has been read, so the outcome is this goal's.
      if (!Friday.working) Qt.callLater(pet.parcelCheck);
    }
  }
  onGoalIdChanged: { pet.pipStage = 0; pet.pipSync(); }
  Connections {
    target: Config
    function onPetProgressChanged() { pet.pipSync(); if (!Config.petProgress) pet.parcel = false; }
  }
  Item {
    id: pips
    visible: pet.progressOk && pet.pipStage > 0
    width: 43
    height: 11
    anchors { horizontalCenter: hit.horizontalCenter; bottom: hit.top; bottomMargin: 2 }
    Accessible.role: Accessible.StaticText
    Accessible.name: "Working: " + (pet.pipNames[pet.pipStage] || "")
    Repeater {
      model: 3
      Rectangle {
        x: index * 16
        width: 11; height: 11; radius: 6
        color: index < pet.pipStage ? Theme.accent : Theme.surface
        border.width: 2
        border.color: index < pet.pipStage ? Theme.accent : Theme.subtext
      }
    }
  }
  MouseArea { id: pipHover; z: 5; visible: pips.visible; anchors.fill: pips; anchors.margins: -4; hoverEnabled: true }
  Rectangle {
    visible: pips.visible && pipHover.containsMouse
    anchors { horizontalCenter: pips.horizontalCenter; bottom: pips.top; bottomMargin: 4 }
    width: pipTip.implicitWidth + 16
    height: pipTip.implicitHeight + 8
    radius: Theme.round(8)
    color: Theme.surface
    border.width: 1
    border.color: Theme.overlay
    Text { id: pipTip; anchors.centerIn: parent; text: "Working: " + Friday.phase; color: Theme.text; font.pixelSize: 12 }
  }
  Item {
    id: parcelItem
    z: 5
    // Not while a pet card or menu is open: it would sit on the ring's corner.
    visible: pet.progressOk && pet.parcel && !pet.ringShown && !pet.whyShown && !pet.stageOpen && !pet.askShown
      && !pet.cardOpen && !pet.denOpen && !pet.menuOpen
    width: 26
    height: 22
    anchors { right: hit.left; bottom: hit.bottom; rightMargin: 6; bottomMargin: 16 }
    Accessible.role: Accessible.Button
    Accessible.name: "FRIDAY finished: open the answer"
    Accessible.onPressAction: pet.openParcel()
    Rectangle { anchors.fill: parent; radius: 4; color: Theme.surface; border.width: 2; border.color: Theme.accent }
    Rectangle { x: 11; y: 0; width: 4; height: 22; color: Theme.accent }
    Rectangle { x: 0; y: 9; width: 26; height: 4; color: Theme.accent }
    MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: pet.openParcel() }
  }
  function parcelCheck() {
    if (!Friday.working && Config.petProgress && /^completed$/i.test(Friday.lastOutcome)) { pet.parcel = true; pet.parcelAt = Date.now(); }
  }
  function openParcel() { pet.parcel = false; Answer.openFull(); }
  // end of the progress block

  // Anchored ask (switch: pet-bubble). A click opens the box whatever the
  // switch says: it takes one line and runs one command. With the switch on,
  // holding the pet talks through `friday hold`. Nothing here has a
  // timer: the hold uses the pet-ring press timer above.
  readonly property bool bubbleOn: Config.petBubble
  readonly property bool bubbleBlocked: pet.dropBlocked || pet.holding || pet.away
  property bool askOpen: false
  // Far enough left of the pet that the pointer (on the pet at the click) is
  // never under the box: the same rule as the cards.
  property real askGap: 12
  readonly property bool askShown: pet.askOpen && !pet.bubbleBlocked
  // True only between `friday hold start` and `friday hold end`.
  property bool talking: false
  property bool endPending: false
  property int talkSeq: 0
  onBubbleBlockedChanged: if (pet.bubbleBlocked) { pet.stopTalk(); pet.askOpen = false; }
  onVisibleChanged: if (!pet.visible) pet.stopTalk()
  Component.onDestruction: pet.stopTalk()
  Connections {
    target: Config
    function onPetBubbleChanged() { if (!Config.petBubble) pet.stopTalk(); }
  }
  function toggleAsk(px) {
    if (pet.askOpen) { pet.askOpen = false; return; }
    pet.ringOpen = false; pet.whyOpen = false; pet.denOpen = false; pet.unstage();
    pet.askGap = Math.max(12, 200 - px);
    askField.text = "";
    pet.askOpen = true;
    askField.forceActiveFocus();
  }
  // The text is one argument. A leading dash would be read as an option, so
  // such a text gets a space first.
  function sendAsk(t) {
    const q = t.trim();
    if (q === "" || !pet.askShown) return;
    pet.askOpen = false;
    Launch.run(["friday", "ask", q.startsWith("-") ? " " + q : q]);
  }
  // The microphone opens only for a press that is still held when voice is
  // known to be set up; every stop goes through stopTalk.
  function startTalk(seq) {
    if (pet.bubbleBlocked || pet.talking) return;
    pet.talkSeq = seq;
    voiceCmd.running = true;
  }
  function stopTalk() {
    if (!pet.talking) return;
    pet.talking = false;
    // After `hold start` has returned, so the end cannot overtake the start.
    if (holdStart.running) pet.endPending = true;
    else Launch.run(["friday", "hold", "end", "--pet"]);
  }
  Process {
    id: voiceCmd
    command: ["friday", "voice", "status"]
    stdout: StdioCollector {
      onStreamFinished: {
        if (pet.bubbleBlocked || !pet.bubbleOn) return;
        if (!/^Voice: on/.test(text)) { pet.line = "Voice is off: friday voice setup"; bubbleHide.restart(); return; }
        if (!tap.pressed || tap.pressSeq !== pet.talkSeq || tap.moved) return;
        pet.talking = true;
        tap.forceActiveFocus();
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
      if (pet.endPending) { pet.endPending = false; Launch.run(["friday", "hold", "end", "--pet"]); }
    }
  }
  // The listening look: a small microphone on a dimmed pose, still.
  Item {
    id: micMark
    visible: pet.talking
    width: 22
    height: 28
    anchors { horizontalCenter: hit.horizontalCenter; top: hit.top; topMargin: 6 }
    Accessible.role: Accessible.Graphic
    Accessible.name: "Listening"
    Rectangle { anchors.fill: parent; radius: 11; color: Theme.surface; border.width: 2; border.color: Theme.accent }
    Rectangle { x: 7; y: 4; width: 8; height: 12; radius: 4; color: Theme.text }
    Rectangle { x: 10; y: 17; width: 2; height: 4; color: Theme.text }
    Rectangle { x: 6; y: 21; width: 10; height: 2; color: Theme.text }
  }
  Rectangle {
    id: askCard
    visible: pet.askShown
    anchors { right: hit.left; rightMargin: pet.askGap; bottom: hit.bottom }
    width: 320
    height: Theme.px(40) + 24
    radius: Theme.round(16)
    color: Theme.surface
    border.width: 2
    border.color: Theme.accent
    Accessible.role: Accessible.Dialog
    Accessible.name: "Ask FRIDAY"
    Keys.onEscapePressed: pet.askOpen = false
    Rectangle {
      x: 12
      y: 12
      width: parent.width - 24 - askClose.width - 4
      height: Theme.px(40)
      radius: Theme.round(height)
      color: Theme.glassWell
      border.width: askField.activeFocus ? Theme.focusWidth : Theme.borderWidth
      border.color: askField.activeFocus ? Theme.accent : Theme.outline
      TextInput {
        id: askField
        anchors.fill: parent
        anchors.leftMargin: Theme.px(16)
        anchors.rightMargin: Theme.px(16)
        verticalAlignment: TextInput.AlignVCenter
        color: Theme.text
        font.family: Theme.sans
        font.pixelSize: Theme.fontM
        clip: true
        Accessible.role: Accessible.EditableText
        Accessible.name: "Ask FRIDAY"
        Accessible.description: "Press Enter to ask, Escape to close"
        onAccepted: pet.sendAsk(text)
        Keys.onEscapePressed: pet.askOpen = false
        Label {
          anchors.fill: parent
          visible: askField.text === ""
          verticalAlignment: Text.AlignVCenter
          text: "Ask FRIDAY…"
          color: Theme.faint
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
      Accessible.onPressAction: pet.askOpen = false
      Label { anchors.centerIn: parent; text: "✕"; color: closeTap.containsMouse ? Theme.text : Theme.faint }
      MouseArea { id: closeTap; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor; onClicked: pet.askOpen = false }
    }
  }
  // A click away closes the box, sending nothing, and ends a hold. The grab is
  // also what gives the pet the keys (Esc) while it listens.
  HyprlandFocusGrab {
    windows: [pet]
    active: (pet.askShown || pet.talking) && pet.hmon !== null
    onCleared: { pet.askOpen = false; pet.stopTalk(); }
  }
  // end of the bubble block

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
          onClicked: { pet.menuOpen = false; Launch.run(["friday", "private", "off"]); }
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
          onClicked: { pet.menuOpen = false; Launch.run(["friday", "panic"]); }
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
  // pokes it (with pet-ring: a long press pokes, a right click opens the ring);
  // a left click opens the ask box.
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
    // pet-ring: where a press began, whether it moved, and whether it was
    // already a poke (the long press), so its release asks nothing.
    property real pressX: 0
    property real pressY: 0
    property bool moved: false
    property bool longDone: false
    // Which press it is, so a late answer never starts a hold for a later one.
    property int pressSeq: 0
    onPressed: m => { pressX = m.x; pressY = m.y; moved = false; longDone = false; pressSeq++; }
    onReleased: pet.stopTalk()
    onCanceled: pet.stopTalk()
    Keys.onEscapePressed: pet.stopTalk()
    Window.onActiveChanged: if (!Window.active) pet.stopTalk()
    onPositionChanged: m => {
      if (pressed && Math.abs(m.x - pressX) + Math.abs(m.y - pressY) > 8) moved = true;
      if (Config.petGaze) pet.gazeTo = gazeRule.lean(m.x, width);
      if (pet.priv) return;
      const now = Date.now();
      if (now - since > 1500) { path = 0; since = now; }
      if (lastX >= 0) path += Math.abs(m.x - lastX);
      lastX = m.x;
      if (path > 260 && now - lastPet > 20000) {
        path = 0; lastPet = now;
        pet.rouse(false);
        pet.life(["touch", "pet"]);
        if (pet.egg) eggSway.start();
      }
    }
    onExited: { lastX = -1; pet.stopTalk(); }
    // The pointer left the pet: upright again (pet-gaze).
    onContainsMouseChanged: if (!containsMouse) pet.gazeTo = 0
    onClicked: m => {
      if (pet.priv) { pet.menuOpen = !pet.menuOpen; return; }
      if (pet.holding && m.button === Qt.LeftButton) { pet.toggleCard(m.x); return; }
      if (tap.longDone) { tap.longDone = false; return; }
      if (pet.failShown && m.button === Qt.LeftButton) { pet.toggleWhy(); return; }
      pet.rouse(false);
      if (pet.egg) eggSway.start();
      if (m.button === Qt.MiddleButton) { pet.toggleDen(); return; }
      if (m.button === Qt.RightButton) { if (pet.ringOn) pet.toggleRing(); else pet.life(["touch", "poke"]); }
      // Only Hyprland hands the box the keys at once (the focus grab); elsewhere
      // it is there with the switch on.
      else if (!pet.bubbleBlocked && (pet.bubbleOn || pet.hmon !== null)) pet.toggleAsk(m.x);
      else Launch.run(["friday", "ask"]);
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
      Launch.run(["friday", "ask", "@file \"" + path + "\" What is this, in short?"]);
      d.acceptProposedAction();
    }
  }
}
