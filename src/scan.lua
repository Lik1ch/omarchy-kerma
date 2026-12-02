-- Loads the user's Hyprland Lua config against a stand-in `hl` and prints the
-- binds it would end up with, as one JSON object per line. Unbinds are applied
-- as they happen, so the output is the final set, in config order, with the
-- file each bind came from and enough of its action to write it back.
local modifiers = { SHIFT = 1, CAPS = 2, CTRL = 4, CONTROL = 4, ALT = 8, MOD2 = 16, MOD3 = 32, SUPER = 64, WIN = 64, LOGO = 64, MOD4 = 64, MOD5 = 128 }

local function split_keys(keys)
  local modmask, key = 0, ""
  for raw in string.gmatch(tostring(keys or ""), "[^+]+") do
    local part = raw:gsub("^%s+", ""):gsub("%s+$", "")
    -- "SUPER SHIFT" is a run of modifiers; anything else is the key, spaces
    -- and all ("switch:on:Lid Switch").
    local mask, all = 0, part ~= ""
    for word in part:gmatch("%S+") do
      local m = modifiers[string.upper(word)]
      if m then mask = mask | m else all = false end
    end
    if all then modmask = modmask | mask elseif part ~= "" then key = part end
  end
  return modmask, key
end

local function norm(keys)
  local modmask, key = split_keys(keys)
  return modmask .. "|" .. string.upper(key)
end

local function literal(value, depth)
  depth = depth or 0
  local t = type(value)
  if t == "string" then return string.format("%q", value)
  elseif t == "number" or t == "boolean" then return tostring(value)
  elseif t == "table" and depth < 6 then
    if value.__expr then return value.__expr end
    local parts, keys, n = {}, {}, #value
    for i = 1, n do parts[#parts + 1] = literal(value[i], depth + 1) end
    for k in pairs(value) do
      if not (type(k) == "number" and k >= 1 and k <= n) then keys[#keys + 1] = k end
    end
    table.sort(keys, function(a, b) return tostring(a) < tostring(b) end)
    for _, k in ipairs(keys) do
      local prefix = (type(k) == "string" and k:match("^[%a_][%w_]*$")) and (k .. " = ") or ("[" .. literal(k) .. "] = ")
      parts[#parts + 1] = prefix .. literal(value[k], depth + 1)
    end
    return "{ " .. table.concat(parts, ", ") .. " }"
  end
  return "nil"
end

local function json(value)
  local t = type(value)
  if t == "string" then
    return '"' .. value:gsub('[%c"\\]', function(c)
      local map = { ['"'] = '\\"', ['\\'] = '\\\\', ['\n'] = '\\n', ['\t'] = '\\t', ['\r'] = '\\r' }
      return map[c] or string.format("\\u%04x", c:byte())
    end) .. '"'
  elseif t == "number" or t == "boolean" then return tostring(value)
  elseif t == "table" then
    local parts = {}
    for k, v in pairs(value) do parts[#parts + 1] = json(tostring(k)) .. ":" .. json(v) end
    return "{" .. table.concat(parts, ",") .. "}"
  end
  return "null"
end

local function proxy(path)
  return setmetatable({ path = path }, {
    __index = function(self, key) return proxy(self.path .. "." .. tostring(key)) end,
    __call = function(self, ...)
      local args = {}
      for i = 1, select("#", ...) do args[i] = literal((select(i, ...))) end
      local expr = self.path .. "(" .. table.concat(args, ", ") .. ")"
      if self.path == "hl.dsp.exec_cmd" and type((...)) == "string" then
        return { __kind = "exec", __arg = (...), __expr = expr }
      end
      return { __kind = "lua", __arg = expr, __expr = expr }
    end,
  })
end

local noop
noop = setmetatable({}, {
  __index = function(_, key)
    if type(key) == "number" and key ~= 1 and key ~= 0 then return nil end
    return noop
  end,
  __call = function() return noop end,
  __len = function() return 0 end,
  __lt = function() return false end,
  __le = function() return false end,
  __unm = function() return 0 end,
  __add = function() return 0 end, __sub = function() return 0 end,
  __mul = function() return 0 end, __div = function() return 0 end,
  __mod = function() return 0 end, __idiv = function() return 0 end,
  __pow = function() return 0 end,
  __concat = function(l, r) if rawequal(l, noop) then return tostring(r) end return tostring(l) end,
  __tostring = function() return "" end,
})
local raw_ipairs = ipairs
function ipairs(list)
  if rawequal(list, noop) then return function() end, list, 0 end
  return raw_ipairs(list)
end

local binds = {}

local function caller()
  for level = 3, 12 do
    local info = debug.getinfo(level, "Sl")
    if not info then break end
    local src = info.source or ""
    if not src:find("default/hypr/helpers.lua", 1, true) then
      return src:gsub("^@", ""), info.currentline or 0
    end
  end
  return "", 0
end

hl = setmetatable({
  dsp = proxy("hl.dsp"),
  bind = function(keys, dispatcher, opts)
    opts = opts or {}
    local modmask, key = split_keys(keys)
    local kind, arg = "func", ""
    if type(dispatcher) == "table" and dispatcher.__kind then
      kind, arg = dispatcher.__kind, dispatcher.__arg
    elseif type(dispatcher) == "string" then
      kind, arg = "exec", dispatcher
    elseif o and o.bind_commands and o.bind_commands[dispatcher] then
      kind, arg = "exec", o.bind_commands[dispatcher]
    elseif o and o.bind_expressions and o.bind_expressions[dispatcher] then
      kind, arg = "lua", o.bind_expressions[dispatcher]
    end
    local options = {}
    for k, v in pairs(opts) do
      if k ~= "description" and (type(v) == "boolean" or type(v) == "number" or type(v) == "string") then options[k] = v end
    end
    local src, line = caller()
    binds[#binds + 1] = {
      keys = tostring(keys), norm = norm(keys), mods = modmask, key = key,
      description = opts.description or "", kind = kind, arg = arg,
      options = next(options) and literal(options) or "", source = src, line = line,
    }
    return noop
  end,
  unbind = function(keys)
    local n = norm(keys)
    for i = #binds, 1, -1 do
      if binds[i].norm == n then table.remove(binds, i) end
    end
    return noop
  end,
  get_config = function() return nil end,
}, { __index = function() return noop end })

local config = arg[1] or (os.getenv("HOME") .. "/.config/hypr/hyprland.lua")
-- require("hypr.bindings") and require("hypr.kerma") resolve from the folder
-- above hypr/, as they do when Hyprland loads the config.
local root = config:match("^(.*)/hypr/[^/]+$")
if root then package.path = root .. "/?.lua;" .. root .. "/?/init.lua;" .. package.path end
debug.sethook(function() error("instruction limit exceeded") end, "", 50000000)
local ok, err = pcall(dofile, config)
debug.sethook()
for _, b in raw_ipairs(binds) do print(json(b)) end
if not ok then io.stderr:write(tostring(err) .. "\n") os.exit(1) end
