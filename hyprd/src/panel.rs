//! Burn-in protection for the AMOLED panel: DSI-1 is disabled while a real external monitor is connected and restored when the last one goes
//! away. Every pass compares the actual state with the wanted one, so its own enable/disable events and `hyprctl reload` settle by themselves.
//!
//! It also rescues floating windows the monitor changes strand off-screen: plugging the BenQ in puts it right of the panel ("auto"), and when
//! the panel is then disabled the BenQ slides to x=0 and Hyprland shifts floating windows too far, leaving them hundreds of pixels left of the
//! screen (they look minimized). Tiled windows are re-laid out and never affected.
use crate::hypr::{self, Events, Next};
use serde_json::Value;
use std::io;
use std::{thread, time::Duration};

const PANEL: &str = "DSI-1";
/// Allow-list, so Hyprland's FALLBACK/HEADLESS outputs never count and leave the panel black.
const EXTERNAL: [&str; 3] = ["DP-", "HDMI-", "DVI-"];
const POLL: Duration = Duration::from_secs(5); // safety net in case an event is missed
/// Keep in step with the DSI-1 block in monitors.lua.
const ENABLE: &str = r#"hl.monitor({ output = "DSI-1", mode = "preferred", position = "0x0", scale = 2, transform = 1, disabled = false })"#;
const DISABLE: &str = r#"hl.monitor({ output = "DSI-1", disabled = true })"#;

fn s<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or("")
}
fn b(v: &Value, k: &str) -> bool {
    v[k].as_bool().unwrap_or(false)
}
fn f(v: &Value, k: &str) -> f64 {
    v[k].as_f64().unwrap_or(0.0)
}

/// The lua to evaluate to bring the panel in line with the external monitors, if it is not.
pub fn reconcile(monitors: &Value) -> Option<&'static str> {
    let list = monitors.as_array()?;
    let panel = list.iter().find(|m| s(m, "name") == PANEL)?;
    let external = list.iter().any(|m| EXTERNAL.iter().any(|p| s(m, "name").starts_with(p)) && !b(m, "disabled"));
    (external != b(panel, "disabled")).then_some(if external { DISABLE } else { ENABLE })
}

/// x, y, width, height of a monitor in layout (logical) pixels.
pub fn logical_rect(m: &Value) -> (f64, f64, f64, f64) {
    let (mut w, mut h) = (f(m, "width") / f(m, "scale"), f(m, "height") / f(m, "scale"));
    if m["transform"].as_i64().unwrap_or(0) % 2 != 0 {
        std::mem::swap(&mut w, &mut h);
    }
    (f(m, "x"), f(m, "y"), w, h)
}

/// The lua that moves every floating window whose centre is off its monitor back to the middle of it ("" when there is none).
pub fn rescue_lua(monitors: &Value, clients: &Value) -> String {
    let mut lua = String::new();
    for c in clients.as_array().into_iter().flatten() {
        let Some(m) = monitors.as_array().into_iter().flatten().find(|m| m["id"] == c["monitor"]) else { continue };
        let fullscreen = c["fullscreen"].as_i64().unwrap_or(0) != 0 || b(c, "fullscreen");
        if !b(c, "floating") || b(c, "hidden") || !b(c, "mapped") || fullscreen {
            continue;
        }
        let (mx, my, mw, mh) = logical_rect(m);
        let at = |k: &str, i: usize| c[k][i].as_f64().unwrap_or(0.0);
        let (x, y, w, h) = (at("at", 0), at("at", 1), at("size", 0), at("size", 1));
        let (cx, cy) = (x + w / 2.0, y + h / 2.0);
        if mx <= cx && cx < mx + mw && my <= cy && cy < my + mh {
            continue; // its centre is on its monitor: leave it where the user put it
        }
        let (w, h) = (w.min((mw * 0.9).floor()) as i64, h.min((mh * 0.85).floor()) as i64);
        let (nx, ny) = ((mx + (mw - w as f64) / 2.0) as i64, (my + (mh - h as f64) / 2.0) as i64);
        let win = format!("window = 'address:{}'", s(c, "address"));
        lua += &format!(
            "hl.dispatch(hl.dsp.window.resize({{ x = {w}, y = {h}, exact = true, {win} }})) hl.dispatch(hl.dsp.window.move({{ x = {nx}, y = {ny}, exact = true, {win} }})) "
        );
    }
    lua
}

fn reconcile_once() -> io::Result<()> {
    if let Some(lua) = reconcile(&hypr::hyprctl_json(&["monitors", "all", "-j"])?) {
        hypr::hyprctl(&["eval", lua])?;
    }
    let lua = rescue_lua(&hypr::hyprctl_json(&["monitors", "-j"])?, &hypr::hyprctl_json(&["clients", "-j"])?);
    if !lua.is_empty() {
        hypr::hyprctl(&["repl", &format!("{lua}return 'ok'")])?;
    }
    Ok(())
}

/// Hyprland busy or mid-modeset: the next poll retries.
fn safe_reconcile() {
    let _ = reconcile_once();
}

pub fn run() -> io::Result<()> {
    let mut events = Events::new(hypr::connect(Some(POLL))?);
    safe_reconcile();
    loop {
        match events.next()? {
            Next::Closed => return Ok(()),
            Next::Timeout => safe_reconcile(),
            Next::Lines(lines) => {
                if lines.iter().any(|l| l.starts_with("monitoradded") || l.starts_with("monitorremoved")) {
                    thread::sleep(Duration::from_secs(1)); // let the output finish its modeset and ride out connector bounce
                    safe_reconcile();
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn mon(name: &str, disabled: bool) -> Value {
        json!({"id": 0, "name": name, "disabled": disabled, "x": 0, "y": 0, "width": 1080, "height": 1920, "scale": 2.0, "transform": 1})
    }

    #[test]
    fn panel_off_while_an_external_monitor_is_connected() {
        assert_eq!(reconcile(&json!([mon("DSI-1", false), mon("DP-1", false)])), Some(DISABLE));
        assert_eq!(reconcile(&json!([mon("DSI-1", true), mon("DP-1", false)])), None); // already right
    }

    #[test]
    fn panel_back_when_the_last_external_goes() {
        assert_eq!(reconcile(&json!([mon("DSI-1", true)])), Some(ENABLE));
        assert_eq!(reconcile(&json!([mon("DSI-1", true), mon("DP-1", true)])), Some(ENABLE)); // a disabled external does not count
        assert_eq!(reconcile(&json!([mon("DSI-1", false)])), None);
    }

    #[test]
    fn fallback_and_headless_outputs_never_count() {
        assert_eq!(reconcile(&json!([mon("DSI-1", true), mon("FALLBACK", false), mon("HEADLESS-2", false)])), Some(ENABLE));
    }

    #[test]
    fn no_panel_nothing_to_do() {
        assert_eq!(reconcile(&json!([mon("DP-1", false)])), None);
    }

    #[test]
    fn rotated_monitor_swaps_width_and_height() {
        assert_eq!(logical_rect(&mon("DSI-1", false)), (0.0, 0.0, 960.0, 540.0)); // 1080x1920 at scale 2, transform 1
        let mut m = mon("DP-1", false);
        m["transform"] = json!(0);
        assert_eq!(logical_rect(&m), (0.0, 0.0, 540.0, 960.0));
    }

    fn client(at: [i64; 2], size: [i64; 2]) -> Value {
        json!({"monitor": 0, "floating": true, "hidden": false, "mapped": true, "fullscreen": 0, "at": at, "size": size, "address": "0xabc"})
    }

    #[test]
    fn stranded_floating_window_is_centred_and_shrunk() {
        let monitors = json!([{"id": 0, "name": "DP-1", "x": 0, "y": 0, "width": 1920, "height": 1080, "scale": 1.0, "transform": 0}]);
        let lua = rescue_lua(&monitors, &json!([client([-900, 100], [800, 600])]));
        assert!(lua.contains("x = 560, y = 240, exact = true, window = 'address:0xabc'"), "{lua}"); // (1920-800)/2, (1080-600)/2
        assert!(lua.contains("hl.dsp.window.move"));
        let big = rescue_lua(&monitors, &json!([client([-5000, 0], [3000, 2000])]));
        assert!(big.contains("x = 1728, y = 918"), "{big}"); // capped to 90% x 85%
    }

    #[test]
    fn windows_on_screen_tiled_hidden_or_fullscreen_are_left_alone() {
        let monitors = json!([{"id": 0, "name": "DP-1", "x": 0, "y": 0, "width": 1920, "height": 1080, "scale": 1.0, "transform": 0}]);
        assert_eq!(rescue_lua(&monitors, &json!([client([100, 100], [800, 600])])), "");
        let mut tiled = client([-900, 100], [800, 600]);
        tiled["floating"] = json!(false);
        let mut hidden = client([-900, 100], [800, 600]);
        hidden["hidden"] = json!(true);
        let mut full = client([-900, 100], [800, 600]);
        full["fullscreen"] = json!(2);
        assert_eq!(rescue_lua(&monitors, &json!([tiled, hidden, full])), "");
    }
}
