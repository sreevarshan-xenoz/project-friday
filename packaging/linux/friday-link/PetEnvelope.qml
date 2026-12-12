import QtQuick

// What the pet holds while FRIDAY waits for your OK (switch: pet-approvals): a small
// envelope on the pet, the same drawing as FRIDAY Shell's. A click on the pet or the
// envelope opens the PetApprovalCard (the pet calls card.toggle); a screen reader
// presses it through Accessible.onPressAction. A still drawing: no timer, no animation.
Item {
  id: envelope

  // The PetApprovalCard this envelope belongs to.
  property var card: null
  property color surfaceColor: "#202020"
  property color warnColor: "#e0a030"

  visible: envelope.card !== null && envelope.card.holding
  width: 34
  height: 24
  Accessible.role: Accessible.Button
  Accessible.name: "FRIDAY is waiting for your OK: " + (envelope.card ? envelope.card.kindText : "") + ". Open the card"
  Accessible.onPressAction: if (envelope.card) envelope.card.toggle(0)
  Rectangle {
    anchors.fill: parent
    radius: 4
    color: envelope.surfaceColor
    border.width: 2
    border.color: envelope.warnColor
  }
  // The flap: two lines meeting in the middle.
  Rectangle { x: 2; y: 6; width: 18; height: 2; rotation: 28; color: envelope.warnColor; transformOrigin: Item.Left }
  Rectangle { x: 32; y: 6; width: 18; height: 2; rotation: 152; color: envelope.warnColor; transformOrigin: Item.Left }
}
