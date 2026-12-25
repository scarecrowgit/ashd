# Layout of the session: the static (Ash) values of the fork's layout, window frame and
# canvas. Sizes are those of the Lumen design (boards Main, DeskCanvas and Rules).
#
# How this file and the generated theme fragment combine. niri.nix ends the config with
#
#     include optional=true "~/.local/state/ashd/generated/niri.kdl"
#
# (rewritten by `ashd theme apply`, ashd-tokens `niri_kdl`). niri parses an included file
# into the SAME config object, in order, at the point of the `include` node, and every
# section merges field by field with what came before: niri-config `Config::parse`
# hands the include the shared config; `Layout::merge_with` merges focus-ring, border,
# shadow, insert-hint, canvas (incl. grid / region keys) and title-bar per field and
# overwrites only the keys the part contains. So this block can stay complete and the
# fragment only restates the theme-dependent keys. Checked with the fork's `niri
# validate`: a second `layout` node inside ONE file is a "duplicate node" error, while
# the same node in an included file is accepted and merged, and a bad value in the
# included layout is reported as "failed to parse included config" (README.md).
# Things that do not merge as one would expect, and the generator accounts for them:
#   - `struts` merges per side across includes, but a side set in both parts takes the
#     later value (the fragment's). The fragment writes `struts { top }` for every theme
#     (0 in both: the bar and the rail reserve their room themselves, nothing sits at the
#     top), so there is none here.
#   - `off` on border / focus-ring is sticky unless `on` is written later: both blocks
#     say `on` explicitly here and in the fragment.
#   - `active-color` also drops an earlier `active-gradient`, so a plain theme is plain.
#   - `window-rule`s accumulate; for the same property the later rule wins, so the
#     fragment's corner-radius rule (included last) overrides the one below.
# Without the shell (no generated file) the Ash values below are the whole story.
{ lib, cfg }:

let
  # Ash tokens (ashd/tokens/tokens.json, ashd-tokens): the fallback until `ashd theme
  # apply` has written the fragment.
  ash = {
    bg = "#111110";
    line = "#2A2A27";
    muted = "#96938B";
    subtle = "#8A877F";
    accent = "#E0A458";
    err = "#E07A62";
    sans = "Inter";
    mono = "JetBrains Mono";
  };
in

''
  prefer-no-csd

  layout {
      gaps 12
      center-focused-column "always"
      // Theme default; the generated fragment sets it (strip in both themes).
      default-workspace-mode "strip"
      // Fork option: Super+N (`focus-workspace N`, `move-column-to-workspace N`) creates
      // workspace N right away, and empty workspaces below a used one stay, so workspace
      // numbers never shift; only trailing empty workspaces are removed.
      create-workspaces-by-index
      // Fork option: a fullscreen window gets a workspace of its own right after the one it
      // came from (no number, shown to the shell as an app); leaving fullscreen brings it
      // back there.
      fullscreen-workspaces
      background-color "${ash.bg}"
      preset-column-widths {
          proportion 0.33333
          proportion 0.5
          proportion 0.66667
      }
      default-column-width { proportion 0.5; }

      // A 1 px line around every window. On the focused one it is lit: the frame lies on the
      // border, without a gap, and the ring adds the half pixel that stands outside it (1.5 px
      // in the design; niri draws whole pixels, so it is one pixel at half strength).
      border {
          on
          width 1
          active-color "${ash.accent}"
          inactive-color "${ash.line}"
          urgent-color "${ash.err}"
      }
      focus-ring {
          on
          width 0.5
          gap 0
          active-color "${ash.accent}"
          active-gradient from="${ash.accent}80" to="${ash.accent}80" angle=100
          // No ring while a panel of the shell has the keyboard.
          inactive-color "#00000000"
          urgent-color "#00000000"
          // The same frame on a canvas.
          canvas-style "ring"
      }
      shadow { off; }

      // No title strips. The font and the colours are used by the captions above the windows
      // of a canvas (`title-labels` below).
      title-bar {
          off
          font "${ash.sans} 13"
          background-color "${ash.bg}"
          text-color "${ash.subtle}"
      }

      // The infinite canvas (mode of a workspace: strip or canvas).
      canvas {
          default-zoom 1.0
          // Mod+Equal / Mod+Minus step through these (about x1.35 per press); the first and
          // last are the zoom limits for every kind of zoom.
          zoom-steps 0.4 0.55 0.75 1.0
          // Zoom feel (tune here): Mod+scroll over a canvas zooms continuously at the pointer
          // by this factor per wheel notch (1 = off, the Mod+wheel binds take over); its
          // spring is `canvas-wheel-zoom` in animations.nix.
          wheel-zoom-factor 1.2
          // Supersampled window contents when zoomed out (false: plain bilinear, aliased).
          smooth-zoom-out true
          // Crisp zoom (fork): windows are told to render at output scale x zoom once the
          // zoom has rested for 120 ms, so text is native instead of resampled. Hard-coded
          // like the keys around it (no option). Chromium/Electron apps are opted out by
          // `ashd.windowRules.noCanvasRescale` (rules.nix); false here: all windows keep
          // the output scale.
          rescale-clients true
          // Window titles above canvas windows, at a constant size on the screen (px). They fade
          // out over the last 0.1 below `title-labels-below`; 1.1 shows them at every zoom up to
          // 1, because windows have no title strips that would name them.
          title-labels true
          title-labels-below 1.1
          title-labels-size 13
          pan-step 120
          grid "dots"
          grid-spacing 24
          grid-color "${ash.line}"
          grid-line-width 2
          background-color "${ash.bg}"
          region-color "${ash.line}"
          region-label-color "${ash.muted}"
          region-font "${ash.mono} 16"
      }
  }

  window-rule {
      geometry-corner-radius 0
      clip-to-geometry true
  }

  // The largest zoom of the overview: the fork makes it smaller where a monitor's workspaces and
  // strips need it. The backdrop and the look of the workspace labels are in the theme fragment,
  // and so is `rows { }`, the layout of the design, once the niri input has it
  // (ashd-tokens, NIRI_FOCUS_LIGHT); neither of the two below does anything then.
  overview {
      zoom 0.5
      // Here so that a niri without it fails the build's config check, not the login.
      workspace-label { }
  }

  // Fork option: over a fullscreen window, resting the pointer against the left or bottom
  // edge slides the shell's rail or bar (with the dock) in; they slide out when the pointer
  // leaves them. Never while a game holds the pointer (pointer lock / confinement), a button
  // is held or a grab is active. The rail waits longer than the bar: fullscreen apps with a
  // left sidebar (file manager, activity monitor) get the pointer at that edge on the way to
  // the sidebar, and the rail would cover it. The panels also slide (instead of popping) when a window
  // enters or leaves fullscreen.
  edge-reveal {
      on
      dwell-ms 150
      left-dwell-ms 600
      hide-delay-ms 400
      namespace "^ashd-(rail|bar)$"
  }

  // Fork options for the hot corner (top left, opens and closes the overview): it works over a
  // fullscreen window too, and it holds still while a surface of the shell has the keyboard for
  // itself. Else a screen capture was lost when the pointer came into the corner.
  gestures {
      hot-corners-over-fullscreen
      hot-corners-off-under-overlay
  }
''
