#!/bin/bash
WALLDIR="$HOME/.config/hypr/wallpapers"

mapfile -t walls < <(find "$WALLDIR" -type f \( -name '*.jpg' -o -name '*.png' -o -name '*.jpeg' -o -name '*.jxl' -o -name '*.webp' \) | shuf)

mapfile -t monitors < <(hyprctl monitors -j | python3 -c "import sys,json; [print(m['name']) for m in json.load(sys.stdin)]")

killall swaybg 2>/dev/null
sleep 0.3

args=()
for i in "${!monitors[@]}"; do
    wp="${walls[$((i % ${#walls[@]}))]}"
    args+=(-o "${monitors[$i]}" -i "$wp" -m fill)
done

# The session hands an ambient capability (cap_wake_alarm) to everything it starts. bwrap, which
# swaybg's image loader runs in, refuses to start with one, and swaybg then shows plain black.
setpriv --ambient-caps=-all swaybg "${args[@]}" &disown
