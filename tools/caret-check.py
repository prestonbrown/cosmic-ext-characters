"""Checks of the panel at the text cursor, in vdesk's sway and in a cosmic-comp nested in it (see caret_lab.py).

usage: caret-check.py sway|cosmic [CHECK...]     needs a release build; exit 1 when a check fails"""
import ctypes, os, signal, subprocess, sys, time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from caret_lab import BIN, HERE, Desk, changed_box  # noqa: E402

FIELD = f"{HERE}/caret-field.py"
HEART = "\u2764\ufe0f"
failed = []


def check(what, want, got):
    ok = want(got) if callable(want) else want == got
    print(("ok   " if ok else "FAIL ") + what + ("" if ok else f": got {got!r}"), flush=True)
    if not ok:
        failed.append(what)


class Field:
    """A GTK 4 window with a text area."""

    def __init__(self, desk, name="field", size="700x500", lines=5, ver="4"):
        self.desk, self.name, self.out = desk, name, f"{desk.dir}/{name}.txt"
        os.path.exists(self.out) and os.unlink(self.out)
        desk.spawn(name, ["/usr/bin/python3", FIELD, ver, self.out, size, str(lines)], QT_QPA_PLATFORM="wayland")
        time.sleep(2.5)

    def typed(self):
        """What follows "caret ", the end of the text the window starts with."""
        time.sleep(0.3)
        return open(self.out).read().rpartition("caret ")[2]

    def mods(self):
        """The modifiers the window saw with its last key, 0 for none."""
        return int(open(f"{self.out}.mods").read())


def show(d, want="caret panel: cursor"):
    mark = len(d.log())
    d.ctl("show")
    time.sleep(0.8)
    return want in d.log()[mark:]


def insert(d):
    f = Field(d)
    before = d.run("wl-paste", "-n").stdout
    check("the panel opens at the cursor", True, show(d))
    d.keys("text red", "wait 0.3", "key enter")
    check("Enter inserts the character", HEART, f.typed())
    d.keys("text ok")
    check("the app has the keyboard again", HEART + "ok", f.typed())
    check("the clipboard is untouched", before, d.run("wl-paste", "-n").stdout)
    show(d)
    d.keys("text red", "key esc", "wait 0.2", "text x")
    check("Escape closes and inserts nothing", HEART + "okx", f.typed())
    show(d)
    d.keys("text red", "wait 0.2", "press shift", "key enter", "wait 0.2", "key enter", "release shift", "wait 0.2",
           "key esc", "wait 0.2")
    check("Shift+Enter inserts and stays open", HEART + "okx" + HEART * 2, f.typed())
    show(d)
    mark = len(d.log())
    d.keys("text red", "wait 0.2", "chord shift+enter", "key esc", "wait 0.8", "text z")
    check("Escape right after it closes for good", (HEART + "okx" + HEART * 3 + "z", False),
          (f.typed(), "show, sent" in d.log()[mark:]))
    d.end("field")


def toolkits(d):
    for ver in ("3", "qt"):
        f = Field(d, ver=ver)
        check(f"{ver}: the panel opens at the cursor", True, show(d))
        d.shot(f"{d.kind}-toolkit-{ver}")
        d.keys("text red", "wait 0.3", "key enter", "wait 0.2", "text ok")
        check(f"{ver}: Enter inserts and the app types on", HEART + "ok", f.typed())
        d.end("field")


def password(d):
    """A field that hides its text gets the character, and the pick is not remembered."""
    picks = f"{d.dir}/state/cosmic-ext-characters/picks.tsv"
    known = lambda: open(picks).read() if os.path.exists(picks) else ""
    f = Field(d, ver="password")
    for what, key in (("inserting", "key enter"), ("copying", "chord ctrl+c")):
        os.path.exists(picks) and os.unlink(picks)
        show(d)
        d.keys("text red", "wait 0.3", key, "wait 0.6")
        check(f"{what} from a password field is not remembered", "", known())
    check("a password field gets the character", HEART, f.typed())
    d.end("field")


def killed(d):
    f = Field(d)
    show(d)
    d.keys("text re")
    check("the grab takes the keys", "", f.typed())
    p = d.procs.pop("serve")
    p.kill()
    p.wait()
    time.sleep(0.3)
    d.keys("text free")
    check("a killed service gives the keyboard back", "free", f.typed())
    d.serve()
    show(d)
    d.keys("text re")
    d.ctl("quit")
    d.keys("text er")
    check("so does the quit command while the panel is open", "freeer", f.typed())
    d.end("serve")
    d.serve()
    d.end("field")


def hung(d):
    """Stops only the service's main thread, as a stuck main loop would."""
    f = Field(d)
    show(d)
    libc = ctypes.CDLL(None, use_errno=True)
    libc.ptrace.argtypes = [ctypes.c_long] * 4
    pid = d.procs["serve"].pid
    if libc.ptrace(0x4206, pid, 0, 0) or libc.ptrace(0x4207, pid, 0, 0):  # SEIZE, INTERRUPT: this thread alone
        sys.exit(f"ptrace: {os.strerror(ctypes.get_errno())}")
    os.waitpid(pid, 0x40000000)
    d.keys("text z", "wait 2.0", "text free")
    check("a stuck main loop loses the keyboard after 1.5 s", "free", f.typed())
    libc.ptrace(17, pid, 0, 0)  # DETACH
    time.sleep(0.5)
    check("and the panel is closed when it runs again", True, "the main loop did not answer" in d.log())
    check("the panel opens again after that", True, show(d))
    d.keys("key esc")
    d.end("field")


def guards(d):
    """The process ids of the service's children that watch over the keyboard."""
    children = open(f"/proc/{d.procs['serve'].pid}/task/{d.procs['serve'].pid}/children").read().split()
    tasks = os.listdir(f"/proc/{d.procs['serve'].pid}/task")
    for t in tasks:
        children += open(f"/proc/{d.procs['serve'].pid}/task/{t}/children").read().split()
    return sorted({int(c) for c in children if b"guard-panel" in open(f"/proc/{c}/cmdline", "rb").read()})


def stopped(d):
    """Stops the whole service, as a debugger or a job control signal to its process group does."""
    f = Field(d)
    show(d)
    check("one process watches over the keyboard", 1, len(guards(d)))
    pid = d.procs["serve"].pid
    os.killpg(pid, signal.SIGSTOP)
    d.keys("text z", "wait 1.7", "text free")
    check("a stopped service loses the keyboard after 1.5 s", "free", f.typed())
    os.killpg(pid, signal.SIGCONT)
    time.sleep(0.5)
    check("the panel opens again when it runs again", True, show(d))
    os.kill(guards(d)[0], signal.SIGKILL)
    time.sleep(0.6)
    check("the panel closes when its guard has gone", True, "the guard process has gone" in d.log())
    d.keys("text er")
    check("and the app types on", "freeer", f.typed())
    show(d)
    d.keys("key esc", "wait 0.3")
    check("no guard is left once the panel has closed", [], guards(d))
    d.end("field")


def app_closes(d):
    Field(d, "first")
    show(d)
    mark = len(d.log())
    d.end("first")
    time.sleep(0.5)
    check("the panel closes with its app", True, "caret panel closed" in d.log()[mark:])
    f = Field(d)
    d.keys("text free")
    check("the next window gets the keys", "free", f.typed())
    d.end("field")


def focus_moves(d):
    if d.kind == "cosmic":
        d.keys("chord super+y", "wait 0.3")  # tiling on
    a, b = Field(d, "a", "600x400"), Field(d, "b", "600x400")
    show(d)
    d.shot(f"{d.kind}-tiled")
    mark = len(d.log())
    if d.kind == "sway":
        d.swaymsg("focus left")
    else:
        d.keys("chord super+left")  # the two windows are tiled side by side
    time.sleep(0.6)
    check("the panel closes when another window takes the focus", True, "caret panel closed" in d.log()[mark:])
    d.keys("text free")
    check("that window gets the keys", ("free", ""), (a.typed(), b.typed()))
    d.ctl("hide")
    d.end("b")
    d.end("a")
    if d.kind == "cosmic":
        d.keys("chord super+y", "wait 0.3")


def shortcut(d):
    """Super+; with the keys let go late, as a hand does."""
    if d.kind == "sway":
        env = " ".join(f"{k}={v!r}" for k, v in d.env().items())
        d.swaymsg(f"bindsym Mod4+semicolon exec env -i {env} {BIN} toggle")
    else:
        d.run(BIN, "keys", "install")
        time.sleep(1)
    f = Field(d)
    d.keys("press super", "key semicolon", "wait 0.6")
    check("the shortcut opens the panel", True, "caret panel: cursor" in d.log())
    d.keys("release super", "wait 0.1", "text red", "wait 0.3", "key enter", "wait 0.2", "text ok")
    check("keys typed after it are plain", (HEART + "ok", 0), (f.typed(), f.mods()))
    mark = len(d.log())
    d.keys("chord super+semicolon", "wait 0.6", "chord super+semicolon", "wait 0.4", "text x")
    log = d.log()[mark:]
    check("the shortcut also closes the panel", (1, 1), (log.count("caret panel: cursor"), log.count("caret panel closed")))
    check("and the app types on", HEART + "okx", f.typed())
    # Enter, since Super+Escape locks the screen on COSMIC.
    d.keys("press super", "key semicolon", "wait 0.5", "key enter", "wait 0.3", "release super", "wait 0.2", "text y")
    check("closing with Super held leaves no key stuck", HEART + "okx" + HEART + "y", f.typed())
    if d.kind == "cosmic":
        d.keys("chord super+semicolon", "wait 0.6", "chord super+q", "wait 1")
        check("Super+Q still reaches the compositor", True, d.procs["field"].poll() is not None)
        d.procs.pop("field")
    else:
        d.end("field")


def held(d):
    """Keys that are down while the panel opens or closes: the app hears of what became of them."""
    f = Field(d)
    # Let go before the app starts to repeat it.
    d.keys("press x", "wait 0.05")
    d.ctl("show")
    d.keys("wait 0.3", "release x", "wait 1")
    check("a key let go in the panel does not repeat in the app", "x", f.typed())
    check("and the panel is open", True, d.log().rstrip().endswith("client sent show"))
    d.keys("key esc")
    n = f.typed()
    show(d)
    d.keys("text red", "wait 0.3", "press ctrl", "key c", "wait 0.8", "key v", "release ctrl", "wait 0.3")
    check("Ctrl held from the copy to the paste pastes", n + HEART, f.typed())
    show(d)
    d.keys("key esc", "wait 0.2", "text y")
    check("and is up afterwards", (n + HEART + "y", 0), (f.typed(), f.mods()))
    d.end("field")


def repeat(d):
    f = Field(d)
    show(d)
    d.keys("text red", "wait 0.2", "press backspace", "wait 1.2", "release backspace", "text tulip", "wait 0.3",
           "key enter")
    check("a held Backspace repeats and stops", "\U0001f337", f.typed())
    d.end("field")


def show_at(d):
    """Opens the panel and returns its top left corner in outer pixels."""
    a = d.shot(f"{d.kind}-pointer-before")
    show(d)
    b = d.shot(f"{d.kind}-pointer-open")
    x, y, w, h = changed_box(a, b)
    # The box is the panel with its shadow; the middle of the panel does not depend on how much shadow shows.
    return x + w // 2 - 189, y + h // 2 - 221


def small(d):
    """The panel fits whole on a screen with too little room for its full height on either side."""
    for factor, panel_h in ((1.25, 398), (2, 236)):
        d.scale(factor)
        # The text area is the size of the screen and the cursor halfway down.
        lines = int(1080 / factor / 2 / 18) - 3
        f = Field(d, size=f"{int(1700 / factor)}x{int(1000 / factor)}", lines=lines)
        a = d.shot(f"{d.kind}-small-{factor}-before")
        check(f"scale {factor}: the panel opens", True, show(d))
        b = d.shot(f"{d.kind}-small-{factor}")
        x, y, w, h = changed_box(a, b)
        check(f"scale {factor}: it is whole", True, h >= panel_h * factor - 2 and y > 0 and y + h < 1080)
        check(f"scale {factor}: and as wide as ever", True, w >= 378 * factor - 2)
        print(f"     {w}x{h} at {x},{y}; the panel is {378 * factor:.0f}x{panel_h * factor:.0f}")
        d.keys("text red", "wait 0.2", "key enter")
        check(f"scale {factor}: Enter inserts", HEART, f.typed())
        d.end("field")
    d.scale(1)


def moves(d):
    """What the app does to its cursor closes the panel, and an insertion does not."""
    for ver in ("4", "3", "qt"):
        f = Field(d, ver=ver, lines=2)
        show(d)
        d.keys("text red", "wait 0.3", "chord shift+enter", "wait 0.8", "chord shift+enter", "wait 1.2")
        check(f"{ver}: the panel stays over two Shift+Enter", HEART * 2, f.typed())
        d.keys("text ", "key enter")
        check(f"{ver}: and takes Enter after that", HEART * 3, f.typed())
        px, py = show_at(d)
        mark = len(d.log())
        # The start of the line whose end the cursor is at, just above the panel.
        d.keys(f"move {px - 62} {py - 20}", "wait 0.3", "down", "wait 0.05", "up", "wait 0.4")
        check(f"{ver}: a click that moves the app's cursor closes the panel", True,
              "the app moved its text cursor" in d.log()[mark:])
        n = len(open(f.out).read())
        d.keys("text x")
        time.sleep(0.3)
        check(f"{ver}: and the app has the keyboard", n + 1, len(open(f.out).read()))
        d.end("field")


PRINTS = """awk 'BEGIN { for (i = 0; i < 300; i++) { printf "\\033[%d;%dHline %d ", 2 + i * 7 % 15, 1 + i * 11 % 40, i; fflush(); system("sleep 0.1") } }' &
stty -icanon; exec cat > "$HOME/term.txt" """


def terminals(d):
    """A program that prints 10 times a second moves the cursor, and the panel stays."""
    names = ["terminal"] + (["cosmic-term"] if d.kind == "cosmic" else [])  # not a text field in sway
    for name in names:
        out = f"{d.dir}/field.txt"
        if name == "terminal":
            Field(d, ver=name)
        else:
            out = f"{d.dir}/home/term.txt"
            d.spawn("field", [name, "-e", "sh", "-c", PRINTS])
            time.sleep(4)
        mark = len(d.log())
        check(f"{name}: the panel opens at the cursor", True, show(d))
        time.sleep(2)
        check(f"{name}: and stays while the app prints", False, "caret panel closed" in d.log()[mark:])
        d.shot(f"{d.kind}-prints-{name}")
        d.keys("text red", "wait 0.3", "chord shift+enter", "wait 0.8", "key enter", "wait 0.5")
        check(f"{name}: it inserts", 2, open(out).read().count(HEART))
        d.end("field")


def pointer(d):
    picks = f"{d.dir}/state/cosmic-ext-characters/picks.tsv"
    os.path.exists(picks) and os.unlink(picks)  # no "Frequently used" row above the first cells
    f = Field(d)
    px, py = show_at(d)
    cell = (px + 13 + 22 + 44, py + 61 + 28 + 20)
    d.keys(f"move {cell[0]} {cell[1]}", "wait 0.2", "down", "wait 0.05", "up", "wait 0.4")
    check("a click on the second cell inserts it", "\U0001f603", f.typed())
    show(d)
    d.keys("key enter")
    check("a pointer the panel opens under selects nothing", "\U0001f603" * 2, f.typed())
    px, py = show_at(d)
    d.keys("text waving", "key space", "text hand", "wait 0.4", f"move {px + 35} {py + 109}", "wait 0.2", "rightclick", "wait 0.4")
    d.shot(f"{d.kind}-pointer-tones")
    # The third face of the popover: 4 from the left edge, 8 inside, 42 a face; above the cell.
    d.keys(f"move {px + 4 + 8 + 2 * 42 + 20} {py + 61 + 28 - 4 - 28}", "wait 0.2")
    d.shot(f"{d.kind}-pointer-tones2")
    d.keys("down", "wait 0.05", "up", "wait 0.4")
    check("a click on a skin tone inserts the emoji in it", "\U0001f603\U0001f603\U0001f44b\U0001f3fc", f.typed())
    d.ctl("hide")
    show(d)
    d.keys(f"move {px + 180} {py + 200}", "wait 0.2", "scroll 5", "wait 0.4")
    d.shot(f"{d.kind}-pointer-scrolled")
    n = len(f.typed())
    mark = len(d.log())
    d.keys(f"move {px + 500} {py + 20}", "wait 0.2", "down", "wait 0.05", "up", "wait 0.4")
    print("     after a click in the app:", d.log()[mark:].strip() or "the panel stays")
    d.shot(f"{d.kind}-pointer-outside")
    d.ctl("hide")
    time.sleep(0.3)
    d.keys("text x")
    check("the app has the keyboard after a click in it", n + 1, len(f.typed()))
    d.end("field")


def setting(d):
    """The setting takes effect at the next show, and alone it opens nothing at the cursor for a test."""
    f = Field(d)
    centered = lambda: (d.ctl("show"), time.sleep(0.9), "caret panel" not in d.log()[mark:])[2]
    for on in (False, True):
        d.setting("at_cursor", on)
        mark = len(d.log())
        if on:
            check("on: the next one opens at the cursor", True, show(d))
        else:
            check("off: the popup opens in the middle", True, centered())
        d.keys("key esc", "wait 0.4")
    d.end("serve")
    d.serve(CHARACTERS_CARET_DISPLAY="")
    mark = 0
    check("a test service that names no compositor: in the middle", True, centered())
    d.keys("key esc", "wait 0.4")
    d.end("field")
    d.end("serve")
    d.serve()


def fallback(d):
    check("no window: the centered popup opens", True, show(d, "no text field has the focus"))
    d.keys("key esc", "wait 0.3")
    if os.path.exists("/usr/bin/fcitx5"):
        d.spawn("fcitx", ["fcitx5", "--disable", "notificationitem,notifications,clipboard,emoji,unicode"])
        f = Field(d)
        time.sleep(1)
        check("another input method: the centered popup opens", True, show(d, "another input method is running"))
        d.keys("key esc", "wait 0.3", "text on")
        check("and that input method works on", "on", f.typed())
        d.end("field")
        d.end("fcitx")


CHECKS = [insert, toolkits, password, killed, hung, stopped, app_closes, focus_moves, shortcut, held, repeat, moves, terminals, small, pointer, setting, fallback]

if __name__ == "__main__":
    kind, names = sys.argv[1], sys.argv[2:]
    todo = [c for c in CHECKS if not names or c.__name__ in names]
    if names and len(todo) != len(names):
        sys.exit(f"checks: {' '.join(c.__name__ for c in CHECKS)}")
    d = Desk(kind)
    try:
        d.serve()
        for c in todo:
            print(f"-- {c.__name__}", flush=True)
            c(d)
    finally:
        d.stop()
    sys.exit(1 if failed else 0)
