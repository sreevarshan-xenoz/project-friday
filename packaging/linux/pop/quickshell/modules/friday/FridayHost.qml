import QtQuick
import Quickshell
import qs.services
import qs.modules.friday.link

// FRIDAY Pop's side of the FRIDAY link (link/, the same files FRIDAY Shell and FRIDAY
// Material use). The link defines the IPC targets FRIDAY's CLI and daemon call (answer, ring,
// captions, tour, shell, notifications); this is what each does here, with Pop's own phone,
// notification list and cards. New in FRIDAY Pop: not part of upstream.
//
//   answer *         the answer card (FridayAnswerCard.qml): listening, working, the streamed
//                    answer and what to do with it, the receipt line of what was sent,
//                    private-answer styling
//   ring             the "show me" ring (FridayRingOverlay.qml)
//   captions         the live captions card (FridayCaptionOverlay.qml)
//   tour             the tour card (FridayTourCard.qml), the same steps as FRIDAY Shell's
//   shell <drawer>   control -> the Quick Panel phone, launcher -> its Apps screen, session ->
//                    its power menu, calendar -> the Quick Panel, friday -> FRIDAY's panel
//   notifications    the newest card of FRIDAY's or the newest notification: dismiss, dismiss
//                    all, invoke its first action; do-not-disturb is the Quick Panel's
//                    Notifications tile ("notify.on")
// FRIDAY's approval and decision cards (FridayCards.qml) are fed by NotificationSource and
// shown whatever do-not-disturb says. Each card and overlay is a window that exists only while
// it shows (LazyLoader), so at rest this costs nothing but the link's singletons. Presence
// (what the person is doing, for the daemon) and Etiquette (when FRIDAY's extras step aside: a
// screen share, do-not-disturb, `friday quiet`) run from here too, so every look behaves alike.
Scope {
  id: root

  // Handed over by shell.qml: the notification list (NotificationSource) and the phone (QuickPanel).
  property var notificationSource: null
  property var panel: null

  QtObject {
    id: adapter

    readonly property string look: "pop"

    // Explicit do-not-disturb: the Quick Panel's Notifications tile turned off.
    readonly property bool dnd: !SettingsService.flag("notify.on")
    function setDnd(on) { SettingsService.set("notify.on", !on); }

    function newest() {
      const all = root.notificationSource ? root.notificationSource.entries : [];
      return all.length > 0 ? all[0] : null;
    }
    function dismissOne() {
      if (FridayCards.dismissNewest()) return;
      const e = adapter.newest();
      if (e) root.notificationSource.dismiss(e.key);
    }
    function dismissAll() {
      FridayCards.dismissAll();
      if (root.notificationSource) root.notificationSource.clearAll();
    }
    function invokeLast() {
      if (FridayCards.invokeNewest()) return;
      const e = adapter.newest();
      if (e) root.notificationSource.activate(e.key);
    }

    function screen() { return root.panel ? root.panel.focusedScreen() : null; }
    function toggleDrawer(name) {
      if (!root.panel) return;
      if (name === "control" || name === "calendar") root.panel.toggleOn(adapter.screen());
      else if (name === "launcher") root.panel.toggleAppsOn(adapter.screen());
      else if (name === "session") root.panel.togglePowerOn(adapter.screen());
      else if (name === "friday") FridayShow.toggle();
    }
    function openDrawer(name) {
      if (!root.panel) return;
      if (name === "control" || name === "calendar") root.panel.openOn(adapter.screen());
      else if (name === "launcher") root.panel.openAppsOn(adapter.screen());
      else if (name === "session") root.panel.togglePowerOn(adapter.screen());
      else if (name === "friday") FridayShow.show();
    }
    function closeDrawers() {
      FridayShow.hide();
      if (root.panel) root.panel.close();
    }

    // (No tourBegin: the link's Tour runs the tour, and FridayTourCard shows it.)
  }

  // The windows exist only while they show; each is kept a moment after it stops so its
  // swallow can finish (the card's own is 170 ms, then the window's 80 ms of empty).
  Timer { id: answerKeep; interval: 600 }
  Timer { id: ringKeep; interval: 500 }
  Timer { id: captionsKeep; interval: 500 }
  Timer { id: tourKeep; interval: 600 }
  Timer { id: cardsKeep; interval: 600 }
  Timer { id: panelKeep; interval: 600 }
  Connections { target: Answer; function onVisibleChanged() { if (!Answer.visible) answerKeep.restart(); } }
  Connections { target: Ring; function onShownChanged() { if (!Ring.shown) ringKeep.restart(); } }
  Connections { target: Captions; function onShownChanged() { if (!Captions.shown) captionsKeep.restart(); } }
  Connections { target: Tour; function onActiveChanged() { if (!Tour.active) tourKeep.restart(); } }
  Connections { target: FridayShow; function onPanelChanged() { if (!FridayShow.panel) panelKeep.restart(); } }
  readonly property int cardCount: FridayCards.cards.length
  onCardCountChanged: if (root.cardCount === 0) cardsKeep.restart()

  LazyLoader { active: Answer.visible || answerKeep.running; component: FridayAnswerCard {} }
  LazyLoader { active: Ring.shown || ringKeep.running; component: FridayRingOverlay {} }
  LazyLoader { active: Captions.shown || captionsKeep.running; component: FridayCaptionOverlay {} }
  LazyLoader { active: Tour.active || tourKeep.running; component: FridayTourCard {} }
  LazyLoader { active: root.cardCount > 0 || cardsKeep.running; component: FridayCardsWindow {} }
  LazyLoader { active: FridayShow.panel || panelKeep.running; component: FridayPanel {} }
  // The desktop pet: the same switch and pick as FRIDAY Shell (shell.json "pet", switch
  // desktop-pet). Nothing is built while it is off; it has a small window of its own.
  LazyLoader { active: FridayPetPick.shown; component: FridayPetWindow {} }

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
