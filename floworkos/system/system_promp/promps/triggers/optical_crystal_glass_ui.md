# OPTICAL CRYSTAL GTK APPLICATION UI

## 1. Context & Activation Scope
Applies when designing, modifying, or rendering GTK/Cairo application windows and dialogs. Do not use these patterns to create persistent desktop overlays or widgets.

## 2. Mandatory Behavioral Invariants
- **Canvas Headroom Padding:** Always allocate outer canvas padding (`pad_x >= 14`, `pad_y >= 8`) inside the GTK window so outer glowing halos and stroke arcs are never truncated by window pixmap boundaries.
- **Unclipped Specular Rim:** When stroking window borders in Cairo, offset path geometry by `pad = 2.0` (`bx = pad, by = pad, bw = w - 2*pad, bh = h - 2*pad`) to ensure 100% of the anti-aliased specular stroke remains inside the surface.
- **Form Alignment:** Keep input controls aligned with their labels and avoid overlapping borders or controls.
- **Window Sizing:** Size regular application windows to their content and available display area; use parented dialogs instead of desktop-level floating surfaces.
- **Single-Tier Glass Toolbars:** Unify headers into a single cybernetic glass toolbar combining navigation chips, truncated titles, metadata badges, and micro-action controls.

## 3. Strict Prohibitions
- NEVER draw Cairo paths at `(0, 0)` with stroke line width > 1.0 without internal stroke padding.
- NEVER create a persistent desktop overlay or widget as part of an application window.
- NEVER allow asymmetric chat bubble margins that cause lopsided rendering.
