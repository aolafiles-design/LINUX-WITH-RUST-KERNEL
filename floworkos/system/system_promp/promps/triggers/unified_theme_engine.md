# UNIFIED THEME ENGINE & OPTICAL CRYSTAL GLASS DOCTRINE

## 1. Context & Activation Scope
Active whenever modifying desktop aesthetics, theme tokens, GTK styling, or XFWM4 window frames.

## 2. Mandatory Behavioral Invariants
- Enforce the unified theme standard: orchestrate Window Manager (XFWM4), GTK 3/4 CSS, and Dock indicators via `/opt/floworkos/bin/flowork-theme-engine`.
- Always store master palettes in `/opt/floworkos/theme/themes.json` and active tokens in `/opt/floworkos/theme/current-theme.json` with dynamic `$HOME/.config/flowork/theme.json` mirror.
- Re-synthesize XFWM4 titlebar hairlines and jewel controls dynamically on theme changes using `/opt/floworkos/theme/generate-xfwm4-theme.py`.
- Keep the XFCE header panel and its menu intact. Use a solid desktop background; do not add image backgrounds or floating desktop widgets.

## 3. Strict Prohibitions
- Strictly forbid generic corporate AI dull gray (`#202123`, `#1e293b`) or tired hero blue styling; use the existing Flowork theme palette.
- Never hardcode personal user home paths; always resolve `$HOME` dynamically.
- Never write fragmented theme hacks; all aesthetic changes must flow through the unified theme engine with Exit Code 0 verification.
