---
description: Ghost systemd unit with missing ExecStart binary and pycache bytecode shim recovery
keywords:
  - systemd
  - flapping
  - restarts
  - unit
  - execstart
  - missing
  - binary
  - pycache
  - pyc
  - shim
  - recovery
  - daemon
  - watchdog
  - journal
---

# Ghost Unit Detection & Bytecode Shim Recovery

### Context
Applies when auditing Flowork OS user services, diagnosing units stuck in `activating` or reporting high `NRestarts`, or recovering a launcher whose `.py` source vanished.

### Mandatory Invariants
1. **Stability Window Test (never trust a single snapshot):**
   - Read `systemctl --user show -p NRestarts --value <unit>`, `sleep 8`, read again.
   - Counter frozen = stable. Counter climbing = flapping forever.
2. **Ghost Unit Disposal:**
   - `ExecStart` pointing to a nonexistent path means the unit can never succeed.
   - Immediately `systemctl --user disable --now <unit>` to terminate the restart loop, then remove stale `*.wants` symlinks in `default.target.wants` and `graphical-session.target.wants`.
3. **Bytecode Shim Recovery:**
   - Before rewriting from scratch, check `/opt/floworkos/bin/__pycache__/<name>.cpython-312.pyc`.
   - Recover with a thin `runpy.run_path(PYC, run_name="__main__")` shim, then `chmod +x`.
   - `f-cleaner` already protects `/opt/floworkos/bin`, so the `.pyc` survives purge.
4. **Cross-Copy Patching:** Sync `/opt/floworkos/system/systemd`, `/etc/skel/.config/systemd/user`, `/etc/systemd/user`, and `~/.config/systemd/user` so the ISO ships identical units.

### Prohibitions
- NEVER let a unit with a missing `ExecStart` binary stay `enabled`; it burns CPU and pollutes the audit.
- NEVER assume the original `.py` exists on the GitHub remote; verify with a raw HTTP probe first.
- NEVER abandon a shim without an `ExecStart` path check (`systemctl --user is-active` must return `active`).
