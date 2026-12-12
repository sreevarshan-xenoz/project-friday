-- FRIDAY Material: the look of ii-p3drovfx's windows (gaps, squircle corners,
-- blur, shadow, Material 3 Expressive curves and animations).
-- Taken from hypr/hyprland/general.lua of ii-p3drovfx at 3cf4bfe (GPL-3.0),
-- left out on purpose: monitor, gestures, input, misc, cursor, snap, tearing,
-- dwindle and the Hyprglass plug-in hook (FRIDAY's own config owns those).
-- `friday look desktop material` loads this file, rules.lua and colors.lua
-- after FRIDAY's own look; `friday look desktop friday` stops loading them.
hl.config({
    general = {
        -- Gaps and border
        gaps_in = 10,
        gaps_out = 11,
        gaps_workspaces = 50,

        border_size = 3,
    },
    decoration = {
        -- 2 = circle, higher = squircle, 4 = very obvious squircle
        -- Fuck clearly visible squircles. 100% Apple brainrot.
        rounding_power = 4,
        rounding = 18,

        blur = {
            enabled = true,
            xray = false,
            -- Let Hyprland blur the desktop behind special workspaces (the scratchpad).
            -- This is compositor-side blur, so the background stays smooth without
            -- creating a fullscreen blur window in Quickshell.
            special = true,
            new_optimizations = true,
            size = 10,
            passes = 3,
            brightness = 1,
            noise = 0.05,
            contrast = 0.89,
            vibrancy = 0.2,
            vibrancy_darkness = 0.2,
            popups = false,
            popups_ignorealpha = 0.6,
            input_methods = true,
            input_methods_ignorealpha = 0.8
        },
        shadow = {
            enabled = true,
            range = 20,
            offset = {0, 2},
            render_power = 4, -- Hyprland 0.57 caps this at 4
            color = "rgba(00000020)"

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
-- Window open/close curves. Quickshell re-pushes these (and the chosen Scale/Slide
-- preset) from Settings -> Windows after every reload; the values here match the Scale preset.
hl.curve("iiAppOpen", {
    type = "bezier",
    points = {{0.22, 1}, {0.36, 1}}
})
hl.curve("iiAppSlide", {
    type = "bezier",
    points = {{0.3, 0.7}, {0.1, 1}}
})
hl.curve("iiAppClose", {
    type = "bezier",
    points = {{0.32, 0.72}, {0, 1}}
})
hl.curve("iiAppFade", {
    type = "bezier",
    points = {{0.2, 0.6}, {0.35, 1}}
})
-- Configs
-- windows
hl.animation({
    leaf = "windowsIn",
    enabled = true,
    speed = 4,
    bezier = "iiAppOpen",
    style = "popin 20%"
})
hl.animation({
    leaf = "fadeIn",
    enabled = true,
    speed = 2.8,
    bezier = "iiAppFade"
})
hl.animation({
    leaf = "windowsOut",
    enabled = true,
    speed = 2.6,
    bezier = "iiAppClose",
    style = "popin 60%"
})
hl.animation({
    leaf = "fadeOut",
    enabled = true,
    speed = 2.6,
    bezier = "iiAppClose"
})
hl.animation({
    leaf = "windowsMove",
    enabled = true,
    speed = 4,
    bezier = "iiAppOpen",
    style = "slide"
})
hl.animation({
    leaf = "border",
    enabled = true,
    speed = 10,
    bezier = "emphasizedDecel"
})

-- layers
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
    speed = 2.7,
    bezier = "stall"
})
hl.animation({
    leaf = "fadeLayersOut",
    enabled = true,
    speed = 2.7,
    bezier = "stall"
})
-- workspaces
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
