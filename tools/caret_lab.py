"""A hidden desktop for checking the panel at the text cursor: vdesk's sway, or a cosmic-comp nested in it.

Everything runs with an environment built from nothing, throwaway home folders and the socket of the hidden
compositor, never the live one. The service gets CHARACTERS_CARET_DISPLAY: with its own CHARACTERS_SOCKET it makes no
input method on a compositor that this does not name.
"""
import os, re, shutil, signal, socket, subprocess, sys, time

HERE = os.path.dirname(os.path.abspath(__file__))
BIN = os.environ.get("CHARACTERS_BIN", f"{HERE}/../target/release/cosmic-ext-characters")
COMP = os.environ.get("COSMIC_COMP", "cosmic-comp")
SHOTS = os.environ.get("SHOTS", f"{HERE}/../target/shots")


class Desk:
    def __init__(self, kind, size=(1920, 1080), name="characters-caret", conf=None):
        self.kind, self.size, self.name = kind, size, f"{name}-{os.getpid()}"
        self.dir = os.path.join(os.environ.get("TMPDIR", "/tmp"), self.name)
        self.procs = {}
        shutil.rmtree(self.dir, ignore_errors=True)
        for d in ("run", "home", "cfg", "state", "cache", "data"):
            os.makedirs(f"{self.dir}/{d}")
        os.chmod(f"{self.dir}/run", 0o700)
        self.setting("at_cursor", True)
        self.env0 = dict(os.environ, VDESK_NAME=self.name)
        live = os.environ.get("WAYLAND_DISPLAY", "wayland-1")
        subprocess.run(["vdesk", "start", "%dx%d" % size], env=self.env0, check=True, stdout=subprocess.DEVNULL)
        runtime = os.environ["XDG_RUNTIME_DIR"]
        env = dict(l.split("=", 1) for l in open(f"{runtime}/vdesk-{self.name}/env").read().split("\n") if "=" in l)
        self.outer = os.path.join(runtime, env["WAYLAND_DISPLAY"])
        self.sway = env["SWAYSOCK"]
        self.bus = env["DBUS_SESSION_BUS_ADDRESS"]
        if self.outer in (os.path.join(runtime, live), os.path.join(runtime, "wayland-1")):
            self.stop()
            sys.exit("refusing: that is the live session's socket")
        self.spawn("vinput", [sys.executable, "-I", f"{HERE}/vinput.py", self.outer, *map(str, size),
                              "--listen", f"{self.dir}/vin.sock"], display=self.outer)
        self.wait(lambda: os.path.exists(f"{self.dir}/vin.sock"), "vinput")
        self.display = self.outer
        if kind == "cosmic":
            base = f"{self.dir}/cfg/cosmic/com.system76.CosmicComp/v1"
            os.makedirs(base)
            for key, value in (conf or {}).items():
                open(f"{base}/{key}", "w").write(value)
            self.spawn("comp", [COMP], display=self.outer, COSMIC_BACKEND="winit", RUST_LOG="warn")
            socks = lambda: [f for f in os.listdir(f"{self.dir}/run") if re.fullmatch(r"wayland-\d+", f)]
            self.wait(socks, "cosmic-comp")
            self.display = f"{self.dir}/run/{socks()[0]}"
            time.sleep(1.5)

    def wait(self, ready, what, limit=8):
        end = time.time() + limit
        while not ready():
            if time.time() > end:
                self.stop()
                sys.exit(f"{what} did not start; see {self.dir}")
            time.sleep(0.05)

    def env(self, display=None, **extra):
        d = self.dir
        return dict(dict(HOME=f"{d}/home", USER="tester", PATH="/usr/bin:/bin", LANG="en_US.UTF-8", XDG_RUNTIME_DIR=f"{d}/run",
                    WAYLAND_DISPLAY=display or self.display, DBUS_SESSION_BUS_ADDRESS=self.bus,
                    DBUS_SYSTEM_BUS_ADDRESS=f"unix:path={d}/none", XDG_CONFIG_HOME=f"{d}/cfg", XDG_STATE_HOME=f"{d}/state",
                    XDG_CACHE_HOME=f"{d}/cache", XDG_DATA_HOME=f"{d}/data", XDG_DATA_DIRS="/usr/share",
                    XDG_SESSION_TYPE="wayland", XDG_CURRENT_DESKTOP="COSMIC", GSETTINGS_BACKEND="memory", NO_AT_BRIDGE="1",
                    GTK_A11Y="none", CHARACTERS_SOCKET=f"{d}/run/ch.sock", CHARACTERS_NO_START="1", CHARACTERS_NO_KEYS_OFFER="1",
                    CHARACTERS_CARET_DISPLAY=self.display if display is None else ""), **extra)

    def setting(self, key, value):
        """Saves one of the app's settings, as its settings page does."""
        folder = f"{self.dir}/cfg/cosmic/io.github.prestonbrown.cosmic-ext-characters/v1"
        os.makedirs(folder, exist_ok=True)
        with open(f"{folder}/{key}", "w") as f:
            f.write(str(value).lower() if isinstance(value, bool) else str(value))

    def spawn(self, name, cmd, display=None, **extra):
        out = open(f"{self.dir}/{name}.log", "w")
        p = subprocess.Popen(cmd, env=self.env(display, **extra), stdin=subprocess.DEVNULL, stdout=out, stderr=out,
                             start_new_session=True, cwd=f"{self.dir}/home")
        self.procs[name] = p
        return p

    def run(self, *cmd, **extra):
        return subprocess.run(cmd, env=self.env(**extra), text=True, capture_output=True, timeout=20)

    def serve(self, **extra):
        if os.path.exists(f"{self.dir}/run/ch.sock"):
            os.unlink(f"{self.dir}/run/ch.sock")
        served = self.spawn("serve", [BIN, "serve"], **extra)
        self.confirm_runtime(served.pid)
        self.wait(lambda: os.path.exists(f"{self.dir}/run/ch.sock"), "the service")
        time.sleep(1)

    def confirm_runtime(self, pid):
        """Stops unless the started program's runtime folder is this desk's own, before any key: the
        caller's holds the sockets of the real desktop's services."""
        with open(f"/proc/{pid}/environ", "rb") as f:
            env = dict(v.split(b"=", 1) for v in f.read().split(b"\0") if b"=" in v)
        got = os.fsdecode(env.get(b"XDG_RUNTIME_DIR", b""))
        sockets = [os.path.realpath(f"{got}/{n}") for n in ("cosmic-ext-prattle.sock", "cosmic-ext-characters.sock")]
        if got != f"{self.dir}/run" or any(s.startswith("/run/user/") for s in sockets):
            self.stop()
            sys.exit(f"refused: the service has the runtime folder {got!r}")

    def ctl(self, *args):
        return self.run(BIN, *args)

    def log(self):
        return open(f"{self.dir}/run/ch.log", errors="replace").read()

    def keys(self, *cmds):
        s = socket.socket(socket.AF_UNIX)
        s.connect(f"{self.dir}/vin.sock")
        f = s.makefile("rw")
        for c in cmds:
            f.write(c + "\n")
            f.flush()
            f.readline()
        s.close()

    def shot(self, name):
        os.makedirs(SHOTS, exist_ok=True)
        path = os.path.abspath(f"{SHOTS}/{name}.png")
        subprocess.run(["vdesk", "shot", path], env=self.env0, check=True)
        return path

    def swaymsg(self, *args):
        return subprocess.run(["swaymsg", "-s", self.sway, *args], text=True, capture_output=True)

    def scale(self, factor):
        """Sets the scale of the one output the apps are on."""
        if self.kind == "sway":
            self.swaymsg(f"output HEADLESS-1 scale {factor}")
        else:
            out = self.run("cosmic-randr", "list", "--kdl").stdout
            name = re.search(r'output "([^"]+)"', out).group(1)
            w, h = re.search(r"mode (\d+) (\d+)", out).groups()
            self.run("cosmic-randr", "mode", name, w, h, "--scale", str(factor)).check_returncode()
        time.sleep(1)

    def end(self, name):
        p = self.procs.pop(name)
        try:
            os.killpg(p.pid, signal.SIGTERM)
            p.wait(3)
        except (ProcessLookupError, subprocess.TimeoutExpired):
            p.kill()

    def stop(self):
        for name in reversed(list(self.procs)):
            self.end(name)
        subprocess.run(["vdesk", "stop"], env=self.env0, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)


def changed_box(a, b):
    """The box of pixels that differ between two screenshots, as (x, y, w, h)."""
    out = subprocess.run(["magick", a, b, "-compose", "difference", "-composite", "-threshold", "2%", "-trim",
                          "-format", "%w %h %X %Y", "info:"], text=True, capture_output=True).stdout.split()
    w, h, x, y = (int(v) for v in out)
    return x, y, w, h
