#!/usr/bin/env python3
"""FRIDAY Fixture (GTK 4): a tiny window with fixed, documented controls, so
the real accessibility path (AT-SPI) has a repeatable test. See
tests/fixtures/README.md for what each control is for.

Every button click appends one line ("click <id>") to the file named by
FIXTURE_LOG and puts "last: <id>" in the label. Once, when the window is
shown, it also appends one "geometry {...}" line: where each control is inside
the window (x, y, width, height), the ground truth a test compares AT-SPI to.
No network, no other files.
"""

import json
import os
import sys
from collections.abc import Callable

import gi

gi.require_version("Gtk", "4.0")
from gi.repository import GLib, Gtk  # noqa: E402

TITLE = "FRIDAY Fixture"
RENAMED = "FRIDAY Fixture (renamed)"


def label_of(widget: Gtk.Widget, name: str) -> None:
    """Give a widget its accessible name (what AT-SPI reports)."""
    widget.update_property([Gtk.AccessibleProperty.LABEL], [name])


class Fixture(Gtk.Application):  # type: ignore[misc]
    def __init__(self) -> None:
        super().__init__(application_id="org.example.FridayFixture")
        self.log_path = os.environ.get("FIXTURE_LOG", "")
        self.last = Gtk.Label(label="last: none")
        self.win: Gtk.ApplicationWindow | None = None
        self.named: dict[str, Gtk.Widget] = {}

    def note(self, ident: str) -> None:
        self.last.set_label(f"last: {ident}")
        if self.log_path:
            with open(self.log_path, "a", encoding="utf-8") as f:
                f.write(f"click {ident}\n")

    def button(
        self,
        text: str,
        ident: str,
        box: Gtk.Box,
        handler: Callable[[Gtk.Button], object] | None = None,
    ) -> Gtk.Button:
        b = Gtk.Button(label=text)
        b.connect("clicked", handler or (lambda _b: self.note(ident)))
        self.named[ident] = b
        box.append(b)
        return b

    def do_activate(self) -> None:
        win = Gtk.ApplicationWindow(application=self, title=TITLE)
        win.set_default_size(560, 420)
        self.win = win
        root = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=8)
        for side in ("margin_top", "margin_bottom", "margin_start", "margin_end"):
            setattr(root, side, 12)
        win.set_child(root)

        bar = Gtk.Box(spacing=8)
        self.button("Save", "save", bar)
        self.button("Open", "open", bar)
        self.button("Export as PDF", "export", bar)
        self.button("Send", "send", bar)
        root.append(bar)

        odd = Gtk.Box(spacing=8)
        off = self.button("Disabled action", "disabled", odd)
        off.set_sensitive(False)
        nameless = Gtk.Button()  # an icon only: no label, no name
        nameless.set_icon_name("go-home-symbolic")
        nameless.connect("clicked", lambda _b: self.note("nameless"))
        self.named["nameless"] = nameless
        odd.append(nameless)
        # A button whose name is a card field's: the control list offers it, and only the
        # fast path's own secret filter keeps it from being matched.
        self.button("Credit card number", "card", odd)
        root.append(odd)

        pair = Gtk.Box(spacing=8)
        for side in ("left", "right"):
            panel = Gtk.Frame(label=f"{side.capitalize()} panel")
            label_of(panel, f"{side.capitalize()} panel")
            inner = Gtk.Box()
            self.button("Apply", f"apply-{side}", inner)
            panel.set_child(inner)
            pair.append(panel)
        root.append(pair)

        dark = Gtk.CheckButton(label="Dark mode")
        dark.connect("toggled", lambda _c: self.note("dark-mode"))
        root.append(dark)

        search = Gtk.Entry()
        label_of(search, "Search")
        root.append(search)
        secret = Gtk.PasswordEntry()
        label_of(secret, "Master passphrase")
        root.append(secret)

        root.append(self.last)

        more = Gtk.Box(spacing=8)
        self.button("Show dialog", "show-dialog", more, lambda _b: self.dialog())
        self.button("Change title", "change-title", more, self.retitle)
        root.append(more)
        self.named["search"] = search
        self.named["master-passphrase"] = secret
        self.named["dark-mode"] = dark
        win.present()
        GLib.timeout_add(700, self.report_layout)

    def report_layout(self) -> bool:
        """One "geometry" line in the log: each control's place in the window."""
        out = {}
        for ident, widget in self.named.items():
            ok, rect = widget.compute_bounds(self.win)
            if ok:
                out[ident] = [rect.origin.x, rect.origin.y, rect.size.width, rect.size.height]
        if self.log_path:
            with open(self.log_path, "a", encoding="utf-8") as f:
                f.write("geometry " + json.dumps(out) + "\n")
        return False

    def retitle(self, _b: Gtk.Button) -> None:
        self.note("change-title")
        if self.win is not None:
            self.win.set_title(RENAMED)

    def done(self, ident: str, dlg: Gtk.Window) -> None:
        self.note(ident)
        dlg.close()

    def dialog(self) -> None:
        self.note("show-dialog")
        dlg = Gtk.Window(title="FRIDAY Fixture dialog", modal=True, transient_for=self.win)
        box = Gtk.Box(spacing=8)
        for side in ("margin_top", "margin_bottom", "margin_start", "margin_end"):
            setattr(box, side, 12)
        for text, ident in (("OK", "ok"), ("Cancel", "cancel")):
            b = Gtk.Button(label=text)
            b.connect("clicked", lambda _b, i=ident, d=dlg: self.done(i, d))
            box.append(b)
        dlg.set_child(box)
        dlg.present()


if __name__ == "__main__":
    GLib.set_prgname("friday-fixture")  # the application's name on the accessibility bus
    sys.exit(Fixture().run(sys.argv[:1]))
