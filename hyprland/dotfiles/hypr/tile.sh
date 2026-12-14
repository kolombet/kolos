#!/bin/bash
WORKSPACE=$(hyprctl activeworkspace -j | jq '.id')
STATEFILE="/tmp/hypr_float_ws_$WORKSPACE"

# Save current positions/sizes before tiling
# Skip swallowed (hidden) terminals: dispatching on them can crash Hyprland.
hyprctl clients -j | jq -c "[.[].swallowing] as \$s | .[] | select(.workspace.id == $WORKSPACE and (.hidden | not)) | select(.address as \$a | \$s | index(\$a) | not) | {address, x: .at[0], y: .at[1], w: .size[0], h: .size[1]}" > "$STATEFILE"

# Tile all floating windows
LUA=""
while read -r win; do
    addr=$(echo "$win" | jq -r '.address')
    floating=$(hyprctl clients -j | jq -r ".[] | select(.address == \"$addr\") | .floating")
    if [ "$floating" = "true" ]; then
        LUA+="hl.dispatch(hl.dsp.window.float({ action = 'toggle', window = 'address:$addr' }));"
    fi
done < "$STATEFILE"

[ -n "$LUA" ] && hyprctl repl "$LUA return 'ok'"
