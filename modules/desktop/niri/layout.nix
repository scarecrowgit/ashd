# Layout of the session: what the two designs of the shell share, and Ash (the old look, "classic"
# in tokens.json) as the fallback for the rest.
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
#     (39 px in Ash for the strip header and the focus ring, 0 in Lumen), so the one below
#     is only the value used before the first `ashd theme apply`.
#   - `off` on border / focus-ring is sticky unless `on` is written later: both blocks
#     say `on` explicitly here and in the fragment.
#   - `active-color` also drops an earlier `active-gradient`, so a plain theme is plain.
#   - what a fragment leaves out comes from here, also when the theme before had written it:
#     niri reads everything again. The sizes of the canvas captions (`title-labels-*`) and the
#     movements in animations.nix are Lumen's values, which its fragment leaves out and Ash's
#     (`niri_classic`) overrides.
#   - `window-rule`s accumulate; for the same property the later rule wins, so the
#     fragment's corner-radius rule (included last) overrides the one below.
# Without the shell (no generated file) the Ash values below are the whole story.
{ lib, cfg }:

let
  # Ash tokens (ashd/tokens/tokens.json, ashd-tokens): the fallback until `ashd theme
  # apply` has written the fragment.
  ash = {
    bg = "#111110";
    surface = "#161615";
    surface2 = "#1B1B19";
    line = "#2A2A27";
    frame = "#2A2A27";
    fg = "#DAD7CF";
    muted = "#96938B";
    accent = "#E0A458";
    err = "#E07A62";
    mono = "JetBrains Mono";
  };
in

''
  prefer-no-csd

  layout {
      gaps 12
      // Fork option: the columns of a strip share the width of the screen while there are at
      // most two of them: a lone window takes all of it, two are halves, the third and later
      // open as halves and the strip scrolls. A column whose width was set by hand keeps it.
      // With "never" the strip is shown whole whenever it fits, and a window that gets the
      // focus moves the view only as far as it needs to be seen whole.
      share-width-up-to 2
      center-focused-column "never"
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
      // Room for the shell's strip header and the ring of the topmost windows.
      struts { top 39; }
      preset-column-widths {
          proportion 0.33333
          proportion 0.5
          proportion 0.66667
      }
      default-column-width { proportion 0.5; }

      // 1px window frame; on a canvas it turns accent (canvas-style "border" below).
      border {
          on
          width 1
          active-color "${ash.frame}"
          inactive-color "${ash.frame}"
          urgent-color "${ash.err}"
      }
      // 1px accent ring 4px outside the focused window (strip mode).
      focus-ring {
          on
          width 1
          gap 4
          active-color "${ash.accent}"
          inactive-color "${ash.frame}"
          urgent-color "${ash.err}"
          canvas-style "border"
      }
      shadow { off; }

      // Compositor-drawn title strip above every window (Lumen turns it off).
      title-bar {
          height 28
          font "${ash.mono} 11"
          padding 12
          background-color "${ash.surface2}"
          text-color "${ash.fg}"
          muted-color "${ash.muted}"
          line-color "${ash.line}"
          line-width 1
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
          // out over the last 0.1 below `title-labels-below`. These are Lumen's: 1.1 shows them at
          // every zoom up to 1, because its windows have no title strips that would name them. Ash
          // has 0.7 and 12, from its fragment.
          title-labels true
          title-labels-below 1.1
          title-labels-size 13
          pan-step 120
          grid "lines"
          grid-spacing 80
          grid-color "${ash.surface}"
          grid-line-width 1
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

  // The largest zoom of the overview with one column of workspaces (Ash): the fork makes it smaller
  // where a monitor's workspaces and strips need it. The backdrop, the look of the labels and
  // Lumen's `rows { }`, for which neither of the two below does anything, are in the theme fragment.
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
