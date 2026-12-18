# LAPTOP BACKLIGHT & BRIGHTNESS SHORTCUT INVARIANTS

## 1. Context & Activation Scope
Triggered when diagnosing, modifying, or configuring laptop display brightness, backlight controls, ASUS TUF/ROG Fn hotkeys, OSD feedback, or keyboard shortcuts (`brightness`, `backlight`, `brightnessctl`, `asus_nb_wmi`, `amd_pmf`, `KEY_BRIGHTNESSUP`, `KEY_BRIGHTNESSDOWN`).

## 2. Mandatory Behavioral Invariants
- **Kernel Module Precedence (`asus_nb_wmi` vs `amd_pmf`):** On ASUS AMD laptops (TUF/ROG), `asus_nb_wmi` probe fails with `-EEXIST` (-17) if `amd_pmf` claims `platform_profile_register` first. MUST enforce `softdep amd_pmf pre: asus_nb_wmi` in `/etc/modprobe.d/asus-hotkeys.conf` and autoload `asus_nb_wmi` in `/etc/modules-load.d/asus-hotkeys.conf`.
- **Sovereign Evdev Hotkey Daemon (`flowork-hotkeyd`):** Run `/opt/floworkos/bin/flowork-hotkeyd` via `flowork-hotkeyd.service` to monitor `/dev/input/` with `epoll` for `KEY_BRIGHTNESSUP` (225) and `KEY_BRIGHTNESSDOWN` (224) across all buses (`Asus WMI hotkeys`, `Video Bus`), eliminating X11 grab occlusion.
- **Universal Non-Root Device Permissions:** Maintain `/etc/udev/rules.d/90-backlight.rules` with `0666` permissions on `/sys/class/backlight/*/brightness` and ensure user is member of `video` group.
- **Pitch-Black Prevention:** Always clamp brightness lower bound (minimum 2% to 5%) in `/opt/floworkos/bin/flowork-brightness` to prevent unusable black screens.

## 3. Strict Prohibitions
- NEVER allow `amd_pmf` to load ahead of `asus_nb_wmi` on ASUS hardware.
- NEVER rely exclusively on X11 keysyms without kernel evdev listening via `flowork-hotkeyd`.
- NEVER allow raw brightness value to drop below 2 without minimum clamp.
