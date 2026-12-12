import QtQuick
import Quickshell
import qs
import qs.services
import qs.modules.common
import qs.modules.friday.link
// The settings pages load by path; this makes their folder a module the pages can import.
import qs.modules.friday.pages

// FRIDAY Material's side of the FRIDAY link (link/, the same files FRIDAY Shell
// uses). The link defines the IPC targets FRIDAY's CLI and daemon call (answer,
// ring, captions, tour, shell, notifications); this is what each does here,
// with Material's own panels and notification centre. New in FRIDAY Material:
// not part of upstream.
//
//   answer *         the answer card (FridayAnswerCard.qml): listening, working,
//                    the streamed answer and what to do with it, the receipt
//                    line of what was sent, private-answer styling
//   ring             the "show me" ring (FridayRingOverlay.qml)
//   captions         the live captions card (FridayCaptionOverlay.qml)
//   tour             the tour card (FridayTourCard.qml), the same steps as FRIDAY Shell's
//   shell <drawer>   control -> the dashboard sidebar, launcher -> the overview,
//                    session -> the session screen, calendar -> the calendar
//                    app, friday -> the FRIDAY tab of the left sidebar
//   notifications    the notification centre: dismiss the newest or all, invoke
//                    the newest's first action, do-not-disturb (`silent`)
// Each card and overlay is a window that exists only while it shows (LazyLoader),
// so at rest this costs nothing but the link's singletons. Presence (what the
// person is doing, for the daemon) and Etiquette (when FRIDAY's extras step
// aside: a screen share, do-not-disturb, `friday quiet`) run from here too, so
// both looks behave alike.
Scope {
  id: root

  QtObject {
    id: adapter

    readonly property string look: "material"

    // Explicit do-not-disturb (the fullscreen auto-DND is not the person's setting).
    readonly property bool dnd: Notifications.silent
    function setDnd(on) { Notifications.silent = on; }

    function newest() {
      const all = Notifications.list;
      return all.length > 0 ? all[all.length - 1] : null;
    }
    function dismissOne() {
      const n = adapter.newest();
      if (n) Notifications.discardNotification(n.notificationId);
    }
    function dismissAll() { Notifications.discardAllNotifications(); }
    function invokeLast() {
      const n = adapter.newest();
      if (!n || n.actions.length === 0) return;
      const a = n.actions.find(x => x.identifier === "default") || n.actions[0];
      if (String(a.identifier).startsWith("__qs_"))
        Notifications.executeShellAction(n, a.identifier);
      else
        Notifications.attemptInvokeAction(n.notificationId, a.identifier);
    }

    function toggleDrawer(name) {
      if (name === "control") GlobalStates.toggleRightSidebar();
      else if (name === "launcher") GlobalStates.toggleOverview();
      else if (name === "session") GlobalStates.sessionOpen = !GlobalStates.sessionOpen;
      // Open on the FRIDAY tab, or put the sidebar away when it is already up.
      else if (name === "friday") { if (GlobalStates.policiesPanelOpen) GlobalStates.policiesPanelOpen = false; else adapter.openDrawer(name); }
      else adapter.openDrawer(name);
    }
    function openDrawer(name) {
      if (name === "control") GlobalStates.openRightSidebar();
      else if (name === "launcher") GlobalStates.openOverview();
      else if (name === "session") GlobalStates.sessionOpen = true;
      else if (name === "calendar") GlobalStates.openCalendarApp("");
      else if (name === "friday") FridayLauncher.openTab();
    }
    function closeDrawers() {
      GlobalStates.dashboardPanelOpen = false;
      GlobalStates.policiesPanelOpen = false;
      GlobalStates.sessionOpen = false;
      GlobalStates.closeOverview();
    }

    // (No tourBegin: the link's Tour runs the tour, and FridayTourCard shows it.)
  }

  // The windows exist only while they show; each is kept a moment after it
  // stops so its closing animation can finish.
  Timer { id: answerKeep; interval: 800 }
  Timer { id: ringKeep; interval: 500 }
  Timer { id: captionsKeep; interval: 500 }
  Connections { target: Answer; function onVisibleChanged() { if (!Answer.visible) answerKeep.restart(); } }
  Connections { target: Ring; function onShownChanged() { if (!Ring.shown) ringKeep.restart(); } }
  Connections { target: Captions; function onShownChanged() { if (!Captions.shown) captionsKeep.restart(); } }

  LazyLoader {
    active: Answer.visible || answerKeep.running
    component: FridayAnswerCard {}
  }
  LazyLoader {
    active: Ring.shown || ringKeep.running
    component: FridayRingOverlay {}
  }
  LazyLoader {
    active: Captions.shown || captionsKeep.running
    component: FridayCaptionOverlay {}
  }
  Timer { id: tourKeep; interval: 500 }
  Connections { target: Tour; function onActiveChanged() { if (!Tour.active) tourKeep.restart(); } }
  LazyLoader {
    active: Tour.active || tourKeep.running
    component: FridayTourCard {}
  }
  // The desktop pet: the same switch and pick as FRIDAY Shell (shell.json "pet", switch
  // desktop-pet). Nothing is built while it is off. It is drawn inside Material's one
  // click-through corner window (ScreenCorners.qml, which loads FridayPet.qml itself), so
  // it costs no window of its own; only when that window is not there (fake screen
  // rounding off, hot corners on) does it get its own small one.
  LazyLoader {
    active: FridayPetPick.shown && !FridayPetPick.hosted
    component: FridayPetWindow {}
  }

  Component.onCompleted: {
    FridayLink.adapter = adapter;
    // The link's singletons answer IPC and report presence only once they exist.
    [ShellBus.drawers, NotificationsBus.dnd, Friday.mode, Answer.state, Tour.active, Captions.shown, Ring.shown, Presence.on, Etiquette.hidden];
  }

  // The pet is the first of FRIDAY's extras here that Etiquette holds back (FridayPet's
  // `visible`); the line says when the quiet state changes, for the log and the checks.
  Connections {
    target: Etiquette
    function onHiddenChanged() { console.log("friday: etiquette says extras are " + (Etiquette.hidden ? "hidden" : "shown")); }
  }
}
