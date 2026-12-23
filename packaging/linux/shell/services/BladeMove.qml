pragma Singleton

import QtQuick
import Quickshell
import Quickshell.Io
import qs.common
import qs.link

// Shift+click a blade of the aperture ring: send the window in front to that
// workspace and stay here; Ctrl+Shift+click: send it and go with it. A real
// drag of a window onto the bar can't work (Hyprland runs window drags itself
// and the bar never sees them), so this is the nearest cheap thing. One
// hyprctl dispatch per click, nothing runs in between. Hyprland only, and
// only while a window has focus. The switch blade-move turns it off.
Singleton {
  id: root

  readonly property bool on: Config.featureOn("blade-move")

  // The dispatch for workspace id, as a hyprctl argument list; empty when
  // nothing should happen (switch off, not Hyprland, no focused window).
  // follow false is Hyprland's "silent" move.
  function command(id, follow, onHyprland, hasWindow) {
    if (!root.on || !onHyprland || !hasWindow || !(id >= 1))
      return [];
    return ["hyprctl", "dispatch",
      "hl.dsp.window.move({ workspace = \"" + id + "\"" + (follow ? "" : ", follow = false") + " })"];
  }

  function run(id, follow, onHyprland, hasWindow) {
    const c = root.command(id, follow, onHyprland, hasWindow);
    if (c.length)
      Launch.run(c);
    return c.length > 0;
  }

  // For the shell check (no Hyprland in a headless test): the same call the
  // ring makes, with the compositor and window answers given.
  IpcHandler {
    target: "blademove"
    function run(id: int, follow: bool, onHyprland: bool, hasWindow: bool): bool { return root.run(id, follow, onHyprland, hasWindow); }
    function command(id: int, follow: bool, onHyprland: bool, hasWindow: bool): string { return root.command(id, follow, onHyprland, hasWindow).join(" "); }
  }
}
