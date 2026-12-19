use slint::{ComponentHandle, ModelRc, VecModel};
use std::cell::RefCell;
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};
use std::process::Command;
use std::rc::Rc;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

mod file_manager_ui {
    include!(concat!(env!("OUT_DIR"), "/main.rs"));
}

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
    is_zip: bool,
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
        "zip" | "tar" | "gz" | "xz" | "7z" | "rar" => "archive",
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
        is_zip: entry.is_zip,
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

        let is_zip = item_path
            .extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| extension.eq_ignore_ascii_case("zip"));
        entries.push(Entry {
            name: file_name,
            size,
            size_bytes: metadata.len(),
            modified_label,
            modified_timestamp,
            mime,
            path: item_path,
            is_directory,
            is_zip,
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
    let sort_field = ui.get_sort_field().to_string();
    visible.sort_by(|left, right| {
        let ordering = match sort_field.as_str() {
            "size" => left.size_bytes.cmp(&right.size_bytes),
            "date" => left.modified_timestamp.cmp(&right.modified_timestamp),
            "type" => file_category(&left.path, left.is_directory)
                .cmp(file_category(&right.path, right.is_directory))
                .then_with(|| left.name.cmp(&right.name)),
            _ => left.name.to_lowercase().cmp(&right.name.to_lowercase()),
        };
        let ordering = right.is_directory.cmp(&left.is_directory).then(ordering);
        if ui.get_sort_dir() == "desc" {
            ordering.reverse()
        } else {
            ordering
        }
    });
    state.visible_paths = visible.iter().map(|entry| entry.path.clone()).collect();
    ui.set_selected_count(state.selected_paths.len() as i32);
    ui.set_has_multi_selection(state.selected_paths.len() > 1);
    ui.set_selected_zip_count(
        state
            .selected_paths
            .iter()
            .filter(|path| {
                path.extension()
                    .and_then(|extension| extension.to_str())
                    .is_some_and(|extension| extension.eq_ignore_ascii_case("zip"))
            })
            .count() as i32,
    );
    ui.set_entries(ModelRc::new(VecModel::from(
        visible
            .into_iter()
            .map(|entry| {
                let mut ui_entry = ui_entry(&entry);
                ui_entry.selected = state.selected_paths.contains(&entry.path);
                ui_entry
            })
            .collect::<Vec<_>>(),
    )));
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

fn extracted_directory_path(directory: &Path, archive_path: &Path) -> Result<PathBuf, String> {
    let stem = archive_path
        .file_stem()
        .ok_or_else(|| "ZIP archive has no file name.".to_owned())?
        .to_string_lossy();
    let base_name = format!("{stem} extracted");
    for suffix in 0.. {
        let name = if suffix == 0 {
            base_name.clone()
        } else {
            format!("{base_name} ({suffix})")
        };
        let candidate = directory.join(name);
        if !candidate.exists() && fs::symlink_metadata(&candidate).is_err() {
            return Ok(candidate);
        }
    }
    unreachable!()
}

fn extract_zip_archive(archive_path: &Path, directory: &Path) -> Result<PathBuf, String> {
    let target = extracted_directory_path(directory, archive_path)?;
    let file = fs::File::open(archive_path)
        .map_err(|error| format!("Cannot open {}: {error}", archive_path.display()))?;
    let mut archive = ZipArchive::new(file)
        .map_err(|error| format!("Invalid ZIP archive {}: {error}", archive_path.display()))?;
    fs::create_dir(&target)
        .map_err(|error| format!("Cannot create {}: {error}", target.display()))?;

    let extraction = (|| {
        for index in 0..archive.len() {
            let mut item = archive
                .by_index(index)
                .map_err(|error| format!("Cannot read ZIP entry {index}: {error}"))?;
            let relative = item
                .enclosed_name()
                .ok_or_else(|| format!("ZIP contains an unsafe path: {}", item.name()))?
                .to_path_buf();
            if item
                .unix_mode()
                .is_some_and(|mode| mode & 0o170000 == 0o120000)
            {
                return Err(format!(
                    "ZIP symbolic links are not extracted: {}",
                    item.name()
                ));
            }
            let output = target.join(relative);
            if item.is_dir() {
                fs::create_dir_all(&output)
                    .map_err(|error| format!("Cannot create {}: {error}", output.display()))?;
                continue;
            }
            let parent = output
                .parent()
                .ok_or_else(|| "ZIP entry has no parent directory.".to_owned())?;
            fs::create_dir_all(parent)
                .map_err(|error| format!("Cannot create {}: {error}", parent.display()))?;
            let mut destination = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&output)
                .map_err(|error| format!("Cannot create {}: {error}", output.display()))?;
            io::copy(&mut item, &mut destination)
                .map_err(|error| format!("Cannot extract {}: {error}", output.display()))?;
        }
        Ok(())
    })();
    if let Err(error) = extraction {
        if let Err(cleanup_error) = fs::remove_dir_all(&target) {
            return Err(format!(
                "{error}; also could not remove partial extraction {}: {cleanup_error}",
                target.display()
            ));
        }
        return Err(error);
    }
    Ok(target)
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
                    "paste" => {
                        let clipboard = state.borrow().clipboard.clone();
                        match clipboard {
                            None => Err("Clipboard is empty.".to_owned()),
                            Some((sources, cut)) => {
                                let selected_dir = if selected_paths.len() == 1 {
                                    selected
                                        .as_deref()
                                        .filter(|path| path.is_dir())
                                        .map(Path::to_path_buf)
                                } else {
                                    None
                                };
                                let destination = selected_dir.unwrap_or(current_dir);
                                if is_trash_directory(&destination) {
                                    Err("Cannot paste items into Trash.".to_owned())
                                } else {
                                    let mut completed = 0;
                                    let mut failure = None;
                                    for source in &sources {
                                        let Some(name) = source.file_name() else {
                                            failure =
                                                Some("Cannot paste a filesystem root.".to_owned());
                                            break;
                                        };
                                        let target = destination.join(name);
                                        let operation = if cut && source == &target {
                                            Ok(())
                                        } else if cut {
                                            move_item(source, &target, &destination)
                                        } else {
                                            copy_item(source, &target)
                                        };
                                        if let Err(error) = operation {
                                            failure = Some(error);
                                            break;
                                        }
                                        completed += 1;
                                    }
                                    if let Some(error) = failure {
                                        Err(if completed == 0 {
                                            error
                                        } else {
                                            format!(
                                                "Pasted {completed}/{} item(s); stopped: {error}",
                                                sources.len()
                                            )
                                        })
                                    } else {
                                        if cut {
                                            state.borrow_mut().clipboard = None;
                                        }
                                        Ok(format!("Pasted {completed} item(s)"))
                                    }
                                }
                            }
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
                    "extract" => {
                        let archives = selected_paths
                            .iter()
                            .filter(|path| {
                                path.extension()
                                    .and_then(|extension| extension.to_str())
                                    .is_some_and(|extension| extension.eq_ignore_ascii_case("zip"))
                            })
                            .cloned()
                            .collect::<Vec<_>>();
                        if archives.is_empty() {
                            Err("Select one or more ZIP archives first.".to_owned())
                        } else if is_trash_directory(&current_dir) {
                            Err("ZIP archives cannot be extracted in Trash.".to_owned())
                        } else {
                            let mut completed = Vec::new();
                            let mut failure = None;
                            for archive in &archives {
                                match extract_zip_archive(archive, &current_dir) {
                                    Ok(path) => completed.push(path),
                                    Err(error) => {
                                        failure = Some(error);
                                        break;
                                    }
                                }
                            }
                            match failure {
                                Some(error) if completed.is_empty() => Err(error),
                                Some(error) => Err(format!(
                                    "Extracted {}/{} archive(s); stopped: {error}",
                                    completed.len(),
                                    archives.len()
                                )),
                                None => Ok(format!("Extracted {} archive(s)", completed.len())),
                            }
                        }
                    }
                    _ => Err(format!("Unsupported action: {action}")),
                };

                match result {
                    Ok(message) => refresh_directory(&ui, &mut state.borrow_mut(), &message),
                    Err(error) => {
                        if matches!(action.as_str(), "paste" | "trash" | "restore" | "extract") {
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
    fn zip_creation_and_extraction_preserve_nested_contents() {
        let root = temporary_directory();
        let source = root.join("source");
        fs::create_dir_all(source.join("nested")).expect("nested folder created");
        fs::write(source.join("nested/data.txt"), "Flowork ZIP").expect("source file created");
        let archive =
            create_zip_archive(&root, std::slice::from_ref(&source)).expect("ZIP archive created");
        let extracted = extract_zip_archive(&archive, &root).expect("archive extracted");
        assert_eq!(
            fs::read_to_string(extracted.join("source/nested/data.txt"))
                .expect("extracted file is readable"),
            "Flowork ZIP"
        );
        assert!(create_zip_archive(&root, std::slice::from_ref(&source)).is_ok());
        fs::remove_dir_all(root).expect("test directory removed");
    }

    #[test]
    fn zip_extraction_rejects_parent_paths_and_removes_partial_output() {
        let root = temporary_directory();
        let archive_path = root.join("unsafe.zip");
        let file = fs::File::create(&archive_path).expect("archive file created");
        let mut writer = ZipWriter::new(file);
        writer
            .start_file("../escape.txt", SimpleFileOptions::default())
            .expect("unsafe test entry written");
        io::Write::write_all(&mut writer, b"outside").expect("test entry contents written");
        writer.finish().expect("test archive completed");

        assert!(extract_zip_archive(&archive_path, &root).is_err());
        assert!(!root.join("escape.txt").exists());
        assert!(!root.join("unsafe extracted").exists());
        fs::remove_dir_all(root).expect("test directory removed");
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
