-- Omarchly: window rules and keybindings for Omarchy 4 (Hyprland Lua config).
-- install.sh copies this to ~/.config/hypr/omarchly.lua and loads it from
-- ~/.config/hypr/hyprland.lua. Edit freely; reinstalling keeps a backup.

local home = os.getenv("HOME") or ""
local omarchly = home .. "/.local/bin/omarchly"
local f = io.open(omarchly, "r")
if f then
  f:close()
else
  omarchly = "omarchly" -- installed system-wide
end
local function run(args)
  return omarchly .. " " .. args
end

-- The overlay: floating, on every workspace, top-centre, never stealing
-- focus when it appears, and drawn as a black box in screen shares and
-- recordings (turn that off in Omarchly's settings). Hyprland blurs what
-- is behind it when [ui] opacity is below 1, like Omarchy's glass windows.
o.window("^dev\\.omarchly\\.Omarchly$", {
  float = true,
  pin = true,
  no_initial_focus = true,
  no_screen_share = true,
  no_shadow = true,
  no_dim = true,
  border_size = 0,
  rounding = 0,
  opacity = "1.0 override 1.0 override",
  move = { "(monitor_w/2-window_w/2)", "(monitor_h*0.03)" },
})

-- Keys. SUPER + ALT + these are free in Omarchy's defaults.
o.bind("SUPER + ALT + backslash", "Omarchly: show or hide", run("toggle"))
o.bind("SUPER + ALT + A", "Omarchly: assist now", run("assist"))
o.bind("SUPER + ALT + Q", "Omarchly: ask a question", run("ask"))
o.bind("SUPER + ALT + V", "Omarchly: dictate a question", run("voice toggle"))
o.bind("SUPER + ALT + M", "Omarchly: start or stop listening", run("listen toggle"))
o.bind("SUPER + ALT + R", "Omarchly: ask about a screen region", run("screen --region"))
o.bind("SUPER + ALT + period", "Omarchly: meeting notes", run("notes"))
o.bind("SUPER + ALT + N", "Omarchly: new session", run("clear"))

-- Start hidden at login so the first shortcut is instant.
o.launch_on_start(omarchly .. " --background")
