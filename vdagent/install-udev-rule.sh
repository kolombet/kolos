#!/usr/bin/env bash
# Installs the udev rule that lets the logged-in user open the SPICE agent
# port (see "VM clipboard sharing" in CLAUDE.md). Run as root:
#   bash vdagent/install-udev-rule.sh
set -euo pipefail

if [[ "$(id -u)" != "0" ]]; then
    echo "Run as root." >&2
    exit 1
fi

RULE="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)/hyprland/system/70-kolos-vdagent.rules"

install -Dm644 "$RULE" /etc/udev/rules.d/70-kolos-vdagent.rules
udevadm control --reload
udevadm trigger --action=change --subsystem-match=virtio-ports
udevadm settle

echo "Installed /etc/udev/rules.d/70-kolos-vdagent.rules"
if [[ -e /dev/virtio-ports/com.redhat.spice.0 ]]; then
    getfacl -p "$(readlink -f /dev/virtio-ports/com.redhat.spice.0)"
else
    echo "No SPICE port on this machine; the rule does nothing here."
fi
