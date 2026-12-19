use slint::{ComponentHandle, Timer, TimerMode};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::thread;
use std::time::Duration;

mod action_hud_ui {
    include!(concat!(env!("OUT_DIR"), "/main.rs"));
}

use action_hud_ui::ActionHudWindow;

const TRANSFORMER_BIN: &str = "/opt/floworkos/bin/flowork-transformer";
const SFX_COMPLETE: &str = "/usr/share/sounds/freedesktop/stereo/complete.oga";
const FLOWORK_FILES_BIN: &str = "/opt/floworkos/bin/flowork-files";

struct ActionMetadata {
    badge: String,
    title: String,
    icon: String,
    description: String,
}

fn action_metadata(action: &str) -> ActionMetadata {
    let (badge, title, icon, description) = match action {
        "split-stem" => (
            "🎵 AUDIO STUDIO",
            "PISAH VOKAL & MUSIK",
            "🎤",
            "Memisahkan vokal dan instrumen menjadi 2 berkas MP3 terpisah (vocal & instrumental) di folder yang sama.",
        ),
        "clean-ai" => (
            "🎵 AUDIO SANITIZER",
            "HAPUS FINGERPRINT AI",
            "🛡️",
            "Sanitasi bitexact audio: menghapus watermark frekuensi tinggi AI (>19.5kHz), SynthID artifacts, dan metadata AI generatif.",
        ),
        "mastering" => (
            "🎵 AUDIO MASTERING",
            "MASTERING BROADCAST (-14 LUFS)",
            "🎚️",
            "Normalisasi kenyaringan broadcast standar Spotify/YouTube (-14 LUFS, true peak -1.0dB, LRA 11).",
        ),
        "voice-boost" => (
            "🎵 VOICE STUDIO",
            "VOICE CLARITY & DE-NOISE",
            "🎙️",
            "Membersihkan desis latar belakang dan mempertajam vokal dialog/rekaman suara.",
        ),
        "to-mp3" => (
            "🎵 AUDIO TRANSCODER",
            "KONVERSI KE 320K MP3",
            "⚡",
            "Transcode audio bitexact ke format MP3 320kbps kualitas maksimal.",
        ),
        "midi-render" => (
            "🎹 MIDI SYNTHESIZER",
            "RENDER PARTITUR KE MP3",
            "🎹",
            "Render berkas partitur MIDI ke MP3 320kbps menggunakan FluidSynth Soundfont.",
        ),
        "remove-bg" => (
            "🖼️ IMAGE STUDIO",
            "HAPUS BACKGROUND (PNG Transparan)",
            "✂️",
            "Menghapus latar belakang objek utama secara lokal & offline menjadi format PNG transparan berkualitas tinggi.",
        ),
        "upscale" => (
            "🖼️ IMAGE STUDIO",
            "AI UPSCALE & ENHANCE (2x)",
            "🔍",
            "Meningkatkan resolusi gambar 200% dengan filter penajaman Lanczos tanpa artefak pecah.",
        ),
        "to-webp" => (
            "🖼️ IMAGE OPTIMIZER",
            "KONVERSI KE WEBP",
            "⚡",
            "Mengompresi gambar ke format WebP modern hemat ukuran hingga 70-80% untuk web.",
        ),
        "clean-exif" => (
            "🖼️ PRIVACY SHIELD",
            "SANITASI METADATA EXIF",
            "🛡️",
            "Menghapus semua metadata privasi: koordinat GPS lokasi, merk/serial kamera, dan riwayat pengambilan foto.",
        ),
        "shred" => (
            "💀 FORENSIC SHREDDER",
            "HAPUS TOTAL (Anti-Forensik)",
            "💀",
            "PERINGATAN: Berkas akan ditimpa data acak 3-pass DoD + 0x00 murni sebelum dihapus. Tidak dapat dipulihkan!",
        ),
        "clean-zip" => (
            "🗜️ ARCHIVE ENGINE",
            "KOMPRESI CLEAN ZIP",
            "🗜️",
            "Membuat arsip ZIP bersih tanpa file sampah OS (.DS_Store, Thumbs.db, cache).",
        ),
        "7z-ultra" => (
            "📦 ARCHIVE ENGINE",
            "KOMPRESI 7-ZIP ULTRA",
            "📦",
            "Kompresi LZMA2 rasio ultra maksimal.",
        ),
        "unpack" => (
            "📂 ARCHIVE ENGINE",
            "EKSTRAK BERKAS (UNPACK)",
            "📂",
            "Mengekstrak isi arsip ke folder tujuan.",
        ),
        _ => (
            "⚡ TRANSFORMER",
            "",
            "⚡",
            "",
        ),
    };

    let title = if title.is_empty() {
        action.to_uppercase()
    } else {
        title.to_owned()
    };
    let description = if description.is_empty() {
        format!("Menjalankan tindakan {action} pada berkas terpilih.")
    } else {
        description.to_owned()
    };
    ActionMetadata {
        badge: badge.to_owned(),
        title,
        icon: icon.to_owned(),
        description,
    }
}

fn format_size(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}

fn file_summary(paths: &[PathBuf]) -> (String, String) {
    if paths.len() == 1 {
        let path = &paths[0];
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or_else(|| path.to_str().unwrap_or("Selected file"));
        let details = match fs::metadata(path) {
            Ok(metadata) => format!(
                "Ukuran: {} • Folder: {}",
                format_size(metadata.len()),
                path.parent()
                    .and_then(Path::file_name)
                    .and_then(|name| name.to_str())
                    .unwrap_or("/")
            ),
            Err(error) => {
                eprintln!(
                    "Flowork Action HUD: cannot inspect {}: {error}",
                    path.display()
                );
                "Informasi berkas tidak tersedia".to_owned()
            }
        };
        (name.to_owned(), details)
    } else {
        (
            format!("{} Berkas Terpilih", paths.len()),
            "Semua berkas terpilih akan diproses".to_owned(),
        )
    }
}

enum ActionEvent {
    Complete(Result<String, String>),
}

fn start_transformer(action: String, paths: Vec<PathBuf>, sender: Sender<ActionEvent>) {
    let result = Command::new(TRANSFORMER_BIN)
        .arg(&action)
        .args(&paths)
        .output()
        .map_err(|error| format!("could not start transformer: {error}"))
        .and_then(|output| {
            if output.status.success() {
                Ok("✅ Selesai! Berkas berhasil ditransformasi.".to_owned())
            } else {
                let message = output
                    .stderr
                    .split(|byte| *byte == b'\n')
                    .rev()
                    .find(|line| !line.iter().all(u8::is_ascii_whitespace))
                    .or_else(|| {
                        output
                            .stdout
                            .split(|byte| *byte == b'\n')
                            .rev()
                            .find(|line| !line.iter().all(u8::is_ascii_whitespace))
                    })
                    .map(String::from_utf8_lossy)
                    .map(|line| line.trim().to_owned())
                    .filter(|line| !line.is_empty())
                    .unwrap_or_else(|| {
                        format!(
                            "Transformer exited with {}",
                            output
                                .status
                                .code()
                                .map(|code| code.to_string())
                                .unwrap_or_else(|| "signal termination".to_owned())
                        )
                    });
                Err(message)
            }
        });
    let _ = sender.send(ActionEvent::Complete(result));
}

fn finish_action(
    ui: &ActionHudWindow,
    receiver: &Receiver<ActionEvent>,
    timer: &Timer,
    auto_close_timer: &Timer,
) -> bool {
    match receiver.try_recv() {
        Ok(ActionEvent::Complete(Ok(message))) => {
            ui.set_status_message(message.into());
            ui.set_progress(100);
            ui.set_failed(false);
            ui.set_can_open(true);
            ui.set_processing(false);
            ui.set_finished(true);
            timer.stop();
            play_completion_sound();
            let weak_ui = ui.as_weak();
            auto_close_timer.start(TimerMode::SingleShot, Duration::from_secs(8), move || {
                if let Some(ui) = weak_ui.upgrade() {
                    if let Err(error) = ui.window().hide() {
                        eprintln!("Flowork Action HUD: could not auto-close: {error}");
                    }
                }
            });
            true
        }
        Ok(ActionEvent::Complete(Err(error))) => {
            ui.set_status_message(format!("❌ Gagal: {error}").into());
            ui.set_progress(100);
            ui.set_failed(true);
            ui.set_can_open(true);
            ui.set_processing(false);
            ui.set_finished(true);
            timer.stop();
            play_completion_sound();
            true
        }
        Err(TryRecvError::Empty) => false,
        Err(TryRecvError::Disconnected) => {
            ui.set_status_message("Worker transformasi berhenti tanpa hasil.".into());
            ui.set_failed(true);
            ui.set_can_open(true);
            ui.set_processing(false);
            ui.set_finished(true);
            timer.stop();
            true
        }
    }
}

fn play_completion_sound() {
    if !Path::new(SFX_COMPLETE).is_file() || !Path::new("/usr/bin/paplay").is_file() {
        return;
    }
    if let Err(error) = Command::new("/usr/bin/paplay")
        .arg(SFX_COMPLETE)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
    {
        eprintln!("Flowork Action HUD: cannot play completion sound: {error}");
    }
}

fn open_output(paths: &[PathBuf]) -> Result<(), String> {
    let Some(path) = paths.first() else {
        return Err("no output directory is available".to_owned());
    };
    let parent = if path.is_dir() {
        path.as_path()
    } else {
        path.parent()
            .ok_or_else(|| "no output directory is available".to_owned())?
    };
    Command::new(FLOWORK_FILES_BIN)
        .arg(parent)
        .spawn()
        .map(|_| ())
        .map_err(|error| format!("could not open output directory: {error}"))
}

fn run() -> Result<(), String> {
    let mut args = env::args().skip(1);
    let action = args
        .next()
        .ok_or_else(|| "Usage: flowork-action-hud <action> <path1> [path2...]".to_owned())?
        .to_lowercase();
    let raw_paths = args.collect::<Vec<_>>();
    if raw_paths.is_empty() {
        return Err("Usage: flowork-action-hud <action> <path1> [path2...]".to_owned());
    }

    let mut paths = Vec::with_capacity(raw_paths.len());
    for raw_path in raw_paths {
        match fs::canonicalize(&raw_path) {
            Ok(path) => paths.push(path),
            Err(error) => eprintln!(
                "Flowork Action HUD: skipping unavailable path {}: {error}",
                raw_path
            ),
        }
    }
    if paths.is_empty() {
        return Err("none of the selected paths are available".to_owned());
    }

    let metadata = action_metadata(&action);
    let (file_name, file_detail) = file_summary(&paths);
    let confirm_label = format!(
        "🚀  Proses {} (Enter)",
        metadata
            .title
            .split('(')
            .next()
            .unwrap_or(&metadata.title)
            .trim()
    );
    let ui = ActionHudWindow::new().map_err(|error| format!("create action HUD: {error}"))?;
    ui.set_action_badge(metadata.badge.into());
    ui.set_action_title(metadata.title.into());
    ui.set_action_icon(metadata.icon.into());
    ui.set_action_description(metadata.description.into());
    ui.set_confirm_label(confirm_label.into());
    ui.set_file_name(file_name.into());
    ui.set_file_detail(file_detail.into());

    let (sender, receiver) = mpsc::channel();
    let action_for_callback = action.clone();
    let paths_for_callback = paths.clone();
    let weak_ui = ui.as_weak();
    ui.on_confirm_requested(move || {
        let sender = sender.clone();
        let action = action_for_callback.clone();
        let paths = paths_for_callback.clone();
        if let Some(ui) = weak_ui.upgrade() {
            if ui.get_processing() || ui.get_finished() {
                return;
            }
            ui.set_processing(true);
            ui.set_status_message("Sedang memproses transformasi...".into());
            ui.set_progress(0);
            let worker_sender = sender.clone();
            if let Err(error) = thread::Builder::new()
                .name("flowork-action-transformer".to_owned())
                .spawn(move || start_transformer(action, paths, worker_sender))
            {
                ui.set_status_message(format!("❌ Gagal memulai transformer: {error}").into());
                ui.set_failed(true);
                ui.set_can_open(true);
                ui.set_processing(false);
                ui.set_finished(true);
            }
        }
    });

    let weak_ui = ui.as_weak();
    ui.on_cancel_requested(move || {
        if let Some(ui) = weak_ui.upgrade() {
            if let Err(error) = ui.window().hide() {
                eprintln!("Flowork Action HUD: could not close: {error}");
            }
        }
    });

    let weak_ui = ui.as_weak();
    let paths_for_open = paths.clone();
    ui.on_open_requested(move || {
        if let Some(ui) = weak_ui.upgrade() {
            if let Err(error) = open_output(&paths_for_open) {
                ui.set_status_message(format!("❌ {error}").into());
                ui.set_failed(true);
            } else if let Err(error) = ui.window().hide() {
                eprintln!("Flowork Action HUD: could not close: {error}");
            }
        }
    });

    let timer = std::rc::Rc::new(Timer::default());
    let auto_close_timer = std::rc::Rc::new(Timer::default());
    let timer_for_callback = std::rc::Rc::clone(&timer);
    let auto_close_for_callback = std::rc::Rc::clone(&auto_close_timer);
    let weak_ui = ui.as_weak();
    timer.start(TimerMode::Repeated, Duration::from_millis(100), move || {
        let Some(ui) = weak_ui.upgrade() else {
            timer_for_callback.stop();
            return;
        };
        if ui.get_processing() {
            let progress = (ui.get_progress() + 2) % 90;
            ui.set_progress(progress);
            finish_action(
                &ui,
                &receiver,
                &timer_for_callback,
                &auto_close_for_callback,
            );
        }
    });

    ui.run().map_err(|error| format!("run action HUD: {error}"))
}

fn main() {
    if let Err(error) = run() {
        eprintln!("flowork-action-hud: {error}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::{action_metadata, format_size};

    #[test]
    fn action_metadata_covers_transformer_actions_and_unknown_actions() {
        for action in [
            "split-stem",
            "clean-ai",
            "mastering",
            "voice-boost",
            "to-mp3",
            "midi-render",
            "remove-bg",
            "upscale",
            "to-webp",
            "clean-exif",
            "shred",
            "clean-zip",
            "7z-ultra",
            "unpack",
        ] {
            let metadata = action_metadata(action);
            assert!(!metadata.badge.is_empty(), "{action}");
            assert!(!metadata.title.is_empty(), "{action}");
            assert!(!metadata.icon.is_empty(), "{action}");
            assert!(!metadata.description.is_empty(), "{action}");
        }

        let fallback = action_metadata("custom-action");
        assert_eq!(fallback.title, "CUSTOM-ACTION");
        assert_eq!(
            fallback.description,
            "Menjalankan tindakan custom-action pada berkas terpilih."
        );
    }

    #[test]
    fn formats_file_sizes_in_bytes_and_binary_units() {
        assert_eq!(format_size(999), "999 B");
        assert_eq!(format_size(1536), "1.5 KB");
        assert_eq!(format_size(1_572_864), "1.5 MB");
    }
}
