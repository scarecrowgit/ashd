return {
  -- Monochrome file icons: everything in the iNiR accent color
  {
    "nvim-tree/nvim-web-devicons",
    opts = function()
      local ok, palette = pcall(function()
        return require("inir.palette").load(require("inir.config").resolve())
      end)
      local colors = ok and palette or require("ghostty-theme.colors")
      return {
        -- With color_icons off, every icon uses the default icon's color
        color_icons = false,
        default = true,
        override = {
          default_icon = { icon = "", color = colors.accent, name = "Default" },
        },
      }
    end,
  },
}
