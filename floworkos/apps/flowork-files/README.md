# Flowork Files

Flowork Files is a standalone Linux file manager written in Rust and Slint. It
does not use GTK, Cinnamon, WebKitGTK, or an embedded browser.

Features:

- Browse home, common user folders, mounted media, and local filesystem paths.
- Navigate with back, forward, parent, path entry, and sidebar locations.
- Open files through the system's default application using `gio open`.
- Create folders; copy, cut, paste, rename, and move selected items to the
  freedesktop Trash using `gio trash`.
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
