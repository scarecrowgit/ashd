#!/usr/bin/env bash
# Headless nested test session: sway (headless backend) -> niri (winit) -> your clients.
# NEVER touches the live desktop: the live WAYLAND_DISPLAY/DISPLAY/NIRI_SOCKET/DBus
# session are unset and everything lives in a private XDG_RUNTIME_DIR with a private
# D-Bus session bus.
#
#   root=$(rice/xtask/scripts/nested-session.sh start [WxH])   # prints the session dir
#   source "$root/env"                                         # WAYLAND_DISPLAY, NIRI_SOCKET, …
#   rice-shell & ; niri msg windows ; grim "$root/shot.png"
#   rice/xtask/scripts/nested-session.sh stop "$root"
#
# Run it from inside the dev shell (nix-shell rice/shell.nix) so the GPUI libs resolve.
# Owner after M0: verification (xtask). Recipe documented in docs/GPUI-NOTES.md.
set -euo pipefail

pkg() { nix-build '<nixpkgs>' -A "$1" --no-out-link 2>/dev/null | tail -1; }

cmd=${1:-}
case "$cmd" in
start)
    size=${2:-1920x1080}
    SWAY=${SWAY:-$(pkg sway)/bin/sway}
    NIRI=${NIRI:-$(command -v niri || echo "$(pkg niri)/bin/niri")}
    DBUS_LAUNCH=${DBUS_LAUNCH:-$(pkg dbus)/bin/dbus-launch}
    # Short path: Unix socket paths are limited to 108 bytes.
    root=$(mktemp -d /tmp/rice-nested.XXXXXX)
    chmod 700 "$root"
    here=$(cd "$(dirname "$0")" && pwd)

    cat >"$root/sway.conf" <<EOF
output HEADLESS-1 mode $size position 0 0
default_border none
default_floating_border none
gaps inner 0
gaps outer 0
focus_follows_mouse no
EOF
    # Minimal niri config: no user config, no spawn-at-startup side effects.
    cp "$here/nested-niri.kdl" "$root/niri.kdl"

    (
        unset WAYLAND_DISPLAY WAYLAND_SOCKET DISPLAY NIRI_SOCKET SWAYSOCK DBUS_SESSION_BUS_ADDRESS
        export XDG_RUNTIME_DIR="$root" HOME="$root/home" XDG_CONFIG_HOME="$root/home/.config" \
            XDG_STATE_HOME="$root/home/.local/state" XDG_DATA_HOME="$root/home/.local/share"
        mkdir -p "$HOME"
        eval "$("$DBUS_LAUNCH" --sh-syntax)"
        echo "export DBUS_SESSION_BUS_ADDRESS='$DBUS_SESSION_BUS_ADDRESS'" >"$root/dbus.env"
        echo "$DBUS_SESSION_BUS_PID" >"$root/dbus.pid"
        WLR_BACKENDS=headless WLR_LIBINPUT_NO_DEVICES=1 WLR_HEADLESS_OUTPUTS=1 \
            setsid "$SWAY" -c "$root/sway.conf" >"$root/sway.log" 2>&1 &
        echo $! >"$root/sway.pid"
        for _ in $(seq 100); do [ -S "$root/wayland-1" ] && break; sleep 0.1; done
        [ -S "$root/wayland-1" ] || { echo "sway did not start, see $root/sway.log" >&2; exit 1; }
        WAYLAND_DISPLAY=wayland-1 RUST_LOG=${NIRI_LOG:-niri=info} \
            setsid "$NIRI" -c "$root/niri.kdl" >"$root/niri.log" 2>&1 &
        echo $! >"$root/niri.pid"
        for _ in $(seq 600); do ls "$root"/niri.wayland-*.sock >/dev/null 2>&1 && break; sleep 0.1; done
    )
    niri_sock=$(ls "$root"/niri.wayland-*.sock 2>/dev/null | head -1 || true)
    [ -n "$niri_sock" ] || { echo "niri did not start, see $root/niri.log" >&2; exit 1; }
    wl=$(basename "$niri_sock" | sed -E 's/^niri\.(wayland-[0-9]+)\..*$/\1/')
    cat >"$root/env" <<EOF
unset WAYLAND_SOCKET DISPLAY SWAYSOCK
export XDG_RUNTIME_DIR='$root'
export WAYLAND_DISPLAY='$wl'
export NIRI_SOCKET='$niri_sock'
export RICE_STATE_DIR='$root/rice-state'
export HOME='$root/home'
export XDG_CONFIG_HOME='$root/home/.config'
export XDG_STATE_HOME='$root/home/.local/state'
export XDG_DATA_HOME='$root/home/.local/share'
export RICE_NESTED=1
export RICE_FAKE_POWER=1
export RICE_NO_RELOAD=1
export PULSE_SERVER='unix:$root/no-pulse'
$(cat "$root/dbus.env")
# sway (parent) socket, for grim of the whole headless output:
export RICE_PARENT_WAYLAND_DISPLAY='wayland-1'
EOF
    echo "$root"
    ;;
stop)
    root=${2:?session dir}
    for p in niri sway dbus; do
        [ -f "$root/$p.pid" ] && kill "$(cat "$root/$p.pid")" 2>/dev/null || true
    done
    ;;
*)
    echo "usage: $0 start [WxH] | stop <dir>" >&2
    exit 2
    ;;
esac
