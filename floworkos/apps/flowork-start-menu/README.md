# Flowork Start Menu Preview

Standalone Slint prototype for the Flowork launcher. It uses Slint's Winit
backend, which selects Wayland when the session exposes `WAYLAND_DISPLAY` and
can also run as a preview in an existing X11 session. FemtoVG renders the UI;
the transparent surface is designed for backdrop blur from a compositor that
supports it.

The interface uses the shared Flowork Spatial Slint theme tokens from
`/opt/floworkos/theme/Flowork-OS/slint/theme.slint` and upstream Flowork menu
artwork from
`/opt/floworkos/theme/Flowork-OS/flowork/menu-symbolic.svg`. Its header shows
that existing artwork rather than a hand-drawn menu glyph. The menu has a
full-width search bar, app tabs, an alphabetized launcher list, favorite apps,
and a recently-added section. It discovers visible `Type=Application` desktop
entries from the user's XDG applications directory, the system XDG application
directories, and `/opt/floworkos/apps`. It uses each entry's `Name`, `Comment`,
`Categories`, `Icon`, and launcher file directly. App icons are loaded from
their desktop entry's icon name/path using the active icon theme and its
declared fallbacks; no substitute app glyphs are drawn. Additions, removals,
and edits appear while the menu is open (refresh interval: two seconds), and
the application list scrolls when needed.

Build and install the preview executable with:

```sh
./apps/flowork-start-menu/build.sh
```

The preview remains separate from the active desktop menu until its design and
Wayland behavior are approved.
