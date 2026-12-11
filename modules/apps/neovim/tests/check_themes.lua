-- Headless check of the ashd colourschemes against the board (docs/design/pages/det-14).
--
--   nvim --headless -u NONE -i NONE -l check_themes.lua <nvim config dir> <board.html> [<alt nvim.lua>]
--
-- Run by `cargo test -p ashd-tokens --test nvim_themes` (which renders the generated palette into
-- $ASHD_STATE_DIR first and isolates HOME / XDG_*). For every theme: `:colorscheme ashd-<t>`
-- loads without error, the key groups resolve to the board's `D[theme]` values, the 16
-- terminal colours equal a0..a15, the lualine theme has the board's mode colours. With an alt
-- file (a palette whose `current` is another theme) it then checks the live switch: the
-- running instance recolours itself when generated/nvim.lua is replaced.
-- Exit code 0 only if nothing failed; the table of checks is printed.
local config, board_path, alt = arg[1], arg[2], arg[3]
vim.opt.rtp:prepend(config)

local function read(path)
  local f = assert(io.open(path, "r"))
  local s = f:read("*a")
  f:close()
  return s
end

-- the board's script: `const D = {...}; const K = [...]`
local html = read(board_path)
local json = html:match("const D = (%b{})")
assert(json, "const D not found in the board")
local D = vim.json.decode(json)
local themes = { "ash", "ink", "midnight", "moss", "dusk" }

local function hex(n)
  return n and string.format("#%06X", n) or nil
end

local failures, checked = {}, 0
local rows = {}

local function hl(group)
  return vim.api.nvim_get_hl(0, { name = group, link = false })
end

--- expect(theme, group, attr, board key or boolean)
local function expect(theme, group, attr, want)
  checked = checked + 1
  local spec = hl(group)
  local got = spec[attr]
  if attr == "fg" or attr == "bg" or attr == "sp" then
    got = hex(got)
    want = D[theme][want]:upper()
  else
    got = got or false
  end
  local ok = got == want
  rows[#rows + 1] = string.format("%-9s %-34s %-5s %-9s %-9s %s", theme, group, attr, tostring(got), tostring(want), ok and "ok" or "FAIL")
  if not ok then
    failures[#failures + 1] = string.format("%s %s.%s = %s, board %s", theme, group, attr, tostring(got), tostring(want))
  end
end

-- group -> { attr = board key | true }. Taken from the markup of the board: the tree, the
-- bufferline, line numbers, the cursor line, the diagnostic chips, the completion menu, the
-- statusline and the syntax of the lua buffer.
local E = {
  Normal = { fg = "c_fg", bg = "c_bg" },
  NormalFloat = { fg = "c_fg", bg = "c_bg1" },
  FloatBorder = { fg = "c_line", bg = "c_bg1" },
  Comment = { fg = "c_comment", italic = true },
  Keyword = { fg = "c_accent" },
  Statement = { fg = "c_accent" },
  Conditional = { fg = "c_accent" },
  Repeat = { fg = "c_accent" },
  String = { fg = "c_string" },
  Character = { fg = "c_string" },
  Number = { fg = "c_magenta" },
  Float = { fg = "c_magenta" },
  Boolean = { fg = "c_magenta" },
  Constant = { fg = "c_magenta" },
  Type = { fg = "c_type" },
  Function = { fg = "c_fg", bold = true },
  Identifier = { fg = "c_fg" },
  Operator = { fg = "c_mute" },
  Delimiter = { fg = "c_mute" },
  CursorLine = { bg = "c_bg1" },
  CursorLineNr = { fg = "c_accent", bg = "c_bg1", bold = true },
  LineNr = { fg = "c_comment" },
  SignColumn = { bg = "c_bg" },
  Cursor = { fg = "c_on_accent", bg = "c_accent" },
  Visual = { bg = "c_sel" },
  Search = { bg = "c_search" },
  CurSearch = { fg = "c_on_accent", bg = "c_accent" },
  IncSearch = { fg = "c_on_accent", bg = "c_accent" },
  MatchParen = { fg = "c_accent" },
  Pmenu = { fg = "c_fg", bg = "c_bg1" },
  PmenuSel = { bg = "c_bg2" },
  PmenuMatch = { fg = "c_accent", bold = true },
  PmenuKind = { fg = "c_mute" },
  WinSeparator = { fg = "c_line" },
  StatusLine = { fg = "c_fg", bg = "c_bg1" },
  MsgArea = { fg = "c_fg", bg = "c_bg" },
  DiagnosticError = { fg = "c_red" },
  DiagnosticWarn = { fg = "c_yellow" },
  DiagnosticInfo = { fg = "c_blue" },
  DiagnosticHint = { fg = "c_cyan" },
  DiagnosticVirtualTextError = { fg = "c_red", bg = "c_bg1" },
  DiagnosticVirtualTextWarn = { fg = "c_yellow", bg = "c_bg1" },
  DiagnosticVirtualTextInfo = { fg = "c_blue", bg = "c_bg1" },
  DiagnosticVirtualTextHint = { fg = "c_cyan", bg = "c_bg1" },
  DiagnosticUnderlineWarn = { sp = "c_yellow" },
  ["@variable"] = { fg = "c_fg" },
  ["@variable.parameter"] = { fg = "c_fg2", italic = true },
  ["@property"] = { fg = "c_fg2" },
  ["@string"] = { fg = "c_string" },
  ["@boolean"] = { fg = "c_magenta" },
  ["@number"] = { fg = "c_magenta" },
  ["@constant.builtin"] = { fg = "c_magenta" },
  ["@type"] = { fg = "c_type" },
  ["@function.call"] = { fg = "c_fg", bold = true },
  ["@function.builtin"] = { fg = "c_fg", bold = true },
  ["@keyword"] = { fg = "c_accent" },
  ["@keyword.function"] = { fg = "c_accent" },
  ["@keyword.return"] = { fg = "c_accent" },
  ["@punctuation.bracket"] = { fg = "c_mute" },
  ["@punctuation.delimiter"] = { fg = "c_mute" },
  ["@operator"] = { fg = "c_mute" },
  ["@comment"] = { fg = "c_comment", italic = true },
  ["@lsp.type.parameter"] = { fg = "c_fg2", italic = true },
  ["@lsp.type.class"] = { fg = "c_type" },
  GitSignsAdd = { fg = "c_green" },
  GitSignsChange = { fg = "c_blue" },
  GitSignsDelete = { fg = "c_red" },
  BufferLineFill = { bg = "c_bg1" },
  BufferLineBackground = { fg = "c_mute", bg = "c_bg1" },
  BufferLineBufferSelected = { fg = "c_fg", bg = "c_bg", bold = true },
  BufferLineIndicatorSelected = { fg = "c_accent" },
  BufferLineModifiedSelected = { fg = "c_accent" },
  NeoTreeNormal = { fg = "c_fg", bg = "c_bg1" },
  NeoTreeNormalNC = { fg = "c_fg", bg = "c_bg1" },
  NeoTreeWinSeparator = { fg = "c_line" },
  NeoTreeRootName = { fg = "c_accent", bold = true },
  NeoTreeDirectoryName = { fg = "c_fg", bold = true },
  NeoTreeFileName = { fg = "c_fg" },
  NeoTreeCursorLine = { bg = "c_bg2" },
  NeoTreeGitModified = { fg = "c_yellow" },
  NeoTreeDotfile = { fg = "c_mute" },
  BlinkCmpMenu = { fg = "c_fg", bg = "c_bg1" },
  BlinkCmpMenuBorder = { fg = "c_line", bg = "c_bg1" },
  BlinkCmpMenuSelection = { bg = "c_bg2" },
  BlinkCmpLabel = { fg = "c_fg" },
  BlinkCmpLabelMatch = { fg = "c_accent", bold = true },
  BlinkCmpKind = { fg = "c_mute" },
  WhichKeyNormal = { bg = "c_bg1" },
  FlashLabel = { fg = "c_on_accent", bg = "c_accent" },
  NoiceCmdlinePopup = { bg = "c_bg1" },
  LazyButtonActive = { fg = "c_on_accent", bg = "c_accent" },
  MiniIconsBlue = { fg = "c_blue" },
  SnacksPickerMatch = { fg = "c_accent", bold = true },
}

-- lualine: mode colours of the board (normal accent, insert green, visual magenta, replace
-- red, command blue), sections on_accent / bg2 / bg1
local lualine_modes = {
  normal = "c_accent",
  insert = "c_green",
  visual = "c_magenta",
  replace = "c_red",
  command = "c_blue",
}

local function check_lualine(theme)
  package.loaded["lualine.themes.ashd"] = nil
  local t = require("lualine.themes.ashd")
  local function same(label, got, want)
    checked = checked + 1
    want = D[theme][want]:upper()
    got = got and got:upper()
    local ok = got == want
    rows[#rows + 1] = string.format("%-9s %-34s %-5s %-9s %-9s %s", theme, "lualine " .. label, "", tostring(got), want, ok and "ok" or "FAIL")
    if not ok then
      failures[#failures + 1] = string.format("%s lualine %s = %s, board %s", theme, label, tostring(got), want)
    end
  end
  for mode, key in pairs(lualine_modes) do
    same(mode .. ".a.bg", t[mode].a.bg, key)
    same(mode .. ".a.fg", t[mode].a.fg, "c_on_accent")
    same(mode .. ".b.bg", t[mode].b.bg, "c_bg2")
    same(mode .. ".c.bg", t[mode].c.bg, "c_bg1")
    same(mode .. ".x.fg", t[mode].x.fg, "c_mute")
  end
end

local families = {
  UI = "^Normal",
  syntax = "^Comment$",
  treesitter = "^@[a-z]",
  lsp = "^@lsp%.",
  diagnostics = "^Diagnostic",
  snacks = "^Snacks",
  ["blink.cmp"] = "^BlinkCmp",
  ["which-key"] = "^WhichKey",
  bufferline = "^BufferLine",
  gitsigns = "^GitSigns",
  flash = "^Flash",
  noice = "^Noice",
  lazy = "^Lazy",
  ["mini.icons"] = "^MiniIcons",
  ["neo-tree"] = "^NeoTree",
}

local ashd = require("ashd")
local count
for _, theme in ipairs(themes) do
  local ok, err = pcall(vim.cmd.colorscheme, "ashd-" .. theme)
  checked = checked + 1
  if not ok then
    failures[#failures + 1] = theme .. ": :colorscheme failed: " .. tostring(err)
    goto continue
  end
  if vim.g.colors_name ~= "ashd-" .. theme then
    failures[#failures + 1] = theme .. ": g:colors_name is " .. tostring(vim.g.colors_name)
  end
  for group, attrs in pairs(E) do
    for attr, want in pairs(attrs) do
      expect(theme, group, attr, want)
    end
  end
  for i = 0, 15 do
    checked = checked + 1
    local got = vim.g["terminal_color_" .. i]
    local want = D[theme]["a" .. i]:upper()
    local pass = got and got:upper() == want
    rows[#rows + 1] = string.format("%-9s %-34s %-5s %-9s %-9s %s", theme, "terminal_color_" .. i, "", tostring(got), want, pass and "ok" or "FAIL")
    if not pass then
      failures[#failures + 1] = string.format("%s terminal_color_%d = %s, board %s", theme, i, tostring(got), want)
    end
  end
  check_lualine(theme)
  count = ashd.count(theme)
  if theme == "ash" then
    local per_family = {}
    for name, pattern in pairs(families) do
      local n = 0
      for group in pairs(ashd.highlights(ashd.palette("ash"))) do
        if group:find(pattern) then
          n = n + 1
        end
      end
      per_family[#per_family + 1] = string.format("%s=%d", name, n)
      if n == 0 then
        failures[#failures + 1] = "no highlight group of the family " .. name
      end
    end
    table.sort(per_family)
    print("GROUPS " .. count .. " (" .. table.concat(per_family, ", ") .. ")")
  end
  ::continue::
end

-- live switch: replacing generated/nvim.lua recolours the running instance
if alt then
  vim.cmd.colorscheme("ashd-ash")
  ashd.watch()
  local target = require("ashd.palette").path()
  vim.defer_fn(function()
    assert(os.rename(alt, target))
  end, 100)
  local switched = vim.wait(3000, function()
    return vim.g.colors_name == "ashd-ink"
  end, 20)
  checked = checked + 1
  if not switched then
    failures[#failures + 1] = "live switch: still " .. tostring(vim.g.colors_name) .. " 3 s after the palette file changed"
  else
    expect("ink", "Normal", "bg", "c_bg")
    expect("ink", "CursorLineNr", "fg", "c_accent")
    rows[#rows + 1] = "LIVE ashd-ash -> ashd-ink on file change: ok"
  end
end

for _, r in ipairs(rows) do
  print(r)
end
print(string.format("CHECKED %d, FAILED %d", checked, #failures))
for _, f in ipairs(failures) do
  print("FAIL " .. f)
end
vim.cmd(#failures == 0 and "qa!" or "cquit 1")
