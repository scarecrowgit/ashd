return {
  -- Monochrome file icons in the second text step (fg2) of the ashd palette; accent stays
  -- for keywords, the cursor, matches and the active tab.
  {
    "nvim-tree/nvim-web-devicons",
    config = function()
      local function setup()
        local color
        local ok, c = pcall(function()
          return require("ashd").palette()
        end)
        if ok then
          color = c.fg2
        end
        require("nvim-web-devicons").setup({
          -- With color_icons off, every icon uses the default icon's color
          color_icons = false,
          default = true,
          override = {
            default_icon = { icon = "", color = color, name = "Default" },
          },
        })
      end
      setup()
      vim.api.nvim_create_autocmd("ColorScheme", { callback = setup })
    end,
  },
}
