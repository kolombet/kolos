# kolos-vdagent

Clipboard sharing between a SPICE virtual machine and its host, for a Wayland
desktop with no GTK and no X11. Written for kolos running in UTM on a Mac; it
works with any SPICE host (virt-manager, `qemu -spice`, ...).

It replaces `spice-vdagent`, whose session agent needs X11 and GTK3, so it
can't run on kolos (no GTK, Xwayland off).

## What it does

- **Clipboard, both ways.** Copy on the host, paste in the VM, and the
  reverse. Text and images (PNG, BMP, TIFF, JPEG).
- **The pointer, because it has to.** While an agent is connected, the SPICE
  server stops moving the VM's virtual tablet and sends pointer positions to
  the agent instead. An agent that only does the clipboard freezes the mouse.
  kolos-vdagent replays them (movement, buttons, wheel) through a Wayland
  virtual pointer.

What it doesn't do (spice-vdagent does): resize the VM display to the host
window, file drag-and-drop, sharing the primary selection (middle-click
paste), audio volume sync.

## How it works

```
 host (UTM)                     VM
 ┌──────────────┐   virtio    ┌───────────────────────────┐
 │ SPICE client │◄──serial───►│ kolos-vdagent (your user) │
 └──────────────┘    port     │   ext-data-control-v1  ───┼──► clipboard
                              │   wlr-virtual-pointer  ───┼──► pointer
                              └───────────────────────────┘
```

- **One process, running as you.** spice-vdagent has two parts: a root
  daemon (`spice-vdagentd`) that owns the virtio port, and a per-session X11
  agent. kolos-vdagent speaks the SPICE agent protocol (`src/protocol.rs`)
  directly on `/dev/virtio-ports/com.redhat.spice.0`. A udev rule gives the
  logged-in user access to that port.
- **Clipboard through `ext-data-control-v1`,** the Wayland protocol that
  clipboard managers use, so it needs no window and no keyboard focus. Its
  own clipboard offers include the marker type `application/x-kolos-vdagent`,
  so it can tell its own selection from one made by a guest app.
- **Data moves only on paste.** A host copy sends the VM just the list of
  available types. The data is fetched when a VM app pastes, then cached
  until the host clipboard changes. A VM copy works the same way in the other
  direction. Line endings are converted by the host side.
- **Pointer through `wlr-virtual-pointer`** (`src/pointer.rs`), so it needs
  no root and no `/dev/uinput`. It creates one virtual pointer per SPICE
  display, tied to the matching output. If the compositor doesn't offer that
  protocol, kolos-vdagent refuses to start rather than freeze the mouse.
- **Safe to start everywhere.** On real hardware the port doesn't exist and
  it exits right away with status 0. While no SPICE client is connected, it
  checks the port once a second.

Requirements: a Wayland compositor with `ext-data-control-v1` and
`wlr-virtual-pointer` (Hyprland has both), and a VM with a SPICE agent
channel (UTM's QEMU backend has one; Apple Virtualization VMs don't).

## Install

`hyprland/restore.sh` and `restore-safe.sh` do all of this. By hand:

```sh
cargo build --release --manifest-path vdagent/Cargo.toml
install -Dm755 vdagent/target/release/kolos-vdagent ~/.local/bin/kolos-vdagent

# as root: lets the logged-in user open the SPICE port
bash vdagent/install-udev-rule.sh
```

`install-udev-rule.sh` installs `hyprland/system/70-kolos-vdagent.rules`,
which tags the port `uaccess` so logind grants the seat user access. Check
with `getfacl /dev/vport*p*`: it should show `user:<you>:rw-`.

**Remove spice-vdagent** (`pacman -Rns spice-vdagent`). Only one process can
open the port, and that package's udev rule starts `spice-vdagentd`, which
takes it first.

Hyprland starts it at login from `autostart.lua`.

## Running and debugging

```sh
pkill -x kolos-vdagent; kolos-vdagent &          # restart
RUST_LOG=debug kolos-vdagent                     # log every protocol message
```

Pointer updates are left out of the debug log: they arrive dozens of times a
second.

| Message | Meaning |
|---|---|
| `... not present, not a SPICE guest; exiting` | No SPICE port: real hardware, or the VM has no agent channel. |
| `Permission denied. Install 70-kolos-vdagent.rules ...` | The udev rule is missing, or you haven't logged in again since installing it. |
| `Device or resource busy. Another agent has it ...` | kolos-vdagent is already running, or `spice-vdagentd` holds the port. |
| `SPICE client attached` / `detached` | The host viewer connected or went away. |
| `host clipboard changed: types [1]` | The host copied text (`1` = text, `2` = PNG). |
| `guest clipboard changed: types [...]` | A VM app copied, and the host was told. |

The host sends only clipboard changes made while the agent is connected. If
you copied on the host before kolos-vdagent started (or restarted), copy
again.

If the mouse freezes in the VM, kill kolos-vdagent: the SPICE server hands
the pointer back to the virtual tablet as soon as the agent disconnects.

## Files

- `src/main.rs`: event loop, virtio port, clipboard in both directions
- `src/protocol.rs`: SPICE agent message framing (`vd_agent.h`), with a test
- `src/pointer.rs`: pointer state replayed through the virtual pointer
- `install-udev-rule.sh`: installs the udev rule (run as root)
- `../hyprland/system/70-kolos-vdagent.rules`: the udev rule
