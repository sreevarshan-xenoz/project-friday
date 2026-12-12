import QtQuick
import QtQuick.Layouts
import Quickshell
import Quickshell.Hyprland
import qs.modules.common
import qs.modules.common.widgets
import qs.modules.friday.link

// FRIDAY's panel: the ask box and what FRIDAY is doing, as a Pop card under the bar, popping
// out of the top edge and swallowed back into it. The state of FRIDAY on its mark, the
// question box, the quick asks (the selection, the screen), the steps a coding agent is
// waiting for you on (Allow or Deny), the last answers and the standing tasks. Opened by the
// bar's FRIDAY key, the launcher's Ask FRIDAY row and `friday shell friday`; Esc, sending a
// question or a click anywhere else puts it away. Fed by the link and FridayDesk; it sends
// nothing itself. Loaded by FridayHost only while it is up. New in FRIDAY Pop.
FridayPopWindow {
  id: win

  readonly property var mt: Theme.of(win)

  open: FridayShow.panel
  edge: "top"
  contentWidth: 500
  contentHeight: card.height + 4
  windowNamespace: "sekaipop-friday-panel"
  takesKeyboard: true

  function ask(q) { Friday.ask(q); FridayShow.hide(); }

  HyprlandFocusGrab {
    windows: [win]
    active: win.open
    onCleared: FridayShow.hide()
  }

  readonly property string stateText: Friday.panicked ? "Stopped (panic)"
    : Friday.speaking ? "Speaking" : Friday.headline

  Pill {
    id: card
    anchors.horizontalCenter: parent.horizontalCenter
    width: 500
    height: col.implicitHeight + 2 * pad + mt.shadowOffset
    readonly property real pad: 16
    cornerRadius: mt.radiusOuter + 8
    ringWidth: mt.borderWidth
    innerRing: mt.cardRing
    fillColor: mt.surface

    Accessible.role: Accessible.Dialog
    Accessible.name: "FRIDAY"

    Item {
      anchors.fill: parent
      focus: true
      Keys.onEscapePressed: FridayShow.hide()
    }

    ColumnLayout {
      id: col
      x: card.pad
      y: card.pad
      width: card.width - 2 * card.pad
      spacing: 10

      SekaiPlate {
        Layout.fillWidth: true
        Layout.preferredHeight: 62 + mt.shadowOffset
        colorTop: Friday.panicked ? "#FFD18A" : mt.accentMint
        colorBottom: Friday.panicked ? "#FFB020" : mt.accentCyan
        cornerRadius: 16
        dotCorner: "tr"

        FridayMark { id: mark; x: 12; anchors.verticalCenter: parent.verticalCenter; size: 38 }
        Column {
          anchors.left: mark.right
          anchors.leftMargin: 12
          anchors.right: keys.left
          anchors.rightMargin: 8
          anchors.verticalCenter: parent.verticalCenter
          Text {
            width: parent.width
            text: "FRIDAY"
            color: mt.colBorder
            font.family: mt.fontFamily
            font.pixelSize: 20
            font.weight: Font.ExtraBold
            font.styleName: mt.fontStyleBold
          }
          Text {
            width: parent.width
            text: win.stateText
            elide: Text.ElideRight
            color: mt.colBorder
            opacity: 0.8
            font.family: mt.fontFamily
            font.pixelSize: 12
            font.weight: Font.DemiBold
          }
        }
        Row {
          id: keys
          anchors.right: parent.right
          anchors.rightMargin: 12
          anchors.verticalCenter: parent.verticalCenter
          spacing: 6
          FridayKey {
            visible: Friday.mode === "offline" || Friday.mode === "stopped"
            compact: true
            text: "Start"
            icon: "play_arrow"
            onClicked: Friday.startDaemon()
          }
          FridayKey { visible: Friday.working; compact: true; icon: "stop"; Accessible.name: "Stop"; onClicked: Friday.cancel() }
          FridayKey { compact: true; icon: "close"; Accessible.name: "Close (Esc)"; onClicked: FridayShow.hide() }
        }
      }

      Row {
        visible: Friday.privateMode
        spacing: 6
        MaterialIcon { anchors.verticalCenter: parent.verticalCenter; name: "lock"; size: 14; color: mt.inkSub }
        Text {
          anchors.verticalCenter: parent.verticalCenter
          text: "Private mode: nothing leaves this computer"
          color: mt.inkSub
          font.family: mt.fontFamily
          font.pixelSize: 12
          font.weight: Font.DemiBold
        }
      }

      // What FRIDAY is doing: the question, the phase, what has come so far.
      ColumnLayout {
        Layout.fillWidth: true
        visible: Friday.working
        spacing: 6
        Text {
          Layout.fillWidth: true
          text: Friday.goal
          wrapMode: Text.Wrap
          maximumLineCount: 2
          elide: Text.ElideRight
          color: mt.ink
          font.family: mt.fontFamily
          font.pixelSize: 14
          font.weight: Font.ExtraBold
          font.styleName: mt.fontStyleBold
        }
        Row {
          spacing: 4
          Repeater {
            model: Friday.phases
            Rectangle {
              required property int index
              width: 22; height: 6; radius: 3
              color: index < Friday.phaseIndex ? mt.accentCyan
                : index === Friday.phaseIndex ? mt.accentMint : Qt.rgba(mt.colBorder.r, mt.colBorder.g, mt.colBorder.b, 0.18)
            }
          }
        }
        Text {
          Layout.fillWidth: true
          visible: Friday.partial !== ""
          text: Friday.partial.length > 400 ? "…" + Friday.partial.slice(-399) : Friday.partial
          wrapMode: Text.Wrap
          maximumLineCount: 5
          elide: Text.ElideRight
          color: mt.inkSub
          font.family: mt.fontFamily
          font.pixelSize: 13
        }
      }

      // Coding agents FRIDAY runs: a step waiting for your OK.
      Repeater {
        model: FridayDesk.shownRuns
        ColumnLayout {
          id: job
          required property var modelData
          readonly property bool waiting: modelData.state === "waiting"
          Layout.fillWidth: true
          visible: waiting
          spacing: 6
          Text {
            Layout.fillWidth: true
            text: (job.modelData.agent || "A coding agent") + " is waiting for you" + (job.modelData.request ? ": " + job.modelData.request : "")
            wrapMode: Text.Wrap
            color: mt.ink
            font.family: mt.fontFamily
            font.pixelSize: 13
            font.weight: Font.ExtraBold
            font.styleName: mt.fontStyleBold
          }
          Text {
            Layout.fillWidth: true
            visible: job.modelData.step !== undefined && job.modelData.step !== ""
            text: job.modelData.step ?? ""
            wrapMode: Text.Wrap
            maximumLineCount: 3
            elide: Text.ElideRight
            color: mt.ink
            font.family: mt.fontFamily
            font.pixelSize: 12
          }
          Text {
            Layout.fillWidth: true
            visible: FridayDesk.filesText(job.modelData.files_changed) !== ""
            text: FridayDesk.filesText(job.modelData.files_changed)
            wrapMode: Text.Wrap
            color: mt.inkSub
            font.family: mt.fontFamily
            font.pixelSize: 12
          }
          Row {
            spacing: 8
            FridayKey { text: "Deny"; icon: "block"; danger: true; onClicked: FridayDesk.answerRun(job.modelData.id, false) }
            FridayKey { text: "Allow"; icon: "check"; lit: true; onClicked: FridayDesk.answerRun(job.modelData.id, true) }
          }
        }
      }

      FridayAskField {
        id: ask
        Layout.fillWidth: true
        placeholder: Friday.running ? "Ask FRIDAY anything…" : "Ask FRIDAY (it will start the daemon)…"
        onAccepted: q => win.ask(q)
        onEscaped: FridayShow.hide()
      }

      Flow {
        Layout.fillWidth: true
        spacing: 8
        FridayKey { icon: "crop"; text: "Selection"; onClicked: { Friday.askSelection(); FridayShow.hide(); } }
        FridayKey { icon: "screencast"; text: "Screen"; onClicked: { Friday.askScreen(); FridayShow.hide(); } }
        FridayKey { icon: "history"; text: "Past answers"; onClicked: { Friday.answers(); FridayShow.hide(); } }
        FridayKey { icon: "stethoscope"; text: "Check FRIDAY"; onClicked: { Friday.doctor(); FridayShow.hide(); } }
      }

      Text {
        Layout.fillWidth: true
        visible: FridayDesk.history.length > 0
        text: "Last answers"
        color: mt.inkSub
        font.family: mt.fontFamily
        font.pixelSize: 11
        font.weight: Font.ExtraBold
        font.capitalization: Font.AllUppercase
        font.letterSpacing: 1
      }
      Repeater {
        model: FridayDesk.history.slice(0, 3)
        ColumnLayout {
          required property var modelData
          Layout.fillWidth: true
          spacing: 1
          Text {
            Layout.fillWidth: true
            text: modelData.goal
            elide: Text.ElideRight
            color: mt.ink
            font.family: mt.fontFamily
            font.pixelSize: 13
            font.weight: Font.ExtraBold
            font.styleName: mt.fontStyleBold
          }
          Text {
            Layout.fillWidth: true
            text: modelData.body
            elide: Text.ElideRight
            maximumLineCount: 1
            color: mt.inkSub
            font.family: mt.fontFamily
            font.pixelSize: 12
          }
        }
      }

      Text {
        Layout.fillWidth: true
        visible: FridayDesk.tasks.length > 0
        text: "Standing tasks"
        color: mt.inkSub
        font.family: mt.fontFamily
        font.pixelSize: 11
        font.weight: Font.ExtraBold
        font.capitalization: Font.AllUppercase
        font.letterSpacing: 1
      }
      Repeater {
        model: FridayDesk.tasks.slice(0, 3)
        RowLayout {
          required property var modelData
          Layout.fillWidth: true
          spacing: 8
          ColumnLayout {
            Layout.fillWidth: true
            spacing: 0
            Text {
              Layout.fillWidth: true
              text: modelData.goal
              elide: Text.ElideRight
              color: mt.ink
              font.family: mt.fontFamily
              font.pixelSize: 13
              font.weight: Font.DemiBold
            }
            Text {
              Layout.fillWidth: true
              text: modelData.when + (modelData.paused ? " (paused)" : "")
              elide: Text.ElideRight
              color: mt.inkSub
              font.family: mt.fontFamily
              font.pixelSize: 11
            }
          }
          FridayKey { compact: true; icon: modelData.paused ? "play_arrow" : "pause"; Accessible.name: modelData.paused ? "Resume" : "Pause"; onClicked: FridayDesk.setTaskPaused(modelData.id, !modelData.paused) }
        }
      }
    }
  }
}
