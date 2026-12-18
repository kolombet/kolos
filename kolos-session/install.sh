#!/bin/bash
# Run with sudo: installs /usr/bin/kolos-session and a pocknix-session.service drop-in that starts it instead of the package's supervisor.
# Takes effect the next time the service starts (reboot); nothing is restarted now. Undo: sudo rm /etc/systemd/system/pocknix-session.service.d/kolos.conf
# and daemon-reload; the package's own supervisor is untouched (the oxy case in it, from oxy-os/tools/install-session.sh, still works as before).
set -eu
[ "$(id -u)" = 0 ] || { echo "run with sudo" >&2; exit 1; }
here=$(dirname "$(readlink -f "$0")")
install -m 755 -o root -g root "${here}/kolos-session" /usr/bin/kolos-session
d=/etc/systemd/system/pocknix-session.service.d
mkdir -p "${d}"
cat > "${d}/kolos.conf" <<'EOF'
[Service]
ExecStart=
ExecStart=/usr/bin/setpriv --inh-caps=-all --ambient-caps=-all /usr/bin/kolos-session
EOF
systemctl daemon-reload
echo "installed: pocknix-session.service runs /usr/bin/kolos-session from the next start (reboot)"
