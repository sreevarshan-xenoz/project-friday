pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Layouts
import Quickshell
import Quickshell.Io
import qs
import qs.services
import qs.modules.common
import qs.modules.common.widgets
import qs.modules.common.functions
import qs.modules.ii.background.widgets
import qs.modules.friday
import qs.modules.friday.link

/*
 * FRIDAY on the desktop, as one of Material's background widgets (registered in
 * WidgetsRegistry as "friday"): FRIDAY Shell's desktop FRIDAY card in a Material card.
 * The logo and what FRIDAY is doing, an ask box (Enter sends it
 * to `friday ask`), the last answer, the standing tasks and a running timer or
 * reminder. Move it, scale it, pin it and lock it like any other widget. Hidden while
 * the switch `desktop-widgets` is off (friday feature desktop-widgets off). New in
 * FRIDAY Material.
 */
ExpressiveCardWidget {
  id: root

  configEntryName: "friday"
  designWidth: 330
  designHeight: 250
  visible: FridayFeatures.on("desktop-widgets")

  readonly property real padding: 16
  readonly property var last: FridayDesk.history.length > 0 ? FridayDesk.history[0] : null

  // ---- Timers and reminders (`friday timers`; switch: timer-card) ----
  property var timers: []
  property real now: Date.now() / 1000
  function parseTimers(t) {
    const rows = [];
    for (const line of String(t).split("\n")) {
      const f = line.split("\t");
      if (f.length >= 3 && Number(f[0]) > Date.now() / 1000) rows.push({ end: Number(f[0]), label: f.slice(2).join(" ").trim() });
    }
    rows.sort((a, b) => a.end - b.end);
    root.timers = rows;
    root.now = Date.now() / 1000;
  }
  function left(end) {
    const s = Math.max(0, Math.round(end - root.now));
    const h = Math.floor(s / 3600), m = Math.floor((s % 3600) / 60), r = s % 60;
    return (h > 0 ? h + ":" + String(m).padStart(2, "0") : m) + ":" + String(r).padStart(2, "0");
  }
  FileView {
    path: FridayDesk.stateDir + "/timers"
    watchChanges: true
    printErrors: false
    onFileChanged: reload()
    onLoaded: root.parseTimers(text())
    onLoadFailed: root.timers = []
  }
  // Ticks once a second only while there is a timer to count and the desktop is showing.
  Timer {
    interval: 1000
    repeat: true
    running: root.live && root.timers.length > 0 && FridayFeatures.on("timer-card")
    onTriggered: {
      root.now = Date.now() / 1000;
      const live = root.timers.filter(t => t.end > root.now);
      if (live.length !== root.timers.length) root.timers = live;
    }
  }

  // ---- The mark and the state ----
  // The logo as a plain image (the animated mark, FridayOrb, costs about 48 MB here: its
  // shapes are drawn in the full-screen widget layer); the state is in the words beside it.
  Image {
    id: orb
    x: root.padding
    y: root.padding
    width: 44
    height: 44
    sourceSize: Qt.size(88, 88)
    source: Qt.resolvedUrl("../../assets/icons/friday.svg")
    opacity: Friday.mode === "offline" ? 0.55 : 1
    asynchronous: true
  }
  StyledText {
    x: orb.x + orb.width + 12
    y: root.padding + 2
    text: "FRIDAY"
    color: WidgetColorScheme.textColorOnBg
    font.family: Appearance.font.family.main
    font.pixelSize: Appearance.font.pixelSize.large
    font.letterSpacing: 3
    font.variableAxes: ({ "wght": 650, "wdth": 100, "ROND": 100 })
  }
  StyledText {
    x: orb.x + orb.width + 12
    y: root.padding + 24
    width: root.designWidth - x - root.padding
    elide: Text.ElideRight
    text: Friday.panicked ? "Stopped (panic)" : Friday.headline
    color: WidgetColorScheme.subtextColorOnBg
    font.family: Appearance.font.family.main
    font.pixelSize: Appearance.font.pixelSize.small
  }

  // ---- Ask without opening anything: Enter sends it ----
  Rectangle {
    id: ask
    x: root.padding
    y: 74
    width: root.designWidth - 2 * root.padding
    height: 44
    radius: root.pill(height)
    readonly property bool typing: entry.holding
    color: ask.typing ? ColorUtils.mix(WidgetColorScheme.accentColor, WidgetColorScheme.pillBgColor, 0.14) : WidgetColorScheme.pillBgColor
    Behavior on color { animation: Appearance.animation.elementMoveFast.colorAnimation.createObject(this) }

    // Over the field until it has the keys: a press there arms the keyboard first.
    MouseArea {
      anchors.fill: parent
      z: 2
      enabled: root.actionsEnabled && !ask.typing
      cursorShape: Qt.IBeamCursor
      onClicked: entry.begin()
    }
    TextInput {
      id: field
      anchors.left: parent.left
      anchors.leftMargin: 18
      anchors.right: parent.right
      anchors.rightMargin: 18
      anchors.verticalCenter: parent.verticalCenter
      enabled: root.actionsEnabled
      clip: true
      color: WidgetColorScheme.textColorOnBg
      selectionColor: WidgetColorScheme.accentColor
      selectedTextColor: WidgetColorScheme.onAccentColor
      font.family: Appearance.font.family.main
      font.pixelSize: Appearance.font.pixelSize.normal
      cursorVisible: ask.typing
      Keys.onReturnPressed: root.send()
      Keys.onEnterPressed: root.send()
      Keys.onEscapePressed: { field.text = ""; entry.end(); }
      StyledText {
        anchors.verticalCenter: parent.verticalCenter
        visible: field.text.length === 0
        text: ask.typing ? "Type, then Enter" : "Ask FRIDAY anything…"
        color: WidgetColorScheme.subtextColorOnBg
        font.family: Appearance.font.family.main
        font.pixelSize: Appearance.font.pixelSize.normal
      }
    }
    WidgetTextEntry { id: entry; field: field }
  }
  function send() {
    const q = field.text.trim();
    field.text = "";
    entry.end();
    if (q !== "") Quickshell.execDetached(["friday", "ask", q]);
  }

  // ---- The last answer, a line of it; a press opens the FRIDAY tab ----
  Column {
    visible: root.last !== null
    x: root.padding
    y: 132
    width: root.designWidth - 2 * root.padding
    spacing: 2
    StyledText {
      text: "LAST ANSWER"
      color: WidgetColorScheme.subtextColorOnBg
      opacity: 0.8
      font.family: Appearance.font.family.main
      font.pixelSize: Appearance.font.pixelSize.smallest
      font.letterSpacing: 1.5
    }
    StyledText {
      width: parent.width
      elide: Text.ElideRight
      text: root.last ? root.last.goal : ""
      color: WidgetColorScheme.textColorOnBg
      font.family: Appearance.font.family.main
      font.pixelSize: Appearance.font.pixelSize.small
      font.weight: Font.DemiBold
    }
    StyledText {
      width: parent.width
      wrapMode: Text.Wrap
      maximumLineCount: 2
      elide: Text.ElideRight
      text: root.last ? root.last.body.replace(/\s+/g, " ") : ""
      color: WidgetColorScheme.subtextColorOnBg
      font.family: Appearance.font.family.main
      font.pixelSize: Appearance.font.pixelSize.smaller
    }
  }
  onCardTapped: at => { if (at.y > 126 && at.y < 206) FridayLauncher.openTab(); }

  // ---- Standing tasks and the next timer ----
  StyledText {
    visible: FridayDesk.tasks.length > 0 || (root.timers.length > 0 && FridayFeatures.on("timer-card"))
    x: root.padding
    y: root.designHeight - root.padding - height
    width: root.designWidth - 2 * root.padding
    elide: Text.ElideRight
    color: WidgetColorScheme.accentColor
    font.family: Appearance.font.family.main
    font.pixelSize: Appearance.font.pixelSize.smaller
    text: {
      const parts = [];
      if (root.timers.length > 0 && FridayFeatures.on("timer-card"))
        parts.push(root.left(root.timers[0].end) + " " + root.timers[0].label + (root.timers.length > 1 ? " (+" + (root.timers.length - 1) + ")" : ""));
      if (FridayDesk.tasks.length > 0)
        parts.push(FridayDesk.tasks.length === 1 ? "1 standing task" : FridayDesk.tasks.length + " standing tasks");
      return parts.join("  ·  ");
    }
  }
}
