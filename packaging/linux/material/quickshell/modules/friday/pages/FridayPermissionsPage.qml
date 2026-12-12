import QtQuick
import QtQuick.Layouts
import qs.modules.common
import qs.modules.common.widgets
import qs.modules.friday
import qs.modules.friday.pages

// FRIDAY Settings > Permissions: what FRIDAY is allowed to do on this computer.
// The same commands as FRIDAY Shell's settings/PermissionsPage.qml. New in
// FRIDAY Material.
ContentPage {
  id: page
  forceWidth: false

  FridayCmd { id: autonomyStatus; args: ["autonomy", "status"] }
  FridayCmd { id: autonomySet; onFinished: autonomyStatus.run() }
  // Kinds of step that went well; FRIDAY offers (never decides) to stop asking about them.
  FridayCmd { id: classesStatus; args: ["autonomy", "classes"] }
  FridayCmd { id: classesReset; args: ["autonomy", "classes", "reset", "all"]; onFinished: classesStatus.run() }
  FridayCmd { id: phoneStatus; args: ["phone", "status"] }
  FridayCmd { id: phoneOn; args: ["phone", "on", "--yes"]; onFinished: phoneStatus.run() }
  FridayCmd { id: phoneOff; args: ["phone", "off"]; onFinished: phoneStatus.run() }
  FridayCmd { id: faceStatus; args: ["face", "status"] }
  FridayCmd { id: helperStatus; args: ["helper", "status"] }
  Component.onCompleted: { phoneStatus.run(); faceStatus.run(); helperStatus.run(); autonomyStatus.run(); classesStatus.run(); }

  ContentSection {
    icon: "tune"
    title: "How much FRIDAY may do on its own"

    FridayLabel {
      Layout.fillWidth: true
      text: "What FRIDAY is allowed to do on this computer. Every switch shows the real setting, and anything that deletes, closes or sends still asks first."
      wrapMode: Text.Wrap
      elide: Text.ElideNone
      color: FridayTheme.subtext
    }
    Flow {
      Layout.fillWidth: true
      Layout.topMargin: 6
      spacing: 8
      Repeater {
        model: [
          { mode: "ask-all", label: "Ask before every action" },
          { mode: "ask-risky", label: "Ask only for risky ones" },
          { mode: "act", label: "Act, then tell me" }
        ]
        FridayChip {
          required property var modelData
          text: modelData.label
          primary: autonomyStatus.output.indexOf("Autonomy: " + modelData.mode + " ") === 0
          onClicked: { autonomySet.args = ["autonomy", modelData.mode]; autonomySet.run(); }
        }
      }
    }
    FridayLabel {
      Layout.fillWidth: true
      text: autonomyStatus.output.replace(/^Autonomy: [a-z-]+ \(?/, "").replace(/\)\s*$/, "")
      wrapMode: Text.Wrap
      elide: Text.ElideNone
      color: FridayTheme.subtext
      font.pixelSize: Appearance.font.pixelSize.smaller
    }

    FridayLabel { Layout.topMargin: 8; text: "Kinds of step it may do without asking"; font.weight: Font.DemiBold }
    FridayLabel {
      Layout.fillWidth: true
      text: classesStatus.output
      wrapMode: Text.Wrap
      elide: Text.ElideNone
      color: FridayTheme.subtext
      font.pixelSize: Appearance.font.pixelSize.smaller
    }
    FridayChip { text: classesReset.running ? "Resetting…" : "Ask first for all of them again"; onClicked: classesReset.run() }
  }

  ContentSection {
    icon: "toggle_on"
    title: "Switches"

    FridayToggle {
      title: "Stop everything (panic)"
      detail: "Stops agents, standing tasks, voice, screen recall, clips and captions at once, and keeps them off until you turn this off. Also on Super+Ctrl+Shift+Escape."
      statusArgs: ["panic", "status"]
      onArgs: ["panic", "on"]
      offArgs: ["panic", "off"]
      onText: "Stopped by the panic switch"
    }
    FridayToggle {
      title: "Restart harmless services that fail"
      detail: "When sound, portals or a notification daemon fails, FRIDAY restarts it, checks 20 seconds later and tells you. At most twice an hour, never as root, never a system service. Every restart is in what I did without asking."
      statusArgs: ["self-fix", "status"]
      onArgs: ["self-fix", "on"]
      offArgs: ["self-fix", "off"]
      onText: "Self-fix: on"
    }
    FridayToggle {
      title: "Control my windows and apps"
      detail: "FRIDAY can focus, move and open windows, change the volume and music, and press buttons in apps. Closing a window or pressing something like Delete asks first. Turning it off restarts FRIDAY."
      statusArgs: ["desktop", "status"]
      onArgs: ["desktop", "on"]
      offArgs: ["desktop", "off"]
      onText: "Desktop control: on"
    }
    FridayToggle {
      title: "Run things on a schedule"
      detail: "\"Every morning at 8 tell me the weather\": FRIDAY repeats what you asked, with the same rules as any ask. Off: nothing repeats and no new ones can be made. Turning it off restarts FRIDAY."
      statusArgs: ["tasks", "status"]
      onArgs: ["tasks", "on"]
      offArgs: ["tasks", "off"]
      onText: "Standing tasks: on"
    }
  }

  // The same words `friday phone on` shows before it asks.
  property bool confirmingPhone: false

  ContentSection {
    icon: "smartphone"
    title: "Your phone"

    FridayLabel {
      Layout.fillWidth: true
      text: phoneStatus.output !== "" ? phoneStatus.output : "Checking…"
      wrapMode: Text.Wrap
      elide: Text.ElideNone
      color: FridayTheme.subtext
    }
    Flow {
      Layout.fillWidth: true
      spacing: 8
      FridayChip { primary: true; text: phoneOn.running ? "Starting…" : "Pair a phone"; onClicked: page.confirmingPhone = true }
      FridayChip { text: phoneOff.running ? "Stopping…" : "Turn the phone off"; onClicked: phoneOff.run() }
    }
    FridayAsk {
      visible: page.confirmingPhone
      text: "FRIDAY Mobile lets your phone see and control this computer, and answer FRIDAY's questions. Turning it on starts its server in your session (it starts at every sign-in until you turn it off here). Only phones you pair with a PIN shown here can connect."
      FridayChip { primary: true; text: "Turn it on"; onClicked: { page.confirmingPhone = false; phoneOn.run(); } }
      FridayChip { text: "Cancel"; onClicked: page.confirmingPhone = false }
    }
    FridayOutput { text: phoneOn.output !== "" ? phoneOn.output : phoneOff.output }
  }

  ContentSection {
    icon: "face"
    title: "Face unlock"

    FridayLabel {
      Layout.fillWidth: true
      text: faceStatus.output !== "" ? faceStatus.output : "Checking…"
      wrapMode: Text.Wrap
      elide: Text.ElideNone
      color: FridayTheme.subtext
    }
    FridayLabel {
      Layout.fillWidth: true
      text: "Setting it up looks at your face with the camera and changes login settings, so it asks for your password in a terminal: friday face setup"
      wrapMode: Text.Wrap
      elide: Text.ElideNone
      color: FridayTheme.faint
      font.pixelSize: Appearance.font.pixelSize.smaller
    }
  }

  ContentSection {
    icon: "admin_panel_settings"
    title: "System helper"

    FridayLabel {
      Layout.fillWidth: true
      text: helperStatus.output !== "" ? helperStatus.output : "Checking…"
      wrapMode: Text.Wrap
      elide: Text.ElideNone
      color: FridayTheme.subtext
    }
    FridayLabel {
      Layout.fillWidth: true
      text: "With the helper on, FRIDAY can update the system and install or remove packages, and every action asks for your approval in a system prompt. Turn it on or off in a terminal: friday helper enable"
      wrapMode: Text.Wrap
      elide: Text.ElideNone
      color: FridayTheme.faint
      font.pixelSize: Appearance.font.pixelSize.smaller
    }
  }
}
