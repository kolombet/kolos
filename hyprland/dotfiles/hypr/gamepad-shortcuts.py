#!/usr/bin/env python3
# RP6 controller shortcuts. Hyprland binds only see keyboards and mice, and InputPlumber
# publishes the RP6 controls as a virtual Xbox pad, so this reads that pad and dispatches
# the same actions as bindings.lua. Listed in keys.txt; started from autostart.lua.
import fcntl, json, os, select, subprocess, sys, time

import evdev
from evdev import ecodes as e

# InputPlumber's virtual pad: xb360 in desktop mode, xbox-elite when the chord trainer needs the back grips
# (pocknix-gamepad-target); either one is "the pad".
PAD_NAMES = ("Microsoft X-Box 360 pad", "Microsoft X-Box One Elite 2 pad")
WORKSPACES = 5          # Select+L1/R1 wrap around 1..5, the workspaces monitors.lua assigns
TRIGGER_PRESSED = 128   # L2/R2 are analog, 0..255
GAME_CLASSES = ("steam_app_", "gamescope", "retroarch")

RUNTIME = os.path.join(os.environ["XDG_RUNTIME_DIR"], "hypr",
                       os.environ["HYPRLAND_INSTANCE_SIGNATURE"])


def lua(code):
    subprocess.run(["hyprctl", "repl", code + " return 'ok'"], stdout=subprocess.DEVNULL)


def query(what):
    return json.loads(subprocess.check_output(["hyprctl", what, "-j"]))


def in_game():
    window = query("activewindow")
    # oxy-os is a fullscreen launcher, not a game (windows.lua's oxy-os-fullscreen rule; SUPER+A or
    # kolos-launcher, or preview.sh under gamescope) -- its window is the only one with this title, so
    # exclude it by name before the fullscreen/GAME_CLASSES checks call it "in game".
    if window.get("title") == "Oxy Terminal":
        return False
    return window.get("fullscreen") == 2 or window.get("class", "").startswith(GAME_CLASSES)


# kolos-launcher reads the pad itself in --controller mode (D-pad/stick, A/B/X/Y,
# LB/RB tabs), so this only opens and closes it.
MENU_PROC = "kolos-launcher"


def toggle_menu():
    if subprocess.run(["pgrep", "-x", MENU_PROC], stdout=subprocess.DEVNULL).returncode == 0:
        subprocess.run(["pkill", "-x", MENU_PROC])
    else:
        lua("hl.dispatch(hl.dsp.exec_cmd('kolos-launcher --controller'));")


def new_terminal():
    # A new oxy-term window (the same command as Mod+Enter: in the focused terminal's directory).
    lua("hl.dispatch(hl.dsp.exec_cmd('$HOME/.local/bin/oxy-term --working-directory=\"$(~/.config/hypr/terminal-cwd.sh)\"'));")


def close_window():
    # Graceful: asks the focused window to close (it may prompt to save), unlike kill_window / Guide+Y.
    lua("hl.dispatch(hl.dsp.window.close());")


def close():
    # The launcher is a layer surface, not a window: close it rather than the app behind it.
    if subprocess.run(["pkill", "-x", MENU_PROC]).returncode != 0:
        lua("hl.dispatch(hl.dsp.window.close());")


# Face buttons by their printed label. The kernel's BTN_X/BTN_Y names are historical
# aliases for NORTH/WEST, but xpad-style pads report printed X as 0x134 (BTN_WEST) and
# printed Y as 0x133 (BTN_NORTH) -- confirmed with an evdev capture on this device.
BTN_X_LABEL = e.BTN_WEST
BTN_Y_LABEL = e.BTN_NORTH
# Handhelds whose printed A and B are the reverse of what InputPlumber reports
# (same list as kolos-bar's and kolos-launcher's gamepad.rs).
AB_SWAPPED_HANDHELDS = ("AYN Odin2 Gamepad",)


def ab_swapped():
    # By name from /proc: InputPlumber hides the real device node (mode 000), so it can't be opened.
    with open("/proc/bus/input/devices") as f:
        devices = f.read()
    return any(f'N: Name="{name}"' in devices for name in AB_SWAPPED_HANDHELDS)


if ab_swapped():
    BTN_A_LABEL, BTN_B_LABEL = e.BTN_EAST, e.BTN_SOUTH
else:
    BTN_A_LABEL, BTN_B_LABEL = e.BTN_SOUTH, e.BTN_EAST


def oxy_os_session():
    # Leaves Hyprland for oxy-os's own gamescope session (oxy-os/tools/session.sh), the way Guide+R1
    # leaves it for Steam: closes every open app. oxy-os as a plain window here is kolos-launcher's
    # "oxy-os" entry / SUPER+A (tools/desktop.sh), no gamescope.
    lua("hl.dispatch(hl.dsp.exec_cmd('$HOME/oxy-os/tools/session-select.sh oxy'));")


def toggle_fullscreen():
    # Bypasses in_game() (see BYPASS_IN_GAME below): every gamescope-wrapped game window is
    # unconditionally "in game" by class alone, so without the bypass this could never fire while a
    # game had focus -- exactly when you'd want to toggle its fullscreen state. Also sidesteps a
    # self-defeating case in_game() would otherwise create here specifically: once a window *is*
    # fullscreen, in_game()'s own `fullscreen == 2` check would block the very shortcut meant to turn
    # it back off.
    lua("hl.dispatch(hl.dsp.window.fullscreen());")


def kill_window():
    # window.kill, not window.close: a force-kill (like xkill) for an unresponsive window, distinct
    # from the graceful close already on Select+B. See BYPASS_IN_GAME below for why this one still
    # fires over a frozen fullscreen game -- that's its actual use case.
    lua("hl.dispatch(hl.dsp.window.kill());")


def switch_workspace(step):
    current = query("activeworkspace")["id"]
    target = (current - 1 + step) % WORKSPACES + 1
    lua(f"hl.dispatch(hl.dsp.focus({{ workspace = {target} }}));")


def cycle_window(previous):
    args = "{ previous = true }" if previous else ""
    lua(f"hl.dispatch(hl.dsp.window.cycle_next({args}));"
        "hl.dispatch(hl.dsp.window.alter_zorder({ mode = 'top' }));")


# Select+D-pad: Up/Down = brightness, Left/Right = volume. Repeats while held and runs even in
# games (no in_game() check). Same scripts as bindings.lua's brightness/volume keys.
DPAD_REPEAT = 0.15      # seconds between steps while held
DPAD_SCRIPTS = {
    e.ABS_HAT0Y: os.path.expanduser("~/.config/hypr/brightness.sh"),
    e.ABS_HAT0X: os.path.expanduser("~/.config/hypr/volume.sh"),
}


def dpad_action(axis, value):
    # Hat values: Up/Left = -1, Down/Right = +1.
    if axis == e.ABS_HAT0Y:
        direction = "up" if value < 0 else "down"
    else:
        direction = "up" if value > 0 else "down"
    try:
        subprocess.run([DPAD_SCRIPTS[axis], direction])
    except OSError:
        pass


# Guide+D-pad Up/Down: Pocknix power profile one step faster/slower (Powersave < Balanced <
# Performance), with the kolos-osd pill. One step per press, no repeat; runs even in games.
PERF_SCRIPT = os.path.expanduser("~/.config/hypr/perf-profile.sh")


def perf_step(value):
    try:
        subprocess.run([PERF_SCRIPT, "up" if value < 0 else "down"])
    except OSError:
        pass


BUTTONS = {}
TRIGGERS = {
    e.ABS_Z: lambda: cycle_window(True),
    e.ABS_RZ: lambda: cycle_window(False),
}
# Pressed while Select is held.
SELECT_CHORDS = {
    BTN_A_LABEL: new_terminal,
    BTN_B_LABEL: toggle_menu,
    BTN_X_LABEL: toggle_fullscreen,
    BTN_Y_LABEL: close_window,
    e.BTN_START: lambda: lua("hl.dispatch(hl.dsp.exec_cmd('pkill -x kolos-keys || kolos-keys'));"),
    e.BTN_TL: lambda: switch_workspace(-1),
    e.BTN_TR: lambda: switch_workspace(1),
}
# Pressed while Guide/Xbox is held -- Guide alone fires nothing, it's a chord modifier like Select.
GUIDE_CHORDS = {
    # Leaves Hyprland for the oxy-os game-mode session, closing every open app.
    e.BTN_TL: oxy_os_session,
    # Leaves Hyprland for the full Steam game-mode session, closing every open app.
    e.BTN_TR: lambda: lua("hl.dispatch(hl.dsp.exec_cmd('steamos-session-select gamescope'));"),
    # Kill the focused window, even a frozen fullscreen game (see BYPASS_IN_GAME).
    BTN_Y_LABEL: kill_window,
    # Focus mode, like Mod+G: bar hidden + the focused window maximized without a border; again to undo.
    # The same Lua function bindings.lua binds (kolos_focus_mode, a global). Select+X stays real fullscreen.
    BTN_X_LABEL: lambda: lua("kolos_focus_mode()"),
    # Hide/show kolos-bar, like Mod+B (the bar flips on SIGRTMIN+1 and keeps running).
    BTN_B_LABEL: lambda: lua("hl.dispatch(hl.dsp.exec_cmd('pkill -RTMIN+1 -x kolos-bar'));"),
}
# Fire even over a game/fullscreen window, unlike every other shortcut here (see in_game()) -- kill
# for "the game is frozen and there's no keyboard to Alt+F4 with," fullscreen (Select+X) and focus
# mode (Guide+X) because changing a game's window state is itself something you'd want to do while it's
# running, not just outside one. By button, so this covers both chords of X and Y.
BYPASS_IN_GAME = {BTN_X_LABEL, BTN_Y_LABEL}


def run(action, bypass_in_game=False):
    if action is None:
        return
    try:
        if bypass_in_game or not in_game():
            action()
    except (subprocess.SubprocessError, OSError, ValueError, KeyError):
        pass    # compositor busy or going away: drop this press


def find_pad():
    for path in evdev.list_devices():
        try:
            device = evdev.InputDevice(path)
        except OSError:
            continue
        if device.name in PAD_NAMES:
            return device
        device.close()
    return None


def compositor_alive():
    return os.path.exists(os.path.join(RUNTIME, ".socket.sock"))


# Guide/Select + touch: drag the window under the finger (Guide) or resize it from its bottom-right corner (Select).
# Hyprland's own Mod+mouse drags only follow the pointer, and touch never moves the pointer, so this reads the
# touchscreen itself. While a chord button is held the touchscreen is grabbed (EVIOCGRAB), so neither Hyprland nor
# the app sees the touch; it is only grabbed with no finger down, and released once the button and the finger are.
PANEL = "DSI-1"          # the output the touchscreen is mapped to (input.lua), see internal-panel-off.py
TOUCH_RATE = 1 / 40      # seconds between move/resize dispatches while dragging
MIN_SIZE = (200, 120)    # a Select-drag never shrinks a window below this


def find_touch():
    for path in evdev.list_devices():
        try:
            device = evdev.InputDevice(path)
        except OSError:
            continue
        abs_codes = [c for c, _ in device.capabilities().get(e.EV_ABS, [])]
        if e.INPUT_PROP_DIRECT in device.input_props() and e.ABS_MT_POSITION_X in abs_codes:
            return device
        device.close()
    return None


class TouchDrag:
    def __init__(self, device):
        self.device = device
        self.max_x = device.absinfo(e.ABS_X).max + 1
        self.max_y = device.absinfo(e.ABS_Y).max + 1
        self.mode = None          # 'move' / 'resize' while Guide / Select is held
        self.grabbed = False
        self.down = False
        self.x = self.y = 0       # current raw position
        self.last = None          # raw position the pending deltas are measured from
        self.target = None        # address of the window being dragged
        self.size = None          # its size, for MIN_SIZE
        self.at = None            # its position: a resize keeps the top-left corner here
        self.acc = [0.0, 0.0]     # screen-pixel deltas not dispatched yet
        self.sent_at = 0.0

    def start(self, mode):
        self.mode = mode
        if not self.grabbed and not self.down:
            try:
                self.device.grab()
                self.grabbed = True
            except OSError:
                pass

    def stop(self):
        self.mode = None
        if not self.down:
            self.ungrab()

    def ungrab(self):
        if self.grabbed:
            try:
                self.device.ungrab()
            except OSError:
                pass
            self.grabbed = False

    def panel(self):
        try:
            return next((m for m in query_all("monitors") if m["name"] == PANEL), None)
        except (subprocess.SubprocessError, OSError, ValueError):
            return None

    def to_screen(self, dx, dy, panel):
        # Raw touch units -> panel pixels -> logical screen pixels, rotated like the panel (transform: 90 degree steps).
        w, h = (panel["width"], panel["height"]) if panel else (self.max_x, self.max_y)
        s = panel["scale"] if panel else 1
        dx, dy = dx * w / self.max_x, dy * h / self.max_y
        t = panel["transform"] % 4 if panel else 0
        dx, dy = ((dx, dy), (-dy, dx), (-dx, -dy), (dy, -dx))[t]
        return dx / s, dy / s

    def window_at(self, panel):
        # The topmost window under the finger when the panel is on; otherwise (dark panel used as a touchpad) the focused one.
        if panel and not panel["disabled"]:
            w, h, s, t = panel["width"], panel["height"], panel["scale"], panel["transform"] % 4
            px, py = self.x * w / self.max_x, self.y * h / self.max_y
            sx, sy = ((px, py), (h - py, px), (w - px, h - py), (py, w - px))[t]
            sx, sy = panel["x"] + sx / s, panel["y"] + sy / s
            ws = panel["activeWorkspace"]["id"]
            clients = [c for c in query("clients") if c["workspace"]["id"] == ws and c["mapped"] and not c["hidden"]]
            # j/clients is in stacking order, topmost last; floating windows sit above tiled ones.
            for c in sorted(reversed(clients), key=lambda c: not c["floating"]):
                (x, y), (cw, ch) = c["at"], c["size"]
                if x <= sx < x + cw and y <= sy < y + ch:
                    return c
            return None
        active = query("activewindow")
        return active if active.get("address") else None

    def begin(self):
        panel = self.panel()
        window = self.window_at(panel)
        if window is None:
            return
        self.target, self.panel_info = window["address"], panel
        win = f"window = 'address:{self.target}'"
        code = f"hl.dispatch(hl.dsp.focus({{ {win} }}));"
        if window.get("fullscreen"):
            code += f"hl.dispatch(hl.dsp.window.fullscreen({{ {win} }}));"  # leave fullscreen/maximized first
        if not window["floating"]:
            code += f"hl.dispatch(hl.dsp.window.float({{ action = 'enable', {win} }}));"  # exact moves only apply to floating windows
        lua(code)
        if window.get("fullscreen") or not window["floating"]:
            window = next((c for c in query("clients") if c["address"] == self.target), window)  # its new geometry
        self.size, self.at = list(window["size"]), list(window["at"])

    def flush(self, now):
        dx, dy = int(self.acc[0]), int(self.acc[1])
        if not self.target or (dx == 0 and dy == 0):
            return
        win = f"window = 'address:{self.target}'"
        if self.mode == "resize":
            dx = max(dx, MIN_SIZE[0] - self.size[0]); dy = max(dy, MIN_SIZE[1] - self.size[1])
            self.size[0] += dx; self.size[1] += dy
            # Exact size plus exact position: a relative resize grows around the centre, this grows the bottom-right corner.
            lua(f"hl.dispatch(hl.dsp.window.resize({{ x = {self.size[0]}, y = {self.size[1]}, exact = true, {win} }}));"
                f"hl.dispatch(hl.dsp.window.move({{ x = {self.at[0]}, y = {self.at[1]}, exact = true, {win} }}));")
            self.acc = [0.0, 0.0]
        else:
            lua(f"hl.dispatch(hl.dsp.window.move({{ x = {dx}, y = {dy}, relative = true, {win} }}));")
            self.acc[0] -= dx; self.acc[1] -= dy
        self.sent_at = now

    def handle(self, event):
        if event.type == e.EV_KEY and event.code == e.BTN_TOUCH:
            self.down = event.value != 0
            if not self.down:
                self.flush(time.monotonic())
                self.target, self.last, self.acc = None, None, [0.0, 0.0]
                if self.mode is None:
                    self.ungrab()
        elif event.type == e.EV_ABS and event.code == e.ABS_X:
            self.x = event.value
        elif event.type == e.EV_ABS and event.code == e.ABS_Y:
            self.y = event.value
        elif event.type == e.EV_SYN and event.code == e.SYN_REPORT and self.down and self.mode and self.grabbed:
            if self.last is None:
                self.last = (self.x, self.y)
                self.begin()
                return
            dx, dy = self.to_screen(self.x - self.last[0], self.y - self.last[1], self.panel_info)
            self.last = (self.x, self.y)
            self.acc[0] += dx; self.acc[1] += dy
            now = time.monotonic()
            if now - self.sent_at >= TOUCH_RATE:
                self.flush(now)


def query_all(what):
    return json.loads(subprocess.check_output(["hyprctl", what, "all", "-j"]))


def handle_pad(pad, touch=None):
    select_held = False
    guide_held = False
    triggers_held = set()
    dpad_held = None    # (axis, value) while a Select+D-pad chord is held
    while compositor_alive():
        ready = select.select([pad] + ([touch.device] if touch else []), [], [], DPAD_REPEAT if dpad_held else 2)[0]
        if touch and touch.device in ready:
            for event in touch.device.read():
                touch.handle(event)
            if pad not in ready:
                continue
        if not ready:
            if dpad_held and select_held:
                dpad_action(*dpad_held)     # held: keep stepping
            else:
                dpad_held = None
            continue
        for event in pad.read():
            if event.type == e.EV_KEY:
                if event.code == e.BTN_SELECT:
                    select_held = event.value != 0
                    if touch:
                        touch.start("resize") if select_held else (touch.start("move") if guide_held else touch.stop())
                elif event.code == e.BTN_MODE:
                    guide_held = event.value != 0
                    if touch:
                        touch.start("move") if guide_held else (touch.start("resize") if select_held else touch.stop())
                elif event.value == 1:  # press only, not release or repeat
                    if select_held:
                        table = SELECT_CHORDS
                    elif guide_held:
                        table = GUIDE_CHORDS
                    else:
                        table = BUTTONS
                    run(table.get(event.code), bypass_in_game=event.code in BYPASS_IN_GAME)
            elif event.type == e.EV_ABS and event.code == e.ABS_HAT0Y and guide_held and not select_held:
                if event.value != 0:
                    perf_step(event.value)
            elif event.type == e.EV_ABS and event.code in DPAD_SCRIPTS:
                if event.value != 0 and select_held:
                    dpad_held = (event.code, event.value)
                    dpad_action(*dpad_held)
                elif dpad_held and dpad_held[0] == event.code:
                    dpad_held = None    # that direction released
            elif event.type == e.EV_ABS and event.code in TRIGGERS:
                if event.value < TRIGGER_PRESSED:
                    triggers_held.discard(event.code)
                elif event.code not in triggers_held:
                    triggers_held.add(event.code)
                    run(TRIGGERS[event.code])


def main():
    # One instance per session, or every press would fire twice.
    lock = open(os.path.join(RUNTIME, "gamepad-shortcuts.lock"), "w")
    try:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
    except BlockingIOError:
        sys.exit(0)

    touch_device = find_touch()
    touch = TouchDrag(touch_device) if touch_device else None
    while compositor_alive():
        pad = find_pad()    # InputPlumber can recreate the pad, so look it up each time
        if pad is None:
            time.sleep(2)
            continue
        try:
            handle_pad(pad, touch)
        except OSError:
            time.sleep(1)   # pad went away
        finally:
            pad.close()
            if touch:
                touch.mode = None
                touch.ungrab()  # never leave the touchscreen grabbed without a held chord button


if __name__ == "__main__":
    main()
