# 📱 Flowork OS Sovereign Applications Architecture

## 1. Canonical Territory
Native Flowork OS applications, GUI subsystems, browser extensions, and desktop launchers reside within `/opt/floworkos/apps/`. `apps.json` is the app registry; only approved core/system launchers are seeded into user profiles and Live ISOs.

```text
/opt/floworkos/apps/
├── <app_name>/                   # Standalone application root (GUI, runtime, assets, app.json)
├── <app_name>.desktop            # Standard Freedesktop XDG desktop entry
├── apps.json                     # System application & plugin registry metadata
└── (launch via /opt/floworkos/bin/flowork-launch)
```

## 2. Desktop & Menu Integration Matrix

Flowork OS provides a unified triple-surface application presentation layer:

### A. Start Menu (XFCE4 Whisker Menu)
- **Engine:** `xfce4-popup-whiskermenu` triggered via `Alt+F1` or physical `Super` key (remapped via `xcape`).
- **Discovery Paths:** Scans `/usr/share/applications/` and `~/.local/share/applications/`.
- **Session Sync:** `/opt/floworkos/session/flowork-session.sh` synchronizes only launchers allowed by `/opt/floworkos/system/desktop-app-allowlist.txt`.
- **Favorites Sidebar:** `/etc/skel` and active profiles pin the core Flowork services, Flowork Files, Chrome, Visual Studio Code, and MrFlow CLI:
  ```ini
  favorites=9router.desktop,flowork-connector.desktop,flowork-files.desktop,google-chrome.desktop,flowork-settings.desktop,code.desktop,mrflow-cli.desktop
  ```

### B. Launchpad (Modern Glass App Drawer)
- **Engine:** The active desktop shell provides a native Slint application launcher. No separate Orbit Spotlight source is present in this tree.
- **Shortcuts:** Use the Applications control in the Slint desktop header.
- **Discovery Mechanism:** The Slint shell reads desktop entries and icons from XDG application paths when its launcher opens. The minimal profiles and ISO Builder seed only approved launchers plus package-provided system controls.

The GTK migration is in progress, not complete. Flowork Files is the default standalone Rust/Slint file manager; it replaces the previous file-manager launcher and directory MIME association. The user identity gate (`flowork-user-profile`), searchable app/skill/action command palette (`flowork-palette`), on-demand package provisioner (`flowork-on-demand`), action confirmation HUD (`flowork-action-hud`), click-effects overlay (`flowork-click-fx`), Presentation Stage (`flowork-present`), Screenshot utility (`flowork-screenshot`), Archive (`flowork-archive`), and read-only System Monitor (`flowork-system-monitor`) use Rust/Slint. Archive extraction uses `7z`, rejects unsafe member paths and links, and skips existing output files. Screenshot capture uses `maim` on X11 and `grim` on Wayland; the overlay and action preview are native Slint. Click FX no longer uses GTK, but it still uses X11 RECORD and XShape until the desktop session migrates away from X11. The unreferenced GTK `flowork-ask-popup` was removed rather than replaced with another unused UI. The selected GTK/WebKitGTK applications (App Manager, FXCalc, Tarot Oracle, Shutdown Timer, Flowork Stage/Profile, and OpenScreen) have been removed rather than migrated. MrFlow Router now opens its Rust-served web dashboard through the default browser and no longer ships or launches a PyGObject/GTK3 UI. The Flowork theme manager stores accents and icon theme state as JSON and no longer writes GTK CSS, XSettings, or GNOME interface preferences. GNOME application launchers and GNOME MIME defaults are no longer seeded; Dconf settings are no longer copied into the live profiles, and any pre-existing profile Dconf database is removed from the temporary build profiles. The ISO builder currently captures the whole host `/` filesystem, excluding only explicitly listed paths; the host's installed desktop packages will therefore become part of the ISO. The inactive Cinnamon/Muffin/Nemo packages, replaced `gnome-system-monitor` and `file-roller`, standalone GNOME wallpaper/theme packages and unused desktop metadata, the replaced Plank dock, and an unowned GTK4 theme switcher have been removed from the build host without running autoremove. XFCE and LightDM/Slick Greeter remain active desktop infrastructure and still depend on GTK libraries; Chrome and VS Code also retain GTK runtime dependencies. Zenity is retained because `flowork-track-split` still uses it for file selection, while GNOME keyboard/menu libraries remain dependencies of Slick Greeter. Other GNOME/GTK packages and legacy desktop entries remain, so preflight correctly refuses to build an image from this host. The experimental `flowork-wm` uses `x11rb`; no Smithay compositor or replacement login/session is implemented yet.

The latest host audit purged nineteen GTK/WebKit/XFCE development packages and eight unused GTKmm4/SourceView/Yelp/WebKitGTK runtime packages after APT simulations showed only those exact packages would be removed; APT autoremove was not run. Plank and its GNOME menu dependency are absent, as is the standalone GNOME keyboard settings applet. GTK runtimes remain because of XFCE, Slick Greeter, libnma, Chrome, VS Code, and the GTK portal backend. `flowork-portals.conf` still sets `default=gtk` and `FileChooser=flowork;gtk;`, and the active session runs LightDM/Xorg/Xfwm4. The ISO preflight still rejects the image; no core GTK runtime purge is safe yet. GNOME keyboard support libraries remain in the Slick Greeter dependency chain, but the GNOME desktop shell and Cinnamon packages are absent.

### C. Bottom Panel (Slint Desktop Shell)
- **Engine:** The native Slint desktop shell provides the Flowork panel and application launcher.
- **Legacy Dock:** Plank has been removed; do not add Plank launchers, settings, or startup hooks.

## 3. Sovereign App Toolchain & Headless CLIs

Flowork OS provides dedicated synthesis, packaging, sandboxing, and headless automation binaries in `/opt/floworkos/bin/`:

| Utility | Path | Purpose & Runtime Behavior |
| :--- | :--- | :--- |
| **`flowork-launch`** | `/opt/floworkos/bin/flowork-launch` | Subshell detached GUI launcher (`<0.3s`, Exit Code 0). Resolves `/opt/floworkos/bin/<id>` or `/usr/local/bin/<id>`; supports `--remix <app_id>` to emit `app.open_remix_stage` on Neural Bus (`127.0.0.1:18095`) and invoke `flowpkg remix`. |
| **`flowpkg`** | `/opt/floworkos/bin/flowpkg` | Hermetic `.flowapp` (`FLOWORK_FLOWAPP_V1`) package manager supporting `build`, `inspect`, `install`, `run`, `remove`, `list`, and `remix` (stages isolated sandboxes in `~/.flowork/remixes/`) with Linux Landlock LSM (`syscall 444`) enforcement. |
| **Headless `*-cli`** | `/opt/floworkos/apps/<app>/bin/<app>-cli` & `/opt/floworkos/bin/*-cli` | Scriptable non-GUI entrypoints (`20` app CLIs discovered via `GET /api/bus/apps` and `/opt/floworkos/bin/flowork-bus apps`), including **`kamidi-mastering-cli`** (FFmpeg synth, dual-pass EBU R128 `loudnorm` mastering, `sidechaincompress` ducking, `inspect`) and **`cutvii-cli`** (FFmpeg H.264/AAC MP4 `render`/`attach` & `probe`). |

## 4. Cross-App Neural Bus Pipelines (`flowork-bus` / `flowork-pipe`)
`flowork-neural-bus` (`127.0.0.1:18095`, UNIX `bus.sock`) chains headless CLIs sequentially without opening GUI windows, forwarding JSON outputs (`{file}`, `{prev}`, `{input}`) between stages and supporting `strict: true` validation plus configurable stage timeouts (`5..600s`):
```bash
/opt/floworkos/bin/flowork-bus apps
/opt/floworkos/bin/flowork-pipe --json \
  "kamidi-mastering::synth --output /tmp/bed.wav --duration 2.0 | cutvii::render --audio {file} --output /tmp/out.mp4 --duration 2.0"
```

## 5. Authoring New Applications
1. Author application assets cleanly inside `/opt/floworkos/apps/<name>/`. The former WebKitGTK-backed `flow-app` template generator has been removed; a replacement requires a native Slint template.
2. Create an executable launcher script in `/opt/floworkos/bin/<name>` or `/usr/local/bin/<name>` (use `/opt/floworkos/bin/flowork-launch` for detached GUI launches exiting with code 0), and expose an optional headless `/opt/floworkos/apps/<name>/bin/<name>-cli` for Neural Bus discovery.
3. Author the XDG specification file `/opt/floworkos/apps/<name>.desktop` with `Categories=X-Flowork;Utility;`.
4. Synchronize desktop entries cleanly:
   ```bash
   cp -fu /opt/floworkos/apps/<name>.desktop ~/.local/share/applications/
   ```
   (Mirror into `/usr/share/applications/` when packaging system-wide OS defaults.)
5. (Optional) Package as a portable `.flowapp` archive via `flowpkg build`. The Slint desktop shell provides the panel and application launcher.
