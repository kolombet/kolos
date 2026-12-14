-- See https://wiki.hypr.land/Configuring/Advanced-and-Cool/Environment-variables/

hl.env("XCURSOR_SIZE", "24")
hl.env("HYPRCURSOR_SIZE", "24")
hl.env("XDG_CURRENT_DESKTOP", "Hyprland")
-- Bibata where it's installed (AUR-only, so not on Pocknix), else Adwaita: a theme that isn't
-- installed leaves no pointer image to load.
local function has_cursor_theme(name)
    for _, dir in ipairs({ os.getenv("HOME") .. "/.local/share/icons/", "/usr/share/icons/" }) do
        local f = io.open(dir .. name .. "/cursors/left_ptr")
        if f then f:close() return true end
    end
    return false
end
cursor_theme = "Adwaita"
for _, name in ipairs({ "Bibata-Modern-Classic" }) do
    if has_cursor_theme(name) then cursor_theme = name break end
end
hl.env("XCURSOR_THEME", cursor_theme)

-- kolos-bar, kolos-keys, kolos-launcher and kolos-osd live in ~/.local/bin; a session not started from a zsh
-- login (a display manager, Pocknix's desktop picker) never reads ~/.zshenv's PATH.
hl.env("PATH", os.getenv("HOME") .. "/.local/bin:" .. (os.getenv("PATH") or "/usr/bin"))

-- Same as ~/.zshenv, for bash shells and apps a zsh login never started: unlock SSH keys through
-- ssh-agent.socket and kolos-askpass (see kolos AGENTS.md, "SSH key passphrase prompt").
hl.env("SSH_AUTH_SOCK", (os.getenv("XDG_RUNTIME_DIR") or "/run/user/1001") .. "/ssh-agent.socket")
hl.env("SSH_ASKPASS", "/usr/local/bin/kolos-askpass")

local function dt_model()
    local f = io.open("/sys/firmware/devicetree/base/model")
    if not f then return "" end
    local m = f:read("*a") or ""
    f:close()
    return m
end
-- Device flags, also used by autostart.lua and bindings.lua. is_rp6: the Retroid Pocket 6's own
-- hardware (its DSI-1 panel). is_pocknix: anything from the Pocknix OS itself (InputPlumber's
-- virtual pad, pocknix-perf power profiles, Steam game mode), on whichever handheld runs it.
is_rp6 = dt_model():find("Retroid Pocket 6", 1, true) ~= nil
local function os_release()
    local f = io.open("/etc/os-release")
    if not f then return "" end
    local r = f:read("*a") or ""
    f:close()
    return r
end
is_pocknix = os_release():find('NAME="Pocknix', 1, true) ~= nil
