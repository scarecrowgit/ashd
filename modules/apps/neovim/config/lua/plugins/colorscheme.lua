return {
  -- ashd colourschemes (:colorscheme ashd-ash ... ashd-dusk, colors/ashd-*.lua; highlight
  -- groups in lua/ashd/init.lua; the palettes come from `ashd theme apply`, no network).
  -- Starts the one `ashd theme set` chose and follows later switches in this running nvim.
  {
    "ashd-theme",
    dir = vim.fn.stdpath("config") .. "/lua/ashd",
    lazy = false,
    priority = 1000,
    config = function()
      local ashd = require("ashd")
      local current = ashd.current()
      if current then
        vim.cmd.colorscheme("ashd-" .. current)
        ashd.watch()
      else
        vim.notify("ashd: no generated palette yet, run `ashd theme apply`", vim.log.levels.WARN)
      end
      -- diagnostics as virtual text on a bg1 chip (Diagnostic*VirtualText* groups)
      vim.diagnostic.config({ virtual_text = { prefix = "■", spacing = 2 } })
    end,
  },

  -- LazyVim plugin spec: select the colourscheme through LazyVim's own option. A no-op when
  -- LazyVim itself is not installed (optional = true).
  {
    "LazyVim/LazyVim",
    optional = true,
    opts = {
      colorscheme = function()
        local current = require("ashd").current()
        if current then
          vim.cmd.colorscheme("ashd-" .. current)
        end
      end,
    },
  },

  -- Monochrome custom theme (ported from wh1tepearl/dotfiles; :colorscheme ghostty)
  {
    "ghostty-theme",
    dir = vim.fn.stdpath("config") .. "/lua/ghostty-theme",
    lazy = true,
    config = function()
      require("ghostty-theme").setup()
    end,
  },

  -- Catppuccin (disabled)
  {
    "catppuccin/nvim",
    name = "catppuccin",
    lazy = true,
    priority = 999,
    opts = {
      flavour = "mocha",
      transparent_background = false,
      term_colors = true,
      integrations = {
        cmp = true,
        gitsigns = true,
        nvimtree = true,
        telescope = true,
        treesitter = true,
        notify = true,
        mini = true,
      },
    },
    config = function(_, opts)
      require("catppuccin").setup(opts)
    end,
  },

  -- Tokyo Night theme (optional alternative)
  {
    "folke/tokyonight.nvim",
    lazy = true,
    priority = 999,
    opts = {
      style = "night", -- storm, moon, night, day
      transparent = false,
      terminal_colors = true,
      styles = {
        comments = { italic = true },
        keywords = { italic = true },
        functions = {},
        variables = {},
      },
    },
  },
}
