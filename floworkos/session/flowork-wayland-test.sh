#!/usr/bin/env bash
set -euo pipefail

FLOWORK_OS_ROOT="${FLOWORK_OS_ROOT:-/opt/floworkos}"
COMPOSITOR="${FLOWORK_OS_ROOT}/wm/flowork-wayland/target/release/flowork-wayland-nested"
SHELL_BIN="${FLOWORK_SHELL_BIN:-${FLOWORK_OS_ROOT}/theme/themes/MR-FLOW-Slint/mr-flow-shell}"
DEBUG_SHELL_BIN="${FLOWORK_OS_ROOT}/theme/themes/MR-FLOW-Slint/target/debug/mr-flow-shell"

if [ -z "${DISPLAY:-}" ]; then
    printf '[Flowork] The nested Smithay prototype currently requires an X11 host display.\n' >&2
    exit 1
fi
if [ -z "${XDG_RUNTIME_DIR:-}" ] || [ ! -d "$XDG_RUNTIME_DIR" ] || [ ! -w "$XDG_RUNTIME_DIR" ]; then
    printf '[Flowork] XDG_RUNTIME_DIR must name a writable user runtime directory.\n' >&2
    exit 1
fi
if [ ! -x "$COMPOSITOR" ]; then
    printf '[Flowork] Nested compositor binary missing; build it with %s/wm/flowork-wayland/build.sh.\n' \
        "$FLOWORK_OS_ROOT" >&2
    exit 1
fi
if [ "$#" -gt 0 ]; then
    CLIENT=("$@")
else
    if [ -x "$DEBUG_SHELL_BIN" ]; then
        SHELL_BIN="$DEBUG_SHELL_BIN"
    fi
    if [ ! -x "$SHELL_BIN" ]; then
        printf '[Flowork] Slint desktop shell is missing: %s\n' "$SHELL_BIN" >&2
        exit 1
    fi
    CLIENT=("$SHELL_BIN")
fi

NESTED_RUNTIME="$(mktemp -d "${XDG_RUNTIME_DIR%/}/flowork-wayland.XXXXXX")"
chmod 0700 "$NESTED_RUNTIME"
COMPOSITOR_LOG="${NESTED_RUNTIME}/compositor.log"
env -u WAYLAND_DISPLAY XDG_RUNTIME_DIR="$NESTED_RUNTIME" \
    "$COMPOSITOR" >"$COMPOSITOR_LOG" 2>&1 &
COMPOSITOR_PID=$!

cleanup() {
    if kill -0 "$COMPOSITOR_PID" 2>/dev/null; then
        kill "$COMPOSITOR_PID" 2>/dev/null || true
        wait "$COMPOSITOR_PID" 2>/dev/null || true
    fi
    for socket in "${NESTED_RUNTIME}"/wayland-*; do
        case "$socket" in
            *.lock)
                if [ -f "$socket" ]; then
                    rm -f -- "$socket"
                fi
                ;;
            *)
                if [ -S "$socket" ]; then
                    rm -f -- "$socket"
                fi
                ;;
        esac
    done
    rm -rf -- "${NESTED_RUNTIME}/cache" "${NESTED_RUNTIME}/dconf" "${NESTED_RUNTIME}/pulse"
    rm -f -- "$COMPOSITOR_LOG"
    rmdir -- "$NESTED_RUNTIME"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

WAYLAND_SOCKET=""
for _ in $(seq 1 100); do
    if ! kill -0 "$COMPOSITOR_PID" 2>/dev/null; then
        printf '[Flowork] Nested Smithay compositor exited during startup:\n' >&2
        cat "$COMPOSITOR_LOG" >&2
        exit 1
    fi
    for socket in "${NESTED_RUNTIME}"/wayland-*; do
        if [ -S "$socket" ]; then
            WAYLAND_SOCKET="$(basename "$socket")"
            break
        fi
    done
    [ -n "$WAYLAND_SOCKET" ] && break
    sleep 0.1
done

if [ -z "$WAYLAND_SOCKET" ]; then
    printf '[Flowork] Timed out waiting for the Smithay Wayland socket:\n' >&2
    cat "$COMPOSITOR_LOG" >&2
    exit 1
fi

printf '[Flowork] Starting nested Wayland client on %s.\n' "$WAYLAND_SOCKET"
env -u DISPLAY \
    FLOWORK_OS_ROOT="$FLOWORK_OS_ROOT" \
    WAYLAND_DISPLAY="$WAYLAND_SOCKET" \
    XDG_RUNTIME_DIR="$NESTED_RUNTIME" \
    XDG_CACHE_HOME="${NESTED_RUNTIME}/cache" \
    XDG_SESSION_TYPE=wayland \
    XDG_CURRENT_DESKTOP=Flowork \
    "${CLIENT[@]}"
