-- FRIDAY Pop: the look of SekaiPop's windows (gaps, squircle corners, blur, shadow,
-- curves and animations).
-- Taken from hypr/hyprland/general.lua of SekaiPop at da9f4f598d9b28cd3156513c1828feb65e48f1a3 (GPL-3.0),
-- left out on purpose: monitor, gestures, input, misc, cursor, binds, xwayland and
-- dwindle (FRIDAY's own config owns those), and every keybind and exec-once of the
-- upstream config. `friday look desktop pop` loads this file and rules.lua after
-- FRIDAY's own look; `friday look desktop friday` stops loading them.

hl.config({
    general = {
        -- Gaps and border. The shell's bar and dock read gaps_out to size the strip they reserve
        -- (Bar.qml, Dock.qml), so a change here (or on the Settings page) re-lays them out live.
        gaps_in = 4,
        gaps_out = 5,
        gaps_workspaces = 50,

        border_size = 1,

        -- Teal to match the shell. Settings > Desktop > App colours > Window borders replaces
        -- these with the current theme's accent (and puts them back when switched off).
        col = {
            active_border = "rgba(00FEEEEE)",
            inactive_border = "rgba(00757BCC)"
        },
        resize_on_border = true
    },
    decoration = {
        -- 2 = circle, higher = squircle, 4 = very obvious squircle
        rounding_power = 2.5,
        rounding = 22,

        -- The shell's own surfaces are opaque, so blur only matters for transparent app windows.
        blur = {
            enabled = true,
            xray = true,
            special = false,
            new_optimizations = true,
            size = 1,
            passes = 3,
            brightness = 1,
            noise = 0.05,
            contrast = 0.89,
            vibrancy = 0.5,
            vibrancy_darkness = 0.5,
            popups = false,
            popups_ignorealpha = 0.6,
            input_methods = true,
            input_methods_ignorealpha = 0.8
        },
        shadow = {
            enabled = true,
            range = 24,
            offset = {0, 4},
            render_power = 3,
            color = "rgba(0000005a)"
        },
        -- Dim
        dim_inactive = true,
        dim_strength = 0.05,
        dim_special = 0.2
    },
    animations = {
        enabled = true
    },
})

-- Curves
hl.curve("expressiveFastSpatial", {
    type = "bezier",
    points = {{0.42, 1.67}, {0.21, 0.90}}
})
hl.curve("expressiveSlowSpatial", {
    type = "bezier",
    points = {{0.39, 1.29}, {0.35, 0.98}}
})
hl.curve("expressiveDefaultSpatial", {
    type = "bezier",
    points = {{0.38, 1.21}, {0.22, 1.00}}
})
hl.curve("emphasizedDecel", {
    type = "bezier",
    points = {{0.05, 0.7}, {0.1, 1}}
})
hl.curve("emphasizedAccel", {
    type = "bezier",
    points = {{0.3, 0}, {0.8, 0.15}}
})
hl.curve("standardDecel", {
    type = "bezier",
    points = {{0, 0}, {0, 1}}
})
-- menu_decel is also the curve Settings > Hyprland uses for the workspace switch: keep the name.
hl.curve("menu_decel", {
    type = "bezier",
    points = {{0.1, 1}, {0, 1}}
})
hl.curve("menu_accel", {
    type = "bezier",
    points = {{0.52, 0.03}, {0.72, 0.08}}
})
hl.curve("stall", {
    type = "bezier",
    points = {{1, -0.1}, {0.7, 0.85}}
})

-- windows
hl.animation({
    leaf = "windowsIn",
    enabled = true,
    speed = 3,
    bezier = "emphasizedDecel",
    style = "popin 80%"
})
hl.animation({
    leaf = "fadeIn",
    enabled = true,
    speed = 3,
    bezier = "emphasizedDecel"
})
hl.animation({
    leaf = "windowsOut",
    enabled = true,
    speed = 2,
    bezier = "emphasizedDecel",
    style = "popin 90%"
})
hl.animation({
    leaf = "fadeOut",
    enabled = true,
    speed = 2,
    bezier = "emphasizedDecel"
})
hl.animation({
    leaf = "windowsMove",
    enabled = true,
    speed = 3,
    bezier = "emphasizedDecel",
    style = "slide"
})
hl.animation({
    leaf = "border",
    enabled = true,
    speed = 10,
    bezier = "emphasizedDecel"
})

-- layers (the shell's own surfaces opt out in rules.lua: they animate themselves)
hl.animation({
    leaf = "layersIn",
    enabled = true,
    speed = 2.7,
    bezier = "emphasizedDecel",
    style = "popin 93%"
})
hl.animation({
    leaf = "layersOut",
    enabled = true,
    speed = 2.4,
    bezier = "menu_accel",
    style = "popin 94%"
})
-- fade
hl.animation({
    leaf = "fadeLayersIn",
    enabled = true,
    speed = 0.5,
    bezier = "menu_decel"
})
hl.animation({
    leaf = "fadeLayersOut",
    enabled = true,
    speed = 2.7,
    bezier = "stall"
})
-- workspaces (Settings > Hyprland > Workspace switch changes the style)
hl.animation({
    leaf = "workspaces",
    enabled = true,
    speed = 7,
    bezier = "menu_decel",
    style = "slide"
})
-- specialWorkspace
hl.animation({
    leaf = "specialWorkspaceIn",
    enabled = true,
    speed = 2.8,
    bezier = "emphasizedDecel",
    style = "slidevert"
})
hl.animation({
    leaf = "specialWorkspaceOut",
    enabled = true,
    speed = 1.2,
    bezier = "emphasizedAccel",
    style = "slidevert"
})
-- zoom
hl.animation({
    leaf = "zoomFactor",
    enabled = true,
    speed = 3,
    bezier = "standardDecel"
})
