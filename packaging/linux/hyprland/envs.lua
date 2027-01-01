-- FRIDAY Hyprland session environment and hardware detection.

local function quote(value)
  return "'" .. tostring(value):gsub("'", "'\\''") .. "'"
end

-- Cursor size.
hl.env("XCURSOR_SIZE", "24")
hl.env("HYPRCURSOR_SIZE", "24")

-- Prefer Wayland across toolkits and browsers.
hl.env("GDK_BACKEND", "wayland,x11,*")
hl.env("QT_QPA_PLATFORM", "wayland;xcb")
hl.env("QT_QPA_PLATFORMTHEME", "gtk3")
hl.env("MOZ_ENABLE_WAYLAND", "1")
hl.env("ELECTRON_OZONE_PLATFORM_HINT", "wayland")
hl.env("OZONE_PLATFORM", "wayland")
hl.env("XDG_SESSION_TYPE", "wayland")

-- Desktop identification for xdg-desktop-portal and screen sharing.
hl.env("XDG_CURRENT_DESKTOP", "Hyprland")
hl.env("XDG_SESSION_DESKTOP", "Hyprland")

local home = os.getenv("HOME")
if home and home ~= "" then
  hl.env("XCOMPOSEFILE", home .. "/.XCompose")
end

-- Read cached sysfs PCI IDs rather than running lspci, which wakes a
-- runtime-suspended discrete GPU and can stall config reload.
-- Only when NVIDIA's own driver runs the only card: on a laptop with two, the
-- desktop draws on the other one, and with no driver nothing answers. Forcing
-- NVIDIA's GLX there breaks every X11 app that draws with OpenGL
-- (GLXBadFBConfig).
local function configure_nvidia()
  local pci_root = os.getenv("FRIDAY_PCI_DEVICES_PATH")
  if not pci_root or pci_root == "" then
    pci_root = "/sys/bus/pci/devices"
  end

  local cmd = "for d in "
    .. quote(pci_root)
    .. "/*; do [ -r \"$d/vendor\" ] && [ -r \"$d/class\" ] && [ -r \"$d/device\" ] "
    .. "&& printf '%s %s %s %s\\n' \"$(cat \"$d/vendor\")\" \"$(cat \"$d/class\")\" \"$(cat \"$d/device\")\" \"$(basename \"$(readlink \"$d/driver\" || echo none)\")\"; done 2>/dev/null"
  local pipe = io.popen(cmd)
  if not pipe then
    return
  end

  local has_gsp = false
  local has_legacy = false
  local other_card = false
  for line in pipe:lines() do
    local vendor, class, device, driver = line:match("^(%S+)%s+(%S+)%s+(%S+)%s+(%S+)$")
    if vendor and class:sub(1, 4) == "0x03" and (vendor ~= "0x10de" or driver ~= "nvidia") then
      other_card = true
    elseif vendor and class:sub(1, 4) == "0x03" then
      local dev_id = tonumber(device)
      if dev_id then
        if dev_id >= 0x1e00 then
          has_gsp = true
        elseif dev_id >= 0x1340 then
          has_legacy = true
        end
      end
    end
  end
  pipe:close()

  if other_card then
    return
  end
  if has_gsp then
    hl.env("NVD_BACKEND", "direct")
    hl.env("LIBVA_DRIVER_NAME", "nvidia")
    hl.env("__GLX_VENDOR_LIBRARY_NAME", "nvidia")
  elseif has_legacy then
    hl.env("NVD_BACKEND", "egl")
    hl.env("__GLX_VENDOR_LIBRARY_NAME", "nvidia")
  end
end

configure_nvidia()

hl.config({
  xwayland = {
    force_zero_scaling = true,
  },

  ecosystem = {
    no_update_news = true,
  },
})
