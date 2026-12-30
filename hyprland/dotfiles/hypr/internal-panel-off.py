#!/usr/bin/env python3
# Burn-in protection for the AMOLED panel: DSI-1 is disabled while a real external monitor is
# connected and restored when the last one goes away. Every pass compares actual state with the
# wanted state, so its own enable/disable events and `hyprctl reload` settle by themselves.
#
# It also rescues floating windows the monitor changes strand off-screen: plugging the BenQ in puts it
# right of the panel ("auto"), and when the panel is then disabled the BenQ slides to x=0 and Hyprland
# shifts floating windows too far, leaving them hundreds of pixels left of the screen (they look minimized).
# Tiled windows are re-laid out and never affected.
import json, os, socket, subprocess, time

PANEL = "DSI-1"
# Allow-list, so Hyprland's FALLBACK/HEADLESS outputs never count and leave the panel black.
EXTERNAL = ("DP-", "HDMI-", "DVI-")
POLL_SECONDS = 5  # safety net in case an event is missed

# Keep in step with the DSI-1 block in monitors.lua.
ENABLE = ('hl.monitor({ output = "DSI-1", mode = "preferred", position = "0x0", '
          'scale = 2, transform = 1, disabled = false })')
DISABLE = 'hl.monitor({ output = "DSI-1", disabled = true })'


def reconcile():
    out = subprocess.run(["hyprctl", "monitors", "all", "-j"],
                         capture_output=True, text=True, timeout=5).stdout
    monitors = json.loads(out)
    panel = next((m for m in monitors if m["name"] == PANEL), None)
    if panel is None:
        return
    external = any(m["name"].startswith(EXTERNAL) and not m["disabled"] for m in monitors)
    if external != panel["disabled"]:
        subprocess.run(["hyprctl", "eval", DISABLE if external else ENABLE],
                       capture_output=True, timeout=5)


def logical_rect(m):
    w, h = m["width"] / m["scale"], m["height"] / m["scale"]
    if m["transform"] % 2:
        w, h = h, w
    return m["x"], m["y"], w, h


def rescue_floating():
    monitors = {m["id"]: m for m in json.loads(subprocess.run(
        ["hyprctl", "monitors", "-j"], capture_output=True, text=True, timeout=5).stdout)}
    clients = json.loads(subprocess.run(
        ["hyprctl", "clients", "-j"], capture_output=True, text=True, timeout=5).stdout)
    lua = ""
    for c in clients:
        m = monitors.get(c["monitor"])
        if not c["floating"] or c["hidden"] or not c["mapped"] or c["fullscreen"] or m is None:
            continue
        mx, my, mw, mh = logical_rect(m)
        (x, y), (w, h) = c["at"], c["size"]
        cx, cy = x + w / 2, y + h / 2
        if mx <= cx < mx + mw and my <= cy < my + mh:
            continue  # its centre is on its monitor: leave it where the user put it
        w, h = min(w, int(mw * 0.9)), min(h, int(mh * 0.85))
        nx, ny = int(mx + (mw - w) / 2), int(my + (mh - h) / 2)
        win = f"window = 'address:{c['address']}'"
        lua += (f"hl.dispatch(hl.dsp.window.resize({{ x = {w}, y = {h}, exact = true, {win} }})) "
                f"hl.dispatch(hl.dsp.window.move({{ x = {nx}, y = {ny}, exact = true, {win} }})) ")
    if lua:
        subprocess.run(["hyprctl", "repl", lua + "return 'ok'"], capture_output=True, timeout=5)


def safe_reconcile():
    try:
        reconcile()
        rescue_floating()
    except (OSError, ValueError, subprocess.SubprocessError):
        pass  # Hyprland busy or mid-modeset: the next poll retries


sock = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
sock.connect(os.path.join(os.environ["XDG_RUNTIME_DIR"], "hypr",
                          os.environ["HYPRLAND_INSTANCE_SIGNATURE"], ".socket2.sock"))
sock.settimeout(POLL_SECONDS)

safe_reconcile()
buf = b""
while True:
    try:
        chunk = sock.recv(4096)
    except socket.timeout:
        safe_reconcile()
        continue
    if not chunk:
        break
    buf += chunk
    *lines, buf = buf.split(b"\n")
    if any(l.startswith((b"monitoradded", b"monitorremoved")) for l in lines):
        time.sleep(1)  # let the output finish its modeset and ride out connector bounce
        safe_reconcile()
