use crate::hypr::{self, Events, Next};
use std::io;
use std::os::unix::process::CommandExt;
use std::process::Command;
use std::{thread, time::Duration};

pub fn is_monitor_change(line: &str) -> bool {
    line.starts_with("monitoraddedv2>>") || line.starts_with("monitorremoved>>")
}

pub fn run() -> io::Result<()> {
    let script = format!("{}/.config/hypr/randomwallpaper.sh", std::env::var("HOME").map_err(io::Error::other)?);
    let mut events = Events::new(hypr::connect(None)?);
    loop {
        match events.next()? {
            Next::Closed => return Ok(()),
            Next::Timeout => {}
            Next::Lines(lines) => {
                if lines.iter().any(|l| is_monitor_change(l)) {
                    thread::sleep(Duration::from_secs(1)); // let the new output finish its first modeset
                    Command::new(&script).process_group(0).spawn()?;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_monitor_plug_events_count() {
        assert!(is_monitor_change("monitoraddedv2>>2,DP-1,BenQ"));
        assert!(is_monitor_change("monitorremoved>>DP-1"));
        assert!(!is_monitor_change("monitoradded>>DP-1")); // the v2 line follows it; one rerun per plug
        assert!(!is_monitor_change("focusedmon>>DP-1,1"));
    }
}
