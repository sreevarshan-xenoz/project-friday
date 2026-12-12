pragma Singleton

import QtQuick
import Quickshell
import qs.link

// FRIDAY Shell's side of the FRIDAY link (friday-link/FridayLink.qml): what the
// shared IPC targets (shell, notifications, tour) do here.
Singleton {
  id: root

  readonly property string look: "friday"

  readonly property bool dnd: Notifs.dnd
  function setDnd(on) { Notifs.dnd = on; }
  function dismissOne() { Notifs.dismissNewest(); }
  function dismissAll() { Notifs.clearAll(); }
  function invokeLast() { Notifs.invokeNewest(); }

  function toggleDrawer(name) { Shell.toggle(name); }
  function openDrawer(name) { Shell.open(name); }
  function closeDrawers() { Shell.close(); }
}
