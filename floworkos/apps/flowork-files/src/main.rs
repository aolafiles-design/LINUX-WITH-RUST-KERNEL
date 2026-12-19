use slint::{ComponentHandle, ModelRc, VecModel};
use std::cell::RefCell;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::process::Command;
use std::rc::Rc;

mod file_manager_ui {
    include!(concat!(env!("OUT_DIR"), "/main.rs"));
}

use file_manager_ui::{BookmarkEntry as UiBookmarkEntry, FileEntry as UiFileEntry, MainWindow};

const DEFAULT_BOOKMARKS: &[(&str, &str)] = &[
    ("Apps", "/opt/floworkos/apps"),
    ("Screenshots", "/opt/floworkos/screenshots"),
    ("Prompts", "/opt/floworkos/system/system_promp/promps"),
    ("Tools", "/opt/floworkos/tools"),
    ("Subagents", "/opt/floworkos/agents"),
    ("MCP Servers", "/opt/floworkos/mcp"),
    ("Policies", "/opt/floworkos/policies"),
    ("Skills", "/opt/floworkos/skills"),
    ("Active Triggers", "/opt/floworkos/system/triger"),
    ("Rules & Triggers", "/opt/floworkos/system/system_promp"),
    ("Chat History", "/opt/floworkos/history/chats"),
    ("Connector Gateway", "/opt/floworkos/connector"),
];

#[derive(Clone, Debug, PartialEq, Eq)]
struct Bookmark {
    label: String,
    path: PathBuf,
}

#[derive(Clone, Debug)]
struct Entry {
    name: String,
    kind: String,
    size: String,
    path: PathBuf,
    is_directory: bool,
}

#[derive(Default)]
struct AppState {
    current_dir: PathBuf,
    history: Vec<PathBuf>,
    history_index: usize,
    entries: Vec<Entry>,
    visible_paths: Vec<PathBuf>,
    selected_path: Option<PathBuf>,
    clipboard: Option<(PathBuf, bool)>,
}

fn home_dir() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/"))
}

fn user_location(name: &str) -> PathBuf {
    let home = home_dir();
    let path = match name {
        "home" => home,
        "desktop" => home.join("Desktop"),
        "documents" => home.join("Documents"),
        "downloads" => home.join("Downloads"),
        "music" => home.join("Music"),
        "pictures" => home.join("Pictures"),
        "videos" => home.join("Videos"),
        "computer" => PathBuf::from("/"),
        "media" => {
            let username = std::env::var("USER").unwrap_or_default();
            let candidates = [
                PathBuf::from("/media").join(&username),
                PathBuf::from("/run/media").join(&username),
                PathBuf::from("/media"),
            ];
            candidates
                .into_iter()
                .find(|candidate| candidate.is_dir())
                .unwrap_or_else(|| PathBuf::from("/media"))
        }
        _ => return PathBuf::from(name),
    };

    path
}

fn decode_file_uri(uri: &str) -> Result<PathBuf, String> {
    let Some(encoded_path) = uri.strip_prefix("file://") else {
        return Ok(expand_home(uri));
    };
    if !encoded_path.starts_with('/') {
        return Err("Only local file:// URIs are supported.".to_owned());
    }

    let mut decoded = Vec::with_capacity(encoded_path.len());
    let bytes = encoded_path.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            if index + 2 >= bytes.len() {
                return Err("Malformed percent escape in file URI.".to_owned());
            }
            let hex = std::str::from_utf8(&bytes[index + 1..index + 3])
                .map_err(|_| "Malformed percent escape in file URI.")?;
            let value =
                u8::from_str_radix(hex, 16).map_err(|_| "Malformed percent escape in file URI.")?;
            decoded.push(value);
            index += 3;
        } else {
            decoded.push(bytes[index]);
            index += 1;
        }
    }

    let path = String::from_utf8(decoded).map_err(|_| "File URI path is not valid UTF-8.")?;
    Ok(PathBuf::from(path))
}

fn encode_file_uri(path: &Path) -> String {
    let path = path.to_string_lossy();
    let mut uri = String::from("file://");
    for byte in path.as_bytes() {
        if byte.is_ascii_alphanumeric() || b"/-._~".contains(byte) {
            uri.push(char::from(*byte));
        } else {
            uri.push_str(&format!("%{byte:02X}"));
        }
    }
    uri
}

fn default_bookmarks() -> Vec<Bookmark> {
    DEFAULT_BOOKMARKS
        .iter()
        .map(|(label, path)| Bookmark {
            label: (*label).to_owned(),
            path: PathBuf::from(path),
        })
        .collect()
}

fn parse_bookmarks(contents: &str, bookmarks: &mut Vec<Bookmark>) -> Result<(), String> {
    let home = home_dir();
    for (line_number, line) in contents.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let Some((uri, label)) = line.split_once(' ') else {
            continue;
        };
        let Some(label) = label.trim().split('\t').next() else {
            continue;
        };
        if label.is_empty() || !uri.starts_with("file:///") {
            continue;
        }
        let path = decode_file_uri(uri)
            .map_err(|error| format!("invalid bookmark on line {}: {error}", line_number + 1))?;
        if path.starts_with("/opt/floworkos") {
            continue;
        }
        if path.starts_with("/home") && !path.starts_with(&home) {
            continue;
        }
        if bookmarks.iter().any(|bookmark| bookmark.path == path) {
            continue;
        }
        bookmarks.push(Bookmark {
            label: label.to_owned(),
            path,
        });
    }
    Ok(())
}

fn bookmarks_file_path() -> PathBuf {
    home_dir().join(".config/flowork/bookmarks")
}

fn load_bookmarks() -> Result<Vec<Bookmark>, String> {
    let config_path = bookmarks_file_path();
    let legacy_path = home_dir().join(".config/gtk-3.0/bookmarks");
    let mut bookmarks = default_bookmarks();
    let mut migrated = false;

    if config_path.is_file() {
        let contents = fs::read_to_string(&config_path)
            .map_err(|error| format!("cannot read {}: {error}", config_path.display()))?;
        parse_bookmarks(&contents, &mut bookmarks)?;
    } else if legacy_path.is_file() {
        let contents = fs::read_to_string(&legacy_path).map_err(|error| {
            format!(
                "cannot read legacy bookmarks {}: {error}",
                legacy_path.display()
            )
        })?;
        parse_bookmarks(&contents, &mut bookmarks)?;
        migrated = true;
    } else {
        migrated = true;
    }

    if migrated {
        let parent = config_path
            .parent()
            .ok_or_else(|| format!("invalid bookmark path: {}", config_path.display()))?;
        fs::create_dir_all(parent)
            .map_err(|error| format!("cannot create {}: {error}", parent.display()))?;
        let temporary_path = config_path.with_extension(format!("tmp-{}", std::process::id()));
        let mut contents = String::new();
        for bookmark in &bookmarks {
            contents.push_str(&encode_file_uri(&bookmark.path));
            contents.push(' ');
            contents.push_str(&bookmark.label);
            contents.push('\n');
        }
        fs::write(&temporary_path, contents)
            .map_err(|error| format!("cannot write {}: {error}", temporary_path.display()))?;
        fs::rename(&temporary_path, &config_path)
            .map_err(|error| format!("cannot install {}: {error}", config_path.display()))?;
    }

    Ok(bookmarks)
}

fn expand_home(value: &str) -> PathBuf {
    if value == "~" {
        home_dir()
    } else if let Some(rest) = value.strip_prefix("~/") {
        home_dir().join(rest)
    } else {
        PathBuf::from(value)
    }
}

fn format_size(size: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut value = size as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{size} B")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

fn list_directory(path: &Path) -> Result<Vec<Entry>, String> {
    let mut entries = Vec::new();
    let directory =
        fs::read_dir(path).map_err(|error| format!("Cannot read {}: {error}", path.display()))?;

    for item in directory {
        let item = item.map_err(|error| format!("Cannot inspect a directory entry: {error}"))?;
        let item_path = item.path();
        let file_name = item.file_name().to_string_lossy().into_owned();
        let link_metadata = fs::symlink_metadata(&item_path)
            .map_err(|error| format!("Cannot inspect {}: {error}", item_path.display()))?;
        let is_symlink = link_metadata.file_type().is_symlink();
        let metadata = fs::metadata(&item_path).unwrap_or(link_metadata);
        let is_directory = metadata.is_dir();
        let kind = match (is_directory, is_symlink) {
            (true, true) => "Folder link",
            (true, false) => "Folder",
            (false, true) => "Link",
            (false, false) => "File",
        };
        let size = if is_directory {
            "—".to_owned()
        } else {
            format_size(metadata.len())
        };

        entries.push(Entry {
            name: file_name,
            kind: kind.to_owned(),
            size,
            path: item_path,
            is_directory,
        });
    }

    entries.sort_by(|left, right| {
        right
            .is_directory
            .cmp(&left.is_directory)
            .then_with(|| left.name.to_lowercase().cmp(&right.name.to_lowercase()))
            .then_with(|| left.name.cmp(&right.name))
    });
    Ok(entries)
}

fn visible_entries(entries: &[Entry], query: &str) -> Vec<Entry> {
    let query = query.trim().to_lowercase();
    entries
        .iter()
        .filter(|entry| query.is_empty() || entry.name.to_lowercase().contains(&query))
        .cloned()
        .collect()
}

fn set_view(ui: &MainWindow, state: &mut AppState, status: &str) {
    let query = ui.get_search_query().to_string();
    let visible = visible_entries(&state.entries, &query);
    state.visible_paths = visible.iter().map(|entry| entry.path.clone()).collect();
    ui.set_entries(ModelRc::new(VecModel::from(
        visible
            .into_iter()
            .map(|entry| UiFileEntry {
                name: entry.name.into(),
                kind: entry.kind.into(),
                size: entry.size.into(),
                full_path: entry.path.to_string_lossy().into_owned().into(),
                is_directory: entry.is_directory,
            })
            .collect::<Vec<_>>(),
    )));
    ui.set_current_path(state.current_dir.to_string_lossy().into_owned().into());
    ui.set_location_input(state.current_dir.to_string_lossy().into_owned().into());
    ui.set_list_content_height(state.visible_paths.len() as i32 * 39);
    ui.set_selected_index(-1);
    ui.set_status_message(status.into());
    state.selected_path = None;
}

fn refresh_directory(ui: &MainWindow, state: &mut AppState, status: &str) {
    match list_directory(&state.current_dir) {
        Ok(entries) => {
            state.entries = entries;
            set_view(ui, state, status);
        }
        Err(error) => {
            state.entries.clear();
            set_view(ui, state, &error);
        }
    }
}

fn navigate_to(ui: &MainWindow, state: &mut AppState, path: PathBuf, record_history: bool) {
    let canonical = match path.canonicalize() {
        Ok(path) => path,
        Err(error) => {
            ui.set_status_message(format!("Cannot open {}: {error}", path.display()).into());
            return;
        }
    };
    if !canonical.is_dir() {
        ui.set_status_message(format!("Not a folder: {}", canonical.display()).into());
        return;
    }

    if record_history && canonical != state.current_dir {
        state
            .history
            .truncate(state.history_index.saturating_add(1));
        state.history.push(canonical.clone());
        state.history_index = state.history.len().saturating_sub(1);
    }
    state.current_dir = canonical;
    refresh_directory(ui, state, "Ready");
}

fn path_for_new_name(path: &Path, name: &str) -> Result<PathBuf, String> {
    let candidate = Path::new(name);
    if name.trim().is_empty()
        || candidate.components().count() != 1
        || !matches!(candidate.components().next(), Some(Component::Normal(_)))
    {
        return Err("Enter a single valid file or folder name.".to_owned());
    }
    let parent = path
        .parent()
        .ok_or_else(|| "Cannot rename this filesystem root.".to_owned())?;
    Ok(parent.join(candidate))
}

fn create_directory(parent: &Path, base_name: &str) -> Result<PathBuf, String> {
    for suffix in 0..10_000 {
        let name = if suffix == 0 {
            base_name.to_owned()
        } else {
            format!("{base_name} {suffix}")
        };
        let target = parent.join(name);
        match fs::create_dir(&target) {
            Ok(()) => return Ok(target),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(format!("Cannot create folder: {error}")),
        }
    }
    Err("Could not find a free folder name.".to_owned())
}

fn copy_item(source: &Path, target: &Path) -> Result<(), String> {
    let metadata = fs::symlink_metadata(source)
        .map_err(|error| format!("Cannot inspect {}: {error}", source.display()))?;
    if target.exists() || fs::symlink_metadata(target).is_ok() {
        return Err(format!("Destination already exists: {}", target.display()));
    }

    if metadata.file_type().is_symlink() {
        let link = fs::read_link(source)
            .map_err(|error| format!("Cannot read symbolic link {}: {error}", source.display()))?;
        create_symlink(&link, target).map_err(|error| {
            format!("Cannot copy symbolic link to {}: {error}", target.display())
        })?;
    } else if metadata.is_dir() {
        let source_root = source
            .canonicalize()
            .map_err(|error| format!("Cannot resolve {}: {error}", source.display()))?;
        let target_parent = target
            .parent()
            .ok_or_else(|| "Cannot copy into a filesystem root.".to_owned())?
            .canonicalize()
            .map_err(|error| format!("Cannot resolve destination folder: {error}"))?;
        let target_path = target_parent.join(
            target
                .file_name()
                .ok_or_else(|| "Cannot copy to a filesystem root.".to_owned())?,
        );
        if target_path.starts_with(&source_root) {
            return Err("Cannot copy a folder into itself.".to_owned());
        }
        fs::create_dir(target)
            .map_err(|error| format!("Cannot create {}: {error}", target.display()))?;
        for item in fs::read_dir(source)
            .map_err(|error| format!("Cannot read {}: {error}", source.display()))?
        {
            let item =
                item.map_err(|error| format!("Cannot inspect a directory entry: {error}"))?;
            copy_item(&item.path(), &target.join(item.file_name()))?;
        }
        fs::set_permissions(target, metadata.permissions())
            .map_err(|error| format!("Cannot set folder permissions: {error}"))?;
    } else {
        fs::copy(source, target)
            .map_err(|error| format!("Cannot copy {}: {error}", source.display()))?;
    }
    Ok(())
}

#[cfg(unix)]
fn create_symlink(source: &Path, target: &Path) -> std::io::Result<()> {
    std::os::unix::fs::symlink(source, target)
}

fn move_item(source: &Path, target: &Path, current_dir: &Path) -> Result<(), String> {
    if target.exists() || fs::symlink_metadata(target).is_ok() {
        return Err(format!("Destination already exists: {}", target.display()));
    }
    let source_metadata = fs::symlink_metadata(source)
        .map_err(|error| format!("Cannot inspect {}: {error}", source.display()))?;
    if source_metadata.is_dir() && !source_metadata.file_type().is_symlink() {
        let source_root = source
            .canonicalize()
            .map_err(|error| format!("Cannot resolve {}: {error}", source.display()))?;
        let current_root = current_dir
            .canonicalize()
            .map_err(|error| format!("Cannot resolve destination folder: {error}"))?;
        if current_root.starts_with(&source_root) {
            return Err("Cannot paste a folder into itself.".to_owned());
        }
    }

    match fs::rename(source, target) {
        Ok(()) => Ok(()),
        Err(rename_error) => {
            copy_item(source, target)
                .map_err(|copy_error| format!("Move failed ({rename_error}); {copy_error}"))?;
            let remove_result =
                if source_metadata.is_dir() && !source_metadata.file_type().is_symlink() {
                    fs::remove_dir_all(source)
                } else {
                    fs::remove_file(source)
                };
            if let Err(error) = remove_result {
                return Err(format!(
                    "Copied item to {} but could not remove the original {}: {error}",
                    target.display(),
                    source.display()
                ));
            }
            Ok(())
        }
    }
}

fn open_path(path: &Path) -> Result<(), String> {
    let status = Command::new("gio")
        .arg("open")
        .arg(path)
        .status()
        .map_err(|error| format!("Could not start the default file handler: {error}"))?;
    if !status.success() {
        return Err(format!("The default file handler exited with {status}."));
    }
    Ok(())
}

fn move_to_trash(path: &Path) -> Result<(), String> {
    let status = Command::new("gio")
        .arg("trash")
        .arg("--")
        .arg(path)
        .status()
        .map_err(|error| format!("Could not start the Trash service: {error}"))?;
    if !status.success() {
        return Err(format!("Could not move item to Trash ({status})."));
    }
    Ok(())
}

fn show_error(ui: &MainWindow, error: String) {
    eprintln!("[Flowork Files] {error}");
    ui.set_status_message(error.into());
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    let initial_path = if args.iter().any(|arg| arg == "--computer") {
        PathBuf::from("/")
    } else if let Some(argument) = args.iter().find(|arg| !arg.starts_with('-')) {
        decode_file_uri(argument).map_err(std::io::Error::other)?
    } else {
        home_dir()
    };

    let ui = MainWindow::new()?;
    let bookmarks = load_bookmarks().map_err(std::io::Error::other)?;
    ui.set_bookmarks(ModelRc::from(Rc::new(VecModel::from(
        bookmarks
            .iter()
            .map(|bookmark| UiBookmarkEntry {
                label: bookmark.label.clone().into(),
                path: encode_file_uri(&bookmark.path).into(),
            })
            .collect::<Vec<_>>(),
    ))));
    let state = Rc::new(RefCell::new(AppState {
        current_dir: home_dir(),
        history: vec![home_dir()],
        history_index: 0,
        ..AppState::default()
    }));
    navigate_to(&ui, &mut state.borrow_mut(), initial_path, true);

    {
        let ui_weak = ui.as_weak();
        let state = state.clone();
        ui.on_navigate_requested(move |path| {
            if let Some(ui) = ui_weak.upgrade() {
                let path = match decode_file_uri(path.as_str()) {
                    Ok(path) => path,
                    Err(error) => {
                        show_error(&ui, error);
                        return;
                    }
                };
                navigate_to(&ui, &mut state.borrow_mut(), path, true);
            }
        });
    }
    {
        let ui_weak = ui.as_weak();
        let state = state.clone();
        ui.on_location_requested(move |location| {
            if let Some(ui) = ui_weak.upgrade() {
                let path = user_location(location.as_str());
                navigate_to(&ui, &mut state.borrow_mut(), path, true);
            }
        });
    }
    {
        let ui_weak = ui.as_weak();
        let state = state.clone();
        ui.on_bookmark_requested(move |uri| {
            if let Some(ui) = ui_weak.upgrade() {
                match decode_file_uri(uri.as_str()) {
                    Ok(path) => navigate_to(&ui, &mut state.borrow_mut(), path, true),
                    Err(error) => show_error(&ui, error),
                }
            }
        });
    }
    {
        let ui_weak = ui.as_weak();
        let state = state.clone();
        ui.on_back_requested(move || {
            if let Some(ui) = ui_weak.upgrade() {
                let target = {
                    let mut state = state.borrow_mut();
                    if state.history_index == 0 {
                        None
                    } else {
                        state.history_index -= 1;
                        state.history.get(state.history_index).cloned()
                    }
                };
                if let Some(target) = target {
                    navigate_to(&ui, &mut state.borrow_mut(), target, false);
                }
            }
        });
    }
    {
        let ui_weak = ui.as_weak();
        let state = state.clone();
        ui.on_forward_requested(move || {
            if let Some(ui) = ui_weak.upgrade() {
                let target = {
                    let mut state = state.borrow_mut();
                    if state.history_index + 1 >= state.history.len() {
                        None
                    } else {
                        state.history_index += 1;
                        state.history.get(state.history_index).cloned()
                    }
                };
                if let Some(target) = target {
                    navigate_to(&ui, &mut state.borrow_mut(), target, false);
                }
            }
        });
    }
    {
        let ui_weak = ui.as_weak();
        let state = state.clone();
        ui.on_parent_requested(move || {
            if let Some(ui) = ui_weak.upgrade() {
                let parent = state.borrow().current_dir.parent().map(Path::to_path_buf);
                if let Some(parent) = parent {
                    navigate_to(&ui, &mut state.borrow_mut(), parent, true);
                }
            }
        });
    }
    {
        let ui_weak = ui.as_weak();
        let state = state.clone();
        ui.on_refresh_requested(move || {
            if let Some(ui) = ui_weak.upgrade() {
                refresh_directory(&ui, &mut state.borrow_mut(), "Folder refreshed");
            }
        });
    }
    {
        let ui_weak = ui.as_weak();
        let state = state.clone();
        ui.on_search_changed(move |_| {
            if let Some(ui) = ui_weak.upgrade() {
                set_view(&ui, &mut state.borrow_mut(), "Filtered current folder");
            }
        });
    }
    {
        let ui_weak = ui.as_weak();
        let state = state.clone();
        ui.on_entry_selected(move |index| {
            if let Some(ui) = ui_weak.upgrade() {
                let path = state.borrow().visible_paths.get(index as usize).cloned();
                if let Some(path) = path {
                    state.borrow_mut().selected_path = Some(path);
                    ui.set_selected_index(index);
                }
            }
        });
    }
    {
        let ui_weak = ui.as_weak();
        let state = state.clone();
        ui.on_entry_activated(move |index| {
            if let Some(ui) = ui_weak.upgrade() {
                let entry = state
                    .borrow()
                    .visible_paths
                    .get(index as usize)
                    .cloned()
                    .and_then(|path| {
                        state
                            .borrow()
                            .entries
                            .iter()
                            .find(|entry| entry.path == path)
                            .cloned()
                    });
                if let Some(entry) = entry {
                    if entry.is_directory {
                        navigate_to(&ui, &mut state.borrow_mut(), entry.path, true);
                    } else if let Err(error) = open_path(&entry.path) {
                        show_error(&ui, error);
                    }
                }
            }
        });
    }
    {
        let ui_weak = ui.as_weak();
        let state = state.clone();
        ui.on_action_requested(move |action| {
            if let Some(ui) = ui_weak.upgrade() {
                let selected = state.borrow().selected_path.clone();
                let result = match action.as_str() {
                    "new-folder" => create_directory(&state.borrow().current_dir, "New Folder")
                        .map(|path| {
                            format!(
                                "Created {}",
                                path.file_name().unwrap_or_default().to_string_lossy()
                            )
                        }),
                    "open" => selected
                        .as_deref()
                        .ok_or_else(|| "Select a file or folder first.".to_owned())
                        .and_then(|path| {
                            if path.is_dir() {
                                navigate_to(&ui, &mut state.borrow_mut(), path.to_path_buf(), true);
                                Ok(format!("Opened {}", path.display()))
                            } else {
                                open_path(path)?;
                                Ok(format!("Opened {}", path.display()))
                            }
                        }),
                    "copy" | "cut" => selected
                        .map(|path| {
                            state.borrow_mut().clipboard = Some((path.clone(), action == "cut"));
                            format!(
                                "{} {}",
                                if action == "cut" { "Cut" } else { "Copied" },
                                path.file_name().unwrap_or_default().to_string_lossy()
                            )
                        })
                        .ok_or_else(|| "Select a file or folder first.".to_owned()),
                    "paste" => {
                        let clipboard = state.borrow().clipboard.clone();
                        match clipboard {
                            None => Err("Clipboard is empty.".to_owned()),
                            Some((source, cut)) => {
                                let name = source
                                    .file_name()
                                    .ok_or_else(|| "Cannot paste a filesystem root.".to_owned());
                                match name {
                                    Err(error) => Err(error),
                                    Ok(name) => {
                                        let current_dir = state.borrow().current_dir.clone();
                                        let target = current_dir.join(name);
                                        if cut {
                                            move_item(&source, &target, &current_dir)
                                        } else {
                                            copy_item(&source, &target)
                                        }
                                        .map(|()| {
                                            if cut {
                                                state.borrow_mut().clipboard = None;
                                            }
                                            format!("Pasted {}", target.display())
                                        })
                                    }
                                }
                            }
                        }
                    }
                    "trash" => selected
                        .as_deref()
                        .ok_or_else(|| "Select a file or folder first.".to_owned())
                        .and_then(|path| {
                            move_to_trash(path)?;
                            Ok(format!("Moved {} to Trash", path.display()))
                        }),
                    _ => Err(format!("Unsupported action: {action}")),
                };

                match result {
                    Ok(message) => refresh_directory(&ui, &mut state.borrow_mut(), &message),
                    Err(error) => show_error(&ui, error),
                }
            }
        });
    }
    {
        let ui_weak = ui.as_weak();
        let state = state.clone();
        ui.on_rename_requested(move || {
            if let Some(ui) = ui_weak.upgrade() {
                let selected = state.borrow().selected_path.clone();
                if let Some(path) = selected {
                    ui.set_rename_input(
                        path.file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .into_owned()
                            .into(),
                    );
                    ui.set_rename_dialog_open(true);
                } else {
                    ui.set_status_message("Select a file or folder first.".into());
                }
            }
        });
    }
    {
        let ui_weak = ui.as_weak();
        let state = state.clone();
        ui.on_rename_confirmed(move |name| {
            if let Some(ui) = ui_weak.upgrade() {
                let selected = state.borrow().selected_path.clone();
                let result = selected
                    .ok_or_else(|| "Select a file or folder first.".to_owned())
                    .and_then(|path| {
                        let target = path_for_new_name(&path, name.as_str())?;
                        if target.exists() || fs::symlink_metadata(&target).is_ok() {
                            return Err(format!("Already exists: {}", target.display()));
                        }
                        fs::rename(&path, &target)
                            .map_err(|error| format!("Cannot rename item: {error}"))?;
                        Ok(format!("Renamed item to {}", target.display()))
                    });
                ui.set_rename_dialog_open(false);
                match result {
                    Ok(message) => refresh_directory(&ui, &mut state.borrow_mut(), &message),
                    Err(error) => show_error(&ui, error),
                }
            }
        });
    }
    ui.on_rename_cancelled({
        let ui_weak = ui.as_weak();
        move || {
            if let Some(ui) = ui_weak.upgrade() {
                ui.set_rename_dialog_open(false);
            }
        }
    });

    ui.run()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temporary_directory() -> PathBuf {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock is after Unix epoch")
            .as_nanos();
        let path =
            std::env::temp_dir().join(format!("flowork-files-test-{}-{nonce}", std::process::id()));
        fs::create_dir_all(&path).expect("temporary directory can be created");
        path
    }

    #[test]
    fn decodes_local_file_uri_and_spaces() {
        assert_eq!(
            decode_file_uri("file:///tmp/Flowork%20Files").expect("URI decodes"),
            PathBuf::from("/tmp/Flowork Files")
        );
    }

    #[test]
    fn bookmark_uris_round_trip_spaces_and_unicode() {
        let path = PathBuf::from("/tmp/Flowork Files/資料");
        let uri = encode_file_uri(&path);
        assert_eq!(decode_file_uri(&uri).expect("bookmark URI decodes"), path);
    }

    #[test]
    fn bookmarks_keep_the_flowork_places_and_custom_local_entries() {
        let mut bookmarks = default_bookmarks();
        parse_bookmarks(
            concat!(
                "file:///opt/floworkos/apps Legacy Apps\n",
                "file:///tmp/Custom%20Folder Custom Folder\n",
                "https://example.test/ Remote\n",
            ),
            &mut bookmarks,
        )
        .expect("bookmark file parses");

        assert_eq!(bookmarks.len(), DEFAULT_BOOKMARKS.len() + 1);
        assert_eq!(
            bookmarks.last(),
            Some(&Bookmark {
                label: "Custom Folder".to_owned(),
                path: PathBuf::from("/tmp/Custom Folder"),
            })
        );
    }

    #[test]
    fn rejects_malformed_and_remote_file_uris() {
        assert!(decode_file_uri("file://remote-host/tmp/a").is_err());
        assert!(decode_file_uri("file:///tmp/%Q1").is_err());
    }

    #[test]
    fn sorts_folders_before_files_and_filters_case_insensitively() {
        let root = temporary_directory();
        fs::create_dir(root.join("zFolder")).expect("folder created");
        fs::write(root.join("alpha.txt"), "a").expect("file created");
        fs::write(root.join("Needle.md"), "b").expect("file created");

        let entries = list_directory(&root).expect("directory listed");
        assert_eq!(entries[0].name, "zFolder");
        assert_eq!(visible_entries(&entries, "NEEDLE")[0].name, "Needle.md");
        fs::remove_dir_all(root).expect("test directory removed");
    }

    #[test]
    fn copies_nested_directory_and_refuses_to_overwrite() {
        let root = temporary_directory();
        let source = root.join("source");
        let target = root.join("target");
        fs::create_dir_all(source.join("nested")).expect("nested folder created");
        fs::write(source.join("nested/data.txt"), "Flowork").expect("source file created");

        copy_item(&source, &target).expect("directory copied");
        assert_eq!(
            fs::read_to_string(target.join("nested/data.txt")).expect("copy readable"),
            "Flowork"
        );
        assert!(copy_item(&source, &target).is_err());
        fs::remove_dir_all(root).expect("test directory removed");
    }

    #[test]
    fn refuses_to_copy_a_directory_into_itself() {
        let root = temporary_directory();
        let source = root.join("source");
        fs::create_dir(&source).expect("source folder created");

        assert!(copy_item(&source, &source.join("nested-copy")).is_err());
        assert!(!source.join("nested-copy").exists());
        fs::remove_dir_all(root).expect("test directory removed");
    }

    #[test]
    fn folder_names_must_be_single_path_components() {
        let root = PathBuf::from("/tmp/example");
        assert_eq!(
            path_for_new_name(&root, "renamed").expect("valid name"),
            PathBuf::from("/tmp/renamed")
        );
        assert!(path_for_new_name(&root, "../escape").is_err());
        assert!(path_for_new_name(&root, "").is_err());
    }
}
