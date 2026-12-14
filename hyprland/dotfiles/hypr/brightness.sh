#!/usr/bin/env bash
# Usage: brightness.sh up|down [percent]   (default step 5%)
# Writes the backlight sysfs node directly (needs the 'video' group); falls back to
# brightnessctl (logind, no group needed) where that write isn't allowed.
dev=$(ls -d /sys/class/backlight/* | head -n1)
max=$(<"$dev/max_brightness"); cur=$(<"$dev/brightness")
step=$(( max * ${2:-5} / 100 ))
case "$1" in
  up)   new=$(( cur + step )) ;;
  down) new=$(( cur - step )) ;;
  *) echo "usage: $0 up|down [percent]" >&2; exit 1 ;;
esac
min=$(( max / 100 )); (( min < 1 )) && min=1   # never go fully black
(( new > max )) && new=$max
(( new < min )) && new=$min
# A switched-off panel (internal-panel-off.py) stores the value but reports EINVAL, so a failed
# write isn't fatal; only a missing permission is worth retrying through brightnessctl.
if ! echo "$new" 2>/dev/null > "$dev/brightness" && [ ! -w "$dev/brightness" ] && command -v brightnessctl >/dev/null; then
    brightnessctl -q -d "${dev##*/}" set "$new"
fi
pct=$(( new * 100 / max ))
"$(dirname "$0")/toast.sh" brightness "$pct"
