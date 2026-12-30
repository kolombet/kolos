# kolos

Personal dotfiles / Arch install scripts, plus a bundled `editor/` app (Paperling, Tauri+Svelte).

See `docs/philosophy.md` for the "what for" — why this system exists and
what it's trying to be. See `docs/user-stories.md` for the product-intent
reasoning behind terminal choice, window resize, and tile/float behavior —
this file covers the "how", that one covers the "why" for individual
decisions. See `docs/emulator-testing.md` for running the full
`install.sh` path in a VM instead of on real hardware.

## Hyprland monitor config

`hyprland/dotfiles/hypr/monitors.lua` ships a single generic default —
`hl.monitor({ output = "", mode = "preferred", position = "auto", scale = 1
})` — meant to work on any machine out of the box. Unlike the old
`monitors.conf` (gitignored, copied per-machine from a `.example` file),
`monitors.lua` is tracked directly and gets **hand-edited in place** on
whichever machine needs something more specific (a VM's virtual output, a
multi-monitor desktop, HiDPI scaling). There's no example/gitignore
indirection anymore — see the commented-out `hl.monitor({...})` /
`hl.workspace_rule({...})` examples at the bottom of the file.

## Rotated touchscreens

Hyprland doesn't rotate touch input along with a monitor's `transform`: a
touchscreen on a rotated panel reports in the panel's native frame, so every
tap lands rotated (most visibly in Waydroid, but it's every app). The fix is
a per-device `transform` matching the monitor's, plus `output` so the
touchscreen stays on its own panel when an external monitor is plugged in.
`input.lua` carries this for the Retroid Pocket 6 (native 1080x1920 portrait
DSI-1, shown landscape with `transform = 1`): `hl.device({ name =
"generic-ft5x06-(8d)", transform = 1, output = "DSI-1" })`. Matched by device
name, so it does nothing on other machines; a global
`input.touchdevice.transform` would rotate every machine's touchscreen.
Checked with a uinput clone of the panel (cloned devices get a `-1` name
suffix, so give the rule that name while testing) and a GTK window logging
touch coordinates: the panel's native top-left lands at the screen's
top-right, matching how `transform = 1` draws the picture.

## Suspend-on-idle is laptop-only

`hypridle.conf`'s 10-minute idle listener runs `systemctl suspend` — correct
default for laptop hardware, but wrong for a QEMU/UTM VM: guest suspend
(s2idle) never resumes there, it hangs until the host hard-resets the VM.
This is machine-specific like `monitors.lua`, but isn't templated the same
way since most deployments of this repo are laptops. On a VM, after
deploying: remove the `systemctl suspend` `listener` block from
`~/.config/hypr/hypridle.conf` and `systemctl mask sleep.target
suspend.target hibernate.target hybrid-sleep.target` as a backstop against
anything else triggering suspend.

## Deployment

`2-user.sh` does `cp -r hyprland/dotfiles/* ~/.config/` — dotfiles are
copied, not symlinked. `monitors.lua` is tracked and deploys with its
generic default like every other file here; no manual per-machine setup
step is required before first login (though the monitor layout may need
hand-editing afterward — see "Hyprland monitor config" above).

### Rust toolchain on Pocknix (rustup in the home folder)

The in-repo tools (`askpass/`, `keys/`, `bar/`, `launcher/`, `vdagent/`,
`osd/`) are Rust, and `restore.sh` builds them with a bare `cargo`. On Arch
that comes from the `rust` package, but on Pocknix OS (the aarch64 handheld
build) the repos (`pocknix`, `pocknix-shared`, `pocknix-base`) have no
`rust` package (`pacman -S rust`: "target not found"). There the toolchain
is installed per-user with rustup, entirely under the home folder
(`~/.rustup`, `~/.cargo`), no root and no system packages:

    curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs -o rustup-init.sh
    sh rustup-init.sh -y --no-modify-path --profile minimal

`--no-modify-path` leaves `.bashrc` alone, so `cargo` is not on `PATH`:
call `~/.cargo/bin/cargo` directly (e.g. `~/.cargo/bin/cargo build
--release` in `bar/`), or put `~/.cargo/bin` on `PATH` before running
`restore.sh`. Update later with `~/.cargo/bin/rustup update`.

### Desktop-mode launcher on Pocknix (`kolos-desktop/`)

Pocknix boots into game mode; its "switch to desktop" action
(`pocknix-session`, upstream) runs whatever `command -v pocknix-desktop`
finds. Removing the Plasma/Plasma Mobile packages took upstream
`pocknix-desktop` with them as a dependency, so the switch failed three
times and fell back to game mode. `kolos-desktop/` replaces it with a
Hyprland-only trim: `pocknix-desktop` (name and the
`$XDG_RUNTIME_DIR/pocknix-desktop.pid` path are fixed by upstream scripts)
and `kolos-desktop-select` (`current`/`list`, always `hyprland`). See
`kolos-desktop/README.md` for what was dropped versus upstream.

Not part of `restore.sh`: install by hand with `kolos-desktop/install.sh`
(sudo, copies both into `/usr/bin`). Because that's package-owned territory,
a Pocknix update that reinstalls upstream `pocknix-desktop` would overwrite
it; re-run `install.sh` if desktop mode starts falling back to game mode.

### Pocknix handhelds (`is_pocknix`, `is_rp6`)

The Hyprland config is shared between the MacBook and the Pocknix handheld
(Retroid Pocket 6). `envs.lua` sets two global flags the other files read:
`is_pocknix` (`/etc/os-release` NAME starts with "Pocknix": anything the OS
provides, on whichever handheld runs it) and `is_rp6` (device-tree model
contains "Retroid Pocket 6": that device's own hardware). Only these are
gated:

- `gamepad-shortcuts.py` (`is_pocknix`, from `autostart.lua`): Hyprland
  binds only see keyboards and mice, and InputPlumber publishes the
  handheld's controls as a virtual Xbox pad, so this reads that pad with
  python-evdev and dispatches the same actions as `bindings.lua`. The
  shortcuts are listed in `keys.txt` under "Pocknix controller". It also
  reads the touchscreen (the `INPUT_PROP_DIRECT` device with MT axes):
  while Guide is held a finger drags the window under it, while Select is
  held it resizes that window from the bottom-right corner (`TouchDrag`).
  Hyprland's own `Mod`+mouse drags only follow the pointer, which touch
  never moves. While a chord button is held the touchscreen is grabbed
  (`EVIOCGRAB`) so the touch reaches neither Hyprland nor the app; it is
  only grabbed with no finger down and released once button and finger
  are. Raw deltas are scaled to the panel and rotated by its `transform`;
  with the panel off (external monitor) it drives the focused window, the
  dark panel acting as a touchpad. A tiled window is floated first (exact
  moves only apply to floating windows), and a resize sends exact size and
  position because a relative resize grows around the centre.
- `Mod+Shift+S` (Steam game mode via `steamos-session-select gamescope`)
  and `Mod+Shift+Up`/`Down` (power profile via `perf-profile.sh`), both
  `is_pocknix`, in `bindings.lua`.
- `internal-panel-off.py` (`is_rp6`): AMOLED burn-in protection, disables
  `DSI-1` while a real external monitor is connected and restores it after.
  Its `ENABLE` string must match the DSI-1 block in that machine's
  `monitors.lua`.

Not gated, since they help anywhere: `wallpaper-hotplug.py` (reruns
`randomwallpaper.sh` on monitor hotplug; swaybg only covers outputs present
at startup), `randomwallpaper.sh` dropping ambient capabilities before
`swaybg` (the Pocknix session hands out `cap_wake_alarm`, and the bwrap
sandbox swaybg's image loader uses refuses to start with one, leaving the
wallpaper black), and `envs.lua`'s cursor fallback (Bibata, else Adwaita),
`~/.local/bin` on `PATH` and `SSH_AUTH_SOCK`/`SSH_ASKPASS` for sessions
that weren't started from a zsh login (Pocknix's desktop picker).

`monitors.lua` stays per machine (see "Hyprland monitor config"): the RP6's
copy has the rotated panel, the BenQ and `no_hardware_cursors` (the SM8550
DPU's cursor plane shows nothing), and isn't in the repo.

## GUI sudo password prompt

Some commands need `sudo` but have no controlling TTY — a Hyprland keybind
launching a command directly, or a tool (e.g. an agent's shell tool)
invoking `sudo` non-interactively. Without an askpass helper, sudo just
fails with "a password is required" instead of prompting.

Three approaches were tried, in order:

- **`SUDO_ASKPASS` env var in `~/.zshenv`**, pointing at
  `lxqt-openssh-askpass`. Rejected — it only applies to processes that
  inherit that shell's environment, so it doesn't cover the motivating case
  (a keybind launching a program directly, with no zsh login shell in its
  ancestry). It also isn't the same mechanism sudo falls back to when
  nothing is set (see below), so having both configured at once invites
  confusion about which one actually fires.
- **System-wide `/etc/sudo.conf`** with `Path askpass
  /usr/local/bin/gui-askpass`, a script wrapping `zenity --password`. This
  applies to *any* process invoking `sudo` without a TTY regardless of
  shell or ancestry, which is the part that actually matters — but in
  practice it printed GTK theme-parser errors and a failed
  Vulkan-device-detection warning to stderr every time it fired, and pulls
  in a full toolkit (GTK3) for one modal.
- **`askpass/` (`kolos-askpass`) — the option actually used.** A small
  standalone Rust binary that draws its own Wayland layer-shell surface
  (via `smithay-client-toolkit` + `fontdue`, no GTK/Qt at all) instead of
  shelling out to anything. It's deliberately not a fork of `kickoff`
  (which `launcher/` is) — kickoff's fuzzy search, clipboard,
  history, and config-file system are all dead weight for a password
  box — but it reuses kickoff's proven techniques for the parts that
  matter: `Anchor::all()` + `set_exclusive_zone(-1)` on an `Overlay`-layer
  surface (draws a small box manually centered within a full-output
  canvas, rather than hoping an unanchored surface centers itself),
  `get_keyboard_with_repeat` for key-repeat, and reading typed text via
  `KeyEvent.utf8` rather than hand-rolling keysym-to-Unicode translation.
  `argv[1]` is the prompt (sudo passes its own prompt text there); Enter
  prints the buffer to stdout and exits 0, Escape exits nonzero with no
  output.

Deployed by `restore.sh`/`restore-safe.sh`: install the `rust` package
(for `cargo`/`rustc`, build-time only), run `cargo build --release
--manifest-path askpass/Cargo.toml` as the invoking user (not `$PRIV` —
don't build as root), `install -Dm755` the resulting binary to
`/usr/local/bin/kolos-askpass`, then point `/etc/sudo.conf`'s `Path
askpass` at it — replacing an existing `Path askpass` line in place via
`sed` if one is already there (e.g. from the earlier zenity setup),
appending one otherwise. `1-setup.sh` (the separate x86_64
full-disk-installer path, out of scope otherwise — see "Deployment" above)
needs none of this, since it sets `%wheel ALL=(ALL) NOPASSWD: ALL` and
never prompts wheel members for a password at all.

### Driving kolos-askpass from Claude Code's Bash tool

Despite `/etc/sudo.conf` setting `Path askpass` system-wide, plain `sudo`
(no `-A`) invoked from Claude Code's Bash tool still fails with "a
terminal is required to read the password" instead of silently falling
back to the askpass helper — that automatic NOTTY fallback only kicks in
for genuinely terminal-less contexts (e.g. a cron job), and this sandboxed
shell apparently doesn't qualify. **Always pass `sudo -A` explicitly**
when running privileged commands this way; that reliably pops the
`kolos-askpass` overlay on the user's screen.

Sudo's credential cache (the `-v` ticket) does not carry over between
separate Bash tool calls — each call appears to run in its own session,
so a `sudo -A -v` in one call doesn't avoid a password prompt in the
next. Chain dependent privileged steps with `&&` inside a single Bash
call if you want one authentication to cover more than one `sudo`.

That ticket also doesn't reliably survive into subprocesses spawned by
AUR helpers: `yay -S <pkg>` calls `sudo` internally *without* `-A` for its
`pacman -U` steps, so it hits the same "terminal is required" failure
even right after a successful `sudo -A -v` in the same command. Fix: put
a one-line wrapper (`exec /usr/bin/sudo -A "$@"`) named `sudo` on a
scratch directory prepended to `PATH` for that single command, e.g.
`PATH="/path/to/wrapper-dir:$PATH" yay -S pkg`. Delete the wrapper
afterward — it's a throwaway for that command, not something to leave on
`PATH`.

In the same vein, `sudo` doesn't forward `WAYLAND_DISPLAY` to the askpass
helper unless the invoking shell happened to export it — true of an
agent's non-interactive shell with no desktop session in its ancestry.
`askpass/src/main.rs`'s `ensure_wayland_display()` works around this at
startup: if `WAYLAND_DISPLAY` is unset, it scans `XDG_RUNTIME_DIR` (which
*is* reliably present) for a `wayland-*` socket and sets the env var
itself before connecting.

## SSH key passphrase prompt

`kolos-askpass` also serves as `SSH_ASKPASS`. It follows the same protocol
ssh expects (prompt in `argv[1]`, passphrase on stdout, nonzero exit on
cancel), so no separate binary is needed.

Previously `SSH_AUTH_SOCK` pointed at `gcr-ssh-agent`
(`$XDG_RUNTIME_DIR/gcr/ssh`). That agent unlocks keys through
`gcr-prompter`, a GTK modal with no askpass hook, so any git-over-SSH from a
process without a TTY (an agent's shell tool, a keybind) popped up GTK
instead of the repo's own prompt. Replaced with OpenSSH's own `ssh-agent`
via its systemd user unit `ssh-agent.socket` (socket at
`$XDG_RUNTIME_DIR/ssh-agent.socket`):

- `shell/zshenv` exports `SSH_AUTH_SOCK` and
  `SSH_ASKPASS=/usr/local/bin/kolos-askpass`. `SSH_ASKPASS_REQUIRE` is left
  unset on purpose: ssh uses askpass only when there is no TTY (and
  `DISPLAY`/`WAYLAND_DISPLAY` is set, as it is under Hyprland) and keeps
  prompting in the terminal otherwise.
- `restore.sh`/`restore-safe.sh` disable `gcr-ssh-agent.{socket,service}`,
  enable `ssh-agent.socket` (user units, so only when not run as root), and
  prepend `AddKeysToAgent yes` to `~/.ssh/config` if it is missing, so the
  key is unlocked once per login session instead of on every push.

Trade-off: gcr could store the passphrase in the GNOME login keyring and
never ask again; with this setup it is asked once after each login.
`gnome-keyring`, `gcr`/`gcr-4` and `seahorse` were then removed entirely
(nothing used the keyring; `gh` keeps its token in `~/.config/gh/hosts.yml`).

## No Qt, no GTK

Nothing kolos installs may pull in Qt (`qt5-base`, `qt6-base`, KDE
Frameworks) or GTK (`gtk3`, `gtk4`, `libadwaita`), directly or as a
dependency. Apps are toolkit-free instead: COSMIC's iced-based apps
(`cosmic-files`), or small Rust layer-shell tools in this repo (`askpass/`,
`keys/`, `bar/`). It started as "No Qt" (one toolkit, GTK, because Firefox
needed it); once Chromium turned out to run without GTK, GTK went too.
Removed for this reason: `telegram-desktop` (use web.telegram.org),
`polkit-kde-agent`, `qt5ct`/`qt6ct`, Waybar, nwg-wrapper, pcmanfm,
spice-vdagent, zenity, gnome-keyring/seahorse, Firefox.

The browser, Brave Origin (Brave's stripped-down build: no AI, crypto, VPN,
Rewards or Tor; free on Linux), is the one exception on paper. Its package,
`brave-origin-bin` (AUR-only, maintained by Brave), lists `gtk3` as a hard
dependency, but the binary has no `libgtk` in its `NEEDED` entries. It
dlopen()s libgtk-3/libgtk-4 only if present, and without them it runs normally
(verified here: native Wayland window without `--ozone-platform` flags, no GTK
or Qt mapped in any process) and gets open/save dialogs from the file-chooser
portal (below). The bundled `libqt5_shim.so`/`libqt6_shim.so` link Qt but are
only loaded if Qt is installed. The package declares only `alsa-lib gtk3
libxss nss ttf-font`, yet the binary also links `at-spi2-core`, `cairo`,
`pango`, `libcups`, `libxcomposite`/`libxdamage`/`libxrandr`, `libxkbcommon`
and `mesa`, which the real `gtk3` would have pulled in and `nogtk3` doesn't. The
restore scripts install those explicitly; never remove them as orphans. It replaced Chromium, which behaves the same
way, for the stripped-down build; the cost is that it's AUR-only, so
`pacman -Syu` doesn't update it: rebuild `brave-origin-bin` by hand (or with an
AUR helper) to get browser security updates.
`hyprland/nogtk3/PKGBUILD` builds `nogtk3`, an empty package that
`provides`/`conflicts` the bare `gtk3` name, so pacman considers that
dependency met and won't reinstall GTK3 on `-Syu`. It only fakes the
unversioned name: a package depending on `gtk3>=...` or on the
`libgtk-3.so` soname still fails to install, which is the intended safety
net. `restore.sh`/`restore-safe.sh` build and install it (as the invoking
user, since makepkg refuses root) *before* building and installing
`brave-origin-bin` the same way (plain `makepkg` from the AUR git repo, no
AUR helper needed), so GTK3 is never installed in the first place. Run as
root, they skip both and install no browser. `2-user.sh` (x86_64 installer
path) installs it with yay and doesn't build `nogtk3`, so there it still
pulls in gtk3.

Before adding a package to any `PKGS` list, check its full dependency tree,
e.g. `pacman -Sp --print-format %n <pkg> | grep -E '^(qt|kf|gtk|libadwaita)'`
(prints nothing if clean; run it here, where neither toolkit is installed, so
nothing is hidden as already installed). Prefer toolkit-free alternatives,
e.g. `cosmic-files` (not `pcmanfm`/`pcmanfm-qt`), a Chromium-based browser
not Firefox/qutebrowser/Falkon. Not all
of COSMIC qualifies: `cosmic-settings-daemon` hard-depends on `qt6ct`
(Qt6) and `cosmic-settings` on `nm-connection-editor` (GTK3), so install
individual COSMIC apps, never the `cosmic` group. Many packages list Qt only
as an *optional* dependency (e.g. `cmake` for `cmake-gui`); that's fine,
don't install the optional part. Never set `QT_QPA_PLATFORMTHEME` or other
`QT_*` env vars.

Desktop portals follow the same rule. `xdg-desktop-portal-hyprland` needs
Qt6 (its screen-share picker) and `xdg-desktop-portal-gtk` needs GTK, so
neither is installed; `dotfiles/xdg-desktop-portal/hyprland-portals.conf`
routes only the file chooser to `xdg-desktop-portal-cosmic` (iced). Brave
uses that portal for open/save dialogs once GTK is gone. Consequence: no
screen-sharing portal (WebRTC screen share won't work) until a Qt-free one
exists.

`restore.sh`/`restore-safe.sh` end with a check that prints a warning, plus
the packages that required it, if `qt5-base`, `qt6-base`, `gtk3` or `gtk4`
ended up installed anyway (`pacman -Qq` lists real package names, so
`nogtk3` doesn't trip it).

## Xwayland is on

`looknfeel.lua` sets `xwayland = { enabled = true }`. It was off for a while
(everything kolos ships is native Wayland, and an idle Xwayland costs ~40
MiB), but the Pocknix handheld needs it for Steam and games, so it's on
everywhere rather than gated per machine. The setting only takes effect on
Hyprland startup, not on `hyprctl reload`.

## Keybinding cheat sheet

`keys/` (`kolos-keys`) replaced `nwg-wrapper` (GTK3, AUR-only, and pinned
to output `HDMI-A-1`, so it never showed on a VM's `Virtual-1`). Same
toolkit-free approach as `askpass/`: an `Overlay` layer-shell surface,
anchored top-right, sized to its content, with an empty input region so
clicks fall through, and no output given so it lands on the focused one.
It reuses askpass's text rendering via `#[path = "../../askpass/src/font.rs"]`
rather than a copy, so a font change there applies to both. It draws at the
output's integer scale like `bar/`: it starts at scale 1 (the surface isn't
on an output yet), then on `scale_factor_changed` recomputes its layout at
that scale, calls `set_buffer_scale`, and resizes itself if rounding moved
the logical size.

It is not a daemon: `Mod+grave` (plus `Mod+slash` and `Mod+F1`
as fallbacks in case the host captures `Mod+grave`, as macOS does with
Cmd+`) runs `pkill -x kolos-keys || kolos-keys`,
so pressing it starts the process (shown) or kills it (hidden). Keep the
binary name at most 15 characters, since `pkill -x` matches the kernel's
truncated process name. Content comes from `~/.config/hypr/keys.txt`
(deployed with the rest of `dotfiles/hypr/`): `# title` lines are section
headers, `label  keys` lines (split on the first 2+ spaces) are two-column
entries, an empty line is a small gap. **Update `keys.txt` whenever
`bindings.lua` changes**; the old nwg-wrapper sheet had drifted (it still
listed `Mod+Q`/`Mod+W`, both host-captured and unbound).

Built by `restore.sh`/`restore-safe.sh` as the invoking user and installed
to `~/.local/bin/kolos-keys` (no root needed, and `~/.local/bin` is on
Hyprland's `PATH` via `zshenv`). `2-user.sh` doesn't build it, so on that
path `Mod+grave` does nothing until it's built by hand.

## Status bar

`bar/` (`kolos-bar`) replaced Waybar (GTK3 via gtkmm3). It's the same
toolkit-free approach as `askpass/`/`keys/` and shares their `font.rs`: one
`Top` layer-shell surface per output, anchored bottom/left/right, with an
exclusive zone of its height, drawn into shm buffers at the output's integer
scale (`set_buffer_scale`, so text stays sharp at scale 2). Measured: about
6 MiB PSS, against ~43 MiB for Waybar.

- `hypr.rs` talks to Hyprland's sockets directly (no `hyprctl` processes):
  `j/monitors`, `j/workspaces`, `j/clients`, `j/activewindow`, `j/devices`
  for state, `dispatch <lua>` for clicks (the same Lua dispatcher syntax as
  `bindings.lua`), and the `.socket2.sock` event stream to know when to
  re-query. Title events are ignored on purpose: some windows (a spinner in a
  terminal title) retitle several times a second, and the bar doesn't show
  titles.
- `stats.rs` reads `/proc/stat`, `/proc/meminfo`,
  `/sys/class/power_supply` and `/sys/class/thermal` every 2 s; the bar
  redraws only when something it shows changed. Battery only appears when a
  `Battery` supply exists. CPU temperature comes from the `x86_pkg_temp`
  thermal zone specifically, not `thermal_zone0` — zone numbering isn't
  stable across machines, and on this one zone0 is `BAT0` (a battery
  sensor), which is why the old Waybar config (no explicit
  `thermal-zone`/`hwmon-path`, so it used zone0) quietly displayed battery
  temperature mislabeled as CPU temperature.
- Left: workspaces 1-5 always (Waybar's `persistent-workspaces`), plus any
  other workspace on that output; white + underline = active, gray =
  has windows, dark = empty. Then one entry per window on that output's
  active workspace only, in the order the bar first saw them
  (`window_order`). Windows on other workspaces aren't listed (they show only
  as a gray workspace number): the old Waybar `wlr/taskbar` listed every
  window because wlr-foreign-toplevel has no notion of workspaces, which was
  tolerable with 31 px icons but with text labels it was confusing and ran
  into the right-hand stats on a small screen (there is no overflow
  handling, so a workspace with very many windows can still do that). Not
  Hyprland's `j/clients` order: that one is stacking order, and every focus
  keybind raises the window, so following it made the focused window jump
  to the end. Labeled by the last dot-segment of its class. Click focuses,
  middle-click closes, wheel (notches only, not touchpad) moves to the
  next/previous existing workspace.
- Right: `CPU <load>% <temp>°C`, memory, keyboard layout (first three
  letters of `active_keymap`: ENG, RUS), screen backlight (`BR <percent>%`,
  from `/sys/class/backlight`), keyboard backlight (`KBD <percent>%`, from
  the `/sys/class/leds` entry whose name contains "kbd_backlight" -
  `smc::kbd_backlight` on this machine), volume (`VOL <percent>%`, ` MUTE`
  appended when muted), battery (`BAT <capacity>%`, `+` suffix while
  charging), two-line clock. Plain text, no icons: the *Mono* Nerd Font
  scales icons to one cell, unreadably small. Volume is the one stat in
  `stats.rs` that shells out (`wpctl get-volume @DEFAULT_AUDIO_SINK@`):
  PipeWire's software volume has no sysfs equivalent the way the backlight
  numbers do.
- When a gamepad is connected, a `[A]`/`[LT]`/`[ARROW]`/... tag
  shows the last button pressed, immediately left of the `GP` battery tag
  (`gamepad.rs`). Found via its name in `/proc/bus/input/devices` (matches
  xone's native `gip` device, its `xpad`-compatible virtual twin, and a
  handheld's built-in controls, which InputPlumber exposes as `Microsoft
  X-Box 360 pad` — all expose the same evdev codes), then read directly off
  the event nodes as raw `struct input_event`s — no joystick/libinput/udev
  dependency, same spirit as `hypr.rs` talking to Hyprland's sockets
  directly. Every matching pad is watched at once. The Retroid Pocket 6's
  built-in pad reports A and B reversed from its printed labels, so
  `AB_SWAPPED_HANDHELDS` flips those two tags for it. Covers A/B/X/Y, LB/RB,
  Select/Start/Guide, L3/R3, the extra `P1`-`P4` buttons, LT/RT (analog,
  range read per device with `EVIOCGABS`: 0..=1023 on Xbox controllers,
  0..=255 on InputPlumber's pad — crossing the midpoint counts as a press)
  and the d-pad (any direction shows as `ARROW`, not which one). Sampled
  once per `TICK` like the rest of `stats.rs`, draining all pending events
  each time so a quick press between ticks isn't lost. Disappears again
  once the last pad disconnects.
- Similarly, `[F1]`/`[BR-DOWN]`/`[MUTE]`/... shows the last top-row
  function/media key pressed on the internal keyboard (`mediakeys.rs`),
  immediately left of the gamepad tag — see "Function keys as media keys
  (macOS-style)" above for why this exists. Restricted to the F1-F12/
  brightness/keyboard-backlight/volume/media-transport codes, not every key,
  so normal typing doesn't show up here. `gamepad.rs` and `mediakeys.rs`
  share their device-node lookup and raw `struct input_event` reading
  through `evdev.rs`.
- `SIGUSR1` hides the bar and `SIGUSR2` shows it (`Mod+G` focus mode, see
  "Keybindings"); `SIGRTMIN+1` flips it (`Mod+B`, `pkill -RTMIN+1 -x
  kolos-bar`, signal 35 with glibc): hiding destroys the layer surfaces, so the exclusive zone
  goes with them, while the process, taskbar order and stats keep running;
  showing creates one surface per output again, and an output plugged in
  while hidden gets its bar on show. Explicit hide/show rather than a toggle
  for focus mode, so it can't get out of step with the window it maximized. Read through a `signalfd` in the
  calloop loop (signals blocked for normal delivery; `Command` children get
  a reset mask), not an async signal handler.
- Active Hyprland submap (`resize` on `Mod+N`, `move` on `Mod+M`), uppercased
  in amber, immediately left of the sysinfo group when one is active —
  otherwise nothing is drawn there. Sourced only from the event stream's
  `submap>>NAME` line (empty `NAME` on exit), not `hypr::Snapshot`: there's
  no `j/submap` query to fall back on if an event is dropped, so a missed
  event would leave it stuck until the next change. Kept as a separate
  `App::submap` field rather than folded into `Snapshot` for that reason —
  it's not part of the query-driven refresh path at all.

Not done yet, compared to Waybar: app icons in the taskbar (needs icon-theme
lookup plus PNG/SVG decoding), the tray (StatusNotifierItem over D-Bus;
nothing here uses it), volume (PipeWire is installed, but there's no
lightweight text protocol for it the way Hyprland's sockets give `hypr.rs` —
would mean shelling out to `wpctl` or writing a native PipeWire protocol
client) and the calendar tooltip on the clock. Look/feel constants (sizes,
colors from the old `style.css`) are at the top of `bar/src/main.rs`; there's
no config file.

Built by `restore.sh`/`restore-safe.sh` like `keys/` (to
`~/.local/bin/kolos-bar`), started from `autostart.lua`, blurred behind by
the `bar_blur` layer rule in `looknfeel.lua`. To rebuild by hand: `cargo
build --release` in `bar/` (on Pocknix `~/.cargo/bin/cargo`, see "Rust
toolchain on Pocknix"), `install -Dm755 target/release/kolos-bar
~/.local/bin/kolos-bar`. To restart it after a rebuild:
`pkill -x kolos-bar; kolos-bar &`.

## On-screen display

`osd/` (`kolos-osd`) is a macOS-style OSD: a translucent rounded pill at the
top centre of the focused output with an icon, a level bar and the
percentage. Toolkit-free layer-shell like `bar/`/`keys/`, sharing
`askpass/src/font.rs`.

- `kolos-osd <brightness|volume|power> <percent>`. `power` shows the
  Pocknix power profile (33 = Powersave, 66 = Balanced, 100 = Performance)
  with the profile's name in place of the percentage.
- The first call stays running as a daemon on
  `$XDG_RUNTIME_DIR/kolos-osd.sock`; later calls send it the new value and
  exit, so a held key or D-pad updates the same pill instead of stacking.
- Scripts in `hyprland/dotfiles/hypr/`: `toast.sh <brightness|volume>
  <percent>` starts it detached (`setsid -f`, because callers such as
  `gamepad-shortcuts.py` wait for the child); `brightness.sh up|down
  [step]` writes the first `/sys/class/backlight` node directly (needs the
  `video` group; never goes fully black; falls back to `brightnessctl` only
  if the node isn't writable) and toasts. A switched-off panel (see
  `internal-panel-off.py` under "Pocknix handhelds") still stores the value
  but reports `EINVAL`, so a failed write isn't treated as fatal; `perf-profile.sh
  up|down|<name>` steps `pocknix-perf profile` (Pocknix only; `pocknix-perfd`
  keeps the choice across reboots) and shows it.

Wired up on every machine: `bindings.lua`'s screen-brightness keys (and
`Mod+F5`/`Mod+F6`) go through `brightness.sh`, the volume keys through
`volume.sh`, which toasts after every step; on Pocknix also the power-profile
binds and the controller shortcuts (see "Pocknix handhelds"). `volume.sh`
keeps the per-sink cap for the MacBook's Sony headset: the step (default 5%)
and the shown percentage are both relative to that sink's cap, so 100% means
as loud as this output gets, matching kolos-bar's `VOL`.

Built by `restore.sh`/`restore-safe.sh` to `~/.local/bin/kolos-osd`. After
a rebuild, `pkill -x kolos-osd`; the next key press starts the new pill. That
also kills the notification service below, so start it again with
`setsid -f kolos-osd notifications`.

### Notifications

`kolos-osd notifications` (`osd/src/notify.rs`, started from
`autostart.lua`) is the `org.freedesktop.Notifications` service, shown like
the pill: a card at the top centre that fades out after 3 s, whatever timeout
or urgency the sender asked for. A new one replaces the one on screen; there
is no queue. It shares the pill's spot, so the two overlap if both are up.
Without a notification
service Brave draws its own popup windows, which the `float-by-default`
window rule stretches to 90% x 85% of the screen; layer-shell surfaces are
out of window rules' reach. Brave picks the service up only at startup, and
only because it advertises both `actions` and `body`.

Left click runs the default action and focuses the window whose class matches
the `desktop-entry` hint; right or middle click dismisses. Not supported:
icons and images, action buttons, markup, history.

## App launcher

`launcher/` (`kolos-launcher`) is a fork of kickoff
(<https://github.com/j0ru/kickoff>, GPL-3.0-or-later, so `launcher/` keeps
kickoff's `LICENSE` and stays GPL; see `NOTICE`). It replaced the AUR
`kickoff` package. `programs.lua`'s `menu` runs it (`Mod+D`); its config,
history and pid file live under `kolos-launcher/` instead of `kickoff/` in the
XDG dirs (same config format, `hyprland/dotfiles/kolos-launcher/config.toml`).
Built by `restore.sh`/`restore-safe.sh`/`2-user.sh` to
`~/.local/bin/kolos-launcher`.

Keyboard mode is unchanged kickoff. Additions:

- **Desktop entries** (`controller.rs`): visible `.desktop` files (not
  `NoDisplay`/`Hidden`, `Type=Application`) are added to the list, so games,
  Waydroid apps etc. that aren't PATH commands can be launched. An entry's
  file stem is its element name, which is also how it's matched to an
  existing PATH command and to history (`org.mozilla.firefox.desktop` ↔ the
  flatpak's `org.mozilla.firefox` command), and its `Name=` is what's shown.
  `Terminal=true` entries run under `foot -e`. Not added with `--from-stdin`
  / `--from-file` (dmenu-style use).
- **Controller mode** (`--controller`, optional `--tab <Fav|letter>`): a grid
  of big tiles with a tab strip. `Fav` = pinned apps (in pin order, stored in
  `$XDG_DATA_HOME/kolos-launcher/pinned`) then everything with launch history,
  most-used first. Then one tab per first letter that has apps (only apps:
  desktop entries plus anything launched or pinned, not every PATH binary),
  most-used first, then alphabetical. History entries whose program no
  longer exists (an uninstalled flatpak) are hidden.
- **Gamepad** (`gamepad.rs`): read straight from the pad's evdev node, the
  same way as `bar/src/gamepad.rs`, no key injection. D-pad/left stick move
  (with repeat), A open, B/Start close, X pin/unpin, LB/RB previous/next tab,
  Y toggles the keyboard list. Buttons pressed while Select is held are
  ignored, because Select+button chords belong to the handheld's
  `gamepad-shortcuts.py` (Select+A toggles the launcher with `pkill -x
  kolos-launcher`, Select+B closes it); otherwise Select+A while it's open
  would launch the selected app. `AB_SWAPPED_HANDHELDS` flips A/B on the AYN
  Odin2 like the bar does. Found by name through `/sys/class/input/*/device/name`:
  InputPlumber hides the real Odin2 node (mode 000), so it can't be opened to
  read its name.
- Printed X is evdev code `0x134` and printed Y is `0x133`. The kernel names
  those `BTN_WEST`/`BTN_Y` and `BTN_NORTH`/`BTN_X` respectively, so going by the
  constant names gets X and Y backwards. Confirmed with an evdev capture.

Nothing to restart after a rebuild: it starts fresh each time it opens.

## VM clipboard sharing

`vdagent/` (`kolos-vdagent`) replaces spice-vdagent, removed under "No Qt, no
GTK" (its session agent is X11 + GTK3, so with Xwayland off it can't work
anyway). Clipboard and pointer; no display resize or file transfer. See
`vdagent/README.md`.

- The pointer part is not optional. While an agent is attached, the SPICE
  server stops moving the virtual tablet and sends pointer state to the agent
  (`VD_AGENT_MOUSE_STATE`, on the server port). A clipboard-only agent froze
  the mouse. `pointer.rs` replays it through `wlr-virtual-pointer` (no root or
  uinput), and the agent refuses to start if that protocol is missing.

- One user-level process, no root daemon: it speaks the SPICE agent protocol
  (`protocol.rs`, the clipboard subset of spice-protocol's `vd_agent.h`)
  directly on `/dev/virtio-ports/com.redhat.spice.0`, instead of going
  through `spice-vdagentd`. `hyprland/system/70-kolos-vdagent.rules` tags
  that port `uaccess`, so logind gives the seat user an ACL on it.
- The Wayland side uses `ext-data-control-v1` (the clipboard-manager
  protocol), so it needs no window or focus. Its own sources also offer
  `application/x-kolos-vdagent`, which is how it ignores its own selection
  when the compositor echoes it back.
- Lazy both ways (`CLIPBOARD_BY_DEMAND`): a host copy sends only the list
  of types, and the data is fetched when a guest app pastes, then cached
  until the host clipboard changes. A guest copy is read from the app only
  when the host asks for it. Text and PNG/BMP/TIFF/JPEG images. Line
  endings are converted by the client (`GUEST_LINEEND_LF`). The primary
  selection (middle-click) is not shared.
- With no SPICE client attached the port reports hangup, so it stops
  polling and checks again every second. On real hardware the port doesn't
  exist and it exits 0 at once, which is why `autostart.lua` runs it
  everywhere.
- The port is exclusive: a second open fails with `EBUSY`. That makes it
  single-instance, but it also conflicts with `spice-vdagentd` (pulled in by
  the spice-vdagent package's udev rule). Uninstall spice-vdagent.

Built by `restore.sh`/`restore-safe.sh` to `~/.local/bin/kolos-vdagent`,
which also install the udev rule. Logs to stderr; `RUST_LOG=debug` shows
every protocol message. Restart: `pkill -x kolos-vdagent; kolos-vdagent &`.

## Hyprland config layout

As of Hyprland 0.55, the old hyprlang `.conf` syntax is deprecated in favor
of a Lua config, with removal planned "1-2 releases" out (see
https://hypr.land/news/26_lua/) — this repo has fully switched, there's no
`.conf` fallback kept around. `hyprland.lua` is just a list of
`require(...)` calls — edit the sub-files, not it: `monitors.lua`
(per-machine, see above), `envs.lua`, `programs.lua`, `looknfeel.lua`,
`input.lua`, `autostart.lua`, `bindings.lua`, `windows.lua`. If both a
`.lua` and a `.conf` version of a file exist, `.lua` wins — the choice is
made once at Hyprland startup, not on `hyprctl reload`.

Old hyprlang → new Lua, the shapes that come up most in this repo:

| Old hyprlang | New Lua |
|---|---|
| `source = ~/.config/hypr/foo.conf` | `require("foo")` |
| `$var = value` | a bare (non-`local`) global `var = "value"`, if other files need to read it via `require` — e.g. `programs.lua`'s `terminal`/`browser`/`menu`/etc. |
| `monitor=,mode,pos,scale` | `hl.monitor({ output = "...", mode = "...", position = "...", scale = ... })` |
| `env = NAME,value` | `hl.env("NAME", "value")` |
| `exec-once = cmd` | `hl.exec_cmd("cmd")` inside `hl.on("hyprland.start", function() ... end)` |
| `category { key = value }` | `hl.config({ category = { key = value } })`, nesting mirrors the old block nesting |
| `bind = MOD, KEY, dispatcher, arg` | `hl.bind("MOD + KEY", hl.dsp.<namespace>.<dispatcher>({ ...args }))` |
| `submap = name` / binds / `submap = reset` | `hl.define_submap("name", function() hl.bind(...) end)`, entered via `hl.dsp.submap("name")`, exited via `hl.dsp.submap("reset")` inside it |
| `windowrule = match:class foo, prop val` | `hl.window_rule({ match = { class = "foo" }, prop = val })` — property names (`float`, `size`, `center`, `suppress_event`, `scroll_touchpad`, …) carry over unchanged |
| `layerrule = match:namespace = x, blur 1` | `hl.layer_rule({ match = { namespace = "x" }, blur = true })` |

Two fields from the old `.conf` files have no equivalent in the installed
type stub (`/usr/share/hypr/stubs/hl.meta.lua`, autogenerated per Hyprland
build — the ground-truth source for what fields/dispatchers actually
exist) and were dropped rather than guessed: `animation = borderangle, ...`
(only a `border` leaf exists now) and `dwindle { pseudotile = true }` (no
matching `dwindle.*` key — the `Mod+P` bind still toggles it at runtime,
it just isn't settable as a startup default). Before adding a new Lua
construct, grep that stub file rather than assuming an old hyprlang field
name still applies — several of the ones above were confirmed by running
`hyprctl repl '<lua>'` against a live compositor rather than guessing from
the wiki.

`tile.sh`/`float.sh` had to change too: Hyprland 0.56+ broke the old
`hyprctl --batch "dispatch foo;dispatch bar;"` string form (dispatch now
expects a real Lua expression). Both scripts build a Lua chunk instead and
run it via `hyprctl repl "<chunk> return 'ok'"` — e.g.
`hl.dispatch(hl.dsp.window.float({ action = 'toggle', window = 'address:0x...' }))`.
If a script shells out to `hyprctl ... dispatch <name> <args>` and silently
stops working, this is why — Hyprland logs a Lua parse error but the
caller just sees a nonzero/ignored exit code.

## Focus-raise on keyboard navigation

`bindings.lua` pairs every focus-changing bind (`hl.dsp.focus({...})` on
each key in the `focusKeys` table — arrows, `U/I/P`, and `H/J/K/L` — plus
`hl.dsp.window.cycle_next(...)` on `Mod+Tab`/`Mod+Shift+Tab`) with a second
`hl.bind()` call on the same key combo
running `hl.dsp.window.alter_zorder({ mode = "top" })`. Hyprland fires
multiple binds sharing a key in the order they're declared, so the
`alter_zorder` call must come after the focus-changing one. This exists
because Hyprland only auto-raises a floating window's z-order on mouse
click, not on keyboard-driven focus changes — without this, moving focus
with the keyboard can leave the active window buried behind others.

## Keybindings

- `Mod+M` enters the `move` submap (`H`/`L`/`K`/`J` to move the focused
  floating window in 50px steps via `hl.dsp.window.move({ x, y, relative =
  true })`, `Return`/`Escape` to exit) — defined at the bottom of
  `bindings.lua`. `Mod+M` previously launched `firefox` redundantly with
  `Mod+B` → `$browser`; that duplicate bind was removed to free up the key.
- `Mod+N` enters the `resize` submap, same shape as `move` above but with
  `window.resize` — moved here from `Mod+R` when that key was repurposed for
  `float.sh` (see below), then from `Mod+V` to `Mod+N` once `Mod+N` was
  freed by dropping its `nvim` launcher bind. `kolos-bar` shows
  `RESIZE`/`MOVE` in amber in the bottom-right whenever either submap is
  active — see "Status bar".
- `Mod+Q`, `Mod+W`, `Mod+O` are confirmed host-captured and never bound to
  anything, with no fallback — see "Host-captured shortcuts don't get
  relied on alone" in `docs/user-stories.md`. Closing the focused window is
  `Mod+BackSpace` (was `Mod+Q`); the dwindle togglesplit bind is `Mod+X`
  (was `Mod+W`).
- `Mod+Shift+X` switches tiling between dwindle and master. It's a Lua
  function bind (`hl.bind` takes a function as well as a dispatcher) that
  reads `hl.get_config("general.layout")` and sets the other one with
  `hl.config`. Global rather than per workspace, and not saved: `hyprctl
  reload` or a new session starts in dwindle again (`looknfeel.lua`).
- `Mod+G` is focus mode (`kolos_focus_mode()` in `bindings.lua`, a Lua
  function bind): it hides the bar (`pkill -USR1 -x kolos-bar`), drops
  the focused window's border (`set_prop` `border_size` 0) and maximizes it
  (`fullscreen({ mode = "maximized" })`), so it fills the whole screen
  while the app still thinks it's an ordinary window. Pressed again on a
  maximized window it undoes all three (`-USR2`, `border_size = "unset"`
  for the configured default). `Mod+Shift+G` is real fullscreen, which
  covers the bar and tells the app; it was on `Mod+G` before, which pushed
  Pocknix's Steam game mode to `Mod+Shift+S`. The bar stays hidden until
  focus mode is left on that window again, even if you switch workspaces.
- `Mod+H` and `Mod+L` are *also* confirmed host-captured, but window-focus
  movement is bound three redundant ways in `bindings.lua`'s `focusKeys`
  table — arrow keys (`Mod+Left/Right/Up/Down`, the one scheme confirmed
  safe here), `Mod+U/I/P` (left/down/right), and `Mod+H/J/K/L`
  (left/down/up/right, kept despite `H`/`L` not working on this host,
  for muscle memory and other deployments where nothing intercepts them).
  `Mod+O` was dropped from the `U/I/O/P` set entirely rather than kept as
  a dead bind, once it turned out captured too. Before adding any new
  global bind, check it against the confirmed-bad list (`Q`/`W`/`O`/`H`/`L`)
  first, and consider a redundant second binding if the action matters.
- The dwindle pseudo-tile toggle is `Mod+S` (moved twice: `Mod+P` → `Mod+K`
  when `P` was claimed by right-focus, then `Mod+K` → `Mod+S` once `K`
  was also claimed, by up-focus in the `H/J/K/L` scheme).
- `Mod+Y` opens the file manager (`$fm`, currently `cosmic-files`). It
  used to run yazi (`foot yazi`), dropped since there's no yazi in this
  setup anymore; the key was then reused for files. The scratchpad workflow (`Mod+S`/`Shift+S`) was also dropped —
  freeing `Mod+S` up for the pseudo-tile toggle above.
  `Mod+Shift+B` launches `$browser` (it was `Mod+B` until that became the
  bar toggle), which now points at `brave-origin` (before
  that `chromium`, `firefox`, and `zen-browser`; none is in any package list
  anymore). Chromium replaced Firefox to get rid of GTK, and Brave Origin
  replaced Chromium, see "No Qt, no GTK".
- `Mod+T` runs `tile.sh` (tile all windows on the current workspace, saving
  their floating positions/sizes first) and `Mod+R` runs `float.sh` (float
  all windows on the current workspace, restoring saved positions/sizes if
  available). Both scripts live in `hyprland/dotfiles/hypr/` and need `jq`.
  Don't rebind `Mod+T`/`Mod+R` to app launchers (terminal/file manager) —
  that was the old behavior before these workspace-wide tile/float toggles
  were added. `Mod+R` is bound to nothing else; it previously double-bound
  to launching `$apps`, which silently won over the resize submap that used
  to live there (see the `Mod+N` bullet above), so the same care applies to
  whatever lands on `Mod+R` going forward.
- `Mod+F` (built-in `togglefloating`) toggles a single focused window,
  independent of the workspace-wide `Mod+T`/`Mod+R` scripts above — moved
  here from `Mod+V`. `Mod+V` is now unbound (the resize submap that briefly
  sat there moved on to `Mod+N`, see above).
- `Mod+RETURN` opens a new terminal in the same directory as the
  currently-focused terminal (macOS Terminal.app behavior), via
  `$terminal --working-directory="$(~/.config/hypr/terminal-cwd.sh)"`.
  `terminal-cwd.sh` finds the most-recently-focused `foot` window
  (`hyprctl clients -j`, sorted by `focusHistoryID`) and reads its direct
  shell child's `/proc/<pid>/cwd` — deliberately *not* a deeper recursive
  walk into whatever the shell is running, since that gets confused by
  processes that spawn their own large ephemeral subprocess trees (e.g. a
  nested Claude Code session). Needs `jq`.

## Window rules

New windows open floating (not tiled) by default, at 90% x 85% of the
monitor with a 5% margin (the larger bottom margin leaves room for the bar)
— see the `float-by-default` rule in `windows.lua`; fractions rather than a
fixed size so they scale between a handheld panel and a 4K monitor. This is why `tile.sh`/`float.sh`
exist: tiling isn't the default state, it's something you opt into
per-workspace via `Mod+T`.

Window swallowing is on (`enable_swallow`, `swallow_regex` matching
`oxy-term`/`foot` in `looknfeel.lua`): a GUI app launched from a terminal
takes the terminal's place, and the terminal comes back when it closes. A
swallowed terminal is hidden and not in any layout, and resizing or
dispatching on one segfaults Hyprland 0.56.2, so `tile.sh`/`float.sh` skip
hidden and swallowed windows.

`windows.lua` also fullscreens oxy-os (`Mod+A`, `~/oxy-os/tools/desktop.sh`,
window title `Oxy Terminal`), which runs straight under Hyprland with no
gamescope.

## Night-time blue-light filter

`hyprsunset.conf` (sourced by nothing directly — read by the `hyprsunset`
binary itself, autostarted via `hl.exec_cmd("hyprsunset")` in
`autostart.lua`) defines two `profile` blocks: `identity = true` at
`07:00` and `temperature = 3000` at `20:00`. Don't drop the `identity`
profile — without it `hyprsunset` tints the screen by default even during
the day. Note `hyprsunset.conf`/`hypridle.conf` are their own tools with
their own config format — they weren't part of the Lua migration above and
have no `.lua` counterpart.

## Shell prompt

`hyprland/shell/zshrc` sets `PS1` to a macOS Terminal.app-style prompt
(`hostname:path %`, red `#` for root) via plain zsh `PROMPT_SUBST` — no
powerlevel10k or other framework. It's deployed to `~/.zshrc` by
`restore.sh`, `restore-safe.sh`, and `2-user.sh` (the x86_64
disk-partitioning installer path) alike, alongside `zshenv`/`zprofile` —
all three paths share the same shell setup now.

## Default terminal

`programs.lua` picks `~/.local/bin/oxy-term` (the user's own terminal on
the Oxy engine, ~/oxy-term) when it's installed and falls back to `foot`
otherwise; `terminal-cwd.sh` and the swallow regex know both classes. foot
is the only terminal kolos itself installs. Rio,
kitty, and alacritty were removed (config, keybinds, and package-list
entries) since only foot was ever actually installed/used; rio in particular
was referenced in configs (`$terminal`, windowrules) but never installed
anywhere. Don't reintroduce another terminal without removing the old one
everywhere it's referenced: `programs.lua`, `input.lua` (the
`foot-scroll-speed` window rule targets `match = { class = "foot" }`), and
the package lists in `1-setup.sh`, `hyprland/restore.sh`,
`hyprland/restore-safe.sh`.

Background transparency is set natively in `dotfiles/foot/foot.ini` via
`[colors-dark]` → `alpha=0.92` (not a compositor `windowrule = ... opacity`
— that dims the text too, not just the background). Note: this foot version
deprecated the old `[colors]` section name in favor of `[colors-dark]` /
`[colors-light]`; `foot --check-config` warns if you use the old name.

foot's config lives in the top-level `dotfiles/foot/` (not
`hyprland/dotfiles/`): `restore.sh`/`restore-safe.sh` copy it to
`~/.config/foot/` explicitly (`restore-safe.sh` backs up the old one
first), and `2-user.sh` picks it up via `cp -r dotfiles/*`. Colors come
from the included `foot-theme.ini`.

## No Konsole

`Mod+Return` opens foot (`$terminal`). Konsole was tried as the
`Mod+Return` terminal for its smooth (pixel) scrolling, styled to look
like foot, and dropped: it was very slow to start and use, and it pulls in
Qt6 plus KDE Frameworks. Don't bring it back for smooth scrolling.

## Function keys as media keys (macOS-style)

By default the internal keyboard's bare F1-F12 send literal function-key
codes, and brightness/keyboard-backlight/volume only work Fn+Fx — the
opposite of macOS's out-of-the-box behavior (bare Fx = media, Fn+Fx =
literal function key). This is controlled by the `hid_apple` kernel
driver's `fnmode` module parameter (`0` = disabled, `1` = fkeyslast, `2` =
fkeysfirst, `3` = auto — the compiled-in default). Despite the parameter
names suggesting `2` ("fkeysfirst") is the mode that puts the special
function first, it measured identically to `3`/auto on this hardware (bare
Fx still sent literal F1-F12, confirmed with a raw evdev capture against
`/dev/input/event15`, the "Apple Inc. Apple Internal Keyboard / Trackpad"
node) — only `fnmode=1` actually produces the macOS-style behavior here.
Don't trust the parameter description name over an actual evdev capture.

Two things are needed for a change to `fnmode` to take effect, and both
matter: `hid_apple` only reads the parameter at device-probe time, so
writing `/sys/module/hid_apple/parameters/fnmode` live does nothing for an
already-attached keyboard — the module must be reloaded
(`modprobe -r hid_apple && modprobe hid_apple fnmode=1`, which briefly
drops the internal keyboard *and* trackpad, both handled by the same
driver, then reattaches instantly) for it to apply now, and
`/etc/modprobe.d/hid_apple.conf` (`options hid_apple fnmode=1`) is what
makes it stick across reboots.

With `fnmode=1`, the bare keys send the standard XF86 keysyms
(`XF86MonBrightnessDown/Up`, `XF86KbdBrightnessDown/Up`, `XF86AudioMute`,
`XF86AudioLowerVolume`/`RaiseVolume`) rather than literal F1-F12 — Hyprland
resolves these through the default xkb `evdev` keycode set with no extra
keymap configuration, so `bindings.lua` just binds the keysym names
directly — screen brightness to `brightness.sh`, volume to `volume.sh` (both
show the kolos-osd pill, see "On-screen display"), keyboard backlight to
`brightnessctl`, mute to `wpctl` — each with
`{ repeating = true }` except mute (a toggle, which shouldn't fire
repeatedly while held). `brightnessctl` needs no root/setuid: both
`/sys/class/backlight/acpi_video0` and `/sys/class/leds/smc::kbd_backlight`
(the actual device names on this hardware — `brightnessctl --list` to
confirm on another machine) are group-writable by `video`, which the
install scripts' user is already in. Volume goes through `wpctl` (already
installed, part of the `wireplumber` package) with `-l <sink cap>` so
`XF86AudioRaiseVolume` can't push the sink above 100% of its range.

Side effect: this breaks any existing bind on a bare top-row key, since the
keysym Hyprland sees is no longer "F1"/"F12" regardless of modifiers held.
`bindings.lua`'s `SUPER + F1` (kolos-keys fallback) and `SUPER + F12`
(drop-down terminal fallback) had to become `SUPER + XF86MonBrightnessDown`
and `SUPER + XF86AudioRaiseVolume` respectively for that reason — Super
held while tapping the physical F1/F12 key now arrives as Super+that
keysym, not Super+F1. `keys.txt` still lists them as "F1"/"F12" since
that's the physical key the user presses; only the Lua bind string needed
to change.

Unlike `xone-blacklist.conf` (see below), `hid_apple.conf` isn't wired into
`restore.sh`/`restore-safe.sh`/`1-setup.sh` — same reasoning (a manual,
verified-on-this-hardware fix, documented here rather than scripted) even
though this one is more broadly Apple-hardware-applicable. `brightnessctl`
itself *is* in the package lists, since it's an unconditionally useful tool
regardless of `fnmode`.

`kolos-bar` can show which raw key was last pressed (`[F1]`, `[BR-DOWN]`,
`[MUTE]`, ...) — see `mediakeys.rs` under "Status bar" below — which is how
the `fnmode=1` vs `2`/`3` discrepancy above was actually confirmed: tap the
## Xbox Wireless Adapter (xone) needs mt76x2u blacklisted

The "Xbox Wireless Adapter for Windows" dongle (`045e:02e6`) has no
mainline Linux driver; it's handled by `xone-dkms` +
`xone-dongle-firmware` (AUR, the `dlundqvist/xone` fork), which installs
`xone_dongle`/`xone_gip*` kernel modules via DKMS and pulls Microsoft's
firmware blobs for the dongle.

The dongle's radio is a MediaTek MT76 chip, and its USB ID matches the
in-kernel `mt76x2u` Wi-Fi driver's device table — so on every cold
enumeration, `mt76x2u` races `xone_dongle` to claim the interface.
`mt76x2u`'s own probe always fails here (missing `mt7662_rom_patch.bin`
firmware, since this isn't a real Wi-Fi card), but merely touching the
chip before bailing leaves it wedged: subsequent `xone_dongle` register
reads/writes fail with `-121` (`EREMOTEIO`), repeating roughly once a
second indefinitely, and the dongle itself blinks without ever reaching
the solid "ready to pair" state. A `rmmod`/`modprobe` cycle of
`xone_dongle` does **not** clear this — the MT76 chip needs an actual
power cycle (unplug/replug, or reboot) to reset, done *after* `mt76x2u`
is out of the picture, or it just gets wedged again on the next
enumeration.

Fix: `/etc/modprobe.d/xone-blacklist.conf` with `blacklist mt76x2u`, then
unplug/replug the dongle once with that in place. This machine has no
real MT76-based Wi-Fi hardware — the onboard wifi is Broadcom (`wl`
driver, PCI, see `linux66-broadcom-wl` in the package list), entirely
separate from `mt76x2u` (USB-only) — so the blacklist has no effect on
network connectivity. After the clean replug, `xone-dongle` binds with
zero register-access errors and the dongle reaches steady blinking
(waiting to pair) rather than erroring in a loop. A "MAC address ...
looks suspicious. Counterfeit adapter?" line in `dmesg` on bind is just
an `xone` heuristic warning, not an error — harmless on this hardware.

