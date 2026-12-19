# SCREENSHOT & SNIPPING UTILITY ARCHITECTURE

## 1. Context & Scope
Applies when developing, diagnosing, or invoking Flowork OS desktop snipping and screenshot capture (`flowork-screenshot` or screenshot keybindings).

## 2. Mandatory Architectural Invariants
- DIRECT INTERACTIVE SNIPPING: Default execution mode MUST BE the native Slint area-selection overlay. Freeze the desktop before displaying the overlay; do not invoke GTK, GDK, Cairo, WebKit, `slop`, or another toolkit's selection UI.
- CHAT SIDEBAR COMPATIBILITY: The standalone snipping utility must behave identically to the Mr. Flow chat sidebar capture (`-a` snippet).
- CAPTURE BACKENDS: Use `maim` for X11 capture and `grim` for Wayland full-screen capture. Clipboard delivery prefers `wl-copy` and falls back to `xclip`.
- ACTION PREVIEW POPUP: Interactive standalone captures MUST show a native Slint preview popup featuring:
  1. `Copied!`: Re-copy the PNG image to the desktop clipboard.
  2. `Buka`: Open image in default viewer (`xdg-open <file>`).
  3. `Buka Folder`: Open containing directory (`$HOME/Pictures/Screenshots`) in file manager (`xdg-open <dir>`).
- AUTOMATIC TELEMETRY: Every successful capture is saved with a unique timestamped filename under `$HOME/Pictures/Screenshots/` and mirrored to `/opt/floworkos/screenshots/`. Clipboard copy is attempted and any failure must be visible in the preview/status or error output. Explicit output paths remain non-interactive and print their path to standard output.
