# Flowork User Profile

The identity gate is a native Rust/Slint app. It preserves the `flowork-user-profile`
command and supports the existing session startup, JSON inspection, and non-interactive
profile update options.

Build and install it with:

```sh
./build.sh
```

The binary is installed to `../../bin/flowork-user-profile`. The app uses Slint's
winit backend and FemtoVG renderer and does not use PyGObject or GTK.
