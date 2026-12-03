#!/usr/bin/env bash
# A headless Mutter on a D-Bus session of its own, with PipeWire: the PC app's test of
# the GNOME desktop against it (`a_real_mutter`, from the unit tests' binary), Mutter's
# replies recorded for the unit tests (`mutter_record.py`), and whether Mutter lives
# through a configuration that leaves a monitor of RecordVirtual out. Writes
# OUT/report.txt (key=value lines), the logs, and OUT/fixtures/VERSION/.
#
#   gnome.sh TEST_BINARY
#
# In a container (scripts/check-gnome.sh), or on a host: nothing of the host session
# is used (its own D-Bus, PipeWire and runtime folder, EM_TMP, short enough for a
# Wayland socket's path).
set -u
TEST="${1:?the binary of the unit tests}"
OUT="${OUT:-/out}"
T="${EM_TMP:-/tmp/em}"
HERE="$(cd "$(dirname "$0")" && pwd)"

if [ "${EM_INNER:-}" != 1 ]; then
    export EM_INNER=1
    exec dbus-run-session -- bash "$0" "$@"
fi

rm -rf "$T"
mkdir -p "$T"/{run,home} "$OUT"
chmod 700 "$T/run"
export XDG_RUNTIME_DIR="$T/run" HOME="$T/home" XDG_CONFIG_HOME="$T/home/.config"
export XDG_DATA_HOME="$T/home/.local/share" XDG_CACHE_HOME="$T/home/.cache"
export XDG_SESSION_TYPE=wayland WAYLAND_DISPLAY=wayland-em XDG_CURRENT_DESKTOP=GNOME
unset DISPLAY PIPEWIRE_REMOTE PULSE_SERVER
REPORT="$OUT/report.txt"
: >"$REPORT"
PIDS=()
rep() { echo "$1=$2" | tee -a "$REPORT"; }
bg() { # bg NAME COMMAND...: starts a process with its log in OUT
    local n="$1"
    shift
    "$@" >"$OUT/$n.log" 2>&1 &
    PIDS+=($!)
    eval "PID_$n=$!"
}
cleanup() {
    for p in "${PIDS[@]}"; do kill "$p" 2>/dev/null; done
    sleep 1
    for p in "${PIDS[@]}"; do kill -9 "$p" 2>/dev/null; done
}
trap cleanup EXIT
wait_for() { # wait_for SECONDS COMMAND...
    local n="$1"
    shift
    for _ in $(seq $((n * 5))); do
        "$@" >/dev/null 2>&1 && return 0
        sleep 0.2
    done
    return 1
}
start_mutter() {
    bg mutter mutter --headless --wayland --no-x11 --virtual-monitor 1920x1080 \
        --wayland-display "$WAYLAND_DISPLAY"
    wait_for 20 test -S "$XDG_RUNTIME_DIR/$WAYLAND_DISPLAY" \
        && wait_for 10 python3 -c 'from gi.repository import Gio
Gio.bus_get_sync(Gio.BusType.SESSION).call_sync("org.gnome.Mutter.DisplayConfig",
    "/org/gnome/Mutter/DisplayConfig", "org.freedesktop.DBus.Peer", "Ping", None, None,
    Gio.DBusCallFlags.NONE, 1000, None)' 
}

rep os "$(. /etc/os-release && echo "$PRETTY_NAME")"
version="$(mutter --version | head -1 | awk '{ print $2 }')"
rep mutter "$version"
bg pipewire pipewire
wait_for 10 test -S "$XDG_RUNTIME_DIR/pipewire-0" || rep pipewire_up no
bg wireplumber wireplumber
sleep 1

start_mutter && rep mutter_up yes || { rep mutter_up no; rep RESULT fail; exit 1; }
python3 "$HERE/mutter_record.py" "$OUT/fixtures/$version" >"$OUT/record.log" 2>&1
rep recorded "$(grep -c '^recorded=' "$OUT/record.log")"
grep '^placed=' "$OUT/record.log" | tee -a "$REPORT"

# Mutter anew for each: what one left behind changes nothing of the next.
kill "$PID_mutter"
wait_for 10 bash -c "! kill -0 $PID_mutter"
start_mutter
python3 "$HERE/mutter_record.py" "$OUT/fixtures/$version" sizes >>"$OUT/record.log" 2>&1
kill "$PID_mutter"
wait_for 10 bash -c "! kill -0 $PID_mutter"

start_mutter
RUST_LOG="${RUST_LOG:-info}" "$TEST" --ignored --exact platform::linux::gnome::live::a_real_mutter \
    --nocapture >"$OUT/live.log" 2>&1
live=$?
rep live "$([ $live = 0 ] && echo pass || echo "fail ($live)")"
grep -E '^(made|pointer events)' "$OUT/live.log" | sed 's/^/live_note=/' | tee -a "$REPORT"

# A configuration without a monitor of ours (as GNOME's Settings could send it).
python3 "$HERE/mutter_record.py" "$OUT/fixtures/$version" omit >"$OUT/omit.log" 2>&1
grep '^omitted=' "$OUT/omit.log" | tee -a "$REPORT"
sleep 2
kill -0 "$PID_mutter" 2>/dev/null && rep mutter_survives_omitted yes || rep mutter_survives_omitted no

if [ $live = 0 ] && grep -q '^recorded=4' "$REPORT"; then rep RESULT pass; else rep RESULT fail; fi
