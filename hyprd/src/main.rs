//! kolos-hyprd: small Hyprland helpers that react to its event socket, one subcommand each (they replace three Python scripts):
//!   kolos-hyprd wallpaper   re-runs ~/.config/hypr/randomwallpaper.sh when a monitor is plugged or unplugged (swaybg only covers the
//!                           outputs that existed when it started)
//!   kolos-hyprd pad         RP6 controller shortcuts: Select/Guide chords, window cycling, brightness and volume on the D-pad, touch drag
//!   kolos-hyprd panel       burn-in protection for the RP6's AMOLED panel: DSI-1 is off while a real external monitor is connected
mod hypr;
mod pad;
mod panel;
mod wallpaper;

fn main() {
    let result = match std::env::args().nth(1).as_deref() {
        Some("wallpaper") => wallpaper::run(),
        Some("panel") => panel::run(),
        Some("pad") => pad::run(),
        _ => {
            eprintln!("usage: kolos-hyprd wallpaper|panel|pad");
            std::process::exit(2);
        }
    };
    if let Err(e) = result {
        eprintln!("kolos-hyprd: {e}");
        std::process::exit(1);
    }
}
