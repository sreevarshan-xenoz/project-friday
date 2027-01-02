import QtQuick
import QtQuick.Layouts
import Quickshell
import Quickshell.Services.Pipewire
import Quickshell.Wayland
import qs.common
import qs.components
import qs.services
import qs.link

// FRIDAY's answers, in one surface under the middle of the bar (above the
// dock) on the focused screen. It starts as a small pill while FRIDAY works,
// grows as the answer streams in, and opens into a card with the answer and
// what to do with it: copy, type it into the window you were in, ask a
// follow-up, open the full answer, ask again. It springs a little as it grows
// and settles quickly as it shrinks. Esc, the close button or a quiet minute
// (unless the pointer is on it) puts it away.
// A point ask (`friday ask --point`) gives the answer an anchor, the control
// it was about: the pill then sits next to that control (below it, above it
// when there is no room), on the screen that holds it. Without an anchor it
// is under the bar as always.
PanelWindow {
  id: win

  required property ShellScreen modelData
  screen: modelData
  // The control a point ask was about, in this screen's own coordinates, and
  // whether it is on this screen. With an anchor the window covers the screen
  // (only the card takes input: see the mask) so the card can sit anywhere on it.
  readonly property bool anchored: Answer.anchored
  readonly property real ax: Answer.anchorRect.x - modelData.x
  readonly property real ay: Answer.anchorRect.y - modelData.y
  readonly property bool anchorHere: anchored && ax + Answer.anchorRect.width > 0 && ay + Answer.anchorRect.height > 0
                                     && ax < modelData.width && ay < modelData.height
  readonly property bool onThisScreen: anchored ? anchorHere : Shell.focusedScreen() === modelData.name
  // An open panel takes the same place: the card waits and is back when it closes.
  readonly property bool panelOpen: Shell.drawer !== "" && Shell.screen === modelData.name
  visible: (Answer.visible || card.height > 1) && onThisScreen && !panelOpen

  anchors {
    top: anchored || !Theme.barAtBottom
    bottom: anchored || Theme.barAtBottom
    left: anchored
    right: anchored
  }
  margins {
    top: anchored || Theme.barAtBottom ? 0 : Theme.barReach + Theme.gap
    bottom: anchored || !Theme.barAtBottom ? 0 : Theme.barReach + Theme.gap
  }
  // Eclipse: a panel across the foot of the screen, lined up with the windows.
  readonly property bool panel: Theme.eclipseStyle && !anchored
  implicitWidth: panel ? modelData.width - 2 * Theme.gap : Math.min(Theme.px(720), modelData.width)
  implicitHeight: Math.round(modelData.height * 0.7)
  exclusionMode: ExclusionMode.Ignore
  color: "transparent"
  WlrLayershell.namespace: "friday-answer"
  WlrLayershell.layer: WlrLayer.Overlay
  // Focus only on a click, so an answer never takes the keyboard from your app.
  WlrLayershell.keyboardFocus: answering ? WlrKeyboardFocus.OnDemand : WlrKeyboardFocus.None
  mask: Region { item: card }

  readonly property bool answering: Answer.state === "answer"
  readonly property bool streaming: Answer.state === "working" && Answer.body !== ""
  readonly property real maxBody: implicitHeight - Theme.px(150)

  // The size it is heading for; `morph` animates there. Only the first
  // opening springs; while text streams in it follows quickly and plainly,
  // so the card doesn't bounce on every new line.
  readonly property real targetW: panel ? implicitWidth : Math.min(implicitWidth, Theme.px(!Answer.visible ? 300 : answering ? 640 : streaming ? 560 : 380))
  readonly property real targetH: !Answer.visible ? 0 : Math.max(content.implicitHeight, ring.visible ? ring.implicitHeight : 0) + 2 * Theme.px(14)
  // The panel is always full width: only its height moves.
  onTargetWChanged: {
    if (panel) { widthAnim.stop(); card.width = targetW; }
    else morph(widthAnim, card.width, targetW);
  }
  onTargetHChanged: morph(heightAnim, card.height, targetH)

  function morph(anim, from, to) {
    anim.stop();
    anim.from = from;
    anim.to = to;
    const opening = from < 2 && to > from;
    anim.easing.type = opening && !Theme.unfold && !panel ? Theme.spring : to > from ? Theme.easing : Easing.OutQuart;
    anim.easing.overshoot = 1.1;
    anim.duration = Theme.unfold && (opening || to < 2) ? Theme.unfoldMs
      : opening ? Theme.slow : win.streaming ? Theme.fast : Theme.medium;
    anim.start();
  }

  NumberAnimation { id: widthAnim; target: card; property: "width" }
  NumberAnimation { id: heightAnim; target: card; property: "height" }

  Rectangle {
    id: card
    width: win.panel ? win.implicitWidth : Theme.px(300)
    height: 0
    // Centred under the bar; with an anchor, centred on the control (kept on
    // the screen), below it, or above when the card would run off the bottom.
    x: win.anchored
       ? Math.max(Theme.px(6), Math.min(win.ax + Answer.anchorRect.width / 2 - width / 2, parent.width - width - Theme.px(6)))
       : (parent.width - width) / 2
    readonly property bool above: win.anchored
      && win.ay + Answer.anchorRect.height + Theme.px(10) + win.targetH > parent.height - Theme.px(6)
    y: win.anchored
       ? Math.max(Theme.px(6), above ? win.ay - Theme.px(10) - height : win.ay + Answer.anchorRect.height + Theme.px(10))
       : (Theme.barAtBottom ? parent.height - height : 0)
    radius: Theme.sharp ? 3 : Math.min(Theme.radius + 6, height / 2)
    // Aperture: the panel is a ChamferShape; this only gives it its size.
    color: Theme.chamfer > 0 ? "transparent" : Theme.glass
    border.width: Theme.chamfer > 0 ? 0 : Theme.borderWidth
    border.color: Answer.ok ? Theme.glassEdge : Theme.error
    clip: true
    focus: true
    Keys.onEscapePressed: Answer.close()
    // A screen reader hears the card as a dialog named for the question, and
    // its state (listening, working, answered) as the description.
    Accessible.role: Accessible.Dialog
    Accessible.name: Answer.goal !== "" ? "FRIDAY: " + Answer.goal : "FRIDAY"
    Accessible.description: win.answering ? (Answer.ok ? "Answer ready" : "Something went wrong")
      : Answer.state === "listening" ? "Listening" : "Working"
    opacity: Theme.unfold ? unfolded : Answer.visible ? 1 : Math.min(1, height / 40)
    // Aperture: 0 to 1 on open and back on close, driving a scale and fade
    // from the top centre; it only moves when the card opens or closes.
    property real unfolded: Answer.visible ? 1 : 0
    Behavior on unfolded { NumberAnimation { duration: Theme.unfoldMs; easing.type: Theme.easing } }
    transformOrigin: Item.Top
    scale: Theme.unfold ? 0.92 + 0.08 * unfolded : 1
    property bool followUpOpen: false
    property bool memoriesOpen: false
    // The everyday chips show; the rest wait behind "More".
    property bool moreOpen: false
    property bool wrongNoted: false
    readonly property bool showWrongRetry: wrongNoted
      && Config.featureOn("wrong-retry-button")
      && Answer.ok
      && Answer.canTryAnother

    ChamferShape {
      anchors.fill: parent
      visible: Theme.chamfer > 0
      edge: Answer.ok ? Theme.glassEdge : Theme.error
      borderWidth: Theme.borderWidth
      highlight: true
      accentCorner: Answer.ok ? "tr" : ""
    }

    HoverHandler { id: hover }

    EclipseRing {
      id: ring
      visible: win.panel && win.implicitWidth >= Theme.px(900)
      anchors { right: parent.right; rightMargin: Theme.px(28); verticalCenter: parent.verticalCenter }
      opacity: content.opacity
    }

    // Put the answer away after a quiet minute; never while it's being read.
    Timer {
      id: quiet
      interval: Answer.ok ? 60000 : 90000
      running: win.answering && !hover.hovered && !followUp.activeFocus && followUp.text === ""
      onTriggered: Answer.dismiss()
    }
    Connections {
      target: Answer
      function onSerialChanged() { card.followUpOpen = false; card.memoriesOpen = false; card.moreOpen = false; card.wrongNoted = false; followUp.text = ""; quiet.restart(); }
    }

    ColumnLayout {
      id: content
      x: Theme.px(18)
      y: Theme.px(14)
      // The panel: lines no longer than reads well, and room for the ring.
      width: win.panel ? Math.min(Theme.px(900), card.width - 2 * Theme.px(18) - (ring.visible ? ring.width + Theme.px(18) : 0)) : card.width - 2 * Theme.px(18)
      spacing: 10
      opacity: card.height > 30 ? 1 : 0
      Behavior on opacity { NumberAnimation { duration: Theme.fast } }

      RowLayout {
        Layout.fillWidth: true
        spacing: 10

        Orb {
          visible: Config.featureOn("status-orb") && win.answering && !Friday.speaking
          size: Theme.px(20)
          mode: Answer.ok ? "ready" : "stopped"
        }
        // Listening, thinking and speaking: ribbons of light that flow like a voice.
        Aura {
          visible: Config.featureOn("status-orb") && (!win.answering || Friday.speaking)
          size: Theme.px(30)
          mode: win.answering ? "speaking" : Answer.state === "listening" ? "listening" : "working"
          primary: Theme.accent
          secondary: Theme.signal
        }
        Label {
          Layout.fillWidth: true
          Accessible.role: Accessible.StaticText
          Accessible.name: text
          text: win.answering ? Answer.goal
            : Answer.state === "listening" ? "Listening… " + Answer.listenHint
            : (Answer.goal ? "Working on: " + Answer.goal : "Working…")
          font.pixelSize: Theme.fontM
          font.weight: Font.DemiBold
          color: win.answering && !Answer.ok ? Theme.error : Theme.text
        }
        IconButton {
          visible: win.answering
          icon: Icons.close
          size: Theme.px(26)
          tooltip: "Close (Esc)"
          onClicked: Answer.close()
        }
        IconButton {
          visible: Answer.state === "working"
          icon: Icons.stop
          size: Theme.px(26)
          tooltip: "Stop"
          Accessible.description: "Stop the answer in progress"
          onClicked: Friday.cancel()
        }
      }

      // The microphone's level while FRIDAY listens (switch: mic-level): a
      // thin bar that moves with your voice, so you can see it hears you.
      // The meter runs only while listening; a muted mic says so instead.
      Item {
        id: micBar
        readonly property bool on: Answer.state === "listening" && Config.featureOn("mic-level")
        Layout.fillWidth: true
        Layout.preferredHeight: Theme.px(4)
        visible: on
        PwNodePeakMonitor {
          id: peakMon
          node: Audio.source
          // Only the pill on screen listens: one meter, not one per screen.
          enabled: micBar.on && win.visible && !Audio.micMuted
        }
        Rectangle { anchors.fill: parent; radius: 2; color: Theme.alpha(Theme.text, 0.1) }
        Rectangle {
          height: parent.height
          radius: 2
          color: Audio.micMuted ? Theme.error : Theme.accent
          // (Quickshell already scales peak for display: a cube root.)
          width: Audio.micMuted ? parent.width : parent.width * Math.min(1, peakMon.peak)
        }
      }
      Label {
        visible: micBar.on && Audio.micMuted
        text: "Your microphone is muted"
        color: Theme.error
        font.pixelSize: Theme.fontS
      }

      // What went with the question, before the first word.
      Label {
        Layout.fillWidth: true
        visible: Answer.state === "working" && Answer.receipt !== ""
        text: "Sent: " + Answer.receipt
        color: Theme.subtext
        font.pixelSize: Theme.fontS
        wrapMode: Text.Wrap
      }

      // The answer: the tail while it streams, all of it (scrollable) after.
      Flickable {
        id: flick
        Layout.fillWidth: true
        Layout.preferredHeight: Math.min(answerText.implicitHeight, win.answering ? win.maxBody : Theme.px(140))
        visible: Answer.body !== ""
        contentHeight: answerText.implicitHeight
        clip: true
        boundsBehavior: Flickable.StopAtBounds
        contentY: win.answering ? 0 : Math.max(0, contentHeight - height)

        Text {
          id: answerText
          width: flick.width
          text: Answer.body
          textFormat: win.answering ? Text.MarkdownText : Text.PlainText
          wrapMode: Text.Wrap
          // The answer announces itself: its text is the name, and while it
          // streams the name changes, which a screen reader reads as an update.
          Accessible.role: Accessible.StaticText
          Accessible.name: Answer.body
          Accessible.description: win.answering ? "FRIDAY's answer" : "FRIDAY's answer, still arriving"
          color: Theme.text
          // Links in the default dark blue are unreadable on the dark card.
          linkColor: Theme.signal
          font.family: Theme.sans
          // The answer reads a step larger than the question above it.
          font.pixelSize: Theme.fontM + 2
          lineHeight: 1.2
          onLinkActivated: function(link) { Launch.run(["xdg-open", link]); }
        }
      }

      Label {
        Layout.fillWidth: true
        visible: win.answering && Answer.meta !== ""
        text: Answer.meta
        color: Theme.subtext
        font.pixelSize: Theme.fontS
        wrapMode: Text.Wrap
        elide: Text.ElideNone
      }

      Flow {
        Layout.fillWidth: true
        visible: win.answering
        spacing: 8

        Chip { visible: Answer.body !== ""; icon: Icons.copy; text: "Copy"; onClicked: Answer.copy() }
        // Each code block in the answer, copied on its own.
        Repeater {
          model: win.answering ? Answer.codeBlocks.length : 0
          Chip {
            required property int index
            icon: Icons.copy
            text: Answer.codeBlocks.length > 1 ? "Copy code " + (index + 1) : "Copy code"
            onClicked: Answer.copyCode(index)
          }
        }
        Chip { visible: Answer.ok; icon: Icons.selection; text: "Type it"; onClicked: Answer.typeIt() }
        Chip {
          visible: Answer.ok
          icon: Icons.send
          text: "Follow up"
          primary: card.followUpOpen
          onClicked: { card.followUpOpen = true; followUp.forceActiveFocus(); }
        }
        Chip {
          visible: Config.featureOn("keep-earlier-answer") && Answer.hasEarlier
          text: Answer.showingEarlier ? "Newer answer" : "Earlier answer"
          onClicked: { Answer.toggleEarlier(); quiet.restart(); }
        }
        Chip { visible: card.moreOpen; icon: Icons.history; text: "Full answer"; onClicked: Answer.openFull() }
        Chip { visible: card.moreOpen || !Answer.ok; icon: Icons.restart; primary: !Answer.ok; text: "Ask again"; onClicked: { Answer.askAgain(); Answer.dismiss(); } }
        Chip {
          visible: card.moreOpen && Config.featureOn("look-again") && Answer.ok && Answer.mode === "--screen" && Answer.usedWindowText
          icon: Icons.screen
          text: "Look again"
          onClicked: Answer.lookAgain()
        }
        Chip {
          visible: card.moreOpen && Answer.goal !== ""
          icon: Icons.close
          enabled: !card.wrongNoted
          text: card.wrongNoted ? "Thanks, noted" : "That was wrong"
          onClicked: {
            if (card.wrongNoted) return;
            Answer.markWrong();
            if (Config.featureOn("wrong-retry-button") && Answer.ok && Answer.canTryAnother) {
              card.wrongNoted = true;
              quiet.restart();
            } else {
              Answer.dismiss();
            }
          }
        }
        Chip {
          visible: card.showWrongRetry
          icon: Icons.restart
          primary: true
          text: "Try a better model"
          onClicked: { Answer.tryAnother(); Answer.dismiss(); }
        }
        Chip {
          visible: card.moreOpen && Answer.ok && Answer.canTryAnother && !card.showWrongRetry
          icon: Icons.restart
          text: "Try another model"
          onClicked: { Answer.tryAnother(); Answer.dismiss(); }
        }
        Chip {
          // A finished answer's: never the last one's while a new one works.
          visible: card.moreOpen && win.answering && Answer.memories.length > 0 && Config.featureOn("memories-used")
          icon: Icons.memory
          text: "Used " + Answer.memories.length + (Answer.memories.length === 1 ? " memory" : " memories")
          primary: card.memoriesOpen
          onClicked: { card.memoriesOpen = !card.memoriesOpen; }
        }
        Chip { text: card.moreOpen ? "Less" : "More"; onClicked: card.moreOpen = !card.moreOpen }
      }

      // The keys the card already handles.
      Label {
        Layout.fillWidth: true
        visible: win.answering
        // The pill never takes the keyboard from your app by itself (see keyboardFocus
        // above), so Esc reaches it only after a click; the follow-up field has it already.
        text: card.followUpOpen ? "Enter asks · Esc closes" : "Click, then Esc closes"
        color: Theme.faint
        font.pixelSize: Theme.fontS
      }

      ColumnLayout {
        Layout.fillWidth: true
        visible: win.answering && card.memoriesOpen && Answer.memories.length > 0 && Config.featureOn("memories-used")
        spacing: 6

        Repeater {
          model: Answer.memories
          RowLayout {
            required property int index
            required property string modelData
            Layout.fillWidth: true
            spacing: 8

            Label {
              Layout.fillWidth: true
              text: modelData
              color: Theme.subtext
              font.pixelSize: Theme.fontS
              elide: Text.ElideRight
            }

            Chip {
              text: "Forget"
              Accessible.name: "Forget memory: " + modelData
              implicitHeight: Theme.px(24)
              onClicked: Answer.forgetMemory(index)
            }
          }
        }
      }

      Rectangle {
        Layout.fillWidth: true
        Layout.preferredHeight: Theme.px(40)
        visible: card.followUpOpen
        radius: Theme.round(height)
        color: Theme.glassWell
        border.width: followUp.activeFocus ? Theme.focusWidth : Theme.borderWidth
        border.color: followUp.activeFocus ? Theme.accent : Theme.outline

        TextInput {
          id: followUp
          anchors.fill: parent
          anchors.leftMargin: Theme.px(16)
          anchors.rightMargin: Theme.px(16)
          verticalAlignment: TextInput.AlignVCenter
          color: Theme.text
          font.family: Theme.sans
          font.pixelSize: Theme.fontM
          clip: true
          Accessible.role: Accessible.EditableText
          Accessible.name: "Follow-up question"
          Accessible.description: "Press Enter to ask, Escape to close"
          onAccepted: {
            Answer.followUp(text);
            Answer.dismiss();
          }
          Keys.onEscapePressed: Answer.close()

          Label {
            anchors.fill: parent
            visible: followUp.text === ""
            text: "Ask a follow-up about this answer…"
            color: Theme.faint
          }
        }
      }
    }
  }
}
