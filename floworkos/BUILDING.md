# Building Flowork OS

This repository includes a source snapshot of the Flowork OS tree under `floworkos/`. It includes the ISO mastering scripts and Flowork kernel configuration/patches. It does not include credentials, downloaded AI runtimes/models, generated executables, or the upstream Linux kernel source.
The generated third-party URLhaus filter snapshot is also excluded from Git; refresh third-party filter data through its normal upstream update path when preparing a host.

## Important build constraints

The ISO builder is designed to run on a configured Flowork OS host, not on a clean generic Linux checkout. It captures the current host root filesystem and uses the running host's kernel/initrd, Calamares configuration, `/etc/skel`, and Flowork runtime assets. It expects the source tree at `/opt/floworkos` and checks host prerequisites before building. The clean connector vault template is tracked at `connector/data/vault.clean.json`; never copy a host `vault.json` into an ISO.

**Transitional desktop dependency status:** Cinnamon, GNOME, GTK, XFCE, and
LightDM packages and their installed desktop entries are not yet fully
removable. The ISO preflight reports any that remain as warnings and allows
them into the image; this is an explicit temporary exception, not a claim that
the image is free of those dependencies. Legacy desktop references in Flowork
source and other failed preflight checks remain blocking.

Publishing skips generated and local-only directories such as Cargo `target/`,
Python bytecode/cache directories, `node_modules`, `cache`, `scratch`, and
temporary folders. ISO mastering applies the same generated-directory exclusions
to the host rootfs. The installed `/opt/floworkos/runtime` and tool environments
needed at runtime are retained in the ISO.

Do not overwrite an existing `/opt/floworkos` installation blindly. Back it up and prepare a configured build host before staging source there. A successful ISO build also requires the runtime assets excluded from Git to be installed on that host. The builder temporarily prepares `/etc/skel` and `/home/flowork` for the live image, snapshots and restores both host profiles, and leaves the pre-build cleaner disabled by default. Set `FLOWORK_ISO_RUN_PREBUILD_CLEANER=1` only if you explicitly want its cache/log cleanup on the build host.

On a clean build host where `/opt/floworkos` does not already exist, stage the source snapshot with:

```bash
sudo install -d /opt/floworkos
sudo cp -a floworkos/. /opt/floworkos/
```

For an existing installation, back it up and merge only reviewed source changes instead of blindly copying over it.
The ISO builder reads its source files from `/opt/floworkos`, not from the Git checkout. Before building, make sure the reviewed versions of `session/flowork-session.sh`, `system/desktop-app-allowlist.txt`, and `theme/picom-quantum.conf` are staged there. The current builder captures `/` directly into SquashFS, so installed host packages and visible desktop entries are image contents—not false positives from a separate staging root. It warns when transitional Cinnamon/GNOME/GTK, XFCE, or LightDM packages and their installed desktop entries remain; the dependency-free migration is still pending. It excludes only the known retired `flowork-profile.desktop` and Audacity desktop files when their corresponding applications are absent from `/opt/floworkos`; all other broken visible shortcuts remain fatal. The builder does not yet create a clean package-manifest root filesystem. It also avoids seeding GNOME MIME defaults or Dconf databases into the live profiles. The user-profile gate, command palette, on-demand provisioner, action confirmation HUD, Click FX, Presentation Stage, Screenshot utility, Flowork Files, Archive, and read-only System Monitor are Rust/Slint applications. Presentation Stage preserves its `--title`, `--file`, `--stdin`, and positional-content CLI and renders Markdown blocks and raw SVG without GTK/WebKit. Screenshot preserves the existing `--area`, `--window`, `--fullscreen`, `--file`, and positional-output CLI, using `maim` on X11 and `grim` on Wayland. Flowork Files owns the native sidebar bookmarks at `~/.config/flowork/bookmarks` and imports existing local GTK bookmarks on first launch. Flowork Archive uses `7z` to list and extract archives, rejects unsafe paths and link entries, and skips existing output files. Build both replacement applications on the configured host before ISO preflight:

```bash
cd /opt/floworkos/apps/flowork-archive && ./build.sh
cd /opt/floworkos/apps/flowork-system-monitor && ./build.sh
```

Click FX still needs X11 RECORD and XShape; this GTK migration does not remove its X11 dependency. The theme manager now stores Flowork accent/icon state without GTK CSS, XSettings, or GNOME user overrides; XFCE/LightDM still require GTK; the interim ISO build warns and permits them, but the image remains non-GTK-free until they are replaced. `flowork-wm` is an experimental X11 window manager using `x11rb`; the repository has no Smithay compositor yet. Do not remove the X11/GTK desktop packages until a Smithay-based session and login path boot and pass live-image recovery tests.

The ISO profile sync no longer copies `gtk-3.0`, `gtk-4.0`, or Dconf user settings. It removes any existing Dconf database from the temporary live profiles before mastering; the builder restores the original host profiles after the build. Legacy GTK bookmarks are imported one-way into Flowork Files storage; the login session and bookmark synchronizer do not write GTK preferences or bookmark files.

## Build Flowork Click FX

From the repository root, build and test the Slint overlay before installing it
to the configured Flowork OS host:

```bash
cd floworkos/apps/flowork-click-fx
cargo fmt -- --check
cargo test --locked
cargo build --release --locked
```

The ISO preflight verifies the installed GTK-free binary, its systemd service,
and exclusion of the application's Cargo `target/` directory from the image.

## Build Flowork Presentation Stage

The native Slint Presentation Stage keeps the existing `flowork-present`
command interface. Markdown files can be supplied with `--file`, through
`--stdin`, or as positional content; use `--title` to set the window title.
Markdown headings, paragraphs, lists, quotes, tables, code blocks, rules, and
raw SVG blocks are rendered by the native UI.

```bash
cd floworkos/apps/flowork-present
cargo fmt -- --check
cargo test --locked
cargo build --release --locked
```

Run `./build.sh` on the configured Flowork OS host to install the release
binary at `/opt/floworkos/bin/flowork-present`. The ISO preflight verifies its
GTK/WebKit-free linkage and keeps the Cargo `target/` directory out of the image.

## Build Flowork Screenshot

The native Slint screenshot utility replaces the former GTK/GDK/GdkPixbuf/Cairo
UI while preserving its desktop launcher and CLI. No arguments launch area
selection; `--file` or a positional output path capture silently. It needs
`maim`, `xclip`, and `xdotool` on X11; `grim` is used for Wayland full-screen
capture.
Interactive area selection and the action preview are native Slint windows.

```bash
cd floworkos/apps/flowork-screenshot
cargo fmt -- --check
cargo test --locked
cargo build --release --locked
```

Run `./build.sh` on the configured Flowork OS host to install
`/opt/floworkos/bin/flowork-screenshot`. ISO preflight checks the GTK-free
binary, launcher, capture tools, and exclusion of Cargo build artifacts.

## Build the Slint desktop shell

From the repository root:

```bash
cd floworkos/theme/themes/MR-FLOW-Slint
./scripts/setup-assets.sh
cargo fmt -- --check
cargo test
cargo build --release
```

`setup-assets.sh` downloads visual layers from the upstream repositories documented in the script. Check their licenses before redistributing those assets. To make the built shell available to the ISO builder on a configured host:

```bash
sudo install -D -m 0755 target/release/mr-flow-shell \
  /opt/floworkos/theme/themes/MR-FLOW-Slint/mr-flow-shell
```

## Build the Flowork kernel

The repository contains Flowork's kernel configuration fragment, NVIDIA compatibility patches, and build scripts under `system/kernel/`. It does not vendor the full Linux source tree. Obtain a complete Rust-for-Linux Linux 7.3 source tree from the [upstream kernel repository](https://github.com/Rust-for-Linux/linux) and point `KERNEL_SRC_DIR` at it; use a source revision compatible with the patches in this directory.

The kernel builder seeds `.config` from `/boot/config-$(uname -r)` by default, merges `flowork-universal.config`, validates required options, and builds Debian kernel packages. Set `BASE_CONFIG` when using a different compatible base configuration:

```bash
KERNEL_SRC_DIR="$HOME/kernel-build/linux-flowork-rust" \
  /opt/floworkos/system/kernel/build-flowork-kernel.sh --config-only

KERNEL_SRC_DIR="$HOME/kernel-build/linux-flowork-rust" \
  /opt/floworkos/system/kernel/build-flowork-kernel.sh
```

Review the upstream kernel and NVIDIA driver license terms and build prerequisites before compiling or redistributing packages. Install and boot the resulting kernel on the build host before producing an ISO if it is the kernel you want included.

## Build the live ISO

After preparing a configured Flowork OS host, staging the source at `/opt/floworkos`, installing its required runtime assets, building/installing the Slint shell, and installing the desired kernel/initrd:

```bash
sudo /opt/floworkos/iso-builder/build-live-iso.sh check
sudo /opt/floworkos/iso-builder/build-live-iso.sh dry-run
sudo /opt/floworkos/iso-builder/build-live-iso.sh build
```

The ISO and checksum are written under `~/Downloads/flowork-iso-build/`. The builder creates a snapshot of the host, so review the preflight output and ensure personal data and credentials are not present in the filesystem being captured.
