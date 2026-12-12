import QtQuick
import QtQuick.Layouts
import Quickshell
import qs
import qs.modules.common
import qs.modules.common.widgets
import qs.modules.friday.link

// The FRIDAY tab of the left sidebar: what FRIDAY is doing, a place to ask,
// the coding-agent steps waiting for you, what it said lately and what it does
// on a schedule. Opening it sends nothing; a question goes out only on Enter or
// the send button. The same commands FRIDAY Shell's drawer runs: `friday ask`,
// `friday agents allow|deny`, `friday tasks pause|resume|delete`. Fed by the
// link (Friday, Answer) and FridayDesk (the files). New in FRIDAY Material.
Item {
  id: root

  // Putting the sidebar away after a question lets the answer card have the screen.
  function done() { if (!GlobalStates.policiesPinned) GlobalStates.policiesPanelOpen = false; }
  function ask(q) { Friday.ask(q); root.done(); }

  // The ask box has the keyboard whenever this tab is what the sidebar shows.
  function focusAsk() { if (GlobalStates.sidebarLeftOpen) askField.input.forceActiveFocus(); }
  Component.onCompleted: Qt.callLater(root.focusAsk)
  onVisibleChanged: if (visible) Qt.callLater(root.focusAsk)
  Connections {
    target: GlobalStates
    function onSidebarLeftOpenChanged() { Qt.callLater(root.focusAsk); }
  }

  readonly property string stateText: Friday.panicked ? "Stopped (panic)"
    : Friday.speaking ? "Speaking"
    : Friday.headline
  readonly property color stateColor: Friday.panicked ? Appearance.colors.colError
    : Friday.mode === "working" || Friday.speaking ? Appearance.colors.colPrimary
    : Friday.mode === "ready" ? Appearance.colors.colSubtext : Appearance.colors.colTertiary

  // The recent answers: the last few, or the ones that match what is typed.
  readonly property var shownHistory: {
    const q = askField.text.trim().toLowerCase();
    if (q === "") return FridayDesk.history.slice(0, 5);
    const words = q.split(/\s+/).filter(w => w.length > 1);
    if (words.length === 0) return [];
    return FridayDesk.history.filter(e => {
      const hay = (e.goal + "\n" + e.body).toLowerCase();
      return words.every(w => hay.indexOf(w) !== -1);
    }).slice(0, 5);
  }

  component Pane: Rectangle {
    default property alias inner: paneColumn.data
    property color tint: Appearance.colors.colSurfaceContainerHigh
    property color edge: "transparent"
    Layout.fillWidth: true
    implicitHeight: paneColumn.implicitHeight + 24
    radius: Appearance.rounding.normal
    color: tint
    border.width: edge.a > 0 ? 1 : 0
    border.color: edge
    ColumnLayout {
      id: paneColumn
      anchors { left: parent.left; right: parent.right; top: parent.top; margins: 12 }
      spacing: 4
    }
  }

  component Heading: StyledText {
    Layout.fillWidth: true
    Layout.topMargin: 4
    color: Appearance.colors.colSubtext
    font.pixelSize: Appearance.font.pixelSize.smaller
    font.weight: Font.DemiBold
  }

  StyledFlickable {
    id: flick
    anchors.fill: parent
    contentWidth: width
    contentHeight: column.implicitHeight
    clip: true

    ColumnLayout {
      id: column
      width: flick.width
      spacing: 12

      // Header: the mark in FRIDAY's state, the state in words, private and panic.
      RowLayout {
        Layout.fillWidth: true
        spacing: 14

        FridayOrb {
          size: 44
          cutout: Appearance.colors.colLayer0Base
          mode: Friday.panicked ? "stopped" : Answer.state === "listening" ? "listening" : Friday.speaking ? "speaking" : Friday.mode
        }
        ColumnLayout {
          Layout.fillWidth: true
          spacing: 2
          StyledText {
            text: "FRIDAY"
            font.family: Appearance.font.family.title
            font.pixelSize: Appearance.font.pixelSize.huge
            font.weight: Font.DemiBold
            font.letterSpacing: 4
            color: Appearance.colors.colOnLayer0
          }
          StyledText {
            Layout.fillWidth: true
            text: root.stateText
            elide: Text.ElideRight
            color: root.stateColor
            Accessible.name: "FRIDAY state: " + text
          }
        }
        Rectangle {
          visible: Friday.privateMode
          implicitWidth: privRow.implicitWidth + 16
          implicitHeight: 26
          radius: height / 2
          color: Appearance.colors.colTertiaryContainer
          Row {
            id: privRow
            anchors.centerIn: parent
            spacing: 4
            MaterialSymbol { anchors.verticalCenter: parent.verticalCenter; text: "lock"; iconSize: 14; fill: 1; color: Appearance.colors.colOnTertiaryContainer }
            StyledText { anchors.verticalCenter: parent.verticalCenter; text: "Private"; font.pixelSize: Appearance.font.pixelSize.smaller; font.weight: Font.DemiBold; color: Appearance.colors.colOnTertiaryContainer }
          }
        }
        FridayChip {
          visible: Friday.mode === "offline" || Friday.mode === "stopped"
          symbol: "restart_alt"; label: "Start"; primary: true
          onClicked: Friday.startDaemon()
        }
        FridayChip {
          visible: Friday.working
          symbol: "stop"; label: "Stop"
          onClicked: Friday.cancel()
        }
      }

      // Panic: everything is stopped until it is lifted (`friday panic`).
      Pane {
        visible: Friday.panicked
        tint: Appearance.colors.colErrorContainer
        RowLayout {
          Layout.fillWidth: true
          spacing: 10
          MaterialSymbol { text: "emergency_home"; iconSize: 22; fill: 1; color: Appearance.colors.colOnErrorContainer }
          StyledText {
            Layout.fillWidth: true
            wrapMode: Text.Wrap
            color: Appearance.colors.colOnErrorContainer
            text: "Panic is on: FRIDAY has stopped everything and does nothing until you turn it off (friday panic off)."
          }
        }
      }

      // While a goal runs: the goal, a track of its phases and the answer so far.
      Pane {
        visible: Friday.working
        StyledText {
          Layout.fillWidth: true
          text: Friday.goal
          wrapMode: Text.Wrap
          maximumLineCount: 3
          elide: Text.ElideRight
          color: Appearance.colors.colOnLayer1
        }
        RowLayout {
          Layout.fillWidth: true
          spacing: 4
          Repeater {
            model: Friday.phases
            Rectangle {
              required property int index
              Layout.fillWidth: true
              implicitHeight: 4
              radius: 2
              color: index < Friday.phaseIndex ? Appearance.colors.colPrimary
                : index === Friday.phaseIndex ? Appearance.colors.colTertiary : Appearance.colors.colSurfaceContainerHighest
              Behavior on color { animation: Appearance.animation.elementMoveFast.colorAnimation.createObject(this) }
            }
          }
        }
        StyledText {
          Layout.fillWidth: true
          visible: Friday.partial !== ""
          text: Friday.partial.length > 400 ? "…" + Friday.partial.slice(-399) : Friday.partial
          wrapMode: Text.Wrap
          maximumLineCount: 8
          elide: Text.ElideRight
          color: Appearance.colors.colOnLayer1
          font.pixelSize: Appearance.font.pixelSize.smaller
        }
      }

      // Coding-agent runs going or waiting (switch: look-in): a glance, and the
      // answer for a waiting step. Deny comes first so a stray key never allows.
      Repeater {
        model: FridayDesk.shownRuns
        Pane {
          id: job
          required property var modelData
          readonly property bool waiting: modelData.state === "waiting"
          tint: waiting ? Appearance.colors.colTertiaryContainer : Appearance.colors.colSurfaceContainerHigh
          RowLayout {
            Layout.fillWidth: true
            StyledText { text: job.modelData.agent; font.weight: Font.DemiBold; color: job.waiting ? Appearance.colors.colOnTertiaryContainer : Appearance.colors.colOnLayer1 }
            StyledText {
              Layout.fillWidth: true
              text: job.waiting ? "waiting for you" : job.modelData.state === "queued" ? "queued" : "working"
              color: job.waiting ? Appearance.colors.colOnTertiaryContainer : Appearance.colors.colSubtext
              font.pixelSize: Appearance.font.pixelSize.smaller
            }
          }
          StyledText {
            Layout.fillWidth: true
            text: job.modelData.request
            wrapMode: Text.Wrap
            maximumLineCount: 2
            elide: Text.ElideRight
            color: job.waiting ? Appearance.colors.colOnTertiaryContainer : Appearance.colors.colSubtext
            font.pixelSize: Appearance.font.pixelSize.smaller
          }
          StyledText {
            Layout.fillWidth: true
            visible: job.modelData.step !== undefined && job.modelData.step !== ""
            text: job.modelData.step ?? ""
            wrapMode: Text.Wrap
            maximumLineCount: 3
            elide: Text.ElideRight
            color: job.waiting ? Appearance.colors.colOnTertiaryContainer : Appearance.colors.colOnLayer1
          }
          StyledText {
            Layout.fillWidth: true
            visible: (job.modelData.last_output || "") !== ""
            text: job.modelData.last_output || ""
            wrapMode: Text.Wrap
            maximumLineCount: 2
            elide: Text.ElideRight
            textFormat: Text.PlainText
            color: Appearance.colors.colSubtext
            font.pixelSize: Appearance.font.pixelSize.smallest
          }
          StyledText {
            Layout.fillWidth: true
            visible: FridayDesk.filesText(job.modelData.files_changed) !== ""
            text: FridayDesk.filesText(job.modelData.files_changed)
            wrapMode: Text.Wrap
            maximumLineCount: 2
            elide: Text.ElideRight
            textFormat: Text.PlainText
            color: Appearance.colors.colSubtext
            font.pixelSize: Appearance.font.pixelSize.smallest
          }
          RowLayout {
            visible: job.waiting
            spacing: 8
            FridayChip { label: "Deny"; symbol: "block"; primary: true; onClicked: FridayDesk.answerRun(job.modelData.id, false) }
            FridayChip { label: "Allow"; symbol: "check"; onClicked: FridayDesk.answerRun(job.modelData.id, true) }
          }
        }
      }

      // Ask. Nothing is sent until Enter.
      FridayAskField {
        id: askField
        Layout.fillWidth: true
        placeholder: Friday.running ? "Ask FRIDAY anything…" : "Ask FRIDAY (it will start the daemon)…"
        onAccepted: q => root.ask(q)
      }

      // Starter chips while the box is empty (switch: starter-chips): fixed
      // strings; nothing is read or sent until one is clicked.
      Flow {
        Layout.fillWidth: true
        visible: FridayFeatures.on("starter-chips") && askField.text === ""
        spacing: 6
        Repeater {
          model: ["What's on my screen?", "Summarize what I selected", "Explain this"]
          FridayChip { required property string modelData; label: modelData; onClicked: root.ask(modelData) }
        }
      }

      // One-press questions about what is in front of you, and the two logs.
      Flow {
        Layout.fillWidth: true
        spacing: 8
        FridayChip { symbol: "select_all"; label: "Selection"; onClicked: { Friday.askSelection(); root.done(); } }
        FridayChip { symbol: "screenshot_monitor"; label: "Screen"; onClicked: { Friday.askScreen(); root.done(); } }
        FridayChip { symbol: "history"; label: "Past answers"; onClicked: { Friday.answers(); root.done(); } }
        FridayChip { symbol: "stethoscope"; label: "Check FRIDAY"; onClicked: { Friday.doctor(); root.done(); } }
      }

      // Recent answers, or the ones that match what is typed. Picking one opens
      // it in the answer card; nothing is asked again.
      Heading { visible: root.shownHistory.length > 0; text: askField.text.trim() === "" ? "Recent answers" : "Earlier answers" }
      Repeater {
        model: root.shownHistory
        RippleButton {
          id: past
          required property var modelData
          Layout.fillWidth: true
          implicitHeight: pastColumn.implicitHeight + 16
          buttonRadius: Appearance.rounding.normal
          colBackground: Appearance.colors.colSurfaceContainerLow
          colBackgroundHover: Appearance.colors.colSurfaceContainerHighestHover
          colRipple: Appearance.colors.colSurfaceContainerHighestActive
          Accessible.name: "Open the answer to: " + modelData.goal
          onClicked: { Answer.show(true, modelData.goal, modelData.body, "From " + modelData.when); root.done(); }
          contentItem: ColumnLayout {
            id: pastColumn
            spacing: 2
            RowLayout {
              Layout.fillWidth: true
              StyledText { Layout.fillWidth: true; text: past.modelData.goal; elide: Text.ElideRight; font.weight: Font.DemiBold; color: Appearance.colors.colOnLayer1 }
              StyledText { text: past.modelData.when; color: Appearance.colors.colSubtext; font.pixelSize: Appearance.font.pixelSize.smallest }
            }
            StyledText {
              Layout.fillWidth: true
              text: past.modelData.body.replace(/\s+/g, " ")
              elide: Text.ElideRight
              maximumLineCount: 2
              wrapMode: Text.Wrap
              color: Appearance.colors.colSubtext
              font.pixelSize: Appearance.font.pixelSize.smaller
            }
          }
        }
      }

      // Standing tasks: what FRIDAY does on a schedule or a trigger.
      Heading { visible: FridayDesk.tasks.length > 0; text: "Standing tasks" }
      Repeater {
        model: FridayDesk.tasks.slice(0, 4)
        Pane {
          id: task
          required property var modelData
          opacity: modelData.paused ? 0.6 : 1
          RowLayout {
            Layout.fillWidth: true
            spacing: 6
            ColumnLayout {
              Layout.fillWidth: true
              spacing: 1
              StyledText { Layout.fillWidth: true; text: task.modelData.goal; elide: Text.ElideRight; font.weight: Font.DemiBold; color: Appearance.colors.colOnLayer1 }
              StyledText {
                Layout.fillWidth: true
                text: task.modelData.when + (task.modelData.paused ? " · paused" : "")
                color: Appearance.colors.colSubtext
                font.pixelSize: Appearance.font.pixelSize.smaller
              }
            }
            RippleButton {
              implicitWidth: 34; implicitHeight: 34
              buttonRadius: Appearance.rounding.full
              buttonRadiusPressed: Appearance.rounding.small
              Accessible.name: task.modelData.paused ? "Resume this task" : "Pause this task"
              onClicked: FridayDesk.setTaskPaused(task.modelData.id, !task.modelData.paused)
              contentItem: MaterialSymbol { horizontalAlignment: Text.AlignHCenter; text: task.modelData.paused ? "play_arrow" : "pause"; iconSize: 20; fill: 1; color: Appearance.colors.colOnLayer1 }
            }
            RippleButton {
              implicitWidth: 34; implicitHeight: 34
              buttonRadius: Appearance.rounding.full
              buttonRadiusPressed: Appearance.rounding.small
              Accessible.name: "Delete this task"
              onClicked: FridayDesk.removeTask(task.modelData.id)
              contentItem: MaterialSymbol { horizontalAlignment: Text.AlignHCenter; text: "close"; iconSize: 20; color: Appearance.colors.colOnLayer1 }
            }
          }
        }
      }
      StyledText {
        visible: FridayDesk.tasks.length > 4
        text: "and " + (FridayDesk.tasks.length - 4) + " more: friday tasks"
        color: Appearance.colors.colSubtext
        font.pixelSize: Appearance.font.pixelSize.smaller
      }

      Item { implicitHeight: 4 }
    }
  }
}
