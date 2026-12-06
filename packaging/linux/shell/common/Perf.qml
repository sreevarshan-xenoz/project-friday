pragma Singleton

import QtQuick
import Quickshell
import Quickshell.Io
import Quickshell.Services.UPower

// How much the shell may spend: "full", "balanced" or "low". The setting
// (shell.json "performance", friday shell performance) is auto, full or low.
// Auto: low on a battery under 20% or on a weak machine (2 or fewer CPU
// cores, or under 3 GB of memory, read once), balanced on a battery, full
// when plugged in.
Singleton {
  id: root

  readonly property string mode: ["full", "low"].includes(Config.pick("performance", "auto")) ? Config.pick("performance", "auto") : "auto"

  property bool weak: false
  readonly property var battery: UPower.displayDevice
  readonly property bool hasBattery: battery !== null && battery.ready && battery.isLaptopBattery
  readonly property bool onBattery: hasBattery && UPower.onBattery
  readonly property int pct: hasBattery ? Math.round(battery.percentage * 100) : 100

  readonly property string tier: mode !== "auto" ? mode
    : (weak || (onBattery && pct < 20)) ? "low" : onBattery ? "balanced" : "full"

  // CPU cores and memory (kB), read once.
  Process {
    command: ["sh", "-c", "nproc; awk '/^MemTotal/ {print $2}' /proc/meminfo"]
    running: true
    stdout: StdioCollector {
      onStreamFinished: {
        const p = text.trim().split(/\s+/).map(Number);
        root.weak = p[0] <= 2 || p[1] < 3000000;
      }
    }
  }
}
