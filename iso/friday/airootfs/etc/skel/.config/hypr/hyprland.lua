-- Learn how to configure Hyprland: https://wiki.hypr.land/Configuring/Start/

-- FRIDAY's bootstrap keeps module path setup out of this user config.
dofile((os.getenv("FRIDAY_HYPR_DIR") or "/usr/share/friday/hyprland") .. "/bootstrap.lua")

-- Load FRIDAY's Hyprland defaults.
require("friday.hyprland.defaults")

-- Put your personal overrides in these files. They're loaded after FRIDAY's
-- defaults so package updates can improve the defaults without rewriting your
-- ~/.config/hypr files.
require("hypr.monitors")
require("hypr.input")
require("hypr.bindings")
require("hypr.gamemode")
require("hypr.looknfeel")
-- FRIDAY Shell's look for windows (gaps, rounding, border colours), written
-- by `friday shell style|palette` and the shell's Look picker. dofile, not
-- require, so a `hyprctl reload` picks up a change.
local friday_look = (os.getenv("HOME") or "") .. "/.config/friday/hypr-look.lua"
local friday_look_file = io.open(friday_look, "r")
if friday_look_file then
  friday_look_file:close()
  dofile(friday_look)
end
require("hypr.autostart")

-- Qt 6 and Chromium apps join the accessibility bus only when asked; FRIDAY
-- reads and operates apps through it (GTK, Firefox and Electron are on it
-- already).
hl.env("QT_LINUX_ACCESSIBILITY_ALWAYS_ON", "1")
hl.env("ACCESSIBILITY_ENABLED", "1")

-- Add any other personal Hyprland configuration below.
-- o.window("qemu", { workspace = "5" })
