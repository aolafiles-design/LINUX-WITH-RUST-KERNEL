#!/usr/bin/env bash
set -euo pipefail

APP_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

if [[ -n "${RUSTUP_HOME:-}" && ! -d "$RUSTUP_HOME" && -d "${HOME:-}/.rustup" ]]; then
    export RUSTUP_HOME="${HOME}/.rustup"
fi

if ! command -v cargo >/dev/null 2>&1; then
    printf '[Flowork] cargo is required to build the nested Smithay prototype.\n' >&2
    exit 1
fi

cargo build --locked --release --manifest-path "${APP_DIR}/Cargo.toml"
printf '[Flowork] Built nested Smithay compositor at %s\n' \
    "${APP_DIR}/target/release/flowork-wayland-nested"
