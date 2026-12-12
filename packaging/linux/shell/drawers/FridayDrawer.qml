import QtQuick
import QtQuick.Layouts
import Quickshell
import Quickshell.Io
import qs.common
import qs.components
import qs.services
import qs.link

// FRIDAY's own drawer: what it is doing, a place to ask, and what it said
// last. Opening it sends nothing; a question goes out only on Enter or Send.
// While you type, past answers that match show under the box; picking one
// opens it in the answer pill (nothing is asked again).
FocusScope {
  id: root

  signal done()

  readonly property string stateDir: (Quickshell.env("XDG_STATE_HOME") || Quickshell.env("HOME") + "/.local/state") + "/friday"
  // Default firstHourDone to true until FileView confirms the marker is absent,
  // so the card never flashes before state files load.
  property bool firstHourDone: true
  property int firstHourAsks: 0
  property bool firstHourLogLoaded: false
  readonly property bool showFirstHour: Config.featureOn("first-hour-card")
    && firstHourLogLoaded && !firstHourDone && firstHourAsks < 3

  FileView {
    path: root.stateDir + "/first-hour-done"
    watchChanges: true
    printErrors: false
    onFileChanged: reload()
    onLoaded: root.firstHourDone = true
    onLoadFailed: root.firstHourDone = false
  }

  FileView {
    path: root.stateDir + "/command-use.log"
    watchChanges: true
    printErrors: false
    onFileChanged: reload()
    onLoaded: {
      root.firstHourAsks = root.countAsks(text());
      root.firstHourLogLoaded = true;
    }
    onLoadFailed: {
      root.firstHourAsks = 0;
      root.firstHourLogLoaded = true;
    }
  }

  implicitWidth: 460
  implicitHeight: column.implicitHeight

  ColumnLayout {
    id: column
    width: parent.width
    spacing: 14

    // Header: the orb, big, with the status beside it.
    RowLayout {
      Layout.fillWidth: true
      spacing: 14
      Orb { size: 40 }
      ColumnLayout {
        Layout.fillWidth: true
        spacing: 2
        Label {
          text: "FRIDAY"
          font.family: Theme.display
          font.pixelSize: Theme.fontL
          font.letterSpacing: 5
        }
        Label {
          Layout.fillWidth: true
          text: Friday.headline
          color: Friday.mode === "working" ? Theme.accent
            : Friday.mode === "ready" ? Theme.subtext : Theme.warn
        }
      }
      Chip {
        visible: Friday.mode === "offline" || Friday.mode === "stopped"
        icon: Icons.restart
        text: "Start"
        primary: true
        onClicked: Friday.startDaemon()
      }
      Chip {
        visible: Friday.working
        icon: Icons.stop
        text: "Stop"
        onClicked: Friday.cancel()
      }
    }

    // Phase track while a goal runs: one segment per phase, lit up to now.
    ColumnLayout {
      Layout.fillWidth: true
      visible: Friday.working
      spacing: 8
      Label {
        Layout.fillWidth: true
        text: Friday.goal
        wrapMode: Text.Wrap
        maximumLineCount: 3
        elide: Text.ElideRight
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
            color: index < Friday.phaseIndex ? Theme.accent
              : index === Friday.phaseIndex ? Theme.signal : Theme.overlay
            Behavior on color { ColorAnimation { duration: Theme.medium } }
          }
        }
      }
      // The answer as it arrives; the newest words stay in view.
      Label {
        Layout.fillWidth: true
        visible: Friday.partial !== ""
        text: Friday.partial.length > 400 ? "…" + Friday.partial.slice(-399) : Friday.partial
        wrapMode: Text.Wrap
        maximumLineCount: 8
        color: Theme.text
        font.pixelSize: Theme.fontS + 1
      }
    }

    // Agent runs going or waiting (switch: look-in): a glance, and the
    // answer for a waiting step. The same Allow and Deny the card has.
    ColumnLayout {
      Layout.fillWidth: true
      visible: Jobs.shown.length > 0
      spacing: 8
      Repeater {
        model: Jobs.shown
        Rectangle {
          id: job
          required property var modelData
          Layout.fillWidth: true
          implicitHeight: jobCol.implicitHeight + 20
          radius: Theme.sharp ? 3 : 12
          color: Theme.glassWell
          border.width: 1
          border.color: modelData.state === "waiting" ? Theme.alpha(Theme.warn, 0.6) : Theme.outline
          ColumnLayout {
            id: jobCol
            anchors { left: parent.left; right: parent.right; top: parent.top; margins: 10 }
            spacing: 4
            RowLayout {
              Layout.fillWidth: true
              Label {
                text: job.modelData.agent
                font.weight: Font.DemiBold
              }
              Label {
                Layout.fillWidth: true
                text: job.modelData.state === "waiting" ? "waiting for you"
                  : job.modelData.state === "queued" ? "queued" : "working"
                color: job.modelData.state === "waiting" ? Theme.warn : Theme.subtext
                font.pixelSize: Theme.fontS
              }
            }
            Label {
              Layout.fillWidth: true
              text: job.modelData.request
              wrapMode: Text.Wrap
              maximumLineCount: 2
              elide: Text.ElideRight
              color: Theme.subtext
              font.pixelSize: Theme.fontS + 1
            }
            Label {
              Layout.fillWidth: true
              visible: job.modelData.step !== ""
              text: job.modelData.step
              wrapMode: Text.Wrap
              maximumLineCount: 3
              elide: Text.ElideRight
              font.pixelSize: Theme.fontS + 1
            }
            Label {
              Layout.fillWidth: true
              visible: (job.modelData.last_output || "") !== ""
              text: job.modelData.last_output || ""
              wrapMode: Text.Wrap
              maximumLineCount: 2
              elide: Text.ElideRight
              textFormat: Text.PlainText
              color: Theme.faint
              font.pixelSize: Theme.fontS
            }
            Label {
              Layout.fillWidth: true
              visible: Array.isArray(job.modelData.files_changed) && job.modelData.files_changed.length > 0
              text: Jobs.filesText(job.modelData.files_changed)
              wrapMode: Text.Wrap
              maximumLineCount: 2
              elide: Text.ElideRight
              textFormat: Text.PlainText
              color: Theme.faint
              font.pixelSize: Theme.fontS
            }
            RowLayout {
              visible: job.modelData.state === "waiting"
              spacing: 6
              Chip { text: "Deny"; primary: true; onClicked: Jobs.answer(job.modelData.id, false) }
              Chip { text: "Allow"; onClicked: Jobs.answer(job.modelData.id, true) }
            }
          }
        }
      }
    }

    // Ask. A file dropped here goes with the question (@file "<path>"):
    // a text file or a PDF, one at a time.
    Rectangle {
      Layout.fillWidth: true
      implicitHeight: 48
      radius: Theme.round(height)
      color: Theme.glassWell
      border.width: drop.containsDrag ? 2 : 1
      border.color: drop.containsDrag || input.activeFocus ? Theme.alpha(Theme.accent, 0.6) : Theme.outline

      DropArea {
        id: drop
        anchors.fill: parent
        keys: ["text/uri-list"]
        onDropped: event => {
          const url = event.urls.length > 0 ? event.urls[0].toString() : "";
          if (!url.startsWith("file://"))
            return;
          const mention = root.fileMention(decodeURIComponent(url.slice(7)));
          input.text = input.text.replace(/@file\s+("[^"]*"|\S+)\s*/g, "").trim();
          input.text = (input.text === "" ? "" : input.text + " ") + mention + " ";
          input.forceActiveFocus();
          input.cursorPosition = input.text.length;
          event.accept();
        }
      }

      RowLayout {
        anchors.fill: parent
        anchors.leftMargin: 18
        anchors.rightMargin: 6
        spacing: 8

        TextInput {
          id: input
          Layout.fillWidth: true
          focus: true
          color: Theme.text
          selectionColor: Theme.alpha(Theme.accent, 0.4)
          font.family: Theme.sans
          font.pixelSize: Theme.fontM + 1
          clip: true
          onAccepted: root.send()

          Label {
            anchors.verticalCenter: parent.verticalCenter
            visible: input.text === ""
            text: Friday.running ? "Ask FRIDAY anything…" : "Ask FRIDAY (it will start the daemon)…"
            color: Theme.faint
            font.pixelSize: Theme.fontM + 1
          }
        }
        IconButton {
          tooltip: "Ask"
          icon: Icons.send
          size: 36
          iconSize: 18
          active: input.text.trim() !== ""
          onClicked: root.send()
        }
      }
    }

    // Starter chips when the ask box is empty (switch: starter-chips).
    // Fixed strings: nothing is read or sent until one is clicked.
    Flow {
      Layout.fillWidth: true
      visible: Config.featureOn("starter-chips") && input.text === ""
      spacing: 6
      Repeater {
        model: ["What's on my screen?", "Summarize what I selected", "Explain this"]
        Chip {
          required property string modelData
          text: modelData
          onClicked: {
            input.text = modelData;
            root.send();
          }
        }
      }
    }

    // One-time onboarding card (switch: first-hour-card): three things to try
    // with ticks counted from command-use.log, hidden after 3 asks or Skip
    // (first-hour-done), matching services/mobile/src/first_hour.rs.
    Rectangle {
      id: firstHourCard
      Layout.fillWidth: true
      visible: root.showFirstHour
      implicitHeight: firstHourCol.implicitHeight + 24
      radius: Theme.sharp ? 3 : 12
      color: Theme.glassWell
      border.width: 1
      border.color: Theme.outline

      ColumnLayout {
        id: firstHourCol
        anchors { left: parent.left; right: parent.right; top: parent.top; margins: 12 }
        spacing: 8

        RowLayout {
          Layout.fillWidth: true
          spacing: 8
          Label {
            Layout.fillWidth: true
            text: "Your first three asks"
            font.weight: Font.DemiBold
          }
          Chip {
            text: "Skip"
            onClicked: root.skipFirstHour()
          }
        }

        Repeater {
          model: [
            "Select text and press Super+Alt+Y",
            "Ask about the screen (Super+Ctrl+Y)",
            "Say \"remind me in 10 minutes\""
          ]
          RowLayout {
            id: firstHourRow
            required property int index
            required property string modelData
            readonly property bool ticked: index < root.firstHourAsks
            Layout.fillWidth: true
            spacing: 8
            Item {
              implicitWidth: 16
              implicitHeight: 16
              Glyph {
                anchors.centerIn: parent
                visible: firstHourRow.ticked
                text: Icons.check
                size: 14
                color: Theme.ok
              }
              Rectangle {
                anchors.centerIn: parent
                visible: !firstHourRow.ticked
                width: 10
                height: 10
                radius: 5
                color: "transparent"
                border.width: 1
                border.color: Theme.faint
              }
            }
            Label {
              Layout.fillWidth: true
              text: firstHourRow.modelData
              color: firstHourRow.ticked ? Theme.subtext : Theme.text
              font.pixelSize: Theme.fontS + 1
              wrapMode: Text.Wrap
            }
          }
        }
      }
    }

    // Past answers matching what's typed, newest first.
    ColumnLayout {
      Layout.fillWidth: true
      visible: matches.count > 0
      spacing: 4

      Label {
        text: "Earlier answers"
        color: Theme.subtext
        font.pixelSize: Theme.fontS
      }
      Repeater {
        id: matches
        model: History.search(input.text, 4)
        Rectangle {
          required property var modelData
          Layout.fillWidth: true
          implicitHeight: 52
          radius: Theme.radiusS
          color: hit.containsMouse ? Theme.raised : Theme.surface

          ColumnLayout {
            anchors { fill: parent; leftMargin: 12; rightMargin: 12; topMargin: 6; bottomMargin: 6 }
            spacing: 2
            RowLayout {
              Layout.fillWidth: true
              Label {
                Layout.fillWidth: true
                text: modelData.goal
                font.weight: Font.DemiBold
              }
              Label {
                text: modelData.when
                color: Theme.faint
                font.pixelSize: Theme.fontS
              }
            }
            Label {
              Layout.fillWidth: true
              text: modelData.body.replace(/\s+/g, " ")
              color: Theme.subtext
              font.pixelSize: Theme.fontS + 1
            }
          }
          MouseArea {
            id: hit
            anchors.fill: parent
            hoverEnabled: true
            cursorShape: Qt.PointingHandCursor
            onClicked: {
              Answer.show(true, modelData.goal, modelData.body, "From " + modelData.when);
              root.done();
            }
          }
        }
      }
    }

    // Standing tasks: what FRIDAY does on a schedule or a trigger, with the
    // two things you may want to do to one. Only shown when there are some.
    ColumnLayout {
      Layout.fillWidth: true
      visible: Tasks.entries.length > 0
      spacing: 4

      Label {
        text: "Standing tasks"
        color: Theme.subtext
        font.pixelSize: Theme.fontS
      }
      Repeater {
        model: Tasks.entries.slice(0, 4)
        Rectangle {
          required property var modelData
          Layout.fillWidth: true
          implicitHeight: 48
          radius: Theme.radiusS
          color: Theme.glassWell
          opacity: modelData.paused ? 0.6 : 1

          RowLayout {
            anchors { fill: parent; leftMargin: 12; rightMargin: 6 }
            spacing: 6
            ColumnLayout {
              Layout.fillWidth: true
              spacing: 1
              Label {
                Layout.fillWidth: true
                text: modelData.goal
                elide: Text.ElideRight
                font.weight: Font.DemiBold
              }
              Label {
                Layout.fillWidth: true
                text: modelData.when + (modelData.paused ? " · paused" : "")
                color: Theme.faint
                font.pixelSize: Theme.fontS
              }
            }
            IconButton {
              tooltip: modelData.paused ? "Resume this task" : "Pause this task"
              icon: modelData.paused ? Icons.play : Icons.pause
              size: 28
              iconSize: 14
              onClicked: Tasks.setPaused(modelData.id, !modelData.paused)
            }
            IconButton {
              tooltip: "Delete this task"
              icon: Icons.close
              size: 28
              iconSize: 14
              onClicked: Tasks.remove(modelData.id)
            }
          }
        }
      }
      Label {
        visible: Tasks.entries.length > 4
        text: "and " + (Tasks.entries.length - 4) + " more: friday tasks"
        color: Theme.faint
        font.pixelSize: Theme.fontS
      }
    }

    // What FRIDAY did on the desktop lately, so a window that moved or an app
    // that opened has an explanation. Only shown when there is something.
    ColumnLayout {
      Layout.fillWidth: true
      visible: Actions.entries.length > 0
      spacing: 4

      Label {
        text: "What FRIDAY did"
        color: Theme.subtext
        font.pixelSize: Theme.fontS
      }
      Repeater {
        model: Actions.entries.slice(0, 4)
        RowLayout {
          required property var modelData
          Layout.fillWidth: true
          spacing: 8
          Rectangle {
            implicitWidth: 8
            implicitHeight: 8
            radius: 4
            color: modelData.ok ? Theme.ok : Theme.error
          }
          Label {
            Layout.fillWidth: true
            text: modelData.text + (modelData.ok ? "" : " (didn't work)")
            elide: Text.ElideRight
            color: modelData.ok ? Theme.text : Theme.error
            font.pixelSize: Theme.fontS + 1
          }
          Label {
            text: modelData.when
            color: Theme.faint
            font.pixelSize: Theme.fontS
          }
        }
      }
      Label {
        text: "All of it: friday actions"
        color: Theme.faint
        font.pixelSize: Theme.fontS
      }
    }

    // One-press questions about what's in front of you.
    RowLayout {
      Layout.fillWidth: true
      spacing: 8
      Chip { icon: Icons.selection; text: "Selection"; onClicked: { Friday.askSelection(); root.done(); } }
      Chip { icon: Icons.screen; text: "Screen"; onClicked: { Friday.askScreen(); root.done(); } }
      Item { Layout.fillWidth: true }
      IconButton { tooltip: "Past answers"; icon: Icons.history; size: 30; iconSize: 16; onClicked: { Friday.answers(); root.done(); } }
      IconButton { tooltip: "Check FRIDAY (doctor)"; icon: Icons.doctor; size: 30; iconSize: 16; onClicked: { Friday.doctor(); root.done(); } }
    }

    // The last answer.
    Rectangle {
      Layout.fillWidth: true
      visible: Friday.lastGoal !== "" || Friday.lastDetail !== ""
      implicitHeight: last.implicitHeight + 28
      radius: Theme.radiusS + 4
      color: Theme.glassWell

      ColumnLayout {
        id: last
        anchors { left: parent.left; right: parent.right; top: parent.top; margins: 14 }
        spacing: 6
        RowLayout {
          Layout.fillWidth: true
          spacing: 8
          Rectangle {
            implicitWidth: outcome.implicitWidth + 14
            implicitHeight: 20
            radius: 10
            color: Theme.alpha(Friday.lastFailed ? Theme.error : Theme.ok, 0.18)
            Label {
              id: outcome
              anchors.centerIn: parent
              text: Friday.lastOutcome || "answer"
              font.pixelSize: Theme.fontS
              font.weight: Font.DemiBold
              color: Friday.lastFailed ? Theme.error : Theme.ok
            }
          }
          Label {
            Layout.fillWidth: true
            text: Friday.lastGoal
            color: Theme.subtext
            font.pixelSize: Theme.fontS + 1
          }
          IconButton {
            tooltip: "Copy"
            visible: Friday.lastDetail !== ""
            icon: Icons.copy
            size: 26
            iconSize: 14
            onClicked: Friday.copy(Friday.lastDetail)
          }
        }
        Label {
          Layout.fillWidth: true
          visible: text !== ""
          text: Friday.lastDetail
          wrapMode: Text.Wrap
          maximumLineCount: 8
          elide: Text.ElideRight
          textFormat: Text.PlainText
        }
      }
    }
  }

  // Count ask entries ("date name") in command-use.log, matching first_hour.rs.
  function countAsks(text) {
    let n = 0;
    for (const line of String(text || "").split("\n")) {
      const parts = line.trim().split(/\s+/);
      if (parts.length >= 2 && parts[1] === "ask") n++;
    }
    return n;
  }

  function skipFirstHour() {
    root.firstHourDone = true;
    Quickshell.execDetached(["friday", "first-hour", "done"]);
  }

  // @file for a path, in quotes when it has spaces.
  function fileMention(path) { return /\s/.test(path) ? '@file "' + path + '"' : "@file " + path; }

  function send() {
    const q = input.text.trim();
    if (q === "")
      return;
    Friday.ask(q);
    input.text = "";
    root.done();
  }
}
