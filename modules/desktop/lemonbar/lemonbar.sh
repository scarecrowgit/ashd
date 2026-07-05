#!/bin/bash

# Lemonbar configuration
FONT_MAIN="Cozette:size=9"
FONT_ICON="JetBrainsMapleMono:size=7"
HEIGHT=20
BG_COLOR="#00000000"
FG_COLOR="#ffffff"
ACTIVE_WS_COLOR="#ffffff"
OCCUPIED_WS_COLOR="#888888"
EMPTY_WS_COLOR="#ffffff"

CACHE="/tmp/lemonbar_cache_$$"

icon() {
    echo "%{T2}$1%{T1}"
}

workspaces() {
    local total=5
    local current=$(xprop -root _NET_CURRENT_DESKTOP 2>/dev/null | grep -Eo '[0-9]+' | head -1)
    [[ -z "$current" ]] && current=0
    local client_list=$(xprop -root _NET_CLIENT_LIST 2>/dev/null | grep -o '0x[0-9a-f]*')

    local occupied=0
    for win in $client_list; do
        local desk=$(xprop -id "$win" _NET_WM_DESKTOP 2>/dev/null | grep -Eo '[0-9]+' | head -1)
        [ -n "$desk" ] && occupied=$(( occupied | (1 << desk) ))
    done

    local output=""
    for ((i=0; i<total; i++)); do
        local has_windows=$(( (occupied >> i) & 1 ))
        if [[ $i -eq $current ]]; then
            output+="%{F$ACTIVE_WS_COLOR}● "
        elif [[ $has_windows -eq 1 ]]; then
            output+="%{F$OCCUPIED_WS_COLOR}● "
        else
            output+="%{F$EMPTY_WS_COLOR}○ "
        fi
    done

    output+="%{F$FG_COLOR}"
    echo "$output"
}

coords() {
    local raw=$(xprop -root WM_NAME 2>/dev/null | grep -Eo '".*"' | tr -d '"')
    if [[ -n "$raw" && "$raw" != "not found." ]]; then
        local x=$(echo "$raw" | grep -Eo 'x:[0-9-]+' | cut -d: -f2)
        local y=$(echo "$raw" | grep -Eo 'y:[0-9-]+' | cut -d: -f2)
        echo "(x,y): ($x,$y)"
    else
        echo "(x,y): (0,0)"
    fi
}

layout() {
    local sym=$(xprop -root _VXWM_LAYOUT 2>/dev/null | grep -Eo '".*"' | tr -d '"')
    case "$sym" in
        "[]=") echo "[$(icon "")]" ;;
        *)     echo "$(icon "")" ;;
    esac
}

wifi() {
    nmcli radio wifi 2>/dev/null | grep -q enabled || { echo "OFF"; return; }
    ssid=$(nmcli -t -f active,ssid dev wifi 2>/dev/null | grep '^yes' | cut -d: -f2)
    [[ -z "$ssid" ]] && { echo "DISCONNECTED"; return; }
    echo "CONNECTED"
}

battery() {
    if command -v upower >/dev/null 2>&1; then
        battery_info=$(upower -i $(upower -e | grep 'BAT') 2>/dev/null)
        if [[ -n "$battery_info" ]]; then
            status=$(echo "$battery_info" | grep -E "state" | awk '{print $2}')
            capacity=$(echo "$battery_info" | grep -E "percentage" | awk '{print $2}' | sed 's/%//')
            case "$status" in
                "charging")             label="CHR" ;;
                "fully-charged"|"full") label="FULL" ;;
                *)
                    [[ $capacity -le 20 ]] && label="CRIT" || label="BAT" ;;
            esac
            echo "$label ${capacity}%"
            return
        fi
    fi

    if command -v acpi >/dev/null 2>&1; then
        acpi_output=$(acpi -b 2>/dev/null | head -1)
        if [[ -n "$acpi_output" ]]; then
            capacity=$(echo "$acpi_output" | grep -o '[0-9]\+%' | tr -d '%')
            case $acpi_output in
                *[Cc]harging*) label="CHR" ;;
                *[Ff]ull*)     label="FULL" ;;
                *)
                    [[ $capacity -le 20 ]] && label="CRIT" || label="BAT" ;;
            esac
            echo "$label ${capacity}%"
            return
        fi
    fi

    battery_path="/sys/class/power_supply/BAT0"
    if [[ -f "$battery_path/status" && -f "$battery_path/capacity" ]]; then
        status=$(cat "$battery_path/status")
        capacity=$(cat "$battery_path/capacity")
        case "$status" in
            Charging) label="CHR" ;;
            Full)     label="FULL" ;;
            *)
                [[ $capacity -le 20 ]] && label="CRIT" || label="BAT" ;;
        esac
        echo "$label ${capacity}%"
    else
        echo "N/A"
    fi
}

update_stats() {
    BAT=$(battery)
    WIFI=$(wifi)
    MEM=$(free | awk 'NR==2{printf "%.0f", $3*100/$2}')
    CPU=$(top -bn1 | grep "Cpu(s)" | sed "s/.*, *\([0-9.]*\)%* id.*/\1/" | awk '{printf "%.0f", 100 - $1}')
    DISK=$(df -h / | awk 'NR==2{gsub("%",""); print $5}')
    day=$(date '+%a')
    month=$(date '+%-m')
    date_num=$(date '+%-d')
    time=$(date '+%I:%M %P')

    DATE="$day $month/$date_num"
    TIME="$time"

    echo "$DATE|$TIME|$DISK|$MEM|$CPU|$BAT|$WIFI" > "$CACHE"
}

output_bar() {
    local WS=$(workspaces)
    local COORDS=$(coords)
    local LAYOUT=$(layout)

    [[ -f "$CACHE" ]] && IFS='|' read -r DATE TIME DISK MEM CPU BAT WIFI < "$CACHE"

    echo "%{l} $COORDS  $WS| $LAYOUT%{c}$DATE | $TIME%{r} DISK $DISK% | MEM $MEM% | CPU $CPU% | $BAT | NET $WIFI "
}

cleanup() {
    rm -f "$CACHE"
    kill $(jobs -p) 2>/dev/null
}
trap cleanup EXIT

update_stats

(
    output_bar
    xprop -root -spy _NET_CURRENT_DESKTOP _NET_CLIENT_LIST WM_NAME _VXWM_LAYOUT 2>/dev/null | while read -r; do
        output_bar
    done
) &

while true; do
    update_stats
    output_bar
    sleep 1
done | lemonbar -b -d -p -g "x${HEIGHT}+0+0" -f "$FONT_MAIN" -f "$FONT_ICON" -F "$FG_COLOR" -B "$BG_COLOR" -n "lemonbar"

WID=""
while [ -z "$WID" ]; do
    sleep 0.3
    WID=$(xdotool search --name "lemonbar" 2>/dev/null | head -1)
done

sleep 0.5
xprop -id "$WID" -f _NET_WM_STATE 32a -set _NET_WM_STATE _NET_WM_STATE_ABOVE

wait
