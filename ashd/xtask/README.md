# xtask — the ashd test harness

All tooling is Rust (project rule: no bash/python helper scripts). Run inside the dev shell:

    nix-shell ashd/shell.nix --run 'cd ashd && cargo xtask <task> …'

(`cargo xtask` is the alias from `ashd/.cargo/config.toml`; `xtask` builds with `-p xtask`
only, it does not wait for the rest of the workspace.)

## The two designs

The shell has two designs, chosen by the theme (`shape.design` in `tokens.json`): `lumen`, and
`classic`, the old look, for `ash`. Every command that looks at the shell has `--theme ash|lumen|all`
(default `all`: one after the other, each in a session of its own; `shot-check` switches live), prints
`######## theme …` before each and fails if one fails. The drivers are one copy; positions, sizes
and the steps that one design has alone are in `src/probes/{classic,lumen}.rs`. The dock's numbers are
with its commands. A panel that moves in one design needs its number changed in one of these two files.

## Nested session

Headless sway (wlroots headless backend) → niri (winit) with `assets/nested-niri.kdl`, in
a private `XDG_RUNTIME_DIR` (`/tmp/ashd-nested.XXXXXX`, mode 0700): the root holds the
compositor configs, logs, pid files, sockets and an `env` file to `source`. The harness adds the
`overview` section of the shell's theme fragment (backdrop, Lumen's rows) to the config when the
niri takes it, and writes the theme's name to `ashd-state/theme`; stock niri runs without it.

| command | what |
|---|---|
| `nested start [--size 1920x1080] [--with-bus] [--theme ash] [--niri-config file]` | start, print the root (`root=$(cargo xtask nested start)`); `source "$root/env"` |
| `nested env <root>` | print the `export …` lines (`eval "$(cargo xtask nested env $root)"`) |
| `nested run [--keep] [--size …] [--with-bus] [--niri-config file] -- <cmd…>` | start, run `cmd` inside, tear down; exit code = the command's |
| `nested stop <root> [--keep]` | kill everything started in the session, remove the root |
| `nested list` | roots, alive / dead, pids, age |
| `nested gc` | remove roots of dead sessions (never a live or just-starting one) |

`--niri-config <file>` replaces the built-in niri config (the Ash colours in it are still swapped
for `--theme` / `shot-check`'s theme). `NIRI=<binary>` picks the compositor; the ashd fork needs it for
`workspace "scratch" { hidden }`, which stock niri rejects.

Environment inside a session (`env`, `run`, and every process xtask starts):
`XDG_RUNTIME_DIR=$root`, `WAYLAND_DISPLAY` (niri's socket), `NIRI_SOCKET`,
`ASHD_STATE_DIR=$root/ashd-state`, `HOME`/`XDG_{CONFIG,STATE,DATA}_HOME` under
`$root/home`, `ASHD_NESTED=1`, `ASHD_FAKE_POWER=1` (logind / power panels log instead of
rebooting the real machine), `ASHD_NO_RELOAD=1` (theme switching never signals the real
kitty/niri), `PULSE_SERVER=unix:$root/no-pulse` (no path to real audio), `ASHD_PARENT_WAYLAND_DISPLAY` (sway's
socket, for `grim`), and with `--with-bus` `DBUS_SESSION_BUS_ADDRESS` of a private
`dbus-daemon --session` (`$root/bus`, no bus-activation directories). **Scrubbed** (removed
from every child, and `unset` in `env`): `WAYLAND_DISPLAY` of the live desktop, `DISPLAY`,
`WAYLAND_SOCKET`, `NIRI_SOCKET`, `SWAYSOCK`, `DBUS_SESSION_BUS_ADDRESS`, `ASHD_SOCKET`,
other `PULSE_*`, `PIPEWIRE_*`, `XAUTHORITY`, activation tokens. Without `--with-bus`
`DBUS_SESSION_BUS_ADDRESS` is unset (services report `available: false`).

Teardown: sway/niri/dbus are process-group leaders; teardown SIGTERMs, then SIGKILLs the
pid-file groups **and every process whose environment carries the root as
`XDG_RUNTIME_DIR`** (so nothing a test spawned survives), then removes the root. It runs
on normal exit, on error/panic (drop guard), and on SIGINT/SIGTERM/SIGHUP. Children of
`run`/`shot-check`/`smoke` also get `PR_SET_PDEATHSIG(SIGKILL)`, so they die even if xtask
is SIGKILLed; `nested gc` cleans the leftover roots.

## Screenshots

`cargo xtask shot [--out png] [--root dir] [--via grim|niri]` — screenshot of the session
(`--root` defaults to `$XDG_RUNTIME_DIR` when it is a session, else the only live one).
`grim` captures sway's headless output (the whole 1920x1080); `niri` uses niri's
`screenshot-screen --path` action. Output is decoded with the `image` crate. Default
`ashd/target-notes/shot.png`.

## shot-check

`cargo xtask shot-check [--theme ash|lumen|all] [--no-build] [--niri-config F] [--keep]`

Builds `ashd-shell` and `ashd`, starts a session and the shell, waits for `ashd ping`, and
asserts, per theme (`all` switches live with `ashd theme set <t> --no-reload`, also
rewriting the nested niri background):

- `ashd status`: theme, `niri_connected`, no modal, surfaces rail / bar / scratchpad with
  the sizes from the theme's `Shape` (both themes: rail 64x1080 under the bar, bar 1920x52, scratchpad 340x1028;
  a floating theme would be inset by `gap`);
- pixels (exact token colours) by design. Ash: rail / bar / status / scratchpad fill = `surface`, 1px
  borders = `line` (or `frame`), accent pixels in the rail, plus *measured* widths from the image
  (rail, bar height, status — content width, at most 560 — with its right border, scratchpad 340).
  Lumen: everything `bg` up to its hairlines, the clock's cell under the rail's, the tick of the
  current workspace, the scratchpad's edge and glow. Both with the scratchpad shown (`ashd scratch open`) and hidden (`ashd scratch close`);
- the dock (`xtask/src/dock.rs`): the session's dock is a fixture written before the shell
  starts (`$root/home/.config/ashd/shell.json` pinning ashd-fm, the nine det-15 apps — kitty,
  zen-twilight, obsidian, thunderbird, discord, com.ayugram.desktop (file `com.ayugram.desktop.desktop`: an id that ends in `.desktop`), spotify, mpv, claude-desktop —
  (six of them drawn with the `rice-icons` logo marks), the task monitor `btop` and `gimp`, plus a desktop entry for each in `$root/home/.local/share/applications` whose
  `Icon=` is one four-colour PNG). With every app idle, each matched app must show a
  monochrome glyph (every pixel on the line plate -> fg, brightest pixel reaching it; det-15 draws
  every glyph in fg whatever the state)
  and `gimp` must keep its colour icon. A last phase starts `kitty --class zen-twilight` and
  `kitty`, gives kitty the focus (`niri msg action focus-window`) and checks running (fg
  glyph, indicator) and focused (surface-2 plate, fg glyph) per theme; skipped when `kitty` is not on
  `PATH`, needs `$NIRI`. Screenshots: `check-dock-<theme>.png`;
- the shell is still running and logged no panic.

Prints PASS/FAIL per probe, exits non-zero on any failure. Saves
`target-notes/check-<theme>.png`, `check-<theme>-annotated.png` (probe points: green pass,
red fail) and `check-<theme>-noscratch.png`.

## smoke

`cargo xtask smoke [--no-build] [--skip <step>] [--include-lock] [--niri-config F] [--keep]`

Nested session **with private bus** and a plain client window (`$SMOKE_CLIENT`, else
`foot` from `PATH`); every `ashd` command that talks to the shell (`ping status
launcher[--mode calc] quick-settings session notifications clipboard cheatsheet calendar
media media play-pause theme pick screenshot --region record toggle dismiss osd volume
±N|mute, mic-mute, brightness scratch toggle|open|close|hide|show canvas … theme
get|cycle|set app quit`, finally `quit-shell`; `lock` only with `--include-lock` because it
locks the nested session; `record toggle` only opens the overlay in Record — nothing records;
`fm` is not driven). `scratch hide|show` need `NIRI=` the ashd fork and `--niri-config` with
`workspace "scratch" { hidden }` (e.g. `crates/panels/scratchpad/tests/assets/nested-niri-scratch.kdl`);
without a client window they are skipped. Each answer is classified `ok`, `not-impl`
(documented "no panel handles `x` yet", "… unavailable", "no active media player") or
`FAIL`; after each step the shell must be alive with no new panic line in its or niri's log (and
`smoke` refuses to start unless `ASHD_FAKE_POWER=1` and `ASHD_NO_RELOAD=1` are in the shell's
own environment), and shell-core-guaranteed state is verified (modal open/closed,
scratchpad surface, theme; the `overview` steps compare it with `niri msg overview-state`). Screenshot per step: `target-notes/smoke-<theme>-<step>.png`. Prints a
table; exit 1 on any FAIL, dead shell or panic.

## keyboard

`cargo xtask keyboard [--no-build] [--niri-config F]`

Opens every popup, presses Tab up to its n-th control and Return on it, then Escape until the popup
is closed: a control that takes itself off the screen must not take the keyboard with it. The session
menu's "Now" is never pressed; programs a panel may start are empty stand-ins. Needs `notify-send`
and `wl-copy` (dev shell).

## dock-menu

`cargo xtask dock-menu [--theme all] [--evidence DIR] [--no-build] [--niri-config F]`

Pinning and unpinning dock apps with real input. A nested session whose `ASHD_STATE_DIR` is
`$root/ashd-state` (so the user's `~/.local/state/ashd` is never written; the run asserts that
`dock.json` there did not change) with a Nix list of `pinned-a`, `pinned-c`, `kitty --class
run-b` and `kitty --class ghost` (no desktop entry) as the running apps. Pointer events come from
a long-lived `zwlr_virtual_pointer_v1` on the headless parent (`pointer.rs`; `wlrctl pointer`
runs one event per process, and the headless seat has no pointer of its own, so the pointer
focus is lost between two runs and a move followed by a click never arrives), keys from the
virtual keyboard. Checks: right click on a running unpinned app opens the menu ("Pin to dock",
pixels of the shared menu: `surface`, 1 px `line`, 240x40, centred above the button) and choosing
pins it (state file = Nix list + app); a pinned app stays when its window closes; "Unpin from
dock" removes a not-running app; an app without a desktop entry is pinned by its window app id;
Escape and a click outside close the menu and change nothing; there is no launcher button;
`ashd dock pin|unpin|reset` and a corrupt state file change the running dock at once. Screenshots
and 4x crops of the menus: `<DIR>/dock-menu-<theme>-*.png`.

## dock-preview

`cargo xtask dock-preview [--theme all] [--evidence DIR] [--no-build] [--niri-config F]`

The dock's window groups ("Dock — several windows of one app", "Dock — 40+ windows or tabs")
with real input (the virtual pointer and keyboard of `dock-menu`). `kitty --class grp -T <name>
sh -c 'sleep 600'` windows with fixed titles, one moved to workspace 2. Checks: one button for the
app; hovering it opens `dock-windows` after 300 ms (not before); leaving the button and the
preview closes it; ← ↵ in the cards focus another window and close it; a preview closed by a key
under the resting pointer does not reopen; three clicks on the button visit all three windows
(also with the preview open, which stays); with eight windows the list opens, typing filters,
Escape clears the filter without closing, space ticks, ctrl+w closes the cursor row's window,
Escape closes. Use the fork (`NIRI=`): the cards' pictures are `ScreenshotWindow { id }` with the
fork's no-clipboard / no-notification fields. Screenshots and 4x crops: `<DIR>/dock-preview-<theme>-*.png`.

## scratch-dnd

`NIRI=<ashd niri fork> cargo xtask scratch-dnd [--no-build] [--evidence dir]` — drag and drop into
and out of the scratchpad panel with a real virtual pointer, the virtual keyboard (Alt is Mod in the
nested niri) and `dragon-drop` (GTK; `$DRAGON`, else `PATH`, else `nix-build -A dragon-drop`) as
the other application. The niri config is `crates/panels/scratchpad/tests/assets/nested-niri-scratch.kdl`
plus the `hide-dropped-windows` layer rule for `ashd-scratchpad` (the fork must know it) and a
floating rule for dragon-drop. Checks: files dropped from dragon-drop land on the shelf
(`$ASHD_STATE_DIR/scratch-shelf.json`, the thumbnail on screen); a shelf image and a screenshot
dragged out arrive in `dragon-drop --target`; a hidden window's card released outside the panel
unhides it (inside: nothing); a window Alt+dragged onto the panel is hidden, elsewhere not.
Screenshots: `target-notes/scratch-dnd-*.png`.

## design-switch

`cargo xtask design-switch [--size WxH] [--only PART]... [--idle SECONDS] [--no-build] [--niri-config F]`

The theme switches a running shell between its two layouts. Compared pixel by pixel with a shell started
in that theme: the bare frame, every popup, the scratchpad, after a switch in each direction. What is open
meanwhile: popups close, the theme switcher and quick settings stay, a password half typed is still there, toasts and the
OSD end on time, the capture overlay holds the theme, a recording runs on. With quick settings open the
chrome of the new design (strip header, canvas chip, minimap) is there at once, below it. "Try" and Escape leave
`generated/niri.kdl` as it was, also when the shell dies in between. Then twenty switches and `--idle`
seconds (60) in each design without a drawn frame. `--only`: `frame`, `popups`, `passive`, `chrome`,
`password`, `switcher`, `storm`, `idle`.
Pictures of a difference: `target-notes/design-switch-<check>-{want,got}.png`.

## motion

`cargo xtask motion [--scale 10] [--frames 14] [--only NAME]… [--env KEY=VALUE]… [--reduce-motion] [--no-build] [--niri-config F]`

Does every surface really move? A nested session with a private bus; the shell runs with
`ASHD_MOTION_SCALE` (every shell tween and spring takes N× as long), `ASHD_FRAME_LOG=1` and,
and, for the second batch only (the shell restarts for it), `ASHD_BAR_FIXTURE=calm` (frozen,
narrow bar readouts: a region of the bar only changes when a scenario changes it) and
`ASHD_NET_MOCK=vpn`, unless `--env` says otherwise. It builds the two
mock `mock_player` (an example of `ashd-svc-mpris`) too.

First batch, per scenario (launcher, quick-settings, calendar, session, notifications,
clipboard, cheatsheet, theme-pick, scratchpad, canvas (the Scroll/Canvas toggle); `--only
switch` (a modal leaves while another opens), `--only dock` (a `kitty --class` window comes and
goes), `--only rail` (the active marker slides between workspaces), `--only hover` moves the
pointer over a dock button, the bar's canvas and power buttons, a rail workspace and a
quick-settings tile through `wlrctl`; `--only toasts` posts and closes notifications through
`notify-send` / `gdbus`):

1. screenshot burst while it opens: at least two frames must differ from both the settled
   *before* and *after* pictures (the frames in between exist); the picture is judged *settled*
   when the shell's own frame log has been quiet (nothing but the bar drew) for two samples;
2. the same while it closes, then *close restores the before state*;
3. open → close → open back to back (a reversal in flight) must settle exactly like a plain
   open, close → open → close exactly like the start (popups anchored to bar icons are compared
   after realigning ±12 px: the status block's live width moves them);
4. idle: seven seconds with nothing happening — rail, scratchpad and overlays must log zero
   frames, the bar (fed by the 1 Hz system sample and the 160 ms meter ease) must not hold a
   frame loop.

Second batch (shell crates; each judges a *region* of the screenshot, same in-between rule):

| `--only` | what |
|---|---|
| `bar` | now-playing fades in / out (`mock_player`), the unread dot pops in and shrinks away (`notify-send`, `CloseNotification`; fixture `calm` has no forced dot) |
| `launcher-ui` | the selection plate glides to the hovered row and back, the mode glyph swaps (click on it), an inline `>` command's output enters (`wlrctl keyboard type`), closing the card while `sleep` runs still animates and leaves the shell alive and the process cleaned up |
| `osd` | fade in, fade out, the volume to brightness cross-fade, two requests 300 ms apart settle to nothing |
| `mode` | with a window: strip to canvas (the bar's mode buttons swap, in Ash the strip header leaves and the minimap card also folds into its chip and back, the minimap shows around the switch and is hidden when idle), a settled canvas draws no frames, back to the strip |
| `theme` | to the other theme (and design) and back: the bar crossfades and comes back as it was |

The live status block of the bar (clock, cpu, mem, network) is excluded from the first
batch's comparisons. Frames are `target-notes/motion-<theme>-<scenario>-<phase>-<n>.png`, the shell log
`target-notes/motion-<theme>-shell.log`. Set `GRIM=…/bin/grim` and `WLRCTL=…/bin/wlrctl` (otherwise
each screenshot runs `nix-build '<nixpkgs>' -A grim` first and takes seconds). `--reduce-motion` starts the shell with `ASHD_REDUCE_MOTION=1`: bursts must then
show no more than 3 in-between frames (the 80 ms fade); the second batch is skipped there.

## fullscreen

`cargo xtask fullscreen [--no-build] [--niri-config F]` (needs `NIRI=` the ashd fork with
`fullscreen-workspaces` and `edge-reveal` with `left-dwell-ms`): a nested session with
`assets/nested-niri-fullscreen.kdl` (`fullscreen-workspaces`, `create-workspaces-by-index`,
`edge-reveal` for `^ashd-(rail|bar)$`, hidden scratch workspace), the shell, and a `kitty`
window. A window goes fullscreen (`niri msg action fullscreen-window`):

- niri lists one workspace with `idx` 0 and `fullscreen_origin_id` / `fullscreen_window_id` set;
- the rail and the bar are covered (by the compositor: the shell blanks nothing), the minimap
  (overlay layer, hidden by the shell) is off; the OSD and a toast still show over the window;
- the pointer stops at the left edge for 300 ms (`wlrctl`, relative moves): the rail stays out; it
  rests there: the rail slides in, no sooner than `left-dwell-ms` (600) and long after the bar's
  `dwell-ms` (150), with its real content, the desk and the compact app entry with its lit marker;
  at the bottom edge: the bar, sooner than the rail's dwell, its status block pixel-identical to
  the windowed bar; away from both: covered again. The times are measured on small screenshots
  taken one after the other and printed with the checks;
- leaving fullscreen: the workspace is gone and rail and bar look as before.

Screenshots: `target-notes/fullscreen-<theme>-NN-<step>.png`. `ci` runs it after `smoke`.

## ci

`cargo xtask ci [--fast] [--niri-config F]`: `cargo check --workspace --all-targets`,
`cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, then
build + `shot-check --theme all` + `smoke` + `fullscreen` (`--fast` skips the nested steps;
`--niri-config` goes to both). Summary table, exit 1 if anything failed (all steps always
run). The full gate:

    NIRI=$PWD/../result/bin/niri cargo xtask ci \          # after `nix build .#niri` in the repo root
        --niri-config crates/panels/scratchpad/tests/assets/nested-niri-scratch.kdl

## Notes for agents

- Run anything with a window only through these commands or `nested run` — never on the
  live desktop.
- `cargo xtask nested run -- true` is the quickest "is the nested stack healthy" check.
- Extra tools are looked up as `$SWAY`, `$NIRI`, `$DBUS_DAEMON`, `$GRIM`, then `PATH`, then
  `nix-build '<nixpkgs>' -A <pkg>`.
- Failure artefacts: `target-notes/check-shell.log`, `target-notes/<command>-<theme>-shell.log` (the shell's stderr).
- Never run `cargo` in a shell that sourced `$root/env`: it sets `HOME` to the session's
  throwaway home, so cargo starts a fresh registry there and rebuilds every dependency in the
  shared target dir. Source the env only for the binaries you start in the session.
