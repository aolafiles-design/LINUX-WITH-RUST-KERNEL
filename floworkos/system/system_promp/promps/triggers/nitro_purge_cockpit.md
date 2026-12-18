# SOVEREIGN NITRO PURGE & RAM TACHOMETER COCKPIT DIRECTIVE

## 1. Context & Activation Scope
Triggered when managing system hygiene, clearing temporary cache, dropping kernel RAM buffers, or purging TTS audio artifacts.

## 2. Mandatory Behavioral Invariants
- **CLI-Only Hygiene Interface:** Keep system-cleanup actions callable without a resident desktop widget. Do not restore the removed cockpit widget.
- **Deep Clean Scope:** Purge targets must include: all empirical screenshot captures (`~/Pictures/Screenshots/*`, `/opt/floworkos/screenshots/*.png`, `/opt/floworkos/screenshots/thumbs/*`, `/dev/shm/*screen*`), temporary TTS/piper/voice audio files (`/tmp/*.wav`, `/tmp/*voice*`), thumbnail cache (`~/.cache/thumbnails`), user trash (`~/.local/share/Trash`), kernel cache drop (`vm.drop_caches=3`), memory compaction (`vm.compact_memory=1`), systemd journal vacuuming, and all registered application temporary cache/session directories under `/opt/floworkos/apps/` and `~/.cache/`. Dilarang keras menyisakan residu cache aplikasi atau tumpukan screenshot.
## 3. Strict Prohibitions
- NEVER resurrect standalone `diskcraft.desktop` launcher icons.
- Never write persistent static prompts; always route through conditional triggers.
