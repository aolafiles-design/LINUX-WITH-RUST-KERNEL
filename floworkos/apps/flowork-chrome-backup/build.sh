#!/usr/bin/env bash
set -euo pipefail

APP_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
FLOWORK_ROOT="$(cd -- "${APP_DIR}/../.." && pwd)"
CARGO_BIN="${CARGO:-cargo}"

if ! command -v "$CARGO_BIN" >/dev/null 2>&1; then
    printf 'Cargo is required to build Flowork Chrome Backup.\n' >&2
    exit 1
fi

"$CARGO_BIN" build --release --locked --manifest-path "${APP_DIR}/Cargo.toml"
install -D -m 0755 "${APP_DIR}/target/release/flowork-chrome-backup" "${FLOWORK_ROOT}/bin/flowork-chrome-backup"
