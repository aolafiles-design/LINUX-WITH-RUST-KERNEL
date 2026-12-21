use serde_json::Value;
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};
use std::env;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{SystemTime, UNIX_EPOCH};

mod chrome_backup_ui {
    include!(concat!(env!("OUT_DIR"), "/main.rs"));
}

use chrome_backup_ui::ChromeBackupWindow;

const MAX_BOOKMARKS_FILE_BYTES: u64 = 32 * 1024 * 1024;
const MAX_BOOKMARK_NODES: usize = 100_000;
const MAX_BOOKMARK_DEPTH: usize = 128;

#[derive(Clone, Debug, PartialEq, Eq)]
struct ChromeProfile {
    directory: String,
    path: PathBuf,
}

#[derive(Debug, serde::Serialize)]
struct ProfileManifest {
    profile_directory: String,
    html_file: Option<String>,
    exported_bookmarks: usize,
    skipped_unsafe_urls: usize,
}

#[derive(Debug, serde::Serialize)]
struct BackupManifest {
    format_version: u32,
    created_unix_seconds: u64,
    contents: String,
    profiles: Vec<ProfileManifest>,
}

#[derive(Debug, Default, PartialEq, Eq)]
struct HtmlStats {
    exported_bookmarks: usize,
    skipped_unsafe_urls: usize,
}

fn chrome_user_data_dir() -> Result<PathBuf, String> {
    let home = env::var_os("HOME").ok_or_else(|| "HOME is not set".to_owned())?;
    Ok(PathBuf::from(home).join(".config/google-chrome"))
}

fn valid_profile_directory(name: &str) -> bool {
    name == "Default"
        || name.strip_prefix("Profile ").is_some_and(|number| {
            !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit())
        })
}

fn discover_profiles(chrome_root: &Path) -> Result<Vec<ChromeProfile>, String> {
    let root = chrome_root
        .canonicalize()
        .map_err(|error| format!("cannot access Chrome profile directory: {error}"))?;
    let entries =
        fs::read_dir(&root).map_err(|error| format!("cannot list Chrome profiles: {error}"))?;
    let mut profiles = Vec::new();

    for entry in entries {
        let entry =
            entry.map_err(|error| format!("cannot read profile directory entry: {error}"))?;
        let file_type = entry
            .file_type()
            .map_err(|error| format!("cannot inspect Chrome profile entry: {error}"))?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if file_type.is_dir() && valid_profile_directory(&name) {
            profiles.push(ChromeProfile {
                directory: name,
                path: entry.path(),
            });
        }
    }

    profiles.sort_by(|left, right| {
        if left.directory == "Default" {
            return std::cmp::Ordering::Less;
        }
        if right.directory == "Default" {
            return std::cmp::Ordering::Greater;
        }
        let left_number = left.directory.strip_prefix("Profile ").unwrap_or("");
        let right_number = right.directory.strip_prefix("Profile ").unwrap_or("");
        left_number
            .parse::<u64>()
            .unwrap_or(u64::MAX)
            .cmp(&right_number.parse::<u64>().unwrap_or(u64::MAX))
            .then_with(|| left.directory.cmp(&right.directory))
    });
    Ok(profiles)
}

fn escape_html(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for character in value.chars() {
        match character {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&#39;"),
            control if control.is_control() => {
                escaped.push_str(&format!("&#x{:X};", control as u32));
            }
            other => escaped.push(other),
        }
    }
    escaped
}

fn safe_bookmark_url(value: &str) -> bool {
    if value
        .chars()
        .any(|character| character.is_whitespace() || character.is_control())
    {
        return false;
    }
    let Some((scheme, remainder)) = value.split_once("://") else {
        return false;
    };
    matches!(
        scheme.to_ascii_lowercase().as_str(),
        "http" | "https" | "ftp"
    ) && !remainder.is_empty()
        && !remainder.starts_with('/')
}

fn render_bookmark_node(
    node: &Value,
    output: &mut String,
    stats: &mut HtmlStats,
    depth: usize,
    visited: &mut usize,
) -> Result<(), String> {
    if depth > MAX_BOOKMARK_DEPTH {
        return Err("bookmark folders exceed the supported nesting limit".to_owned());
    }
    *visited += 1;
    if *visited > MAX_BOOKMARK_NODES {
        return Err("profile contains too many bookmark entries".to_owned());
    }

    let name = node.get("name").and_then(Value::as_str).unwrap_or_default();
    match node.get("type").and_then(Value::as_str) {
        Some("folder") => {
            output.push_str("<DT><H3>");
            output.push_str(&escape_html(name));
            output.push_str("</H3>\n<DL><p>\n");
            if let Some(children) = node.get("children").and_then(Value::as_array) {
                for child in children {
                    render_bookmark_node(child, output, stats, depth + 1, visited)?;
                }
            }
            output.push_str("</DL><p>\n");
        }
        Some("url") => {
            let url = node.get("url").and_then(Value::as_str).unwrap_or_default();
            if safe_bookmark_url(url) {
                output.push_str("<DT><A HREF=\"");
                output.push_str(&escape_html(url));
                output.push_str("\">");
                output.push_str(&escape_html(name));
                output.push_str("</A>\n");
                stats.exported_bookmarks += 1;
            } else {
                stats.skipped_unsafe_urls += 1;
            }
        }
        _ => {}
    }
    Ok(())
}

fn bookmarks_to_html(data: &[u8]) -> Result<(String, HtmlStats), String> {
    let parsed: Value = serde_json::from_slice(data)
        .map_err(|error| format!("invalid Chrome bookmarks JSON: {error}"))?;
    let roots = parsed
        .get("roots")
        .and_then(Value::as_object)
        .ok_or_else(|| "Chrome bookmarks file has no roots object".to_owned())?;
    let mut html = String::from(
        "<!DOCTYPE NETSCAPE-Bookmark-file-1>\n<META HTTP-EQUIV=\"Content-Type\" CONTENT=\"text/html; charset=UTF-8\">\n<TITLE>Bookmarks</TITLE>\n<H1>Bookmarks</H1>\n<DL><p>\n",
    );
    let mut stats = HtmlStats::default();
    let mut visited = 0;
    for root_name in ["bookmark_bar", "other", "synced", "mobile"] {
        if let Some(root) = roots.get(root_name) {
            render_bookmark_node(root, &mut html, &mut stats, 0, &mut visited)?;
        }
    }
    html.push_str("</DL><p>\n");
    Ok((html, stats))
}

fn set_private_permissions(path: &Path, directory: bool) -> Result<(), String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = if directory { 0o700 } else { 0o600 };
        fs::set_permissions(path, fs::Permissions::from_mode(mode)).map_err(|error| {
            format!(
                "cannot restrict permissions for {}: {error}",
                path.display()
            )
        })?;
    }
    #[cfg(not(unix))]
    {
        let _ = (path, directory);
    }
    Ok(())
}

fn write_private_file(path: &Path, contents: &[u8]) -> Result<(), String> {
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|error| format!("cannot create {}: {error}", path.display()))?;
    set_private_permissions(path, false)?;
    file.write_all(contents)
        .map_err(|error| format!("cannot write {}: {error}", path.display()))?;
    file.sync_all()
        .map_err(|error| format!("cannot flush {}: {error}", path.display()))
}

struct BackupDirectory {
    path: PathBuf,
    committed: bool,
}

impl Drop for BackupDirectory {
    fn drop(&mut self) {
        if !self.committed {
            let _ = fs::remove_dir_all(&self.path);
        }
    }
}

fn backup_all_profiles(chrome_root: &Path, destination: &Path) -> Result<PathBuf, String> {
    let chrome_root = chrome_root
        .canonicalize()
        .map_err(|error| format!("cannot resolve Chrome profile directory: {error}"))?;
    let destination = destination
        .canonicalize()
        .map_err(|error| format!("destination must be an existing directory: {error}"))?;
    if !destination.is_dir() {
        return Err("destination must be an existing directory".to_owned());
    }
    if destination.starts_with(&chrome_root) {
        return Err("choose a backup destination outside the Chrome profile directory".to_owned());
    }

    let profiles = discover_profiles(&chrome_root)?;
    if profiles.is_empty() {
        return Err("no Chrome profiles were found".to_owned());
    }

    let created_unix_seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| format!("system clock is before UNIX epoch: {error}"))?
        .as_secs();
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| format!("system clock is before UNIX epoch: {error}"))?
        .as_nanos();
    let backup_name =
        format!("Flowork-Chrome-Bookmarks-Backup-{created_unix_seconds}-{nonce:032x}");
    let final_path = destination.join(&backup_name);
    fs::create_dir(&final_path).map_err(|error| {
        format!(
            "cannot create new backup directory {} without overwriting existing data: {error}",
            final_path.display()
        )
    })?;
    let mut backup_directory = BackupDirectory {
        path: final_path.clone(),
        committed: false,
    };
    set_private_permissions(&final_path, true)?;

    let profiles_output = final_path.join("profiles");
    fs::create_dir(&profiles_output)
        .map_err(|error| format!("cannot create profiles directory: {error}"))?;
    set_private_permissions(&profiles_output, true)?;

    let mut manifest_profiles = Vec::with_capacity(profiles.len());
    for profile in profiles {
        let bookmarks_path = profile.path.join("Bookmarks");
        let metadata = match fs::symlink_metadata(&bookmarks_path) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                manifest_profiles.push(ProfileManifest {
                    profile_directory: profile.directory,
                    html_file: None,
                    exported_bookmarks: 0,
                    skipped_unsafe_urls: 0,
                });
                continue;
            }
            Err(error) => {
                return Err(format!("cannot inspect profile bookmarks: {error}"));
            }
        };
        if !metadata.file_type().is_file() {
            return Err(format!(
                "profile {} has a non-regular Bookmarks file",
                profile.directory
            ));
        }
        if metadata.len() > MAX_BOOKMARKS_FILE_BYTES {
            return Err(format!(
                "profile {} bookmarks exceed the supported size limit",
                profile.directory
            ));
        }
        let data = fs::read(&bookmarks_path).map_err(|error| {
            format!(
                "cannot read profile {} bookmarks: {error}",
                profile.directory
            )
        })?;
        let (html, stats) = bookmarks_to_html(&data)
            .map_err(|error| format!("cannot export profile {}: {error}", profile.directory))?;

        let profile_output = profiles_output.join(&profile.directory);
        fs::create_dir(&profile_output)
            .map_err(|error| format!("cannot create profile backup folder: {error}"))?;
        set_private_permissions(&profile_output, true)?;
        write_private_file(&profile_output.join("bookmarks.html"), html.as_bytes())?;
        manifest_profiles.push(ProfileManifest {
            profile_directory: profile.directory,
            html_file: Some(format!(
                "profiles/{}/bookmarks.html",
                profile_output
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
            )),
            exported_bookmarks: stats.exported_bookmarks,
            skipped_unsafe_urls: stats.skipped_unsafe_urls,
        });
    }

    let manifest = BackupManifest {
        format_version: 1,
        created_unix_seconds,
        contents: "Chrome bookmark HTML only; no passwords or login sessions".to_owned(),
        profiles: manifest_profiles,
    };
    let manifest_bytes = serde_json::to_vec_pretty(&manifest)
        .map_err(|error| format!("cannot encode backup manifest: {error}"))?;
    write_private_file(&final_path.join("manifest.json"), &manifest_bytes)?;
    backup_directory.committed = true;
    Ok(final_path)
}

fn run_cli(arguments: &[String]) -> Result<bool, String> {
    let chrome_root = chrome_user_data_dir()?;
    match arguments {
        [command] if command == "--list" => {
            let profiles = discover_profiles(&chrome_root)?;
            if profiles.is_empty() {
                println!("No Chrome profiles found.");
            } else {
                for profile in profiles {
                    println!("{}", profile.directory);
                }
            }
            Ok(true)
        }
        [command, destination] if command == "--backup-to" => {
            let path = backup_all_profiles(&chrome_root, Path::new(destination))?;
            println!("Bookmarks backed up to {}.", path.display());
            Ok(true)
        }
        [command] if command == "--help" || command == "-h" => {
            println!(
                "Usage: flowork-chrome-backup [--list | --backup-to EXISTING_DIRECTORY]\n\
                 The graphical app starts when no command is supplied.\n\
                 Backups contain bookmarks only, never passwords or login sessions."
            );
            Ok(true)
        }
        [] => Ok(false),
        _ => {
            Err("Usage: flowork-chrome-backup [--list | --backup-to EXISTING_DIRECTORY]".to_owned())
        }
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let arguments = env::args().skip(1).collect::<Vec<_>>();
    if run_cli(&arguments)? {
        return Ok(());
    }

    let chrome_root = chrome_user_data_dir()?;
    let (profiles, initial_status) = match discover_profiles(&chrome_root) {
        Ok(profiles) if profiles.is_empty() => (
            profiles,
            "No Chrome profiles found. The app checks ~/.config/google-chrome.".to_owned(),
        ),
        Ok(profiles) => (
            profiles,
            "Choose an existing folder on another drive. All detected profiles are included."
                .to_owned(),
        ),
        Err(error) => (
            Vec::new(),
            format!("Cannot detect Chrome profiles: {error}"),
        ),
    };
    let profile_names = profiles
        .iter()
        .map(|profile| SharedString::from(profile.directory.as_str()))
        .collect::<Vec<_>>();
    let window = ChromeBackupWindow::new()?;
    window.set_profiles(ModelRc::new(Rc::new(VecModel::from(profile_names))));
    window.set_destination(SharedString::new());
    window.set_busy(false);
    window.set_can_backup(!profiles.is_empty());
    window.set_status(SharedString::from(initial_status));

    let weak_window = window.as_weak();
    let chrome_root_for_backup = chrome_root.clone();
    window.on_backup_requested(move || {
        let Some(window) = weak_window.upgrade() else {
            return;
        };
        let destination = window.get_destination().to_string();
        if destination.trim().is_empty() {
            window.set_status(SharedString::from(
                "Enter the mounted external-drive destination first.",
            ));
            return;
        }
        let destination = PathBuf::from(destination.trim());
        let chrome_root = chrome_root_for_backup.clone();
        let weak_window = window.as_weak();
        window.set_busy(true);
        window.set_can_backup(false);
        window.set_status(SharedString::from("Creating a bookmarks-only backup..."));
        std::thread::spawn(move || {
            let result = backup_all_profiles(&chrome_root, &destination);
            if let Err(error) = slint::invoke_from_event_loop(move || {
                if let Some(window) = weak_window.upgrade() {
                    window.set_busy(false);
                    window.set_can_backup(true);
                    window.set_status(match result {
                        Ok(path) => SharedString::from(format!(
                            "Backup complete: {}. Import each profile's bookmarks.html in Chrome.",
                            path.display()
                        )),
                        Err(error) => SharedString::from(format!("Backup failed: {error}")),
                    });
                }
            }) {
                eprintln!("Could not report backup result to the UI: {error}");
            }
        });
    });

    window.run()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TestDirectory(PathBuf);

    impl TestDirectory {
        fn new(label: &str) -> Self {
            let path = env::temp_dir().join(format!(
                "flowork-chrome-backup-test-{label}-{}-{}",
                std::process::id(),
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TestDirectory {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn sample_bookmarks() -> Vec<u8> {
        br#"{
          "roots": {
            "bookmark_bar": {
              "type": "folder",
              "name": "Bookmarks bar",
              "children": [
                {"type": "url", "name": "Docs & <Tools>", "url": "https://example.test/a?x=1&y=2"},
                {"type": "url", "name": "Unsafe", "url": "javascript:alert(1)"},
                {"type": "folder", "name": "Nested", "children": [
                  {"type": "url", "name": "Rust", "url": "https://www.rust-lang.org/"}
                ]}
              ]
            },
            "other": {"type": "folder", "name": "Other bookmarks", "children": []}
          }
        }"#
        .to_vec()
    }

    #[test]
    fn discovers_only_supported_profile_directories_in_stable_order() {
        let root = TestDirectory::new("discovery");
        fs::create_dir(root.path().join("Profile 12")).unwrap();
        fs::create_dir(root.path().join("Profile 2")).unwrap();
        fs::create_dir(root.path().join("Default")).unwrap();
        fs::create_dir(root.path().join("Guest Profile")).unwrap();
        fs::write(root.path().join("Profile 1"), b"not a directory").unwrap();

        let profiles = discover_profiles(root.path()).unwrap();
        let names = profiles
            .into_iter()
            .map(|profile| profile.directory)
            .collect::<Vec<_>>();
        assert_eq!(names, ["Default", "Profile 2", "Profile 12"]);
    }

    #[test]
    fn exports_safe_links_and_escapes_html_while_skipping_unsafe_schemes() {
        let (html, stats) = bookmarks_to_html(&sample_bookmarks()).unwrap();
        assert!(html.contains("Docs &amp; &lt;Tools&gt;"));
        assert!(html.contains("https://example.test/a?x=1&amp;y=2"));
        assert!(html.contains("Rust"));
        assert!(!html.contains("javascript:"));
        assert_eq!(
            stats,
            HtmlStats {
                exported_bookmarks: 2,
                skipped_unsafe_urls: 1
            }
        );
    }

    #[test]
    fn backs_up_profiles_to_new_restricted_bookmarks_only_directory() {
        let chrome_root = TestDirectory::new("chrome");
        let destination = TestDirectory::new("destination");
        let default_profile = chrome_root.path().join("Default");
        let second_profile = chrome_root.path().join("Profile 2");
        fs::create_dir(&default_profile).unwrap();
        fs::create_dir(&second_profile).unwrap();
        fs::write(default_profile.join("Bookmarks"), sample_bookmarks()).unwrap();

        let backup = backup_all_profiles(chrome_root.path(), destination.path()).unwrap();
        let html_path = backup.join("profiles/Default/bookmarks.html");
        let html = fs::read_to_string(&html_path).unwrap();
        assert!(html.contains("https://example.test"));
        assert!(!backup.join("profiles/Profile 2").exists());
        let manifest: Value =
            serde_json::from_slice(&fs::read(backup.join("manifest.json")).unwrap()).unwrap();
        assert_eq!(manifest["profiles"].as_array().unwrap().len(), 2);
        assert_eq!(
            manifest["profiles"][0]["profile_directory"].as_str(),
            Some("Default")
        );
        assert_eq!(
            manifest["profiles"][0]["html_file"].as_str(),
            Some("profiles/Default/bookmarks.html")
        );
        assert!(manifest["contents"]
            .as_str()
            .unwrap()
            .contains("no passwords"));

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                fs::metadata(&backup).unwrap().permissions().mode() & 0o777,
                0o700
            );
            assert_eq!(
                fs::metadata(&html_path).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
    }

    #[test]
    fn refuses_backup_destination_inside_chrome_data() {
        let chrome_root = TestDirectory::new("nested-chrome");
        let destination = chrome_root.path().join("backups");
        fs::create_dir(&destination).unwrap();
        fs::create_dir(chrome_root.path().join("Default")).unwrap();

        let result = backup_all_profiles(chrome_root.path(), &destination);
        assert!(result
            .unwrap_err()
            .contains("outside the Chrome profile directory"));
    }

    #[cfg(unix)]
    #[test]
    fn refuses_symlinked_bookmarks_file() {
        use std::os::unix::fs::symlink;
        let chrome_root = TestDirectory::new("symlink-chrome");
        let destination = TestDirectory::new("symlink-destination");
        let profile = chrome_root.path().join("Default");
        fs::create_dir(&profile).unwrap();
        let outside = destination.path().join("external-bookmarks");
        fs::write(&outside, sample_bookmarks()).unwrap();
        symlink(&outside, profile.join("Bookmarks")).unwrap();

        let result = backup_all_profiles(chrome_root.path(), destination.path());
        assert!(result.unwrap_err().contains("non-regular Bookmarks file"));
    }

    #[test]
    fn rejects_invalid_bookmarks_json() {
        assert!(bookmarks_to_html(b"not json").is_err());
        assert!(bookmarks_to_html(br#"{"roots":[]}"#).is_err());
    }
}
