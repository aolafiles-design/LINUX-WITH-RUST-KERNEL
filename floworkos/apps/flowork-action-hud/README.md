# Flowork Action HUD

The action confirmation HUD is a native Rust/Slint application. It preserves
the `flowork-action-hud <action> <path1> [path2...]` interface and requires
explicit confirmation before invoking the transformer.

Build and install it with:

```sh
./build.sh
```

The binary is installed to `../../bin/flowork-action-hud` and uses Slint's
winit backend with the FemtoVG renderer.
