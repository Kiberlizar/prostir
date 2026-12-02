#!/usr/bin/env bash
# The PC app on a real Sway with no screen, in a rootless podman container of the
# environment matrix (tests/env-matrix): Sway (installed into the container, so this
# needs the network), PipeWire, Prostir with the software encoder and the fake headset.
# It checks that a monitor is made and frames arrive, that a config reload keeps the
# monitor's place and scale, that a crashed run's outputs go at the next start (and
# another program's stay), that quitting leaves nothing, and that Prostir quits when
# Sway does. Prints the report; RESULT=pass or fail.
#
# Usage: scripts/check-sway.sh [IMAGE]       default: arch (Sway 1.12)
#
# The binaries are built here (a debug build in CARGO_TARGET_DIR, else target/) and run
# in the container, so the image must have this system's libraries: the Arch image
# for an Arch host (tests/env-matrix/run.sh image arch builds it). Logs and the report
# go to ~/.cache/prostir-build/envmatrix-out/IMAGE-sway-host/.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
IMAGE="${1:-arch}"
TARGET="${CARGO_TARGET_DIR:-$ROOT/target}"
OUT="${ENVMATRIX_OUT:-$HOME/.cache/prostir-build/envmatrix-out}/$IMAGE-sway-host"
case "$IMAGE" in
# The whole system up to date with Sway (Arch has no partial upgrades).
arch) install='pacman -Syu --noconfirm --needed sway grim >/dev/null' ;;
fedora*) install='dnf install -y -q sway grim >/dev/null' ;;
debian* | ubuntu*) install='apt-get update -qq && apt-get install -y -qq sway grim >/dev/null' ;;
*) echo "unknown image $IMAGE" >&2; exit 2 ;;
esac

cargo build --locked -p prostir -p prostir-testkit --bins --target-dir "$TARGET"
rm -rf "$OUT"
mkdir -p "$OUT"
# Sway is copied out of /usr/bin: Arch gives it file capabilities a rootless container
# cannot grant.
podman run --rm --security-opt label=disable --memory 6g \
    -v "$ROOT:/src:ro" -v "$ROOT/tests/env-matrix/inside:/inside:ro" \
    -v "$TARGET/debug:/bin-host:ro" -v "$OUT:/out" -e BIN=/bin-host \
    "localhost/prostir-em-$IMAGE" bash -c "$install && cp \"\$(command -v sway)\" /usr/local/bin/sway \
        && PATH=/usr/local/bin:\$PATH bash /inside/check.sh sway plain" >"$OUT/run.log" 2>&1 || true
sed -n '/^compositor_up/,$p' "$OUT/report.txt"
grep -q '^RESULT=pass' "$OUT/report.txt"
