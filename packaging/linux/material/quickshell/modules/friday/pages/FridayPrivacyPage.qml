import QtQuick
import QtQuick.Layouts
import Quickshell
import qs.modules.common
import qs.modules.common.widgets
import qs.modules.friday
import qs.modules.friday.pages

// FRIDAY Settings > Privacy: what FRIDAY may read, and what it forgets. The same
// commands as FRIDAY Shell's settings/PrivacyPage.qml. New in FRIDAY Material.
ContentPage {
  id: page
  forceWidth: false

  ContentSection {
    icon: "visibility"
    title: "What FRIDAY may read"

    FridayToggle {
      title: "Name the app when asking about a selection"
      detail: "A question about selected text says which app and window it came from, so answers fit. Off: only the text is sent."
      statusArgs: ["app-context", "status"]
      onArgs: ["app-context", "on"]
      offArgs: ["app-context", "off"]
      onText: "On:"
    }
    FridayToggle {
      title: "Read a window's text for screen questions"
      detail: "FRIDAY may send a window's text instead of a screenshot when you ask about your screen. The text can include words you can't see. Password fields are skipped. Off by default."
      statusArgs: ["screen-text", "status"]
      // The detail above is the disclosure the CLI would otherwise ask about.
      onArgs: ["screen-text", "on", "--yes"]
      offArgs: ["screen-text", "off"]
      onText: "Screen text: on"
    }
    FridayToggle {
      title: "Remember what was on screen (\"what was that…?\")"
      detail: "Keeps the text of the window in front every 30 seconds, on this computer only, for 3 hours. No screenshots; never password fields or private windows (a Chromium incognito window can't be told apart: don't use recall with one open). When you ask \"what was that…\", the matching passages go to your local model, or to your cloud provider if you have none. Turning it off forgets it all."
      statusArgs: ["recall", "status"]
      onArgs: ["recall", "on", "--yes"]
      offArgs: ["recall", "off"]
      onText: "Recall: on"
    }
    FridayToggle {
      title: "Listen for \"hey Friday\""
      detail: "Listens to your microphone all the time, on this computer only, and turns speech into text with the local voice model. Nothing is recorded or sent unless a piece begins with \"hey Friday\"; then only what you say next is asked. A microphone mark shows in the bar while it listens. Needs voice set up (friday voice setup). Off by default."
      statusArgs: ["wake", "status"]
      onArgs: ["wake", "on", "--yes"]
      offArgs: ["wake", "off"]
      onText: "Wake word: on"
    }
  }

  FridayCmd { id: sent; args: ["sent", "20"] }
  FridayCmd { id: forget; onFinished: page.confirming = "" }

  // What the person is being asked to confirm ("" = nothing).
  property string confirming: ""
  readonly property var forgettable: [
    ["Forget my answers", "answers", "all saved answers"],
    ["Forget what left this computer", "sent", "the list of what was sent to AI providers"],
    ["Forget everything", "all", "answers, that list, memory and the desktop action log"]
  ]

  ContentSection {
    icon: "delete_history"
    title: "What left, and forgetting"

    Flow {
      Layout.fillWidth: true
      spacing: 8
      FridayChip { text: sent.running ? "Looking…" : "What left this computer"; onClicked: sent.run() }
      Repeater {
        model: page.forgettable
        FridayChip {
          required property var modelData
          text: modelData[0]
          onClicked: page.confirming = modelData[1]
        }
      }
    }

    FridayAsk {
      visible: page.confirming !== ""
      Layout.topMargin: 6
      text: {
        for (const f of page.forgettable) if (f[1] === page.confirming) return "Really forget " + f[2] + "? This can't be undone.";
        return "";
      }
      FridayChip { primary: true; text: forget.running ? "Forgetting…" : "Yes, forget"; onClicked: { forget.args = ["forget", page.confirming, "--yes"]; forget.run(); } }
      FridayChip { text: "Cancel"; onClicked: page.confirming = "" }
    }
    FridayOutput { text: forget.output !== "" ? forget.output : sent.output }
  }
}
