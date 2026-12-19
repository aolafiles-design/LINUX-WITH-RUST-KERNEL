use slint::{ComponentHandle, ModelRc, SharedString, VecModel};
use std::env;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::process::Command;
use std::rc::Rc;

mod archive_ui {
    include!(concat!(env!("OUT_DIR"), "/main.rs"));
}

use archive_ui::ArchiveWindow;

#[derive(Debug, PartialEq, Eq)]
struct ArchiveEntry {
    path: String,
    size: u64,
}

fn safe_member_path(path: &str) -> bool {
    if path.is_empty() || path.starts_with('/') || path.starts_with('\\') {
        return false;
    }
    let normalized = path.replace('\\', "/");
    if normalized
        .split('/')
        .next()
        .is_some_and(|component| component.contains(':'))
    {
        return false;
    }
    Path::new(&normalized)
        .components()
        .all(|component| matches!(component, Component::Normal(_) | Component::CurDir))
}

fn parse_listing(listing: &str) -> Result<Vec<ArchiveEntry>, String> {
    let mut entries = Vec::new();
    for record in listing.split("\n\n") {
        let mut path = None;
        let mut size = None;
        let mut is_link = false;
        for line in record.lines() {
            if let Some(value) = line.strip_prefix("Path = ") {
                path = Some(value.to_owned());
            } else if let Some(value) = line.strip_prefix("Size = ") {
                size = Some(
                    value
                        .parse::<u64>()
                        .map_err(|error| format!("invalid archive entry size: {error}"))?,
                );
            } else if line.starts_with("Symbolic Link = ") || line.starts_with("Hard Link = ") {
                is_link = true;
            } else if let Some(attributes) = line.strip_prefix("Attributes = ") {
                is_link |= attributes
                    .split_whitespace()
                    .any(|attribute| attribute.starts_with('l'));
            }
        }
        if let (Some(path), Some(size)) = (path, size) {
            if is_link {
                return Err(format!(
                    "archive contains a link entry, which is not supported: {path}"
                ));
            }
            if !safe_member_path(&path) {
                return Err(format!("archive contains an unsafe path: {path}"));
            }
            entries.push(ArchiveEntry { path, size });
        }
    }
    if entries.is_empty() {
        return Err("archive contains no readable entries".to_owned());
    }
    Ok(entries)
}

fn list_archive(archive: &Path) -> Result<Vec<ArchiveEntry>, String> {
    let output = Command::new("7z")
        .arg("l")
        .arg("-slt")
        .arg(archive)
        .output()
        .map_err(|error| format!("cannot start 7z: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "7z could not read {}: {}",
            archive.display(),
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    let listing = String::from_utf8(output.stdout)
        .map_err(|error| format!("7z returned invalid UTF-8 output: {error}"))?;
    parse_listing(&listing)
}

fn default_output_directory(archive: &Path) -> PathBuf {
    let parent = archive.parent().unwrap_or_else(|| Path::new("."));
    let name = archive
        .file_stem()
        .filter(|stem| !stem.is_empty())
        .unwrap_or_else(|| archive.file_name().unwrap_or_default());
    parent.join(name)
}

fn extract_archive(archive: &Path, output_directory: &Path) -> Result<PathBuf, String> {
    if !output_directory.is_absolute() {
        return Err("extraction directory must be an absolute path".to_owned());
    }
    let archive = archive
        .canonicalize()
        .map_err(|error| format!("cannot resolve archive {}: {error}", archive.display()))?;
    list_archive(&archive)?;

    let parent = output_directory
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("/"))
        .canonicalize()
        .map_err(|error| {
            format!(
                "cannot resolve extraction parent for {}: {error}",
                output_directory.display()
            )
        })?;
    let name = output_directory
        .file_name()
        .filter(|name| *name != "." && *name != "..")
        .ok_or_else(|| "extraction path must name a new directory".to_owned())?;
    let output_directory = parent.join(name);
    fs::create_dir(&output_directory).map_err(|error| {
        format!(
            "cannot create new extraction directory {} (choose a path that does not exist): {error}",
            output_directory.display()
        )
    })?;

    let output_option = format!("-o{}", output_directory.display());
    let output = Command::new("7z")
        .arg("x")
        .arg("-y")
        .arg("-aos")
        .arg(output_option)
        .arg(&archive)
        .output()
        .map_err(|error| format!("cannot start 7z extraction: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "7z extraction failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(output_directory)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let arguments = env::args().skip(1).collect::<Vec<_>>();
    if arguments
        .first()
        .is_some_and(|argument| argument == "--help" || argument == "-h")
    {
        println!("Usage: flowork-archive [--list | --extract-to DIRECTORY] ARCHIVE");
        return Ok(());
    }
    if arguments
        .first()
        .is_some_and(|argument| argument == "--list")
    {
        if arguments.len() != 2 {
            return Err("Usage: flowork-archive --list ARCHIVE".into());
        }
        let archive = PathBuf::from(&arguments[1])
            .canonicalize()
            .map_err(|error| format!("cannot resolve archive path: {error}"))?;
        for entry in list_archive(&archive)? {
            println!("{}\t{}", entry.path, entry.size);
        }
        return Ok(());
    }
    if arguments
        .first()
        .is_some_and(|argument| argument == "--extract-to")
    {
        if arguments.len() != 3 {
            return Err("Usage: flowork-archive --extract-to DIRECTORY ARCHIVE".into());
        }
        let archive = PathBuf::from(&arguments[2])
            .canonicalize()
            .map_err(|error| format!("cannot resolve archive path: {error}"))?;
        let output_directory = PathBuf::from(&arguments[1]);
        let extracted_to = extract_archive(&archive, &output_directory)?;
        println!("Extracted safely to {}.", extracted_to.display());
        return Ok(());
    }
    if arguments.len() != 1 {
        return Err("Usage: flowork-archive [--list | --extract-to DIRECTORY] ARCHIVE".into());
    }
    let archive = PathBuf::from(&arguments[0])
        .canonicalize()
        .map_err(|error| format!("cannot resolve archive path: {error}"))?;
    let entries = list_archive(&archive)?;
    let output_directory = default_output_directory(&archive);
    let archive_name = archive.display().to_string();
    let rows = entries
        .iter()
        .map(|entry| format!("{}  ({} bytes)", entry.path, entry.size))
        .map(SharedString::from)
        .collect::<Vec<_>>();
    let status = format!(
        "{} entries. Extraction requires a new output directory.",
        entries.len()
    );

    let ui = ArchiveWindow::new()?;
    ui.set_archive_name(archive_name.into());
    ui.set_entries(ModelRc::from(Rc::new(VecModel::from(rows))));
    ui.set_status(status.into());
    ui.set_output_directory(output_directory.display().to_string().into());
    ui.set_can_extract(true);

    let ui_weak = ui.as_weak();
    ui.on_extract_requested(move || {
        let Some(ui) = ui_weak.upgrade() else {
            return;
        };
        let output_directory = PathBuf::from(ui.get_output_directory().to_string());
        match extract_archive(&archive, &output_directory) {
            Ok(extracted_to) => {
                ui.set_status(format!("Extracted safely to {}.", extracted_to.display()).into())
            }
            Err(error) => {
                eprintln!("flowork-archive: {error}");
                ui.set_status(error.into());
            }
        }
    });

    ui.run()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_paths_that_escape_the_extraction_directory() {
        for path in [
            "../outside",
            "folder/../../outside",
            "/absolute",
            "\\absolute",
            "C:\\outside",
        ] {
            assert!(!safe_member_path(path), "accepted unsafe path: {path}");
        }
    }

    #[test]
    fn accepts_normal_archive_paths() {
        assert!(safe_member_path("folder/readme.txt"));
        assert!(safe_member_path("./relative.txt"));
    }

    #[test]
    fn parses_7z_technical_listing_records() {
        let listing = "Path = sample.zip\nType = zip\nPhysical Size = 100\n\nPath = folder/file.txt\nSize = 12\nPacked Size = 8\n\nPath = image.png\nSize = 24\n";
        assert_eq!(
            parse_listing(listing).unwrap(),
            vec![
                ArchiveEntry {
                    path: "folder/file.txt".to_owned(),
                    size: 12
                },
                ArchiveEntry {
                    path: "image.png".to_owned(),
                    size: 24
                }
            ]
        );
    }

    #[test]
    fn rejects_unsafe_or_link_entries() {
        assert!(parse_listing("Path = ../escape\nSize = 12\n").is_err());
        assert!(parse_listing("Path = link\nSize = 12\nSymbolic Link = target\n").is_err());
    }
}
