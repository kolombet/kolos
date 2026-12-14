-- Set programs that you use.
-- Not `local`: bindings.lua requires() this file and reads these as
-- globals, the same role $terminal/$fm/$menu/$apps/$browser/$editor
-- played in the old hyprlang syntax.
-- oxy-term (~/oxy-term, the kolos-side Oxy terminal) where it's installed, foot otherwise.
local oxy_term = os.getenv("HOME") .. "/.local/bin/oxy-term"
local f = io.open(oxy_term)
if f then f:close() terminal = oxy_term else terminal = "foot" end
fm = "cosmic-files"
menu = "kolos-launcher"
apps = "fuzzel"
browser = "brave-origin"
editor = "subl"
