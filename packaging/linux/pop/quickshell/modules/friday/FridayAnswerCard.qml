import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Quickshell
import Quickshell.Services.Pipewire
import qs.modules.common
import qs.modules.common.widgets
import qs.modules.friday.link

// FRIDAY's answers as a Pop card under the bar, built the way the shell's own cards are (a
// header plate with the halftone and the stage-light bands, keycap buttons, the outline, the
// cream ring and the hard shadow) and opened and closed with its pop-up and swallow motion
// (FridayPopWindow.qml). It starts as a small card while FRIDAY works or listens (held
// Super+Y), grows as the answer streams in, and opens into the answer with what to do with
// it: copy, type it into the window you were in, follow up, the full answer, ask again, say
// it was wrong. Esc, the close key or a quiet minute (unless the pointer is on it) puts it
// away. It never takes the keyboard from your window until you click into it. Fed only by
// the link's Answer and Friday singletons; it sends nothing itself. Loaded by FridayHost only
// while there is something to show. New in FRIDAY Pop; not part of upstream.
FridayPopWindow {
  id: win

  readonly property var mt: Theme.of(win)

  readonly property bool answering: Answer.state === "answer"
  readonly property bool listening: Answer.state === "listening"
  readonly property bool streaming: Answer.state === "working" && Answer.body !== ""
  readonly property bool priv: Answer.isPrivateOrLocal(Answer.meta)
  readonly property bool failed: win.answering && !Answer.ok
  readonly property real maxBody: win.roomHeight - 250

  open: Answer.visible
  edge: "top"
  contentWidth: 540
  contentHeight: card.height + 4
  windowNamespace: "sekaipop-friday-answer"
  takesKeyboard: win.answering

  // The plate's colours say what kind of answer it is: the theme's pair, pink when it failed,
  // lavender for a private one or one that never left this computer.
  readonly property color plateTop: win.failed ? "#FFB3D1" : win.priv ? "#D9CCF5" : mt.accentMint
  readonly property color plateBottom: win.failed ? "#FF6F9C" : win.priv ? "#B39DDB" : mt.accentCyan

  Pill {
    id: card

    readonly property real wantW: win.answering ? 540 : win.streaming ? 500 : win.listening ? 380 : 420
    readonly property real pad: 16

    anchors.horizontalCenter: parent.horizontalCenter
    y: 0
    width: wantW
    height: col.implicitHeight + 2 * pad + mt.shadowOffset
    cornerRadius: mt.radiusOuter + 8
    ringWidth: mt.borderWidth
    innerRing: mt.cardRing
    fillColor: mt.surface
    clip: false
    Behavior on width { enabled: FridayTheme.motion; NumberAnimation { duration: 180; easing.type: Easing.OutCubic } }

    property bool followUpOpen: false
    property bool memoriesOpen: false
    property bool moreOpen: false
    property bool wrongNoted: false
    readonly property bool showWrongRetry: wrongNoted && FridayFeatures.on("wrong-retry-button") && Answer.ok && Answer.canTryAnother

    Accessible.role: Accessible.Dialog
    Accessible.name: Answer.goal !== "" ? "FRIDAY: " + Answer.goal : "FRIDAY"
    Accessible.description: win.answering ? (Answer.ok ? "Answer ready" : "Something went wrong")
      : win.listening ? "Listening" : "Working"

    HoverHandler { id: hover }
    Item {
      anchors.fill: parent
      focus: true
      Keys.onEscapePressed: Answer.close()
    }

    // Put the answer away after a quiet minute; never while it is being read.
    Timer {
      id: quiet
      interval: Answer.ok ? 60000 : 90000
      running: win.answering && !hover.hovered && !followUp.input.activeFocus && followUp.text === ""
      onTriggered: Answer.dismiss()
    }
    Connections {
      target: Answer
      function onSerialChanged() {
        card.followUpOpen = false; card.memoriesOpen = false; card.moreOpen = false; card.wrongNoted = false;
        quiet.restart();
      }
    }

    ColumnLayout {
      id: col
      x: card.pad
      y: card.pad
      width: card.width - 2 * card.pad
      spacing: 10

      // The header plate: the mark in the state FRIDAY is in, the question, and the way out.
      SekaiPlate {
        id: plate
        Layout.fillWidth: true
        implicitHeight: 62 + mt.shadowOffset
        Layout.preferredHeight: 62 + mt.shadowOffset
        colorTop: win.plateTop
        colorBottom: win.plateBottom
        cornerRadius: 16
        dotCorner: "tr"

        FridayMark {
          id: mark
          x: 12
          anchors.verticalCenter: parent.verticalCenter
          size: 38
          mode: win.listening ? "listening"
            : win.answering ? (Friday.speaking ? "speaking" : Answer.ok ? "ready" : "stopped")
            : "working"
        }
        Text {
          anchors.left: mark.right
          anchors.leftMargin: 12
          anchors.right: keys.left
          anchors.rightMargin: 8
          anchors.verticalCenter: parent.verticalCenter
          wrapMode: Text.Wrap
          maximumLineCount: 2
          elide: Text.ElideRight
          color: mt.colBorder
          font.family: mt.fontFamily
          font.pixelSize: 17
          font.weight: Font.ExtraBold
          font.styleName: mt.fontStyleBold
          text: win.answering ? Answer.goal
            : win.listening ? "Listening… " + Answer.listenHint
            : (Answer.goal ? "Working on: " + Answer.goal : "Working…")
          Accessible.role: Accessible.StaticText
          Accessible.name: text
        }
        Row {
          id: keys
          anchors.right: parent.right
          anchors.rightMargin: 12
          anchors.verticalCenter: parent.verticalCenter
          spacing: 6
          FridayKey {
            visible: Answer.state === "working"
            compact: true
            icon: "stop"
            Accessible.name: "Stop"
            onClicked: Friday.cancel()
          }
          FridayKey {
            visible: win.answering
            compact: true
            icon: "close"
            Accessible.name: "Close (Esc)"
            onClicked: Answer.close()
          }
        }
      }

      // Private mode and local-only answers say so.
      Row {
        visible: win.priv && (win.answering || Friday.privateMode)
        spacing: 6
        MaterialIcon { anchors.verticalCenter: parent.verticalCenter; name: "lock"; size: 14; color: mt.inkSub }
        Text {
          anchors.verticalCenter: parent.verticalCenter
          text: Friday.privateMode ? "Private: nothing leaves this computer" : "Answered on this computer"
          color: mt.inkSub
          font.family: mt.fontFamily
          font.pixelSize: 12
          font.weight: Font.DemiBold
        }
      }

      // The microphone's level while FRIDAY listens (switch: mic-level). A muted one says so.
      PwObjectTracker { objects: [Pipewire.defaultAudioSource] }
      Rectangle {
        id: micBar
        readonly property bool on: win.listening && FridayFeatures.on("mic-level")
        readonly property bool micMuted: Pipewire.defaultAudioSource?.audio?.muted ?? false
        Layout.fillWidth: true
        Layout.preferredHeight: 8
        visible: on && !micMuted
        radius: 4
        color: Qt.rgba(mt.colBorder.r, mt.colBorder.g, mt.colBorder.b, 0.12)
        Rectangle {
          height: parent.height
          radius: 4
          width: Math.max(8, parent.width * Math.min(1, peak.peak * 1.6))
          color: mt.accentCyan
          Behavior on width { enabled: FridayTheme.motion; NumberAnimation { duration: 90 } }
        }
        PwNodePeakMonitor {
          id: peak
          node: Pipewire.defaultAudioSource
          // Only a card that is listening on screen runs the meter.
          enabled: micBar.on && win.visible && !micBar.micMuted
        }
      }
      Text {
        visible: micBar.on && micBar.micMuted
        text: "Your microphone is muted"
        color: "#c0305a"
        font.family: mt.fontFamily
        font.pixelSize: 12
        font.weight: Font.DemiBold
      }

      // What went with the question, before the first word (the CLI has already masked
      // anything secret in it; the card shows it as it comes).
      Text {
        Layout.fillWidth: true
        visible: Answer.state === "working" && Answer.receipt !== ""
        text: "Sent: " + Answer.receipt
        color: mt.inkSub
        font.family: mt.fontFamily
        font.pixelSize: 12
        wrapMode: Text.Wrap
      }

      // The answer: the tail while it streams, all of it (scrollable) after.
      Flickable {
        id: flick
        Layout.fillWidth: true
        Layout.preferredHeight: Math.min(answerText.implicitHeight, win.answering ? win.maxBody : 140)
        visible: Answer.body !== ""
        contentHeight: answerText.implicitHeight
        clip: true
        boundsBehavior: Flickable.StopAtBounds
        ScrollBar.vertical: ScrollBar { policy: ScrollBar.AsNeeded; width: 6 }
        contentY: win.answering ? 0 : Math.max(0, contentHeight - height)

        Text {
          id: answerText
          width: flick.width - 10
          text: Answer.body
          textFormat: win.answering ? Text.MarkdownText : Text.PlainText
          wrapMode: Text.Wrap
          verticalAlignment: Text.AlignTop
          color: mt.ink
          font.family: mt.fontFamily
          font.pixelSize: 15
          lineHeight: 1.15
          onLinkActivated: link => Qt.openUrlExternally(link)
          Accessible.role: Accessible.StaticText
          Accessible.name: Answer.body
          Accessible.description: win.answering ? "FRIDAY's answer" : "FRIDAY's answer, still arriving"
        }
      }

      Text {
        Layout.fillWidth: true
        visible: win.answering && Answer.meta !== ""
        text: Answer.meta
        color: mt.inkSub
        font.family: mt.fontFamily
        font.pixelSize: 12
        wrapMode: Text.Wrap
      }

      Flow {
        Layout.fillWidth: true
        visible: win.answering
        spacing: 8

        FridayKey { visible: Answer.body !== ""; icon: "content_copy"; text: "Copy"; onClicked: Answer.copy() }
        // Each code block in the answer, copied on its own.
        Repeater {
          model: win.answering ? Answer.codeBlocks.length : 0
          FridayKey {
            required property int index
            icon: "code"
            text: Answer.codeBlocks.length > 1 ? "Copy code " + (index + 1) : "Copy code"
            onClicked: Answer.copyCode(index)
          }
        }
        FridayKey { visible: Answer.ok; icon: "keyboard"; text: "Type it"; onClicked: Answer.typeIt() }
        FridayKey {
          visible: Answer.ok
          icon: "reply"
          text: "Follow up"
          lit: card.followUpOpen
          onClicked: { card.followUpOpen = true; followUp.input.forceActiveFocus(); }
        }
        FridayKey {
          visible: FridayFeatures.on("keep-earlier-answer") && Answer.hasEarlier
          icon: "undo"
          text: Answer.showingEarlier ? "Newer answer" : "Earlier answer"
          onClicked: { Answer.toggleEarlier(); quiet.restart(); }
        }
        FridayKey { visible: card.moreOpen; icon: "document_text"; text: "Full answer"; onClicked: Answer.openFull() }
        FridayKey {
          visible: card.moreOpen || !Answer.ok
          icon: "refresh"
          lit: !Answer.ok
          text: "Ask again"
          onClicked: { Answer.askAgain(); Answer.dismiss(); }
        }
        FridayKey {
          visible: card.moreOpen && FridayFeatures.on("look-again") && Answer.ok && Answer.mode === "--screen" && Answer.usedWindowText
          icon: "screencast"
          text: "Look again"
          onClicked: Answer.lookAgain()
        }
        FridayKey {
          visible: card.moreOpen && Answer.goal !== ""
          enabled: !card.wrongNoted
          icon: "dislike"
          text: card.wrongNoted ? "Thanks, noted" : "That was wrong"
          onClicked: {
            if (card.wrongNoted) return;
            Answer.markWrong();
            if (FridayFeatures.on("wrong-retry-button") && Answer.ok && Answer.canTryAnother) {
              card.wrongNoted = true;
              quiet.restart();
            } else {
              Answer.dismiss();
            }
          }
        }
        FridayKey {
          visible: card.showWrongRetry
          lit: true
          icon: "refresh"
          text: "Try a better model"
          onClicked: { Answer.tryAnother(); Answer.dismiss(); }
        }
        FridayKey {
          visible: card.moreOpen && Answer.ok && Answer.canTryAnother && !card.showWrongRetry
          icon: "refresh"
          text: "Try another model"
          onClicked: { Answer.tryAnother(); Answer.dismiss(); }
        }
        FridayKey {
          // A finished answer's: never the last one's while a new one works.
          visible: card.moreOpen && win.answering && Answer.memories.length > 0 && FridayFeatures.on("memories-used")
          icon: "magic_stick"
          text: "Used " + Answer.memories.length + (Answer.memories.length === 1 ? " memory" : " memories")
          lit: card.memoriesOpen
          onClicked: card.memoriesOpen = !card.memoriesOpen
        }
        FridayKey { icon: card.moreOpen ? "expand_less" : "more_horiz"; text: card.moreOpen ? "Less" : "More"; onClicked: card.moreOpen = !card.moreOpen }
      }

      Text {
        Layout.fillWidth: true
        visible: win.answering
        text: card.followUpOpen ? "Enter asks · Esc closes" : "Esc closes"
        color: mt.inkSub
        font.family: mt.fontFamily
        font.pixelSize: 11
      }

      ColumnLayout {
        Layout.fillWidth: true
        visible: win.answering && card.memoriesOpen && Answer.memories.length > 0 && FridayFeatures.on("memories-used")
        spacing: 6
        Repeater {
          model: Answer.memories
          RowLayout {
            required property int index
            required property string modelData
            Layout.fillWidth: true
            spacing: 8
            Text {
              Layout.fillWidth: true
              text: modelData
              elide: Text.ElideRight
              color: mt.inkSub
              font.family: mt.fontFamily
              font.pixelSize: 12
            }
            FridayKey { compact: true; text: "Forget"; Accessible.name: "Forget memory: " + modelData; onClicked: Answer.forgetMemory(index) }
          }
        }
      }

      FridayAskField {
        id: followUp
        Layout.fillWidth: true
        visible: card.followUpOpen
        placeholder: "Ask a follow-up about this answer…"
        onAccepted: text => { Answer.followUp(text); Answer.dismiss(); }
        onEscaped: Answer.close()
      }
    }
  }
}
