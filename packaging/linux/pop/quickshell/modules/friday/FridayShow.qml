pragma Singleton

import QtQuick
import Quickshell

// Whether FRIDAY's panel (FridayPanel.qml) is up. The bar's FRIDAY key, the launcher's Ask
// FRIDAY row and `friday shell friday` (the link's ShellBus) open and close it through here.
// New in FRIDAY Pop; not part of upstream.
Singleton {
  id: root

  property bool panel: false
  function toggle() { root.panel = !root.panel; }
  function show() { root.panel = true; }
  function hide() { root.panel = false; }
}
