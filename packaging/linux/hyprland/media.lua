-- Hardware media, volume, and brightness bindings via wpctl, brightnessctl,
-- and playerctl directly.

require("friday.hyprland.helpers")

-- Volume controls.
o.bind("XF86AudioRaiseVolume", "Volume up", "wpctl set-volume -l 1.0 @DEFAULT_AUDIO_SINK@ 5%+", { locked = true, repeating = true })
o.bind("XF86AudioLowerVolume", "Volume down", "wpctl set-volume @DEFAULT_AUDIO_SINK@ 5%-", { locked = true, repeating = true })
o.bind("ALT + XF86AudioRaiseVolume", "Volume up precise", "wpctl set-volume -l 1.0 @DEFAULT_AUDIO_SINK@ 1%+", { locked = true, repeating = true })
o.bind("ALT + XF86AudioLowerVolume", "Volume down precise", "wpctl set-volume @DEFAULT_AUDIO_SINK@ 1%-", { locked = true, repeating = true })
o.bind("XF86AudioMute", "Mute", "wpctl set-mute @DEFAULT_AUDIO_SINK@ toggle", { locked = true })
o.bind("XF86AudioMicMute", "Mute microphone", "wpctl set-mute @DEFAULT_AUDIO_SOURCE@ toggle", { locked = true })

-- Display brightness controls.
o.bind("XF86MonBrightnessUp", "Brightness up", "brightnessctl set 5%+", { locked = true, repeating = true })
o.bind("XF86MonBrightnessDown", "Brightness down", "brightnessctl set 5%-", { locked = true, repeating = true })
o.bind("SHIFT + XF86MonBrightnessUp", "Brightness maximum", "brightnessctl set 100%", { locked = true, repeating = true })
o.bind("SHIFT + XF86MonBrightnessDown", "Brightness minimum", "brightnessctl set 1%", { locked = true, repeating = true })
o.bind("ALT + XF86MonBrightnessUp", "Brightness up precise", "brightnessctl set 1%+", { locked = true, repeating = true })
o.bind("ALT + XF86MonBrightnessDown", "Brightness down precise", "brightnessctl set 1%-", { locked = true, repeating = true })

-- Keyboard backlight controls.
o.bind("XF86KbdBrightnessUp", "Keyboard brightness up", "brightnessctl -d '*::kbd_backlight' set 10%+", { locked = true, repeating = true })
o.bind("XF86KbdBrightnessDown", "Keyboard brightness down", "brightnessctl -d '*::kbd_backlight' set 10%-", { locked = true, repeating = true })
o.bind(
  "XF86KbdLightOnOff",
  "Keyboard backlight toggle",
  "sh -c 'cur=$(brightnessctl -d \"*::kbd_backlight\" g 2>/dev/null || echo 0); [ \"${cur:-0}\" -gt 0 ] && brightnessctl -d \"*::kbd_backlight\" set 0 || brightnessctl -d \"*::kbd_backlight\" set 100%'",
  { locked = true }
)

-- Media playback controls.
o.bind("XF86AudioNext", "Next track", "playerctl next", { locked = true })
o.bind("ALT + XF86AudioPlay", "Next track", "playerctl next", { locked = true })
o.bind("XF86AudioPause", "Pause", "playerctl play-pause", { locked = true })
o.bind("XF86AudioPlay", "Play", "playerctl play-pause", { locked = true })
o.bind("XF86AudioPrev", "Previous track", "playerctl previous", { locked = true })
o.bind("ALT + SHIFT + XF86AudioPlay", "Previous track", "playerctl previous", { locked = true })
o.bind("XF86Eject", "Eject media", "eject", { locked = true })
