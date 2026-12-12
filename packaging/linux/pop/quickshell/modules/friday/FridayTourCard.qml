import QtQuick
import QtQuick.Layouts
import Quickshell
import qs.modules.common
import qs.modules.common.widgets
import qs.modules.friday.link

// FRIDAY's first-login tour as a Pop card: the same steps as FRIDAY Shell's tour (they come
// from the link's Tour), at the bottom middle of the focused screen, popping up out of the
// bottom edge and swallowed back into it. The keys it asks for are drawn as keycaps. It never
// takes the keyboard: the tour asks you to press FRIDAY's keys in whatever app you are in, and
// moves on by itself when an answer arrives. Loaded by FridayHost only while the tour is on.
// This look's own welcome screen is switched off; this tour is the first-run guide.
// New in FRIDAY Pop; not part of upstream.
FridayPopWindow {
  id: win

  readonly property var mt: Theme.of(win)

  open: Tour.active
  edge: "bottom"
  contentWidth: 580
  contentHeight: card.height + 4
  windowNamespace: "sekaipop-friday-tour"

  Pill {
    id: card
    anchors.horizontalCenter: parent.horizontalCenter
    anchors.bottom: parent.bottom
    anchors.bottomMargin: 4
    width: 580
    height: content.implicitHeight + 2 * pad + mt.shadowOffset
    readonly property real pad: 18
    cornerRadius: mt.radiusOuter + 8
    ringWidth: mt.borderWidth
    innerRing: mt.cardRing
    fillColor: mt.surface

    Accessible.role: Accessible.Dialog
    Accessible.name: "FRIDAY tour: " + Tour.current.title

    ColumnLayout {
      id: content
      x: card.pad
      y: card.pad
      width: card.width - 2 * card.pad
      spacing: 10

      RowLayout {
        Layout.fillWidth: true
        spacing: 12
        FridayMark { size: 40; mode: "ready" }
        Text {
          Layout.fillWidth: true
          text: Tour.current.title
          wrapMode: Text.Wrap
          color: mt.ink
          font.family: mt.fontFamily
          font.pixelSize: 19
          font.weight: Font.ExtraBold
          font.styleName: mt.fontStyleBold
        }
        // Where you are in the tour.
        Row {
          spacing: 5
          Repeater {
            model: Tour.steps.length
            Rectangle {
              required property int index
              anchors.verticalCenter: parent.verticalCenter
              width: index === Tour.step ? 20 : 8
              height: 8
              radius: 4
              color: index <= Tour.step ? mt.accentCyan : Qt.rgba(mt.colBorder.r, mt.colBorder.g, mt.colBorder.b, 0.18)
              Behavior on width { enabled: FridayTheme.motion; NumberAnimation { duration: 140; easing.type: Easing.OutBack } }
            }
          }
        }
      }

      // The keys this step asks for, as keycaps.
      Row {
        visible: Tour.current.keys !== ""
        spacing: 6
        Repeater {
          model: Tour.current.keys.split("+")
          FridayKey {
            required property string modelData
            enabled: false
            opacity: 1
            text: modelData.trim()
          }
        }
      }

      Text {
        Layout.fillWidth: true
        text: Tour.current.body
        wrapMode: Text.Wrap
        color: mt.inkSub
        font.family: mt.fontFamily
        font.pixelSize: 14
        lineHeight: 1.15
      }
      Text {
        Layout.fillWidth: true
        visible: Tour.failedStep === Tour.step
        text: "That one didn't work. friday doctor (in a terminal) checks why, or skip this step."
        wrapMode: Text.Wrap
        color: "#c0305a"
        font.family: mt.fontFamily
        font.pixelSize: 13
      }
      Text {
        Layout.fillWidth: true
        visible: Tour.last && Tour.freeModels
        text: "You're on free models (OpenCode Zen, then Kilo or OVHcloud), which may keep what you send. For private work, connect your own account or key."
        wrapMode: Text.Wrap
        color: mt.inkSub
        font.family: mt.fontFamily
        font.pixelSize: 12
      }

      RowLayout {
        Layout.fillWidth: true
        spacing: 8
        FridayKey {
          visible: Tour.current.action !== undefined
          icon: "play_arrow"
          text: Tour.current.action ? Tour.current.action.label : ""
          onClicked: Quickshell.execDetached(["foot", "-T", "FRIDAY · " + Tour.current.action.label, "bash", "-c",
            Tour.current.action.command + "; echo; read -rsn1 -p 'Press any key to close.'"])
        }
        Item { Layout.fillWidth: true }
        FridayKey { visible: Tour.step > 0; text: "Back"; onClicked: Tour.back() }
        FridayKey { visible: !Tour.last; text: "Skip tour"; onClicked: Tour.finish() }
        FridayKey {
          lit: true
          text: Tour.last ? "Done" : (Tour.current.waits ? "Skip this step" : "Next")
          onClicked: Tour.next()
        }
      }
    }
  }
}
