# Flowork On-Demand

The on-demand package provisioner uses a native Rust/Slint progress window while
retaining its existing `flowork-on-demand <app_slug> [App Title] [Icon Path]`
entry point. `--cli` forces the no-window provisioning path.

Build and install it with:

```sh
./build.sh
```

The binary is installed to `../../bin/flowork-on-demand` and uses Slint's
winit backend with the FemtoVG renderer.
