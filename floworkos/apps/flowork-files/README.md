# Flowork Files

Flowork Files is a standalone Linux file manager written in Rust and Slint. It
does not use GTK, Cinnamon, WebKitGTK, or an embedded browser.

The interface uses the supplied Slint 1.19.1 file-explorer design, including
its navigation bar, sidebar, toolbar, grid/list views, inspector, icons, fonts,
and ambient background. Its reusable Slint sources and assets are under
`ui/design/`; the original archive is retained in
`theme/themes/flowork-os-—-file-explorer-(slint-1.19.1).zip`. The design is
adapted to Flowork Files' native filesystem backend and current user paths.

Features:

- Browse home, common user folders, mounted media, and local filesystem paths.
- Show the 12 Flowork pillar bookmarks in a native Slint sidebar. Personal
  bookmarks are stored in `~/.config/flowork/bookmarks`.
- Navigate with back, forward, parent, sidebar locations, or an editable path
  field. Click the path edit icon or press Ctrl+L to enter a path; press Enter
  to open it. Relative paths are resolved from the current folder.
- Search file and folder names in the current folder with the toolbar search
  field or Ctrl+F.
- Open files through the system's default application using `gio open`.
- Create empty files and folders by name from the right-click context menu.
- Select items individually, add/remove with Ctrl-click, select ranges with
  Shift-click, and select or clear all visible items. Ctrl+A/C/X/V, Ctrl+F,
  Ctrl+L, Delete, and F2 are also supported.
- Copy, cut, paste, move to Trash, permanently delete, and create ZIP archives
  for selected items. Extract Here unpacks ZIP, 7z, RAR, TAR, and common
  compressed TAR formats directly into the current folder. When extracted
  paths already exist, choose Overwrite, Keep Both (adds `(2)`, `(3)`, etc.),
  or Cancel. Unsafe paths and archive links are rejected.
- Open the Trash even before it exists, restore items using their `.trashinfo`
  metadata, and permanently delete items from inside the Trash.
- Copy directories recursively without following symbolic links and refuse to
  overwrite existing files.
- Accept local paths and `file://` URIs from desktop launchers.
- The desktop header's folder icon launches Flowork Files at Home. The Explorer
  window requests always-on-top behavior from the window manager.

Build and install the executable into the repository's `bin/` directory:

```sh
./apps/flowork-files/build.sh
```

The ISO builder consumes the checked-in application sources and the generated
`bin/flowork-files` executable. The launcher is `apps/flowork-files.desktop`;
`apps/flowork-computer.desktop` opens the filesystem root.
