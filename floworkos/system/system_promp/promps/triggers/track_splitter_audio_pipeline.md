# AUTO MUSIC TRACK SPLITTER INVARIANTS

## 1. Context & Activation Scope
Active when executing audio compilation splitting, playlist slicing, silence gap detection, or Popamp playlist generation.

## 2. Mandatory Behavioral Invariants
- **Engine Isolation (Outside Apps)**: The Track Splitter engine resides strictly in `/opt/floworkos/engine/track_splitter/` and its CLI runner in `/opt/floworkos/bin/flowork-track-split`. It is strictly forbidden inside `/opt/floworkos/apps/`.
- **Heavy Asset Boundary**: Any heavy models or Python venvs required for audio processing must live inside `/opt/floworkos/runtime/` (`models/` or `venvs/`), never in git.
- **Acoustic Silence Detection**: Use native FFmpeg `silencedetect` with lossless stream-copy (`-c copy`) for high-speed splitting.
- **Duration Guard (Anti-False-Split)**: Enforce a minimum segment threshold (default 45s). Shorter silence intervals must be automatically merged into the surrounding track to prevent intra-song breakdown truncation.
- **Deterministic Output & M3U**: Save all split tracks into `$HOME/Music/Splits/<Album_Name>/` alongside an auto-generated `<Album_Name>.m3u` playlist compatible with Popamp.

## 3. Strict Prohibitions
- Never re-encode audio lossily when lossless stream-copy is achievable.
- Never hardcode user home paths; dynamically resolve `$HOME/Music`.
