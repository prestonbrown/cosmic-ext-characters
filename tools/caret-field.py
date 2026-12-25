"""A window with one text area for tools/caret_lab.py: caret-field.py 3|4|qt|password|terminal OUT [WxH] [LINES]

3 and 4 are GTK, qt is Qt 6, password is a GTK 4 field that hides its text,
terminal a GTK 4 widget that says it is a terminal and moves its cursor 10 times a second, as one that prints does.
Writes the text to OUT at every change. The GTK 4 text area also writes the modifiers it saw with the last key, as a number, to OUT.mods."""
import itertools
import sys

ver, out = sys.argv[1], sys.argv[2]
w, h = (int(v) for v in (sys.argv[3] if len(sys.argv) > 3 else "700x500").split("x"))
lines = int(sys.argv[4]) if len(sys.argv) > 4 else 5

if ver == "qt":
    from PyQt6.QtGui import QTextCursor
    from PyQt6.QtWidgets import QApplication, QPlainTextEdit

    qt = QApplication(["field"])
    edit = QPlainTextEdit("some words here\n" * lines + "caret ")
    edit.textChanged.connect(lambda: open(out, "w").write(edit.toPlainText()))
    edit.moveCursor(QTextCursor.MoveOperation.End)
    edit.resize(w, h)
    edit.show()
    edit.textChanged.emit()
    sys.exit(qt.exec())

secret = ver == "password"
if secret:
    ver = "4"

import gi  # noqa: E402

for part in ("Gdk", "Gtk"):
    gi.require_version(part, "3.0" if ver == "3" else "4.0")
from gi.repository import Gdk, GLib, Gtk  # noqa: E402

view = Gtk.PasswordEntry() if secret else Gtk.TextView(left_margin=12, top_margin=12)
buf = None if secret else view.get_buffer()


def save(*_):
    text = view.get_text() if secret else buf.get_text(buf.get_start_iter(), buf.get_end_iter(), False)
    open(out, "w").write(text)


def show(win):
    win.set_default_size(w, h)
    win.set_title(f"GTK {ver}")
    scroll = Gtk.ScrolledWindow()
    if ver == "4":
        keys = Gtk.EventControllerKey(propagation_phase=Gtk.PropagationPhase.CAPTURE)
        held = Gdk.ModifierType.SHIFT_MASK | Gdk.ModifierType.CONTROL_MASK | Gdk.ModifierType.ALT_MASK | Gdk.ModifierType.SUPER_MASK
        keys.connect("key-pressed", lambda _c, _v, _k, state: open(f"{out}.mods", "w").write(str(int(state & held))) and False)
        win.add_controller(keys)
        scroll.set_child(view)
        win.set_child(scroll)
        win.present()
    else:
        scroll.add(view)
        win.add(scroll)
        win.show_all()
    if secret:
        view.set_text("caret ")
        view.connect("changed", save)
        view.grab_focus()
        view.set_position(-1)
        save()
        return
    buf.set_text("some words here\n" * lines + "caret ")
    buf.connect("changed", save)
    buf.place_cursor(buf.get_end_iter())
    view.grab_focus()
    save()




def terminal(app):
    """Draws nothing; it talks to the input method as a terminal does."""
    area = Gtk.DrawingArea(focusable=True)
    context = Gtk.IMMulticontext(input_purpose=Gtk.InputPurpose.TERMINAL)
    context.set_client_widget(area)
    typed = []
    context.connect("commit", lambda _c, text: typed.append(text) or open(out, "w").write("caret " + "".join(typed)))
    keys = Gtk.EventControllerKey()
    keys.set_im_context(context)
    area.add_controller(keys)
    places = itertools.cycle(((40, 60), (200, 100), (120, 40), (300, 120)))

    def output():
        spot = Gdk.Rectangle()
        spot.x, spot.y = next(places)
        spot.width, spot.height = 9, 18
        context.set_cursor_location(spot)
        context.reset()  # makes GTK report it now
        return True

    GLib.timeout_add(100, output)
    win = Gtk.ApplicationWindow(application=app, title="terminal", child=area)
    win.set_default_size(w, h)
    win.present()
    area.grab_focus()


if ver == "terminal":
    app = Gtk.Application(application_id=None)
    app.connect("activate", terminal)
    app.run([])
elif ver == "4":
    app = Gtk.Application(application_id=None)
    app.connect("activate", lambda a: show(Gtk.ApplicationWindow(application=a)))
    app.run([])
else:
    win = Gtk.Window()
    win.connect("destroy", Gtk.main_quit)
    show(win)
    Gtk.main()
