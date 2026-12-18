//! Hyprland's event socket (.socket2.sock) and hyprctl.
use std::io::{self, Read};
use std::os::unix::net::UnixStream;
use std::process::Command;
use std::time::Duration;

pub fn connect(timeout: Option<Duration>) -> io::Result<UnixStream> {
    let var = |k: &str| std::env::var(k).map_err(|_| io::Error::other(format!("{k} is not set (not running under Hyprland?)")));
    let path = format!("{}/hypr/{}/.socket2.sock", var("XDG_RUNTIME_DIR")?, var("HYPRLAND_INSTANCE_SIGNATURE")?);
    let s = UnixStream::connect(path)?;
    s.set_read_timeout(timeout)?;
    Ok(s)
}

pub enum Next {
    /// Complete event lines read (possibly none), without the trailing newline.
    Lines(Vec<String>),
    Timeout,
    Closed,
}

/// Reads the event stream, keeping a partial last line for the next call.
pub struct Events {
    stream: UnixStream,
    buf: Vec<u8>,
}

impl Events {
    pub fn new(stream: UnixStream) -> Self {
        Events { stream, buf: Vec::new() }
    }

    pub fn next(&mut self) -> io::Result<Next> {
        let mut chunk = [0u8; 4096];
        match self.stream.read(&mut chunk) {
            Ok(0) => Ok(Next::Closed),
            Ok(n) => {
                self.buf.extend_from_slice(&chunk[..n]);
                Ok(Next::Lines(take_lines(&mut self.buf)))
            }
            Err(e) if matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut) => Ok(Next::Timeout),
            Err(e) => Err(e),
        }
    }
}

/// Splits off every complete line, leaves the partial tail in `buf`.
pub fn take_lines(buf: &mut Vec<u8>) -> Vec<String> {
    let Some(last_nl) = buf.iter().rposition(|&b| b == b'\n') else { return Vec::new() };
    let tail = buf.split_off(last_nl + 1);
    let lines = buf.split(|&b| b == b'\n').filter(|l| !l.is_empty()).map(|l| String::from_utf8_lossy(l).into_owned()).collect();
    *buf = tail;
    lines
}

// ponytail: hyprctl runs without a timeout; a hung Hyprland would hang this helper too (it is restarted with the session).
pub fn hyprctl(args: &[&str]) -> io::Result<String> {
    let out = Command::new("hyprctl").args(args).output()?;
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

pub fn hyprctl_json(args: &[&str]) -> io::Result<serde_json::Value> {
    serde_json::from_str(&hyprctl(args)?).map_err(io::Error::other)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_split_and_partial_tail_kept() {
        let mut b = b"monitoradded>>1\nfocusedmon>>DP-1,1\nwindowtitle>>ab".to_vec();
        assert_eq!(take_lines(&mut b), vec!["monitoradded>>1", "focusedmon>>DP-1,1"]);
        assert_eq!(b, b"windowtitle>>ab");
        b.extend_from_slice(b"c\n");
        assert_eq!(take_lines(&mut b), vec!["windowtitle>>abc"]);
        assert!(b.is_empty());
        assert!(take_lines(&mut b).is_empty());
    }
}
