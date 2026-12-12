pragma Singleton

import QtQuick
import Quickshell
import Quickshell.Io

// IPC target `notifications` (Super+comma keys, `friday ask "dnd on"` and its
// undo): dismissOne, dismissAll, invokeLast, toggleDnd, setDnd <true|false>,
// isDnd (the string "true" or "false": the undo of `dnd on` reads it).
// The notification server is the desktop's own; it answers through the
// FridayLink adapter (dnd, setDnd, dismissOne, dismissAll, invokeLast).
Singleton {
  id: root

  readonly property bool dnd: FridayLink.adapter !== null && FridayLink.adapter.dnd === true

  IpcHandler {
    target: "notifications"
    function dismissOne(): void { FridayLink.call("dismissOne"); }
    function dismissAll(): void { FridayLink.call("dismissAll"); }
    function invokeLast(): void { FridayLink.call("invokeLast"); }
    function toggleDnd(): void { FridayLink.call("setDnd", !root.dnd); }
    function setDnd(on: bool): void { FridayLink.call("setDnd", on); }
    function isDnd(): string { return root.dnd ? "true" : "false"; }
  }
}
