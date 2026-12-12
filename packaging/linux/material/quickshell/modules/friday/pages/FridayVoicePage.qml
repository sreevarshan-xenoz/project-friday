import QtQuick
import QtQuick.Layouts
import Quickshell
import qs.modules.common
import qs.modules.common.widgets
import qs.modules.friday
import qs.modules.friday.pages

// FRIDAY Settings > Voice: the same commands as FRIDAY Shell's settings/
// VoicePage.qml (`friday voice speak ...`, `friday say`). New in FRIDAY Material.
ContentPage {
  id: page
  forceWidth: false

  ContentSection {
    icon: "record_voice_over"
    title: "Spoken answers"

    FridayLabel {
      Layout.fillWidth: true
      text: "FRIDAY can read its answers out loud, in a voice made on this computer. Nothing is sent anywhere to speak. It downloads once (about 85 MB) and needs no graphics card. Kokoro is a bigger, more expressive voice (about 150 MB)."
      wrapMode: Text.Wrap
      elide: Text.ElideNone
      color: FridayTheme.subtext
    }

    FridayToggle {
      id: speak
      Layout.topMargin: 6
      title: "Read answers out loud"
      detail: "FRIDAY reads each answer as it appears, a sentence at a time. Code is skipped."
      statusArgs: ["voice", "speak", "status"]
      onArgs: ["voice", "speak", "on"]
      offArgs: ["voice", "speak", "off"]
      onText: "Spoken answers: on"
    }

    FridayCmd {
      id: setup
      args: ["voice", "speak", "setup"]
      onFinished: { speak.refresh(); voices.run(); }
    }
    FridayCmd {
      id: small
      args: ["voice", "speak", "setup", "kokoro"]
      onFinished: { speak.refresh(); voices.run(); }
    }
    Flow {
      Layout.fillWidth: true
      Layout.topMargin: 6
      spacing: 8
      FridayChip {
        primary: true
        text: setup.running ? "Downloading…" : "Download the voice"
        onClicked: setup.run()
      }
      FridayChip {
        text: small.running ? "Downloading…" : "Kokoro, more expressive (150 MB)"
        onClicked: small.run()
      }
      FridayChip { text: "Hear it"; onClicked: Quickshell.execDetached(["friday", "say", "Hi, I'm FRIDAY. This is how I sound."]) }
      FridayChip { text: "Stop"; onClicked: Quickshell.execDetached(["friday", "say", "--stop"]) }
    }
    FridayOutput { text: setup.output + small.output }
  }

  // The installed voice's names, as `friday voice speak voices` prints them ("0 Bella").
  property var names: []
  FridayCmd {
    id: voices
    args: ["voice", "speak", "voices"]
    onFinished: output => page.names = output.split("\n")
      .map(l => l.trim().match(/^(\d+) (.+)$/)).filter(m => m !== null).map(m => ({ n: Number(m[1]), name: m[2] }))
  }
  Component.onCompleted: voices.run()

  ContentSection {
    visible: page.names.length > 0
    icon: "graphic_eq"
    title: "Voice"

    Flow {
      Layout.fillWidth: true
      spacing: 6
      Repeater {
        model: page.names
        FridayChip {
          required property var modelData
          text: modelData.name
          onClicked: {
            Quickshell.execDetached(["friday", "voice", "speak", "voice", String(modelData.n)]);
            Quickshell.execDetached(["friday", "say", "Hi, I'm FRIDAY. This is how I sound."]);
          }
        }
      }
    }
  }
}
