# TOKENS — design-system values (5 themes)

Lumen (desk-10, `pages/desk-10-lumen-mono-prism.html`) replaced Dusk later: its column comes from that board (monochrome, white accent, the prism `#9B87F5 #5B9DFF #4FD1B5 #F2C14E #FF6B5B` for status and syntax colour); the sys-0x and det-14 boards still show Dusk. The prism is also its own token, `themes.lumen.prism` (5 colours, only Lumen has one): one dot per workspace on the `num` rail (01 violet … 05 red, then round again, 55 % unless active, window count beside it; the active workspace on a `surface-2` plate instead of the bar), and the niri focus ring as `active-gradient` violet → red `in="oklch longer hue"`, which passes the three colours between (the board's grey ring with a 1 px spectrum line on top is not something niri draws).

Copied verbatim from the decoded design pages in `pages/`. Ash is the reference/default theme.
Contrast ratios in parentheses are as printed on the mock (text vs `--surface`; `--on-accent` vs `--accent`; `--syn-comment` vs surface).
Keybindings that appear in the mockups are illustrative only; see `INDEX.md`.

Sources: `pages/sys-00-overview-and-principles.html`, `sys-01-color-5-themes.html`, `sys-02-typography.html`, `sys-03-shape-and-layout.html`, `sys-04-components-ash.html`, `sys-06-motion-live-animations.html`, `sys-07-icons.html`.

## 1. Colour tokens (17 tokens x 5 themes)

Source: `pages/sys-01-color-5-themes.html` ("Color tokens", 1840x1300). Semantic tokens are the same in every theme; only values change.

| token | role | Ash | Ink | Midnight | Moss | Lumen |
|---|---|---|---|---|---|---|
| `--bg` | wallpaper, canvas, behind panels | #111110 | #0E0F11 | #0B0D12 | #0C0E0C | #0A0A0A |
| `--surface` | rail, dock, status bar, scratchpad | #161615 | #15171A | #12151C | #121512 | #111111 |
| `--surface-2` | windows, cards, raised rows | #1B1B19 | #1A1D21 | #171B24 | #171B17 | #161616 |
| `--line` | dividers, inactive borders | #2A2A27 | #2A2E34 | #252B38 | #262C26 | #222222 |
| `--frame` | panel and window frames | #2A2A27 | #4A4F57 | #252B38 | #2E352E | #2E2E2E |
| `--fg` | primary text and icons | #DAD7CF (12.6:1) | #E6E2D9 (13.9:1) | #E3E6EE (14.6:1) | #DCE2D8 (13.9:1) | #EDEDED (16.1:1) |
| `--fg-muted` | labels, metadata, secondary text | #96938B (5.9:1) | #9C998F (6.3:1) | #9098A9 (6.3:1) | #8F998C (6.2:1) | #A1A1A1 (7.3:1) |
| `--accent` | focus, active, live data | #E0A458 | #FF5B3A | #7088FF | #A6D1A4 | #FFFFFF |
| `--on-accent` | text and icons on accent | #161615 (8.3:1) | #0E0F11 (6.2:1) | #0B0D12 (6.2:1) | #0C0E0C (11.3:1) | #0A0A0A (19.8:1) |
| `--ok` | success, connected, charging | #9DBF86 | #8FC48C | #8CCB9E | #C2D98A | #4FD1B5 |
| `--warn` | warning, low space | #E6C25A | #E7C35E | #E7C46A | #E3C266 | #F2C14E |
| `--err` | error, delete, critical | #E07A62 | #F2667A | #F07A7A | #E0806A | #FF6B5B |
| `--info` | help, network, sync | #8DB0D6 | #8DB4E2 | #7FC6E8 | #8EB8D2 | #5B9DFF |
| `--syn-keyword` | code keywords | #E0A458 | #FF6D4F | #8095FF | #A6D1A4 | #FFFFFF |
| `--syn-string` | strings | #C2BEB4 | #C9C5BC | #B7BDCB | #C3CABF | #A1A1A1 |
| `--syn-number` | numbers | #DAD7CF | #E6E2D9 | #E3E6EE | #DCE2D8 | #EDEDED |
| `--syn-comment` | comments, line numbers | #8A877F (5.0:1) | #8C8982 (5.1:1) | #7D8496 (4.9:1) | #7E887B (5.0:1) | #808080 (4.8:1) |

Note: `--accent` of each theme is also what the desktop pages use for the focus ring (`niri focus-ring active-color`), e.g. Ash `"#E0A458"`, Ink `"#FF5B3A"`, Midnight `"#7088FF"` (sys-05, desk-05..09).

## 2. Font pairs per theme

Source: `sys-01-color-5-themes.html` (column headers), `sys-02-typography.html` ("Pairs by theme"), `sys-00-overview-and-principles.html`.

| theme | sans (UI) | mono (data) |
|---|---|---|
| Ash | Inter | JetBrains Mono |
| Ink | IBM Plex Sans | IBM Plex Mono |
| Midnight | Inter Tight | Geist Mono |
| Moss | Geist | Geist Mono |
| Lumen | Geist | Geist Mono |

Typography page notes (sys-02):
- Caps only for labels, and only in mono.
- Numbers in status and tables use tabular-nums so they never jump.
- At most two weights per screen: 400 and 600 (500 for buttons).
- Cyrillic: every pair except Geist covers it; Moss and Midnight fall back to JetBrains Mono.

Overview principle (sys-00): "Mono for data" - time, sizes, paths, hotkeys and counters are monospace; interface labels are sans.

## 3. Type roles (seven roles, one scale for every theme; only the font pair changes)

Source: `pages/sys-02-typography.html`, section "Scale" (shown with the Ash pair, Inter + JetBrains Mono).

| role | spec (as printed) | sample text on mock |
|---|---|---|
| display | sans 28 / 34 . 600 . -0.015em | Scratchpad |
| title | sans 15 / 20 . 600 | Workspace 02 . code |
| body | sans 13 / 20 . 400 | Windows sit in columns on a strip that grows to the right. |
| ui | sans 12.5 / 16 . 500 | Rename Move Canvas |
| label | mono 10.5 / 14 . caps . +0.08em | SCROLL . COL 3/5 . 62% |
| code | mono 12 / 19 . 400 | center-focused-column "always" |
| numeric | mono 16 / 18 . 500 . tnum | 14:51 86% 9.4G |

(format = family size / line-height . weight . letter-spacing; "." stands for the middle-dot separator on the page.)

## 4. Spacing scale

Source: `pages/sys-03-shape-and-layout.html` ("Spacing is a multiple of 2").

| token | value |
|---|---|
| space-2 | 2px |
| space-4 | 4px |
| space-6 | 6px |
| space-8 | 8px |
| space-10 | 10px |
| space-12 | 12px |
| space-16 | 16px |
| space-24 | 24px |
| space-32 | 32px |

## 5. Radii per theme (panel / window / control, px)

Source: `pages/sys-03-shape-and-layout.html`, section "Radii". "Radius comes from the theme in three steps: panel, window, control."

| theme | panel | window | control |
|---|---|---|---|
| Ash | 0 | 0 | 0 |
| Ink | 0 | 0 | 0 |
| Midnight | 8 | 6 | 4 |
| Moss | 4 | 3 | 2 |
| Lumen | 0 | 0 | 0 |

Cross-check against desktop pages: desk-07 Midnight rail `border-radius: 8px`, windows `6px`; desk-08 Moss rail `4px`, windows `3px`; desk-10 Lumen: square everywhere, like Ash.

## 6. Theme structure table

Source: `pages/sys-03-shape-and-layout.html`, section "Theme structure". The "Radius" column there is the panel radius; "Gap" is the gap between panels/windows.

| theme | layout | rail (variant . width) | dock (variant . height) | scratchpad | radius | gap | default mode |
|---|---|---|---|---|---|---|---|
| Ash | attached | num . 64px | bar . 52px | stack | 0px | 0px | niri |
| Ink | floating | thumb . 92px | split . 52px | tabs | 0px | 10px | canvas |
| Midnight | floating | pill . 60px | pill . 54px | stack | 8px | 10px | niri |
| Moss | floating | num . 64px | split . 52px | tabs | 4px | 8px | canvas |
| Lumen | attached | num . 64px | bar . 52px | stack | 0px | 0px | niri |

Screen grid (same page, Ash, 1920x1080, labelled "1:4"): rail 64 | scratch 340 | main (strip / canvas) | status 560 | dock 46 (raised to 52 in the build: room for the window indicator under the 40 px app tiles).
Measured in `desk-05` (Ash): rail `left 0, top 0, 64 x 1034`; main area `left 64, 1516 x 1034`; scratchpad `left 1580, 340 x 1034`; bottom bar `top 1034, 1920 x 46`.
Measured in floating themes (rail box / bar): Ink `left 10 top 10, 92 x 998` (desk-06); Midnight `left 10 top 10, 60 x 996` (desk-07); Moss `left 8 top 8, 64 x 1004` (desk-08). Lumen (desk-10) measures as Ash: rail `left 0, top 0, 64 x 1034`, main `left 64, 1516 x 1034`, scratchpad `left 1580, 340 x 1034`, bottom bar `top 1034, 1920 x 46` (52 in the build).

Layers (same page):

| layer | applies to |
|---|---|
| 0 . flat | panels, dock, status bar |
| 1 . window | windows; focus = accent frame |
| 2 . overlay | menus, submenus, toasts, OSD |

## 7. Shadows and line rules

Principle (sys-00): "Lines, not shadows. A 1px border separates layers. Only things floating above windows cast a shadow: menus, toasts, submenus."

| where | value | source |
|---|---|---|
| layer 2 overlay sample | `box-shadow: 0 18px 40px rgba(0,0,0,.35)` | sys-03 (Layers), sys-04 (menu, toast) |
| flyout in motion demo | `box-shadow: 0 12px 30px rgba(0,0,0,.4)` | sys-06 |
| large modals / popups in details pages | `box-shadow: 0 24px 60px rgba(0,0,0,.45)` (most overlays) | det-00, 01, 02, 04, 05, 06, 08, 09, 10, 11, 12, 13 (grep `0 24px 60px`) |
| one large modal (FM quick-look) | `box-shadow: 0 30px 80px rgba(0,0,0,.55)` | det-00-fm-main-screen-interactive (single use) |
| screenshot region dim (hole cut-out) | `box-shadow: 0 0 0 4000px rgba(0,0,0,.58)` | det-08-screenshot-recording |
| focus indicator (components) | 1px outline with 2px offset (`outline:1px solid <fg>; outline-offset:2px`) | sys-04, global style in every page |

## 8. Icons

Source: `pages/sys-07-icons.html`. 24 grid, 1.6 stroke, round caps and joins. Fills only on indicators (battery). Colour is `currentColor`.
Sizes: 13px, 14px, 16px, 18px, 22px - "13-14 in dense rows and buttons, 16 in status and menus, 18 in the dock, 22 in empty states."
Session buttons (det-13): 40 x 40 with 17px icon.

## 9. Motion

Source: `pages/sys-06-motion-live-animations.html` ("Motion . live animations", 1840x1500). Intro: "Space uses niri springs, appearance uses short tweens. Values come from the niri config, extended for the shell."

### Durations

| name | value | used for |
|---|---|---|
| instant | 80 ms | hover, press |
| fast | 120-160 ms | submenus, flyouts, tooltips |
| base | 180-240 ms | toasts, crossfades, mode switch |
| slow | 300 ms | lock screen |

### Curves

| name | value | used for |
|---|---|---|
| standard | `cubic-bezier(.2, .8, .2, 1)` | hover, focus, flyouts |
| enter . out-expo | `cubic-bezier(.16, 1, .3, 1)` | window open, launcher |
| exit . out-quad | `cubic-bezier(.5, 1, .89, 1)` | close, dismiss |
| linear | `cubic-bezier(0, 0, 1, 1)` | toast timer, progress |

### Springs (damping . stiffness)

| use | damping | stiffness |
|---|---|---|
| view . window move/resize | 1.0 | 800 |
| workspace switch | 1.0 | 1000 |
| canvas zoom | 1.0 | 600 |
| canvas pan . fly-to | 1.0 | 500 |
| scratchpad | 1.0 | 700 |
| wrong password shake | 0.4 | 900 |

### niri animations block (as printed, label "niri . config.kdl")

```kdl
animations {
    window-open { duration-ms 150; curve "ease-out-expo"; }
    window-close { duration-ms 150; curve "ease-out-quad"; }
    horizontal-view-movement {
        spring damping-ratio=1.0 stiffness=800 epsilon=0.0001
    }
    workspace-switch {
        spring damping-ratio=1.0 stiffness=1000 epsilon=0.0001
    }
    window-movement { spring damping-ratio=1.0 stiffness=800 epsilon=0.0001; }
    config-notification-open-close { spring damping-ratio=1.0 stiffness=1000 epsilon=0.001; }
}
```

### Stated rules

- No bounce: every UI spring has damping 1.0. The one exception is the error shake.
- Anything spatial (strip, workspaces, canvas) is a spring. Anything that appears is a tween.
- Exits are about a third faster than entrances.
- List filtering is never animated: results are instant.
- Reduce motion: movement -> 0 ms, only 80 ms fades remain. (Every page also ships `@media (prefers-reduced-motion: reduce){*{animation-duration:1ms!important;animation-iteration-count:1!important;transition-duration:1ms!important}}`.)
- Critical (battery 5%) pulses twice, then stays still - no endless blinking.

### Per-animation labels on the live demos (sys-06)

| demo | label as printed |
|---|---|
| Column strip | spring 1.0 / 800 |
| Window open | 150 . out-expo . .95->1 |
| Workspace switch | spring 1.0 / 1000 |
| Rail submenu | 120 in . 100 out |
| Scratchpad | spring 1.0 / 700 . stagger 60 |
| Toast | 180 in . linear timer |
| Canvas zoom | spring 1.0 / 600 . from cursor |
| Volume OSD | 100 . hold 1200 . 200 |
| Dock indicator | 160 . standard |
| Launcher | 140 . out-expo . .98->1 |
| Wrong password | spring 0.4 / 900 |
| Scroll <-> Canvas | 280 . out-cubic |

Also seen in desk-05 inline CSS (grep `transition:`): strip `transition: transform 260ms cubic-bezier(.2,.8,.2,1)`; focus ring `transition: left 240ms cubic-bezier(.2,.8,.2,1), width 240ms cubic-bezier(.2,.8,.2,1)`; canvas plane zoom `transition: transform 220ms`; one `transition: all 220ms`. Canvas zoom stops in the Ash script: `Z = [0.4, 0.5, 0.62, 0.75, 0.9, 1.0]`; canvas plane `2800 x 1700`, minimap scale `0.084286`, viewport `1516 x 1034` (desk-05 script).

## 10. Overview principles (sys-00)

1. One accent - colour only marks focus, active state and live data; everything else is four background steps and two text steps.
2. Lines, not shadows.
3. Mono for data.
4. Motion is physics - the strip glides, windows grow from a point, no bounce, no flicker; springs with damping 1.0.

Counts printed: 5 themes, 17 colour tokens, 4 durations. System summary: "A system for a niri desktop: workspaces on the left, status bar bottom-left, dock, scratchpad on the right and two window modes - the strip and the infinite canvas."


## 11. Terminal and editor colours (det-14)

Source: `pages/det-14-terminal-and-lazyvim-themes-interactive.html` (script `D`). Stored in tokens.json as `themes.<t>.code`. The rest of the board palette is already a semantic token: `c_bg` = `--bg`, `c_bg1` = `--surface`, `c_bg2` = `--surface-2`, `c_mute` = `--fg-muted`, `c_comment` = `--syn-comment`, `c_red` = `--err`, `c_green` = `--ok`, `c_yellow` = `--warn` (`c_blue` equals `--info` in every theme except Midnight, where `--info` is the board's cyan). `ansi` is `a0..a15`, shared by kitty `color0..15`, Neovim `terminal_color_0..15` and starship.

| token | role | Ash | Ink | Midnight | Moss | Lumen |
|---|---|---|---|---|---|---|
| `fg-2` | second text step: object keys, parameters | #C2BEB4 | #C9C5BC | #B7BDCB | #C3CABF | #C2C2C2 |
| `blue` | types, diagnostics (info), ANSI 4 | #8DB0D6 | #8DB4E2 | #8DA0FF | #8EB8D2 | #5B9DFF |
| `magenta` | numbers, constants, booleans, ANSI 5 | #C99BC4 | #C9A0DC | #C49BF0 | #C9A3C6 | #9B87F5 |
| `cyan` | hints, ANSI 6 | #86C1B9 | #7FC9C4 | #7FC6E8 | #8FCCB8 | #67D3E0 |
| `string` | strings | #9DBF86 | #8FC48C | #8CCB9E | #D9C08A | #A1A1A1 |
| `type` | types | #8DB0D6 | #8DB4E2 | #8CCBC0 | #8EB8D2 | #5B9DFF |
| `selection` | kitty / Visual selection tint | #463927 | #4C2B26 | #2B3354 | #364336 | #333333 |
| `search` | search match tint | #594429 | #622A1F | #2E3865 | #425241 | #474747 |
| `ansi 0` | ANSI 0 | #2A2A27 | #2A2E34 | #252B38 | #262C26 | #222222 |
| `ansi 1` | ANSI 1 | #E07A62 | #F2667A | #F07A7A | #E0806A | #FF6B5B |
| `ansi 2` | ANSI 2 | #9DBF86 | #8FC48C | #8CCB9E | #C2D98A | #4FD1B5 |
| `ansi 3` | ANSI 3 | #E6C25A | #E7C35E | #E7C46A | #E3C266 | #F2C14E |
| `ansi 4` | ANSI 4 | #8DB0D6 | #8DB4E2 | #8DA0FF | #8EB8D2 | #5B9DFF |
| `ansi 5` | ANSI 5 | #C99BC4 | #C9A0DC | #C49BF0 | #C9A3C6 | #9B87F5 |
| `ansi 6` | ANSI 6 | #86C1B9 | #7FC9C4 | #7FC6E8 | #8FCCB8 | #67D3E0 |
| `ansi 7` | ANSI 7 | #C2BEB4 | #C9C5BC | #B7BDCB | #C3CABF | #C2C2C2 |
| `ansi 8` | ANSI 8 | #8A877F | #8C8982 | #7D8496 | #7E887B | #808080 |
| `ansi 9` | ANSI 9 | #E6927E | #F48292 | #F39292 | #E69785 | #FF8A7D |
| `ansi 10` | ANSI 10 | #AFCB9C | #A3CFA1 | #A1D4AF | #CDE09F | #74DDC6 |
| `ansi 11` | ANSI 11 | #EACD78 | #EBCE7B | #EBCF85 | #E8CD82 | #F5CF72 |
| `ansi 12` | ANSI 12 | #A2BEDD | #A2C2E7 | #A2B1FF | #A2C5DA | #7DB2FF |
| `ansi 13` | ANSI 13 | #D3ADCF | #D3B1E2 | #CFADF3 | #D3B4D0 | #B2A2F8 |
| `ansi 14` | ANSI 14 | #9CCCC6 | #96D3CF | #96D0EC | #A3D5C5 | #89DDE8 |
| `ansi 15` | ANSI 15 | #E7E5E0 | #EFECE6 | #EDEFF4 | #E8ECE6 | #F5F5F5 |

ANSI 0..8 are `--line`, red, green, yellow, blue, magenta, cyan, `fg-2`, `--syn-comment`; the bright colours 9..15 are listed as drawn.
