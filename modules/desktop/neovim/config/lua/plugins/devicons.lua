return {
  -- Monochrome file icons: everything in the wallpaper accent color
  {
    "nvim-tree/nvim-web-devicons",
    opts = function()
      local colors = require("ghostty-theme.colors")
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
