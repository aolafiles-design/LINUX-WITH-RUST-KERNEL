# PASSIVE TRIGGER: NATIVE APPLICATION DEVELOPMENT

## 1. Context & Activation Scope
Triggered when the user asks to create or build a bespoke desktop application or utility.

## 2. Mandatory Behavioral Invariants
- Do not use the removed `flow-app` command or WebKitGTK-backed `quantum-glass` template. A native Slint replacement is not yet available.
- Prefer native Slint/Rust components and existing project patterns. If required scaffolding or build dependencies are unavailable, state that explicitly rather than claiming the app is installed or working.
- Verify the implementation with the relevant build and tests before registering or launching it.

## 3. Strict Prohibitions
- NEVER hardcode personal `/home/<username>` paths; store apps in `/opt/floworkos/apps/<app_id>`.
- NEVER add Plank `.dockitem` entries or alter Plank settings. Update the native Slint launcher only when the feature explicitly requires it.
