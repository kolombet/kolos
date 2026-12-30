local mainMod = "SUPER"

hl.bind(mainMod .. " + Return", hl.dsp.exec_cmd(terminal .. " --working-directory=\"$(~/.config/hypr/terminal-cwd.sh)\""))
hl.bind(mainMod .. " + SHIFT + B", hl.dsp.exec_cmd(browser))
hl.bind(mainMod .. " + B", hl.dsp.exec_cmd("pkill -RTMIN+1 -x kolos-bar")) -- hide/show the bar (it stays running)
hl.bind(mainMod .. " + E", hl.dsp.exec_cmd(editor))
hl.bind(mainMod .. " + Z", hl.dsp.exec_cmd("zed"))
hl.bind(mainMod .. " + Y", hl.dsp.exec_cmd(fm))
hl.bind(mainMod .. " + BackSpace", hl.dsp.window.close())
hl.bind(mainMod .. " + SHIFT + E", hl.dsp.exit()) -- logout: end the Hyprland session
hl.bind(mainMod .. " + F", hl.dsp.window.float({ action = "toggle" }))
hl.bind(mainMod .. " + T", hl.dsp.exec_cmd("~/.config/hypr/tile.sh"))
hl.bind(mainMod .. " + D", hl.dsp.exec_cmd(menu))
hl.bind(mainMod .. " + S", hl.dsp.window.pseudo()) -- dwindle
hl.bind(mainMod .. " + X", hl.dsp.layout("togglesplit")) -- dwindle only
-- Switch tiling between dwindle (binary splits, Mod+X flips one) and master (one main window,
-- the rest stacked beside it). Global, not per workspace; `hyprctl reload` goes back to dwindle.
hl.bind(mainMod .. " + SHIFT + X", function()
    local layout = hl.get_config("general.layout") == "master" and "dwindle" or "master"
    hl.config({ general = { layout = layout } })
end)
hl.bind(mainMod .. " + grave", hl.dsp.exec_cmd("pkill -x kolos-keys || kolos-keys")) -- toggle cheatsheet (keys/)
hl.bind(mainMod .. " + slash", hl.dsp.exec_cmd("pkill -x kolos-keys || kolos-keys")) -- same, fallback if the host captures Mod+grave
-- Bound to the XF86 keysym, not "F1": hid_apple's fnmode=1 makes the bare
-- key send XF86MonBrightnessDown unconditionally, Super held or not, so
-- "SUPER + F1" would never fire there. See AGENTS.md.
hl.bind(mainMod .. " + XF86MonBrightnessDown", hl.dsp.exec_cmd("pkill -x kolos-keys || kolos-keys")) -- same, F1 = traditional help key
hl.bind(mainMod .. " + F1", hl.dsp.exec_cmd("pkill -x kolos-keys || kolos-keys")) -- same, on keyboards that send a real F1
hl.bind(mainMod .. " + A", hl.dsp.exec_cmd("$HOME/oxy-os/tools/desktop.sh")) -- oxy-os as a fullscreen window, no gamescope (oxy-os/tools/preview.sh is the gamescope-wrapped one)
-- Focus mode: hide the bar and maximize the focused window without a border (the app isn't told it's fullscreen); pressed again on that
-- window, everything comes back. kolos-bar hides on SIGUSR1 and shows on SIGUSR2 (explicit, so it can't get out of step), staying alive.
-- Global so `hyprctl repl 'kolos_focus_mode()'` can drive it too.
function kolos_focus_mode()
    local w = hl.get_active_window()
    if not w then return end
    local win = "address:" .. w.address
    if w.fullscreen == 1 then
        hl.dispatch(hl.dsp.window.fullscreen({ mode = "maximized", window = win }))
        hl.dispatch(hl.dsp.window.set_prop({ prop = "border_size", value = "unset", window = win }))
        hl.exec_cmd("pkill -USR2 -x kolos-bar")
    else
        if w.fullscreen ~= 0 then hl.dispatch(hl.dsp.window.fullscreen({ window = win })) end -- leave real fullscreen first
        hl.exec_cmd("pkill -USR1 -x kolos-bar")
        hl.dispatch(hl.dsp.window.set_prop({ prop = "border_size", value = 0, window = win }))
        hl.dispatch(hl.dsp.window.fullscreen({ mode = "maximized", window = win }))
    end
end
hl.bind(mainMod .. " + G", kolos_focus_mode)
hl.bind(mainMod .. " + SHIFT + G", hl.dsp.window.fullscreen()) -- real fullscreen (covers the bar; the app is told)


hl.bind(mainMod .. " + Tab", hl.dsp.window.cycle_next())
hl.bind(mainMod .. " + Tab", hl.dsp.window.alter_zorder({ mode = "top" }))
hl.bind(mainMod .. " + SHIFT + Tab", hl.dsp.window.cycle_next({ previous = true }))
hl.bind(mainMod .. " + SHIFT + Tab", hl.dsp.window.alter_zorder({ mode = "top" }))

-- Move focus - three redundant key schemes mapped to the same four
-- directions, since this host intercepts some Mod+<letter> combos and
-- which ones varies by host/keyboard (Mod+O turned out captured too, on
-- top of the originally-reported Mod+Q/W/H/L - see "Host-captured
-- shortcuts never get bound" in docs/user-stories.md, updated to match).
-- Arrow keys are the safe baseline; U/I/P and H/J/K/L are kept as extra
-- muscle-memory options, accepting that any given one of them may turn out
-- to be captured on a given host and simply not fire.
local focusKeys = {
    { key = "Left",  direction = "left" },
    { key = "Right", direction = "right" },
    { key = "Up",    direction = "up" },
    { key = "Down",  direction = "down" },
    { key = "U", direction = "left" },
    { key = "P", direction = "right" },
    { key = "I", direction = "down" },
    { key = "H", direction = "left" },
    { key = "L", direction = "right" },
    { key = "J", direction = "down" },
    { key = "K", direction = "up" },
}

for _, f in ipairs(focusKeys) do
    hl.bind(mainMod .. " + " .. f.key, hl.dsp.focus({ direction = f.direction }))
    -- Raise the newly-focused floating window to the top of the stack -
    -- movefocus doesn't restack on its own (unlike a mouse click, which
    -- raises automatically). Two hl.bind() calls on the same combo both
    -- fire, same trick the old hyprlang config relied on with two `bind =`
    -- lines on one key.
    hl.bind(mainMod .. " + " .. f.key, hl.dsp.window.alter_zorder({ mode = "top" }))
end

-- Switch workspaces with mainMod + [0-9]
-- Move active window to a workspace with mainMod + SHIFT + [0-9]
for i = 1, 10 do
    local key = i % 10 -- 10 maps to key 0
    hl.bind(mainMod .. " + " .. key, hl.dsp.focus({ workspace = i }))
    hl.bind(mainMod .. " + SHIFT + " .. key, hl.dsp.window.move({ workspace = i }))
end

-- Scroll through existing workspaces with mainMod + scroll (disabled)
-- hl.bind(mainMod .. " + mouse_down", hl.dsp.focus({ workspace = "e+1" }))
-- hl.bind(mainMod .. " + mouse_up", hl.dsp.focus({ workspace = "e-1" }))

hl.bind(mainMod .. " + R", hl.dsp.exec_cmd("~/.config/hypr/float.sh"))

-- N was freed when the nvim launcher bind was dropped.
hl.bind(mainMod .. " + N", hl.dsp.submap("resize"))

hl.define_submap("resize", function()
    hl.bind("H", hl.dsp.window.resize({ x = -50, y = 0, relative = true }))
    hl.bind("L", hl.dsp.window.resize({ x = 50, y = 0, relative = true }))
    hl.bind("K", hl.dsp.window.resize({ x = 0, y = -50, relative = true }))
    hl.bind("J", hl.dsp.window.resize({ x = 0, y = 50, relative = true }))
    hl.bind("Return", hl.dsp.submap("reset"))
    hl.bind("Escape", hl.dsp.submap("reset"))
end)

hl.bind(mainMod .. " + M", hl.dsp.submap("move"))

hl.define_submap("move", function()
    hl.bind("H", hl.dsp.window.move({ x = -50, y = 0, relative = true }))
    hl.bind("L", hl.dsp.window.move({ x = 50, y = 0, relative = true }))
    hl.bind("K", hl.dsp.window.move({ x = 0, y = -50, relative = true }))
    hl.bind("J", hl.dsp.window.move({ x = 0, y = 50, relative = true }))
    hl.bind("Return", hl.dsp.submap("reset"))
    hl.bind("Escape", hl.dsp.submap("reset"))
end)

-- Move/resize windows with mainMod + LMB/RMB and dragging
hl.bind(mainMod .. " + mouse:272", hl.dsp.window.drag(), { mouse = true })
hl.bind(mainMod .. " + mouse:273", hl.dsp.window.resize(), { mouse = true })

-- Top-row media keys, bare (no Fn) - see "Function keys as media keys
-- (macOS-style)" in AGENTS.md for why this needs hid_apple's fnmode=1 to
-- send XF86* keysyms here instead of literal F1-F12.
-- Screen brightness goes through brightness.sh, which shows the kolos-osd
-- pill; Mod+F5/F6 do the same on keyboards without brightness keys.
hl.bind("XF86MonBrightnessDown", hl.dsp.exec_cmd("~/.config/hypr/brightness.sh down"), { locked = true, repeating = true })
hl.bind("XF86MonBrightnessUp", hl.dsp.exec_cmd("~/.config/hypr/brightness.sh up"), { locked = true, repeating = true })
hl.bind(mainMod .. " + F5", hl.dsp.exec_cmd("~/.config/hypr/brightness.sh down"), { locked = true, repeating = true })
hl.bind(mainMod .. " + F6", hl.dsp.exec_cmd("~/.config/hypr/brightness.sh up"), { locked = true, repeating = true })
hl.bind("XF86KbdBrightnessDown", hl.dsp.exec_cmd("brightnessctl --device='smc::kbd_backlight' set 10%-"), { repeating = true })
hl.bind("XF86KbdBrightnessUp", hl.dsp.exec_cmd("brightnessctl --device='smc::kbd_backlight' set +10%"), { repeating = true })
hl.bind("XF86AudioMute", hl.dsp.exec_cmd("wpctl set-mute @DEFAULT_AUDIO_SINK@ toggle"))
-- The audible range isn't the same fraction of PipeWire's volume scale on
-- every output (the Sony wireless USB headset's amp maxes out by ~10%; the
-- built-in speaker/headphone jack uses the full range) - volume.sh picks
-- the right cap per sink. kolos-bar's stats.rs volume() mirrors the same
-- per-sink logic to rescale its displayed VOL percent to match.
hl.bind("XF86AudioLowerVolume", hl.dsp.exec_cmd("~/.config/hypr/volume.sh down"), { repeating = true })
hl.bind("XF86AudioRaiseVolume", hl.dsp.exec_cmd("~/.config/hypr/volume.sh up"), { repeating = true })

-- Pocknix handhelds (is_pocknix, envs.lua).
if is_pocknix then
    -- Leave Hyprland for Pocknix's full Steam game-mode session (closes every open app).
    -- Steam's power menu > Switch to Desktop comes back.
    hl.bind(mainMod .. " + SHIFT + S", hl.dsp.exec_cmd("steamos-session-select gamescope"))
    -- Power profile (pocknix-perfd, same as Steam's QAM): Mod+Shift+Up faster, Mod+Shift+Down slower.
    -- Mirrors the controller's Guide+D-pad Up/Down (same script); shows the kolos-osd pill.
    hl.bind(mainMod .. " + SHIFT + Up", hl.dsp.exec_cmd("~/.config/hypr/perf-profile.sh up"), { locked = true })
    hl.bind(mainMod .. " + SHIFT + Down", hl.dsp.exec_cmd("~/.config/hypr/perf-profile.sh down"), { locked = true })
end
