-- The palettes of all five ashd themes. `ashd theme apply` writes them (tokens.json, every
-- colour of the board det-14) to <state>/generated/nvim.lua, a data module:
--
--   return { current = "ash", themes = { ash = { bg = "#..", ..., ansi = { ... } }, ... } }
--
-- No colour literal lives in this config: without that file there is no ashd colourscheme.
local M = {}

M.names = { "ash", "ink", "midnight", "moss", "dusk" }

--- $ASHD_STATE_DIR, else $XDG_STATE_HOME/ashd, else ~/.local/state/ashd.
function M.state_dir()
  return vim.env.ASHD_STATE_DIR or ((vim.env.XDG_STATE_HOME or vim.fn.expand("~/.local/state")) .. "/ashd")
end

function M.dir()
  return M.state_dir() .. "/generated"
end

function M.path()
  return M.dir() .. "/nvim.lua"
end

--- Read the generated module again (never cached: a theme switch rewrites it).
---@return table|nil data
---@return string|nil err
function M.read(path)
  local ok, data = pcall(dofile, path or M.path())
  if not ok then
    return nil, tostring(data)
  end
  if type(data) ~= "table" or type(data.themes) ~= "table" or type(data.current) ~= "string" then
    return nil, "unexpected content in " .. (path or M.path())
  end
  return data
end

return M
