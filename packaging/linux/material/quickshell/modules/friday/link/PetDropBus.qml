pragma Singleton

import QtQuick
import Quickshell
import Quickshell.Io

// IPC target `petdrop`, a preview hook for the pet's drop card (switch: pet-drop):
// shows the card as if something had been dropped, to check it where a real drag is
// hard to make. It asks nothing; the card still needs a click. (A singleton, so the
// handler exists once even while a pet is briefly built twice at start-up.)
//   friday shell ipc petdrop stage files "/a/one.txt\n/a/two.txt"
//   friday shell ipc petdrop stage text "some words"
//   friday shell ipc petdrop stage url https://example.com/a/page
Singleton {
  id: root

  signal staged(string kind, string value)

  IpcHandler {
    target: "petdrop"
    function stage(kind: string, value: string): void { root.staged(kind, value); }
  }
}
