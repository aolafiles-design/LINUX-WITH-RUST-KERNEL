# Flowork Click FX

The click-effects daemon uses one transparent Slint/FemtoVG overlay and a Rust
X11 RECORD listener. Its empty XShape input region is reapplied after map and
configure events, keeping the overlay click-through. Slint updates individual
ripple model rows so damage stays within each ripple's bounds; each effect
expires after 260 ms, and the animation timer stops when there are no ripples.

GTK has been removed from the application. X11 RECORD and XShape remain runtime
requirements until the desktop session migrates away from X11.

The existing service and command interface remain available:

```text
flowork-click-fx [daemon|start|stop|restart|status|toggle|test]
```

Build and install it with `./build.sh`. The installed binary remains at
`../../bin/flowork-click-fx`.
