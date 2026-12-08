-- FRIDAY Hyprland session startup: propagate environment to systemd/D-Bus
-- and start core desktop helpers.

require("friday.hyprland.helpers")

hl.on("hyprland.start", function()
  hl.exec_cmd("systemctl --user import-environment $(env | cut -d'=' -f 1)")
  hl.exec_cmd("dbus-update-activation-environment --systemd --all")
  hl.exec_cmd(o.launch("udiskie --automount --no-notify --no-tray"))
end)
