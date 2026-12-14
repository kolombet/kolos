#!/usr/bin/env bash
# Usage: brightness.sh up|down [percent]   (default step 5%)
# Writes the backlight sysfs node directly (user is in the 'video' group).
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
echo "$new" > "$dev/brightness"
pct=$(( new * 100 / max ))
"$(dirname "$0")/toast.sh" "Brightness" "$pct"
