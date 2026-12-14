# kolos-desktop

Minimal Hyprland-only replacement for upstream `pocknix-desktop` +
`pocknix-desktop-select`. Written after removing the Plasma/Plasma Mobile
flavour packages (and `pocknix-desktop` along with them, as a dependency-chain
side effect) broke pocknix-session's "switch to desktop" action: with the
launcher binary gone, `pocknix-session` fast-failed three times and fell back
to game mode every time.

Upstream `pocknix-desktop` is deliberately DE-neutral: it supports switching
between Plasma, Plasma Mobile, GNOME, COSMIC, and Hyprland, with auto-switch
on external-display hotplug between the two Plasma flavours, KDE touchscreen
output mapping, and per-DE app-list hiding. None of that applies once Hyprland
is the only desktop on the device, so this is a from-scratch trim rather than
a patched copy.

## Files

- `pocknix-desktop` — installed as `/usr/bin/pocknix-desktop`. **Name is not
  negotiable**: `pocknix-session` (upstream, not forked here) hardcodes
  `command -v pocknix-desktop` to find the desktop-mode launcher, and
  `steamos-session-select`/`session-select.sh` hardcode the PID file path
  `$XDG_RUNTIME_DIR/pocknix-desktop.pid`. Renaming either would mean also
  patching `pocknix-session`, which risks silent reverts on its next package
  update.
- `kolos-desktop-select` — installed as `/usr/bin/kolos-desktop-select`. Free
  to name; nothing upstream looks for this literal name except our own
  `pocknix-desktop`. Supports `current` and `list`; always resolves to
  `hyprland` if `/usr/share/wayland-sessions/hyprland.desktop` is usable,
  errors otherwise. No picker state file, no `auto`/`watch`/`reset` — there's
  only ever one choice.

## Dropped vs. upstream `pocknix-desktop`

- Plasma/Plasma Mobile/GNOME/COSMIC flavour resolution and the `auto`
  external-display switch (`pocknix-desktop-select`'s `resolve()`,
  `auto_pick()`, `watch_displays()`, `offer()`).
- KDE touchscreen-to-output mapping via `kwriteconfig6`.
- The KDE `qdbus6 org.kde.Shutdown` logout path in `end_session()`.
- `PLASMA_DEFAULT_SHELL`/`QT_QUICK_CONTROLS_MOBILE` env unsetting.
- Per-DE app-list hiding (`hide_other_apps`) — irrelevant with a single DE.
- The `pocknix-desktop-watch` systemd unit for hotplug notifications.
- `/usr/lib/pocknix/desktop.d/*.sh` pre-start hook sourcing.

Flathub seeding, font-cache pruning, and `return-to-gamemode.desktop` are
intentionally **not** reimplemented here — out of scope per the "just the
launcher + picker" decision; upstream's versions still work standalone if
wanted later (see `pocknix-os-src/packages/shared/pocknix-desktop/` on rp6
for reference, cloned from https://github.com/shuuri-labs/pocknix-os).

## Install

```
./install.sh
```

Needs sudo (copies into `/usr/bin` with root ownership, mode 755).
