import QtQuick
import Quickshell
import qs.link

// Opens a terminal running `friday <args>`: for the commands that need a person
// at a terminal by design (they refuse to run from a page). Each argument goes
// as its own word, so nothing typed on a page is read by a shell.
Item {
  // Not drawn, and not a layout item.
  visible: false

  function run(title, args) {
    Launch.run(["foot", "-T", "FRIDAY · " + title, "bash", "-c",
      "friday \"$@\"; echo; read -rsn1 -p 'Press any key to close.'", "friday"].concat(args));
  }
}
