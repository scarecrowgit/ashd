-- ashd colourschemes for Neovim / LazyVim: `:colorscheme ashd-ash` ... `ashd-dusk`.
--
-- Every colour is read from the palette `ashd theme apply` generates from the design
-- tokens (lua/ashd/palette.lua); this file holds the mapping only, as drawn on the board
-- "Terminal and LazyVim" (docs/design/pages/det-14):
--   * accent only for keywords, the cursor, the current line number, matches, the active tab;
--   * strings green, numbers and constants magenta, types blue, functions bold fg;
--     punctuation and operators muted; comments italic;
--   * diagnostics: error red, warn yellow, info blue, hint cyan, as virtual text on a bg1 chip;
--   * :terminal uses the 16 ANSI colours of kitty.
-- Palette names: bg bg1 bg2 line frame fg fg2 mute comment accent on_accent red green yellow
-- blue magenta cyan string type sel search (+ diff_add diff_change diff_delete diff_text, ansi).
local palette = require("ashd.palette")

local M = {}

M.names = palette.names

---@param name string|nil theme name; the current theme when nil
---@return table colours, string name
function M.palette(name)
  local data, err = palette.read()
  if not data then
    error("ashd: no palette (run `ashd theme apply`): " .. tostring(err), 0)
  end
  name = name or data.current
  local c = data.themes[name]
  if not c then
    error("ashd: unknown theme " .. tostring(name), 0)
  end
  return c, name
end

--- The theme of the active colourscheme (`ashd-<name>`), or nil.
function M.loaded()
  local name = type(vim.g.colors_name) == "string" and vim.g.colors_name:match("^ashd%-(%a+)$")
  return name or nil
end

--- The name of the current theme (last `ashd theme apply` / `set` for nvim), or nil.
function M.current()
  local data = palette.read()
  return data and data.current or nil
end

--- Highlight groups of a palette: group -> nvim_set_hl spec.
---@param c table palette of one theme
---@return table<string, table>
function M.highlights(c)
  local h = {}
  local function set(group, spec)
    h[group] = spec
  end
  local function link(group, target)
    h[group] = { link = target }
  end

  -- ── editor UI ──────────────────────────────────────────────────────────────
  set("Normal", { fg = c.fg, bg = c.bg })
  set("NormalNC", { fg = c.fg, bg = c.bg })
  set("NormalFloat", { fg = c.fg, bg = c.bg1 })
  set("FloatBorder", { fg = c.line, bg = c.bg1 })
  set("FloatTitle", { fg = c.fg, bg = c.bg1, bold = true })
  set("FloatFooter", { fg = c.mute, bg = c.bg1 })
  set("Cursor", { fg = c.on_accent, bg = c.accent })
  link("lCursor", "Cursor")
  link("CursorIM", "Cursor")
  link("TermCursor", "Cursor")
  set("TermCursorNC", { fg = c.on_accent, bg = c.mute })
  set("CursorLine", { bg = c.bg1 })
  set("CursorColumn", { bg = c.bg1 })
  set("ColorColumn", { bg = c.bg1 })
  set("CursorLineNr", { fg = c.accent, bg = c.bg1, bold = true })
  set("CursorLineSign", { bg = c.bg1 })
  set("CursorLineFold", { bg = c.bg1 })
  set("LineNr", { fg = c.comment })
  link("LineNrAbove", "LineNr")
  link("LineNrBelow", "LineNr")
  set("SignColumn", { fg = c.comment, bg = c.bg })
  set("FoldColumn", { fg = c.comment, bg = c.bg })
  set("Folded", { fg = c.mute, bg = c.bg1 })
  set("Conceal", { fg = c.mute })
  set("EndOfBuffer", { fg = c.bg })
  set("NonText", { fg = c.line })
  set("SpecialKey", { fg = c.line })
  set("Whitespace", { fg = c.line })
  set("Visual", { bg = c.sel })
  link("VisualNOS", "Visual")
  set("Search", { fg = c.fg, bg = c.search })
  set("CurSearch", { fg = c.on_accent, bg = c.accent, bold = true })
  link("IncSearch", "CurSearch")
  set("Substitute", { fg = c.on_accent, bg = c.red })
  set("MatchParen", { fg = c.accent, bg = c.bg2, bold = true })
  set("Directory", { fg = c.blue })
  set("Title", { fg = c.fg, bold = true })
  set("ErrorMsg", { fg = c.red })
  set("WarningMsg", { fg = c.yellow })
  set("MoreMsg", { fg = c.green })
  set("Question", { fg = c.blue })
  set("ModeMsg", { fg = c.fg, bold = true })
  set("MsgArea", { fg = c.fg, bg = c.bg })
  set("MsgSeparator", { fg = c.line, bg = c.bg1 })
  set("QuickFixLine", { bg = c.bg2 })
  set("WinSeparator", { fg = c.line, bg = c.bg })
  link("VertSplit", "WinSeparator")
  set("WinBar", { fg = c.fg, bg = c.bg })
  set("WinBarNC", { fg = c.mute, bg = c.bg })
  set("StatusLine", { fg = c.fg, bg = c.bg1 })
  set("StatusLineNC", { fg = c.mute, bg = c.bg1 })
  link("StatusLineTerm", "StatusLine")
  link("StatusLineTermNC", "StatusLineNC")
  set("TabLine", { fg = c.mute, bg = c.bg1 })
  set("TabLineSel", { fg = c.fg, bg = c.bg, bold = true })
  set("TabLineFill", { bg = c.bg1 })
  set("Pmenu", { fg = c.fg, bg = c.bg1 })
  set("PmenuSel", { fg = c.fg, bg = c.bg2 })
  set("PmenuKind", { fg = c.mute, bg = c.bg1 })
  set("PmenuKindSel", { fg = c.mute, bg = c.bg2 })
  set("PmenuExtra", { fg = c.mute, bg = c.bg1 })
  set("PmenuExtraSel", { fg = c.mute, bg = c.bg2 })
  set("PmenuSbar", { bg = c.bg2 })
  set("PmenuThumb", { bg = c.frame })
  set("PmenuMatch", { fg = c.accent, bg = c.bg1, bold = true })
  set("PmenuMatchSel", { fg = c.accent, bg = c.bg2, bold = true })
  set("WildMenu", { fg = c.on_accent, bg = c.accent })
  set("SpellBad", { sp = c.red, undercurl = true })
  set("SpellCap", { sp = c.yellow, undercurl = true })
  set("SpellLocal", { sp = c.blue, undercurl = true })
  set("SpellRare", { sp = c.cyan, undercurl = true })
  set("Underlined", { underline = true })
  set("Bold", { bold = true })
  set("Italic", { italic = true })

  -- diff
  set("DiffAdd", { bg = c.diff_add })
  set("DiffChange", { bg = c.diff_change })
  set("DiffDelete", { fg = c.red, bg = c.diff_delete })
  set("DiffText", { bg = c.diff_text })
  set("Added", { fg = c.green })
  set("Changed", { fg = c.blue })
  set("Removed", { fg = c.red })

  -- ── classic syntax groups ──────────────────────────────────────────────────
  set("Comment", { fg = c.comment, italic = true })
  set("Constant", { fg = c.magenta })
  set("String", { fg = c.string })
  set("Character", { fg = c.string })
  set("Number", { fg = c.magenta })
  set("Boolean", { fg = c.magenta })
  set("Float", { fg = c.magenta })
  set("Identifier", { fg = c.fg })
  set("Function", { fg = c.fg, bold = true })
  set("Statement", { fg = c.accent })
  set("Conditional", { fg = c.accent })
  set("Repeat", { fg = c.accent })
  set("Label", { fg = c.accent })
  set("Operator", { fg = c.mute })
  set("Keyword", { fg = c.accent })
  set("Exception", { fg = c.accent })
  set("PreProc", { fg = c.accent })
  set("Include", { fg = c.accent })
  set("Define", { fg = c.accent })
  set("Macro", { fg = c.accent })
  set("PreCondit", { fg = c.accent })
  set("Type", { fg = c.type })
  set("StorageClass", { fg = c.accent })
  set("Structure", { fg = c.type })
  set("Typedef", { fg = c.type })
  set("Special", { fg = c.cyan })
  set("SpecialChar", { fg = c.cyan })
  set("Tag", { fg = c.blue })
  set("Delimiter", { fg = c.mute })
  set("SpecialComment", { fg = c.mute, italic = true })
  set("Debug", { fg = c.yellow })
  set("Ignore", { fg = c.comment })
  set("Error", { fg = c.red })
  set("Todo", { fg = c.bg, bg = c.blue, bold = true })

  -- ── treesitter ─────────────────────────────────────────────────────────────
  set("@variable", { fg = c.fg })
  set("@variable.builtin", { fg = c.fg2, italic = true })
  set("@variable.parameter", { fg = c.fg2, italic = true })
  set("@variable.parameter.builtin", { fg = c.fg2, italic = true })
  set("@variable.member", { fg = c.fg2 })
  set("@property", { fg = c.fg2 })
  set("@field", { fg = c.fg2 })
  set("@constant", { fg = c.magenta })
  set("@constant.builtin", { fg = c.magenta })
  set("@constant.macro", { fg = c.magenta })
  set("@module", { fg = c.fg })
  set("@module.builtin", { fg = c.fg2 })
  set("@label", { fg = c.accent })
  set("@string", { fg = c.string })
  set("@string.documentation", { fg = c.comment })
  set("@string.regexp", { fg = c.cyan })
  set("@string.escape", { fg = c.cyan })
  set("@string.special", { fg = c.cyan })
  set("@string.special.symbol", { fg = c.magenta })
  set("@string.special.url", { fg = c.blue, underline = true })
  set("@string.special.path", { fg = c.string })
  set("@character", { fg = c.string })
  set("@character.special", { fg = c.cyan })
  set("@boolean", { fg = c.magenta })
  set("@number", { fg = c.magenta })
  set("@number.float", { fg = c.magenta })
  set("@type", { fg = c.type })
  set("@type.builtin", { fg = c.type })
  set("@type.definition", { fg = c.type })
  set("@type.qualifier", { fg = c.accent })
  set("@attribute", { fg = c.cyan })
  set("@attribute.builtin", { fg = c.cyan })
  set("@function", { fg = c.fg, bold = true })
  set("@function.builtin", { fg = c.fg, bold = true })
  set("@function.call", { fg = c.fg, bold = true })
  set("@function.macro", { fg = c.fg, bold = true })
  set("@function.method", { fg = c.fg, bold = true })
  set("@function.method.call", { fg = c.fg, bold = true })
  set("@constructor", { fg = c.type })
  set("@operator", { fg = c.mute })
  set("@keyword", { fg = c.accent })
  set("@keyword.coroutine", { fg = c.accent })
  set("@keyword.function", { fg = c.accent })
  set("@keyword.operator", { fg = c.accent })
  set("@keyword.import", { fg = c.accent })
  set("@keyword.type", { fg = c.accent })
  set("@keyword.modifier", { fg = c.accent })
  set("@keyword.repeat", { fg = c.accent })
  set("@keyword.return", { fg = c.accent })
  set("@keyword.debug", { fg = c.accent })
  set("@keyword.exception", { fg = c.accent })
  set("@keyword.conditional", { fg = c.accent })
  set("@keyword.conditional.ternary", { fg = c.mute })
  set("@keyword.directive", { fg = c.accent })
  set("@keyword.directive.define", { fg = c.accent })
  set("@punctuation", { fg = c.mute })
  set("@punctuation.delimiter", { fg = c.mute })
  set("@punctuation.bracket", { fg = c.mute })
  set("@punctuation.special", { fg = c.mute })
  link("@comment", "Comment")
  set("@comment.documentation", { fg = c.comment, italic = true })
  set("@comment.error", { fg = c.bg, bg = c.red, bold = true })
  set("@comment.warning", { fg = c.bg, bg = c.yellow, bold = true })
  set("@comment.todo", { fg = c.bg, bg = c.blue, bold = true })
  set("@comment.note", { fg = c.bg, bg = c.cyan, bold = true })
  set("@tag", { fg = c.blue })
  set("@tag.builtin", { fg = c.blue })
  set("@tag.attribute", { fg = c.fg2 })
  set("@tag.delimiter", { fg = c.mute })
  set("@markup", { fg = c.fg })
  set("@markup.strong", { bold = true })
  set("@markup.italic", { italic = true })
  set("@markup.strikethrough", { strikethrough = true })
  set("@markup.underline", { underline = true })
  set("@markup.heading", { fg = c.fg, bold = true })
  set("@markup.quote", { fg = c.comment, italic = true })
  set("@markup.math", { fg = c.magenta })
  set("@markup.link", { fg = c.blue })
  set("@markup.link.label", { fg = c.blue })
  set("@markup.link.url", { fg = c.blue, underline = true })
  set("@markup.raw", { fg = c.string })
  set("@markup.raw.block", { fg = c.string })
  set("@markup.list", { fg = c.mute })
  set("@markup.list.checked", { fg = c.green })
  set("@markup.list.unchecked", { fg = c.mute })
  set("@diff.plus", { fg = c.green })
  set("@diff.minus", { fg = c.red })
  set("@diff.delta", { fg = c.blue })
  set("@none", {})

  -- ── LSP semantic tokens ────────────────────────────────────────────────────
  link("@lsp.type.boolean", "@boolean")
  link("@lsp.type.builtinType", "@type.builtin")
  link("@lsp.type.class", "@type")
  link("@lsp.type.comment", "@comment")
  link("@lsp.type.decorator", "@attribute")
  link("@lsp.type.enum", "@type")
  link("@lsp.type.enumMember", "@constant")
  link("@lsp.type.escapeSequence", "@string.escape")
  link("@lsp.type.formatSpecifier", "@punctuation.special")
  link("@lsp.type.function", "@function")
  link("@lsp.type.interface", "@type")
  link("@lsp.type.keyword", "@keyword")
  link("@lsp.type.macro", "@function.macro")
  link("@lsp.type.method", "@function.method")
  link("@lsp.type.namespace", "@module")
  link("@lsp.type.number", "@number")
  link("@lsp.type.operator", "@operator")
  link("@lsp.type.parameter", "@variable.parameter")
  link("@lsp.type.property", "@property")
  link("@lsp.type.regexp", "@string.regexp")
  link("@lsp.type.string", "@string")
  link("@lsp.type.struct", "@type")
  link("@lsp.type.type", "@type")
  link("@lsp.type.typeParameter", "@type.definition")
  link("@lsp.type.variable", "@variable")
  link("@lsp.typemod.function.defaultLibrary", "@function.builtin")
  link("@lsp.typemod.variable.defaultLibrary", "@variable.builtin")
  link("@lsp.typemod.variable.readonly", "@constant")
  link("@lsp.typemod.keyword.async", "@keyword.coroutine")
  set("@lsp.mod.deprecated", { strikethrough = true })

  -- ── LSP / diagnostics ──────────────────────────────────────────────────────
  set("LspReferenceText", { bg = c.bg2 })
  set("LspReferenceRead", { bg = c.bg2 })
  set("LspReferenceWrite", { bg = c.bg2, underline = true })
  set("LspReferenceTarget", { bg = c.bg2 })
  set("LspInlayHint", { fg = c.comment, bg = c.bg1 })
  set("LspCodeLens", { fg = c.comment })
  set("LspCodeLensSeparator", { fg = c.line })
  set("LspSignatureActiveParameter", { fg = c.accent, bold = true })
  link("LspInfoBorder", "FloatBorder")
  local levels = {
    { "Error", c.red },
    { "Warn", c.yellow },
    { "Info", c.blue },
    { "Hint", c.cyan },
    { "Ok", c.green },
  }
  for _, level in ipairs(levels) do
    local name, color = level[1], level[2]
    set("Diagnostic" .. name, { fg = color })
    set("DiagnosticVirtualText" .. name, { fg = color, bg = c.bg1 })
    set("DiagnosticVirtualLines" .. name, { fg = color })
    set("DiagnosticFloating" .. name, { fg = color, bg = c.bg1 })
    set("DiagnosticSign" .. name, { fg = color })
    set("DiagnosticUnderline" .. name, { sp = color, undercurl = true })
  end
  set("DiagnosticDeprecated", { sp = c.mute, strikethrough = true })
  set("DiagnosticUnnecessary", { fg = c.mute })

  -- ── gitsigns / mini.diff ───────────────────────────────────────────────────
  local git = {
    { "Add", c.green },
    { "Change", c.blue },
    { "Delete", c.red },
    { "Topdelete", c.red },
    { "Changedelete", c.blue },
    { "Untracked", c.green },
  }
  for _, g in ipairs(git) do
    local name, color = g[1], g[2]
    set("GitSigns" .. name, { fg = color })
    set("GitSigns" .. name .. "Nr", { fg = color })
    set("GitSigns" .. name .. "Ln", { bg = c["diff_" .. (name == "Add" and "add" or name == "Change" and "change" or "delete")] })
    set("GitSignsStaged" .. name, { fg = color })
  end
  set("GitSignsAddInline", { bg = c.diff_text })
  set("GitSignsDeleteInline", { bg = c.diff_delete })
  set("GitSignsChangeInline", { bg = c.diff_text })
  set("GitSignsCurrentLineBlame", { fg = c.comment, italic = true })
  set("GitSignsAddPreview", { fg = c.green, bg = c.diff_add })
  set("GitSignsDeletePreview", { fg = c.red, bg = c.diff_delete })
  set("MiniDiffSignAdd", { fg = c.green })
  set("MiniDiffSignChange", { fg = c.blue })
  set("MiniDiffSignDelete", { fg = c.red })
  set("MiniDiffOverAdd", { bg = c.diff_add })
  set("MiniDiffOverDelete", { bg = c.diff_delete })
  set("MiniDiffOverChange", { bg = c.diff_change })

  -- ── bufferline: bg1 bar, the selected buffer on the editor bg with an accent bar ──
  set("BufferLineFill", { bg = c.bg1 })
  set("BufferLineBackground", { fg = c.mute, bg = c.bg1 })
  set("BufferLineBufferVisible", { fg = c.mute, bg = c.bg1 })
  set("BufferLineBufferSelected", { fg = c.fg, bg = c.bg, bold = true })
  set("BufferLineIndicatorSelected", { fg = c.accent, bg = c.bg })
  set("BufferLineIndicatorVisible", { fg = c.bg1, bg = c.bg1 })
  set("BufferLineModified", { fg = c.mute, bg = c.bg1 })
  set("BufferLineModifiedVisible", { fg = c.mute, bg = c.bg1 })
  set("BufferLineModifiedSelected", { fg = c.accent, bg = c.bg })
  set("BufferLineSeparator", { fg = c.bg1, bg = c.bg1 })
  set("BufferLineSeparatorVisible", { fg = c.bg1, bg = c.bg1 })
  set("BufferLineSeparatorSelected", { fg = c.bg1, bg = c.bg })
  set("BufferLineOffsetSeparator", { fg = c.line, bg = c.bg1 })
  set("BufferLineTruncMarker", { fg = c.mute, bg = c.bg1 })
  set("BufferLineGroupLabel", { fg = c.on_accent, bg = c.accent })
  set("BufferLineGroupSeparator", { fg = c.accent, bg = c.bg1 })
  set("BufferLineDuplicate", { fg = c.comment, bg = c.bg1, italic = true })
  set("BufferLineDuplicateVisible", { fg = c.comment, bg = c.bg1, italic = true })
  set("BufferLineDuplicateSelected", { fg = c.comment, bg = c.bg, italic = true })
  set("BufferLinePick", { fg = c.accent, bg = c.bg1, bold = true })
  set("BufferLinePickVisible", { fg = c.accent, bg = c.bg1, bold = true })
  set("BufferLinePickSelected", { fg = c.accent, bg = c.bg, bold = true })
  for _, part in ipairs({ "CloseButton", "Numbers" }) do
    set("BufferLine" .. part, { fg = c.mute, bg = c.bg1 })
    set("BufferLine" .. part .. "Visible", { fg = c.mute, bg = c.bg1 })
    set("BufferLine" .. part .. "Selected", { fg = c.fg, bg = c.bg })
  end
  set("BufferLineTab", { fg = c.mute, bg = c.bg1 })
  set("BufferLineTabSelected", { fg = c.on_accent, bg = c.accent, bold = true })
  set("BufferLineTabClose", { fg = c.mute, bg = c.bg1 })
  set("BufferLineTabSeparator", { fg = c.bg1, bg = c.bg1 })
  set("BufferLineTabSeparatorSelected", { fg = c.bg1, bg = c.accent })
  for _, level in ipairs({ { "Error", c.red }, { "Warning", c.yellow }, { "Info", c.blue }, { "Hint", c.cyan } }) do
    local name, color = level[1], level[2]
    set("BufferLine" .. name, { fg = color, bg = c.bg1 })
    set("BufferLine" .. name .. "Visible", { fg = color, bg = c.bg1 })
    set("BufferLine" .. name .. "Selected", { fg = color, bg = c.bg, bold = true })
    set("BufferLine" .. name .. "Diagnostic", { fg = color, bg = c.bg1 })
    set("BufferLine" .. name .. "DiagnosticVisible", { fg = color, bg = c.bg1 })
    set("BufferLine" .. name .. "DiagnosticSelected", { fg = color, bg = c.bg })
  end
  set("BufferLineDiagnostic", { fg = c.mute, bg = c.bg1 })
  set("BufferLineDiagnosticVisible", { fg = c.mute, bg = c.bg1 })
  set("BufferLineDiagnosticSelected", { fg = c.fg, bg = c.bg })

  -- ── neo-tree: bg1 pane, root in accent, directories bold fg, git status colours ──
  set("NeoTreeNormal", { fg = c.fg, bg = c.bg1 })
  set("NeoTreeNormalNC", { fg = c.fg, bg = c.bg1 })
  set("NeoTreeEndOfBuffer", { fg = c.bg1, bg = c.bg1 })
  set("NeoTreeSignColumn", { fg = c.comment, bg = c.bg1 })
  set("NeoTreeWinSeparator", { fg = c.line, bg = c.bg1 })
  set("NeoTreeStatusLine", { fg = c.mute, bg = c.bg1 })
  set("NeoTreeStatusLineNC", { fg = c.mute, bg = c.bg1 })
  set("NeoTreeCursorLine", { bg = c.bg2 })
  set("NeoTreeRootName", { fg = c.accent, bold = true })
  set("NeoTreeDirectoryName", { fg = c.fg, bold = true })
  set("NeoTreeDirectoryIcon", { fg = c.fg, bold = true })
  set("NeoTreeFileName", { fg = c.fg })
  set("NeoTreeFileNameOpened", { fg = c.fg, bold = true })
  set("NeoTreeFileIcon", { fg = c.fg })
  set("NeoTreeExpander", { fg = c.fg })
  set("NeoTreeIndentMarker", { fg = c.line })
  set("NeoTreeDimText", { fg = c.comment })
  set("NeoTreeDotfile", { fg = c.mute })
  set("NeoTreeHiddenByName", { fg = c.mute })
  set("NeoTreeFadeText1", { fg = c.mute })
  set("NeoTreeFadeText2", { fg = c.comment })
  set("NeoTreeMessage", { fg = c.mute, italic = true })
  set("NeoTreeModified", { fg = c.yellow })
  set("NeoTreeBufferNumber", { fg = c.mute })
  set("NeoTreeSymbolicLinkTarget", { fg = c.cyan })
  set("NeoTreeFilterTerm", { fg = c.accent, bold = true })
  set("NeoTreeTitleBar", { fg = c.fg, bg = c.bg2, bold = true })
  set("NeoTreeFloatNormal", { fg = c.fg, bg = c.bg1 })
  set("NeoTreeFloatBorder", { fg = c.line, bg = c.bg1 })
  set("NeoTreeFloatTitle", { fg = c.fg, bg = c.bg1, bold = true })
  set("NeoTreeTabActive", { fg = c.on_accent, bg = c.accent, bold = true })
  set("NeoTreeTabInactive", { fg = c.mute, bg = c.bg1 })
  set("NeoTreeTabSeparatorActive", { fg = c.accent, bg = c.accent })
  set("NeoTreeTabSeparatorInactive", { fg = c.bg1, bg = c.bg1 })
  set("NeoTreeGitAdded", { fg = c.green })
  set("NeoTreeGitConflict", { fg = c.red, bold = true })
  set("NeoTreeGitDeleted", { fg = c.red })
  set("NeoTreeGitIgnored", { fg = c.comment })
  set("NeoTreeGitModified", { fg = c.yellow })
  set("NeoTreeGitRenamed", { fg = c.cyan })
  set("NeoTreeGitStaged", { fg = c.green })
  set("NeoTreeGitUnstaged", { fg = c.yellow })
  set("NeoTreeGitUntracked", { fg = c.green })
  -- nvim-tree / oil, in case they are installed
  link("NvimTreeNormal", "NeoTreeNormal")
  link("NvimTreeNormalNC", "NeoTreeNormalNC")
  link("NvimTreeWinSeparator", "NeoTreeWinSeparator")
  link("NvimTreeRootFolder", "NeoTreeRootName")
  link("NvimTreeFolderName", "NeoTreeDirectoryName")
  link("NvimTreeIndentMarker", "NeoTreeIndentMarker")
  set("OilDir", { fg = c.fg, bold = true })
  set("OilDirIcon", { fg = c.fg })

  -- ── snacks.nvim ────────────────────────────────────────────────────────────
  set("SnacksNormal", { fg = c.fg, bg = c.bg1 })
  link("SnacksNormalNC", "SnacksNormal")
  set("SnacksWinBar", { fg = c.fg, bg = c.bg1 })
  set("SnacksBackdrop", { bg = c.bg })
  set("SnacksDashboardNormal", { fg = c.fg, bg = c.bg })
  set("SnacksDashboardHeader", { fg = c.fg })
  set("SnacksDashboardFooter", { fg = c.mute })
  set("SnacksDashboardIcon", { fg = c.blue })
  set("SnacksDashboardKey", { fg = c.fg, bold = true })
  set("SnacksDashboardDesc", { fg = c.fg2 })
  set("SnacksDashboardDir", { fg = c.mute })
  set("SnacksDashboardFile", { fg = c.fg })
  set("SnacksDashboardSpecial", { fg = c.magenta })
  set("SnacksDashboardTitle", { fg = c.fg, bold = true })
  set("SnacksDashboardTerminal", { fg = c.fg })
  set("SnacksIndent", { fg = c.line })
  set("SnacksIndentScope", { fg = c.frame })
  set("SnacksIndentChunk", { fg = c.frame })
  set("SnacksIndentBlank", { fg = c.line })
  set("SnacksInputNormal", { fg = c.fg, bg = c.bg1 })
  set("SnacksInputBorder", { fg = c.line, bg = c.bg1 })
  set("SnacksInputTitle", { fg = c.fg, bg = c.bg1, bold = true })
  set("SnacksInputIcon", { fg = c.blue })
  set("SnacksInputPrompt", { fg = c.blue })
  set("SnacksNotifierNormal", { fg = c.fg, bg = c.bg1 })
  for _, level in ipairs({ { "Error", c.red }, { "Warn", c.yellow }, { "Info", c.blue }, { "Debug", c.mute }, { "Trace", c.mute } }) do
    local name, color = level[1], level[2]
    set("SnacksNotifier" .. name, { fg = c.fg, bg = c.bg1 })
    set("SnacksNotifierBorder" .. name, { fg = color, bg = c.bg1 })
    set("SnacksNotifierIcon" .. name, { fg = color, bg = c.bg1 })
    set("SnacksNotifierTitle" .. name, { fg = color, bg = c.bg1, bold = true })
    set("SnacksNotifierFooter" .. name, { fg = c.mute, bg = c.bg1 })
  end
  set("SnacksPicker", { fg = c.fg, bg = c.bg1 })
  set("SnacksPickerBorder", { fg = c.line, bg = c.bg1 })
  set("SnacksPickerTitle", { fg = c.fg, bg = c.bg1, bold = true })
  set("SnacksPickerMatch", { fg = c.accent, bold = true })
  set("SnacksPickerDir", { fg = c.mute })
  set("SnacksPickerFile", { fg = c.fg })
  set("SnacksPickerPathHidden", { fg = c.mute })
  set("SnacksPickerPathIgnored", { fg = c.comment })
  set("SnacksPickerPrompt", { fg = c.blue })
  set("SnacksPickerCursorLine", { bg = c.bg2 })
  set("SnacksPickerListCursorLine", { bg = c.bg2 })
  set("SnacksPickerSelected", { fg = c.fg, bold = true })
  set("SnacksPickerUnselected", { fg = c.mute })
  set("SnacksPickerIdx", { fg = c.mute })
  set("SnacksPickerRow", { fg = c.magenta })
  set("SnacksPickerCol", { fg = c.mute })
  set("SnacksPickerTotals", { fg = c.mute })
  set("SnacksPickerKeymapRhs", { fg = c.fg2 })
  set("SnacksPickerGitStatusAdded", { fg = c.green })
  set("SnacksPickerGitStatusModified", { fg = c.yellow })
  set("SnacksPickerGitStatusDeleted", { fg = c.red })
  set("SnacksPickerGitStatusUntracked", { fg = c.green })
  set("SnacksPickerDiagnosticError", { fg = c.red })
  set("SnacksPickerDiagnosticWarn", { fg = c.yellow })
  set("SnacksPickerDiagnosticInfo", { fg = c.blue })
  set("SnacksPickerDiagnosticHint", { fg = c.cyan })
  set("SnacksTerminal", { fg = c.fg, bg = c.bg })
  set("SnacksScratch", { fg = c.fg, bg = c.bg })
  set("SnacksZenIcon", { fg = c.blue })
  set("SnacksStatusColumnMark", { fg = c.blue })
  set("SnacksStatusColumnFold", { fg = c.mute })
  set("SnacksProfilerBadge", { fg = c.fg, bg = c.bg2 })
  set("SnacksLazygit", { fg = c.fg, bg = c.bg })

  -- ── blink.cmp (and nvim-cmp): bg1 box with a line border, selected row on bg2, the
  --    typed part in accent bold, kind icons muted ──────────────────────────────
  set("BlinkCmpMenu", { fg = c.fg, bg = c.bg1 })
  set("BlinkCmpMenuBorder", { fg = c.line, bg = c.bg1 })
  set("BlinkCmpMenuSelection", { fg = c.fg, bg = c.bg2 })
  set("BlinkCmpScrollBarThumb", { bg = c.frame })
  set("BlinkCmpScrollBarGutter", { bg = c.bg2 })
  set("BlinkCmpLabel", { fg = c.fg })
  set("BlinkCmpLabelMatch", { fg = c.accent, bold = true })
  set("BlinkCmpLabelDetail", { fg = c.mute })
  set("BlinkCmpLabelDescription", { fg = c.mute })
  set("BlinkCmpLabelDeprecated", { fg = c.comment, strikethrough = true })
  set("BlinkCmpKind", { fg = c.mute })
  set("BlinkCmpSource", { fg = c.mute })
  set("BlinkCmpGhostText", { fg = c.comment })
  set("BlinkCmpDoc", { fg = c.fg, bg = c.bg1 })
  set("BlinkCmpDocBorder", { fg = c.line, bg = c.bg1 })
  set("BlinkCmpDocSeparator", { fg = c.line, bg = c.bg1 })
  set("BlinkCmpDocCursorLine", { bg = c.bg2 })
  set("BlinkCmpSignatureHelp", { fg = c.fg, bg = c.bg1 })
  set("BlinkCmpSignatureHelpBorder", { fg = c.line, bg = c.bg1 })
  set("BlinkCmpSignatureHelpActiveParameter", { fg = c.accent, bold = true })
  for _, kind in ipairs({
    "Text", "Method", "Function", "Constructor", "Field", "Variable", "Class", "Interface", "Module",
    "Property", "Unit", "Value", "Enum", "Keyword", "Snippet", "Color", "File", "Reference", "Folder",
    "EnumMember", "Constant", "Struct", "Event", "Operator", "TypeParameter", "Copilot", "Codeium",
  }) do
    link("BlinkCmpKind" .. kind, "BlinkCmpKind")
    link("CmpItemKind" .. kind, "CmpItemKind")
  end
  set("CmpItemAbbr", { fg = c.fg })
  set("CmpItemAbbrDeprecated", { fg = c.comment, strikethrough = true })
  set("CmpItemAbbrMatch", { fg = c.accent, bold = true })
  set("CmpItemAbbrMatchFuzzy", { fg = c.accent, bold = true })
  set("CmpItemMenu", { fg = c.mute })
  set("CmpItemKind", { fg = c.mute })
  set("CmpGhostText", { fg = c.comment })

  -- ── which-key ──────────────────────────────────────────────────────────────
  set("WhichKey", { fg = c.fg, bold = true })
  set("WhichKeyGroup", { fg = c.blue })
  set("WhichKeyDesc", { fg = c.fg2 })
  set("WhichKeySeparator", { fg = c.comment })
  set("WhichKeyNormal", { fg = c.fg, bg = c.bg1 })
  set("WhichKeyBorder", { fg = c.line, bg = c.bg1 })
  set("WhichKeyTitle", { fg = c.fg, bg = c.bg1, bold = true })
  set("WhichKeyValue", { fg = c.mute })
  set("WhichKeyIcon", { fg = c.blue })
  for color, value in pairs({ Azure = c.blue, Blue = c.blue, Cyan = c.cyan, Green = c.green, Grey = c.mute, Orange = c.yellow, Purple = c.magenta, Red = c.red, Yellow = c.yellow }) do
    set("WhichKeyIcon" .. color, { fg = value })
    set("MiniIcons" .. color, { fg = value })
  end

  -- ── flash: labels and current match are matches, so accent ─────────────────
  set("FlashLabel", { fg = c.on_accent, bg = c.accent, bold = true })
  set("FlashMatch", { fg = c.fg, bg = c.search })
  set("FlashCurrent", { fg = c.on_accent, bg = c.accent })
  set("FlashBackdrop", { fg = c.comment })
  set("FlashPrompt", { fg = c.fg, bg = c.bg1 })
  set("FlashPromptIcon", { fg = c.blue })
  set("FlashCursor", { fg = c.on_accent, bg = c.accent })

  -- ── noice / notify / dressing ──────────────────────────────────────────────
  set("NoiceCmdline", { fg = c.fg, bg = c.bg })
  set("NoiceCmdlineIcon", { fg = c.blue })
  set("NoiceCmdlineIconCmdline", { fg = c.blue })
  set("NoiceCmdlineIconSearch", { fg = c.yellow })
  set("NoiceCmdlineIconFilter", { fg = c.magenta })
  set("NoiceCmdlineIconLua", { fg = c.blue })
  set("NoiceCmdlineIconHelp", { fg = c.cyan })
  set("NoiceCmdlinePopup", { fg = c.fg, bg = c.bg1 })
  set("NoiceCmdlinePopupBorder", { fg = c.line, bg = c.bg1 })
  set("NoiceCmdlinePopupBorderCmdline", { fg = c.line, bg = c.bg1 })
  set("NoiceCmdlinePopupBorderSearch", { fg = c.yellow, bg = c.bg1 })
  set("NoiceCmdlinePopupTitle", { fg = c.fg, bg = c.bg1, bold = true })
  set("NoiceConfirm", { fg = c.fg, bg = c.bg1 })
  set("NoiceConfirmBorder", { fg = c.line, bg = c.bg1 })
  set("NoiceMini", { fg = c.mute, bg = c.bg1 })
  set("NoicePopup", { fg = c.fg, bg = c.bg1 })
  set("NoicePopupBorder", { fg = c.line, bg = c.bg1 })
  set("NoicePopupmenu", { fg = c.fg, bg = c.bg1 })
  set("NoicePopupmenuBorder", { fg = c.line, bg = c.bg1 })
  set("NoicePopupmenuMatch", { fg = c.accent, bold = true })
  set("NoicePopupmenuSelected", { fg = c.fg, bg = c.bg2 })
  set("NoiceFormatProgressDone", { fg = c.on_accent, bg = c.green })
  set("NoiceFormatProgressTodo", { fg = c.mute, bg = c.bg2 })
  set("NoiceLspProgressClient", { fg = c.blue })
  set("NoiceLspProgressSpinner", { fg = c.mute })
  set("NoiceLspProgressTitle", { fg = c.mute })
  set("NoiceVirtualText", { fg = c.mute })
  set("NotifyBackground", { bg = c.bg1 })
  for _, level in ipairs({ { "ERROR", c.red }, { "WARN", c.yellow }, { "INFO", c.blue }, { "DEBUG", c.mute }, { "TRACE", c.magenta } }) do
    local name, color = level[1], level[2]
    set("Notify" .. name .. "Border", { fg = color, bg = c.bg1 })
    set("Notify" .. name .. "Icon", { fg = color })
    set("Notify" .. name .. "Title", { fg = color })
    set("Notify" .. name .. "Body", { fg = c.fg, bg = c.bg1 })
  end

  -- ── lazy.nvim / mason ──────────────────────────────────────────────────────
  set("LazyNormal", { fg = c.fg, bg = c.bg1 })
  set("LazyBackdrop", { bg = c.bg })
  set("LazyH1", { fg = c.on_accent, bg = c.accent, bold = true })
  set("LazyH2", { fg = c.fg, bold = true })
  set("LazyButton", { fg = c.fg, bg = c.bg2 })
  set("LazyButtonActive", { fg = c.on_accent, bg = c.accent, bold = true })
  set("LazyProgressDone", { fg = c.green })
  set("LazyProgressTodo", { fg = c.line })
  set("LazyCommit", { fg = c.green })
  set("LazyCommitIssue", { fg = c.magenta })
  set("LazyCommitType", { fg = c.mute })
  set("LazyCommitScope", { fg = c.fg2, italic = true })
  set("LazyDimmed", { fg = c.comment })
  set("LazyProp", { fg = c.mute })
  set("LazyValue", { fg = c.cyan })
  set("LazyUrl", { fg = c.blue, underline = true })
  set("LazyDir", { fg = c.fg2 })
  set("LazyLocal", { fg = c.fg2 })
  set("LazyNoCond", { fg = c.red })
  set("LazySpecial", { fg = c.blue })
  set("LazyTaskOutput", { fg = c.fg2 })
  set("LazyTaskError", { fg = c.red })
  set("LazyReasonCmd", { fg = c.yellow })
  set("LazyReasonEvent", { fg = c.magenta })
  set("LazyReasonFt", { fg = c.yellow })
  set("LazyReasonImport", { fg = c.fg })
  set("LazyReasonKeys", { fg = c.cyan })
  set("LazyReasonPlugin", { fg = c.blue })
  set("LazyReasonRuntime", { fg = c.magenta })
  set("LazyReasonSource", { fg = c.fg })
  set("LazyReasonStart", { fg = c.green })
  set("MasonNormal", { fg = c.fg, bg = c.bg1 })
  set("MasonHeader", { fg = c.on_accent, bg = c.accent, bold = true })
  set("MasonHeaderSecondary", { fg = c.on_accent, bg = c.blue, bold = true })
  set("MasonHighlight", { fg = c.blue })
  set("MasonHighlightBlock", { fg = c.on_accent, bg = c.blue })
  set("MasonHighlightBlockBold", { fg = c.on_accent, bg = c.blue, bold = true })
  set("MasonMuted", { fg = c.mute })
  set("MasonMutedBlock", { fg = c.mute, bg = c.bg2 })
  set("MasonError", { fg = c.red })

  -- ── indent guides, scopes, todo-comments, trouble, telescope ───────────────
  set("IblIndent", { fg = c.line })
  set("IblWhitespace", { fg = c.line })
  set("IblScope", { fg = c.frame })
  set("MiniIndentscopeSymbol", { fg = c.frame })
  set("MiniCursorword", { bg = c.bg2 })
  set("MiniCursorwordCurrent", { bg = c.bg2 })
  set("MiniTrailspace", { bg = c.red })
  set("MiniStarterHeader", { fg = c.fg })
  set("MiniStarterItemPrefix", { fg = c.mute })
  set("MiniStarterSection", { fg = c.mute })
  set("MiniPickMatchCurrent", { bg = c.bg2 })
  set("MiniPickMatchRanges", { fg = c.accent, bold = true })
  set("TodoBgFIX", { fg = c.bg, bg = c.red, bold = true })
  set("TodoBgTODO", { fg = c.bg, bg = c.blue, bold = true })
  set("TodoBgWARN", { fg = c.bg, bg = c.yellow, bold = true })
  set("TodoBgNOTE", { fg = c.bg, bg = c.cyan, bold = true })
  set("TodoBgPERF", { fg = c.bg, bg = c.magenta, bold = true })
  set("TodoBgHACK", { fg = c.bg, bg = c.yellow, bold = true })
  set("TodoFgFIX", { fg = c.red })
  set("TodoFgTODO", { fg = c.blue })
  set("TodoFgWARN", { fg = c.yellow })
  set("TodoFgNOTE", { fg = c.cyan })
  set("TodoFgPERF", { fg = c.magenta })
  set("TodoFgHACK", { fg = c.yellow })
  set("TroubleNormal", { fg = c.fg, bg = c.bg1 })
  set("TroubleNormalNC", { fg = c.fg, bg = c.bg1 })
  set("TroubleText", { fg = c.fg2 })
  set("TroubleCount", { fg = c.fg, bg = c.bg2 })
  set("TroubleIndent", { fg = c.line })
  set("TroubleDirectory", { fg = c.mute })
  set("TelescopeNormal", { fg = c.fg, bg = c.bg1 })
  set("TelescopeBorder", { fg = c.line, bg = c.bg1 })
  set("TelescopeTitle", { fg = c.fg, bg = c.bg1, bold = true })
  set("TelescopePromptNormal", { fg = c.fg, bg = c.bg1 })
  set("TelescopePromptBorder", { fg = c.line, bg = c.bg1 })
  set("TelescopePromptPrefix", { fg = c.blue })
  set("TelescopePromptCounter", { fg = c.mute })
  set("TelescopeResultsNormal", { fg = c.fg2, bg = c.bg1 })
  set("TelescopePreviewNormal", { fg = c.fg, bg = c.bg1 })
  set("TelescopeSelection", { fg = c.fg, bg = c.bg2 })
  set("TelescopeSelectionCaret", { fg = c.fg, bg = c.bg2 })
  set("TelescopeMatching", { fg = c.accent, bold = true })
  set("TelescopeMultiSelection", { fg = c.magenta })
  set("AlphaHeader", { fg = c.fg })
  set("AlphaButtons", { fg = c.fg2 })
  set("AlphaShortcut", { fg = c.fg, bold = true })
  set("AlphaFooter", { fg = c.mute })

  return h
end

--- The lualine theme: mode colours normal accent, insert green, visual magenta,
--- replace red, command blue (terminal green); mode chip in `on_accent`, then bg2, bg1.
function M.lualine(name)
  local c = M.palette(name or M.loaded())
  local function mode(color)
    return {
      a = { fg = c.on_accent, bg = color, gui = "bold" },
      b = { fg = c.fg, bg = c.bg2 },
      c = { fg = c.fg, bg = c.bg1 },
      x = { fg = c.mute, bg = c.bg1 },
      y = { fg = c.fg, bg = c.bg2 },
      z = { fg = c.on_accent, bg = color, gui = "bold" },
    }
  end
  return {
    normal = mode(c.accent),
    insert = mode(c.green),
    visual = mode(c.magenta),
    replace = mode(c.red),
    command = mode(c.blue),
    terminal = mode(c.green),
    inactive = {
      a = { fg = c.mute, bg = c.bg1 },
      b = { fg = c.mute, bg = c.bg1 },
      c = { fg = c.mute, bg = c.bg1 },
    },
  }
end

--- `:colorscheme ashd-<name>`: clear, apply the palette's highlight groups and its 16 ANSI
--- colours (`terminal_color_0..15`, the same as kitty's).
---@param name string|nil theme name; the current theme when nil
function M.load(name)
  local c, theme = M.palette(name)
  vim.cmd("highlight clear")
  if vim.fn.exists("syntax_on") == 1 then
    vim.cmd("syntax reset")
  end
  vim.o.termguicolors = true
  vim.o.background = "dark"
  vim.g.colors_name = "ashd-" .. theme
  -- a theme switch must not keep the old lualine theme module
  package.loaded["lualine.themes.ashd"] = nil
  for group, spec in pairs(M.highlights(c)) do
    vim.api.nvim_set_hl(0, group, spec)
  end
  for i, color in ipairs(c.ansi) do
    vim.g["terminal_color_" .. (i - 1)] = color
  end
  return theme
end

--- Number of highlight groups the colourscheme defines.
function M.count(name)
  local n = 0
  for _ in pairs(M.highlights((M.palette(name)))) do
    n = n + 1
  end
  return n
end

--- Follow `ashd theme set|apply`: a running Neovim recolours itself when the generated
--- palette file is rewritten (written by rename, so the directory is watched), as long as
--- an ashd colourscheme is active. Without the generated directory nothing is watched.
function M.watch()
  if M._watcher then
    return
  end
  local uv = vim.uv or vim.loop
  local watcher = uv.new_fs_event()
  local timer = uv.new_timer()
  if not watcher or not timer then
    return
  end
  local ok = watcher:start(palette.dir(), {}, function(err, file)
    if err or (file and file ~= "nvim.lua") then
      return
    end
    timer:stop()
    timer:start(60, 0, function()
      vim.schedule(function()
        local current = M.current()
        local active = vim.g.colors_name
        if current and type(active) == "string" and active:match("^ashd") then
          pcall(vim.cmd.colorscheme, "ashd-" .. current)
        end
      end)
    end)
  end)
  if ok then
    M._watcher = watcher
  else
    watcher:close()
    timer:close()
  end
end

return M
