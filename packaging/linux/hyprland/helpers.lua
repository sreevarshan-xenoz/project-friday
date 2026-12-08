-- Shared helpers for FRIDAY's Hyprland Lua configuration.

o = o or {}

local function shell_quote(value)
  return "'" .. tostring(value):gsub("'", "'\\''") .. "'"
end

o.shell_quote = shell_quote

local function file_exists(path)
  local file = io.open(path, "r")
  if file then
    file:close()
    return true
  end
  return false
end

function o.cmd_present(command)
  if command:find("/", 1, true) then
    return file_exists(command)
  end

  local path = os.getenv("PATH") or "/usr/local/bin:/usr/bin"
  for directory in (path .. ":"):gmatch("([^:]*):") do
    if file_exists((directory ~= "" and directory or ".") .. "/" .. command) then
      return true
    end
  end
  return false
end

function o.cmd_missing(command)
  return not o.cmd_present(command)
end

function o.launch(command)
  return "uwsm-app -- " .. command
end

function o.exec_on_start(command)
  hl.on("hyprland.start", function()
    hl.exec_cmd(command)
  end)
end

function o.launch_on_start(command)
  o.exec_on_start(o.launch(command))
end

function o.notify(message)
  return "notify-send -u low " .. shell_quote(message)
end

local function resolve_dispatcher(value)
  if type(value) ~= "table" then
    return value
  end

  if value.launch then
    return o.launch(value.launch)
  elseif value.tui then
    return o.launch("xdg-terminal-exec --app-id=TUI.float -e " .. shell_quote(value.tui))
  end

  return value
end

function o.bind(keys, description, dispatcher, options)
  local opts = {}
  if type(options) == "table" then
    for k, v in pairs(options) do
      opts[k] = v
    end
  end

  if description then
    opts.description = description
  end

  dispatcher = resolve_dispatcher(dispatcher)
  if type(dispatcher) == "string" then
    dispatcher = hl.dsp.exec_cmd(dispatcher)
  end

  hl.bind(keys, dispatcher, opts)
end

function o.window(match, rules)
  rules.match = rules.match or {}

  if type(match) == "string" then
    rules.match.class = match
  else
    for key, value in pairs(match) do
      rules.match[key] = value
    end
  end

  hl.window_rule(rules)
end
