# FLOWORK ACCENT ENGINE & SLINT THEME

## 1. Context & Activation Scope
Active whenever modifying Flowork accent tokens or Slint theme behavior.

## 2. Mandatory Behavioral Invariants
- Native Flowork surfaces use Slint theme tokens; do not create or distribute Flowork GTK theme assets.
- Keep GTK applications on their toolkit/system default only as a temporary compatibility path while their Slint replacements are incomplete.
- Keep XFWM4 on its stock `Default` theme while it remains the session window manager.
- Use `/opt/floworkos/bin/flowork-theme-engine` only for Flowork accent tokens and Dock notifications.
- Always store master palettes in `/opt/floworkos/theme/themes.json` and active tokens in `/opt/floworkos/theme/current-theme.json` with dynamic `$HOME/.config/flowork/theme.json` mirror.
- Preserve the separately installed `Flowork-Quantum-Glass` icon theme while its icons remain in use.
- Keep the Slint shell as the desktop surface. Use a solid desktop background; do not add image backgrounds or floating desktop widgets.

## 3. Strict Prohibitions
- Strictly forbid generic corporate AI dull gray (`#202123`, `#1e293b`) or tired hero blue styling; use the existing Flowork theme palette.
- Never hardcode personal user home paths; always resolve `$HOME` dynamically.
- Do not add GTK theme assets, GTK CSS accent injection, or per-user GTK theme overrides. Accent-token changes must use the theme engine and report failures.
