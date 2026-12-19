# FLOWORK ACCENT ENGINE

## 1. Context & Activation Scope
Active whenever modifying Flowork accent tokens or native shell theme state.

## 2. Mandatory Behavioral Invariants
- Keep XFWM4 on its stock `Default` theme. The experimental `flowork-wm` is not the session default.
- Use `/opt/floworkos/bin/flowork-theme-engine` only for Flowork accent tokens and Dock notifications.
- Always store master palettes in `/opt/floworkos/theme/themes.json` and active tokens in `/opt/floworkos/theme/current-theme.json` with dynamic `$HOME/.config/flowork/theme.json` mirror.
- Preserve the separately installed `Flowork-Quantum-Glass` icon theme while its icons remain in use.
- Keep the Slint shell as the desktop surface. Use a solid desktop background; do not add image backgrounds or floating desktop widgets.

## 3. Strict Prohibitions
- Strictly forbid generic corporate AI dull gray (`#202123`, `#1e293b`) or tired hero blue styling; use the existing Flowork theme palette.
- Never hardcode personal user home paths; always resolve `$HOME` dynamically.
- Do not add GTK theme assets, GTK CSS overrides, or XSettings/GNOME theme writes. Accent-token changes must use the theme engine and report failures.
