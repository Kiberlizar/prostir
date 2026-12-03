#!/usr/bin/env bash
# The PC app's GNOME desktop against a real Mutter with no screen: in a rootless podman
# container of the environment matrix (tests/env-matrix), or here on the host. A headless
# Mutter on a D-Bus session of its own, PipeWire, and the unit tests' check of the
# desktop against it (`a_real_mutter`: monitors made, placed and scaled in place, frames
# at their size, the pointer apart, input through libei, a display shown); Mutter's
# GetCurrentState replies are recorded for the unit tests, and whether Mutter lives
# through a configuration without a monitor of ours (49.8 crashes). Prints the report;
# RESULT=pass or fail.
#
# Usage: scripts/check-gnome.sh [IMAGE | host]    default: fedora43 (Mutter 49.8)
#        ubuntu2404 (Mutter 46) and debian13 (48) get Mutter installed, which needs the
#        network; host uses this system's Mutter (Arch: 51).
#
# The unit tests' binary is built here (CARGO_TARGET_DIR, else target/) and run in the
# container: its glibc floor (2.39) is that of Ubuntu 24.04. The report, the logs and the
# replies (fixtures/VERSION/) go to ~/.cache/prostir-build/envmatrix-out/IMAGE-gnome/;
# the replies belong in crates/prostir/src/platform/linux/gnome/fixtures/.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
IMAGE="${1:-fedora43}"
TARGET="${CARGO_TARGET_DIR:-$ROOT/target}"
OUT="${ENVMATRIX_OUT:-$HOME/.cache/prostir-build/envmatrix-out}/$IMAGE-gnome"
case "$IMAGE" in
host | fedora*) install=true ;;
debian* | ubuntu*) install='apt-get update -qq && apt-get install -y -qq mutter python3-gi gir1.2-glib-2.0 >/dev/null' ;;
arch) install='pacman -Syu --noconfirm --needed mutter python-gobject >/dev/null' ;;
*) echo "unknown image $IMAGE" >&2; exit 2 ;;
esac

TEST="$(cargo test --locked -p prostir --bin prostir --no-run --target-dir "$TARGET" 2>&1 \
    | grep -oP 'Executable unittests src/main.rs \(\K[^)]+')"
rm -rf "$OUT"
mkdir -p "$OUT"
if [ "$IMAGE" = host ]; then
    # Its own runtime folder, short enough for Mutter's Wayland socket.
    EM_TMP="${EM_TMP:-${XDG_RUNTIME_DIR:-/tmp}/prostir-gnome-check}" OUT="$OUT" \
        bash "$ROOT/tests/env-matrix/inside/gnome.sh" "$TEST" >"$OUT/run.log" 2>&1 || true
else
    podman run --rm --security-opt label=disable --memory 6g \
        -v "$ROOT/tests/env-matrix/inside:/inside:ro" -v "$TEST:/t/prostir-test:ro" \
        -v "$OUT:/out" "localhost/prostir-em-$IMAGE" \
        bash -c "$install && bash /inside/gnome.sh /t/prostir-test" >"$OUT/run.log" 2>&1 || true
fi
cat "$OUT/report.txt"
grep -q '^RESULT=pass' "$OUT/report.txt"
