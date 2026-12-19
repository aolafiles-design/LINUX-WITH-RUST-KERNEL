# Flowork Screenshot

Native Rust/Slint replacement for the GTK/GDK/GdkPixbuf/Cairo screenshot UI.
The existing `/opt/floworkos/bin/flowork-screenshot` command and desktop
launcher are preserved.

## Usage

```text
flowork-screenshot [--area|--window|--fullscreen] [--file PATH|OUTPUT_PATH]
flowork-screenshot --test-popup IMAGE
```

With no arguments, the frozen desktop is shown in a native Slint area-selection
overlay. Drag to capture a region; press Enter for the full screen or Escape to
cancel. The former chat/sidebar flags (`-a`, `-s`, `-f`) remain supported.
Providing an output path captures a full screenshot without opening a preview
and prints the resulting path. `--window` captures the active X11 window;
Wayland currently supports full-screen capture through `grim`.

Captures are saved as PNG under `~/Pictures/Screenshots` by default, copied to
the clipboard, and mirrored to `/opt/floworkos/screenshots`. The native preview
offers copy, open, and open-folder actions.

X11 requires `maim` and `xclip`; `xdotool` is also needed for active-window
capture. Wayland full-screen capture uses `grim` and prefers `wl-copy` when
available.

## Build

```bash
cargo fmt -- --check
cargo test --locked
cargo build --release --locked
./build.sh
```

The build script installs `target/release/flowork-screenshot` at
`/opt/floworkos/bin/flowork-screenshot`.
