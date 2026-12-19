#!/bin/bash
# MrFlow Sovereign Connector & GUI Launcher

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
cd "$SCRIPT_DIR"

PORT=${CONNECTOR_PORT:-9099}

echo "=========================================================="
echo "⚡ Starting MrFlow Sovereign Connector & Account Matrix..."
echo "📡 Server Port: http://127.0.0.1:$PORT"
echo "🎨 GUI Address: http://127.0.0.1:$PORT/gui"
echo "=========================================================="

# Do not terminate an arbitrary process just because it owns the Connector port.
PID_OCCUPIED=$(lsof -ti ":$PORT" 2>/dev/null || true)
if [ -n "$PID_OCCUPIED" ]; then
    if curl --fail --silent --show-error --connect-timeout 1 "http://127.0.0.1:$PORT/health" >/dev/null 2>&1; then
        echo "[Flowork Connector] Already running at http://127.0.0.1:$PORT/gui"
        if { [ -n "$DISPLAY" ] || [ -n "$WAYLAND_DISPLAY" ]; } && command -v xdg-open >/dev/null 2>&1; then
            xdg-open "http://127.0.0.1:$PORT/gui" >/dev/null 2>&1 &
        fi
        exit 0
    fi
    echo "[Flowork Connector] Error: Port $PORT is occupied by PID(s) $PID_OCCUPIED; refusing to terminate them." >&2
    exit 1
fi

# Open the browser-based dashboard when a graphical session is available.
if [ -n "$DISPLAY" ] || [ -n "$WAYLAND_DISPLAY" ]; then
    (
        sleep 1.5
        if command -v xdg-open >/dev/null 2>&1; then
            xdg-open "http://127.0.0.1:$PORT/gui" >/dev/null 2>&1 &
        else
            echo "[Flowork Connector] Dashboard available at http://127.0.0.1:$PORT/gui" >&2
        fi
    ) &
fi

# Run Compiled Native Rust Binary
if [ -x "$SCRIPT_DIR/bin/flowork-connector" ]; then
    exec "$SCRIPT_DIR/bin/flowork-connector"
elif [ -x "/opt/floworkos/bin/flowork-connector" ]; then
    exec /opt/floworkos/bin/flowork-connector
else
    echo "[Flowork Connector] FATAL: flowork-connector binary not found." >&2
    exit 1
fi
