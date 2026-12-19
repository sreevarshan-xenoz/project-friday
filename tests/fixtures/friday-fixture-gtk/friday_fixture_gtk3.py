#!/usr/bin/env python3
"""FRIDAY Fixture (GTK 3): the buttons of friday_fixture_gtk.py, for the older
toolkit (GTK 3 buttons have an AT-SPI "click" action, and a disabled one lacks
the Enabled and Sensitive states). Same ids, same
FIXTURE_LOG ("click <id>" lines), no entries. See tests/fixtures/README.md.
"""

import os
import sys
from collections.abc import Callable

import gi

gi.require_version("Gtk", "3.0")
from gi.repository import GLib, Gtk  # noqa: E402


class Fixture3(Gtk.Application):  # type: ignore[misc]
    def __init__(self) -> None:
        super().__init__(application_id="org.example.FridayFixture3")
        self.log_path = os.environ.get("FIXTURE_LOG", "")
        self.last = Gtk.Label(label="last: none")
        self.win: Gtk.ApplicationWindow | None = None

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
        box.pack_start(b, False, False, 0)
        return b

    def do_activate(self) -> None:
        win = Gtk.ApplicationWindow(application=self, title="FRIDAY Fixture 3")
        win.set_default_size(420, 300)
        self.win = win
        root = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=8, margin=12)
        win.add(root)
        bar = Gtk.Box(spacing=8)
        self.button("Save", "save", bar)
        self.button("Open", "open", bar)
        self.button("Export as PDF", "export", bar)
        self.button("Send", "send", bar)
        root.pack_start(bar, False, False, 0)
        self.button("Disabled action", "disabled", root).set_sensitive(False)
        pair = Gtk.Box(spacing=8)
        for side in ("left", "right"):
            panel = Gtk.Frame(label=f"{side.capitalize()} panel")
            inner = Gtk.Box()
            self.button("Apply", f"apply-{side}", inner)
            panel.add(inner)
            pair.pack_start(panel, False, False, 0)
        root.pack_start(pair, False, False, 0)
        dark = Gtk.CheckButton(label="Dark mode")
        dark.connect("toggled", lambda _c: self.note("dark-mode"))
        root.pack_start(dark, False, False, 0)
        root.pack_start(self.last, False, False, 0)
        self.button("Show dialog", "show-dialog", root, lambda _b: self.dialog())
        self.button("Change title", "change-title", root, self.retitle)
        win.show_all()

    def retitle(self, _b: Gtk.Button) -> None:
        self.note("change-title")
        if self.win is not None:
            self.win.set_title("FRIDAY Fixture 3 (renamed)")

    def done(self, ident: str, dlg: Gtk.Window) -> None:
        self.note(ident)
        dlg.close()

    def dialog(self) -> None:
        self.note("show-dialog")
        dlg = Gtk.Window(title="FRIDAY Fixture dialog", modal=True, transient_for=self.win)
        box = Gtk.Box(spacing=8, margin=12)
        for text, ident in (("OK", "ok"), ("Cancel", "cancel")):
            b = Gtk.Button(label=text)
            b.connect("clicked", lambda _b, i=ident, d=dlg: self.done(i, d))
            box.pack_start(b, False, False, 0)
        dlg.add(box)
        dlg.show_all()


if __name__ == "__main__":
    GLib.set_prgname("friday-fixture-3")
    sys.exit(Fixture3().run(sys.argv[:1]))
