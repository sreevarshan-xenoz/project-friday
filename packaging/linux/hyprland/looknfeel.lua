-- FRIDAY Hyprland look & feel: obsidian (#111318) and core red (#D42D51)
-- palette, moderate gaps, rounded corners, and short snappy animations.

local active_border_color = "rgba(d42d51ee)"
local inactive_border_color = "rgba(343842aa)"

hl.config({
  general = {
    gaps_in = 5,
    gaps_out = 10,
    border_size = 2,

    col = {
      active_border = active_border_color,
      inactive_border = inactive_border_color,
    },

    resize_on_border = false,
    allow_tearing = false,
    layout = "dwindle",
  },

  decoration = {
    rounding = 10,

    shadow = {
      enabled = false,
    },

    blur = {
      enabled = false,
    },
  },

  group = {
    col = {
      border_active = active_border_color,
      border_inactive = inactive_border_color,
    },

    groupbar = {
      font_size = 12,
      font_family = "monospace",
      font_weight_active = "bold",
      font_weight_inactive = "normal",
      indicator_height = 2,
      indicator_gap = 4,
      height = 22,
      gaps_in = 4,
      gaps_out = 0,
      text_color = "rgb(dde0e6)",
      text_color_inactive = "rgba(dde0e690)",
      col = {
        active = "rgba(111318e6)",
        inactive = "rgba(11131899)",
      },
      gradients = true,
      gradient_rounding = 6,
      gradient_round_only_edges = false,
    },
  },

  animations = {
    enabled = true,
  },
})

-- Short, snappy curves and timings.
hl.curve("fridayOut", { type = "bezier", points = { { 0.16, 1 }, { 0.3, 1 } } })
hl.curve("fridaySnappy", { type = "bezier", points = { { 0.2, 0 }, { 0, 1 } } })
hl.curve("linear", { type = "bezier", points = { { 0, 0 }, { 1, 1 } } })

hl.animation({ leaf = "global", enabled = true, speed = 3, bezier = "fridayOut" })
hl.animation({ leaf = "border", enabled = true, speed = 2.5, bezier = "fridayOut" })
hl.animation({ leaf = "windows", enabled = true, speed = 2.2, bezier = "fridayOut" })
hl.animation({ leaf = "windowsIn", enabled = true, speed = 2.2, bezier = "fridayOut", style = "popin 90%" })
hl.animation({ leaf = "windowsOut", enabled = true, speed = 1.5, bezier = "fridaySnappy", style = "popin 90%" })
hl.animation({ leaf = "fadeIn", enabled = true, speed = 1.5, bezier = "linear" })
hl.animation({ leaf = "fadeOut", enabled = true, speed = 1.2, bezier = "linear" })
hl.animation({ leaf = "fade", enabled = true, speed = 1.8, bezier = "fridaySnappy" })
hl.animation({ leaf = "fadeSwitch", enabled = false })
hl.animation({ leaf = "layers", enabled = true, speed = 2, bezier = "fridayOut" })
hl.animation({ leaf = "layersIn", enabled = true, speed = 2, bezier = "fridayOut", style = "fade" })
hl.animation({ leaf = "layersOut", enabled = true, speed = 1.2, bezier = "linear", style = "fade" })
hl.animation({ leaf = "fadeLayersIn", enabled = true, speed = 1.4, bezier = "linear" })
hl.animation({ leaf = "fadeLayersOut", enabled = true, speed = 1.1, bezier = "linear" })
hl.animation({ leaf = "workspaces", enabled = true, speed = 2, bezier = "fridayOut", style = "slide" })

hl.config({
  dwindle = {
    preserve_split = true,
    force_split = 2,
  },

  scrolling = {
    column_width = 0.5,
  },

  master = {
    new_status = "master",
  },

  misc = {
    disable_hyprland_logo = true,
    disable_splash_rendering = true,
    disable_scale_notification = true,
    focus_on_activate = true,
    anr_missed_pings = 3,
    on_focus_under_fullscreen = 1,
    initial_workspace_tracking = 0,
    allow_session_lock_restore = true,
  },

  cursor = {
    hide_on_key_press = true,
    warp_on_change_workspace = 1,
  },

  binds = {
    hide_special_on_workspace_change = true,
  },
})
