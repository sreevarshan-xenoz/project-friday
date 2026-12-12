import QtQuick
import Quickshell
import Quickshell.Hyprland

// The pet's drop card (switch: pet-drop), the same one FRIDAY Shell's desktop/Pet.qml
// draws, for the pets of FRIDAY Material and FRIDAY Pop. A drop (files, text or a web
// link) only stages: nothing is read or sent, and the card beside the pet shows what it
// caught (file names, the first 80 characters, or a link's host and path) and what can
// be done with it. Only a click on a button asks, through `friday ask`; the card then
// closes, as it does on Cancel, Esc or a click away. Private mode, panic and a pet that
// steps aside refuse a drop and close an open card. No timer: it exists only while open.
// The wording and the ask commands are FRIDAY Shell's (the static checks compare them).
//
// The pet sets `switchOn` (FridayFeatures.petDrop), `blocked`, the colours and where
// the card sits (anchors, with `gap` as the margin from the pet), and calls `caught(d)`
// from its DropArea. The link reads no desktop's Config and imports no desktop's theme,
// so the colours come in as properties.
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
  property color chipColor: "#303030"
  property color chipTextColor: "#f0f0f0"
  property string fontFamily: ""
  property int fontS: 12
  property real cornerRadius: 16
  // The pet says why when it refuses a link.
  signal refused(string line)

  property string kind: ""
  property var files: []
  property int pick: 0
  property string text: ""
  property string url: ""
  // Far enough left of the pet that the pointer (on the pet at the drop) is
  // never under the card: the same rule as the approval card.
  property real gap: 12
  readonly property bool open: card.kind !== "" && card.switchOn && !card.blocked
  readonly property string path: card.files.length ? card.files[card.pick] : ""
  // What the card says it caught, and only that.
  readonly property string head: card.kind === "files" ? (card.files.length === 1 ? "1 file" : card.files.length + " files")
    : card.kind === "text" ? "Text, " + card.text.length + " characters" : "A web link"
  readonly property string shown: card.kind === "text" ? card.text.replace(/\s+/g, " ").trim().slice(0, 80) + (card.text.replace(/\s+/g, " ").trim().length > 80 ? "..." : "")
    : card.kind === "url" ? card.url.replace(/^https?:\/\//, "").replace(/[?#].*$/, "") : ""

  visible: card.open
  width: 340
  height: col.implicitHeight + 28
  radius: card.cornerRadius
  color: card.surfaceColor
  border.width: 2
  border.color: card.accentColor
  Accessible.role: Accessible.Dialog
  Accessible.name: "Caught: " + card.head
  Keys.onEscapePressed: card.unstage()

  onBlockedChanged: if (card.blocked) card.unstage()
  onSwitchOnChanged: if (!card.switchOn) card.unstage()

  function unstage() {
    card.kind = ""; card.files = []; card.text = ""; card.url = ""; card.pick = 0;
  }
  // kind: files (value: a list of paths), text or url (value: a string); px is
  // where the pointer was on the pet. Nothing is read here.
  function stageDrop(kind, value, px) {
    if (!card.switchOn || card.blocked) return false;
    // A web address, never one with a login in it.
    if (kind === "url" && (!/^https?:\/\/[^\s"]+$/.test(value) || value.replace(/^https?:\/\//, "").split(/[\/?#]/)[0].includes("@"))) { card.refused("I won't take that link"); return false; }
    card.pick = 0;
    card.files = kind === "files" ? value : [];
    card.text = kind === "text" ? value : "";
    card.url = kind === "url" ? value : "";
    card.gap = Math.max(12, 200 - px);
    card.kind = kind;
    cancelChip.forceActiveFocus();
    return true;
  }
  function caught(d) {
    const urls = (d.urls || []).map(String);
    const files = urls.filter(u => u.startsWith("file://")).map(u => decodeURIComponent(u.slice(7)));
    const text = d.hasText ? String(d.text).trim() : "";
    const link = urls.find(u => /^https?:\/\//.test(u)) || (/^https?:\/\/\S+$/.test(text) ? text : "");
    if (files.length) return card.stageDrop("files", files.slice(0, 20), d.x);
    if (link !== "") return card.stageDrop("url", link, d.x);
    if (text !== "") return card.stageDrop("text", text.slice(0, 4000), d.x);
    return false;
  }
  // Each button is one `friday ask`: a file or link through --about, text
  // through --text (the text itself, not the clipboard). The ask box takes the
  // question for Ask...
  function stagedAsk(verb) {
    const q = { summarise: "Summarize this", explain: "Explain this simply", what: "What is this, in short?" };
    const k = card.kind;
    const what = k === "text" ? ["--text", card.text] : ["--about", k === "url" ? card.url : card.path];
    const cmd = ["friday", "ask"].concat(what);
    if (verb !== "ask") cmd.push(q[verb]);
    card.unstage();
    Quickshell.execDetached(cmd);
  }

  // The preview hook (PetDropBus, IPC target petdrop): staged as if it had been dropped.
  Connections {
    target: PetDropBus
    function onStaged(kind, value) { card.stageDrop(kind, kind === "files" ? value.split("\n").filter(l => l !== "") : value, 0); }
  }

  // A click away closes it, asking nothing.
  HyprlandFocusGrab {
    windows: card.hostWindow ? [card.hostWindow] : []
    active: card.open && card.hostWindow !== null && !!Quickshell.env("HYPRLAND_INSTANCE_SIGNATURE")
    onCleared: card.unstage()
  }

  component DropChip: Rectangle {
    id: chip
    property string label: ""
    signal clicked()
    implicitWidth: chipLabel.implicitWidth + 28
    implicitHeight: chipLabel.implicitHeight + 14
    radius: height / 2
    color: chip.activeFocus || chipMouse.containsMouse ? card.accentColor : card.chipColor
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
      color: chip.activeFocus || chipMouse.containsMouse ? card.surfaceColor : card.chipTextColor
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
    id: col
    x: 14
    y: 14
    width: parent.width - 28
    spacing: 8
    Text {
      text: "Caught: " + card.head
      font.family: card.fontFamily
      font.bold: true
      font.pixelSize: card.fontS + 1
      color: card.textColor
    }
    Text {
      visible: card.kind !== "files"
      width: parent.width
      text: card.shown
      wrapMode: Text.WrapAnywhere
      font.family: "monospace"
      font.pixelSize: card.fontS
      color: card.textColor
    }
    // Files: their names; FRIDAY reads one at a time, so click the one you mean.
    Repeater {
      model: card.kind === "files" ? card.files.slice(0, 5) : []
      Text {
        id: nameRow
        required property string modelData
        required property int index
        width: col.width
        text: (nameRow.index === card.pick ? "> " : "  ") + nameRow.modelData.split("/").pop()
        elide: Text.ElideMiddle
        font.family: "monospace"
        font.pixelSize: card.fontS
        font.bold: nameRow.index === card.pick
        color: card.textColor
        Accessible.role: Accessible.Button
        Accessible.name: "Use " + nameRow.modelData.split("/").pop()
        MouseArea {
          anchors.fill: parent
          cursorShape: Qt.PointingHandCursor
          onClicked: card.pick = nameRow.index
        }
      }
    }
    Text {
      visible: card.kind === "files" && card.files.length > 5
      text: "and " + (card.files.length - 5) + " more"
      color: card.subtextColor
      font.family: card.fontFamily
      font.pixelSize: card.fontS
    }
    Text {
      visible: card.kind === "files" && card.files.length > 1
      width: parent.width
      text: "FRIDAY reads one file at a time: the one marked >. Click a name to change it."
      wrapMode: Text.WordWrap
      color: card.subtextColor
      font.family: card.fontFamily
      font.pixelSize: card.fontS
    }
    Text {
      width: parent.width
      text: "Nothing has been read or sent yet."
      wrapMode: Text.WordWrap
      color: card.subtextColor
      font.family: card.fontFamily
      font.pixelSize: card.fontS
    }
    Flow {
      width: parent.width
      spacing: 8
      DropChip { label: "Summarise"; onClicked: card.stagedAsk("summarise") }
      DropChip { visible: card.kind !== "url"; label: "Explain"; onClicked: card.stagedAsk("explain") }
      DropChip { visible: card.kind === "files"; label: "What is this?"; onClicked: card.stagedAsk("what") }
      DropChip { label: "Ask..."; onClicked: card.stagedAsk("ask") }
      DropChip { id: cancelChip; label: "Cancel"; focus: true; onClicked: card.unstage() }
    }
  }
}
