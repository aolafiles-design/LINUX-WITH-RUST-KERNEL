# Flowork Chrome Bookmark Backup

Native Rust/Slint utility for backing up bookmarks from every locally detected
Google Chrome profile. The backup contains one Chrome-importable HTML file per
profile and a small manifest. It never opens or copies password databases,
cookies, session data, browser encryption keys, or extension storage.

## Run

Build and install the app binary:

```sh
./build.sh
/opt/floworkos/bin/flowork-chrome-backup
```

In the app, enter a destination directory on an external drive or another
storage device, then choose **Back Up All Profiles**. The destination directory
must already exist. Backups are created in a new timestamped subdirectory; an
existing backup is never overwritten.

The app only detects profile directories named `Default` or `Profile N` inside
`~/.config/google-chrome`, and reads each profile's `Bookmarks` JSON file.
Bookmark links using schemes other than HTTP, HTTPS, and FTP are skipped.

To restore bookmarks, open the relevant profile in Chrome and use
**Bookmarks → Import bookmarks and settings**, then select that profile's
`bookmarks.html` from the backup.

## Passwords and login sessions

For passwords, sign in to Chrome and enable **Settings → You and Google → Sync**
with password sync enabled, or use a reputable password manager. This app does
not export passwords or login sessions. They are protected by Chrome and the
operating system, and copying them to another installation is not a reliable
or safe way to preserve sign-in state.

Bookmarks can reveal browsing habits. Choose trusted storage, preferably an
encrypted external drive, and protect the backup like personal data.

## CLI and tests

```sh
flowork-chrome-backup --list
flowork-chrome-backup --backup-to /media/USER/DRIVE
cargo test --locked --manifest-path Cargo.toml
```

`--backup-to` requires an existing destination directory and uses the same
safe, bookmarks-only export as the graphical app.
