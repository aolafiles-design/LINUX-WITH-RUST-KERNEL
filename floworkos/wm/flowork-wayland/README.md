# Flowork nested Smithay session prototype

This is an isolated integration prototype for exercising Flowork's Slint
desktop shell as a Wayland client. It runs Smithay's Anvil compositor using
the Winit and EGL/GLES backends, pinned to a specific upstream revision, and
does not replace the active X11/Xfwm4/LightDM session.

Build the nested compositor and Slint desktop shell, then run them inside a
nested Wayland display:

```sh
./wm/flowork-wayland/build.sh
cargo build --manifest-path theme/themes/MR-FLOW-Slint/Cargo.toml
./session/flowork-wayland-test.sh
```

The test runner requires an existing X11 display for the nested Winit window.
It creates a private temporary runtime directory, starts the nested
compositor, waits for its Wayland socket, then launches the Slint shell with
`DISPLAY` unset and `XDG_SESSION_TYPE=wayland`. It stops the compositor and
removes the temporary runtime directory and test-local cache/state when the
shell exits. If a debug Slint shell exists, it uses that; otherwise it falls
back to the installed Flowork shell. Set `FLOWORK_SHELL_BIN` to test a
specific executable.

This prototype validates Slint-on-Wayland client plumbing only. Window and
workspace management still calls X11 tools such as `wmctrl` and `xdotool`,
which will fail in this session. The current Smithay test renderer is EGL/GLES;
the Slint application uses FemtoVG/software rendering. Neither component is
currently integrated with wgpu, and this prototype does not satisfy the target
Smithay/wgpu compositor architecture. It is not a Flowork compositor
implementation, hardware/KMS backend, login manager, or production session;
do not remove XFCE, X11, LightDM, or GTK packages based on this test.
