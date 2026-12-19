use slint::{ComponentHandle, Model, ModelRc, VecModel};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};
use std::process::Command;
use std::rc::Rc;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

mod file_manager_ui {
    include!(concat!(env!("OUT_DIR"), "/main.rs"));
}

mod portal;

use file_manager_ui::{
    BookmarkEntry as UiBookmarkEntry, BreadcrumbItem as UiBreadcrumbItem, FileEntry as UiFileEntry,
    MainWindow, TabItem as UiTabItem,
};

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
    size: String,
    size_bytes: u64,
    modified_label: String,
    modified_timestamp: u64,
    mime: String,
    path: PathBuf,
    is_directory: bool,
    is_archive: bool,
}

#[derive(Default)]
struct AppState {
    current_dir: PathBuf,
    history: Vec<PathBuf>,
    history_index: usize,
    entries: Vec<Entry>,
    visible_paths: Vec<PathBuf>,
    selected_path: Option<PathBuf>,
    selected_paths: Vec<PathBuf>,
    selection_anchor: Option<PathBuf>,
    clipboard: Option<(Vec<PathBuf>, bool)>,
    pending_archives: Vec<PreparedArchive>,
    pending_extract_directory: Option<PathBuf>,
    pending_paste: Option<PendingPaste>,
    entry_model: Option<Rc<VecModel<UiFileEntry>>>,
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
        "trash" => trash_files_dir(),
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

fn trash_files_dir() -> PathBuf {
    let data_home = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .unwrap_or_else(|| home_dir().join(".local/share"));
    data_home.join("Trash/files")
}

fn ensure_trash_directories() -> Result<PathBuf, String> {
    let files_dir = trash_files_dir();
    let data_home = files_dir
        .parent()
        .and_then(Path::parent)
        .ok_or_else(|| "Invalid Trash data directory.".to_owned())?;
    ensure_trash_directories_at(data_home)
}

fn ensure_trash_directories_at(data_home: &Path) -> Result<PathBuf, String> {
    let files_dir = data_home.join("Trash/files");
    let trash_dir = files_dir
        .parent()
        .ok_or_else(|| format!("Invalid Trash directory: {}", files_dir.display()))?;
    let info_dir = trash_dir.join("info");
    fs::create_dir_all(&info_dir)
        .map_err(|error| format!("Cannot create {}: {error}", info_dir.display()))?;
    fs::create_dir_all(&files_dir)
        .map_err(|error| format!("Cannot create {}: {error}", files_dir.display()))?;
    Ok(files_dir)
}

fn resolve_location(name: &str) -> Result<PathBuf, String> {
    if name == "trash" {
        ensure_trash_directories()
    } else {
        Ok(user_location(name))
    }
}

fn is_trash_directory(path: &Path) -> bool {
    same_path(path, &trash_files_dir())
}

fn same_path(left: &Path, right: &Path) -> bool {
    if left == right {
        return true;
    }
    matches!(
        (left.canonicalize(), right.canonicalize()),
        (Ok(left), Ok(right)) if left == right
    )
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

fn resolve_navigation_path(value: &str, current_dir: &Path) -> Result<PathBuf, String> {
    let path = decode_file_uri(value)?;
    Ok(if path.is_absolute() {
        path
    } else {
        current_dir.join(path)
    })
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
    let mut bookmarks = default_bookmarks();
    let initialize_config = !config_path.is_file();

    if config_path.is_file() {
        let contents = fs::read_to_string(&config_path)
            .map_err(|error| format!("cannot read {}: {error}", config_path.display()))?;
        parse_bookmarks(&contents, &mut bookmarks)?;
    }

    if initialize_config {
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

fn format_modified(modified: Option<std::time::SystemTime>) -> (String, u64) {
    let Some(modified) = modified else {
        return ("Unknown".to_owned(), 0);
    };
    let timestamp = modified
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or_default();
    let age = std::time::SystemTime::now()
        .duration_since(modified)
        .unwrap_or_default();
    let label = if age.as_secs() < 60 {
        "Just now".to_owned()
    } else if age.as_secs() < 3_600 {
        format!("{} min ago", age.as_secs() / 60)
    } else if age.as_secs() < 86_400 {
        format!("{} hr ago", age.as_secs() / 3_600)
    } else if age.as_secs() < 2_592_000 {
        format!("{} days ago", age.as_secs() / 86_400)
    } else {
        format!("{} months ago", age.as_secs() / 2_592_000)
    };
    (label, timestamp)
}

fn is_supported_archive(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            matches!(
                extension.to_ascii_lowercase().as_str(),
                "zip"
                    | "tar"
                    | "gz"
                    | "gzip"
                    | "bz"
                    | "bz2"
                    | "xz"
                    | "txz"
                    | "tbz"
                    | "tbz2"
                    | "tgz"
                    | "lz"
                    | "lzma"
                    | "zst"
                    | "7z"
                    | "rar"
                    | "cab"
                    | "arj"
                    | "iso"
                    | "wim"
            )
        })
}

fn file_category(path: &Path, is_directory: bool) -> &'static str {
    if is_directory {
        return "folder";
    }
    match path
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase()
        .as_str()
    {
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "svg" => "image",
        "pdf" => "pdf",
        "html" => "html",
        "css" => "css",
        "json" => "json",
        "py" => "python",
        "rs" | "c" | "h" | "cpp" | "js" | "ts" | "tsx" | "toml" | "yaml" | "yml" | "sh" | "md"
        | "txt" => "code",
        "zip" | "tar" | "gz" | "gzip" | "bz" | "bz2" | "xz" | "txz" | "tbz" | "tbz2" | "tgz"
        | "lz" | "lzma" | "zst" | "7z" | "rar" | "cab" | "arj" | "iso" | "wim" => "archive",
        "mp3" | "wav" | "flac" | "ogg" => "audio",
        "mp4" | "mkv" | "webm" | "mov" => "video",
        _ => "file",
    }
}

fn ui_entry(entry: &Entry) -> UiFileEntry {
    UiFileEntry {
        name: entry.name.clone().into(),
        path: entry.path.to_string_lossy().into_owned().into(),
        kind: file_category(&entry.path, entry.is_directory).into(),
        is_dir: entry.is_directory,
        size_label: entry.size.clone().into(),
        size_bytes: i32::try_from(entry.size_bytes).unwrap_or(i32::MAX),
        item_count: 0,
        modified_label: entry.modified_label.clone().into(),
        mime: entry.mime.clone().into(),
        resolution: "".into(),
        tag_work: false,
        tag_personal: false,
        tag_projects: false,
        tag_archive: false,
        has_thumb: false,
        thumb: slint::Image::default(),
        selected: false,
        is_archive: entry.is_archive,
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
        let size = if is_directory {
            "—".to_owned()
        } else {
            format_size(metadata.len())
        };
        let (modified_label, modified_timestamp) = format_modified(metadata.modified().ok());
        let mime = if is_symlink {
            if is_directory {
                "Folder link".to_owned()
            } else {
                "Link".to_owned()
            }
        } else if is_directory {
            "Folder".to_owned()
        } else {
            match item_path
                .extension()
                .and_then(|extension| extension.to_str())
                .unwrap_or_default()
                .to_ascii_lowercase()
                .as_str()
            {
                "png" | "jpg" | "jpeg" | "gif" | "webp" => "Image".to_owned(),
                "rs" | "c" | "cpp" | "py" | "js" | "ts" | "html" | "css" | "json" | "md"
                | "txt" => "Text file".to_owned(),
                "pdf" => "PDF document".to_owned(),
                _ => "File".to_owned(),
            }
        };

        let is_archive = is_supported_archive(&item_path);
        entries.push(Entry {
            name: file_name,
            size,
            size_bytes: metadata.len(),
            modified_label,
            modified_timestamp,
            mime,
            path: item_path,
            is_directory,
            is_archive,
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

fn sort_entries(mut entries: Vec<Entry>, sort_field: &str, sort_dir: &str) -> Vec<Entry> {
    entries.sort_by(|left, right| {
        let directory_order = right.is_directory.cmp(&left.is_directory);
        if directory_order != std::cmp::Ordering::Equal {
            return directory_order;
        }

        let ordering = match sort_field {
            "size" => left.size_bytes.cmp(&right.size_bytes),
            "date" => left.modified_timestamp.cmp(&right.modified_timestamp),
            "type" => file_category(&left.path, left.is_directory)
                .cmp(file_category(&right.path, right.is_directory))
                .then_with(|| left.name.cmp(&right.name)),
            _ => left.name.to_lowercase().cmp(&right.name.to_lowercase()),
        };
        if sort_dir == "desc" {
            ordering.reverse()
        } else {
            ordering
        }
    });
    entries
}

fn set_view(ui: &MainWindow, state: &mut AppState, status: &str) {
    let query = ui.get_search_query().to_string();
    let kind_filter = ui.get_kind_filter().to_string();
    let mut visible = visible_entries(&state.entries, &query);
    visible.retain(|entry| match kind_filter.as_str() {
        "folders" => entry.is_directory,
        "files" => !entry.is_directory,
        "images" => file_category(&entry.path, entry.is_directory) == "image",
        "code" => matches!(
            file_category(&entry.path, entry.is_directory),
            "html" | "css" | "json" | "python" | "code"
        ),
        _ => true,
    });
    visible = sort_entries(
        visible,
        ui.get_sort_field().as_str(),
        ui.get_sort_dir().as_str(),
    );
    let visible_paths = visible
        .iter()
        .map(|entry| entry.path.clone())
        .collect::<Vec<_>>();
    ui.set_selected_count(state.selected_paths.len() as i32);
    ui.set_has_multi_selection(state.selected_paths.len() > 1);
    ui.set_selected_archive_count(
        state
            .selected_paths
            .iter()
            .filter(|path| is_supported_archive(path))
            .count() as i32,
    );
    let ui_entries = visible
        .iter()
        .map(|entry| {
            let mut ui_entry = ui_entry(entry);
            ui_entry.selected = state.selected_paths.contains(&entry.path);
            ui_entry
        })
        .collect::<Vec<_>>();
    if let Some(model) = state.entry_model.as_ref() {
        sync_entry_model(model, &state.visible_paths, &visible_paths, ui_entries);
    } else {
        let model = Rc::new(VecModel::from(ui_entries));
        ui.set_entries(ModelRc::new(model.clone()));
        state.entry_model = Some(model);
    }
    state.visible_paths = visible_paths;
    if let Some(selected) = state.selected_path.as_ref() {
        if let Some(entry) = state.entries.iter().find(|entry| &entry.path == selected) {
            ui.set_selected_entry(ui_entry(entry));
            ui.set_has_selection(true);
            ui.set_selected_index(
                state
                    .visible_paths
                    .iter()
                    .position(|path| path == selected)
                    .and_then(|index| i32::try_from(index).ok())
                    .unwrap_or(-1),
            );
        } else {
            ui.set_has_selection(false);
            ui.set_selected_index(-1);
        }
    } else {
        ui.set_has_selection(false);
        ui.set_selected_index(-1);
    }
    let current_path = state.current_dir.to_string_lossy().into_owned();
    ui.set_current_path(current_path.clone().into());
    ui.set_home_path(home_dir().to_string_lossy().into_owned().into());
    ui.set_trash_path(trash_files_dir().to_string_lossy().into_owned().into());
    ui.set_is_trash(is_trash_directory(&state.current_dir));
    ui.set_tabs(ModelRc::new(VecModel::from(vec![UiTabItem {
        id: 0,
        label: state
            .current_dir
            .file_name()
            .unwrap_or_else(|| state.current_dir.as_os_str())
            .to_string_lossy()
            .into_owned()
            .into(),
        path: current_path.clone().into(),
        icon_kind: "folder".into(),
        active: true,
    }])));
    let mut crumbs = Vec::new();
    let mut crumb_path = PathBuf::new();
    for component in state.current_dir.components() {
        match component {
            Component::RootDir => crumb_path.push("/"),
            Component::Normal(name) => {
                crumb_path.push(name);
                crumbs.push(UiBreadcrumbItem {
                    label: name.to_string_lossy().into_owned().into(),
                    path: crumb_path.to_string_lossy().into_owned().into(),
                    show_folder: true,
                });
            }
            _ => {}
        }
    }
    ui.set_crumbs(ModelRc::new(VecModel::from(crumbs)));
    ui.set_can_back(state.history_index > 0);
    ui.set_can_forward(state.history_index + 1 < state.history.len());
    ui.set_status_message(status.into());
}

fn refresh_directory(ui: &MainWindow, state: &mut AppState, status: &str) {
    state.selected_path = None;
    state.selected_paths.clear();
    state.selection_anchor = None;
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

fn sync_entry_model(
    model: &VecModel<UiFileEntry>,
    previous_paths: &[PathBuf],
    visible_paths: &[PathBuf],
    entries: Vec<UiFileEntry>,
) {
    if previous_paths == visible_paths {
        for (index, entry) in entries.into_iter().enumerate() {
            model.set_row_data(index, entry);
        }
    } else {
        model.set_vec(entries);
    }
}

fn update_selection(
    ui: &MainWindow,
    state: &mut AppState,
    index: i32,
    additive: bool,
    range: bool,
) {
    let Some(path) = state.visible_paths.get(index as usize).cloned() else {
        return;
    };
    let Some((selected_paths, anchor)) = selection_after_click(
        &state.visible_paths,
        &state.selected_paths,
        state.selection_anchor.as_deref(),
        index as usize,
        additive,
        range,
    ) else {
        return;
    };
    state.selected_paths = selected_paths;
    state.selection_anchor = anchor;

    state.selected_path = if state.selected_paths.contains(&path) {
        Some(path)
    } else {
        state.selected_paths.last().cloned()
    };
    let status = format!("{} item(s) selected", state.selected_paths.len());
    set_view(ui, state, &status);
}

fn selection_after_click(
    visible_paths: &[PathBuf],
    current_selection: &[PathBuf],
    current_anchor: Option<&Path>,
    index: usize,
    additive: bool,
    range: bool,
) -> Option<(Vec<PathBuf>, Option<PathBuf>)> {
    let path = visible_paths.get(index)?.clone();
    let mut selected = current_selection.to_vec();
    let anchor = current_anchor.map(Path::to_path_buf);
    if range {
        let anchor_index = anchor
            .as_ref()
            .and_then(|anchor| {
                visible_paths
                    .iter()
                    .position(|candidate| candidate == anchor)
            })
            .unwrap_or(index);
        let range_paths = &visible_paths[anchor_index.min(index)..=anchor_index.max(index)];
        if additive {
            for path in range_paths {
                if !selected.contains(path) {
                    selected.push(path.clone());
                }
            }
        } else {
            selected = range_paths.to_vec();
        }
        Some((selected, anchor.or(Some(path))))
    } else if additive {
        if let Some(selected_index) = selected.iter().position(|selected| selected == &path) {
            selected.remove(selected_index);
        } else {
            selected.push(path.clone());
        }
        Some((selected, anchor.or(Some(path))))
    } else {
        Some((vec![path.clone()], Some(path)))
    }
}

fn select_all_visible(ui: &MainWindow, state: &mut AppState) {
    state.selected_paths = state.visible_paths.clone();
    state.selected_path = state.selected_paths.last().cloned();
    state.selection_anchor = state.selected_paths.first().cloned();
    let status = format!("Selected {} item(s)", state.selected_paths.len());
    set_view(ui, state, &status);
}

fn clear_selection(ui: &MainWindow, state: &mut AppState) {
    state.selected_path = None;
    state.selected_paths.clear();
    state.selection_anchor = None;
    set_view(ui, state, "Selection cleared");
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

fn validated_name(name: &str) -> Result<&Path, String> {
    let candidate = Path::new(name);
    if name.trim().is_empty()
        || candidate.components().count() != 1
        || !matches!(candidate.components().next(), Some(Component::Normal(_)))
    {
        return Err("Enter a single valid file or folder name.".to_owned());
    }
    Ok(candidate)
}

fn path_for_new_name(path: &Path, name: &str) -> Result<PathBuf, String> {
    let parent = path
        .parent()
        .ok_or_else(|| "Cannot rename this filesystem root.".to_owned())?;
    Ok(parent.join(validated_name(name)?))
}

fn create_named_directory(parent: &Path, name: &str) -> Result<PathBuf, String> {
    let target = parent.join(validated_name(name)?);
    if target.exists() || fs::symlink_metadata(&target).is_ok() {
        return Err(format!(
            "A file or folder already exists: {}",
            target.display()
        ));
    }
    fs::create_dir(&target)
        .map_err(|error| format!("Cannot create {}: {error}", target.display()))?;
    Ok(target)
}

fn create_named_file(parent: &Path, name: &str) -> Result<PathBuf, String> {
    let target = parent.join(validated_name(name)?);
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&target)
        .map_err(|error| format!("Cannot create {}: {error}", target.display()))?;
    Ok(target)
}

fn zip_entry_name(path: &Path) -> Result<String, String> {
    let name = path
        .components()
        .map(|component| component.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/");
    if name.is_empty() || name.starts_with('/') || name.split('/').any(|part| part == "..") {
        return Err(format!("Unsafe archive entry name: {}", path.display()));
    }
    Ok(name)
}

fn add_path_to_zip(
    writer: &mut ZipWriter<fs::File>,
    source: &Path,
    archive_name: &str,
) -> Result<(), String> {
    let metadata = fs::symlink_metadata(source)
        .map_err(|error| format!("Cannot inspect {}: {error}", source.display()))?;
    if metadata.file_type().is_symlink() {
        return Err(format!(
            "Cannot add symbolic links to an archive: {}",
            source.display()
        ));
    }

    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    if metadata.is_dir() {
        writer
            .add_directory(format!("{archive_name}/"), options)
            .map_err(|error| format!("Cannot add folder to ZIP: {error}"))?;
        for item in fs::read_dir(source)
            .map_err(|error| format!("Cannot read {}: {error}", source.display()))?
        {
            let item =
                item.map_err(|error| format!("Cannot inspect a directory entry: {error}"))?;
            let child_name = format!("{archive_name}/{}", item.file_name().to_string_lossy());
            add_path_to_zip(writer, &item.path(), &child_name)?;
        }
    } else if metadata.is_file() {
        writer
            .start_file(archive_name, options)
            .map_err(|error| format!("Cannot add file to ZIP: {error}"))?;
        let mut file = fs::File::open(source)
            .map_err(|error| format!("Cannot read {}: {error}", source.display()))?;
        io::copy(&mut file, writer)
            .map_err(|error| format!("Cannot compress {}: {error}", source.display()))?;
    } else {
        return Err(format!("Unsupported filesystem item: {}", source.display()));
    }
    Ok(())
}

fn archive_output_path(directory: &Path, selected: &[PathBuf]) -> Result<PathBuf, String> {
    let stem = if selected.len() == 1 {
        selected[0]
            .file_name()
            .ok_or_else(|| "Cannot archive a filesystem root.".to_owned())?
            .to_string_lossy()
            .into_owned()
    } else {
        "Archive".to_owned()
    };
    let base_name = format!("{stem}.zip");
    for suffix in 0.. {
        let name = if suffix == 0 {
            base_name.clone()
        } else {
            format!("{stem} ({suffix}).zip")
        };
        let candidate = directory.join(name);
        if !candidate.exists() && fs::symlink_metadata(&candidate).is_err() {
            return Ok(candidate);
        }
    }
    unreachable!()
}

fn create_zip_archive(directory: &Path, selected: &[PathBuf]) -> Result<PathBuf, String> {
    if selected.is_empty() {
        return Err("Select one or more items to compress.".to_owned());
    }
    for source in selected {
        if source.parent() != Some(directory) {
            return Err(format!(
                "Only items in the current folder can be compressed: {}",
                source.display()
            ));
        }
    }
    let output_path = archive_output_path(directory, selected)?;
    let output = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&output_path)
        .map_err(|error| format!("Cannot create {}: {error}", output_path.display()))?;
    let result = (|| {
        let mut writer = ZipWriter::new(output);
        for source in selected {
            let name = zip_entry_name(Path::new(
                source
                    .file_name()
                    .ok_or_else(|| "Cannot archive a filesystem root.".to_owned())?,
            ))?;
            add_path_to_zip(&mut writer, source, &name)?;
        }
        writer
            .finish()
            .map_err(|error| format!("Cannot finish ZIP archive: {error}"))?;
        Ok(())
    })();
    if let Err(error) = result {
        return match fs::remove_file(&output_path) {
            Ok(()) => Err(error),
            Err(cleanup_error) if cleanup_error.kind() == io::ErrorKind::NotFound => Err(error),
            Err(cleanup_error) => Err(format!(
                "{error}; could not remove partial archive {}: {cleanup_error}",
                output_path.display()
            )),
        };
    }
    Ok(output_path)
}

#[derive(Clone, Debug)]
struct ArchiveMember {
    path: PathBuf,
    is_directory: bool,
}

#[derive(Debug)]
struct PreparedArchive {
    archive_path: PathBuf,
    staging: PathBuf,
    members: Vec<ArchiveMember>,
}

#[derive(Debug)]
struct PendingPaste {
    sources: Vec<PathBuf>,
    cut: bool,
    destination: PathBuf,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ConflictPolicy {
    Overwrite,
    KeepBoth,
}

fn safe_archive_member_path(name: &str) -> Result<Option<PathBuf>, String> {
    let normalized = name.replace('\\', "/");
    if normalized.is_empty() || normalized.starts_with('/') {
        return Err(format!("Unsafe archive entry path: {name}"));
    }
    let mut path = PathBuf::new();
    let mut first_component = true;
    for component in Path::new(&normalized).components() {
        match component {
            Component::CurDir => {}
            Component::Normal(value) => {
                if first_component && value.to_string_lossy().contains(':') {
                    return Err(format!("Unsafe archive entry path: {name}"));
                }
                first_component = false;
                path.push(value);
            }
            _ => return Err(format!("Unsafe archive entry path: {name}")),
        }
    }
    if path.as_os_str().is_empty() {
        Ok(None)
    } else {
        Ok(Some(path))
    }
}

fn parse_7z_listing(listing: &str) -> Result<Vec<ArchiveMember>, String> {
    let listing = listing.replace("\r\n", "\n");
    let (_, entries) = listing
        .split_once("\n----------\n")
        .ok_or_else(|| "Archive listing has no entry section.".to_owned())?;
    let mut members = Vec::new();
    for record in entries.split("\n\n") {
        let mut path = None;
        let mut is_directory = false;
        let mut has_entry_metadata = false;
        let mut is_link = false;
        for line in record.lines() {
            if let Some(value) = line.strip_prefix("Path = ") {
                path = Some(value.to_owned());
            } else if let Some(value) = line.strip_prefix("Folder = ") {
                is_directory = value == "+";
                has_entry_metadata = true;
            } else if line.starts_with("Size = ") {
                has_entry_metadata = true;
            } else if line
                .strip_prefix("Symbolic Link = ")
                .is_some_and(|value| !value.is_empty())
                || line
                    .strip_prefix("Hard Link = ")
                    .is_some_and(|value| !value.is_empty())
            {
                is_link = true;
            } else if let Some(attributes) = line.strip_prefix("Attributes = ") {
                is_link |= attributes.trim_start().starts_with('l');
            }
        }
        let Some(path) = path.filter(|_| has_entry_metadata) else {
            continue;
        };
        if is_link {
            return Err(format!(
                "Archive links are not extracted for safety: {path}"
            ));
        }
        let Some(path) = safe_archive_member_path(&path)? else {
            continue;
        };
        if members
            .iter()
            .any(|member: &ArchiveMember| member.path == path)
        {
            return Err(format!(
                "Archive contains duplicate entry paths: {}",
                path.display()
            ));
        }
        members.push(ArchiveMember { path, is_directory });
    }
    if members.is_empty() {
        return Err("Archive contains no readable entries.".to_owned());
    }

    let entry_types = members
        .iter()
        .map(|member| (member.path.clone(), member.is_directory))
        .collect::<HashMap<_, _>>();
    for member in &members {
        let mut parent = member.path.parent();
        while let Some(path) = parent {
            if entry_types.get(path) == Some(&false) {
                return Err(format!(
                    "Archive file is also used as a parent folder: {}",
                    path.display()
                ));
            }
            parent = path.parent();
        }
    }
    Ok(members)
}

fn archive_members(archive_path: &Path) -> Result<Vec<ArchiveMember>, String> {
    let output = Command::new("7z")
        .arg("l")
        .arg("-slt")
        .arg(archive_path)
        .output()
        .map_err(|error| format!("Cannot start 7z to inspect the archive: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "Cannot inspect {}: {}",
            archive_path.display(),
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    let listing = String::from_utf8_lossy(&output.stdout);
    parse_7z_listing(&listing)
}

fn extract_7z_layer(archive_path: &Path, destination: &Path) -> Result<(), String> {
    let output = Command::new("7z")
        .arg("x")
        .arg("-y")
        .arg(format!("-o{}", destination.display()))
        .arg(archive_path)
        .output()
        .map_err(|error| format!("Cannot start 7z extraction: {error}"))?;
    if !output.status.success() {
        let detail = String::from_utf8_lossy(&output.stderr);
        let detail = if detail.trim().is_empty() {
            String::from_utf8_lossy(&output.stdout)
        } else {
            detail
        };
        return Err(format!(
            "Cannot extract {}: {}",
            archive_path.display(),
            detail.trim()
        ));
    }
    Ok(())
}

fn is_compressed_tar_wrapper(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            matches!(
                extension.to_ascii_lowercase().as_str(),
                "gz" | "gzip" | "bz" | "bz2" | "xz" | "txz" | "tbz" | "tbz2" | "tgz" | "zst"
            )
        })
}

fn archive_entry_types(members: &[ArchiveMember]) -> Result<HashMap<PathBuf, bool>, String> {
    let mut entry_types = HashMap::new();
    for member in members {
        entry_types.insert(member.path.clone(), member.is_directory);
        let mut parent = member.path.parent();
        while let Some(path) = parent.filter(|path| !path.as_os_str().is_empty()) {
            entry_types.entry(path.to_path_buf()).or_insert(true);
            parent = path.parent();
        }
    }
    if entry_types.iter().any(|(path, is_directory)| {
        !is_directory
            && entry_types
                .iter()
                .any(|(candidate, _)| candidate != path && candidate.starts_with(path))
    }) {
        return Err("Archive contains a file used as a parent folder.".to_owned());
    }
    Ok(entry_types)
}

fn archive_conflict_paths(
    directory: &Path,
    members: &[ArchiveMember],
) -> Result<Vec<PathBuf>, String> {
    let mut entries = archive_entry_types(members)?
        .into_keys()
        .collect::<Vec<_>>();
    entries.sort();
    let mut conflicts = Vec::new();
    for relative in entries {
        let target = directory.join(&relative);
        match fs::symlink_metadata(&target) {
            Ok(_) => conflicts.push(target),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => {
                return Err(format!(
                    "Cannot inspect extraction path {}: {error}",
                    target.display()
                ));
            }
        }
    }
    Ok(conflicts)
}

fn duplicate_archive_name(parent: &Path, name: &std::ffi::OsStr, is_directory: bool) -> PathBuf {
    let name = Path::new(name);
    let file_name = name
        .file_name()
        .unwrap_or(name.as_os_str())
        .to_string_lossy();
    let extension = if is_directory {
        None
    } else {
        name.extension()
            .map(|extension| extension.to_string_lossy())
    };
    let stem = if is_directory {
        file_name.into_owned()
    } else {
        name.file_stem()
            .unwrap_or(name.as_os_str())
            .to_string_lossy()
            .into_owned()
    };
    for suffix in 2.. {
        let candidate_name = match extension.as_deref() {
            Some(extension) if !extension.is_empty() => format!("{stem} ({suffix}).{extension}"),
            _ => format!("{stem} ({suffix})"),
        };
        let candidate = parent.join(candidate_name);
        if fs::symlink_metadata(&candidate).is_err() {
            return candidate;
        }
    }
    unreachable!()
}

fn resolve_archive_destinations(
    directory: &Path,
    members: &[ArchiveMember],
    policy: ConflictPolicy,
) -> Result<(HashMap<PathBuf, PathBuf>, HashMap<PathBuf, bool>), String> {
    let entry_types = archive_entry_types(members)?;
    let mut directories = entry_types
        .iter()
        .filter_map(|(path, is_directory)| is_directory.then_some(path.clone()))
        .collect::<Vec<_>>();
    directories.sort_by_key(|path| (path.components().count(), path.clone()));
    let mut destinations = HashMap::new();
    let mut occupied = HashSet::new();

    for relative in &directories {
        let parent = relative.parent().unwrap_or_else(|| Path::new(""));
        let mapped_parent = destinations
            .get(parent)
            .cloned()
            .unwrap_or_else(|| parent.to_path_buf());
        let name = relative
            .file_name()
            .ok_or_else(|| format!("Invalid archive folder path: {}", relative.display()))?;
        let mut candidate = mapped_parent.join(name);
        let original_target = directory.join(&candidate);
        let exists = fs::symlink_metadata(&original_target).is_ok();
        let is_allocated = occupied.contains(&candidate);
        if policy == ConflictPolicy::KeepBoth && (exists || is_allocated) {
            candidate = duplicate_archive_name(&mapped_parent, name, true);
            while occupied.contains(&candidate) {
                candidate = duplicate_archive_name(
                    &mapped_parent,
                    candidate.file_name().unwrap_or(name),
                    true,
                );
            }
        }
        occupied.insert(candidate.clone());
        destinations.insert(relative.clone(), candidate);
    }

    for (relative, is_directory) in &entry_types {
        if *is_directory {
            continue;
        }
        let parent = relative.parent().unwrap_or_else(|| Path::new(""));
        let mapped_parent = destinations
            .get(parent)
            .cloned()
            .unwrap_or_else(|| parent.to_path_buf());
        let name = relative
            .file_name()
            .ok_or_else(|| format!("Invalid archive file path: {}", relative.display()))?;
        let mut candidate = mapped_parent.join(name);
        let target = directory.join(&candidate);
        if policy == ConflictPolicy::KeepBoth
            && (fs::symlink_metadata(&target).is_ok() || occupied.contains(&candidate))
        {
            candidate = duplicate_archive_name(&mapped_parent, name, false);
            while occupied.contains(&candidate) {
                candidate = duplicate_archive_name(
                    &mapped_parent,
                    candidate.file_name().unwrap_or(name),
                    false,
                );
            }
        }
        occupied.insert(candidate.clone());
        destinations.insert(relative.clone(), candidate);
    }
    Ok((destinations, entry_types))
}

fn unique_staging_directory() -> Result<PathBuf, String> {
    let base = std::env::temp_dir();
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|error| format!("System clock error: {error}"))?
        .as_nanos();
    for suffix in 0..100u32 {
        let candidate = base.join(format!(
            "flowork-files-extract-{}-{nonce}-{suffix}",
            std::process::id()
        ));
        match fs::create_dir(&candidate) {
            Ok(()) => return Ok(candidate),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => {
                return Err(format!(
                    "Cannot create temporary extraction folder {}: {error}",
                    candidate.display()
                ));
            }
        }
    }
    Err("Cannot allocate a unique temporary extraction folder.".to_owned())
}

fn nested_archive_staging_directory(
    staging: &Path,
    members: &[ArchiveMember],
) -> Result<PathBuf, String> {
    for suffix in 0..100u32 {
        let name = format!(".flowork-inner-archive-{}-{suffix}", std::process::id());
        let relative = PathBuf::from(&name);
        if members
            .iter()
            .any(|member| member.path.starts_with(&relative))
        {
            continue;
        }
        let candidate = staging.join(relative);
        match fs::create_dir(&candidate) {
            Ok(()) => return Ok(candidate),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => {
                return Err(format!(
                    "Cannot stage compressed archive data {}: {error}",
                    candidate.display()
                ));
            }
        }
    }
    Err("Cannot allocate a nested archive staging folder.".to_owned())
}

fn ensure_extraction_directory(
    root: &Path,
    relative: &Path,
    created_directories: &mut Vec<PathBuf>,
) -> Result<(), String> {
    let mut current = root.to_path_buf();
    for component in relative.components() {
        let Component::Normal(name) = component else {
            return Err(format!(
                "Unsafe extraction folder path: {}",
                relative.display()
            ));
        };
        current.push(name);
        match fs::symlink_metadata(&current) {
            Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_dir() => {
                return Err(format!(
                    "Extraction path is not a safe folder: {}",
                    current.display()
                ));
            }
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                fs::create_dir(&current)
                    .map_err(|error| format!("Cannot create {}: {error}", current.display()))?;
                created_directories.push(current.clone());
            }
            Err(error) => {
                return Err(format!("Cannot inspect {}: {error}", current.display()));
            }
        }
    }
    Ok(())
}

fn install_staged_archive(
    staging: &Path,
    directory: &Path,
    members: &[ArchiveMember],
    policy: ConflictPolicy,
) -> Result<(), String> {
    let (destinations, entry_types) = resolve_archive_destinations(directory, members, policy)?;
    let mut created_directories = Vec::new();
    let mut created_files = Vec::new();
    let backup_root = if policy == ConflictPolicy::Overwrite {
        Some(unique_staging_directory()?)
    } else {
        None
    };
    let mut backups = Vec::new();
    let extraction = (|| {
        let mut entries = entry_types
            .iter()
            .map(|(relative, is_directory)| (relative.clone(), *is_directory))
            .collect::<Vec<_>>();
        entries.sort_by_key(|(relative, _)| (relative.components().count(), relative.clone()));
        for (index, (relative, is_directory)) in entries.iter().enumerate() {
            let target = directory.join(
                destinations
                    .get(relative)
                    .ok_or_else(|| format!("No destination for {}", relative.display()))?,
            );
            let metadata = match fs::symlink_metadata(&target) {
                Ok(metadata) => Some(metadata),
                Err(error) if error.kind() == io::ErrorKind::NotFound => None,
                Err(error) => {
                    return Err(format!("Cannot inspect {}: {error}", target.display()));
                }
            };
            let replace_existing = metadata.as_ref().is_some_and(|metadata| {
                metadata.file_type().is_symlink()
                    || if *is_directory {
                        !metadata.is_dir()
                    } else {
                        true
                    }
            });
            if replace_existing {
                let backup = backup_root
                    .as_ref()
                    .ok_or_else(|| "Archive conflict was not resolved.".to_owned())?
                    .join(index.to_string());
                fs::rename(&target, &backup).map_err(|error| {
                    format!(
                        "Cannot move existing item {} before overwrite: {error}",
                        target.display()
                    )
                })?;
                backups.push((backup, target));
            }
        }

        let mut directories = entry_types
            .iter()
            .filter_map(|(relative, is_directory)| is_directory.then_some(relative.clone()))
            .collect::<Vec<_>>();
        directories.sort_by_key(|path| (path.components().count(), path.clone()));
        for relative in directories {
            let target = destinations
                .get(&relative)
                .ok_or_else(|| format!("No destination for {}", relative.display()))?;
            ensure_extraction_directory(directory, target, &mut created_directories)?;
        }

        for member in members.iter().filter(|member| !member.is_directory) {
            let source = staging.join(&member.path);
            let source_metadata = fs::symlink_metadata(&source).map_err(|error| {
                format!("Cannot inspect staged file {}: {error}", source.display())
            })?;
            if source_metadata.file_type().is_symlink() || !source_metadata.is_file() {
                return Err(format!(
                    "Archive entry is not a regular file: {}",
                    member.path.display()
                ));
            }
            let destination = directory.join(
                destinations
                    .get(&member.path)
                    .ok_or_else(|| format!("No destination for {}", member.path.display()))?,
            );
            let mut input = fs::File::open(&source)
                .map_err(|error| format!("Cannot read {}: {error}", source.display()))?;
            let mut output = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&destination)
                .map_err(|error| format!("Cannot create {}: {error}", destination.display()))?;
            created_files.push(destination.clone());
            io::copy(&mut input, &mut output)
                .map_err(|error| format!("Cannot extract {}: {error}", destination.display()))?;
        }
        Ok(())
    })();
    if let Err(error) = extraction {
        let mut cleanup_errors = Vec::new();
        for path in created_files.iter().rev() {
            if let Err(cleanup_error) = fs::remove_file(path) {
                cleanup_errors.push(format!("{}: {cleanup_error}", path.display()));
            }
        }
        for path in created_directories.iter().rev() {
            if let Err(cleanup_error) = fs::remove_dir(path) {
                cleanup_errors.push(format!("{}: {cleanup_error}", path.display()));
            }
        }
        for (backup, original) in backups.iter().rev() {
            if let Err(restore_error) = fs::rename(backup, original) {
                cleanup_errors.push(format!(
                    "could not restore {} from {}: {restore_error}",
                    original.display(),
                    backup.display()
                ));
            }
        }
        if let Some(backup_root) = backup_root.as_ref() {
            if let Err(cleanup_error) = fs::remove_dir_all(backup_root) {
                cleanup_errors.push(format!("{}: {cleanup_error}", backup_root.display()));
            }
        }
        if cleanup_errors.is_empty() {
            return Err(error);
        }
        return Err(format!(
            "{error}; could not clean partial extraction: {}",
            cleanup_errors.join("; ")
        ));
    }
    if let Some(backup_root) = backup_root {
        fs::remove_dir_all(&backup_root).map_err(|error| {
            format!(
                "Archive extracted, but overwrite backups {} could not be removed: {error}",
                backup_root.display()
            )
        })?;
    }
    Ok(())
}

fn prepare_archive(archive_path: &Path) -> Result<PreparedArchive, String> {
    let archive_path = archive_path
        .canonicalize()
        .map_err(|error| format!("Cannot resolve {}: {error}", archive_path.display()))?;
    if !is_supported_archive(&archive_path) {
        return Err(format!(
            "Unsupported archive format: {}",
            archive_path.display()
        ));
    }
    let mut members = archive_members(&archive_path)?;
    let staging = unique_staging_directory()?;
    let extraction = (|| {
        let mut current_archive = archive_path.clone();
        loop {
            extract_7z_layer(&current_archive, &staging)?;
            let is_wrapped_tar = is_compressed_tar_wrapper(&current_archive)
                && members.len() == 1
                && !members[0].is_directory
                && members[0]
                    .path
                    .extension()
                    .and_then(|extension| extension.to_str())
                    .is_some_and(|extension| extension.eq_ignore_ascii_case("tar"))
                && members[0].path.components().count() == 1;
            if !is_wrapped_tar {
                break;
            }

            let nested_archive = staging.join(&members[0].path);
            let nested_metadata = fs::symlink_metadata(&nested_archive).map_err(|error| {
                format!(
                    "Cannot inspect compressed TAR payload {}: {error}",
                    nested_archive.display()
                )
            })?;
            if nested_metadata.file_type().is_symlink() || !nested_metadata.is_file() {
                return Err(format!(
                    "Compressed TAR payload is not a regular file: {}",
                    nested_archive.display()
                ));
            }
            members = archive_members(&nested_archive)?;
            let nested_directory = nested_archive_staging_directory(&staging, &members)?;
            let moved_archive = nested_directory.join(
                nested_archive
                    .file_name()
                    .ok_or_else(|| "Compressed TAR payload has no file name.".to_owned())?,
            );
            fs::rename(&nested_archive, &moved_archive).map_err(|error| {
                format!(
                    "Cannot prepare compressed TAR payload {}: {error}",
                    nested_archive.display()
                )
            })?;
            current_archive = moved_archive;
        }
        archive_entry_types(&members)?;
        Ok(PreparedArchive {
            archive_path: archive_path.clone(),
            staging: staging.clone(),
            members,
        })
    })();
    match extraction {
        Ok(prepared) => Ok(prepared),
        Err(error) => {
            if let Err(cleanup_error) = fs::remove_dir_all(&staging) {
                return Err(format!(
                    "{error}; temporary data {} could not be removed: {cleanup_error}",
                    staging.display()
                ));
            }
            Err(error)
        }
    }
}

fn discard_prepared_archive(prepared: PreparedArchive) -> Result<(), String> {
    fs::remove_dir_all(&prepared.staging).map_err(|error| {
        format!(
            "Cannot remove temporary extraction data for {} at {}: {error}",
            prepared.archive_path.display(),
            prepared.staging.display()
        )
    })
}

fn extract_prepared_archive(
    prepared: PreparedArchive,
    directory: &Path,
    policy: ConflictPolicy,
) -> Result<PathBuf, String> {
    let result = install_staged_archive(&prepared.staging, directory, &prepared.members, policy);
    let cleanup = discard_prepared_archive(prepared);
    match (result, cleanup) {
        (Ok(()), Ok(())) => Ok(directory.to_path_buf()),
        (Err(error), Ok(())) => Err(error),
        (Ok(()), Err(error)) => Err(format!(
            "Archive extracted, but temporary data cleanup failed: {error}"
        )),
        (Err(error), Err(cleanup_error)) => Err(format!("{error}; {cleanup_error}")),
    }
}

fn discard_prepared_archives(archives: Vec<PreparedArchive>) -> Result<(), String> {
    let mut failures = Vec::new();
    for archive in archives {
        if let Err(error) = discard_prepared_archive(archive) {
            failures.push(error);
        }
    }
    if failures.is_empty() {
        Ok(())
    } else {
        Err(failures.join("; "))
    }
}

fn extract_prepared_archives(
    archives: Vec<PreparedArchive>,
    directory: &Path,
    policy: ConflictPolicy,
) -> Result<String, String> {
    let total = archives.len();
    let mut completed = 0;
    let mut pending = archives.into_iter();
    while let Some(archive) = pending.next() {
        if let Err(error) = extract_prepared_archive(archive, directory, policy) {
            let cleanup = discard_prepared_archives(pending.collect());
            return match (completed, cleanup) {
                (0, Ok(())) => Err(error),
                (count, Ok(())) => Err(format!(
                    "Extracted {count}/{total} archives; stopped: {error}"
                )),
                (_, Err(cleanup_error)) => Err(format!(
                    "Extracted {completed}/{total} archives; stopped: {error}; {cleanup_error}"
                )),
            };
        }
        completed += 1;
    }
    Ok(format!("Extracted {completed} archive(s) here"))
}

fn begin_archive_extraction(
    ui: &MainWindow,
    state: &mut AppState,
    archives: &[PathBuf],
    directory: &Path,
) {
    if is_trash_directory(directory) {
        show_error(ui, "Archives cannot be extracted in Trash.".to_owned());
        return;
    }
    if archives.is_empty() {
        show_error(
            ui,
            "Select one or more supported archives first.".to_owned(),
        );
        return;
    }

    let mut prepared = Vec::new();
    let mut conflicts = HashSet::new();
    let mut planned_targets = HashSet::new();
    for archive in archives {
        let plan = match prepare_archive(archive) {
            Ok(plan) => plan,
            Err(error) => {
                let cleanup = discard_prepared_archives(prepared);
                show_error(
                    ui,
                    match cleanup {
                        Ok(()) => error,
                        Err(cleanup_error) => format!("{error}; {cleanup_error}"),
                    },
                );
                return;
            }
        };
        match archive_conflict_paths(directory, &plan.members) {
            Ok(paths) => conflicts.extend(paths),
            Err(error) => {
                prepared.push(plan);
                let cleanup = discard_prepared_archives(prepared);
                show_error(
                    ui,
                    match cleanup {
                        Ok(()) => error,
                        Err(cleanup_error) => format!("{error}; {cleanup_error}"),
                    },
                );
                return;
            }
        }
        match archive_entry_types(&plan.members) {
            Ok(entries) => {
                for relative in entries.into_keys() {
                    let target = directory.join(relative);
                    if !planned_targets.insert(target.clone()) {
                        conflicts.insert(target);
                    }
                }
            }
            Err(error) => {
                prepared.push(plan);
                let cleanup = discard_prepared_archives(prepared);
                show_error(
                    ui,
                    match cleanup {
                        Ok(()) => error,
                        Err(cleanup_error) => format!("{error}; {cleanup_error}"),
                    },
                );
                return;
            }
        }
        prepared.push(plan);
    }

    if !conflicts.is_empty() {
        ui.set_archive_conflict_message(
            format!(
                "{} item(s) already exist in this folder. Choose whether to replace them or keep both; duplicates get a (2), (3), etc. suffix.",
                conflicts.len()
            )
            .into(),
        );
        state.pending_archives = prepared;
        state.pending_extract_directory = Some(directory.to_path_buf());
        ui.set_archive_conflict_dialog_open(true);
        return;
    }

    match extract_prepared_archives(prepared, directory, ConflictPolicy::Overwrite) {
        Ok(status) => refresh_directory(ui, state, &status),
        Err(error) => {
            refresh_directory(ui, state, "Refreshed after incomplete extraction");
            show_error(ui, error);
        }
    }
}

fn begin_paste(
    ui: &MainWindow,
    state: &mut AppState,
    sources: Vec<PathBuf>,
    cut: bool,
    destination: PathBuf,
) {
    if is_trash_directory(&destination) {
        show_error(ui, "Cannot paste items into Trash.".to_owned());
        return;
    }

    match paste_conflict_paths(&sources, cut, &destination) {
        Ok(conflicts) if !conflicts.is_empty() => {
            let mut message = format!(
                "{} destination item(s) already exist. Choose Overwrite, Duplicate, or Cancel.",
                conflicts.len()
            );
            for path in conflicts.iter().take(4) {
                message.push_str(&format!("\n{}", path.display()));
            }
            if conflicts.len() > 4 {
                message.push_str(&format!("\n…and {} more", conflicts.len() - 4));
            }
            state.pending_paste = Some(PendingPaste {
                sources,
                cut,
                destination,
            });
            ui.set_paste_conflict_message(message.into());
            ui.set_paste_conflict_dialog_open(true);
        }
        Ok(_) => match paste_items(&sources, cut, &destination, ConflictPolicy::Overwrite) {
            Ok(status) => {
                if cut {
                    state.clipboard = None;
                }
                refresh_directory(ui, state, &status);
            }
            Err(error) => {
                refresh_directory(ui, state, "Refreshed after incomplete paste");
                show_error(ui, error);
            }
        },
        Err(error) => show_error(ui, error),
    }
}

fn paste_destination(
    current_dir: &Path,
    selected_paths: &[PathBuf],
    selected_path: Option<&Path>,
    sources: &[PathBuf],
) -> PathBuf {
    if selected_paths.len() != 1 {
        return current_dir.to_path_buf();
    }
    let Some(destination) = selected_path.filter(|path| path.is_dir()) else {
        return current_dir.to_path_buf();
    };

    let destination_is_source_or_nested = sources.iter().any(|source| {
        if destination == source || destination.starts_with(source) {
            return true;
        }
        match (source.canonicalize(), destination.canonicalize()) {
            (Ok(source), Ok(destination)) => destination.starts_with(source),
            _ => false,
        }
    });

    if destination_is_source_or_nested {
        current_dir.to_path_buf()
    } else {
        destination.to_path_buf()
    }
}

fn clipboard_snapshot(state: &RefCell<AppState>) -> Option<(Vec<PathBuf>, bool)> {
    state.borrow().clipboard.clone()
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

fn paste_conflict_paths(
    sources: &[PathBuf],
    cut: bool,
    destination: &Path,
) -> Result<Vec<PathBuf>, String> {
    let mut conflicts = Vec::new();
    for source in sources {
        let name = source
            .file_name()
            .ok_or_else(|| format!("Cannot paste filesystem root: {}", source.display()))?;
        let target = destination.join(name);
        if cut && source == &target {
            continue;
        }
        match fs::symlink_metadata(&target) {
            Ok(_) => conflicts.push(target),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => {
                return Err(format!(
                    "Cannot inspect paste destination {}: {error}",
                    target.display()
                ));
            }
        }
    }
    Ok(conflicts)
}

fn unique_paste_duplicate(
    parent: &Path,
    name: &std::ffi::OsStr,
    is_directory: bool,
    reserved: &HashSet<PathBuf>,
) -> Result<PathBuf, String> {
    let path = Path::new(name);
    let file_name = path.file_name().unwrap_or(name).to_string_lossy();
    let extension = if is_directory {
        None
    } else {
        path.extension()
            .map(|extension| extension.to_string_lossy())
    };
    let stem = if is_directory {
        file_name.into_owned()
    } else {
        path.file_stem()
            .unwrap_or(name)
            .to_string_lossy()
            .into_owned()
    };

    for suffix in 2.. {
        let duplicate_name = match extension.as_deref() {
            Some(extension) if !extension.is_empty() => format!("{stem} ({suffix}).{extension}"),
            _ => format!("{stem} ({suffix})"),
        };
        let candidate = parent.join(duplicate_name);
        if reserved.contains(&candidate) {
            continue;
        }
        match fs::symlink_metadata(&candidate) {
            Ok(_) => continue,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(candidate),
            Err(error) => {
                return Err(format!(
                    "Cannot inspect duplicate destination {}: {error}",
                    candidate.display()
                ));
            }
        }
    }
    unreachable!()
}

fn unique_paste_staging_directory(parent: &Path) -> Result<PathBuf, String> {
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|error| format!("System clock is invalid: {error}"))?
        .as_nanos();
    for attempt in 0.. {
        let staging = parent.join(format!(
            ".flowork-paste-{}-{nonce}-{attempt}",
            std::process::id()
        ));
        match fs::create_dir(&staging) {
            Ok(()) => return Ok(staging),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => {
                return Err(format!(
                    "Cannot create paste staging directory {}: {error}",
                    staging.display()
                ));
            }
        }
    }
    unreachable!()
}

fn remove_paste_item(path: &Path) -> Result<(), String> {
    let metadata = fs::symlink_metadata(path)
        .map_err(|error| format!("Cannot inspect {}: {error}", path.display()))?;
    let result = if metadata.is_dir() && !metadata.file_type().is_symlink() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    };
    result.map_err(|error| format!("Cannot remove {}: {error}", path.display()))
}

fn paste_one_item(
    source: &Path,
    target: &Path,
    destination: &Path,
    cut: bool,
    overwrite: bool,
) -> Result<(), String> {
    let target_parent = target
        .parent()
        .ok_or_else(|| "Cannot paste to a filesystem root.".to_owned())?;
    let staging = unique_paste_staging_directory(target_parent)?;
    let staged_item = staging.join("new-item");
    let backup = staging.join("replaced-item");

    let prepare = if cut {
        move_item(source, &staged_item, destination)
    } else {
        copy_item(source, &staged_item)
    };
    if let Err(error) = prepare {
        if staged_item.exists() || fs::symlink_metadata(&staged_item).is_ok() {
            return Err(format!(
                "{error}; staged data was preserved at {}",
                staging.display()
            ));
        }
        fs::remove_dir(&staging).map_err(|cleanup| {
            format!(
                "{error}; cannot clean paste staging directory {}: {cleanup}",
                staging.display()
            )
        })?;
        return Err(error);
    }

    let target_exists = match fs::symlink_metadata(target) {
        Ok(_) => true,
        Err(error) if error.kind() == io::ErrorKind::NotFound => false,
        Err(error) => {
            if cut {
                let source_parent = source.parent().unwrap_or(target_parent);
                let restore_source = move_item(&staged_item, source, source_parent);
                let cleanup = fs::remove_dir(&staging);
                return Err(match (restore_source, cleanup) {
                    (Ok(()), Ok(())) => {
                        format!("Cannot inspect paste destination {}: {error}", target.display())
                    }
                    (restore, cleanup) => format!(
                        "Cannot inspect paste destination {}: {error}; source restore: {}; staging cleanup: {}",
                        target.display(),
                        restore.err().unwrap_or_else(|| "ok".to_owned()),
                        cleanup.err().map(|error| error.to_string()).unwrap_or_else(|| "ok".to_owned())
                    ),
                });
            }
            let cleanup = remove_paste_item(&staged_item);
            let remove_staging = fs::remove_dir(&staging);
            return Err(format!(
                "Cannot inspect paste destination {}: {error}; staged item cleanup: {}; staging cleanup: {}",
                target.display(),
                cleanup.err().unwrap_or_else(|| "ok".to_owned()),
                remove_staging.err().map(|error| error.to_string()).unwrap_or_else(|| "ok".to_owned())
            ));
        }
    };
    if target_exists && !overwrite {
        let cleanup = if cut {
            move_item(
                &staged_item,
                source,
                source.parent().unwrap_or(target_parent),
            )
        } else {
            remove_paste_item(&staged_item)
        };
        let remove_staging = fs::remove_dir(&staging);
        return Err(format!(
            "Paste destination already exists: {}; staged source cleanup: {}; staging cleanup: {}",
            target.display(),
            cleanup.err().unwrap_or_else(|| "ok".to_owned()),
            remove_staging
                .err()
                .map(|error| error.to_string())
                .unwrap_or_else(|| "ok".to_owned())
        ));
    }
    if target_exists {
        if let Err(error) = fs::rename(target, &backup) {
            let restore_source = if cut {
                move_item(
                    &staged_item,
                    source,
                    source.parent().unwrap_or(target_parent),
                )
            } else {
                remove_paste_item(&staged_item)
            };
            let cleanup = fs::remove_dir(&staging);
            return Err(format!(
                "Cannot preserve existing destination {}: {error}; source restore: {}; staging cleanup: {}",
                target.display(),
                restore_source.err().unwrap_or_else(|| "ok".to_owned()),
                cleanup.err().map(|error| error.to_string()).unwrap_or_else(|| "ok".to_owned())
            ));
        }
    }

    if let Err(error) = fs::rename(&staged_item, target) {
        let restore_target = if target_exists {
            fs::rename(&backup, target)
        } else {
            Ok(())
        };
        let restore_source = if cut {
            move_item(
                &staged_item,
                source,
                source.parent().unwrap_or(target_parent),
            )
        } else {
            remove_paste_item(&staged_item)
        };
        let cleanup = fs::remove_dir(&staging);
        return Err(format!(
            "Cannot install pasted item {}: {error}; previous destination restore: {}; source restore: {}; staging cleanup: {}",
            target.display(),
            restore_target.err().map(|error| error.to_string()).unwrap_or_else(|| "ok".to_owned()),
            restore_source.err().map(|error| error.to_string()).unwrap_or_else(|| "ok".to_owned()),
            cleanup.err().map(|error| error.to_string()).unwrap_or_else(|| "ok".to_owned())
        ));
    }

    if target_exists {
        remove_paste_item(&backup).map_err(|error| {
            format!(
                "Paste succeeded at {}, but the replaced item remains at {}: {error}",
                target.display(),
                backup.display()
            )
        })?;
    }
    fs::remove_dir(&staging).map_err(|error| {
        format!(
            "Paste succeeded at {}, but cannot remove staging directory {}: {error}",
            target.display(),
            staging.display()
        )
    })?;
    Ok(())
}

fn paste_items(
    sources: &[PathBuf],
    cut: bool,
    destination: &Path,
    policy: ConflictPolicy,
) -> Result<String, String> {
    let mut reserved = HashSet::new();
    let mut completed = 0;
    for source in sources {
        let name = source
            .file_name()
            .ok_or_else(|| format!("Cannot paste filesystem root: {}", source.display()))?;
        let mut target = destination.join(name);
        if cut && source == &target {
            completed += 1;
            continue;
        }

        let mut target_exists = match fs::symlink_metadata(&target) {
            Ok(_) => true,
            Err(error) if error.kind() == io::ErrorKind::NotFound => false,
            Err(error) => {
                return Err(format!(
                    "Cannot inspect paste destination {}: {error}",
                    target.display()
                ));
            }
        };
        if (policy == ConflictPolicy::KeepBoth && target_exists)
            || reserved.contains(&target)
            || (!cut && source == &target)
        {
            let metadata = fs::symlink_metadata(source)
                .map_err(|error| format!("Cannot inspect {}: {error}", source.display()))?;
            target = unique_paste_duplicate(
                destination,
                name,
                metadata.is_dir() && !metadata.file_type().is_symlink(),
                &reserved,
            )?;
            target_exists = false;
        }
        reserved.insert(target.clone());

        if let Err(error) = paste_one_item(
            source,
            &target,
            destination,
            cut,
            policy == ConflictPolicy::Overwrite && target_exists,
        ) {
            return Err(if completed == 0 {
                error
            } else {
                format!(
                    "Pasted {completed}/{} item(s); stopped: {error}",
                    sources.len()
                )
            });
        }
        completed += 1;
    }
    Ok(format!("Pasted {completed} item(s)"))
}

fn content_type(path: &Path) -> Result<String, String> {
    let output = Command::new("gio")
        .args(["info", "-a", "standard::content-type"])
        .arg(path)
        .output()
        .map_err(|error| {
            format!(
                "Cannot detect the file type for {}: {error}",
                path.display()
            )
        })?;
    if !output.status.success() {
        return Err(format!(
            "Cannot detect the file type for {}: {}",
            path.display(),
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .find_map(|line| {
            line.trim()
                .strip_prefix("standard::content-type: ")
                .map(str::to_owned)
        })
        .filter(|content_type| !content_type.is_empty())
        .ok_or_else(|| format!("GIO did not report a MIME type for {}.", path.display()))
}

fn open_path(path: &Path) -> Result<(), String> {
    let mime_type = content_type(path)?;
    let output = Command::new("gio")
        .arg("open")
        .arg(path)
        .output()
        .map_err(|error| {
            format!(
                "Cannot start the default application for {} ({mime_type}): {error}",
                path.display()
            )
        })?;
    if !output.status.success() {
        let detail = String::from_utf8_lossy(&output.stderr);
        let detail = if detail.trim().is_empty() {
            format!("GIO exited with {}", output.status)
        } else {
            detail.trim().to_owned()
        };
        return Err(format!(
            "Cannot open {} ({mime_type}): {detail}. Check that a default application is registered for this file type.",
            path.display()
        ));
    }
    Ok(())
}

fn move_to_trash(path: &Path) -> Result<(), String> {
    ensure_trash_directories()?;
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

fn permanently_delete(path: &Path) -> Result<(), String> {
    let metadata = fs::symlink_metadata(path)
        .map_err(|error| format!("Cannot inspect {}: {error}", path.display()))?;
    let result = if metadata.is_dir() && !metadata.file_type().is_symlink() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    };
    result.map_err(|error| format!("Cannot permanently delete {}: {error}", path.display()))?;
    remove_trash_metadata(path)
}

fn trash_info_path(path: &Path, files_dir: &Path) -> Result<PathBuf, String> {
    let file_name = path
        .file_name()
        .ok_or_else(|| "Cannot access Trash metadata for a filesystem root.".to_owned())?;
    let mut info_name = file_name.to_os_string();
    info_name.push(".trashinfo");
    files_dir
        .parent()
        .map(|trash_dir| trash_dir.join("info").join(info_name))
        .ok_or_else(|| "Invalid Trash directory.".to_owned())
}

fn remove_trash_metadata(path: &Path) -> Result<(), String> {
    let files_dir = trash_files_dir();
    if !path.parent().is_some_and(is_trash_directory) {
        return Ok(());
    }
    let info_path = trash_info_path(path, &files_dir)?;
    match fs::remove_file(&info_path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!(
            "Deleted {} but could not remove Trash metadata {}: {error}",
            path.display(),
            info_path.display()
        )),
    }
}

fn restore_from_trash(path: &Path) -> Result<PathBuf, String> {
    restore_from_trash_at(path, &trash_files_dir())
}

fn restore_from_trash_at(path: &Path, files_dir: &Path) -> Result<PathBuf, String> {
    if !path
        .parent()
        .is_some_and(|parent| same_path(parent, files_dir))
    {
        return Err("The selected item is not in this Trash.".to_owned());
    }
    let info_path = trash_info_path(path, files_dir)?;
    let info = fs::read_to_string(&info_path)
        .map_err(|error| format!("Cannot read {}: {error}", info_path.display()))?;
    let encoded_path = info
        .lines()
        .find_map(|line| line.strip_prefix("Path=").map(str::trim))
        .ok_or_else(|| {
            format!(
                "Trash metadata has no original path: {}",
                info_path.display()
            )
        })?;
    let target = decode_file_uri(&format!("file://{encoded_path}"))?;
    if target.exists() || fs::symlink_metadata(&target).is_ok() {
        return Err(format!(
            "Cannot restore; destination already exists: {}",
            target.display()
        ));
    }
    if !target.parent().is_some_and(Path::is_dir) {
        return Err(format!(
            "Cannot restore; original parent folder is unavailable: {}",
            target.display()
        ));
    }
    let target_parent = target
        .parent()
        .ok_or_else(|| "Cannot restore to a filesystem root.".to_owned())?;
    move_item(path, &target, target_parent)
        .map_err(|error| format!("Cannot restore {}: {error}", target.display()))?;
    if let Err(error) = fs::remove_file(&info_path) {
        return Err(format!(
            "Restored {} but could not remove Trash metadata {}: {error}",
            target.display(),
            info_path.display()
        ));
    }
    Ok(target)
}

fn show_error(ui: &MainWindow, error: String) {
    eprintln!("[Flowork Files] {error}");
    ui.set_status_message(error.into());
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    if args.iter().any(|arg| arg == "--portal") {
        return portal::run();
    }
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
                let path = match path.as_str() {
                    "home" | "desktop" | "documents" | "downloads" | "music" | "pictures"
                    | "videos" | "trash" | "computer" | "media" => resolve_location(path.as_str()),
                    _ => {
                        let current_dir = state.borrow().current_dir.clone();
                        resolve_navigation_path(path.as_str(), &current_dir)
                    }
                };
                let path = match path {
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
                match resolve_location(location.as_str()) {
                    Ok(path) => navigate_to(&ui, &mut state.borrow_mut(), path, true),
                    Err(error) => show_error(&ui, error),
                }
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
        ui.on_entry_selected(move |index, additive, range| {
            if let Some(ui) = ui_weak.upgrade() {
                update_selection(&ui, &mut state.borrow_mut(), index, additive, range);
            }
        });
    }
    {
        let ui_weak = ui.as_weak();
        let state = state.clone();
        ui.on_select_all_requested(move || {
            if let Some(ui) = ui_weak.upgrade() {
                select_all_visible(&ui, &mut state.borrow_mut());
            }
        });
    }
    {
        let ui_weak = ui.as_weak();
        let state = state.clone();
        ui.on_clear_selection_requested(move || {
            if let Some(ui) = ui_weak.upgrade() {
                clear_selection(&ui, &mut state.borrow_mut());
            }
        });
    }
    {
        let ui_weak = ui.as_weak();
        let state = state.clone();
        ui.on_archive_conflict_requested(move |choice| {
            let Some(ui) = ui_weak.upgrade() else {
                return;
            };
            ui.set_archive_conflict_dialog_open(false);
            let (archives, directory) = {
                let mut state = state.borrow_mut();
                (
                    std::mem::take(&mut state.pending_archives),
                    state.pending_extract_directory.take(),
                )
            };
            let Some(directory) = directory else {
                show_error(&ui, "No pending archive extraction.".to_owned());
                return;
            };
            match choice.as_str() {
                "cancel" => match discard_prepared_archives(archives) {
                    Ok(()) => ui.set_status_message("Extraction cancelled".into()),
                    Err(error) => show_error(&ui, error),
                },
                "overwrite" | "keep-both" => {
                    let policy = if choice == "overwrite" {
                        ConflictPolicy::Overwrite
                    } else {
                        ConflictPolicy::KeepBoth
                    };
                    match extract_prepared_archives(archives, &directory, policy) {
                        Ok(status) => refresh_directory(&ui, &mut state.borrow_mut(), &status),
                        Err(error) => {
                            refresh_directory(
                                &ui,
                                &mut state.borrow_mut(),
                                "Refreshed after incomplete extraction",
                            );
                            show_error(&ui, error);
                        }
                    }
                }
                _ => {
                    let cleanup = discard_prepared_archives(archives);
                    show_error(
                        &ui,
                        match cleanup {
                            Ok(()) => format!("Unknown archive conflict choice: {choice}"),
                            Err(error) => {
                                format!("Unknown archive conflict choice: {choice}; {error}")
                            }
                        },
                    );
                }
            }
        });
    }
    {
        let ui_weak = ui.as_weak();
        let state = state.clone();
        ui.on_paste_conflict_requested(move |choice| {
            let Some(ui) = ui_weak.upgrade() else {
                return;
            };
            ui.set_paste_conflict_dialog_open(false);
            let pending = state.borrow_mut().pending_paste.take();
            let Some(pending) = pending else {
                show_error(&ui, "No pending paste operation.".to_owned());
                return;
            };
            match choice.as_str() {
                "cancel" => ui.set_status_message("Paste cancelled".into()),
                "overwrite" | "keep-both" => {
                    let policy = if choice == "overwrite" {
                        ConflictPolicy::Overwrite
                    } else {
                        ConflictPolicy::KeepBoth
                    };
                    match paste_items(&pending.sources, pending.cut, &pending.destination, policy) {
                        Ok(status) => {
                            if pending.cut {
                                state.borrow_mut().clipboard = None;
                            }
                            refresh_directory(&ui, &mut state.borrow_mut(), &status);
                        }
                        Err(error) => {
                            refresh_directory(
                                &ui,
                                &mut state.borrow_mut(),
                                "Refreshed after incomplete paste",
                            );
                            show_error(&ui, error);
                        }
                    }
                }
                _ => show_error(&ui, format!("Unknown paste conflict choice: {choice}")),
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
                if action == "clear-selection" {
                    clear_selection(&ui, &mut state.borrow_mut());
                    return;
                }
                let selected = state.borrow().selected_path.clone();
                let selected_paths = state.borrow().selected_paths.clone();
                let current_dir = state.borrow().current_dir.clone();
                if action == "extract" {
                    let archives = selected_paths
                        .iter()
                        .filter(|path| is_supported_archive(path))
                        .cloned()
                        .collect::<Vec<_>>();
                    begin_archive_extraction(&ui, &mut state.borrow_mut(), &archives, &current_dir);
                    return;
                }
                if action == "paste" {
                    let clipboard = clipboard_snapshot(&state);
                    match clipboard {
                        None => show_error(&ui, "Clipboard is empty.".to_owned()),
                        Some((sources, cut)) => {
                            let destination = paste_destination(
                                &current_dir,
                                &selected_paths,
                                selected.as_deref(),
                                &sources,
                            );
                            begin_paste(&ui, &mut state.borrow_mut(), sources, cut, destination);
                        }
                    }
                    return;
                }
                let result = match action.as_str() {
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
                    "copy" | "cut" => {
                        if selected_paths.is_empty() {
                            Err("Select one or more items first.".to_owned())
                        } else if action == "cut" && is_trash_directory(&current_dir) {
                            Err("Use Restore to move items out of Trash.".to_owned())
                        } else {
                            state.borrow_mut().clipboard =
                                Some((selected_paths.clone(), action == "cut"));
                            Ok(format!(
                                "{} {} item(s)",
                                if action == "cut" { "Cut" } else { "Copied" },
                                selected_paths.len()
                            ))
                        }
                    }
                    "trash" | "restore" => {
                        if selected_paths.is_empty() {
                            Err("Select one or more items first.".to_owned())
                        } else {
                            let in_trash = is_trash_directory(&current_dir);
                            let mut completed = 0;
                            let mut failure = None;
                            for path in &selected_paths {
                                let operation = if action == "restore" {
                                    restore_from_trash(path).map(|_| ())
                                } else if in_trash {
                                    permanently_delete(path)
                                } else {
                                    move_to_trash(path)
                                };
                                if let Err(error) = operation {
                                    failure = Some(error);
                                    break;
                                }
                                completed += 1;
                            }
                            match failure {
                                Some(error) if completed == 0 => Err(error),
                                Some(error) => Err(format!(
                                    "Processed {completed}/{} item(s); stopped: {error}",
                                    selected_paths.len()
                                )),
                                None => Ok(format!(
                                    "{} {} item(s)",
                                    match action.as_str() {
                                        "restore" => "Restored",
                                        _ if in_trash => "Permanently deleted",
                                        _ => "Moved to Trash",
                                    },
                                    completed
                                )),
                            }
                        }
                    }
                    "zip" => create_zip_archive(&current_dir, &selected_paths)
                        .map(|path| format!("Created {}", path.display())),
                    _ => Err(format!("Unsupported action: {action}")),
                };

                match result {
                    Ok(message) => refresh_directory(&ui, &mut state.borrow_mut(), &message),
                    Err(error) => {
                        if matches!(action.as_str(), "trash" | "restore" | "extract") {
                            refresh_directory(
                                &ui,
                                &mut state.borrow_mut(),
                                "Refreshed after incomplete operation",
                            );
                        }
                        show_error(&ui, error);
                    }
                }
            }
        });
    }
    {
        let ui_weak = ui.as_weak();
        let state = state.clone();
        ui.on_create_folder_requested(move |name| {
            if let Some(ui) = ui_weak.upgrade() {
                let result = if is_trash_directory(&state.borrow().current_dir) {
                    Err("Cannot create folders in Trash.".to_owned())
                } else {
                    create_named_directory(&state.borrow().current_dir, name.as_str())
                };
                match result {
                    Ok(path) => {
                        ui.set_new_folder_dialog_open(false);
                        refresh_directory(
                            &ui,
                            &mut state.borrow_mut(),
                            &format!("Created {}", path.display()),
                        );
                    }
                    Err(error) => {
                        ui.set_new_folder_error(error.into());
                    }
                }
            }
        });
    }
    {
        let ui_weak = ui.as_weak();
        let state = state.clone();
        ui.on_create_file_requested(move |name| {
            if let Some(ui) = ui_weak.upgrade() {
                let result = if is_trash_directory(&state.borrow().current_dir) {
                    Err("Cannot create files in Trash.".to_owned())
                } else {
                    create_named_file(&state.borrow().current_dir, name.as_str())
                };
                match result {
                    Ok(path) => {
                        ui.set_new_file_dialog_open(false);
                        refresh_directory(
                            &ui,
                            &mut state.borrow_mut(),
                            &format!("Created {}", path.display()),
                        );
                    }
                    Err(error) => {
                        ui.set_new_file_error(error.into());
                    }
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

    ui.invoke_focus_file_shortcuts();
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
    fn detects_file_mime_type_with_gio() {
        let root = temporary_directory();
        let text_file = root.join("document.txt");
        fs::write(&text_file, "plain text").expect("text file created");
        assert_eq!(
            content_type(&text_file).expect("GIO detects text file"),
            "text/plain"
        );
        fs::remove_dir_all(root).expect("test directory removed");
    }

    #[test]
    fn resolves_relative_address_paths_from_the_current_folder() {
        let current_dir = PathBuf::from("/tmp/Flowork Files");
        assert_eq!(
            resolve_navigation_path("subfolder", &current_dir).expect("path resolves"),
            current_dir.join("subfolder")
        );
        assert_eq!(
            resolve_navigation_path("/var/tmp", &current_dir).expect("absolute path resolves"),
            PathBuf::from("/var/tmp")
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
        let descending = sort_entries(entries, "name", "desc");
        assert!(descending[0].is_directory);
        assert_eq!(descending[1].name, "Needle.md");
        fs::remove_dir_all(root).expect("test directory removed");
    }

    #[test]
    fn selection_supports_single_toggle_and_shift_ranges() {
        let visible = (0..4)
            .map(|index| PathBuf::from(format!("/tmp/item-{index}")))
            .collect::<Vec<_>>();
        let (selected, anchor) =
            selection_after_click(&visible, &[], None, 1, false, false).expect("item selected");
        assert_eq!(selected, vec![visible[1].clone()]);
        assert_eq!(anchor, Some(visible[1].clone()));

        let (selected, anchor) =
            selection_after_click(&visible, &selected, anchor.as_deref(), 3, true, false)
                .expect("second item added");
        assert_eq!(selected, vec![visible[1].clone(), visible[3].clone()]);

        let (selected, anchor) =
            selection_after_click(&visible, &selected, anchor.as_deref(), 3, false, true)
                .expect("range selected");
        assert_eq!(
            selected,
            vec![visible[1].clone(), visible[2].clone(), visible[3].clone()]
        );
        assert_eq!(anchor, Some(visible[1].clone()));

        let (selected, _) =
            selection_after_click(&visible, &selected, anchor.as_deref(), 3, true, false)
                .expect("selected item toggled off");
        assert_eq!(selected, vec![visible[1].clone(), visible[2].clone()]);
    }

    #[test]
    fn entry_selection_updates_rows_without_resetting_the_file_model() {
        let first = PathBuf::from("/tmp/first.txt");
        let second = PathBuf::from("/tmp/second.txt");
        let model = VecModel::from(vec![UiFileEntry {
            name: "first.txt".into(),
            path: encode_file_uri(&first).into(),
            ..UiFileEntry::default()
        }]);

        sync_entry_model(
            &model,
            std::slice::from_ref(&first),
            std::slice::from_ref(&first),
            vec![UiFileEntry {
                name: "first.txt".into(),
                path: encode_file_uri(&first).into(),
                selected: true,
                ..UiFileEntry::default()
            }],
        );

        assert_eq!(model.row_count(), 1);
        assert!(model.row_data(0).expect("row remains").selected);

        sync_entry_model(
            &model,
            std::slice::from_ref(&first),
            std::slice::from_ref(&second),
            vec![UiFileEntry {
                name: "second.txt".into(),
                path: encode_file_uri(&second).into(),
                ..UiFileEntry::default()
            }],
        );

        assert_eq!(
            model.row_data(0).expect("replacement row exists").name,
            "second.txt"
        );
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
    fn copy_and_move_preserve_names_with_spaces_and_unicode() {
        let root = temporary_directory();
        let source = root.join("source Ø Folder");
        let destination = root.join("destination");
        fs::create_dir(&source).expect("source folder created");
        fs::create_dir(&destination).expect("destination folder created");
        let name = "résumé final 資料.txt";
        fs::write(source.join(name), "Flowork").expect("source file created");

        copy_item(&source.join(name), &destination.join(name)).expect("file copied");
        assert_eq!(
            fs::read_to_string(destination.join(name)).expect("copy readable"),
            "Flowork"
        );

        let moved = destination.join("moved file 日本語.txt");
        move_item(&source.join(name), &moved, &destination).expect("file moved");
        assert!(!source.join(name).exists());
        assert_eq!(
            fs::read_to_string(moved).expect("moved file readable"),
            "Flowork"
        );
        fs::remove_dir_all(root).expect("test directory removed");
    }

    #[test]
    fn paste_conflicts_are_detected_but_cutting_to_the_same_path_is_a_noop() {
        let root = temporary_directory();
        let source = root.join("source");
        let destination = root.join("destination");
        fs::create_dir(&source).expect("source folder created");
        fs::create_dir(&destination).expect("destination folder created");
        let source_file = source.join("report.txt");
        fs::write(&source_file, "source").expect("source file created");
        fs::write(destination.join("report.txt"), "existing").expect("existing file created");

        assert_eq!(
            paste_conflict_paths(std::slice::from_ref(&source_file), false, &destination)
                .expect("conflicts inspected"),
            vec![destination.join("report.txt")]
        );
        assert!(
            paste_conflict_paths(std::slice::from_ref(&source_file), true, &source)
                .expect("same-path cut inspected")
                .is_empty()
        );
        fs::remove_dir_all(root).expect("test directory removed");
    }

    #[test]
    fn pasting_a_selected_folder_targets_its_parent_instead_of_itself() {
        let root = temporary_directory();
        let source_folder = root.join("Folder");
        fs::create_dir(&source_folder).expect("source folder created");

        assert_eq!(
            paste_destination(
                &root,
                std::slice::from_ref(&source_folder),
                Some(&source_folder),
                std::slice::from_ref(&source_folder),
            ),
            root
        );

        let destination_folder = root.join("Destination");
        fs::create_dir(&destination_folder).expect("destination folder created");
        assert_eq!(
            paste_destination(
                &root,
                std::slice::from_ref(&destination_folder),
                Some(&destination_folder),
                std::slice::from_ref(&source_folder),
            ),
            destination_folder
        );
        fs::remove_dir_all(root).expect("test directory removed");
    }

    #[test]
    fn clipboard_snapshot_releases_state_borrow_before_paste_mutates_it() {
        let state = RefCell::new(AppState::default());
        let source = PathBuf::from("/tmp/flowork-paste-source");
        state.borrow_mut().clipboard = Some((vec![source.clone()], false));

        assert_eq!(clipboard_snapshot(&state), Some((vec![source], false)));
        assert!(state.try_borrow_mut().is_ok());
    }

    #[test]
    fn paste_keep_both_duplicates_files_and_preserves_existing_contents() {
        let root = temporary_directory();
        let source = root.join("source");
        let destination = root.join("destination");
        fs::create_dir(&source).expect("source folder created");
        fs::create_dir(&destination).expect("destination folder created");
        let source_file = source.join("report final.txt");
        fs::write(&source_file, "new contents").expect("source file created");
        fs::write(destination.join("report final.txt"), "keep this")
            .expect("existing file created");

        assert_eq!(
            paste_items(
                std::slice::from_ref(&source_file),
                false,
                &destination,
                ConflictPolicy::KeepBoth
            )
            .expect("paste creates a duplicate"),
            "Pasted 1 item(s)"
        );
        assert_eq!(
            fs::read_to_string(destination.join("report final.txt"))
                .expect("existing file remains"),
            "keep this"
        );
        assert_eq!(
            fs::read_to_string(destination.join("report final (2).txt"))
                .expect("duplicate file is readable"),
            "new contents"
        );
        assert!(fs::read_dir(&destination)
            .expect("destination listed")
            .all(|entry| !entry
                .expect("entry read")
                .file_name()
                .to_string_lossy()
                .starts_with(".flowork-paste-")));
        fs::remove_dir_all(root).expect("test directory removed");
    }

    #[test]
    fn paste_overwrite_replaces_existing_file_and_directory() {
        let root = temporary_directory();
        let source = root.join("source");
        let destination = root.join("destination");
        fs::create_dir(&source).expect("source folder created");
        fs::create_dir(&destination).expect("destination folder created");

        let source_file = source.join("same.txt");
        fs::write(&source_file, "replacement").expect("source file created");
        fs::write(destination.join("same.txt"), "old").expect("destination file created");
        paste_items(
            std::slice::from_ref(&source_file),
            false,
            &destination,
            ConflictPolicy::Overwrite,
        )
        .expect("existing file overwritten");
        assert_eq!(
            fs::read_to_string(destination.join("same.txt")).expect("file is readable"),
            "replacement"
        );

        fs::create_dir_all(source.join("bundle")).expect("source directory created");
        fs::write(source.join("bundle/new.txt"), "new").expect("source child created");
        fs::create_dir_all(destination.join("bundle")).expect("old directory created");
        fs::write(destination.join("bundle/old.txt"), "old").expect("old child created");
        paste_items(
            &[source.join("bundle")],
            false,
            &destination,
            ConflictPolicy::Overwrite,
        )
        .expect("existing directory overwritten");
        assert!(!destination.join("bundle/old.txt").exists());
        assert_eq!(
            fs::read_to_string(destination.join("bundle/new.txt"))
                .expect("replacement child is readable"),
            "new"
        );
        fs::remove_dir_all(root).expect("test directory removed");
    }

    #[test]
    fn failed_overwrite_keeps_existing_destination_intact() {
        let root = temporary_directory();
        let destination = root.join("destination");
        fs::create_dir(&destination).expect("destination folder created");
        let source = root.join("missing.txt");
        let target = destination.join("missing.txt");
        fs::write(&target, "keep this").expect("existing destination created");

        assert!(paste_items(&[source], false, &destination, ConflictPolicy::Overwrite).is_err());
        assert_eq!(
            fs::read_to_string(target).expect("old destination remains readable"),
            "keep this"
        );
        fs::remove_dir_all(root).expect("test directory removed");
    }

    #[test]
    fn copy_reports_a_source_that_disappeared() {
        let root = temporary_directory();
        let error = copy_item(&root.join("missing file.txt"), &root.join("copy.txt"))
            .expect_err("missing source is rejected");
        assert!(error.contains("Cannot inspect"));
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

    #[test]
    fn new_folder_uses_the_requested_name_and_rejects_collisions() {
        let root = temporary_directory();
        let created = create_named_directory(&root, "New Folder").expect("folder created");
        assert_eq!(created.file_name().unwrap(), "New Folder");
        assert!(create_named_directory(&root, "New Folder").is_err());
        assert!(create_named_directory(&root, "../outside").is_err());
        fs::remove_dir_all(root).expect("test directory removed");
    }

    #[test]
    fn new_file_uses_the_requested_name_and_rejects_collisions() {
        let root = temporary_directory();
        let created = create_named_file(&root, "notes.txt").expect("file created");
        assert_eq!(created.file_name().unwrap(), "notes.txt");
        assert_eq!(fs::read(&created).expect("new file is readable"), b"");
        assert!(create_named_file(&root, "notes.txt").is_err());
        assert!(create_named_file(&root, "../outside.txt").is_err());
        fs::remove_dir_all(root).expect("test directory removed");
    }

    #[test]
    fn zip_creation_and_extract_here_preserve_nested_contents() {
        let root = temporary_directory();
        let source = root.join("source");
        fs::create_dir_all(source.join("nested")).expect("nested folder created");
        fs::write(source.join("nested/data.txt"), "Flowork ZIP").expect("source file created");
        let archive =
            create_zip_archive(&root, std::slice::from_ref(&source)).expect("ZIP archive created");
        let destination = root.join("output");
        fs::create_dir(&destination).expect("output folder created");
        let extracted = extract_prepared_archive(
            prepare_archive(&archive).expect("archive prepared"),
            &destination,
            ConflictPolicy::Overwrite,
        )
        .expect("archive extracted");
        assert_eq!(
            fs::read_to_string(extracted.join("source/nested/data.txt"))
                .expect("extracted file is readable"),
            "Flowork ZIP"
        );
        assert!(create_zip_archive(&root, std::slice::from_ref(&source)).is_ok());
        fs::remove_dir_all(root).expect("test directory removed");
    }

    #[test]
    fn zip_extraction_rejects_parent_paths_without_writing_outside() {
        let root = temporary_directory();
        let archive_path = root.join("unsafe.zip");
        let file = fs::File::create(&archive_path).expect("archive file created");
        let mut writer = ZipWriter::new(file);
        writer
            .start_file("../escape.txt", SimpleFileOptions::default())
            .expect("unsafe test entry written");
        io::Write::write_all(&mut writer, b"outside").expect("test entry contents written");
        writer.finish().expect("test archive completed");

        let destination = root.join("output");
        fs::create_dir(&destination).expect("output folder created");
        assert!(prepare_archive(&archive_path).is_err());
        assert!(!root.join("escape.txt").exists());
        assert!(!destination.join("escape.txt").exists());
        fs::remove_dir_all(root).expect("test directory removed");
    }

    #[test]
    fn archive_extraction_offers_keep_both_and_overwrite() {
        let root = temporary_directory();
        let archive_path = root.join("sample.zip");
        let file = fs::File::create(&archive_path).expect("archive file created");
        let mut writer = ZipWriter::new(file);
        writer
            .start_file("existing.txt", SimpleFileOptions::default())
            .expect("test entry created");
        io::Write::write_all(&mut writer, b"archive contents").expect("entry written");
        writer.finish().expect("test archive completed");

        let destination = root.join("output");
        fs::create_dir(&destination).expect("output folder created");
        fs::write(destination.join("existing.txt"), "keep this").expect("existing file created");

        let prepared = prepare_archive(&archive_path).expect("archive prepared");
        assert_eq!(
            archive_conflict_paths(&destination, &prepared.members)
                .expect("conflicts inspected")
                .len(),
            1
        );
        extract_prepared_archive(prepared, &destination, ConflictPolicy::KeepBoth)
            .expect("archive extracted as duplicate");
        assert_eq!(
            fs::read_to_string(destination.join("existing.txt"))
                .expect("existing file remains readable"),
            "keep this"
        );
        assert_eq!(
            fs::read_to_string(destination.join("existing (2).txt"))
                .expect("duplicate file is readable"),
            "archive contents"
        );

        let prepared = prepare_archive(&archive_path).expect("archive prepared again");
        extract_prepared_archive(prepared, &destination, ConflictPolicy::Overwrite)
            .expect("existing file overwritten");
        assert_eq!(
            fs::read_to_string(destination.join("existing.txt"))
                .expect("overwritten file is readable"),
            "archive contents"
        );
        fs::remove_dir_all(root).expect("test directory removed");
    }

    #[test]
    fn keep_both_renames_a_conflicting_folder_and_keeps_its_contents_together() {
        let root = temporary_directory();
        let destination = root.join("output");
        fs::create_dir_all(destination.join("bundle")).expect("existing folder created");
        fs::write(destination.join("bundle/old.txt"), "keep").expect("existing file created");
        let members = vec![
            ArchiveMember {
                path: PathBuf::from("bundle"),
                is_directory: true,
            },
            ArchiveMember {
                path: PathBuf::from("bundle/new.txt"),
                is_directory: false,
            },
        ];

        assert_eq!(
            archive_conflict_paths(&destination, &members)
                .expect("conflicts inspected")
                .len(),
            1
        );
        let (mapping, _) =
            resolve_archive_destinations(&destination, &members, ConflictPolicy::KeepBoth)
                .expect("destinations resolved");
        assert_eq!(
            mapping.get(Path::new("bundle")),
            Some(&PathBuf::from("bundle (2)"))
        );
        assert_eq!(
            mapping.get(Path::new("bundle/new.txt")),
            Some(&PathBuf::from("bundle (2)/new.txt"))
        );
        fs::remove_dir_all(root).expect("test directory removed");
    }

    #[test]
    fn tar_gz_extracts_contents_here_instead_of_leaving_nested_tar() {
        let root = temporary_directory();
        let source_directory = root.join("source");
        fs::create_dir(&source_directory).expect("source folder created");
        let source = source_directory.join("note.txt");
        fs::write(&source, "Flowork TAR.GZ").expect("source file created");
        let archive = root.join("bundle.tar.gz");
        let output = Command::new("tar")
            .arg("-czf")
            .arg(&archive)
            .arg("-C")
            .arg(&source_directory)
            .arg(".")
            .output()
            .expect("tar command is available");
        assert!(
            output.status.success(),
            "tar failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let destination = root.join("output");
        fs::create_dir(&destination).expect("output folder created");

        extract_prepared_archive(
            prepare_archive(&archive).expect("TAR.GZ prepared"),
            &destination,
            ConflictPolicy::Overwrite,
        )
        .expect("TAR.GZ extracted");

        assert_eq!(
            fs::read_to_string(destination.join("note.txt")).expect("extracted file is readable"),
            "Flowork TAR.GZ"
        );
        assert!(!destination.join("bundle.tar").exists());
        fs::remove_dir_all(root).expect("test directory removed");
    }

    #[test]
    fn seven_zip_extracts_directly_into_the_current_folder() {
        let root = temporary_directory();
        let source = root.join("note.txt");
        fs::write(&source, "Flowork 7z").expect("source file created");
        let archive = root.join("bundle.7z");
        let output = Command::new("7z")
            .current_dir(&root)
            .arg("a")
            .arg("-t7z")
            .arg(&archive)
            .arg("note.txt")
            .output()
            .expect("7z command is available");
        assert!(
            output.status.success(),
            "7z failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let destination = root.join("output");
        fs::create_dir(&destination).expect("output folder created");

        extract_prepared_archive(
            prepare_archive(&archive).expect("7z archive prepared"),
            &destination,
            ConflictPolicy::Overwrite,
        )
        .expect("7z archive extracted");

        assert_eq!(
            fs::read_to_string(destination.join("note.txt")).expect("extracted file is readable"),
            "Flowork 7z"
        );
        fs::remove_dir_all(root).expect("test directory removed");
    }

    #[test]
    fn archive_recognizes_common_formats_case_insensitively() {
        for extension in [
            "zip", "7z", "rar", "tar", "gz", "bz2", "xz", "tgz", "tbz2", "txz",
        ] {
            assert!(is_supported_archive(Path::new(&format!(
                "archive.{extension}"
            ))));
            assert!(is_supported_archive(Path::new(
                &format!("archive.{extension}").to_uppercase()
            )));
        }
        assert!(!is_supported_archive(Path::new("document.txt")));
    }

    #[test]
    fn trash_restore_returns_item_to_its_original_path() {
        let root = temporary_directory();
        let files_dir = ensure_trash_directories_at(&root).expect("Trash directories created");
        let original_parent = root.join("original folder");
        fs::create_dir(&original_parent).expect("original folder created");
        let original = original_parent.join("document.txt");
        let trashed = files_dir.join("document.txt");
        fs::write(&trashed, "Flowork").expect("trashed file created");
        let encoded_path = encode_file_uri(&original)
            .strip_prefix("file://")
            .expect("file URI prefix")
            .to_owned();
        let info_path = files_dir
            .parent()
            .unwrap()
            .join("info/document.txt.trashinfo");
        fs::write(
            &info_path,
            format!("[Trash Info]\nPath={encoded_path}\nDeletionDate=2025-01-01T00:00:00\n"),
        )
        .expect("Trash metadata created");

        assert_eq!(
            restore_from_trash_at(&trashed, &files_dir).expect("item restored"),
            original
        );
        assert_eq!(
            fs::read_to_string(&original).expect("restored file readable"),
            "Flowork"
        );
        assert!(!info_path.exists());
        fs::remove_dir_all(root).expect("test directory removed");
    }
}
