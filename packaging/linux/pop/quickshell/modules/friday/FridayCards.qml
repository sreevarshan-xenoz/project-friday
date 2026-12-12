pragma Singleton

import QtQuick
import Quickshell
import Quickshell.Services.Notifications

// FRIDAY's own notifications, held apart from the shell's notification list: the approval
// cards ("FRIDAY wants to run" with Run, Always allow, Cancel), the decision and trust cards,
// the stop notice and the private-window refusals. This shell's notifications offer an app's
// default action only, and an approval needs its buttons, so a notification from FRIDAY that
// carries actions, or is critical, comes here instead (NotificationSource.ingest hands it
// over), is drawn by FridayCardsWindow.qml in the shell's own look, and is shown whatever
// do-not-disturb, quiet-while-fullscreen or Edit Desktop say. A decision or critical card stays
// until it is answered or dismissed; any other card of FRIDAY's goes after twenty seconds.
// New in FRIDAY Pop; not part of upstream.
Singleton {
  id: root

  // [{ key, n, sticky }], newest last. `n` is the server's own Notification, kept live (a
  // replaced notification updates in place, so the card follows it).
  property var cards: []
  property int seq: 0

  readonly property var decisionIds: ["run", "cancel", "always", "allow", "deny", "approve", "reject", "yes", "no"]

  function isCritical(n) {
    return n.urgency === NotificationUrgency.Critical;
  }
  function accepts(n) {
    return n && String(n.appName) === "FRIDAY" && (n.actions.length > 0 || root.isCritical(n));
  }
  function isSticky(n) {
    if (root.isCritical(n)) return true;
    for (let i = 0; i < n.actions.length; i++)
      if (root.decisionIds.indexOf(String(n.actions[i].identifier)) >= 0) return true;
    return false;
  }

  function push(n) {
    n.tracked = true;
    root.seq += 1;
    const card = { key: "c" + root.seq, n: n, sticky: root.isSticky(n) };
    root.cards = root.cards.concat([card]);
    n.closed.connect(() => root.drop(card.key));
    if (!card.sticky) lifeTimers.append(card.key);
  }
  function drop(key) {
    root.cards = root.cards.filter(c => c.key !== key);
  }
  function find(key) { return root.cards.find(c => c.key === key) ?? null; }

  // A button was pressed: run it (the notification is then done with, like a click anywhere).
  function invoke(key, identifier) {
    const c = root.find(key);
    if (!c) return;
    for (let i = 0; i < c.n.actions.length; i++) {
      if (String(c.n.actions[i].identifier) === String(identifier)) { c.n.actions[i].invoke(); break; }
    }
    root.drop(key);
  }
  function dismiss(key) {
    const c = root.find(key);
    if (!c) return;
    root.drop(key);
    c.n.dismiss();
  }

  // The notification IPC (Super+comma keys): the newest card first.
  function newest() { return root.cards.length > 0 ? root.cards[root.cards.length - 1] : null; }
  function dismissNewest() {
    const c = root.newest();
    if (!c) return false;
    root.dismiss(c.key);
    return true;
  }
  function dismissAll() {
    const all = root.cards.slice();
    for (const c of all) root.dismiss(c.key);
  }
  function invokeNewest() {
    const c = root.newest();
    if (!c || c.n.actions.length === 0) return false;
    const a = c.n.actions.find(x => String(x.identifier) === "default") || c.n.actions[0];
    root.invoke(c.key, a.identifier);
    return true;
  }

  // The cards that go by themselves: one timer for all of them.
  QtObject {
    id: lifeTimers
    property var due: ({})
    function append(key) {
      due[key] = Date.now() + 20000;
      sweep.running = true;
    }
  }
  Timer {
    id: sweep
    interval: 1000
    repeat: true
    onTriggered: {
      const now = Date.now();
      const expired = root.cards.filter(c => !c.sticky && lifeTimers.due[c.key] !== undefined && lifeTimers.due[c.key] <= now);
      for (const c of expired) root.dismiss(c.key);
      if (root.cards.every(c => c.sticky)) sweep.running = false;
    }
  }
}
