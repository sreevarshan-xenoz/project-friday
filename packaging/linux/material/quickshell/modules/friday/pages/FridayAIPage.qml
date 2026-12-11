import QtQuick
import QtQuick.Layouts
import Quickshell
import qs.modules.common
import qs.modules.common.widgets
import qs.modules.friday
import qs.modules.friday.pages

// FRIDAY Settings > AI: which model answers, your keys, and the local models.
// The same commands as FRIDAY Shell's settings/AIPage.qml (this is FRIDAY's AI,
// not Material's own assistant, which has its own page). New in FRIDAY Material.
ContentPage {
  id: page
  forceWidth: false

  // [label, provider id]
  readonly property var providers: [
    ["Free models", "opencode"], ["Google Gemini", "gemini"], ["Groq", "groq"],
    ["NVIDIA NIM", "nvidia-nim"], ["Runcrate", "runcrate"], ["AxForge", "axforge"], ["Empero", "empero"], ["OpenRouter", "openrouter"], ["Cerebras", "cerebras"]
  ]
  property string provider: "opencode"
  readonly property bool free: provider === "opencode"

  function inTerminal(title, cmd) {
    Quickshell.execDetached(["foot", "-T", "FRIDAY · " + title, "bash", "-c",
      cmd + "; echo; read -rsn1 -p 'Press any key to close.'"]);
  }

  FridayCmd { id: providersCmd; args: ["providers"] }
  FridayCmd { id: localAi; args: ["local-ai", "status"] }
  Component.onCompleted: { localAi.run(); providersCmd.run(); engines.run(); }

  ContentSection {
    icon: "neurology"
    title: "Right now"

    FridayLabel {
      Layout.fillWidth: true
      text: "FRIDAY thinks with a language model. Free models work with no account, but they may keep what you send. For anything private, use your own key, an account you already have, or keep everything on this computer."
      wrapMode: Text.Wrap
      elide: Text.ElideNone
      color: FridayTheme.subtext
    }
    // How each provider is doing right now (friday providers): a slow or
    // missing answer usually means a free limit was hit.
    FridayOutput { text: providersCmd.output }
    FridayChip { text: providersCmd.running ? "Checking…" : "Check again"; onClicked: providersCmd.run() }
  }

  FridayCmd {
    id: save
    onFinished: output => {
      // Only a saved key is cleared: after a failure it stays, to be fixed and sent again.
      if (/^(Saved|Using OpenCode)/m.test(output)) key.text = "";
      page.confirmingFree = false;
    }
  }
  // Saving a key adds it: the keys already saved stay, and FRIDAY can fall back
  // to them. Going back to the free models removes them, so it asks first.
  property bool confirmingFree: false

  ContentSection {
    icon: "key"
    title: "Choose the AI"

    Flow {
      Layout.fillWidth: true
      spacing: 8
      Repeater {
        model: page.providers
        FridayChip {
          required property var modelData
          text: modelData[0]
          primary: page.provider === modelData[1]
          onClicked: page.provider = modelData[1]
        }
      }
    }

    FridayField {
      id: key
      visible: !page.free
      Layout.topMargin: 6
      placeholder: "Paste your key here"
      echoMode: TextInput.Password
    }

    Flow {
      Layout.fillWidth: true
      Layout.topMargin: 6
      spacing: 8
      FridayChip {
        primary: true
        text: save.running ? "Saving…" : (page.free ? "Use the free models" : "Save my key")
        onClicked: {
          if (page.free) { page.confirmingFree = true; return; }
          save.args = ["setup-ai", "--keep-others", page.provider];
          save.run([], key.text);
        }
      }
    }
    FridayAsk {
      visible: page.confirmingFree
      text: "Use only the free models? Any AI keys you saved are removed from this computer (you can add them again later)."
      FridayChip {
        primary: true
        text: "Yes, free models only"
        onClicked: { save.args = ["setup-ai", "--only", "opencode"]; save.run([], ""); }
      }
      FridayChip { text: "Cancel"; onClicked: page.confirmingFree = false }
    }
    FridayOutput { text: save.output }
    FridayLabel {
      Layout.fillWidth: true
      text: "A saved key is added to the ones you already have; FRIDAY can fall back to them. It is stored only on this computer and never shown again."
      wrapMode: Text.Wrap
      elide: Text.ElideNone
      color: FridayTheme.faint
      font.pixelSize: Appearance.font.pixelSize.smaller
    }

    FridayToggle {
      id: freeTrain
      Layout.topMargin: 6
      title: "Fast free AI models (may train on prompts)"
      detail: freeTrain.statusOutput !== ""
        ? freeTrain.statusOutput
        : "Allow Kilo's router and fast keyless free models. Free model providers may log your prompts and use them to improve their services."
      statusArgs: ["free-models-train", "status"]
      onArgs: ["free-models-train", "yes"]
      offArgs: ["free-models-train", "no"]
      onText: "Free models may train: yes"
    }
  }

  // A download on its way: how far it is, refreshed every two seconds.
  readonly property int downloadPercent: {
    const m = localAi.output.match(/downloading .*: (\d+)%/);
    return m ? parseInt(m[1]) : -1;
  }
  Timer {
    interval: 2000
    repeat: true
    running: page.visible && localAi.output.indexOf("downloading") >= 0
    onTriggered: { localAi.args = ["local-ai", "status"]; localAi.run(); }
  }
  // Engines already on this computer (Ollama, llama.cpp) and the models they
  // have: "Use" answers with one, nothing downloaded.
  FridayCmd {
    id: engines
    args: ["local-ai", "engines", "--json"]
    property var found: []
    onFinished: (out) => { try { found = JSON.parse(out); } catch (e) { found = []; } }
  }
  FridayCmd { id: useModel; args: ["local-ai", "use"]; onFinished: { localAi.args = ["local-ai", "status"]; localAi.run(); engines.run(); } }

  // Local AI: who answers first. Auto: above 4B the local model, at 4B and
  // below cloud first while online (friday local-ai order).
  ContentSection {
    icon: "memory"
    title: "Local AI"

    Flow {
      Layout.fillWidth: true
      spacing: 8
      Repeater {
        model: [["Auto", "auto"], ["Local first", "local"], ["Cloud first", "cloud"]]
        FridayChip {
          required property var modelData
          text: modelData[0]
          primary: localAi.output.indexOf("Order: " + modelData[1] + ":") >= 0
          onClicked: { localAi.args = ["local-ai", "order", modelData[1]]; localAi.run(); }
        }
      }
      FridayChip { text: "Set up with Ollama"; onClicked: page.inTerminal("local AI", "friday setup-ai local --engine ollama") }
      FridayChip { text: "Set up with llama.cpp"; onClicked: page.inTerminal("local AI", "friday setup-ai local --engine llamacpp") }
    }
    FridayOutput { text: localAi.output }
    Rectangle {
      visible: page.downloadPercent >= 0
      Layout.fillWidth: true
      implicitHeight: 6
      radius: 3
      color: Appearance.colors.colLayer2
      Rectangle { width: parent.width * page.downloadPercent / 100; height: parent.height; radius: 3; color: Appearance.colors.colPrimary }
    }

    Repeater {
      model: engines.found
      ColumnLayout {
        id: engineRow
        required property var modelData
        Layout.fillWidth: true
        spacing: 4
        visible: modelData.installed
        FridayLabel {
          text: (modelData.engine === "ollama" ? "Ollama" : "llama.cpp") + (modelData.running ? " (running)" : " (installed, not running)")
          color: FridayTheme.faint
          font.pixelSize: Appearance.font.pixelSize.smaller
        }
        Flow {
          Layout.fillWidth: true
          spacing: 8
          Repeater {
            model: modelData.models
            FridayChip {
              required property var modelData
              text: "Use " + modelData.name + (modelData.size_mb > 0 ? " · " + (modelData.size_mb / 1024).toFixed(1) + " GB" : "") + (modelData.vision ? " · sees screenshots" : "")
              primary: localAi.output.indexOf("on, " + modelData.name + " ") >= 0
              onClicked: useModel.run([engineRow.modelData.engine, modelData.name])
            }
          }
        }
      }
    }
    FridayOutput { text: useModel.output }
    FridayLabel {
      Layout.fillWidth: true
      text: "Auto: a model above 4B answers first; a smaller one backs up cloud, so questions go to a cloud model first while you're online. Local first keeps them on this computer whenever the local model can answer."
      wrapMode: Text.Wrap
      elide: Text.ElideNone
      color: FridayTheme.faint
      font.pixelSize: Appearance.font.pixelSize.smaller
    }
  }

  ContentSection {
    icon: "more_horiz"
    title: "More ways"

    Flow {
      Layout.fillWidth: true
      spacing: 8
      FridayChip { text: "Use an account I already have"; onClicked: page.inTerminal("connect an account", "friday connect") }
      FridayChip { text: "Keep everything on this computer"; onClicked: page.inTerminal("private mode", "friday private on") }
    }
    FridayLabel {
      Layout.fillWidth: true
      text: "These two open a small window: signing in to an account happens there, and private mode installs a local model and asks for your computer password."
      wrapMode: Text.Wrap
      elide: Text.ElideNone
      color: FridayTheme.faint
      font.pixelSize: Appearance.font.pixelSize.smaller
    }
  }
}
