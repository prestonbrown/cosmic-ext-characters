#!/usr/bin/env python3
"""insert-target.py OUTFILE [none|password]: a GTK4 window for the insert check. It has one text field
(none: no text field; password: one that hides what is in it) and writes the field's content to OUTFILE on every change."""
import sys

import gi

gi.require_version("Gtk", "4.0")
from gi.repository import Gtk  # noqa: E402

out, kind = sys.argv[1], (sys.argv[2:] or ["entry"])[0]


def save(text):
    with open(out, "w", encoding="utf-8") as f:
        f.write(text)


def activate(app):
    window = Gtk.ApplicationWindow(application=app, title="insert-target")
    window.set_default_size(500, 80)
    if kind != "none":
        entry = Gtk.PasswordEntry() if kind == "password" else Gtk.Entry()
        entry.connect("changed", lambda e: save(e.get_text()))
        window.set_child(entry)
        entry.grab_focus()
    else:
        window.set_child(Gtk.Label(label="no text field here"))
    window.present()


save("")
app = Gtk.Application(application_id="test.insert.target", flags=32)  # NON_UNIQUE
app.connect("activate", activate)
app.run([])
