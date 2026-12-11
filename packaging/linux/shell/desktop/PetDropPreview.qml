import QtQuick
import Quickshell.Io

// Preview hook for the pet's drop card (switch: pet-drop): shows the card as
// if something had been dropped, to check it where a real drag is hard to
// make. It asks nothing; the card still needs a click.
//   friday shell ipc petdrop stage files "/a/one.txt\n/a/two.txt"
//   friday shell ipc petdrop stage text "some words"
//   friday shell ipc petdrop stage url https://example.com/a/page
// (Kept out of Pet.qml so that file stays lintable.)
Item {
  signal staged(string kind, string value)
  IpcHandler {
    target: "petdrop"
    function stage(kind: string, value: string): void { staged(kind, value); }
  }
}
