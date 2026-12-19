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
- Navigate with back, forward, parent, path entry, and sidebar locations.
- Open files through the system's default application using `gio open`.
- Create folders with a name prompt; copy, cut, paste, rename, and move items
  to the freedesktop Trash from the right-click menu or inspector.
- Open the Trash even before it exists, restore items using their `.trashinfo`
  metadata, and permanently delete items from inside the Trash.
- Copy directories recursively without following symbolic links and refuse to
  overwrite existing files.
- Accept local paths and `file://` URIs from desktop launchers.

Build and install the executable into the repository's `bin/` directory:

```sh
./apps/flowork-files/build.sh
```

The ISO builder consumes the checked-in application sources and the generated
`bin/flowork-files` executable. The launcher is `apps/flowork-files.desktop`;
`apps/flowork-computer.desktop` opens the filesystem root.
