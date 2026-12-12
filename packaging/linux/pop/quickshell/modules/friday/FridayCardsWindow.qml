import QtQuick
import QtQuick.Layouts
import Quickshell
import qs.modules.common
import qs.modules.common.widgets
import qs.modules.friday.link

// FRIDAY's notification cards (FridayCards.qml) at the top right of the focused screen, in the
// shell's own look: the keycap block with a plate, FRIDAY's mark, the text, and one keycap per
// action, popping out of the top edge and swallowed back into it (FridayPopWindow.qml). They
// are shown whatever do-not-disturb says, and the answering is done here, with the keyboard
// left to your window. Loaded by FridayHost only while a card is up. New in FRIDAY Pop.
FridayPopWindow {
  id: win

  readonly property var mt: Theme.of(win)

  open: FridayCards.cards.length > 0
  edge: "top"
  alignRight: true
  contentWidth: 430
  contentHeight: stack.implicitHeight + 6
  windowNamespace: "sekaipop-friday-cards"

  ColumnLayout {
    id: stack
    x: 0
    y: 0
    width: win.contentWidth
    spacing: 12

    Repeater {
      model: FridayCards.cards

      Pill {
        id: card
        required property var modelData
        readonly property var n: modelData.n
        readonly property bool critical: FridayCards.isCritical(n)
        Layout.fillWidth: true
        Layout.preferredHeight: inner.implicitHeight + 28 + mt.shadowOffset
        cornerRadius: mt.radiusOuter + 8
        ringWidth: critical ? 5 : mt.borderWidth
        innerRing: mt.cardRing
        fillColor: mt.surface

        ColumnLayout {
          id: inner
          x: 14
          y: 14
          width: card.width - 28 - 6
          spacing: 10

          RowLayout {
            Layout.fillWidth: true
            spacing: 10
            FridayMark { size: 34; mode: card.critical ? "stopped" : "ready" }
            Text {
              Layout.fillWidth: true
              text: card.n.summary
              wrapMode: Text.Wrap
              maximumLineCount: 3
              elide: Text.ElideRight
              color: mt.ink
              font.family: mt.fontFamily
              font.pixelSize: 16
              font.weight: Font.ExtraBold
              font.styleName: mt.fontStyleBold
            }
            FridayKey {
              visible: card.n.actions.length === 0
              compact: true
              icon: "close"
              Accessible.name: "Dismiss"
              onClicked: FridayCards.dismiss(card.modelData.key)
            }
          }
          Text {
            Layout.fillWidth: true
            visible: card.n.body !== ""
            text: card.n.body
            wrapMode: Text.Wrap
            maximumLineCount: 8
            elide: Text.ElideRight
            color: mt.inkSub
            font.family: mt.fontFamily
            font.pixelSize: 13
            lineHeight: 1.1
          }
          Flow {
            Layout.fillWidth: true
            visible: card.n.actions.length > 0
            spacing: 8
            Repeater {
              model: card.n.actions
              FridayKey {
                required property var modelData
                required property int index
                readonly property string id: String(modelData.identifier)
                readonly property bool no: id === "cancel" || id === "deny" || id === "reject" || id === "no"
                text: String(modelData.text)
                lit: !no && index === 0
                danger: no
                onClicked: FridayCards.invoke(card.modelData.key, id)
              }
            }
            FridayKey {
              compact: true
              text: "Dismiss"
              onClicked: FridayCards.dismiss(card.modelData.key)
            }
          }
        }
      }
    }
  }
}
