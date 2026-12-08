-- FRIDAY Hyprland Lua bootstrap: clears cached modules on reload and sets
-- module search paths for FRIDAY's base config and user overrides.

local function env_or(name, fallback)
  local value = os.getenv(name)
  if value == nil or value == "" then
    return fallback
  end
  return value
end

local home = os.getenv("HOME") or ""
local config_home = env_or("XDG_CONFIG_HOME", home .. "/.config")
local state_home = env_or("XDG_STATE_HOME", home .. "/.local/state")

local self_dir = (debug.getinfo(1, "S").source or ""):match("^@(.+)/[^/]+$")
local hypr_dir = env_or("FRIDAY_HYPR_DIR", self_dir or "/usr/share/friday/hyprland")

-- Drop cached modules so `hyprctl reload` picks up edits cleanly.
local reload_prefixes = {
  "friday.hyprland",
  "hypr",
}

local function should_reload(module)
  for _, prefix in ipairs(reload_prefixes) do
    if module == prefix or module:sub(1, #prefix + 1) == prefix .. "." then
      return true
    end
  end
  return false
end

local to_reload = {}
for module in pairs(package.loaded) do
  if should_reload(module) then
    to_reload[#to_reload + 1] = module
  end
end
for _, module in ipairs(to_reload) do
  package.loaded[module] = nil
end

-- Resolve `friday.hyprland.*` directly from FRIDAY_HYPR_DIR regardless of
-- whether it lives under /usr/share/friday/hyprland or a repo checkout.
_G._friday_hypr_dir = hypr_dir
if not _G._friday_hypr_searcher then
  _G._friday_hypr_searcher = true
  local searchers = package.searchers or package.loaders
  table.insert(searchers, 2, function(modname)
    local prefix = "friday.hyprland."
    if modname:sub(1, #prefix) ~= prefix then
      return nil
    end
    local rel = modname:sub(#prefix + 1):gsub("%.", "/")
    local path = _G._friday_hypr_dir .. "/" .. rel .. ".lua"
    local loader, err = loadfile(path)
    if loader then
      return loader, path
    end
    return "\n\tno file '" .. path .. "'" .. (err and (" (" .. err .. ")") or "")
  end)
end

local extra_paths = {
  state_home .. "/?.lua",
  config_home .. "/?.lua",
}
for i = #extra_paths, 1, -1 do
  local pat = extra_paths[i]
  if not package.path:find(pat, 1, true) then
    package.path = pat .. ";" .. package.path
  end
end
