# Ash layout: flat, square, 1px amber focus ring, no borders or shadows.
# The `include` of the generated theme (niri.nix) may override the colours later.
{ ... }:

''
  prefer-no-csd

  layout {
      gaps 12
      center-focused-column "always"

      preset-column-widths {
          proportion 0.33333
          proportion 0.5
          proportion 0.66667
      }
      default-column-width { proportion 0.5; }

      focus-ring {
          width 1
          active-color "#E0A458"
          inactive-color "#2A2A27"
      }
      border { off; }
      shadow { off; }

      background-color "#111110"
  }

  window-rule {
      geometry-corner-radius 0
      clip-to-geometry true
  }
''
