-- FRIDAY Hyprland default window and layer rules.

require("friday.hyprland.helpers")

o.window(".*", { suppress_event = "maximize" })
o.window(".*", { tag = "+default-opacity" })

-- Prevent invisible XWayland helper windows from stealing focus while dragging.
o.window(
  {
    class = "^$",
    title = "^$",
    xwayland = true,
    float = true,
    fullscreen = false,
    pin = false,
  },
  { no_focus = true }
)

-- Terminals.
o.window(
  "(Alacritty|kitty|com.mitchellh.ghostty|foot|org\\.codeberg\\.dnkl\\.foot|wezterm|TUI\\..*)",
  { tag = "+terminal" }
)

-- Floating utility windows and dialogs.
o.window({ tag = "floating-window" }, { float = true, center = true, size = { 875, 600 } })
o.window(
  "(org.codeberg.dnkl.foot|org.gnome.NautilusPreviewer|org.gnome.Evince|TUI.float|imv|mpv)",
  { tag = "+floating-window" }
)
o.window("xdg-desktop-portal-gtk", { tag = "+floating-window" })
o.window({
  class = "(sublime_text|DesktopEditors|org.gnome.Nautilus)",
  title = "^(Open.*Files?|Open [F|f]older.*|Save.*Files?|Save.*As|Save|All Files|.*wants to [open|save].*|[C|c]hoose.*)",
}, { tag = "+floating-window" })

-- LocalSend and share pickers.
o.window("(Share|localsend)", { float = true, center = true })
o.window("localsend", { size = { 1100, 700 } })

-- Password managers: keep out of screen shares and float.
o.window("^(1[p|P]assword|Bitwarden)$", { no_screen_share = true, tag = "+floating-window" })
o.window("chrome-nngceckbapebfimnlniiiahkandclblb-Default", {
  no_screen_share = true,
  tag = "+floating-window",
})

-- Browsers: crisp opacity and screen-sharing banner handling.
o.window("((google-)?[cC]hrom(e|ium)|[bB]rave-browser|[mM]icrosoft-edge|Vivaldi-stable|helium)", { tag = "+chromium-based-browser" })
o.window("([fF]irefox|zen|librewolf)", { tag = "+firefox-based-browser" })
o.window({ tag = "chromium-based-browser" }, { tag = "-default-opacity", tile = true, opacity = "1.0 0.985" })
o.window({ tag = "firefox-based-browser" }, { tag = "-default-opacity", opacity = "1.0 0.985" })
o.window("(^.+-youtube\\.com__.*$|^.+-app\\.zoom\\.us__wc_home.*$)", { tag = "-chromium-based-browser" })
o.window("(^.+-youtube\\.com__.*$|^.+-app\\.zoom\\.us__wc_home.*$)", { tag = "-default-opacity" })
o.window({ title = ".*is sharing.*" }, { workspace = "special silent" })

-- Picture-in-Picture overlays.
o.window({ title = "(Picture.?in.?[Pp]icture)" }, { tag = "+pip" })
o.window({ tag = "pip" }, {
  tag = "-default-opacity",
  float = true,
  pin = true,
  size = { 600, 338 },
  keep_aspect_ratio = true,
  border_size = 0,
  opacity = "1 1",
  move = { "(monitor_w-window_w-40)", "(monitor_h*0.04)" },
})
o.window({ tag = "chromium-based-browser", title = "^Meet - .+" }, {
  tag = "-default-opacity",
  float = true,
  pin = true,
  size = { 600, 338 },
  keep_aspect_ratio = true,
  border_size = 0,
  opacity = "1 1",
  move = { "(monitor_w-window_w-40)", "(monitor_h-window_h-40)" },
})

-- Media, creative, and gaming apps kept opaque.
o.window(
  "^(zoom|vlc|mpv|org.kde.kdenlive|com.obsproject.Studio|com.github.PintaProject.Pinta|imv|org.gnome.NautilusPreviewer|qemu)$",
  { tag = "-default-opacity", opacity = "1 1" }
)
o.window("^(jetbrains-.*)$", { no_follow_mouse = true })
o.window("org.telegram.desktop", { focus_on_activate = false })
o.window("steam", { float = true, idle_inhibit = "fullscreen" })
o.window({ class = "steam", title = "Steam" }, { center = true, size = { 1100, 700 } })
o.window("steam.*", { tag = "-default-opacity", opacity = "1 1" })
o.window({ class = "steam", title = "Friends List" }, { size = { 460, 800 } })

-- Pop-up rounding and idle inhibition tags.
o.window({ tag = "pop" }, { rounding = 10 })
o.window({ tag = "noidle" }, { idle_inhibit = "always" })

-- Keep slurp selection overlay instant and un-animated.
hl.layer_rule({ match = { namespace = "selection" }, no_anim = true, animation = "none" })

-- Apply default opacity to windows that have not opted out.
o.window({ tag = "default-opacity" }, { opacity = "0.985 0.96" })
