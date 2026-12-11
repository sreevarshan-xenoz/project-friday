pragma Singleton
pragma ComponentBehavior: Bound

import QtQuick
import Quickshell
import qs.services

/**
 * Slim CalendarIcsFileImport stand-in for standalone apps: imports local .ics
 * files directly through CalendarService.
 */
Singleton {
    id: root

    property string lastStatus: ""

    function importSourceFile(path) {
        const clean = String(path ?? "").trim();
        if (!clean)
            return false;
        const ok = CalendarService.importFromIcs(clean, false);
        root.lastStatus = ok ? Translation.tr("Imported calendar file.") : Translation.tr("Could not import file.");
        return ok;
    }

    // FRIDAY: import what FRIDAY lists in ~/.config/friday/calendars (the list `friday calendar`
    // reads: one .ics file or folder of them a line, `~` allowed, `#` lines ignored).
    Process {
        id: fridayListProcess
        command: ["bash", "-c",
            "f=\"${XDG_CONFIG_HOME:-$HOME/.config}/friday/calendars\"; [ -f \"$f\" ] || exit 0; " +
            "grep -v '^[[:space:]]*#' \"$f\" | while IFS= read -r l; do " +
            "l=\"${l/#\\~/$HOME}\"; [ -n \"$l\" ] || continue; " +
            "if [ -d \"$l\" ]; then find \"$l\" -maxdepth 1 -name '*.ics'; elif [ -f \"$l\" ]; then printf '%s\\n' \"$l\"; fi; done"]
        stdout: StdioCollector {
            onStreamFinished: {
                const paths = this.text.split("\n").map(l => l.trim()).filter(l => l.length > 0);
                if (paths.length === 0)
                    root.lastStatus = Translation.tr("FRIDAY's calendar list is empty (~/.config/friday/calendars).");
                paths.forEach(p => root.importSourceFile(p));
            }
        }
    }

    function importFridayList() {
        if (!CalendarService.khalAvailable) {
            root.open();
            return;
        }
        fridayListProcess.running = true;
    }

    function open() {
        Quickshell.execDetached(["qs", "-c", "ii", "ipc", "call", "calendar", "open"]);
    }
}
