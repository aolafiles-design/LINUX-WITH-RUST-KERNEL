# Flowork Palette

The searchable application, skill, and system-action palette is implemented in
Rust/Slint. The `flowork-palette --list` JSON interface remains available for
headless inventory checks.

Build and install it with:

```sh
./build.sh
```

The app binary is installed to `../../bin/flowork-palette` and uses Slint's
winit backend with the FemtoVG renderer.
