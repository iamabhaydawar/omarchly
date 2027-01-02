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
-- focus when it appears, and left out of screen shares and
-- recordings (turn that off in Omarchly's settings). Hyprland blurs what
-- is behind it when [ui] opacity is below 1, like Omarchy's glass windows.
-- Matched by title too, so the dashboard window isn't treated as the overlay.
o.window({ class = "^dev\\.omarchly\\.Omarchly$", title = "^Omarchly$" }, {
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

-- The dashboard: a normal floating window in the middle of the screen.
-- Undetectable mode covers it too, so it opens blacked out in screen
-- shares and recordings until Omarchly applies what you chose.
o.window({ class = "^dev\\.omarchly\\.Omarchly$", title = "^Omarchly Dashboard$" }, {
  float = true,
  center = true,
  no_screen_share = true,
  size = { 1060, "min(740, monitor_h-60)" },
})

-- Undetectable mode: the overlay and the dashboard become layer surfaces
-- in this namespace, like Omarchy's own bar and menus, so they aren't in
-- the dock, the workspace indicators, the window switcher or a share
-- picker's window list. Window, tab and workspace shares leave them out
-- completely. They don't glide, so a dragged overlay stays under the mouse.
-- A whole-screen share copies the screen as it looks, so
-- Hyprland covers them with black there. Blur matches the overlay's glass.
hl.layer_rule({ match = { namespace = "^omarchly-private$" }, no_screen_share = true, blur = true, ignore_alpha = 0.2, no_anim = true })

-- "Avoid stealing focus" while detectable: the overlay is a layer surface
-- too, which can leave the keyboard alone when clicked. It shows in shares.
hl.layer_rule({ match = { namespace = "^omarchly$" }, blur = true, ignore_alpha = 0.2, no_anim = true })

-- The capture plugin (built by install.sh): whole-screen shares, recordings
-- and screenshots draw what's behind no_screen_share windows instead of a
-- black box. Window, tab and workspace shares leave them out either way.
local capture_plugin = home .. "/.local/lib/omarchly/omarchly-capture.so"
local p = io.open(capture_plugin, "r")
if p then
  p:close()
  hl.plugin.load(capture_plugin)
end

-- Keys. SUPER + ALT + these are free in Omarchy's defaults. Change them in
-- the dashboard (Settings > Keybinds), which writes
-- ~/.config/omarchly/keybinds.conf; "none" turns one off.
local keys = {
  { "toggle", "SUPER + ALT + backslash", "Omarchly: show or hide", "toggle" },
  { "assist", "SUPER + ALT + A", "Omarchly: assist now", "assist" },
  { "ask", "SUPER + ALT + Q", "Omarchly: ask a question", "ask" },
  { "voice", "SUPER + ALT + V", "Omarchly: dictate a question", "voice toggle" },
  { "listen", "SUPER + ALT + M", "Omarchly: start or stop the session", "listen toggle" },
  { "region", "SUPER + ALT + R", "Omarchly: ask about a screen region", "screen --region" },
  { "notes", "SUPER + ALT + period", "Omarchly: meeting notes", "notes" },
  { "clear", "SUPER + ALT + N", "Omarchly: new session", "clear" },
  { "dashboard", "SUPER + ALT + D", "Omarchly: dashboard", "dashboard" },
  -- No default key: pick one in Settings > Keybinds.
  { "palette", "none", "Omarchly: command palette", "palette" },
  { "pause", "none", "Omarchly: pause or resume the session", "pause toggle" },
  { "live", "none", "Omarchly: live answers on or off", "live toggle" },
  { "detectable", "none", "Omarchly: detectable / undetectable", "detectable toggle" },
  { "clickthrough", "none", "Omarchly: click-through on or off", "clickthrough toggle" },
  { "panic", "none", "Omarchly: hide everything now", "panic" },
}

local custom = {}
local conf = io.open(home .. "/.config/omarchly/keybinds.conf", "r")
if conf then
  for line in conf:lines() do
    local id, combo = line:match("^%s*([%w_]+)%s*=%s*(.-)%s*$")
    if id and combo ~= "" and not line:match("^%s*#") then
      custom[id] = combo
    end
  end
  conf:close()
end

for _, k in ipairs(keys) do
  local combo = custom[k[1]] or k[2]
  if combo:lower() ~= "none" then
    o.bind(combo, k[3], run(k[4]))
  end
end

-- Start hidden at login so the first shortcut is instant. The dashboard's
-- "Open Omarchly when you log in" switch creates or removes this marker.
local marker = io.open(home .. "/.config/omarchly/no-autostart", "r")
if marker then
  marker:close()
else
  o.launch_on_start(omarchly .. " --background")
end
