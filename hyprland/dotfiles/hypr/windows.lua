-- See https://wiki.hypr.land/Configuring/Basics/Window-Rules/ for more

-- New windows open floating by default, not tiled
hl.window_rule({
    name = "float-by-default",
    match = { class = ".*" },
    float = true,
    -- Fractions of the monitor, so windows scale with the screen.
    -- The bottom gets the larger margin because the bar sits there.
    size = "monitor_w*0.9 monitor_h*0.85",
    move = "monitor_w*0.05 monitor_h*0.05",
})

-- oxy-os (Mod+A, ~/oxy-os/tools/desktop.sh) runs directly under Hyprland,
-- no gamescope: fullscreen it, the engine scales its 1280x720 scene to the window.
hl.window_rule({
    name = "oxy-os-fullscreen",
    match = { title = "^Oxy Terminal$" },
    fullscreen = true,
})

hl.window_rule({
    name = "suppress-maximize",
    match = { class = ".*" },
    suppress_event = "maximize", -- You'll probably like this.
})

