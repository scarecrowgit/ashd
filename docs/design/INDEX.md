# INDEX — design reference extracts

Plain-text, greppable extracts of the exported design mockups (`Linux rice - UI-design-sys.html`, `UI-desktops.html`, `UI-details.html`). Page numbering (`NN`) is the **0-based** index in each bundle's `page_order`, so `desk-05` is the 6th desktop board (Ash) and `sys-01` is the Color board.

The original bundles are in `exports/` (see its README for the file names). The file manager's developer handoff (spec, tokens, interactive prototype, screenshots) is in `fm-handoff/`.

## Two designs: `lumen` follows the Lumen boards, `ash` these pages

Since December 2026 the theme decides the whole look of the shell (rail, bar, dock, popups, lock, login,
switcher), not only its colours. Behaviour is one for both.

- `ash` is the shell as it was before (commit `08ac11d`), which came from the pages below (desk-05, det-04 to
  det-13): strip header, title strips, the accent ring with a gap, the one-page quick settings, the old lock
  and login. Its numbers are in `metrics::classic`, its drawings in `assets/icons/classic/`, its views in each
  panel's `src/classic/` (ashd/ARCHITECTURE.md, "Two designs"). Its overview is new: niri's column of
  workspaces as labelled cards with a small search card.
- `lumen` is built from the Lumen boards, which are not in this repository. Its numbers are in `ashd-tokens`
  (`metrics`, `motion::lumen`), every fixed number in a test names its board. Of the pages below desk-10 and
  lumen-login are its forerunners.

What holds for `lumen`:

- **Corners and icons are stricter than the boards** (owner, 2026-12-26: "for now the third" of three drafts):
  popups 4, buttons, fields, rows and days 2, key caps, tick boxes, segments, switches and slider nodes 0; icons
  with square ends, sharp joins and no rounded corners, 25 of them redrawn from straight lines. Round stay the
  radio mark, marks of a few px and what is a circle by nature. `ASHD_STRICT=0` shows the boards' own look,
  1 the step between.
- **Light**: one lit frame at a time (the focused window, or the popup or dialog over it; toasts and the
  hover card never). States are words, brightness or the white "needs you now" card; no red, green or
  amber.
- **The focused window** has a 1.5 px spectrum frame and a glow; a popup takes the light. The white beam the
  boards draw to it is not used (owner, 2026-12-25). The switcher is a band across the middle, the overview all
  strips in rows with captions. All drawn by niri.
- **Bar and rail**: no plates; controls turn white over 180 ms, an open popup puts a 1 px line on the bar's
  top edge. The rail has the prism, plain numbers and one 2×20 tick on the hairline. Headphones in the bar
  replace the rolling Bluetooth slot. The hover card is the popup box without the light, the rename card has it.
- **Dock**: the glyph's brightness is the state; one mark per window up to four, the focused one 16 px in the
  spectrum; from five one mark and the total. No launcher button. Zen, Obsidian, Spotify, Claude and AyuGram
  have their own marks, Discord too, the other apps the boards' line glyphs. A Wi-Fi that works is its glyph
  alone in the bar; the network's name is in quick settings.
- **Launcher**: 680 wide at y 212 over the scrim; a thread of light runs from the field to the selected row;
  the footer of modes is always there. **Clipboard**: a 332 px list and a preview, actions in the footer; with
  nothing listed only the header and a sentence. **Cheatsheet**: four columns filled in order, one keycap per
  combination without Super, opposite keys share a row; typing fades what does not match to 22 %.
- **Quick settings** has no footer; a setting with two or three values (Stay awake, Theme) is picked in its row,
  without a page; Escape and Backspace go one page back, Escape on the first page closes.
  In the session menu Log out, Reboot and Shut down count ten seconds in place of their row; another of the
  three takes the countdown over, a 600 ms hold skips it. No scrim, no red.
- **Notifications**: the centre stands at x 76 with two notes per app and do-not-disturb at the bottom. Toasts
  last 5 s and hide under popups but not under the overview. Network events are one line. The OSD is
  300×56 with a line of light and a node; muted says "off". Over a fullscreen window all of them stand at the
  edges of the screen and move when the bar or the rail comes in.
- **Scratchpad**: four sections (three screenshots, four clipboard entries) between a fixed header and a fixed
  command row, no search. **Capture**: a three-pick toolbar with Cancel and Capture, a name-and-size tag, a 5 s
  card whose time stands while the pointer is on it. Nothing blinks.
- **Canvas**: the minimap shows the whole canvas with the view's coordinates and the zoom under it; the map and the overview share one
  search line.
- **Lock and login**: the lock shows a clock, the date and a hint; any key, click, tap or resume opens the
  field. The line is grey when empty, white when typed, dim while waiting, has a moving band while busy and turns
  rainbow when open (accent in Ash). No avatar, box or grid. Power buttons confirm in their own label. A login
  that cannot work shows the filled card.

## How to read these

- Each file under `pages/` is the decoded inner page template of one board: `<x-dc>` HTML with **inline styles carrying the px values** (`left/top/width/height`, `padding`, `gap`, `font-size`, `border-radius`, ...), plus the `text/x-dc` logic script(s) at the end (layout arrays, state, interpolated values). Pretty-printed to roughly one element per line; `grep -n` works. The JS runtime, React, fonts and base64 blobs were removed (their `@font-face` rules are stripped; the font families are listed in `TOKENS.md`).
- `{{var}}` is interpolation, `<sc-if value="{{x}}">` / `<sc-for>` are conditionals/loops, `sc-camel-*` attributes are camelCased event/SVG attributes (e.g. `sc-camel-view-box`). Hidden states (hover submenus, canvas mode, other tabs) live inside `<sc-if>` blocks - they are in the file even if the default view does not show them.
- **Ash is the default theme.** Reference geometry is `desk-05` (1920x1080, Ash). The five design-system themes are Ash, Ink, Midnight, Moss, Lumen (Lumen, desk-10, replaced Dusk; the sys-0x and det-14 boards still show Dusk); the desktops file has ten themes (Graphite, Paper, Frost, Signal, Cobalt are extra explorations, not in the design system tokens).
- Colours are hex literals. **Token names are in `pages/sys-01-color-5-themes.html`** (and `TOKENS.md`): map a hex back to a token via the Ash column (e.g. `#161615` = `--surface`, `#1B1B19` = `--surface-2`, `#2A2A27` = `--line`/`--frame`, `#DAD7CF` = `--fg`, `#96938B` = `--fg-muted`, `#E0A458` = `--accent`). Details pages are drawn in Ash.
- Board size = the iframe size the mock was designed at (px); the root `<div>` in each file repeats it as `width: Wpx; height: Hpx`.
- **Keybindings shown in the mockups (Mod+H/L, Mod+Z, Mod+S, Mod+D, Mod+V, Mod+R, Mod+shift+e, mod+shift+r, g h, ctrl+l, ...) must NOT be reused.** They are placeholder content. This project defines its own bindings in `docs/KEYBINDS.md`.
- Mock data (file names, 14:51 / fri 13 nov, 86% battery, ...) is placeholder text; only geometry, colour, type and motion values are normative.

## Surface -> page map

| shell surface | where to look | notes / grep anchors |
|---|---|---|
| rail (left workspace column) | `pages/desk-05-ash-soft-graphite-amber.html` | Ash: `left 0 top 0 width 64 height 1034`, bg `#161615`, border-right 1px `#2A2A27` (grep `width: 64px; height: 1034px`). Header cell 52px high (output name `DP-1`); workspace buttons start at `top: 64px`, gap 6. Variants: num 64 (Ash, Moss: desk-08, Lumen: desk-10), thumb 92 (Ink desk-06), pill 60 (Midnight desk-07) |
| rail hover submenus (workspace flyouts) | desk-05 `<sc-if value="{{o0}}">` .. `{{o4}}` | positioned `left 64px; top 60/122/184/246/308px`; rows "Rename / Move / Canvas"; timings in `sys-06` (Rail submenu 120 in / 100 out) |
| strip (niri scroll mode) canvas area | desk-05 `<sc-if value="{{isNiri}}">` | main area `left 64 top 0 width 1516 height 1034`; strip at `top 42`, column heights 980; column lefts/widths in the script `L = [0,454,1090,2029,2665]`, `Wd = [442,624,927,624,442]`; gap 12 |
| strip header | desk-05, first child of the main area | `left 12 right 12 top 10 height 24`: workspace label ("02 code"), mode word, column-position pips (one per column, 10px high, widths 31/44/...), "col N/5 . W%" , hint text |
| focus ring | desk-05, element with `border: 1px solid {{accent}}` after the strip columns | `top -4`, `height 988`, `border-radius 4px` (Ash, others vary), transition `left 240ms` |
| canvas mode (infinite canvas) | desk-05 `<sc-if value="{{isCanvas}}">` | plane 2800x1700 with 80px grid, dashed region frames ("dots", "research"), windows absolute-positioned |
| canvas HUD (top-left chip) | desk-05, `left 14px; top 12px; z-index 5` inside the canvas branch | mono 10.5px caps: workspace, "canvas", "focus: ...", zoom/pan hint |
| minimap (bottom-right of canvas) | desk-05, `right 14px; bottom 14px; width 260px` | contains "minimap", window count, zoom %, cursor `x y`; window rects `MS = 0.084286`, viewport rect `vw/vh` from the script |
| scratchpad (right panel) | desk-05, `left 1580px; top 0; width 340px; height 1034` | title "Scratchpad" 15px/600 + hint; search field 34px high; sections: Windows, Images, Clipboard; variant stack (Ash/Midnight/Lumen) vs tabs (Ink/Moss) |
| bottom bar (status bar + dock) | desk-05, `left 0; top 1034px; width 1920px; height 46px` | border-top 1px `#2A2A27`; Ash/Lumen 46px, Graphite/Signal 44px (desk-00/03), Ink/Moss split 52, Midnight pill 54 |
| status bar (bottom-left) | desk-05, first child of bottom bar (`left 0; top 0; height 46px; border-right`) | clock 16px mono (14:51) + date, cpu, mem, volume, battery, layout (EN); "status 560" in the screen grid |
| dock (bottom centre) | desk-05, `left 822px; top 0; height 46px; transform: translateX(-50%)` | Launcher button 36x36, app buttons, running/focused indicators; dock states in `sys-04` ("Rail and dock") |
| bottom-right group (workspace + mode toggle) | desk-05, `right 14px; top 0; height 46px` | "02 code <mode>" and Scroll / Canvas segment toggle |
| mode toggle (Scroll/Canvas) | desk-05 bottom-right; styles in `sys-04` ("Segments and tabs") | active segment bg = accent, fg = `--on-accent` |
| window chrome / titlebar | desk-05 (each column's first row) and `sys-04` "Window" | focused = 1px accent frame, unfocused = 1px `--frame` |
| components (buttons, inputs, toggles, tabs, badges, menu, tooltip, list rows, toast) | `pages/sys-04-components-ash.html` | all states |
| toast | `pages/det-05-notifications.html`, `sys-04` | "lives above the status bar" |
| notification centre | `pages/det-05-notifications.html` | Do-not-disturb, groups |
| launcher | `pages/det-04-launcher.html` | |
| file manager | `pages/det-00..det-03` | main, states, operations/menus, icon |
| OSD (volume/brightness/mic/caps/layout) | `pages/det-06-osd-and-quick-settings.html` | bottom-centre above dock, 1.2 s |
| quick settings (+ Wi-Fi/audio lists) | `pages/det-06-...` , `det-12-ethernet-...`, `det-13-session-...` | opens from status bar icons |
| lock screen | `pages/det-07-lock-screen.html` | |
| login screen (greetd) | `pages/lumen-login.html`, `pages/lumen-login-face.html` | follows `ashd.theme` unless `ashd.greeter.theme` names a theme; the pages show Lumen, `ash` has the old look; face sign-in only with an IR camera |
| screenshot / recording overlay | `pages/det-08-screenshot-recording.html` (+ `det-08-embedded-ash.html` backdrop) | |
| power menu, shutdown countdown, polkit, low-battery dialog | `pages/det-09-power-polkit-battery.html` | modal dim 60% |
| clipboard picker | `pages/det-10-clipboard-mod-v.html` (and clipboard section of scratchpad in desk-05) | |
| calendar, media popup, alt-tab, cheatsheet | `pages/det-11-calendar-media-alt-tab-cheatsheet.html` | |
| ethernet states / VPN indicator | `pages/det-12-ethernet-interactive.html` | |
| session buttons, theme switcher | `pages/det-13-session-buttons-and-theme-switcher-interactive.html` | |
| icons | `pages/sys-07-icons.html`, `det-03-fm-icon.html` | |
| colour tokens (names) | `pages/sys-01-color-5-themes.html`, `TOKENS.md` | |
| radii / spacing / theme structure | `pages/sys-03-shape-and-layout.html`, `TOKENS.md` | |
| motion | `pages/sys-06-motion-live-animations.html`, `TOKENS.md` | |

## Page list (one line per page)

Sizes are the board (iframe) size in px; bytes are the size of the extracted file.


### Design system (`UI-design-sys.html`, 8 pages)

| file | board title | board size | bytes | contents |
|---|---|---|---|---|
| `pages/sys-00-overview-and-principles.html` | Overview and principles | 1600x900 | 10145 | Design-system overview: 4 principles (one accent, lines not shadows, mono for data, motion is physics), the 5 themes with accents and font pairs, counts (5 themes / 17 tokens / 4 durations). |
| `pages/sys-01-color-5-themes.html` | Color · 5 themes | 1840x1300 | 47580 | Colour tokens: the 17 semantic tokens x 5 themes (Ash, Ink, Midnight, Moss, Dusk) as hex literals with role description and contrast ratios. Canonical token-name source. |
| `pages/sys-02-typography.html` | Typography | 1600x1000 | 12523 | Typography: seven type roles (display/title/body/ui/label/code/numeric) with size/line-height/weight/tracking, font pairs per theme, typographic rules. |
| `pages/sys-03-shape-and-layout.html` | Shape and layout | 1840x1120 | 19610 | Shape and layout: spacing scale (2..32), radii per theme (panel/window/control), layers (flat/window/overlay + overlay shadow), Ash 1920x1080 screen grid, "Theme structure" table. |
| `pages/sys-04-components-ash.html` | Components · Ash | 1840x1640 | 60473 | Components in Ash: buttons (primary/secondary/ghost/danger/icon x default/hover/pressed/focus/disabled), inputs, toggles/meters, segments/tabs, badges, menu and tooltip, window (focused/unfocused), list rows, rail and dock states, toast. |
| `pages/sys-05-themes-side-by-side.html` | Themes side by side | 1840x860 | 66734 | Themes side by side: the same focused window (nvim), mode toggle, buttons, clipboard rows and status bar rendered in each of the 5 themes. |
| `pages/sys-06-motion-live-animations.html` | Motion · live animations | 1840x1500 | 36232 | Motion: durations, curves, springs, niri animations block, rules, and 12 live looping demos with exact timings/transforms in inline CSS. |
| `pages/sys-07-icons.html` | Icons | 1600x820 | 24579 | Icons: 24 grid, 1.6 stroke, size usage (13/14/16/18/22px) and the full glyph set as inline SVG (term, globe, folder, code, wifi, bat, vol, ... session icons). |

### Desktops (`UI-desktops.html`, 10 pages, one per theme)

| file | board title | board size | bytes | contents |
|---|---|---|---|---|
| `pages/desk-00-graphite-mono-dark.html` | 01 Graphite — mono, dark | 1920x1080 | 122081 | Graphite desktop (mono, dark). Full 1920x1080 shell: rail, strip (niri) and canvas modes, scratchpad, bottom status bar + dock. Attached layout, rail 64, bottom bar 44. |
| `pages/desk-01-paper-mono-light.html` | 02 Paper — mono, light | 1920x1080 | 125960 | Paper desktop (mono, light, IBM Plex). Floating layout; rail 92 at left 10 top 10; full shell. |
| `pages/desk-02-frost-cool-dark-cyan.html` | 03 Frost — cool dark, cyan | 1920x1080 | 120611 | Frost desktop (cool dark, cyan, Geist). Floating layout; rail 92 at left 12 top 12; full shell. |
| `pages/desk-03-signal-hud-lime.html` | 04 Signal — HUD, lime | 1920x1080 | 125268 | Signal desktop (HUD, lime, Space Grotesk). Attached layout, rail 64, bottom bar 44; full shell. |
| `pages/desk-04-cobalt-light-cobalt.html` | 05 Cobalt — light, cobalt | 1920x1080 | 119083 | Cobalt desktop (light, cobalt, Inter Tight). Floating layout; rail 60 at left 10 top 10; full shell. |
| `pages/desk-05-ash-soft-graphite-amber.html` | 06 Ash — soft graphite, amber | 1920x1080 | 124732 | ASH desktop (soft graphite, amber #E0A458) - THE DEFAULT THEME and reference. Attached layout; rail 64, scratchpad 340, bottom bar 46. Full shell with niri strip + canvas modes, hover submenus, scratchpad, clipboard, status bar, dock, minimap. |
| `pages/desk-06-ink-dark-paper-vermilion.html` | 07 Ink — dark Paper, vermilion | 1920x1080 | 128496 | Ink desktop (dark Paper, vermilion #FF5B3A, IBM Plex). Floating; thumb rail 92, split dock 52, tabs scratchpad, gap 10, default mode canvas. |
| `pages/desk-07-midnight-dark-cobalt.html` | 08 Midnight — dark Cobalt | 1920x1080 | 121554 | Midnight desktop (dark Cobalt, #7088FF, Inter Tight/Geist Mono). Floating; pill rail 60, pill dock 54, stack scratchpad, radius 8, gap 10. |
| `pages/desk-08-moss-olive-graphite-sage.html` | 09 Moss — olive graphite, sage | 1920x1080 | 126702 | Moss desktop (olive graphite, sage #A6D1A4, Geist). Floating; num rail 64, split dock 52, tabs scratchpad, radius 4, gap 8, default mode canvas. |
| `pages/desk-10-lumen-mono-prism.html` | 11 Lumen — monochrome, prism light | 1920x1080 | 122272 | Lumen desktop (near-black #0A0A0A / #111111 / #161616, white accent, Geist + Geist Mono). The prism `#9B87F5 #5B9DFF #4FD1B5 #F2C14E #FF6B5B` marks workspaces and the focused window's top edge. Attached like Ash: num rail 64, bar 46, stack scratchpad, radius 0, window gap 12. Separate export (`~/Pictures/designs/ashd/lumen/`), which also has Files / Mail / Tasks / Overview boards in Lumen (not extracted). |
| `pages/lumen-login.html` | Login screen (greetd) · Lumen | 2032x1604 | - | The greeter at 1920x1080 plus Typing, Caps Lock, Signing in (prism line), Wrong password. Centred column: clock 76/300, avatar 72, name, field 380x48, message line, session. |
| `pages/lumen-login-face.html` | Face unlock in greetd · Lumen | 2032x2060 | - | The avatar as the scanner: scanning, recognized, not recognized, typing over a scan, not available, after log out; motion table and rules. The states' logic is in the script at the end. |

### Details (`UI-details.html`, 14 pages + embedded Ash)

| file | board title | board size | bytes | contents |
|---|---|---|---|---|
| `pages/det-00-fm-main-screen-interactive.html` | FM · main screen (interactive) | 1600x960 | 71221 | File manager main screen (interactive): header/path bar, places/devices/bookmarks/tags sidebar, file table (name/size/modified/perms/git), preview pane, tabs, Quick Look dialog, status footer, key-hint bar. |
| `pages/det-01-fm-states.html` | FM · states | 1600x1260 | 33851 | File manager states: empty folder, no matches, permission denied, device unavailable, loading skeleton, inline rename + conflict, multi-select bar, drag-and-drop spring-open, which-key hints. |
| `pages/det-02-fm-operations-and-menus.html` | FM · operations and menus | 1600x1080 | 26794 | File manager operations and menus: job list (copy/move/trash with progress), conflict dialog, file context menu, open-with submenu, background context menu. |
| `pages/det-03-fm-icon.html` | FM · icon | 1200x860 | 9573 | File manager app icon: size ramp 128..16, light/dark/accent variants, export file tree (svg/png/ico/hicolor/.desktop). |
| `pages/det-04-launcher.html` | Launcher | 1840x900 | 18202 | Launcher (Mod+D): prefix modes (= calc, / files, > run, : emoji, ! web), app results with highlights, calculator, file search, empty state. |
| `pages/det-05-notifications.html` | Notifications | 1840x960 | 22661 | Notifications: toasts above the bottom-left status bar (normal and critical battery), notification centre with groups, Do-not-disturb, empty state. |
| `pages/det-06-osd-and-quick-settings.html` | OSD and quick settings | 1600x1080 | 25677 | OSD and quick settings: volume/brightness/mic/caps/layout OSDs, quick-settings panel (toggles, sliders), Wi-Fi list, audio output list. |
| `pages/det-07-lock-screen.html` | Lock screen | 1920x1080 | 10084 | Lock screen: clock, user avatar and password field, wrong-password state, caps lock, fingerprint hint, media + notification summary, session buttons. |
| `pages/det-08-screenshot-recording.html` | Screenshot / recording | 1920x1080 | 7438 | Screenshot overlay and recording: region selection with dim, size label, mode switch (Region/Window/Output, Shot/Record), delay, REC indicator. Embeds the Ash desktop as backdrop via <dc-import name="Ash">. |
| `pages/det-08-embedded-ash.html` | (embedded Ash.dc.html) | 1920x1080 | 123883 | The embedded ./Ash.dc.html desktop used as backdrop by det-08 (near-copy of desk-05; 1920x1080). |
| `pages/det-09-power-polkit-battery.html` | Power, polkit, battery | 1400x820 | 12537 | Power menu (lock/suspend/logout/reboot/shutdown), shutdown countdown, polkit auth dialog (password, wrong password), low-battery 3% sleep dialog. |
| `pages/det-10-clipboard-mod-v.html` | Clipboard · Mod+V | 980x620 | 16590 | Clipboard picker (Mod+V): search, category tabs (All/Text/Images/Pinned), numbered history rows, preview/metadata pane, footer key hints. |
| `pages/det-11-calendar-media-alt-tab-cheatsheet.html` | Calendar, media, alt-tab, cheatsheet | 1840x1280 | 50299 | Popups and overlays: calendar popup, media popup with queue, alt-tab switcher, keybinding cheatsheet overlay. |
| `pages/det-12-ethernet-interactive.html` | Ethernet (interactive) | 1840x1360 | 101396 | Ethernet (interactive): four states (Connected / Connecting / No internet / Unplugged) x VPN toggle across status bar, quick settings and toast. |
| `pages/det-13-session-buttons-and-theme-switcher-interactive.html` | Session buttons and theme switcher (interactive) | 1840x1340 | 66672 | Session buttons and theme switcher (interactive): quick-settings footer, session menu, reboot/shutdown countdown with hold-to-skip, lock overlay, live theme switcher for 5 themes, button states. |

### Additions (`UI-updated.html`, 2026-11-16)

`Linux rice — UI-updated.html` is the details bundle plus three new boards (its page index is shifted by one stray empty board, "Artboard 1", which is not extracted). The fourteen older boards are unchanged apart from three stray "done" annotations on the Ethernet board. The mockups still say `rice` (`rice-ash`, `~/.config/rice`, `handoff/rice-themes/`): the project is called **ashd**, so every such name becomes `ashd-…`. The `handoff/rice-themes/` files the LazyVim board lists were not delivered; the board and its script (per-theme palettes `D = {ash, ink, midnight, moss, dusk}`) are the specification.

| file | board title | board size | bytes | contents |
|---|---|---|---|---|
| `pages/det-14-terminal-and-lazyvim-themes-interactive.html` | Terminal and LazyVim themes (interactive) | 1840x1200 | 35503 | kitty window (tabs, prompt, ls / git / cargo output, the 16 ANSI swatches) and a LazyVim window (neo-tree, bufferline, code with diagnostics, completion menu, lualine, cmdline) in each of the 5 themes; file list of the theme package; colour rules. Palettes per theme in the script at the end (`c_bg … c_search`, `a0 … a15`). |
| `pages/det-15-app-icons.html` | App icons | 1600x1700 | 70441 | Nine dock glyphs on the 24 px grid (1.6 stroke, round caps and joins, currentColor): kitty, Zen, Obsidian, Mail, Discord, Spotify, Claude, AyuGram, media player, each with the app ids it stands for; the dock in all five themes. |
| `pages/det-16-cursors-hover-to-try.html` | Cursors (hover to try) | 1600x1900 | 158650 | 27 cursors as inline SVG with hotspots, five accent variants (one per theme), animated wait / progress (12 frames, 50 ms), sizes 24/32/48/64, where each cursor is used (canvas grab / grabbing / zoom), the niri `cursor {}` block, drawing rules. |
