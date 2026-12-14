-- See https://wiki.hypr.land/Configuring/Basics/Autostart/
-- hyprland.start fires once per session (not on `hyprctl reload`), matching
-- the old exec-once semantics.
hl.on("hyprland.start", function()
    hl.exec_cmd("kolos-bar & kolos-vdagent & ~/.config/hypr/randomwallpaper.sh & ~/.config/hypr/wallpaper-hotplug.py & hyprctl setcursor " .. cursor_theme .. " 24")
    -- Pocknix handhelds: controller shortcuts off InputPlumber's virtual pad (needs python-evdev).
    if is_pocknix then
        hl.exec_cmd("~/.config/hypr/gamepad-shortcuts.py")
    end
    -- RP6: turn the AMOLED panel off while an external monitor is connected (burn-in).
    if is_rp6 then
        hl.exec_cmd("~/.config/hypr/internal-panel-off.py")
    end
    -- Uncomment to autostart the NetworkManager tray applet:
    -- hl.exec_cmd("nm-applet &")

    hl.exec_cmd("hypridle")
    hl.exec_cmd("hyprsunset")
end)
