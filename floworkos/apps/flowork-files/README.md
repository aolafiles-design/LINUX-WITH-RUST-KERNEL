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
- Open files through their MIME-registered default application using `gio
  open`. The session registers the maintained mappings for text/code (VS Code),
  web/PDF/images (Chrome), archives (Flowork Archive), audio/video (Flowork
  Media Player), and directories (Flowork Files).
- Provide the Flowork Slint file/folder picker as the `FileChooser` backend for
  xdg-desktop-portal clients. The picker displays a file type column, common
  type categories, and application-provided MIME/glob filters. For open-file
  requests it initially selects the application's first restrictive supported-
  file filter (or its explicit restrictive current filter), skipping generic
  catch-all filters such as `*` and `*/*`. Requests without restrictive
  application filters continue to show all file types. Its
  Places sidebar provides Home, Downloads, Documents, Pictures, Desktop,
  Music, Videos, Public, and Templates, highlights the active folder, and keeps
  that place highlighted while browsing its subfolders. Its list scrolls when
  it exceeds the sidebar height. The type filter is a compact
  control in the bottom action bar, with its options opening upward above it.
  Selection updates preserve the list model so double-click navigation into
  subfolders works. The picker opens at a consistent 1000x680 logical-pixel
  size for each request, while remaining resizable during use. Closing the
  picker window returns a cancellation response to the requesting application.
  Save-file dialogs keep Save enabled when a filename is present, including
  after navigating into another folder; Save Here dialogs remain enabled while
  navigating and use the current folder unless a folder is explicitly selected.
  Other portal interfaces retain
  the system GTK backend as a fallback; the session installs
  the backend registration and selects it only for `FileChooser`. Chrome
  launchers opt in to portal file dialogs; restart Chrome after this setting is
  installed so it uses the Flowork picker for downloads and uploads.
- Double-click files to open them and directories to navigate; selection
  updates preserve the file model so the first click does not cancel the
  second click.
- Create empty files and folders by name from the right-click context menu.
- Select items individually, add/remove with Ctrl-click, select ranges with
  Shift-click, and select or clear all visible items. Ctrl+A/C/X/V, Ctrl+F,
  Ctrl+L, Delete, and F2 are also supported. File-pane clicks restore shortcut
  focus, while Ctrl+V in an active search or path editor remains text paste.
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

## File-manager feature baseline

The expected baseline is informed by the GNOME Files user documentation for
[browsing](https://help.gnome.org/gnome-help/files-browse.html),
[opening files](https://help.gnome.org/gnome-help/files-open.html),
[copying and moving](https://help.gnome.org/gnome-help/files-copy.html),
[deletion and Trash](https://help.gnome.org/gnome-help/files-delete.html),
[sorting](https://help.gnome.org/gnome-help/files-sort.html),
[search](https://help.gnome.org/gnome-help/files-search.html),
[bookmarks](https://help.gnome.org/gnome-help/nautilus-bookmarks-edit.html), and
[properties](https://help.gnome.org/gnome-help/nautilus-file-properties-basic.html).
These documents are used only as a behavior checklist; Flowork Files remains a
native Rust/Slint application and does not depend on GNOME or GTK.

| Area | Current coverage | Remaining gap |
| --- | --- | --- |
| Navigation and locations | Breadcrumbs, editable paths, parent/back/forward, common locations, mounted media, bookmarks | Multiple working tabs/windows and removable-volume eject |
| Views, sorting, filters | Grid/list, name/size/date/type sorting, direction, current-folder query and kind filters | Configurable columns and persisted view preferences |
| Selection and keyboard | Single, Ctrl-toggle, Shift-range, select/clear all, Ctrl+A/C/X/V, Ctrl+L/F, Delete, F2 | Arrow-key roving selection and broader shortcut/accessibility review |
| Open and associations | Double-click opens through `gio` default handler selected by detected MIME type; directories navigate | Per-file “Open With” chooser and setting defaults from the app |
| Clipboard and drag-and-drop | In-app copy/cut/paste for files and folders, with no overwrite | Cross-application clipboard integration and drag-and-drop |
| File/folder operations | Create, rename, copy, move, Trash, permanent delete, ZIP creation | Bulk rename and clearer pre-operation confirmation for destructive actions |
| Trash and recovery | Trash view, restore to original location, permanent deletion | Undo and an explicit empty-Trash operation |
| Search | Case-insensitive name matching in the current folder | Recursive/location selection and richer metadata search |
| Bookmarks | Built-in places and imported/custom local bookmarks | Add, rename, and remove bookmarks in the UI |
| Archives | ZIP creation; ZIP/7z/RAR/TAR extraction, unsafe-entry checks, conflict choices | Archive browsing and broader end-to-end format/permission testing |
| Properties and metadata | File type, size, modified time, and basic details | Permissions editing and extended image/media metadata |
| Accessibility | Some controls expose button labels; mouse and core shortcuts are present | Full keyboard-only navigation, screen-reader semantics, and assistive-technology testing |

This is a gap inventory, not authorization to expand scope automatically. The
three priority regressions listed in the December 2026 handoff (open files,
subfolder navigation, and Ctrl+V) were fixed first. Next, validate the primary
flows and failure cases before choosing further feature work.

Build and install the executable into the repository's `bin/` directory:

```sh
./apps/flowork-files/build.sh
```

The ISO builder consumes the checked-in application sources and the generated
`bin/flowork-files` executable. The launcher is `apps/flowork-files.desktop`;
`apps/flowork-computer.desktop` opens the filesystem root.
