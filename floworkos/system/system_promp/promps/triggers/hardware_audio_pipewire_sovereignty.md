# HARDWARE AUDIO & PIPEWIRE RESTORATION INVARIANTS

### 1. Context & Scope
Applies when diagnosing missing audio, silent soundcards, mute hardware, YouTube playback without sound, or PipeWire/ALSA failures across Flowork OS live environments and bare-metal PC installations.

### 2. Mandatory Behavioral Invariants
- **Hardware Device Inspection**: Run `aplay -l` and `pactl list sinks short`. If ALSA physical cards exist but are absent in PipeWire sinks, check `fuser -v /dev/snd/*` immediately for rogue locks.
- **Rogue Lock Elimination**: Always mask `fluidsynth.service`, `pulseaudio.service`, and `pulseaudio.socket` globally via symlinks to `/dev/null` in `/etc/systemd/user/`. FluidSynth grabs ALSA PCM exclusively and starves PipeWire.
- **Modern DSP Firmware**: Ensure `firmware-sof-signed` and `alsa-ucm-conf` are installed so modern Intel Core (8th-14th gen) and AMD audio controllers probe correctly.
- **Default Sink & Hardware Unmute**: Always verify ALSA channels (`Master`, `Headphone`, `Speaker`, `PCM`, `Front`) are unmuted with `amixer` and run `flowork-audio-init` on login via `/etc/skel/.config/autostart/`.
- **Prefer Analog Over Silent Monitors**: If default sink defaults to an HDMI monitor without speakers, re-route default sink to `analog-stereo`.

### 3. Strict Prohibitions
- NEVER run standalone PulseAudio alongside PipeWire-Pulse; dual socket listeners crash user audio.
- NEVER allow raw ALSA MIDI daemons (like FluidSynth) to autostart with raw PCM output.
