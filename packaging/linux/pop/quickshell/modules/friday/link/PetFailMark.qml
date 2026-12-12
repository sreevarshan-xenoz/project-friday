import QtQuick

// What the pet holds after an ask or goal fails (switch: pet-ring): a small still "!" (a
// shape, no colour alone), the same drawing as FRIDAY Shell's. A click on the pet or on the
// mark opens the PetWhyCard (the pet calls card.toggle); a screen reader presses it through
// Accessible.onPressAction. A still drawing: no timer, no animation, nothing runs.
Rectangle {
  id: mark

  // The PetWhyCard this mark belongs to.
  property var card: null
  property color errorColor: "#e0436b"
  property color glyphColor: "#101010"
  property string fontFamily: ""

  visible: mark.card !== null && mark.card.markShown
  width: 20
  height: 20
  radius: 10
  color: mark.errorColor
  Accessible.role: Accessible.Button
  Accessible.name: "That didn't finish. Click to see why"
  Accessible.onPressAction: if (mark.card) mark.card.toggle()
  Text {
    anchors.centerIn: parent
    text: "!"
    font.bold: true
    font.pixelSize: 13
    font.family: mark.fontFamily
    color: mark.glyphColor
  }
}
