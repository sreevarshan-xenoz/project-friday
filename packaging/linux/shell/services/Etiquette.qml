pragma Singleton

import QtQuick
import Quickshell
import Quickshell.Services.Pipewire
import qs.common
import qs.services

// When FRIDAY's little extras step aside (switch: etiquette). They hide while
// an app is reading a video stream (a screen share, a camera: PipeWire
// "Stream/Input/Video") and while do-not-disturb is on, and come back by
// themselves with no comment. A fullscreen window already covers them (they
// sit on the Top layer) and the lock screen is above them. Only the kind of
// stream is read, never an app name or a title; nothing is stored.
Singleton {
  id: root

  // Every stream node, tracked so PipeWire fills in its properties.
  readonly property var streams: Pipewire.nodes.values.filter(n => n.isStream)
  PwObjectTracker { objects: root.streams }

  readonly property bool videoRead: streams.some(n => {
    const c = n.properties["media.class"];
    return c !== undefined && String(c) === "Stream/Input/Video";
  })

  readonly property bool hidden: Config.featureOn("etiquette") && (videoRead || Notifs.dnd)
}
