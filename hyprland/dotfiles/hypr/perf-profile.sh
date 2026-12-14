#!/usr/bin/env bash
# Usage: perf-profile.sh up|down|Performance|Balanced|Powersave
# Steps the Pocknix power profile (pocknix-perfd, the same setting as Steam's QAM) and shows it in
# the kolos-osd pill. perfd saves the choice in /var/lib/pocknix/perfd.state, so it survives reboots.
# Bound to Guide+D-pad Up/Down (gamepad-shortcuts.py) and Mod+Shift+Up/Down (bindings.lua).
ORDER=(Powersave Balanced Performance)
LEVEL=(33 66 100)

current=$(pocknix-perf profile 2>/dev/null)
idx=-1
for i in "${!ORDER[@]}"; do [ "${ORDER[$i]}" = "$current" ] && idx=$i; done

case "$1" in
  up)   target=$(( idx < 0 ? 2 : (idx < 2 ? idx + 1 : 2) )) ;;
  down) target=$(( idx < 0 ? 0 : (idx > 0 ? idx - 1 : 0) )) ;;
  *)    target=-1; for i in "${!ORDER[@]}"; do [ "${ORDER[$i]}" = "$1" ] && target=$i; done ;;
esac
[ "$target" -ge 0 ] || { echo "usage: $0 up|down|${ORDER[*]// /|}" >&2; exit 2; }

[ "$target" -ne "$idx" ] && pocknix-perf profile "${ORDER[$target]}" >/dev/null
setsid -f kolos-osd power "${LEVEL[$target]}" >/dev/null 2>&1
