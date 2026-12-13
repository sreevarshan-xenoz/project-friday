import QtQuick

// The plain data of a living Cookie (switch: pet-living), for the pets of FRIDAY Material
// and FRIDAY Pop: the sheet geometry table, which sheet is drawn, and the stage, tricks and
// scarf `friday-ctl pet` reports (the pet hands it the life answer it already asks for; no
// poll). The table, babyK and babyClosed are FRIDAY Shell's desktop/Pet.qml's, copied (a
// static check keeps them equal; Shell does not import this file). It draws nothing, runs
// nothing and has no timer; it imports no desktop's Config or theme.
QtObject {
  id: life

  // What the pet hands in: whether it lives (switch on, Cookie), its species, the move that
  // plays (and whether a sheet is playing it, or the pet shows one still frame), asleep,
  // private and facing left.
  property bool active: false
  property string species: ""
  property string move: ""
  property bool moving: false
  property bool asleep: false
  property bool priv: false
  property bool facingLeft: false

  // What the engine says: "baby" or "teen", the tricks it has learned (in the order it
  // learns them), the scarf. Until it answers, it is the teen it was.
  property string stage: "teen"
  property var tricks: []
  property bool scarf: false
  function read(l) {
    life.stage = l.stage || "teen";
    life.tricks = l.tricks || [];
    life.scarf = !!l.scarf;
  }
  readonly property bool baby: active && stage === "baby"
  readonly property bool wearsScarf: active && !baby && scarf
  // Facing left (after a walk that way): the sheet is mirrored about the cat's own centre.
  readonly property bool flip: active && facingLeft
  // A baby's frame with the eyes closed (asleep or private).
  readonly property int babyClosed: 44
  // How big the baby is drawn, against the teen.
  readonly property real babyK: 0.72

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

  // The sheet a move plays: a baby has its idle sheet for every state; a sleeping teen
  // shows the sleep sheet (still, or a breath).
  readonly property string sheet: species === "off" ? "" : active && baby ? "baby/idle"
    : priv ? "idle"
    : active && asleep && (move === "" || move === "sleep") ? "sleep" : (move || "idle")
  // The sheet shown between moves (one still frame of it).
  readonly property string stillSheet: species === "off" ? "" : active && baby ? "baby/idle"
    : active && asleep && !priv ? "sleep" : "idle"
  // The sheet on screen, and the cell it needs.
  readonly property string shown: moving ? sheet : stillSheet
  readonly property var g: active ? (geoms[shown] || std) : std
}
