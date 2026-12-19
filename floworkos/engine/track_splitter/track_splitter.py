#!/usr/bin/env python3
"""
Flowork OS — Sovereign Auto Music Track Splitter Engine (Node 08)
Lossless, acoustic silence gap detection & duration-guarded compilation splitter.
Takes long audio mixes/playlists (e.g., 1-hour MP3/WAV/FLAC) and splits them into
individual song tracks losslessly using native FFmpeg stream-copy.
Outputs neatly into $HOME/Music/Splits/<Album_Name>/ with an auto-generated .m3u
playlist ready for immediate playback in Popamp.
"""

import argparse
import json
import os
import re
import shutil
import subprocess
import sys
from typing import Callable, Dict, List, Optional, Tuple


SUPPORTED_AUDIO_EXTS = {
    ".mp3", ".wav", ".flac", ".m4a", ".aac", ".ogg", ".opus", ".wma", ".aiff"
}


def get_music_dir() -> str:
    """
    Dynamically resolve the active user's Music directory without hardcoded paths.
    """
    home = os.path.expanduser("~")
    user_dirs_file = os.path.join(home, ".config", "user-dirs.dirs")
    if os.path.isfile(user_dirs_file):
        try:
            with open(user_dirs_file, "r", encoding="utf-8", errors="ignore") as f:
                for line in f:
                    line = line.strip()
                    if line.startswith("XDG_MUSIC_DIR="):
                        raw = line.split("=", 1)[1].strip().strip('"').strip("'")
                        resolved = os.path.expandvars(raw)
                        if os.path.isdir(resolved):
                            return resolved
        except Exception:
            pass

    fallback = os.path.join(home, "Music")
    os.makedirs(fallback, exist_ok=True)
    return fallback


def open_output_dir(target_dir: str):
    """Open folder in native file manager."""
    if not os.path.isdir(target_dir):
        return
    try:
        subprocess.Popen(
            ["flowork-files", target_dir],
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
            start_new_session=True,
        )
    except Exception:
        try:
            subprocess.Popen(
                ["xdg-open", target_dir],
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
                start_new_session=True,
            )
        except Exception:
            pass


def probe_audio_duration(file_path: str) -> float:
    """Probe exact duration in seconds using ffprobe."""
    cmd = [
        "ffprobe",
        "-v", "error",
        "-show_entries", "format=duration",
        "-of", "default=noprint_wrappers=1:nokey=1",
        file_path,
    ]
    try:
        res = subprocess.run(cmd, capture_output=True, text=True, check=True)
        return float(res.stdout.strip())
    except Exception as exc:
        raise RuntimeError(f"Gagal mendeteksi durasi audio via ffprobe: {exc}")


def detect_silence_gaps(
    file_path: str,
    noise_threshold_db: str = "-32dB",
    min_silence_duration: float = 1.2,
    on_progress: Optional[Callable[[float, str], None]] = None,
) -> List[Tuple[float, float]]:
    """
    Scan audio for silence gaps using FFmpeg silencedetect filter.
    Returns list of (silence_start, silence_end).
    """
    if on_progress:
        on_progress(0.08, "SCANNING AUDIO GAPS")

    cmd = [
        "ffmpeg",
        "-nostats",
        "-i", file_path,
        "-af", f"silencedetect=noise={noise_threshold_db}:d={min_silence_duration}",
        "-f", "null",
        "-",
    ]

    proc = subprocess.Popen(
        cmd,
        stderr=subprocess.PIPE,
        stdout=subprocess.DEVNULL,
        text=True,
        errors="replace",
    )

    gaps = []
    current_start = None

    re_start = re.compile(r"silence_start:\s*([0-9.]+)")
    re_end = re.compile(r"silence_end:\s*([0-9.]+)")

    for line in proc.stderr:
        m_start = re_start.search(line)
        if m_start:
            current_start = float(m_start.group(1))

        m_end = re_end.search(line)
        if m_end:
            end_time = float(m_end.group(1))
            if current_start is not None:
                gaps.append((current_start, end_time))
                current_start = None

    proc.wait()
    return gaps


def calculate_track_intervals(
    total_duration: float,
    silence_gaps: List[Tuple[float, float]],
    min_track_duration: float = 45.0,
) -> List[Tuple[float, float]]:
    """
    Convert silence gaps to track [start, end] intervals.
    Enforces min_track_duration guard: intra-song breaks shorter than min_track_duration
    are merged back into the current track to prevent false splitting.
    """
    if not silence_gaps:
        # No gaps found, entire file is 1 track
        return [(0.0, total_duration)]

    # Compute raw cut points at midpoint of silence
    cut_points = []
    for g_start, g_end in silence_gaps:
        # Ignore leading silence at the very start (< 5 sec)
        if g_end < 5.0:
            continue
        # Ignore trailing silence at the very end
        if g_start > total_duration - 5.0:
            continue
        midpoint = (g_start + g_end) / 2.0
        cut_points.append(midpoint)

    if not cut_points:
        return [(0.0, total_duration)]

    raw_intervals = []
    prev = 0.0
    for cp in cut_points:
        raw_intervals.append((prev, cp))
        prev = cp
    raw_intervals.append((prev, total_duration))

    # Apply Duration Guard (Filter & Merge segments < min_track_duration)
    guarded_intervals = []
    for start, end in raw_intervals:
        dur = end - start
        if dur < min_track_duration and guarded_intervals:
            # Merge with previous track
            p_start, _ = guarded_intervals.pop()
            guarded_intervals.append((p_start, end))
        else:
            guarded_intervals.append((start, end))

    # If the last segment is too short, merge with previous
    if len(guarded_intervals) > 1:
        last_start, last_end = guarded_intervals[-1]
        if (last_end - last_start) < min_track_duration:
            guarded_intervals.pop()
            p_start, _ = guarded_intervals.pop()
            guarded_intervals.append((p_start, last_end))

    return guarded_intervals


def split_tracks_by_silence(
    audio_path: str,
    output_dir: Optional[str] = None,
    noise_threshold_db: str = "-32dB",
    min_silence_duration: float = 1.2,
    min_track_duration: float = 45.0,
    on_progress: Optional[Callable[[float, str], None]] = None,
) -> Dict:
    """
    Main Sovereign Auto Track Splitter routine.
    Splits long audio compilation into tracks losslessly.
    """
    if not os.path.isfile(audio_path):
        raise FileNotFoundError(f"Audio file not found: {audio_path}")

    ext = os.path.splitext(audio_path)[1].lower()
    if ext not in SUPPORTED_AUDIO_EXTS:
        raise ValueError(f"Format audio tidak didukung: {ext}")

    base_name = os.path.splitext(os.path.basename(audio_path))[0]
    # Clean base name for directory
    clean_album_name = re.sub(r"[^\w\s-]", "", base_name).strip().replace(" ", "_")
    if not clean_album_name:
        clean_album_name = "Playlist_Split"

    if on_progress:
        on_progress(0.02, "PROBING DURATION")

    total_duration = probe_audio_duration(audio_path)
    if total_duration <= 0.0:
        raise RuntimeError("Durasi audio tidak valid atau 0 detik.")

    # Resolve output directory
    music_dir = get_music_dir()
    target_output_dir = output_dir or os.path.join(music_dir, "Splits", clean_album_name)
    os.makedirs(target_output_dir, exist_ok=True)

    # 1. Detect Silence Gaps
    if on_progress:
        on_progress(0.10, "DETECTING SILENCE")
    gaps = detect_silence_gaps(
        audio_path,
        noise_threshold_db=noise_threshold_db,
        min_silence_duration=min_silence_duration,
        on_progress=on_progress,
    )

    # 2. Compute Guarded Track Intervals
    if on_progress:
        on_progress(0.35, "COMPUTING TRACKS")
    intervals = calculate_track_intervals(
        total_duration=total_duration,
        silence_gaps=gaps,
        min_track_duration=min_track_duration,
    )

    total_tracks = len(intervals)
    generated_tracks = []
    m3u_entries = []

    # 3. Split Tracks Losslessly via FFmpeg
    for i, (t_start, t_end) in enumerate(intervals, start=1):
        progress_frac = 0.40 + (0.55 * (i / total_tracks))
        stage_desc = f"SPLITTING {i}/{total_tracks}"
        if on_progress:
            on_progress(progress_frac, stage_desc)

        track_filename = f"Track_{i:02d}_{clean_album_name}{ext}"
        track_dest = os.path.join(target_output_dir, track_filename)

        # Lossless fast cut using -c copy
        cut_cmd = [
            "ffmpeg",
            "-y",
            "-ss", f"{t_start:.3f}",
            "-to", f"{t_end:.3f}",
            "-i", audio_path,
            "-c", "copy",
            "-avoid_negative_ts", "make_zero",
            track_dest,
        ]

        res = subprocess.run(cut_cmd, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE)
        if res.returncode != 0 or not os.path.isfile(track_dest) or os.path.getsize(track_dest) < 1024:
            # Fallback to high-quality re-encode if stream copy fails on codec boundaries
            reencode_cmd = [
                "ffmpeg",
                "-y",
                "-ss", f"{t_start:.3f}",
                "-to", f"{t_end:.3f}",
                "-i", audio_path,
                "-q:a", "0",
                track_dest,
            ]
            subprocess.run(reencode_cmd, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, check=True)

        generated_tracks.append(track_dest)
        m3u_entries.append(track_filename)

    # 4. Generate M3U Playlist file for Popamp
    if on_progress:
        on_progress(0.98, "GENERATING PLAYLIST")
    m3u_path = os.path.join(target_output_dir, f"{clean_album_name}.m3u")
    with open(m3u_path, "w", encoding="utf-8") as f:
        f.write("#EXTM3U\n")
        f.write(f"#PLAYLIST:{clean_album_name}\n")
        for entry in m3u_entries:
            f.write(f"{entry}\n")

    if on_progress:
        on_progress(1.0, f"{total_tracks} TRACKS READY")

    return {
        "success": True,
        "total_tracks": total_tracks,
        "total_duration": total_duration,
        "output_dir": target_output_dir,
        "tracks": generated_tracks,
        "m3u_path": m3u_path,
        "album_name": clean_album_name,
    }


def main():
    parser = argparse.ArgumentParser(
        description="Flowork OS — Sovereign Auto Music Track Splitter Engine"
    )
    parser.add_argument("audio_path", help="Path ke file kompilasi / playlist audio")
    parser.add_argument("-o", "--output", help="Direktori output hasil split (opsional)")
    parser.add_argument("--noise", default="-32dB", help="Ambang batas hening dB (default: -32dB)")
    parser.add_argument("--silence-len", type=float, default=1.2, help="Durasi jeda hening minimal dalam detik (default: 1.2s)")
    parser.add_argument("--min-track-len", type=float, default=45.0, help="Durasi minimal per lagu dalam detik untuk anti-false-split (default: 45s)")
    parser.add_argument("--open", action="store_true", help="Buka folder output setelah selesai")

    args = parser.parse_args()

    def _cli_progress(fraction: float, stage: str):
        pct = int(fraction * 100)
        bar = "█" * (pct // 5) + "░" * (20 - (pct // 5))
        sys.stdout.write(f"\r⚡ [{bar}] {pct:3d}% | {stage} ")
        sys.stdout.flush()

    print("==================================================================")
    print("👑 FLOWORK OS — SOVEREIGN AUTO MUSIC TRACK SPLITTER")
    print(f"File Target: {args.audio_path}")
    print("==================================================================")

    try:
        res = split_tracks_by_silence(
            audio_path=args.audio_path,
            output_dir=args.output,
            noise_threshold_db=args.noise,
            min_silence_duration=args.silence_len,
            min_track_duration=args.min_track_len,
            on_progress=_cli_progress,
        )
        print("\n\n✓ PROSES SPLIT BERHASIL 100%!")
        print(f"  • Total Lagu Dihasilkan : {res['total_tracks']} track")
        print(f"  • Direktori Output     : {res['output_dir']}")
        print(f"  • M3U Playlist File    : {res['m3u_path']}")
        print("  • Siap Diputar di      : Popamp (Right Cyber Wing)")

        if args.open:
            open_output_dir(res["output_dir"])

        return 0
    except Exception as exc:
        print(f"\n❌ Error: {exc}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
