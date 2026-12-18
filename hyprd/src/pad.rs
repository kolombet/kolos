//! RP6 controller shortcuts. Hyprland binds only see keyboards and mice, and InputPlumber publishes the RP6 controls as a virtual Xbox pad, so this
//! reads that pad and dispatches the same actions as bindings.lua. Listed in keys.txt; started from autostart.lua.
//!
//! Select + A/B/X/Y/Start/LB/RB and Guide + LB/RB/X/Y/B are chords (Guide alone fires nothing); the triggers cycle windows; Select + D-pad steps
//! brightness (up/down) and volume (left/right), Guide + D-pad up/down steps the power profile; Guide/Select + touch drags / resizes the window
//! under the finger. Everything except the bypass buttons is ignored while a game has focus.
use crate::hypr::{hyprctl, hyprctl_json};
use evdev::{Device, EventType, PropType};
use serde_json::Value;
use std::fs::File;
use std::io;
use std::os::fd::AsRawFd;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

// linux/input-event-codes.h
const BTN_SOUTH: u16 = 0x130;
const BTN_EAST: u16 = 0x131;
const BTN_NORTH: u16 = 0x133;
const BTN_WEST: u16 = 0x134;
const BTN_TL: u16 = 0x136;
const BTN_TR: u16 = 0x137;
const BTN_SELECT: u16 = 0x13a;
const BTN_START: u16 = 0x13b;
const BTN_MODE: u16 = 0x13c;
const BTN_TOUCH: u16 = 0x14a;
const ABS_X: u16 = 0x00;
const ABS_Y: u16 = 0x01;
const ABS_Z: u16 = 0x02;
const ABS_RZ: u16 = 0x05;
const ABS_HAT0X: u16 = 0x10;
const ABS_HAT0Y: u16 = 0x11;
const ABS_MT_POSITION_X: u16 = 0x35;
const SYN_REPORT: u16 = 0;

/// InputPlumber's virtual pad: xb360 in desktop mode, xbox-elite when the chord trainer needs the back grips (pocknix-gamepad-target).
const PAD_NAMES: [&str; 2] = ["Microsoft X-Box 360 pad", "Microsoft X-Box One Elite 2 pad"];
const WORKSPACES: i64 = 5; // Select+LB/RB wrap around 1..5, the workspaces monitors.lua assigns
const TRIGGER_PRESSED: i32 = 128; // LT/RT are analog, 0..255
const GAME_CLASSES: [&str; 3] = ["steam_app_", "gamescope", "retroarch"];
const MENU_PROC: &str = "kolos-launcher"; // reads the pad itself in --controller mode; this only opens and closes it
const DPAD_REPEAT: Duration = Duration::from_millis(150);
/// Handhelds whose printed A and B are the reverse of what InputPlumber reports (same list as kolos-bar's and kolos-launcher's gamepad.rs).
const AB_SWAPPED_HANDHELDS: [&str; 1] = ["AYN Odin2 Gamepad"];
const PANEL: &str = "DSI-1"; // the output the touchscreen is mapped to (input.lua)
const TOUCH_RATE: Duration = Duration::from_millis(25); // between move/resize dispatches while dragging
const MIN_SIZE: [i64; 2] = [200, 120]; // a Select-drag never shrinks a window below this

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Action {
    NewTerminal,
    ToggleMenu,
    ToggleFullscreen,
    CloseWindow,
    ToggleKeys,
    Workspace(i64),
    OxySession,
    SteamSession,
    KillWindow,
    FocusMode,
    ToggleBar,
}

/// Face buttons by their printed label. xpad-style pads report printed X as BTN_WEST and printed Y as BTN_NORTH (confirmed with an evdev capture
/// on this device); A and B are swapped on the handhelds in AB_SWAPPED_HANDHELDS.
#[derive(Clone, Copy)]
pub struct Labels {
    pub a: u16,
    pub b: u16,
}
const BTN_X_LABEL: u16 = BTN_WEST;
const BTN_Y_LABEL: u16 = BTN_NORTH;

impl Labels {
    pub fn new(ab_swapped: bool) -> Self {
        if ab_swapped { Labels { a: BTN_EAST, b: BTN_SOUTH } } else { Labels { a: BTN_SOUTH, b: BTN_EAST } }
    }
}

/// By name from /proc: InputPlumber hides the real device node (mode 000), so it cannot be opened.
pub fn ab_swapped(proc_devices: &str) -> bool {
    AB_SWAPPED_HANDHELDS.iter().any(|n| proc_devices.contains(&format!("N: Name=\"{n}\"")))
}

/// What a button press does, given which chord modifier is held.
pub fn chord(select: bool, guide: bool, code: u16, l: Labels) -> Option<Action> {
    use Action::*;
    if select {
        match code {
            c if c == l.a => Some(NewTerminal),
            c if c == l.b => Some(ToggleMenu),
            BTN_X_LABEL => Some(ToggleFullscreen),
            BTN_Y_LABEL => Some(CloseWindow),
            BTN_START => Some(ToggleKeys),
            BTN_TL => Some(Workspace(-1)),
            BTN_TR => Some(Workspace(1)),
            _ => None,
        }
    } else if guide {
        match code {
            BTN_TL => Some(OxySession),   // leaves Hyprland for the oxy game-mode session, closing every open app
            BTN_TR => Some(SteamSession), // the full Steam game-mode session
            BTN_Y_LABEL => Some(KillWindow),
            BTN_X_LABEL => Some(FocusMode), // like Mod+G (kolos_focus_mode, a global in bindings.lua); Select+X stays real fullscreen
            c if c == l.b => Some(ToggleBar), // like Mod+B: kolos-bar flips on SIGRTMIN+1 and keeps running
            _ => None,
        }
    } else {
        None
    }
}

/// Fire even over a game/fullscreen window: kill ("the game is frozen and there is no keyboard to Alt+F4 with"), fullscreen and focus mode
/// (changing a game's window state is something you want while it runs). By button, so both chords of X and Y are covered.
pub fn bypasses_game(code: u16) -> bool {
    code == BTN_X_LABEL || code == BTN_Y_LABEL
}

pub fn workspace_target(current: i64, step: i64) -> i64 {
    (current - 1 + step).rem_euclid(WORKSPACES) + 1
}

fn lua(code: &str) {
    let _ = hyprctl(&["repl", &format!("{code} return 'ok'")]);
}

fn pkill(args: &[&str]) -> bool {
    Command::new("pkill").args(args).stdout(Stdio::null()).status().map(|s| s.success()).unwrap_or(false)
}

fn in_game() -> io::Result<bool> {
    let w = hyprctl_json(&["activewindow", "-j"])?;
    // oxy-os is a fullscreen launcher, not a game: its window is the only one with this title.
    if w["title"].as_str() == Some("Oxy Terminal") {
        return Ok(false);
    }
    Ok(w["fullscreen"].as_i64() == Some(2) || w["class"].as_str().is_some_and(|c| GAME_CLASSES.iter().any(|g| c.starts_with(g))))
}

fn perform(a: Action) -> io::Result<()> {
    use Action::*;
    match a {
        NewTerminal => lua(r#"hl.dispatch(hl.dsp.exec_cmd('$HOME/.local/bin/oxy-term --working-directory="$(~/.config/hypr/terminal-cwd.sh)"'));"#),
        ToggleMenu => {
            if !pkill(&["-x", MENU_PROC]) {
                lua("hl.dispatch(hl.dsp.exec_cmd('kolos-launcher --controller'));");
            }
        }
        ToggleFullscreen => lua("hl.dispatch(hl.dsp.window.fullscreen());"),
        CloseWindow => lua("hl.dispatch(hl.dsp.window.close());"), // graceful: the window may prompt to save
        ToggleKeys => lua("hl.dispatch(hl.dsp.exec_cmd('pkill -x kolos-keys || kolos-keys'));"),
        Workspace(step) => {
            let current = hyprctl_json(&["activeworkspace", "-j"])?["id"].as_i64().ok_or_else(|| io::Error::other("no workspace id"))?;
            lua(&format!("hl.dispatch(hl.dsp.focus({{ workspace = {} }}));", workspace_target(current, step)));
        }
        OxySession => lua("hl.dispatch(hl.dsp.exec_cmd('$HOME/oxy-term/tools/session-select.sh oxy'));"),
        SteamSession => lua("hl.dispatch(hl.dsp.exec_cmd('steamos-session-select gamescope'));"),
        KillWindow => lua("hl.dispatch(hl.dsp.window.kill());"), // a force-kill, unlike Select+Y
        FocusMode => lua("kolos_focus_mode()"),
        ToggleBar => lua("hl.dispatch(hl.dsp.exec_cmd('pkill -RTMIN+1 -x kolos-bar'));"),
    }
    Ok(())
}

fn run_action(a: Action, bypass: bool) {
    if bypass || !in_game().unwrap_or(true) {
        let _ = perform(a); // compositor busy or going away: drop this press
    }
}

fn cycle_window(previous: bool) {
    let args = if previous { "{ previous = true }" } else { "" };
    lua(&format!("hl.dispatch(hl.dsp.window.cycle_next({args}));hl.dispatch(hl.dsp.window.alter_zorder({{ mode = 'top' }}));"));
}

fn home_script(name: &str) -> String {
    format!("{}/.config/hypr/{name}", std::env::var("HOME").unwrap_or_default())
}

/// Select+D-pad: up/down = brightness, left/right = volume. Hat values: up/left are -1, down/right +1.
fn dpad_direction(axis: u16, value: i32) -> &'static str {
    let up = if axis == ABS_HAT0Y { value < 0 } else { value > 0 };
    if up { "up" } else { "down" }
}

fn dpad_action(axis: u16, value: i32) {
    let script = home_script(if axis == ABS_HAT0Y { "brightness.sh" } else { "volume.sh" });
    let _ = Command::new(script).arg(dpad_direction(axis, value)).status();
}

/// Guide+D-pad up/down: Pocknix power profile one step faster/slower, with the kolos-osd pill.
fn perf_step(value: i32) {
    let _ = Command::new(home_script("perf-profile.sh")).arg(if value < 0 { "up" } else { "down" }).status();
}

// ---- touch: drag (Guide) or resize (Select) the window under the finger ----

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Mode {
    Move,
    Resize,
}

/// Raw touch deltas -> panel pixels -> logical screen pixels, rotated like the panel (transform: 90 degree steps).
pub fn to_screen(dx: f64, dy: f64, panel: Option<&Value>, max: (f64, f64)) -> (f64, f64) {
    let f = |k: &str| panel.and_then(|p| p[k].as_f64());
    let (w, h) = (f("width").unwrap_or(max.0), f("height").unwrap_or(max.1));
    let s = f("scale").unwrap_or(1.0);
    let (dx, dy) = (dx * w / max.0, dy * h / max.1);
    let t = panel.and_then(|p| p["transform"].as_i64()).unwrap_or(0).rem_euclid(4);
    let (dx, dy) = match t {
        0 => (dx, dy),
        1 => (-dy, dx),
        2 => (-dx, -dy),
        _ => (dy, -dx),
    };
    (dx / s, dy / s)
}

/// The topmost window under the raw touch point on the panel's workspace; floating windows sit above tiled ones, and the last client of
/// `hyprctl clients` is the topmost in its group.
pub fn window_at<'a>(panel: &Value, clients: &'a Value, raw: (f64, f64), max: (f64, f64)) -> Option<&'a Value> {
    let (w, h, s) = (panel["width"].as_f64()?, panel["height"].as_f64()?, panel["scale"].as_f64()?);
    let (px, py) = (raw.0 * w / max.0, raw.1 * h / max.1);
    let (sx, sy) = match panel["transform"].as_i64().unwrap_or(0).rem_euclid(4) {
        0 => (px, py),
        1 => (h - py, px),
        2 => (w - px, h - py),
        _ => (py, w - px),
    };
    let (sx, sy) = (panel["x"].as_f64()? + sx / s, panel["y"].as_f64()? + sy / s);
    let ws = &panel["activeWorkspace"]["id"];
    let mut hits: Vec<&Value> = clients
        .as_array()?
        .iter()
        .filter(|c| &c["workspace"]["id"] == ws && c["mapped"].as_bool() == Some(true) && c["hidden"].as_bool() != Some(true))
        .collect();
    hits.reverse();
    hits.sort_by_key(|c| c["floating"].as_bool() != Some(true)); // stable: floating first
    hits.into_iter().find(|c| {
        let g = |k: &str, i: usize| c[k][i].as_f64().unwrap_or(0.0);
        let (x, y, cw, ch) = (g("at", 0), g("at", 1), g("size", 0), g("size", 1));
        x <= sx && sx < x + cw && y <= sy && sy < y + ch
    })
}

/// The lua for one flush of the accumulated drag, updating the window's tracked size for a resize. Whole pixels only: the rest stays in `acc`.
pub fn flush_lua(mode: Mode, acc: &mut [f64; 2], size: &mut [i64; 2], at: [i64; 2], target: &str) -> Option<String> {
    let (mut dx, mut dy) = (acc[0] as i64, acc[1] as i64);
    if dx == 0 && dy == 0 {
        return None;
    }
    let win = format!("window = 'address:{target}'");
    if mode == Mode::Resize {
        dx = dx.max(MIN_SIZE[0] - size[0]);
        dy = dy.max(MIN_SIZE[1] - size[1]);
        size[0] += dx;
        size[1] += dy;
        *acc = [0.0, 0.0];
        // Exact size plus exact position: a relative resize grows around the centre, this grows the bottom-right corner.
        Some(format!(
            "hl.dispatch(hl.dsp.window.resize({{ x = {}, y = {}, exact = true, {win} }}));hl.dispatch(hl.dsp.window.move({{ x = {}, y = {}, exact = true, {win} }}));",
            size[0], size[1], at[0], at[1]
        ))
    } else {
        acc[0] -= dx as f64;
        acc[1] -= dy as f64;
        Some(format!("hl.dispatch(hl.dsp.window.move({{ x = {dx}, y = {dy}, relative = true, {win} }}));"))
    }
}

/// While a chord button is held the touchscreen is grabbed (EVIOCGRAB), so neither Hyprland nor the app sees the touch; it is only grabbed with
/// no finger down, and released once the button and the finger are.
struct Touch {
    dev: Device,
    max: (f64, f64),
    mode: Option<Mode>,
    grabbed: bool,
    down: bool,
    pos: (i32, i32),
    last: Option<(i32, i32)>,
    target: Option<String>,
    size: [i64; 2],
    at: [i64; 2],
    acc: [f64; 2],
    sent_at: Instant,
    panel: Option<Value>,
}

impl Touch {
    fn new(dev: Device) -> io::Result<Self> {
        let abs = dev.get_abs_state()?;
        let max = ((abs[ABS_X as usize].maximum + 1) as f64, (abs[ABS_Y as usize].maximum + 1) as f64);
        Ok(Touch { dev, max, mode: None, grabbed: false, down: false, pos: (0, 0), last: None, target: None, size: [0; 2], at: [0; 2], acc: [0.0; 2], sent_at: Instant::now(), panel: None })
    }

    fn start(&mut self, mode: Mode) {
        self.mode = Some(mode);
        if !self.grabbed && !self.down && self.dev.grab().is_ok() {
            self.grabbed = true;
        }
    }

    fn stop(&mut self) {
        self.mode = None;
        if !self.down {
            self.ungrab();
        }
    }

    fn ungrab(&mut self) {
        if self.grabbed {
            let _ = self.dev.ungrab();
            self.grabbed = false;
        }
    }

    fn panel_info() -> Option<Value> {
        hyprctl_json(&["monitors", "all", "-j"]).ok()?.as_array()?.iter().find(|m| m["name"] == PANEL).cloned()
    }

    fn begin(&mut self) {
        let panel = Self::panel_info();
        let window = match &panel {
            Some(p) if p["disabled"].as_bool() != Some(true) => {
                let clients = hyprctl_json(&["clients", "-j"]).unwrap_or(Value::Null);
                window_at(p, &clients, (self.pos.0 as f64, self.pos.1 as f64), self.max).cloned()
            }
            // the dark panel used as a touchpad: the focused window
            _ => hyprctl_json(&["activewindow", "-j"]).ok().filter(|w| w["address"].as_str().is_some_and(|a| !a.is_empty())),
        };
        let Some(window) = window else { return };
        let Some(addr) = window["address"].as_str().map(String::from) else { return };
        self.panel = panel;
        let win = format!("window = 'address:{addr}'");
        let mut code = format!("hl.dispatch(hl.dsp.focus({{ {win} }}));");
        let fullscreen = window["fullscreen"].as_i64().unwrap_or(0) != 0;
        let floating = window["floating"].as_bool() == Some(true);
        if fullscreen {
            code += &format!("hl.dispatch(hl.dsp.window.fullscreen({{ {win} }}));"); // leave fullscreen/maximized first
        }
        if !floating {
            code += &format!("hl.dispatch(hl.dsp.window.float({{ action = 'enable', {win} }}));"); // exact moves only apply to floating windows
        }
        lua(&code);
        let window = if fullscreen || !floating {
            // its new geometry
            hyprctl_json(&["clients", "-j"]).ok().and_then(|c| c.as_array()?.iter().find(|c| c["address"] == addr.as_str()).cloned()).unwrap_or(window)
        } else {
            window
        };
        let pair = |k: &str| [window[k][0].as_i64().unwrap_or(0), window[k][1].as_i64().unwrap_or(0)];
        self.size = pair("size");
        self.at = pair("at");
        self.target = Some(addr);
    }

    fn flush(&mut self, now: Instant) {
        let (Some(mode), Some(target)) = (self.mode, self.target.clone()) else { return };
        if let Some(code) = flush_lua(mode, &mut self.acc, &mut self.size, self.at, &target) {
            lua(&code);
            self.sent_at = now;
        }
    }

    fn handle(&mut self, kind: EventType, code: u16, value: i32) {
        if kind == EventType::KEY && code == BTN_TOUCH {
            self.down = value != 0;
            if !self.down {
                self.flush(Instant::now());
                self.target = None;
                self.last = None;
                self.acc = [0.0; 2];
                if self.mode.is_none() {
                    self.ungrab();
                }
            }
        } else if kind == EventType::ABSOLUTE && code == ABS_X {
            self.pos.0 = value;
        } else if kind == EventType::ABSOLUTE && code == ABS_Y {
            self.pos.1 = value;
        } else if kind == EventType::SYNCHRONIZATION && code == SYN_REPORT && self.down && self.mode.is_some() && self.grabbed {
            let Some(last) = self.last else {
                self.last = Some(self.pos);
                self.begin();
                return;
            };
            let (dx, dy) = to_screen((self.pos.0 - last.0) as f64, (self.pos.1 - last.1) as f64, self.panel.as_ref(), self.max);
            self.last = Some(self.pos);
            self.acc[0] += dx;
            self.acc[1] += dy;
            let now = Instant::now();
            if now.duration_since(self.sent_at) >= TOUCH_RATE {
                self.flush(now);
            }
        }
    }
}

// ---- devices and the main loop ----

fn find_pad() -> Option<Device> {
    evdev::enumerate().map(|(_, d)| d).find(|d| d.name().is_some_and(|n| PAD_NAMES.contains(&n)))
}

fn find_touch() -> Option<Device> {
    evdev::enumerate().map(|(_, d)| d).find(|d| d.properties().contains(PropType::DIRECT) && d.supported_absolute_axes().is_some_and(|a| a.iter().any(|c| c.0 == ABS_MT_POSITION_X)))
}

fn runtime_dir() -> io::Result<PathBuf> {
    let var = |k: &str| std::env::var(k).map_err(|_| io::Error::other(format!("{k} is not set (not running under Hyprland?)")));
    Ok(PathBuf::from(format!("{}/hypr/{}", var("XDG_RUNTIME_DIR")?, var("HYPRLAND_INSTANCE_SIGNATURE")?)))
}

/// One instance per session, or every press would fire twice. Returns the lock file, which must stay open.
fn lock_instance(runtime: &PathBuf) -> io::Result<Option<File>> {
    let f = File::create(runtime.join("gamepad-shortcuts.lock"))?;
    // SAFETY: flock on an fd we own.
    let rc = unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
    Ok((rc == 0).then_some(f))
}

/// Waits until one of the fds is readable or the timeout passes; returns which are readable.
fn wait_readable(fds: &[i32], timeout: Duration) -> Vec<bool> {
    let mut p: Vec<libc::pollfd> = fds.iter().map(|&fd| libc::pollfd { fd, events: libc::POLLIN, revents: 0 }).collect();
    // SAFETY: p is a valid array of pollfd of the given length.
    unsafe { libc::poll(p.as_mut_ptr(), p.len() as libc::nfds_t, timeout.as_millis() as i32) };
    p.iter().map(|x| x.revents != 0).collect()
}

fn handle_pad(pad: &mut Device, mut touch: Option<&mut Touch>, runtime: &PathBuf, labels: Labels) -> io::Result<()> {
    let (mut select, mut guide) = (false, false);
    let mut triggers_held: Vec<u16> = Vec::new();
    let mut dpad_held: Option<(u16, i32)> = None; // while a Select+D-pad chord is held
    while runtime.join(".socket.sock").exists() {
        let mut fds = vec![pad.as_raw_fd()];
        if let Some(t) = touch.as_deref() {
            fds.push(t.dev.as_raw_fd());
        }
        let ready = wait_readable(&fds, if dpad_held.is_some() { DPAD_REPEAT } else { Duration::from_secs(2) });
        if let Some(t) = touch.as_deref_mut() {
            if ready.get(1) == Some(&true) {
                let events: Vec<_> = t.dev.fetch_events()?.collect();
                for e in events {
                    t.handle(e.event_type(), e.code(), e.value());
                }
                if !ready[0] {
                    continue;
                }
            }
        }
        if !ready.iter().any(|&r| r) {
            match dpad_held {
                Some((axis, value)) if select => dpad_action(axis, value), // held: keep stepping
                _ => dpad_held = None,
            }
            continue;
        }
        let events: Vec<_> = pad.fetch_events()?.collect();
        for e in events {
            let (kind, code, value) = (e.event_type(), e.code(), e.value());
            if kind == EventType::KEY {
                if code == BTN_SELECT {
                    select = value != 0;
                    if let Some(t) = touch.as_deref_mut() {
                        if select { t.start(Mode::Resize) } else if guide { t.start(Mode::Move) } else { t.stop() }
                    }
                } else if code == BTN_MODE {
                    guide = value != 0;
                    if let Some(t) = touch.as_deref_mut() {
                        if guide { t.start(Mode::Move) } else if select { t.start(Mode::Resize) } else { t.stop() }
                    }
                } else if value == 1 {
                    // press only, not release or repeat
                    if let Some(a) = chord(select, guide, code, labels) {
                        run_action(a, bypasses_game(code));
                    }
                }
            } else if kind == EventType::ABSOLUTE && code == ABS_HAT0Y && guide && !select {
                if value != 0 {
                    perf_step(value);
                }
            } else if kind == EventType::ABSOLUTE && (code == ABS_HAT0Y || code == ABS_HAT0X) {
                if value != 0 && select {
                    dpad_held = Some((code, value));
                    dpad_action(code, value);
                } else if dpad_held.is_some_and(|(a, _)| a == code) {
                    dpad_held = None; // that direction released
                }
            } else if kind == EventType::ABSOLUTE && (code == ABS_Z || code == ABS_RZ) {
                if value < TRIGGER_PRESSED {
                    triggers_held.retain(|&c| c != code);
                } else if !triggers_held.contains(&code) {
                    triggers_held.push(code);
                    if !in_game().unwrap_or(true) {
                        cycle_window(code == ABS_Z);
                    }
                }
            }
        }
    }
    Ok(())
}

pub fn run() -> io::Result<()> {
    let runtime = runtime_dir()?;
    let Some(_lock) = lock_instance(&runtime)? else { return Ok(()) };
    let labels = Labels::new(ab_swapped(&std::fs::read_to_string("/proc/bus/input/devices").unwrap_or_default()));
    let mut touch = find_touch().and_then(|d| Touch::new(d).ok());
    while runtime.join(".socket.sock").exists() {
        // InputPlumber can recreate the pad, so look it up each time
        let Some(mut pad) = find_pad() else {
            std::thread::sleep(Duration::from_secs(2));
            continue;
        };
        let _ = pad.set_nonblocking(true);
        if let Some(t) = touch.as_mut() {
            let _ = t.dev.set_nonblocking(true);
        }
        if handle_pad(&mut pad, touch.as_mut(), &runtime, labels).is_err() {
            std::thread::sleep(Duration::from_secs(1)); // pad went away
        }
        if let Some(t) = touch.as_mut() {
            t.mode = None;
            t.ungrab(); // never leave the touchscreen grabbed without a held chord button
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const L: Labels = Labels { a: BTN_SOUTH, b: BTN_EAST };

    #[test]
    fn select_chords() {
        assert_eq!(chord(true, false, BTN_SOUTH, L), Some(Action::NewTerminal));
        assert_eq!(chord(true, false, BTN_EAST, L), Some(Action::ToggleMenu));
        assert_eq!(chord(true, false, BTN_WEST, L), Some(Action::ToggleFullscreen)); // printed X
        assert_eq!(chord(true, false, BTN_NORTH, L), Some(Action::CloseWindow)); // printed Y
        assert_eq!(chord(true, false, BTN_START, L), Some(Action::ToggleKeys));
        assert_eq!(chord(true, false, BTN_TL, L), Some(Action::Workspace(-1)));
        assert_eq!(chord(true, false, BTN_TR, L), Some(Action::Workspace(1)));
    }

    #[test]
    fn guide_chords_and_plain_buttons() {
        assert_eq!(chord(false, true, BTN_TL, L), Some(Action::OxySession));
        assert_eq!(chord(false, true, BTN_TR, L), Some(Action::SteamSession));
        assert_eq!(chord(false, true, BTN_NORTH, L), Some(Action::KillWindow));
        assert_eq!(chord(false, true, BTN_WEST, L), Some(Action::FocusMode));
        assert_eq!(chord(false, true, BTN_EAST, L), Some(Action::ToggleBar));
        assert_eq!(chord(false, false, BTN_SOUTH, L), None); // nothing fires without a modifier
        assert_eq!(chord(true, true, BTN_SOUTH, L), chord(true, false, BTN_SOUTH, L)); // Select wins over Guide, as before
    }

    #[test]
    fn swapped_handhelds_swap_a_and_b_only() {
        let s = Labels::new(true);
        assert_eq!(chord(true, false, BTN_EAST, s), Some(Action::NewTerminal));
        assert_eq!(chord(true, false, BTN_SOUTH, s), Some(Action::ToggleMenu));
        assert_eq!(chord(true, false, BTN_WEST, s), Some(Action::ToggleFullscreen));
        assert!(ab_swapped("I: Bus=0019\nN: Name=\"AYN Odin2 Gamepad\"\nP: Phys=\n"));
        assert!(!ab_swapped("N: Name=\"Microsoft X-Box One Elite 2 pad\"\n"));
    }

    #[test]
    fn only_x_and_y_bypass_the_game_check() {
        assert!(bypasses_game(BTN_WEST) && bypasses_game(BTN_NORTH));
        assert!(!bypasses_game(BTN_SOUTH) && !bypasses_game(BTN_EAST) && !bypasses_game(BTN_TL));
    }

    #[test]
    fn workspaces_wrap_around_1_to_5() {
        assert_eq!(workspace_target(1, -1), 5);
        assert_eq!(workspace_target(5, 1), 1);
        assert_eq!(workspace_target(3, 1), 4);
        assert_eq!(workspace_target(3, -1), 2);
    }

    #[test]
    fn dpad_directions() {
        assert_eq!(dpad_direction(ABS_HAT0Y, -1), "up"); // brightness: hat up is -1
        assert_eq!(dpad_direction(ABS_HAT0Y, 1), "down");
        assert_eq!(dpad_direction(ABS_HAT0X, 1), "up"); // volume: right is up
        assert_eq!(dpad_direction(ABS_HAT0X, -1), "down");
    }

    #[test]
    fn touch_deltas_rotate_with_the_panel() {
        let panel = json!({"width": 1080, "height": 1920, "scale": 2.0, "transform": 1});
        let max = (1080.0, 1920.0);
        assert_eq!(to_screen(10.0, 20.0, Some(&panel), max), (-10.0, 5.0)); // (-dy, dx) / scale
        assert_eq!(to_screen(10.0, 20.0, None, max), (10.0, 20.0)); // no panel: raw
        let p2 = json!({"width": 1080, "height": 1920, "scale": 1.0, "transform": 2});
        assert_eq!(to_screen(10.0, 20.0, Some(&p2), max), (-10.0, -20.0));
        let p3 = json!({"width": 1080, "height": 1920, "scale": 1.0, "transform": 3});
        assert_eq!(to_screen(10.0, 20.0, Some(&p3), max), (20.0, -10.0));
    }

    fn client(ws: i64, floating: bool, at: [i64; 2], size: [i64; 2], addr: &str) -> Value {
        json!({"workspace": {"id": ws}, "mapped": true, "hidden": false, "floating": floating, "at": at, "size": size, "address": addr})
    }

    #[test]
    fn window_under_the_finger_floating_above_tiled_topmost_first() {
        let panel = json!({"x": 0, "y": 0, "width": 1920, "height": 1080, "scale": 1.0, "transform": 0, "activeWorkspace": {"id": 1}});
        let max = (1920.0, 1080.0);
        let clients = json!([
            client(1, false, [0, 0], [1000, 1000], "0xtiled"),
            client(1, true, [100, 100], [400, 400], "0xfloat"),
            client(2, true, [100, 100], [400, 400], "0xother"),
        ]);
        assert_eq!(window_at(&panel, &clients, (200.0, 200.0), max).unwrap()["address"], "0xfloat");
        assert_eq!(window_at(&panel, &clients, (800.0, 800.0), max).unwrap()["address"], "0xtiled");
        assert!(window_at(&panel, &clients, (1500.0, 900.0), max).is_none());
        let mut hidden = clients.clone();
        hidden[1]["hidden"] = json!(true);
        assert_eq!(window_at(&panel, &hidden, (200.0, 200.0), max).unwrap()["address"], "0xtiled");
    }

    #[test]
    fn move_flush_sends_whole_pixels_and_keeps_the_rest() {
        let (mut acc, mut size) = ([3.7, -2.2], [800, 600]);
        let lua = flush_lua(Mode::Move, &mut acc, &mut size, [50, 60], "0xabc").unwrap();
        assert!(lua.contains("x = 3, y = -2, relative = true, window = 'address:0xabc'"), "{lua}");
        assert!((acc[0] - 0.7).abs() < 1e-9 && (acc[1] + 0.2).abs() < 1e-9);
        assert!(flush_lua(Mode::Move, &mut [0.5, -0.5], &mut size, [0, 0], "0xabc").is_none()); // under a pixel: nothing yet
    }

    #[test]
    fn resize_flush_grows_the_bottom_right_corner_and_stops_at_the_minimum() {
        let (mut acc, mut size) = ([30.0, 20.0], [800, 600]);
        let lua = flush_lua(Mode::Resize, &mut acc, &mut size, [50, 60], "0xabc").unwrap();
        assert!(lua.contains("x = 830, y = 620, exact = true") && lua.contains("x = 50, y = 60, exact = true"), "{lua}");
        assert_eq!((size, acc), ([830, 620], [0.0, 0.0]));
        let (mut acc, mut size) = ([-500.0, -500.0], [300, 200]);
        flush_lua(Mode::Resize, &mut acc, &mut size, [0, 0], "0xabc").unwrap();
        assert_eq!(size, MIN_SIZE); // never below 200x120
    }
}
