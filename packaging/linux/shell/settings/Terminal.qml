import QtQuick
import Quickshell

// Opens a terminal running `friday <args>`: for the commands that need a person
// at a terminal by design (they refuse to run from a page). Each argument goes
// as its own word, so nothing typed on a page is read by a shell.
Item {
  // Not drawn, and not a layout item.
  visible: false

  function run(title, args) {
    Quickshell.execDetached(["foot", "-T", "FRIDAY · " + title, "bash", "-c",
      "friday \"$@\"; echo; read -rsn1 -p 'Press any key to close.'", "friday"].concat(args));
  }
}
