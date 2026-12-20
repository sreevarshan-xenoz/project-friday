-- FRIDAY Hyprland session startup: propagate environment to systemd/D-Bus
-- and start core desktop helpers.

require("friday.hyprland.helpers")

hl.on("hyprland.start", function()
  hl.exec_cmd("systemctl --user import-environment $(env | cut -d'=' -f 1)")
  hl.exec_cmd("dbus-update-activation-environment --systemd --all")
  hl.exec_cmd(o.launch("udiskie --automount --no-notify --no-tray"))
  -- This session starts no XDG autostart entries: riff's own (when set in the
  -- installer or `friday feature riff-autostart`) is started here, in the tray.
  hl.exec_cmd("friday riff autostart start")
  -- A keyring for friday mail/chat/calendar connect (secret-tool): start
  -- GNOME Keyring's secrets only if no Secret Service (KWallet, KeePassXC,
  -- an already running keyring) owns the name on the session bus.
  hl.exec_cmd("command -v gnome-keyring-daemon >/dev/null && ! busctl --user status org.freedesktop.secrets >/dev/null 2>&1 && gnome-keyring-daemon --start --components=secrets")
end)
