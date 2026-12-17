import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Quickshell
import Quickshell.Services.Pipewire
import Quickshell.Wayland
import Quickshell.Hyprland
import qs
import qs.services
import qs.modules.common
import qs.modules.common.widgets
import qs.modules.friday.link

// FRIDAY's answers as a Material card at the top of the focused screen, under
// the bar. It starts as a small card while FRIDAY works or listens (held
// Super+Y), grows as the answer streams in, and opens into the answer with
// what to do with it: copy, type it into the window you were in, follow up,
// the full answer, ask again, say it was wrong. Esc, the close button or a
// quiet minute (unless the pointer is on it) puts it away. It never takes the
// keyboard from your window until you click into it. Fed only by the link's
// Answer and Friday singletons; it sends nothing itself. Loaded by FridayHost
// only while there is something to show. New in FRIDAY Material.
PanelWindow {
  id: win

  screen: Quickshell.screens.find(s => s.name === Hyprland.focusedMonitor?.name) ?? Quickshell.screens[0] ?? null
  visible: Answer.visible || card.height > 1

  readonly property string screenName: win.screen?.name ?? ""
  readonly property real topInset: Appearance.sizes.hyprlandGapsOut
    + (GlobalStates.barOpen && !(Config.options.bar.vertical ?? false) && !(Config.options.bar.bottom ?? false)
      ? GlobalStates.horizontalBarVisibleHeightFor(win.screenName) : 0)
  readonly property int shadowPad: Appearance.sizes.elevationMargin * 2

  anchors.top: true
  margins.top: win.topInset
  implicitWidth: Math.min(640, win.screen?.width ?? 640) + win.shadowPad * 2
  implicitHeight: Math.round((win.screen?.height ?? 900) * 0.7)
  exclusionMode: ExclusionMode.Ignore
  color: "transparent"
  WlrLayershell.namespace: "quickshell:fridayAnswerPopup"
  WlrLayershell.layer: WlrLayer.Overlay
  WlrLayershell.keyboardFocus: win.answering ? WlrKeyboardFocus.OnDemand : WlrKeyboardFocus.None
  mask: Region { item: card }

  readonly property bool answering: Answer.state === "answer"
  readonly property bool listening: Answer.state === "listening"
  readonly property bool streaming: Answer.state === "working" && Answer.body !== ""
  readonly property bool priv: Answer.isPrivateOrLocal(Answer.meta)
  readonly property real maxBody: win.implicitHeight - 170

  // The card's colour says what kind of answer it is: tonal, private, or failed.
  readonly property color surfaceColor: win.answering && !Answer.ok ? Appearance.colors.colErrorContainer
    : win.priv ? Appearance.colors.colTertiaryContainer : Appearance.colors.colLayer0
  readonly property color fg: win.answering && !Answer.ok ? Appearance.colors.colOnErrorContainer
    : win.priv ? Appearance.colors.colOnTertiaryContainer : Appearance.colors.colOnLayer0
  readonly property color fgMuted: win.answering && !Answer.ok || win.priv
    ? Qt.alpha(win.fg, 0.75) : Appearance.colors.colSubtext

  StyledRectangularShadow { target: card }

  Rectangle {
    id: card

    readonly property real wantW: Math.min(win.implicitWidth - win.shadowPad * 2,
      win.answering ? 640 : win.streaming ? 560 : win.listening ? 380 : 420)
    readonly property real pad: 18

    anchors.horizontalCenter: parent.horizontalCenter
    y: 0
    width: wantW
    height: Answer.visible ? content.implicitHeight + 2 * pad : 0
    radius: Appearance.rounding.large
    color: win.surfaceColor
    border.width: 1
    border.color: win.answering && !Answer.ok ? Appearance.colors.colError : Appearance.colors.colOutlineVariant
    clip: true
    focus: true
    Keys.onEscapePressed: Answer.close()

    opacity: Answer.visible ? 1 : 0
    scale: Answer.visible ? 1 : 0.94
    transformOrigin: Item.Top
    Behavior on width { animation: Appearance.animation.elementMoveSmall.numberAnimation.createObject(this) }
    Behavior on height { animation: Appearance.animation.elementMove.numberAnimation.createObject(this) }
    Behavior on opacity { animation: Appearance.animation.elementMoveFast.numberAnimation.createObject(this) }
    Behavior on scale { animation: Appearance.animation.elementMoveEnter.numberAnimation.createObject(this) }
    Behavior on color { animation: Appearance.animation.elementMoveFast.colorAnimation.createObject(this) }

    Accessible.role: Accessible.Dialog
    Accessible.name: Answer.goal !== "" ? "FRIDAY: " + Answer.goal : "FRIDAY"
    Accessible.description: win.answering ? (Answer.ok ? "Answer ready" : "Something went wrong")
      : win.listening ? "Listening" : "Working"

    property bool followUpOpen: false
    property bool memoriesOpen: false
    property bool moreOpen: false
    property bool wrongNoted: false
    readonly property bool showWrongRetry: wrongNoted && FridayFeatures.on("wrong-retry-button") && Answer.ok && Answer.canTryAnother

    HoverHandler { id: hover }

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
      id: content
      x: card.pad
      y: card.pad
      width: card.width - 2 * card.pad
      spacing: 10
      opacity: card.height > 30 ? 1 : 0
      Behavior on opacity { animation: Appearance.animation.elementMoveFast.numberAnimation.createObject(this) }

      // Header: the mark in the state FRIDAY is in, the question, and the way out.
      RowLayout {
        Layout.fillWidth: true
        spacing: 10

        FridayOrb {
          visible: FridayFeatures.on("status-orb")
          size: 30
          cutout: win.surfaceColor
          mode: win.listening ? "listening"
            : win.answering ? (Friday.speaking ? "speaking" : Answer.ok ? "ready" : "stopped")
            : "working"
        }
        StyledText {
          Layout.fillWidth: true
          Layout.alignment: Qt.AlignVCenter
          wrapMode: Text.Wrap
          maximumLineCount: 2
          elide: Text.ElideRight
          font.pixelSize: Appearance.font.pixelSize.large
          font.weight: Font.DemiBold
          color: win.fg
          text: win.answering ? Answer.goal
            : win.listening ? "Listening… " + Answer.listenHint
            : (Answer.goal ? "Working on: " + Answer.goal : "Working…")
          Accessible.role: Accessible.StaticText
          Accessible.name: text
        }
        // Private mode and local-only answers say so, in the tertiary colours.
        Rectangle {
          visible: win.priv && (win.answering || Friday.privateMode)
          implicitWidth: privRow.implicitWidth + 16
          implicitHeight: 24
          radius: height / 2
          color: Appearance.colors.colTertiary
          Row {
            id: privRow
            anchors.centerIn: parent
            spacing: 4
            MaterialSymbol { anchors.verticalCenter: parent.verticalCenter; text: "lock"; iconSize: 14; fill: 1; color: Appearance.colors.colOnTertiary }
            StyledText {
              anchors.verticalCenter: parent.verticalCenter
              text: Friday.privateMode ? "Private" : "On this computer"
              font.pixelSize: Appearance.font.pixelSize.smallest
              font.weight: Font.DemiBold
              color: Appearance.colors.colOnTertiary
            }
          }
        }
        RippleButton {
          visible: Answer.state === "working"
          implicitWidth: 32; implicitHeight: 32
          buttonRadius: Appearance.rounding.full
          buttonRadiusPressed: Appearance.rounding.small
          Accessible.name: "Stop"
          onClicked: Friday.cancel()
          contentItem: MaterialSymbol { horizontalAlignment: Text.AlignHCenter; text: "stop"; iconSize: 20; fill: 1; color: win.fg }
        }
        RippleButton {
          visible: win.answering
          implicitWidth: 32; implicitHeight: 32
          buttonRadius: Appearance.rounding.full
          buttonRadiusPressed: Appearance.rounding.small
          Accessible.name: "Close (Esc)"
          onClicked: Answer.close()
          contentItem: MaterialSymbol { horizontalAlignment: Text.AlignHCenter; text: "close"; iconSize: 20; color: win.fg }
        }
      }

      // The microphone's level while FRIDAY listens (switch: mic-level): a wavy
      // bar that moves with your voice. A muted microphone says so instead.
      M3EWavyProgressBar {
        id: micBar
        readonly property bool on: win.listening && FridayFeatures.on("mic-level")
        Layout.fillWidth: true
        visible: on && !micMuted
        readonly property bool micMuted: Audio.source?.audio?.muted ?? false
        value: peak.peak
        running: on
        indicatorColor: Appearance.colors.colPrimary
        trackColor: Appearance.colors.colSurfaceContainerHighest
        PwNodePeakMonitor {
          id: peak
          node: Audio.source
          // Only a card that is listening on screen runs the meter.
          enabled: micBar.on && win.visible && !micBar.micMuted
        }
      }
      StyledText {
        visible: micBar.on && micBar.micMuted
        text: "Your microphone is muted"
        color: Appearance.colors.colError
        font.pixelSize: Appearance.font.pixelSize.smaller
      }

      // What went with the question, before the first word (the CLI has already
      // masked anything secret in it; the card shows it as it comes).
      StyledText {
        Layout.fillWidth: true
        visible: Answer.state === "working" && Answer.receipt !== ""
        text: "Sent: " + Answer.receipt
        color: win.fgMuted
        font.pixelSize: Appearance.font.pixelSize.smaller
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
        ScrollBar.vertical: StyledScrollBar {}
        contentY: win.answering ? 0 : Math.max(0, contentHeight - height)

        StyledText {
          id: answerText
          width: flick.width
          text: Answer.body
          textFormat: win.answering ? Text.MarkdownText : Text.PlainText
          wrapMode: Text.Wrap
          verticalAlignment: Text.AlignTop
          color: win.fg
          font.pixelSize: Appearance.font.pixelSize.normal
          lineHeight: 1.15
          onLinkActivated: link => Qt.openUrlExternally(link)
          Accessible.role: Accessible.StaticText
          Accessible.name: Answer.body
          Accessible.description: win.answering ? "FRIDAY's answer" : "FRIDAY's answer, still arriving"
        }
      }

      StyledText {
        Layout.fillWidth: true
        visible: win.answering && Answer.meta !== ""
        text: Answer.meta
        color: win.fgMuted
        font.pixelSize: Appearance.font.pixelSize.smaller
        wrapMode: Text.Wrap
      }

      Flow {
        Layout.fillWidth: true
        visible: win.answering
        spacing: 8

        FridayChip { visible: Answer.body !== ""; symbol: "content_copy"; label: "Copy"; onClicked: Answer.copy() }
        // Each code block in the answer, copied on its own.
        Repeater {
          model: win.answering ? Answer.codeBlocks.length : 0
          FridayChip {
            required property int index
            symbol: "code"
            label: Answer.codeBlocks.length > 1 ? "Copy code " + (index + 1) : "Copy code"
            onClicked: Answer.copyCode(index)
          }
        }
        FridayChip { visible: Answer.ok; symbol: "keyboard"; label: "Type it"; onClicked: Answer.typeIt() }
        FridayChip {
          visible: Answer.ok
          symbol: "reply"
          label: "Follow up"
          primary: card.followUpOpen
          onClicked: { card.followUpOpen = true; followUp.input.forceActiveFocus(); }
        }
        FridayChip {
          visible: FridayFeatures.on("keep-earlier-answer") && Answer.hasEarlier
          symbol: "undo"
          label: Answer.showingEarlier ? "Newer answer" : "Earlier answer"
          onClicked: { Answer.toggleEarlier(); quiet.restart(); }
        }
        FridayChip { visible: card.moreOpen; symbol: "article"; label: "Full answer"; onClicked: Answer.openFull() }
        FridayChip {
          visible: card.moreOpen || !Answer.ok
          symbol: "refresh"
          primary: !Answer.ok
          label: "Ask again"
          onClicked: { Answer.askAgain(); Answer.dismiss(); }
        }
        FridayChip {
          visible: card.moreOpen && FridayFeatures.on("look-again") && Answer.ok && Answer.mode === "--screen" && Answer.usedWindowText
          symbol: "screenshot_monitor"
          label: "Look again"
          onClicked: Answer.lookAgain()
        }
        FridayChip {
          visible: card.moreOpen && Answer.goal !== ""
          enabled: !card.wrongNoted
          symbol: "thumb_down"
          label: card.wrongNoted ? "Thanks, noted" : "That was wrong"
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
        FridayChip {
          visible: card.showWrongRetry
          primary: true
          symbol: "refresh"
          label: "Try a better model"
          onClicked: { Answer.tryAnother(); Answer.dismiss(); }
        }
        FridayChip {
          visible: card.moreOpen && Answer.ok && Answer.canTryAnother && !card.showWrongRetry
          symbol: "refresh"
          label: "Try another model"
          onClicked: { Answer.tryAnother(); Answer.dismiss(); }
        }
        FridayChip {
          // A finished answer's: never the last one's while a new one works.
          visible: card.moreOpen && win.answering && Answer.memories.length > 0 && FridayFeatures.on("memories-used")
          symbol: "psychology"
          label: "Used " + Answer.memories.length + (Answer.memories.length === 1 ? " memory" : " memories")
          primary: card.memoriesOpen
          onClicked: card.memoriesOpen = !card.memoriesOpen
        }
        FridayChip { symbol: card.moreOpen ? "expand_less" : "more_horiz"; label: card.moreOpen ? "Less" : "More"; onClicked: card.moreOpen = !card.moreOpen }
      }

      StyledText {
        Layout.fillWidth: true
        visible: win.answering
        text: card.followUpOpen ? "Enter asks · Esc closes" : "Click, then Esc closes"
        color: win.fgMuted
        font.pixelSize: Appearance.font.pixelSize.smallest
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
            StyledText {
              Layout.fillWidth: true
              text: modelData
              elide: Text.ElideRight
              color: win.fgMuted
              font.pixelSize: Appearance.font.pixelSize.smaller
            }
            FridayChip { compact: true; label: "Forget"; Accessible.name: "Forget memory: " + modelData; onClicked: Answer.forgetMemory(index) }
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
