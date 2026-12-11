# fm — file manager · design spec v0.1

Part of the **rice** desktop (niri + shell). Default theme **Ash**; four more themes (Ink, Midnight, Moss, Dusk) share the same tokens.
Everything here is in px at 1× scale. Reference window: **1600 × 960**.

- `prototype/index.html` is the live behaviour reference. It has selection, list and grid views, the editable path bar and Quick Look. Use the theme switcher in its top bar.
- `prototype/states.html` covers empty, error and transient states.
- `prototype/dialogs.html` covers the progress panel, the conflict dialog and the context menus.
- `tokens/` holds the single source of truth in `tokens.json`, `tokens.css` and `tokens.scss`.

When this spec and the prototype disagree, **the spec wins**. The prototype is a mock with fake data.

---

## 1. Principles

1. **One accent.** `--accent` marks only focus, selection, active state and live data. Everything else uses the 4 surface steps (`bg`, `surface`, `surface-2`, `line`) and 2 text steps (`fg`, `fg-muted`).
2. **Lines, not shadows.** 1px borders separate regions. Only overlays get a shadow: menus, Quick Look, dialogs and autocomplete.
3. **Mono for data.** File names, sizes, dates, permissions, paths, hotkeys and counters use `--font-mono`. UI labels and buttons use `--font-sans`.
4. **Labels** use mono at 10.5px, uppercase, with +0.08em tracking, in `fg-muted`.
5. **Keyboard first.** Every action has a key, shown in the hint bar or in menus.

## 2. Tokens (Ash values)

| token | Ash | use |
|---|---|---|
| `--bg` | `#111110` | path field, thumbnails, deepest wells |
| `--surface` | `#161615` | sidebar, tab strip, footer, menus |
| `--surface-2` | `#1B1B19` | window body, selected row, Quick Look body |
| `--line` | `#2A2A27` | every divider and inactive border |
| `--frame` | `#2A2A27` | window frame (Ink: `#4A4F57`, stronger) |
| `--fg` | `#DAD7CF` | primary text and icons |
| `--fg-muted` | `#96938B` | metadata, labels, inactive icons (≥ 4.5:1 on surface) |
| `--accent` | `#E0A458` | selection marker, focus, active tab line, primary button |
| `--on-accent` | `#161615` | text on accent |
| `--ok` / `--warn` / `--err` / `--info` | `#9DBF86` / `#E6C25A` / `#E07A62` / `#8DB0D6` | git status, capacity, errors |
| `--syn-*` | see tokens | text previews |

**Type.** Sans and mono pairs per theme are in the tokens (Ash: Inter + JetBrains Mono).

| role | spec |
|---|---|
| title | sans 15/20, weight 600 |
| body | sans 13/20 |
| ui | sans 12.5, weight 500 |
| rows | mono 12 |
| label | mono 10.5, caps |

Use `tabular-nums` for sizes and dates.

**Radius.** `--radius` is 0 in Ash and Ink, 8 in Midnight, 4 in Moss and 12 in Dusk. Windows use `--radius-window` (×0.7) and controls use `--radius-control` (×0.5).

**Icons.** Stroke icons on a 24 grid with stroke width 1.6 and round caps, drawn in `currentColor`. Sizes: 13–14 in rows and buttons, 15 in the toolbar, 26 in grid tiles.

## 3. Layout

```
┌ titlebar 28 ───────────────────────────────────────────────────────────────┐
├ tabs 36 ───────────────────────────────────────────────────────────────────┤
│ sidebar 230 │ toolbar 48                                 │ preview 340     │
│             ├────────────────────────────────────────────┤                 │
│             │ list header 30                             │                 │
│             │ rows 30 …                                  │                 │
├ status footer 30 ──────────────────────────────────────────────────────────┤
├ key-hint bar 34 ───────────────────────────────────────────────────────────┤
└────────────────────────────────────────────────────────────────────────────┘
```

- **Window.** 1px border, `--accent` when focused and `--frame` otherwise. Body is `--surface-2`.
- **Titlebar 28.** Mono 11. App id on the left, cwd on the right in `fg-muted`. 1px bottom line.
- **Tabs 36.** Background `--surface`. Each tab is 30 high with 0 14 padding and mono 12.
  - Active tab: `--surface-2` background, 1px `--line` sides and no bottom border (it merges into the toolbar), plus a 1px `--accent` line on top.
  - A tab with a running job shows a mono 9.5 `1 job` badge in accent.
  - The `+` button for a new tab is 30 × 30.
- **Sidebar 230.** Background `--surface`, padding 6, 1px right line.
- **Main column.** Takes the remaining width (`min-width: 0`).
- **Preview pane 340.** Padding 16, gap 14, 1px left line. Toggle it with `z` (not part of the prototype).
- **Responsive behaviour.**
  - Below 1100 px the preview collapses.
  - Below 820 px the sidebar collapses to a 44 px icon rail. Hover shows labels as a flyout at 120 ms.

## 4. Components

### 4.1 Sidebar
- **Group label.** Label style, padding 14 10 6. Groups are: places, devices, bookmarks, tags.
- **Item.** 28 high, padding 0 10, 14 icon, gap 10, sans 12.5. A meta label on the right (count, `git`) is optional.
  - Hover: background `--surface-2`.
  - Active: background `--surface-2`, plus a 2px `--accent` bar at the left edge, inset 6 top and bottom.
- **Device.** Name row, then a 3px capacity bar and a mono 10 `used/total` readout.
  - The bar is `--accent`, or `--warn` at ≥ 85% full.
  - Removable devices get an eject icon button (22 × 22).
- **Tag.** An 8px dot in the tag colour, then the name and a count.

### 4.2 Toolbar (48, padding 0 12, gap 8)
- **Back / forward.** 30 × 30 ghost icon buttons.
- **Path bar** (flex 1, 32 high, background `--bg`, 1px `--line`).
  - *Crumb mode.* Segments are mono 12 with padding 2 6. The current segment is `fg` and the others are `fg-muted`, separated by `/`. A `ctrl+l` hint sits at the right. Clicking anywhere in the bar enters edit mode, and each segment can also be clicked on its own.
  - *Edit mode.* The border becomes `--accent` and the bar turns into a text input (mono 12) with an `esc` button.
  - *Autocomplete.* A dropdown 36 below the bar with an overlay shadow and 28-high rows. The typed prefix is coloured `--accent`, the rest is `fg`.
  - An invalid path turns the border `--err` and shows a 1-line message under the bar.
- **Filter.** 200 × 32, search icon, placeholder `filter  /`. Filtering is live and never animated.
- **View toggle.** A segmented group of two 30 × 26 buttons inside 2px padding with a 1px line. The active button is `--accent` with `--on-accent` content.
- **Quick Look button.** 30 high, eye icon plus a `space` keycap. It is active (accent filled) while Quick Look is open.
- **Sort / hidden.** A sliders icon button. It opens a menu with sort by name / size / modified / type, asc / desc, folders first and show hidden.

### 4.3 List view
- **Header (30).** Labels in label style. The sorted column is `fg` with a 10px chevron in `--accent`.
- **Columns.** `22 | 1fr | 70 (right-aligned) | 120 | 96 | 24`, gap 12, padding 0 14. In order: icon · name · size · modified · perms · git.
- **Row (30).** Mono 12. Folders end with `/`.
  - Default: transparent background, icon in `fg-muted`, metadata in `fg-muted`.
  - Hover: background `--surface-2` at 60%.
  - **Selected (cursor):** background `--surface-2`, a 2px `--accent` left border (already part of the row box) and the icon in `--accent`.
  - Multi-selected: same as selected but without the left bar, with a 3px accent tick at the start of the name column. See the selection bar in states.
  - Cut: opacity .5, italic name.
  - Hidden (dotfile): opacity .55.
  - Git column: `M` is `--warn`, `?` is `--info`, `A` is `--ok` and `D` is `--err`.
  - Symlinks show `name → target` with the target in `fg-muted`.

### 4.4 Grid view
- 5 columns at the 1600 reference (auto-fill, min 160), gap 10, padding 14.
- **Tile.** Padding 8, gap 8, 1px `--line` border, which becomes `--accent` plus a `--surface-2` background when selected.
  - Thumbnail: 74 high, `--bg`, centred 26px icon or a real thumbnail with `object-fit: cover`.
  - Name: mono 11, ellipsis.
  - Size: mono 10 in `fg-muted`.
- While a thumbnail is generating it shows the skeleton pulse from §6.

### 4.5 Preview pane
- **Header.** Name in mono 14 weight 500, then a label line: `type · size · perms` for files or `folder · n items · size · mtime` for folders. 1px bottom line.
- **Bodies.**
  - Folder: first entries with sizes, plus a git summary (last 2 commits, modified files).
  - Text: syntax-highlighted using the `--syn-*` tokens.
  - Image: the image plus a meta grid (size, format, colours, created).
  - Archive: summary (`zstd · 2.8M → 11.4M · 214 files`), a tree of entries, and **Extract here** (primary) and **Browse** (secondary) buttons.
- Swapping the preview content uses a 100 ms crossfade.

### 4.6 Status footer (30) and key-hint bar (34)
- **Footer.** Background `--surface`. Item count · selection count and size · hidden on/off, then a spacer, then git branch / ahead / modified · device free space. All in label style, with the selection in `fg`.
- **Hint bar.** Keycaps are 20 high, mono 10.5, 1px `--line` border with a 2px bottom border. Each keycap is followed by its label in sans 11.5 `fg-muted`, gap 18. Contents:
  `↵ open · space quick look · ↑↓ move · r rename · y p copy/paste · d trash · / filter · ? all keys`

## 5. Quick Look (space) — like macOS

**Trigger.** `space` on the cursor row, or the eye button. Pressing `space` again closes it, as do `esc` and the × button.

- **Scrim.** Covers the whole FM window in `rgba(0,0,0,.55)` and fades in over 120 ms linear. Clicking the scrim closes Quick Look.
- **Panel.** Insets from the FM window are 72 top, 230 left and right, 80 bottom (about 1140 × 808 at the 1600 reference).
  - Background `--surface-2`, 1px `--accent` border, shadow `--shadow-quicklook`.
  - **Enter:** 160 ms `--ease-enter` (`cubic-bezier(.16,1,.3,1)`), scale .96 → 1 plus opacity 0 → 1, origin centre.
  - Ideal: grow from the selected row's rect. The centre scale is the fallback.
  - **Exit:** 100 ms fade with `--ease-exit`.
  - **Full screen (`f`).** The inset animates to 16 on all sides over 220 ms with `--ease-standard`.
- **Header (52, padding 0 12 0 18).**
  - Left: name (mono 13.5, weight 500) and a meta label.
  - Right: the primary action button, which depends on the type (`Open` for folders, `Open in nvim` for text, `Open in imv` for images, `Extract here` for archives). Then three 30 × 30 icon buttons: copy path, full screen, close.
- **Body.** One of the following. It always scrolls inside the panel and the panel never resizes.
  - Folder: a 6-column tile grid of its contents.
  - Markdown: rendered, max width 680 and centred, using the sans scale (h1 30/600, h2 17/600 with a bottom line, body 14/1.6).
  - Code / text: mono 13/1.75 with right-aligned line numbers in `--syn-comment` and syntax colours.
  - Image: fit to the panel on a checkerboard (20px, `--bg` / `--surface`), with a `W × H · format · zoom%` chip.
  - Archive: compression summary, ratio bar, and an indented tree (22 per level).
  - Video / PDF (not in the prototype): poster or page 1 with a duration or page count, and space-scrub for video.
- **Side navigation.** 44 × 44 prev / next buttons, vertically centred, 168 from the window edges (28 in full screen).
- **Footer (38, `--surface`).** Position `3 / 11` in mono, accent. Then hints: `↑↓ previous · next`, `space close`, `f full screen`, `↵ open`. Then the label `quick look`.
- **Keys while open.**
  - `↑ ↓ ← →` move the cursor in the list and update Quick Look in place. The panel keeps its size and only the body content swaps, with no re-enter animation.
  - `↵` runs the primary action and closes.
  - `ctrl+c` copies the path.
  - Focus stays in the list, so the list cursor and Quick Look are always in sync.
- **Accessibility.** The panel is `role="dialog"` with `aria-label="Quick Look"`. Focus is not trapped (same as macOS), but `esc` always closes.

## 6. States (see `prototype/states.html`)

| state | content |
|---|---|
| Empty folder | 22 icon in `fg-muted` · title "Nothing here" (sans 14/600) · body (12.5 `fg-muted`, max 280) · **New file** / **New folder** |
| No results | "No matches for “query”" · hint about recursive search (`ctrl+/`) · **Search recursively** |
| Permission denied | "No access to /root" · **Open as root** (primary, goes through polkit) · **Back** |
| Device unavailable | "KINGSTON disconnected" · the pending operation is saved · **Retry** |
| Loading | skeleton rows: 13 square + bar, `--line`, opacity pulse .35 ↔ .8 over 1.4 s ease-in-out, 80 ms stagger per row |
| Inline rename | the row expands into a 28-high field with a `--bg` background. The name stem is pre-selected (accent highlight) and the extension is protected. A collision turns the border `--err` with the message "README.md exists · ↵ replace, esc cancel" |
| Selection | a floating bar 12 from the edges, 40 high, 1px accent border: `4 selected` (accent) · total size · copy / move / trash icons · **Invert** |
| Drag and drop | ghost chip (icon, `3 files`, operation badge `MOVE` in accent, `ctrl copy · alt link`). The target folder gets a 1px dashed accent outline and **spring-opens after 600 ms** (accent tint 18% pulse) |
| Key hints (`?`) | which-key grid in 3 columns (go / edit / view) with keycaps |

## 7. Operations and menus (see `prototype/dialogs.html`)

- **Jobs panel** (520 wide, an overlay anchored to the tab that owns the job).
  - Per job: icon, title (13/600), pause and minimise buttons, then `from → to` in mono 11 `fg-muted`, a 4px progress bar (accent, grey when paused), then speed (left) and ETA (right).
  - Progress updates with a 150 ms tween.
  - When a job finishes, a toast appears above the status bar ("Copied 214 files" with **Open** / **Undo**).
- **Conflict dialog** (560 wide, modal).
  - Title: "palette.png already exists". Subtitle: `Copying to … · conflict 1 of 3`.
  - Two side-by-side cards, *in folder* and *incoming · newer*. The newer card has an accent border. Each card shows a thumbnail plus size, modified and dims.
  - An **Apply to all (n more)** checkbox.
  - Buttons: Skip (ghost) · Keep both · Rename… · **Replace** (primary). Keys: `s k r ↵`.
- **Context menus** (250 wide, padding 4, overlay shadow).
  - Optional header label with the target name.
  - Items are 30 high: 14 icon, sans 12.5, shortcut in mono 10.5 `fg-muted` on the right, chevron for submenus. Hover is `--surface-2`.
  - Separators are 1px `--line` with 4 margin.
  - Destructive items use `--err` for both text and icon. Disabled items are at opacity .4.
  - Variants:
    - File: Open, Open with ›, Rename, Copy path, Add tag ›, Compress…, Properties, Move to trash.
    - Empty space: New file, New folder, Paste, Open terminal here, Show hidden.
    - Multi-select.
  - Submenus open after a 120 ms hover delay and slide 4 px over 120 ms `--ease-standard`.

## 8. Keybindings

| key | action | key | action |
|---|---|---|---|
| `↵` / `l` | open | `space` | Quick Look |
| `↑ ↓` / `j k` | move cursor | `h` / `-` | parent folder |
| `shift ↑↓` | extend selection | `ctrl a` | select all |
| `r` / `F2` | rename | `d` / `del` | move to trash |
| `y` / `x` / `p` | copy / cut / paste | `shift d` | delete permanently (confirm) |
| `/` | filter | `ctrl /` | recursive search |
| `ctrl l` | edit path | `ctrl t` / `ctrl w` | new / close tab |
| `v` | toggle grid | `.` | toggle hidden |
| `s` | sort menu | `z` | toggle preview pane |
| `g h` / `g d` / `g t` | go home / dots / trash | `?` | key hints |
| `f` (in Quick Look) | full screen | `esc` | close overlay / cancel |

## 9. Motion

| what | spec |
|---|---|
| hover / press | 80 ms `--ease-standard` |
| Quick Look in / out | 160 ms enter, scale .96 → 1 · 100 ms exit · scrim 120 ms linear |
| Quick Look full-screen toggle | 220 ms `--ease-standard` on inset |
| preview swap | 100 ms crossfade |
| path-bar autocomplete / menus | 120–160 ms, 4 px slide plus fade |
| pane resize (sidebar / preview drag) | spring, damping 1.0, stiffness 800 |
| progress bars | 150 ms tween per update |
| skeleton | 1.4 s opacity pulse, 80 ms stagger |
| drag spring-open | 600 ms hover delay, then tint pulse |
| list filtering / sorting | **no animation** |
| reduced motion | all movement 0 ms; keep only fades ≤ 80 ms |

## 10. Accessibility

- Every row and tile is a real button or listbox option and is keyboard reachable.
- Keyboard focus shows a 1px `--fg` outline with a 2px offset. The list cursor relies on the accent bar instead of an outline.
- All icon-only buttons have `aria-label`.
- Text contrast is ≥ 4.5:1 in every theme (checked in the design system).
- Colour is never the only signal. Git status also shows its letter and capacity shows numbers.

## 11. Theming

Set `data-theme` on the root (`ash` is the default, then `ink`, `midnight`, `moss`, `dusk`). Components only read semantic tokens; never hard-code hex.

- Ink has a stronger `--frame` and keeps square corners.
- Midnight, Moss and Dusk round corners through `--radius*`.
- Moss and Midnight use Geist Mono. Fall back to JetBrains Mono where you need Cyrillic.
