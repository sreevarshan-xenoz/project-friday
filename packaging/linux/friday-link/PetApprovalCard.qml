import QtQuick
import QtQuick.Shapes
import Quickshell
import Quickshell.Hyprland
import Quickshell.Io

// The pet's approval card (switch: pet-approvals), the same one FRIDAY Shell's
// desktop/Pet.qml draws, for the pets of FRIDAY Material and FRIDAY Pop. While FRIDAY
// waits for your OK on a hard stop (spending money, sending as you, deleting or
// overwriting, installing or sudo) `friday` writes the file `confirm-pending`; this card
// watches that one file (no polling) and, once the person opens it (a click on the pet
// or on its envelope), shows the kind of action, the action exactly as FRIDAY gave it,
// Deny (the one that has focus) and Yes. Yes is greyed for 600 ms after the card opens,
// then approves only after an unbroken one-second press with a ring that fills; letting
// go, leaving the button, losing focus, a closed card, private mode or panic starts it
// over. Enter, Space and a plain click never approve. It approves the exact question the
// card showed: the token from the file, checked again by `friday confirm approve <token>`.
// Esc or a click away closes the card and decides nothing. It offers no spoken answer and
// no standing permission. A question answered elsewhere (the notification, the phone, a
// typed yes) or run out empties the file and the card goes. Only the 600 ms arming timer
// below exists, started while the card is open; the hold is one animation that runs only
// while the button is pressed. The wording and the two commands are FRIDAY Shell's (the
// static checks compare them).
//
// The pet sets `switchOn` (FridayFeatures.petApprovals), `blocked` (private mode, panic, a
// hidden or full-screen pet), the colours and where the card sits (anchors, with `gap` as
// the margin from the pet), and opens it with `toggle(px)` from a click on the pet. The
// link reads no desktop's Config and imports no desktop's theme, so the colours come in as
// properties.
Rectangle {
  id: card

  property bool switchOn: false
  property bool blocked: false
  // The window the card lives in, for the click-away grab (Hyprland only).
  property var hostWindow: QsWindow.window
  property color surfaceColor: "#202020"
  property color textColor: "#f0f0f0"
  property color subtextColor: "#b0b0b0"
  property color warnColor: "#e0a030"
  property color raisedColor: "#303030"
  property color overlayColor: "#404040"
  property string fontFamily: ""
  property int fontS: 12
  property real cornerRadius: 16
  // The pet says why when an answer found the question gone or changed.
  signal said(string line)

  readonly property string stateDir: (Quickshell.env("XDG_STATE_HOME") || Quickshell.env("HOME") + "/.local/state") + "/friday"
  // `confirm-pending` holds the wait folder, the action (as many lines as it has), who
  // waits, the kind of hard stop (spend, send, delete, install, or empty) and a token that
  // binds an approval to this exact question; `friday` empties it however the question ends.
  property string dir: ""
  property string action: ""
  property string kind: ""
  property string token: ""
  // A card whose answer was already gone when Deny was pressed (a stale file from a
  // killed ask): hidden until the file changes.
  property string dismissedDir: ""
  property bool cardOpen: false
  // How far left of the pet the card sits: the pointer is on the pet when it opens, so
  // the card starts at least 200 px from it.
  property real gap: 12
  readonly property bool holding: card.switchOn && card.dir !== "" && card.dir !== card.dismissedDir && !card.blocked
  readonly property bool open: card.cardOpen && card.holding
  readonly property var kindLabels: ({ spend: "Spend", send: "Send as you", delete: "Delete or overwrite", install: "Install or sudo" })
  readonly property string kindText: card.kindLabels[card.kind] || "Asks first"
  // Yes can be held only once the card has been open for 600 ms (a click that carried
  // over from opening it cannot approve), and starts over whenever the question under the
  // card changes or the card closes.
  property bool armed: false
  // A safety, not decoration: one second of real time, whatever the motion setting.
  readonly property int holdMs: 1000

  visible: card.open
  width: 380
  height: cardCol.implicitHeight + 28
  radius: card.cornerRadius
  color: card.surfaceColor
  border.width: 2
  border.color: card.warnColor
  Accessible.role: Accessible.Dialog
  Accessible.name: "Approval waiting: " + card.kindText
  // Esc closes it, deciding nothing (keys arrive only while it is open).
  Keys.onEscapePressed: card.cardOpen = false
  // Losing focus, like letting go, starts the hold over.
  Window.onActiveChanged: if (!Window.active) card.rearmHold()

  onHoldingChanged: if (!card.holding) card.cardOpen = false
  function rearm() {
    holdAnim.stop();
    yesBtn.fill = 0;
    card.armed = false;
    armTimer.stop();
    if (card.cardOpen && card.holding) armTimer.start();
  }
  function rearmHold() { holdAnim.stop(); yesBtn.fill = 0; }
  onCardOpenChanged: card.rearm()
  onTokenChanged: card.rearm()
  onDirChanged: card.rearm()
  onActionChanged: card.rearm()
  onKindChanged: card.rearm()
  Timer {
    id: armTimer
    interval: 600
    repeat: false
    onTriggered: card.armed = true
  }

  // lines: wait folder, the action (as many lines as it has), who waits, the kind of hard
  // stop (or empty) and the token.
  function readApproval(txt) {
    const l = txt.split("\n");
    if (l.length && l[l.length - 1] === "") l.pop();
    if (l.length < 5 || l[0].trim() === "" || !/^[0-9a-f]{32}$/.test(l[l.length - 1].trim())) {
      card.dir = ""; card.action = ""; card.kind = ""; card.token = "";
      return;
    }
    card.dir = l[0].trim();
    card.token = l[l.length - 1].trim();
    card.kind = l[l.length - 2].trim();
    card.action = l.slice(1, l.length - 3).join("\n");
  }
  FileView {
    path: card.stateDir + "/confirm-pending"
    watchChanges: true
    printErrors: false
    onFileChanged: reload()
    onLoaded: card.readApproval(text())
    onLoadFailed: card.readApproval("")
  }

  function toggle(px) {
    if (card.cardOpen) { card.cardOpen = false; return; }
    if (!card.holding) return;
    card.gap = Math.max(12, 200 - px);
    card.cardOpen = true;
    denyChip.forceActiveFocus();
  }
  // Deny is `friday confirm deny`, the same cancel as a typed "cancel".
  Process {
    id: denyCmd
    command: ["friday", "confirm", "deny"]
    onExited: code => { if (code !== 0) card.said("that one was already answered"); }
  }
  function deny() {
    card.dismissedDir = card.dir;
    card.cardOpen = false;
    denyCmd.running = true;
  }
  // Yes is `friday confirm approve <token>`: the same run a typed yes gives, for the exact
  // question the card showed; it refuses (exit 3) when that changed, and the pet then
  // holds the new one.
  Process {
    id: approveCmd
    onExited: code => {
      if (code === 3) { card.dismissedDir = ""; card.said("that action changed; look again"); }
      else if (code !== 0) card.said("that one was already answered");
    }
  }
  function approve() {
    if (!card.holding || !card.cardOpen || !card.armed || card.token === "") return;
    approveCmd.command = ["friday", "confirm", "approve", card.token];
    card.dismissedDir = card.dir;
    card.cardOpen = false;
    approveCmd.running = true;
  }
  // A click away closes the card, deciding nothing.
  HyprlandFocusGrab {
    windows: card.hostWindow ? [card.hostWindow] : []
    active: card.open && card.hostWindow !== null && !!Quickshell.env("HYPRLAND_INSTANCE_SIGNATURE")
    onCleared: card.cardOpen = false
  }

  component DenyChip: Rectangle {
    id: chip
    property string label: ""
    signal clicked()
    implicitWidth: chipLabel.implicitWidth + 28
    implicitHeight: chipLabel.implicitHeight + 14
    radius: height / 2
    color: chip.activeFocus || chipMouse.containsMouse ? card.warnColor : card.raisedColor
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
      color: chip.activeFocus || chipMouse.containsMouse ? card.surfaceColor : card.textColor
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
      border.color: card.warnColor
      Text {
        id: kindLabel
        anchors.centerIn: parent
        text: card.kindText
        font.family: card.fontFamily
        font.bold: true
        font.pixelSize: card.fontS
        color: card.textColor
      }
    }
    Text {
      text: "FRIDAY wants to run:"
      color: card.subtextColor
      font.family: card.fontFamily
      font.pixelSize: card.fontS
    }
    // The action exactly as FRIDAY gave it; long ones scroll, and say so.
    Flickable {
      id: actionFlick
      width: parent.width
      height: Math.min(actionText.implicitHeight, 150)
      contentHeight: actionText.implicitHeight
      clip: true
      boundsBehavior: Flickable.StopAtBounds
      Text {
        id: actionText
        width: parent.width
        text: card.action
        wrapMode: Text.WrapAnywhere
        verticalAlignment: Text.AlignTop
        font.family: "monospace"
        font.pixelSize: card.fontS
        color: card.textColor
      }
    }
    Text {
      visible: actionFlick.contentHeight > actionFlick.height
      text: "More below: scroll to read all of it"
      color: card.warnColor
      font.family: card.fontFamily
      font.pixelSize: card.fontS
    }
    Row {
      spacing: 12
      DenyChip {
        id: denyChip
        label: "Deny"
        focus: true
        onClicked: card.deny()
      }
      // Yes: greyed for 600 ms, then a one-second press with a ring that fills. Not a Tab
      // stop, and no key presses it.
      Rectangle {
        id: yesBtn
        property real fill: 0
        width: yesRow.implicitWidth + 28
        height: Math.max(32, yesRow.implicitHeight + 10)
        radius: height
        color: card.raisedColor
        opacity: card.armed ? 1 : 0.45
        border.width: 2
        border.color: card.armed ? card.warnColor : card.subtextColor
        Accessible.role: Accessible.Button
        Accessible.name: "Hold for one second to approve"
        Rectangle {
          x: 0
          y: 0
          width: parent.width * yesBtn.fill
          height: parent.height
          radius: parent.radius
          color: card.warnColor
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
              strokeColor: card.overlayColor
              strokeWidth: 3
              fillColor: "transparent"
              PathAngleArc { centerX: 11; centerY: 11; radiusX: 8; radiusY: 8; startAngle: 0; sweepAngle: 360 }
            }
            ShapePath {
              strokeColor: card.warnColor
              strokeWidth: 3
              fillColor: "transparent"
              capStyle: ShapePath.RoundCap
              PathAngleArc { centerX: 11; centerY: 11; radiusX: 8; radiusY: 8; startAngle: -90; sweepAngle: 360 * yesBtn.fill }
            }
          }
          Text {
            anchors.verticalCenter: parent.verticalCenter
            text: "Yes"
            font.family: card.fontFamily
            font.bold: true
            font.pixelSize: card.fontS + 1
            color: card.textColor
          }
          Text {
            anchors.verticalCenter: parent.verticalCenter
            text: "hold to approve"
            font.family: card.fontFamily
            font.pixelSize: card.fontS
            color: card.subtextColor
          }
        }
        // Only a press that starts after arming counts; it runs only while the button is
        // held, and every other way out starts it over.
        NumberAnimation {
          id: holdAnim
          target: yesBtn
          property: "fill"
          from: 0
          to: 1
          duration: card.holdMs
          onFinished: card.approve()
        }
        MouseArea {
          id: yesMouse
          anchors.fill: parent
          hoverEnabled: true
          cursorShape: card.armed ? Qt.PointingHandCursor : Qt.ForbiddenCursor
          onPressed: { if (card.armed && card.cardOpen && card.holding) holdAnim.restart(); }
          onReleased: card.rearmHold()
          onCanceled: card.rearmHold()
          onExited: card.rearmHold()
        }
      }
    }
    Text {
      width: parent.width
      text: "Hold Yes for one second to approve. Esc closes this and decides nothing."
      wrapMode: Text.WordWrap
      verticalAlignment: Text.AlignTop
      color: card.subtextColor
      font.family: card.fontFamily
      font.pixelSize: card.fontS
    }
  }
}
