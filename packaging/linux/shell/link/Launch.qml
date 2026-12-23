pragma Singleton

import QtQuick
import Quickshell

// The one way FRIDAY Shell starts a program (static.sh fails on any other). A
// FRIDAY link file (shared with Material and Pop, which use it the same way).
// When the shell draws in software, `friday shell` gives quickshell
// QT_QUICK_BACKEND=software (and FRIDAY_SHELL_OWN_BACKEND, to say it is the
// shell's own choice): a program started from here must not inherit it, or every
// Qt app would be drawn in software too.
Singleton {
  readonly property bool ownBackend: Quickshell.env("FRIDAY_SHELL_OWN_BACKEND") === "1"
  readonly property var childEnv: ownBackend ? ({ QT_QUICK_BACKEND: null, FRIDAY_SHELL_OWN_BACKEND: null }) : ({})

  function run(cmd) { Quickshell.execDetached({ command: cmd, environment: childEnv }); }

  // What DesktopEntry.execute() does: the entry's command in its working folder.
  function entry(e) {
    Quickshell.execDetached({ command: e.command, workingDirectory: e.workingDirectory, environment: childEnv });
  }
}
