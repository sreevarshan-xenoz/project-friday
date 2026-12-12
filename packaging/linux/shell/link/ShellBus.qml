pragma Singleton

import QtQuick
import Quickshell
import Quickshell.Io

// IPC target `shell` (`friday shell friday|control|calendar|launcher|session`,
// the keys of FRIDAY OS):
//   toggle <drawer>, open <drawer>, close
// A drawer is a panel of the desktop; which panel each name opens is the
// desktop's own, through the FridayLink adapter (toggleDrawer, openDrawer,
// closeDrawers).
Singleton {
  id: root

  readonly property var drawers: ["friday", "control", "calendar", "launcher", "session"]

  IpcHandler {
    target: "shell"
    function toggle(drawer: string): void { if (root.drawers.indexOf(drawer) !== -1) FridayLink.call("toggleDrawer", drawer); }
    function open(drawer: string): void { if (root.drawers.indexOf(drawer) !== -1) FridayLink.call("openDrawer", drawer); }
    function close(): void { FridayLink.call("closeDrawers"); }
  }
}
