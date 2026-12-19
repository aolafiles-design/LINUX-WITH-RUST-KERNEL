# Flowork Files

Flowork Files is a standalone Linux file manager written in Rust and Slint. It
does not use GTK, Cinnamon, WebKitGTK, or an embedded browser.

The interface uses Flowork's dark indigo-and-violet desktop palette with
translucent Slint surfaces, pill-shaped toolbar controls, softly curved panels,
and a compact locally generated PNG background at
`assets/glass-background.png` (800x540, approximately 38 KB) with subtle
elliptical refraction highlights. The glass styling takes visual inspiration from
[Glass Files — Interactive Folder by Daniss Godoy](https://www.figma.com/community/file/1711842850073823740/glass-files-interactive-folder),
licensed under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/).
The Figma artwork itself is not bundled.

Features:

- Browse home, common user folders, mounted media, and local filesystem paths.
- Show the 12 Flowork pillar bookmarks in a native Slint sidebar. Personal
  bookmarks are stored in `~/.config/flowork/bookmarks`; existing local GTK
  bookmarks are imported on first launch for backward-compatible migration.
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
