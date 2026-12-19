# Flowork Files

Flowork Files is a standalone Linux file manager written in Rust and Slint. It
does not use GTK, Cinnamon, WebKitGTK, or an embedded browser.

The interface uses Flowork's dark indigo-and-violet desktop palette with
translucent Slint surfaces, a curved glass artwork frame, deeply rounded
sidebar and file-list panes, pill-shaped toolbar controls, and a provided glass
artwork background optimized to 1040x700 in
`theme/themes/MR-FLOW-SLint/assets/scene-layers/Gemini_Generated_Image.png`. The
grey matte around the glass frame is feather-masked to transparency, then the
frame is cropped to fill the window instead of floating as a small image on a
black canvas. Sidebar and file-list backplates are transparent so the artwork
reads as one continuous glass surface; a dark whole-window tint keeps file
labels readable without stacking separate boxes over the frame. The glass
styling takes visual inspiration from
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
