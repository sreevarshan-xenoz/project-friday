pragma Singleton

import QtQuick
import Quickshell

// The FRIDAY link: what FRIDAY expects of whichever Quickshell desktop runs it
// (FRIDAY Shell, FRIDAY Material, FRIDAY Pop). This folder is the one definition of that
// contract, and it needs nothing from either desktop (only QtQuick, Quickshell
// and its Io, Wayland and Pipewire modules):
//   - files it reads: state.json, panic, quiet, friday-say.pid, last-memories,
//     features-off (Friday, Etiquette, Answer, FridayFeatures);
//   - IPC targets the CLI and the daemon call: answer, ring, captions, tour,
//     shell (drawers), notifications (Answer, Ring, Captions, Tour, ShellBus,
//     NotificationsBus);
//   - what it tells the daemon: friday-ctl presence set (Presence).
// Each desktop keeps its own copy of this folder (friday-link/sync.sh writes
// them, and the static checks fail when a copy differs), so edit it here only.
//
// What differs between desktops goes through `adapter`, an object the desktop
// sets once at start-up. Everything on it is optional; a missing one is logged
// and does nothing:
//   look                       "friday" | "material" | "pop"
//   dnd                        bool, do-not-disturb is on
//   setDnd(on)                 turn it on or off
//   dismissOne(), dismissAll(), invokeLast()   the newest notification
//   toggleDrawer(name), openDrawer(name), closeDrawers()
//                              name: friday | control | calendar | launcher | session
//   tourBegin(name, free, phone)   take the tour another way than a card
Singleton {
  id: root

  property var adapter: null

  readonly property string look: adapter && adapter.look ? String(adapter.look) : "none"

  function has(fn) {
    return root.adapter !== null && typeof root.adapter[fn] === "function";
  }

  function call(fn, ...args) {
    if (!root.has(fn)) {
      console.log("friday-link: " + fn + " is not available in the " + root.look + " look");
      return undefined;
    }
    return root.adapter[fn].apply(root.adapter, args);
  }
}
