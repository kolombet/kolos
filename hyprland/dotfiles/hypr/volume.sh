#!/bin/bash
# Usage: volume.sh up|down [percent]   (default step 5%)
# Called by bindings.lua's XF86AudioLowerVolume/RaiseVolume and by
# gamepad-shortcuts.py (Select+D-pad Left/Right), then shows the kolos-osd pill.
#
# Per-sink cap: the audible range isn't the same fraction of PipeWire's
# software volume scale on every output. The Sony wireless USB headset's
# analog amp maxes out by ~0.10, while the built-in speaker/headphone jack
# (CS4208, after the model=mbp11 kernel fixup - see ~/sound-doc.md) uses the
# full 0.0-1.0 range. The step and the shown percentage are both relative to
# that cap, so 100% is "as loud as this output gets". kolos-bar's stats.rs
# volume() must use the same per-sink cap to rescale its displayed percentage.
SONY_HEADSET_SINK="alsa_output.usb-Sony_Interactive_Entertainment_Wireless_Headset-00.analog-stereo"

cap=1.0
if command -v pactl >/dev/null && [ "$(pactl get-default-sink)" = "$SONY_HEADSET_SINK" ]; then
    cap=0.10
fi

step=$(awk -v s="${2:-5}" -v c="$cap" 'BEGIN { printf "%.4f", s * c / 100 }')
case "$1" in
    up)   wpctl set-mute @DEFAULT_AUDIO_SINK@ 0; wpctl set-volume -l "$cap" @DEFAULT_AUDIO_SINK@ "$step+" ;;
    down) wpctl set-volume -l "$cap" @DEFAULT_AUDIO_SINK@ "$step-" ;;
    *) echo "usage: volume.sh up|down [percent]" >&2; exit 1 ;;
esac

pct=$(wpctl get-volume @DEFAULT_AUDIO_SINK@ | awk -v c="$cap" '/MUTED/ {print 0; exit} {p = $2 / c * 100 + 0.5; if (p > 100) p = 100; printf "%d", p}')
"$(dirname "$0")/toast.sh" volume "$pct"
