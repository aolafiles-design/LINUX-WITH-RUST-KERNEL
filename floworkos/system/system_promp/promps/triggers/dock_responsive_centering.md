# Slint Desktop Panel Layout

## Scope
Use this guidance when adjusting the native MR-FLOW Slint header/panel, display geometry, or companion sidebar workspace struts.

## Requirements
- Make panel layout and monitor behavior changes in the Slint UI and its Rust shell integration; do not add Plank, `gsettings` dock settings, or a Plank synchronization daemon.
- Keep monitor geometry dynamic and avoid hardcoded output names.
- Preserve the panel's position when the companion sidebar resizes.
- Verify layout changes with the Slint shell's existing tests or a session-level check where available.

Plank and its responsive daemon have been removed. Do not restore them as a compatibility fix.
