# kolos-session

The tty1 session supervisor: a trim of upstream `/usr/lib/pocknix/pocknix-session` (a loop that stays the logind session leader across switches)
whose default session is **oxy** (`oxy-term/tools/session.sh` with `OXY_CONSOLE=1`), with `desktop` (`pocknix-desktop`) and `steam` (`pocknix-steam`)
as the other choices. Same contract as upstream, so `steamos-session-select` and `oxy-term/tools/session-select.sh` keep working: the next session
is the word in `~/.local/state/pocknix-session`, a switch touches `$XDG_RUNTIME_DIR/pocknix-session.switch`, desktop mode records its PID in
`$XDG_RUNTIME_DIR/pocknix-desktop.pid`.

Why: the oxy case used to be patched into the package-owned `/usr/lib/pocknix/pocknix-session` and was lost on every package update. `install.sh`
(sudo) installs `/usr/bin/kolos-session` and a drop-in, `/etc/systemd/system/pocknix-session.service.d/kolos.conf`, that points the unit at it; a
drop-in is not package-owned.

Dropped vs upstream: the Plasma-era `graphical-session.target` stop (waits for the DRM card to be free instead), and the fall-back to Steam game
mode (a session that keeps failing falls back to oxy, and oxy itself failing three times leaves tty1 to a login prompt, exit 3).
`~/.no-steam` still leaves tty1 to a login prompt. `KOLOS_OXY_DIR` overrides where oxy-term lives (default `~/oxy-term`). Log: `~/kolos-session.log`.
