import QtQuick

// The lean toward the pointer (switch: pet-gaze, opt-in), for the pets of all three desktops. The
// pets are flat pictures with no separate head, so the "head turn" is the whole picture leaning a
// few degrees about its feet toward the side the pointer is on, while the pointer is over the pet
// (the only place a Wayland client gets the pointer: its own input region). This file is only the
// rule that turns where the pointer is into degrees; it draws nothing, reads nothing and has no
// timer. The pet calls lean() from the position events it already gets, eases the result with one
// Behavior, and sets it back to 0 when the pointer leaves. The same numbers are in the Windows
// tray's PetGaze (a test keeps them in step).
QtObject {
  id: gaze

  // Whole degrees of lean for a pointer x px from the pet's left edge over a pet w px wide:
  // positive leans right (clockwise), 0 near the middle (a tenth of the half width either side),
  // the full 7 degrees from 60% of the half width outward, whole degrees so the picture is
  // redrawn at most fifteen distinct ways. A width that is not above 0, or anything that is not a number, is 0.
  function lean(x, w) {
    if (!(w > 0)) return 0;
    const half = w / 2;
    const d = (x - half) / half;
    if (!(Math.abs(d) >= 0.1)) return 0;
    const deg = Math.round(Math.min(1, Math.abs(d) / 0.6) * 7);
    return d < 0 ? -deg : deg;
  }
}
