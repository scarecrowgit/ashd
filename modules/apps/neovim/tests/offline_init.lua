-- Offline stand-in for the LazyVim setup, for screenshots of the colourschemes in the nested
-- session (`nvim -u offline_init.lua <file>`): the plugins the board draws (neo-tree,
-- bufferline, lualine, gitsigns, which-key) come from plain directories instead of lazy.nvim
-- cloning them, the theme from the repo's config directory.
--
--   ASHD_NVIM_CONFIG   modules/apps/neovim/config
--   ASHD_NVIM_PLUGINS  directory whose subdirectories are plugin roots (each has lua/)
--   ASHD_NVIM_DEMO=1   also show the board's diagnostics chips (=insert: in insert mode with a completion menu)
local config = assert(os.getenv("ASHD_NVIM_CONFIG"), "ASHD_NVIM_CONFIG")
local plugins = os.getenv("ASHD_NVIM_PLUGINS")
vim.opt.rtp:prepend(config)
if plugins then
  for _, dir in ipairs(vim.fn.glob(plugins .. "/*", false, true)) do
    vim.opt.rtp:append(dir)
  end
end

vim.g.mapleader = " "
vim.o.termguicolors = true
vim.o.number = true
vim.o.signcolumn = "yes"
vim.o.cursorline = true
vim.o.showmode = false
vim.o.laststatus = 3
vim.o.showtabline = 2
vim.o.shortmess = vim.o.shortmess .. "I"
vim.o.fillchars = "eob: "
vim.o.completeopt = "menu,menuone,noinsert"
vim.o.pumheight = 4
vim.o.wrap = false
vim.o.swapfile = false

local ashd = require("ashd")
local current = assert(ashd.current(), "no generated palette in $ASHD_STATE_DIR")
vim.cmd.colorscheme("ashd-" .. current)
ashd.watch()
vim.diagnostic.config({ virtual_text = { prefix = "■", spacing = 2 }, signs = false, underline = false })

local function setup(name, opts)
  local ok, mod = pcall(require, name)
  if ok then
    mod.setup(opts or {})
  else
    print("offline_init: " .. name .. " missing")
  end
end

setup("nvim-web-devicons", { color_icons = false })
setup("neo-tree", {
  close_if_last_window = false,
  enable_git_status = true,
  window = { width = 30, mappings = { ["<space>"] = "none" } },
  default_component_configs = {
    indent = { with_expanders = true, expander_collapsed = "▸", expander_expanded = "▾" },
    icon = { folder_closed = "", folder_open = "", folder_empty = "", default = "" },
    git_status = { symbols = { modified = "M", added = "A", deleted = "D", untracked = "?", unstaged = "", staged = "", renamed = "R", conflict = "!" } },
  },
  filesystem = { follow_current_file = { enabled = true } },
})
setup("bufferline", {
  options = {
    offsets = { { filetype = "neo-tree", text = "", highlight = "NeoTreeNormal" } },
    show_buffer_close_icons = false,
    show_close_icon = false,
    separator_style = "none",
    indicator = { style = "none" },
    diagnostics = false,
  },
})
setup("gitsigns", {
  signs = { add = { text = "▎" }, change = { text = "▎" }, delete = { text = "" }, topdelete = { text = "" }, changedelete = { text = "▎" }, untracked = { text = "▎" } },
})
setup("which-key", {})
setup("lualine", {
  options = {
    theme = "ashd",
    globalstatus = true,
    component_separators = { left = "", right = "" },
    section_separators = { left = "", right = "" },
  },
  sections = {
    lualine_a = { "mode" },
    lualine_b = { "branch" },
    lualine_c = {
      { "filename", path = 1, symbols = { modified = " ●", readonly = "", unnamed = "" } },
      { "diagnostics", symbols = { error = "■ ", warn = "▲ ", hint = "● ", info = "● " } },
    },
    lualine_x = { "filetype", "encoding" },
    lualine_y = { "location" },
    lualine_z = { "progress" },
  },
})

local demo = os.getenv("ASHD_NVIM_DEMO")
if demo == "1" or demo == "insert" then
  vim.api.nvim_create_autocmd("VimEnter", {
    once = true,
    callback = function()
      vim.defer_fn(function()
        vim.cmd("Neotree show left")
        vim.cmd("wincmd l")
        local buf = vim.api.nvim_get_current_buf()
        local ns = vim.api.nvim_create_namespace("ashd-demo")
        local lines = vim.api.nvim_buf_line_count(buf)
        local items = {}
        for _, d in ipairs({
          { lnum = 8, severity = vim.diagnostic.severity.HINT, message = "unused: `_`" },
          { lnum = 12, severity = vim.diagnostic.severity.WARN, message = "undefined field `colorschem`" },
        }) do
          if d.lnum < lines then
            items[#items + 1] = { lnum = d.lnum, col = 0, severity = d.severity, message = d.message }
          end
        end
        vim.diagnostic.set(ns, buf, items, {})
        vim.api.nvim_win_set_cursor(0, { math.min(13, lines), 0 })
        vim.cmd("normal! $")
        if demo ~= "insert" then
          return
        end
        vim.cmd("startinsert!")
        vim.defer_fn(function()
          local col = vim.fn.col(".")
          vim.fn.complete(col - 10, {
            { word = "colorscheme", kind = "Field" },
            { word = "colors_name", kind = "Variable" },
            { word = "color_column", kind = "Option" },
            { word = "color", kind = "Field" },
          })
        end, 300)
      end, 300)
    end,
  })
end
