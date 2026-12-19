use slint::{CloseRequestResponse, ComponentHandle, Model, ModelRc, Timer, TimerMode, VecModel};
use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::ffi::OsString;
use std::fs;
use std::os::unix::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver, Sender, SyncSender};
use std::thread;
use std::time::Duration;
use zbus::blocking::connection::Builder;
use zbus::fdo;
use zbus::interface;
use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};

mod picker_ui {
    include!(concat!(env!("OUT_DIR"), "/portal_picker.rs"));
}

use picker_ui::{PickerEntry as UiPickerEntry, PortalPickerWindow};

const PORTAL_BUS_NAME: &str = "org.freedesktop.impl.portal.desktop.flowork";
const PORTAL_OBJECT_PATH: &str = "/org/freedesktop/portal/desktop";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PickerMode {
    Open,
    Save,
    Directory,
    SaveFiles,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PortalFilter {
    name: String,
    rules: Vec<FilterRule>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum FilterRule {
    Glob(String),
    Mime(String),
}

struct PickerRequest {
    title: String,
    accept_label: String,
    mode: PickerMode,
    initial_directory: PathBuf,
    initial_name: String,
    multiple: bool,
    file_names: Vec<OsString>,
    filters: Vec<PortalFilter>,
    selected_filter: usize,
    reply: SyncSender<PickerResult>,
}

struct PickerResult {
    accepted: bool,
    paths: Vec<PathBuf>,
    selected_filter: Option<PortalFilter>,
}

#[derive(Default)]
struct PickerState {
    active: Option<PickerRequest>,
    queued: VecDeque<PickerRequest>,
    current_directory: PathBuf,
    entries: Vec<PathBuf>,
    visible_entries: Vec<PathBuf>,
    entry_model: Option<Rc<VecModel<UiPickerEntry>>>,
    selected_path: Option<PathBuf>,
    selected_paths: Vec<PathBuf>,
    save_name: String,
    selected_filter: usize,
}

struct FileChooserPortal {
    requests: Sender<PickerRequest>,
}

#[interface(name = "org.freedesktop.impl.portal.FileChooser")]
impl FileChooserPortal {
    async fn open_file(
        &self,
        _handle: OwnedObjectPath,
        _app_id: String,
        _parent_window: String,
        title: String,
        options: HashMap<String, OwnedValue>,
    ) -> fdo::Result<(u32, HashMap<String, OwnedValue>)> {
        self.request(title, options, PickerMode::Open)
    }

    async fn save_file(
        &self,
        _handle: OwnedObjectPath,
        _app_id: String,
        _parent_window: String,
        title: String,
        options: HashMap<String, OwnedValue>,
    ) -> fdo::Result<(u32, HashMap<String, OwnedValue>)> {
        self.request(title, options, PickerMode::Save)
    }

    async fn save_files(
        &self,
        _handle: OwnedObjectPath,
        _app_id: String,
        _parent_window: String,
        title: String,
        options: HashMap<String, OwnedValue>,
    ) -> fdo::Result<(u32, HashMap<String, OwnedValue>)> {
        self.request(title, options, PickerMode::SaveFiles)
    }
}

impl FileChooserPortal {
    fn request(
        &self,
        title: String,
        options: HashMap<String, OwnedValue>,
        mode: PickerMode,
    ) -> fdo::Result<(u32, HashMap<String, OwnedValue>)> {
        let mode = if mode == PickerMode::Open && option_bool(&options, "directory")? {
            PickerMode::Directory
        } else {
            mode
        };
        let initial_directory = option_path(&options, "current_folder")?.unwrap_or_else(home_dir);
        let initial_directory = fs::canonicalize(&initial_directory).map_err(|error| {
            fdo::Error::Failed(format!(
                "Cannot open initial folder {}: {error}",
                initial_directory.display()
            ))
        })?;
        let initial_name = option_string(&options, "current_name")?.unwrap_or_default();
        let accept_label = option_string(&options, "accept_label")?.unwrap_or_default();
        let multiple = mode == PickerMode::Open && option_bool(&options, "multiple")?;
        let file_names = if mode == PickerMode::SaveFiles {
            option_file_names(&options)?
        } else {
            Vec::new()
        };
        let filters = option_filters(&options)?;
        let selected_filter =
            default_filter_index(&filters, option_current_filter(&options)?.as_ref());
        if mode == PickerMode::SaveFiles && file_names.is_empty() {
            return Err(fdo::Error::Failed(
                "SaveFiles requires at least one valid file name.".to_owned(),
            ));
        }
        let (reply_tx, reply_rx) = mpsc::sync_channel(1);
        self.requests
            .send(PickerRequest {
                title: if title.trim().is_empty() {
                    match mode {
                        PickerMode::Open => "Open File".to_owned(),
                        PickerMode::Save => "Save File".to_owned(),
                        PickerMode::Directory => "Select Folder".to_owned(),
                        PickerMode::SaveFiles => "Select Save Folder".to_owned(),
                    }
                } else {
                    title
                },
                accept_label,
                mode,
                initial_directory,
                initial_name,
                multiple,
                file_names,
                filters: filters.into(),
                selected_filter,
                reply: reply_tx,
            })
            .map_err(|error| fdo::Error::Failed(format!("Cannot open file picker: {error}")))?;

        let result = reply_rx
            .recv()
            .map_err(|error| fdo::Error::Failed(format!("File picker stopped: {error}")))?;
        if !result.accepted {
            return Ok((1, HashMap::new()));
        }

        let mut values = HashMap::new();
        let uris = result
            .paths
            .iter()
            .map(|path| file_uri(path))
            .collect::<Vec<_>>();
        let uris_value = OwnedValue::try_from(Value::from(uris)).map_err(|error| {
            fdo::Error::Failed(format!("Cannot encode selected paths: {error}"))
        })?;
        values.insert("uris".to_owned(), uris_value);
        if let Some(filter) = result.selected_filter {
            let value = OwnedValue::try_from(Value::from(filter.to_raw())).map_err(|error| {
                fdo::Error::Failed(format!("Cannot encode selected file type filter: {error}"))
            })?;
            values.insert("current_filter".to_owned(), value);
        }
        Ok((0, values))
    }
}

const FILTER_CATEGORY_LABELS: [&str; 7] = [
    "All types",
    "Documents",
    "Images",
    "Audio",
    "Video",
    "Archives",
    "Other",
];

const PLACE_LABELS: [&str; 9] = [
    "Home",
    "Downloads",
    "Documents",
    "Pictures",
    "Desktop",
    "Music",
    "Videos",
    "Public",
    "Templates",
];

fn active_place_index(path: &Path) -> i32 {
    let home = home_dir();
    for (index, label) in PLACE_LABELS.iter().enumerate().skip(1) {
        let place = home.join(label);
        let place = fs::canonicalize(&place).unwrap_or(place);
        if path.starts_with(place) {
            return index as i32;
        }
    }
    if path.starts_with(&home) {
        0
    } else {
        -1
    }
}

impl PortalFilter {
    fn from_raw((name, rules): (String, Vec<(u32, String)>)) -> Result<Self, String> {
        let rules = rules
            .into_iter()
            .map(|(kind, pattern)| match kind {
                0 => Ok(FilterRule::Glob(pattern)),
                1 => Ok(FilterRule::Mime(pattern)),
                _ => Err(format!("Unsupported portal file filter type: {kind}")),
            })
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Self { name, rules })
    }

    fn to_raw(&self) -> (String, Vec<(u32, String)>) {
        let rules = self
            .rules
            .iter()
            .map(|rule| match rule {
                FilterRule::Glob(pattern) => (0, pattern.clone()),
                FilterRule::Mime(pattern) => (1, pattern.clone()),
            })
            .collect();
        (self.name.clone(), rules)
    }
}

fn picker_filter_labels(filters: &[PortalFilter]) -> Vec<String> {
    FILTER_CATEGORY_LABELS
        .iter()
        .map(|label| (*label).to_owned())
        .chain(filters.iter().map(|filter| filter.name.clone()))
        .collect()
}

fn picker_filter_label(filters: &[PortalFilter], index: usize) -> &str {
    FILTER_CATEGORY_LABELS
        .get(index)
        .copied()
        .or_else(|| {
            filters
                .get(index.saturating_sub(FILTER_CATEGORY_LABELS.len()))
                .map(|filter| filter.name.as_str())
        })
        .unwrap_or(FILTER_CATEGORY_LABELS[0])
}

fn is_restrictive_filter(filter: &PortalFilter) -> bool {
    !filter.rules.is_empty()
        && !filter.rules.iter().any(|rule| match rule {
            FilterRule::Glob(pattern) => matches!(pattern.as_str(), "*" | "**"),
            FilterRule::Mime(pattern) => pattern == "*/*",
        })
}

fn default_filter_index(filters: &[PortalFilter], current_filter: Option<&PortalFilter>) -> usize {
    if let Some(index) = current_filter
        .filter(|current| is_restrictive_filter(current))
        .and_then(|current| filters.iter().position(|filter| filter == current))
    {
        return FILTER_CATEGORY_LABELS.len() + index;
    }
    filters
        .iter()
        .position(is_restrictive_filter)
        .map_or(0, |index| FILTER_CATEGORY_LABELS.len() + index)
}

fn picker_filter_matches(filters: &[PortalFilter], selected: usize, path: &Path) -> bool {
    if selected == 0 {
        return true;
    }
    if selected < FILTER_CATEGORY_LABELS.len() {
        return file_category(path) == selected;
    }
    filters
        .get(selected - FILTER_CATEGORY_LABELS.len())
        .is_some_and(|filter| {
            filter.rules.is_empty()
                || filter.rules.iter().any(|rule| match rule {
                    FilterRule::Glob(pattern) => path
                        .file_name()
                        .is_some_and(|name| glob_matches(pattern, &name.to_string_lossy())),
                    FilterRule::Mime(pattern) => mime_matches(pattern, file_mime_type(path)),
                })
        })
}

fn glob_matches(pattern: &str, value: &str) -> bool {
    fn matches(pattern: &[char], value: &[char]) -> bool {
        match pattern.split_first() {
            None => value.is_empty(),
            Some(('*', rest)) => {
                matches(rest, value)
                    || value
                        .split_first()
                        .is_some_and(|(_, remaining)| matches(pattern, remaining))
            }
            Some(('?', rest)) => value
                .split_first()
                .is_some_and(|(_, remaining)| matches(rest, remaining)),
            Some((expected, rest)) => value.split_first().is_some_and(|(actual, remaining)| {
                expected.eq_ignore_ascii_case(actual) && matches(rest, remaining)
            }),
        }
    }
    matches(
        &pattern.chars().collect::<Vec<_>>(),
        &value.chars().collect::<Vec<_>>(),
    )
}

fn mime_matches(pattern: &str, mime: &str) -> bool {
    if let Some(prefix) = pattern.strip_suffix("/*") {
        mime.starts_with(&format!("{prefix}/"))
    } else {
        pattern.eq_ignore_ascii_case(mime)
    }
}

fn file_mime_type(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase()
        .as_str()
    {
        "txt" | "md" | "markdown" | "log" | "rst" => "text/plain",
        "csv" => "text/csv",
        "html" | "htm" => "text/html",
        "json" => "application/json",
        "xml" => "application/xml",
        "pdf" => "application/pdf",
        "rtf" => "application/rtf",
        "doc" => "application/msword",
        "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "xls" => "application/vnd.ms-excel",
        "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        "ppt" => "application/vnd.ms-powerpoint",
        "pptx" => "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        "odt" => "application/vnd.oasis.opendocument.text",
        "ods" => "application/vnd.oasis.opendocument.spreadsheet",
        "odp" => "application/vnd.oasis.opendocument.presentation",
        "jpg" | "jpeg" | "jpe" => "image/jpeg",
        "png" => "image/png",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "bmp" => "image/bmp",
        "tif" | "tiff" => "image/tiff",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "ogg" | "oga" => "audio/ogg",
        "flac" => "audio/flac",
        "m4a" => "audio/mp4",
        "mp4" | "m4v" | "mpeg4" => "video/mp4",
        "mkv" => "video/x-matroska",
        "mov" => "video/quicktime",
        "webm" => "video/webm",
        "avi" => "video/x-msvideo",
        "mpeg" | "mpg" | "mpe" | "m1v" | "m2v" => "video/mpeg",
        "3gp" | "3gpp" => "video/3gpp",
        "3g2" | "3gpp2" => "video/3gpp2",
        "wmv" => "video/x-ms-wmv",
        "flv" => "video/x-flv",
        "ogv" => "video/ogg",
        "ts" | "mts" | "m2ts" => "video/mp2t",
        "zip" => "application/zip",
        "7z" => "application/x-7z-compressed",
        "rar" => "application/vnd.rar",
        "tar" => "application/x-tar",
        "gz" | "gzip" => "application/gzip",
        "bz2" => "application/x-bzip2",
        "xz" => "application/x-xz",
        _ => "application/octet-stream",
    }
}

fn file_category(path: &Path) -> usize {
    let mime = file_mime_type(path);
    if mime.starts_with("text/")
        || matches!(
            mime,
            "application/pdf"
                | "application/rtf"
                | "application/msword"
                | "application/vnd.openxmlformats-officedocument.wordprocessingml.document"
                | "application/vnd.ms-excel"
                | "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"
                | "application/vnd.ms-powerpoint"
                | "application/vnd.openxmlformats-officedocument.presentationml.presentation"
                | "application/vnd.oasis.opendocument.text"
                | "application/vnd.oasis.opendocument.spreadsheet"
                | "application/vnd.oasis.opendocument.presentation"
                | "application/json"
                | "application/xml"
        )
    {
        1
    } else if mime.starts_with("image/") {
        2
    } else if mime.starts_with("audio/") {
        3
    } else if mime.starts_with("video/") {
        4
    } else if matches!(
        mime,
        "application/zip"
            | "application/x-7z-compressed"
            | "application/vnd.rar"
            | "application/x-tar"
            | "application/gzip"
            | "application/x-bzip2"
            | "application/x-xz"
    ) {
        5
    } else {
        6
    }
}

fn file_type_label(path: &Path) -> String {
    let extension = path
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or_default()
        .to_ascii_uppercase();
    let noun = match file_category(path) {
        1 => "document",
        2 => "image",
        3 => "audio",
        4 => "video",
        5 => "archive",
        _ => {
            return if extension.is_empty() {
                "File".to_owned()
            } else {
                format!("{extension} file")
            }
        }
    };
    if extension.is_empty() {
        noun.to_owned()
    } else {
        format!("{extension} {noun}")
    }
}

fn option_filters(options: &HashMap<String, OwnedValue>) -> fdo::Result<Vec<PortalFilter>> {
    let Some(value) = options.get("filters") else {
        return Ok(Vec::new());
    };
    let raw = Vec::<(String, Vec<(u32, String)>)>::try_from(value.clone())
        .map_err(|error| fdo::Error::Failed(format!("Invalid filters portal option: {error}")))?;
    raw.into_iter()
        .map(|filter| {
            PortalFilter::from_raw(filter).map_err(|error| fdo::Error::Failed(error.to_owned()))
        })
        .collect()
}

fn option_current_filter(
    options: &HashMap<String, OwnedValue>,
) -> fdo::Result<Option<PortalFilter>> {
    let Some(value) = options.get("current_filter") else {
        return Ok(None);
    };
    let raw = <(String, Vec<(u32, String)>)>::try_from(value.clone())
        .map_err(|error| fdo::Error::Failed(format!("Invalid current_filter option: {error}")))?;
    PortalFilter::from_raw(raw)
        .map(Some)
        .map_err(|error| fdo::Error::Failed(error.to_owned()))
}
pub fn run() -> Result<(), Box<dyn std::error::Error>> {
    let (request_tx, request_rx) = mpsc::channel();
    let (ready_tx, ready_rx) = mpsc::sync_channel(1);
    thread::Builder::new()
        .name("flowork-filechooser-portal".to_owned())
        .spawn(move || match serve_portal(request_tx) {
            Ok(connection) => {
                let _ = ready_tx.send(Ok(()));
                let _connection = connection;
                loop {
                    thread::park();
                }
            }
            Err(error) => {
                eprintln!("[Flowork File Picker] Portal service failed: {error}");
                let _ = ready_tx.send(Err(error.to_string()));
            }
        })?;
    ready_rx
        .recv()
        .map_err(|error| format!("File chooser portal failed to start: {error}"))?
        .map_err(|error| format!("File chooser portal failed to start: {error}"))?;

    run_picker_ui(request_rx)?;
    Ok(())
}

fn serve_portal(requests: Sender<PickerRequest>) -> zbus::Result<zbus::blocking::Connection> {
    Builder::session()?
        .name(PORTAL_BUS_NAME)?
        .serve_at(PORTAL_OBJECT_PATH, FileChooserPortal { requests })?
        .build()
}

fn run_picker_ui(request_rx: Receiver<PickerRequest>) -> Result<(), Box<dyn std::error::Error>> {
    let ui = PortalPickerWindow::new()?;
    let state = Rc::new(RefCell::new(PickerState::default()));

    {
        let state = Rc::clone(&state);
        ui.window().on_close_requested(move || {
            cancel_active_request(&mut state.borrow_mut());
            CloseRequestResponse::HideWindow
        });
    }

    {
        let state = Rc::clone(&state);
        let ui_weak = ui.as_weak();
        ui.on_navigate_requested(move |path| {
            let Some(ui) = ui_weak.upgrade() else {
                return;
            };
            navigate_picker(&ui, &state, PathBuf::from(path.to_string()));
        });
    }
    {
        let state = Rc::clone(&state);
        let ui_weak = ui.as_weak();
        ui.on_entry_selected(move |index, additive| {
            let Some(ui) = ui_weak.upgrade() else {
                return;
            };
            let path = state.borrow().visible_entries.get(index as usize).cloned();
            let Some(path) = path else {
                return;
            };
            select_picker_entry(&ui, &state, path, additive);
        });
    }
    {
        let state = Rc::clone(&state);
        let ui_weak = ui.as_weak();
        ui.on_entry_activated(move |index| {
            let Some(ui) = ui_weak.upgrade() else {
                return;
            };
            let path = state.borrow().visible_entries.get(index as usize).cloned();
            if let Some(path) = path {
                if path.is_dir() {
                    navigate_picker(&ui, &state, path);
                } else {
                    let mode = state.borrow().active.as_ref().map(|request| request.mode);
                    select_picker_entry(&ui, &state, path, false);
                    if mode == Some(PickerMode::Open) {
                        accept_request(&ui, &state);
                    }
                }
            }
        });
    }
    {
        let state = Rc::clone(&state);
        let ui_weak = ui.as_weak();
        ui.on_type_filter_requested(move |index| {
            let Some(ui) = ui_weak.upgrade() else {
                return;
            };
            select_picker_filter(&ui, &state, index as usize);
        });
    }
    {
        let state = Rc::clone(&state);
        let ui_weak = ui.as_weak();
        ui.on_save_name_changed(move |name| {
            let mut state = state.borrow_mut();
            state.save_name = name.to_string();
            let can_accept = state
                .active
                .as_ref()
                .is_some_and(|request| can_accept_action(request.mode, &state.save_name));
            if let Some(ui) = ui_weak.upgrade() {
                ui.set_can_accept(can_accept);
            }
        });
    }
    {
        let state = Rc::clone(&state);
        let ui_weak = ui.as_weak();
        ui.on_accept_requested(move || {
            let Some(ui) = ui_weak.upgrade() else {
                return;
            };
            accept_request(&ui, &state);
        });
    }
    {
        let state = Rc::clone(&state);
        let ui_weak = ui.as_weak();
        ui.on_cancel_requested(move || {
            let Some(ui) = ui_weak.upgrade() else {
                return;
            };
            finish_request(
                &ui,
                &state,
                PickerResult {
                    accepted: false,
                    paths: vec![],
                    selected_filter: None,
                },
            );
        });
    }

    let timer = Timer::default();
    let timer_state = Rc::clone(&state);
    let timer_ui = ui.as_weak();
    timer.start(TimerMode::Repeated, Duration::from_millis(50), move || {
        let Some(ui) = timer_ui.upgrade() else {
            return;
        };
        {
            let mut state = timer_state.borrow_mut();
            state.queued.extend(request_rx.try_iter());
        }
        activate_next_request(&ui, &timer_state);
    });

    ui.window().hide()?;
    slint::run_event_loop_until_quit()?;
    Ok(())
}

fn activate_next_request(ui: &PortalPickerWindow, state: &Rc<RefCell<PickerState>>) {
    let mut state = state.borrow_mut();
    if state.active.is_some() {
        return;
    }
    let Some(request) = state.queued.pop_front() else {
        return;
    };
    state.current_directory = request.initial_directory.clone();
    state.selected_path = None;
    state.selected_paths.clear();
    state.save_name = request.initial_name.clone();
    state.selected_filter = request.selected_filter;
    ui.set_dialog_title(request.title.clone().into());
    ui.set_accept_label(request.accept_label.clone().into());
    ui.set_type_filters(ModelRc::from(Rc::new(VecModel::from(
        picker_filter_labels(&request.filters)
            .into_iter()
            .map(Into::into)
            .collect::<Vec<_>>(),
    ))));
    ui.set_type_filter_index(request.selected_filter as i32);
    ui.set_type_filter_label(
        picker_filter_label(&request.filters, request.selected_filter)
            .to_owned()
            .into(),
    );
    ui.set_show_type_filter(!matches!(
        request.mode,
        PickerMode::Directory | PickerMode::SaveFiles
    ));
    ui.set_type_filter_open(false);
    ui.set_current_path(
        request
            .initial_directory
            .to_string_lossy()
            .to_string()
            .into(),
    );
    ui.set_active_place_index(active_place_index(&request.initial_directory));
    ui.set_save_mode(request.mode == PickerMode::Save);
    ui.set_directory_mode(matches!(
        request.mode,
        PickerMode::Directory | PickerMode::SaveFiles
    ));
    ui.set_save_files_mode(request.mode == PickerMode::SaveFiles);
    ui.set_can_accept(can_accept_action(request.mode, &state.save_name));
    ui.set_save_name(request.initial_name.clone().into());
    ui.set_selected_name("".into());
    ui.set_status_message("".into());
    state.active = Some(request);
    reload_picker_directory(ui, &mut state);
    ui.window().set_size(slint::LogicalSize::new(1000.0, 680.0));
    if let Err(error) = ui.window().show() {
        ui.set_status_message(format!("Cannot show file picker: {error}").into());
    }
}

fn select_picker_filter(ui: &PortalPickerWindow, state: &Rc<RefCell<PickerState>>, index: usize) {
    let mut state = state.borrow_mut();
    let Some((filter_count, mode, label)) = state.active.as_ref().map(|request| {
        (
            FILTER_CATEGORY_LABELS.len() + request.filters.len(),
            request.mode,
            picker_filter_label(&request.filters, index).to_owned(),
        )
    }) else {
        return;
    };
    if index >= filter_count {
        ui.set_status_message("The selected file type filter is not available.".into());
        return;
    }
    state.selected_filter = index;
    state.selected_path = None;
    state.selected_paths.clear();
    ui.set_type_filter_index(index as i32);
    ui.set_type_filter_label(label.into());
    ui.set_selected_name("".into());
    ui.set_can_accept(can_accept_action(mode, &state.save_name));
    update_picker_entries(ui, &mut state);
}

fn navigate_picker(
    ui: &PortalPickerWindow,
    state: &Rc<RefCell<PickerState>>,
    requested_path: PathBuf,
) {
    let path = expand_picker_path(requested_path);
    match fs::canonicalize(&path) {
        Ok(path) if path.is_dir() => {
            let mut state = state.borrow_mut();
            state.current_directory = path.clone();
            state.selected_path = None;
            state.selected_paths.clear();
            ui.set_current_path(path.to_string_lossy().to_string().into());
            ui.set_active_place_index(active_place_index(&path));
            ui.set_selected_name("".into());
            let can_accept = state
                .active
                .as_ref()
                .is_some_and(|request| can_accept_action(request.mode, &state.save_name));
            ui.set_can_accept(can_accept);
            ui.set_status_message("".into());
            reload_picker_directory(ui, &mut state);
        }
        Ok(path) => ui.set_status_message(format!("Not a folder: {}", path.display()).into()),
        Err(error) => ui.set_status_message(format!("Cannot open folder: {error}").into()),
    }
}

fn select_picker_entry(
    ui: &PortalPickerWindow,
    state: &Rc<RefCell<PickerState>>,
    path: PathBuf,
    additive: bool,
) {
    let mut state = state.borrow_mut();
    let Some((mode, multiple)) = state
        .active
        .as_ref()
        .map(|request| (request.mode, request.multiple))
    else {
        return;
    };
    let name = path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .to_string();
    let can_accept = match mode {
        PickerMode::Open => {
            if additive && multiple {
                if state.selected_paths.contains(&path) {
                    state.selected_paths.retain(|selected| selected != &path);
                } else {
                    state.selected_paths.push(path.clone());
                }
            } else {
                state.selected_paths.clear();
                state.selected_paths.push(path.clone());
            }
            state.selected_path = state.selected_paths.last().cloned();
            !state.selected_paths.is_empty()
                && state
                    .selected_paths
                    .iter()
                    .all(|selected| !selected.is_dir())
        }
        PickerMode::Directory | PickerMode::SaveFiles => {
            state.selected_path = Some(path.clone());
            state.selected_paths = vec![path.clone()];
            path.is_dir()
        }
        PickerMode::Save => {
            state.selected_path = Some(path.clone());
            state.selected_paths = vec![path.clone()];
            if !path.is_dir() {
                state.save_name = name.clone();
                ui.set_save_name(name.clone().into());
            }
            !state.save_name.trim().is_empty()
        }
    };
    let selected_name = if mode == PickerMode::Open && multiple && state.selected_paths.len() > 1 {
        format!("{} files selected", state.selected_paths.len())
    } else {
        name
    };
    ui.set_selected_name(selected_name.into());
    ui.set_can_accept(can_accept);
    update_picker_entries(ui, &mut state);
}

fn reload_picker_directory(ui: &PortalPickerWindow, state: &mut PickerState) {
    state.entries.clear();
    match fs::read_dir(&state.current_directory) {
        Ok(entries) => {
            for entry in entries {
                match entry {
                    Ok(entry) => state.entries.push(entry.path()),
                    Err(error) => {
                        ui.set_status_message(format!("Cannot read folder entry: {error}").into());
                    }
                }
            }
            state.entries.sort_by(|left, right| {
                right
                    .is_dir()
                    .cmp(&left.is_dir())
                    .then_with(|| left.file_name().cmp(&right.file_name()))
            });
        }
        Err(error) => {
            ui.set_status_message(format!("Cannot read folder: {error}").into());
        }
    }
    update_picker_entries(ui, state);
}

fn update_picker_entries(ui: &PortalPickerWindow, state: &mut PickerState) {
    let filters = state
        .active
        .as_ref()
        .map(|request| request.filters.clone())
        .unwrap_or_default();
    let visible_entries = visible_picker_paths(&state.entries, &filters, state.selected_filter);
    let entries = visible_entries
        .iter()
        .map(|path| {
            let metadata = fs::metadata(path).ok();
            UiPickerEntry {
                name: path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_string()
                    .into(),
                path: path.to_string_lossy().to_string().into(),
                is_dir: path.is_dir(),
                size_label: metadata
                    .filter(|metadata| metadata.is_file())
                    .map(|metadata| format_size(metadata.len()))
                    .unwrap_or_default()
                    .into(),
                type_label: if path.is_dir() {
                    "Folder".to_owned().into()
                } else {
                    file_type_label(path).into()
                },
                selected: state.selected_paths.contains(path),
            }
        })
        .collect::<Vec<_>>();
    if let Some(model) = state.entry_model.as_ref() {
        sync_picker_entry_model(model, &state.visible_entries, &visible_entries, entries);
    } else {
        let model = Rc::new(VecModel::from(entries));
        ui.set_entries(ModelRc::new(model.clone()));
        state.entry_model = Some(model);
    }
    state.visible_entries = visible_entries;
}

fn sync_picker_entry_model(
    model: &VecModel<UiPickerEntry>,
    previous_paths: &[PathBuf],
    visible_paths: &[PathBuf],
    entries: Vec<UiPickerEntry>,
) {
    if previous_paths == visible_paths {
        for (index, entry) in entries.into_iter().enumerate() {
            model.set_row_data(index, entry);
        }
    } else {
        model.set_vec(entries);
    }
}

fn visible_picker_paths(
    entries: &[PathBuf],
    filters: &[PortalFilter],
    selected_filter: usize,
) -> Vec<PathBuf> {
    entries
        .iter()
        .filter(|path| path.is_dir() || picker_filter_matches(filters, selected_filter, path))
        .cloned()
        .collect()
}

fn accept_request(ui: &PortalPickerWindow, state: &Rc<RefCell<PickerState>>) {
    let state_ref = state.borrow();
    let Some(request) = state_ref.active.as_ref() else {
        return;
    };
    let paths = match request.mode {
        PickerMode::Save => {
            let name = state_ref.save_name.trim();
            if name.is_empty()
                || name == "."
                || name == ".."
                || Path::new(name).components().count() != 1
                || Path::new(name).file_name().is_none()
            {
                ui.set_status_message("Enter a valid file name.".into());
                return;
            }
            vec![state_ref.current_directory.join(name)]
        }
        PickerMode::Directory => {
            let Some(path) = state_ref.selected_path.clone() else {
                ui.set_status_message("Select a folder first.".into());
                return;
            };
            if !path.is_dir() {
                ui.set_status_message("Select a folder.".into());
                return;
            }
            vec![path]
        }
        PickerMode::Open => {
            if state_ref.selected_paths.is_empty()
                || state_ref.selected_paths.iter().any(|path| path.is_dir())
            {
                ui.set_status_message("Select one or more files.".into());
                return;
            }
            state_ref.selected_paths.clone()
        }
        PickerMode::SaveFiles => {
            let directory = save_files_target_directory(
                &state_ref.current_directory,
                state_ref.selected_path.as_deref(),
            );
            match unique_save_paths(directory, &request.file_names) {
                Ok(paths) => paths,
                Err(error) => {
                    ui.set_status_message(error.into());
                    return;
                }
            }
        }
    };
    let selected_filter = (state_ref.selected_filter >= FILTER_CATEGORY_LABELS.len())
        .then(|| {
            request
                .filters
                .get(state_ref.selected_filter - FILTER_CATEGORY_LABELS.len())
                .cloned()
        })
        .flatten();
    drop(state_ref);
    finish_request(
        ui,
        state,
        PickerResult {
            accepted: true,
            paths,
            selected_filter,
        },
    );
}

fn save_files_target_directory<'a>(
    current_directory: &'a Path,
    selected_path: Option<&'a Path>,
) -> &'a Path {
    selected_path
        .filter(|path| path.is_dir())
        .unwrap_or(current_directory)
}

fn can_accept_action(mode: PickerMode, save_name: &str) -> bool {
    match mode {
        PickerMode::Save => !save_name.trim().is_empty(),
        PickerMode::SaveFiles => true,
        PickerMode::Open | PickerMode::Directory => false,
    }
}

fn unique_save_paths(directory: &Path, names: &[OsString]) -> Result<Vec<PathBuf>, String> {
    let mut reserved = std::collections::HashSet::new();
    let mut paths = Vec::with_capacity(names.len());
    for name in names {
        let original = directory.join(name);
        if !original.exists() && reserved.insert(original.clone()) {
            paths.push(original);
            continue;
        }

        let file_name = Path::new(name);
        let stem = file_name.file_stem().unwrap_or_default().to_string_lossy();
        let extension = file_name
            .extension()
            .map(|extension| format!(".{}", extension.to_string_lossy()))
            .unwrap_or_default();
        let mut suffix = 1_u64;
        loop {
            let candidate = directory.join(format!("{stem} ({suffix}){extension}"));
            if !candidate.exists() && reserved.insert(candidate.clone()) {
                paths.push(candidate);
                break;
            }
            suffix = suffix
                .checked_add(1)
                .ok_or_else(|| format!("Cannot create a unique name for {}.", name.display()))?;
        }
    }
    Ok(paths)
}

fn finish_request(ui: &PortalPickerWindow, state: &Rc<RefCell<PickerState>>, result: PickerResult) {
    let mut state = state.borrow_mut();
    if let Some(request) = state.active.take() {
        if request.reply.send(result).is_err() {
            eprintln!("[Flowork File Picker] Request caller disconnected before reply.");
        }
    }
    ui.set_can_accept(false);
    if let Err(error) = ui.window().hide() {
        eprintln!("[Flowork File Picker] Cannot hide picker window: {error}");
    }
}

fn cancel_active_request(state: &mut PickerState) -> bool {
    let Some(request) = state.active.take() else {
        return false;
    };
    if request
        .reply
        .send(PickerResult {
            accepted: false,
            paths: Vec::new(),
            selected_filter: None,
        })
        .is_err()
    {
        eprintln!("[Flowork File Picker] Request caller disconnected before cancellation.");
    }
    true
}

fn option_bool(options: &HashMap<String, OwnedValue>, name: &str) -> fdo::Result<bool> {
    options
        .get(name)
        .map(|value| {
            bool::try_from(value.clone()).map_err(|error| {
                fdo::Error::Failed(format!("Invalid {name} portal option: {error}"))
            })
        })
        .unwrap_or(Ok(false))
}

fn option_string(options: &HashMap<String, OwnedValue>, name: &str) -> fdo::Result<Option<String>> {
    options
        .get(name)
        .map(|value| {
            String::try_from(value.clone()).map_err(|error| {
                fdo::Error::Failed(format!("Invalid {name} portal option: {error}"))
            })
        })
        .transpose()
}

fn option_path(options: &HashMap<String, OwnedValue>, name: &str) -> fdo::Result<Option<PathBuf>> {
    let Some(value) = options.get(name) else {
        return Ok(None);
    };
    let mut bytes = Vec::<u8>::try_from(value.clone())
        .map_err(|error| fdo::Error::Failed(format!("Invalid {name} portal option: {error}")))?;
    if bytes.last() == Some(&0) {
        bytes.pop();
    }
    if bytes.is_empty() {
        return Ok(None);
    }
    let path = PathBuf::from(OsString::from_vec(bytes));
    if path.is_dir() {
        let canonical_path = fs::canonicalize(&path).map_err(|error| {
            fdo::Error::Failed(format!(
                "Cannot open requested initial folder {}: {error}",
                path.display()
            ))
        })?;
        Ok(Some(canonical_path))
    } else {
        Err(fdo::Error::Failed(format!(
            "The requested initial folder does not exist: {}",
            path.display()
        )))
    }
}

fn option_file_names(options: &HashMap<String, OwnedValue>) -> fdo::Result<Vec<OsString>> {
    let Some(value) = options.get("files") else {
        return Ok(Vec::new());
    };
    let files = Vec::<Vec<u8>>::try_from(value.clone())
        .map_err(|error| fdo::Error::Failed(format!("Invalid files portal option: {error}")))?;
    files
        .into_iter()
        .map(|mut bytes| {
            if bytes.last() == Some(&0) {
                bytes.pop();
            }
            if bytes.is_empty() || bytes.contains(&0) {
                return Err(fdo::Error::Failed(
                    "SaveFiles contains an empty or invalid file name.".to_owned(),
                ));
            }
            let name = OsString::from_vec(bytes);
            let path = Path::new(&name);
            if path.components().count() != 1 || path.file_name().is_none() {
                return Err(fdo::Error::Failed(format!(
                    "SaveFiles contains an invalid file name: {}",
                    name.display()
                )));
            }
            Ok(name)
        })
        .collect()
}

fn expand_picker_path(path: PathBuf) -> PathBuf {
    let value = path.to_string_lossy();
    if value == "~" {
        home_dir()
    } else if let Some(rest) = value.strip_prefix("~/") {
        home_dir().join(rest)
    } else {
        path
    }
}

fn home_dir() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/"))
}

fn file_uri(path: &Path) -> String {
    let mut uri = String::from("file://");
    for byte in path.as_os_str().as_encoded_bytes() {
        match *byte {
            b'/' | b'-' | b'.' | b'_' | b'~' | b'0'..=b'9' | b'a'..=b'z' | b'A'..=b'Z' => {
                uri.push(*byte as char)
            }
            byte => uri.push_str(&format!("%{byte:02X}")),
        }
    }
    uri
}

fn format_size(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["B", "KB", "MB", "GB"];
    let mut size = bytes as f64;
    let mut unit = 0;
    while size >= 1024.0 && unit < UNITS.len() - 1 {
        size /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{} {}", bytes, UNITS[unit])
    } else {
        format!("{size:.1} {}", UNITS[unit])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_type_filters_classify_common_download_formats() {
        assert_eq!(file_category(Path::new("invoice.pdf")), 1);
        assert_eq!(file_category(Path::new("photo.JPG")), 2);
        assert_eq!(file_category(Path::new("recording.mp3")), 3);
        assert_eq!(file_category(Path::new("movie.mp4")), 4);
        assert_eq!(file_category(Path::new("backup.tar.gz")), 5);
        assert_eq!(file_category(Path::new("unknown.bin")), 6);
        assert_eq!(file_type_label(Path::new("photo.JPG")), "JPG image");
    }

    #[test]
    fn portal_filters_match_globs_and_mime_wildcards() {
        let filters = [
            PortalFilter {
                name: "Images".to_owned(),
                rules: vec![FilterRule::Mime("image/*".to_owned())],
            },
            PortalFilter {
                name: "Documents".to_owned(),
                rules: vec![FilterRule::Glob("*.pdf".to_owned())],
            },
        ];
        assert!(picker_filter_matches(
            &filters,
            FILTER_CATEGORY_LABELS.len(),
            Path::new("photo.PNG")
        ));
        assert!(!picker_filter_matches(
            &filters,
            FILTER_CATEGORY_LABELS.len(),
            Path::new("notes.txt")
        ));
        assert!(picker_filter_matches(
            &filters,
            FILTER_CATEGORY_LABELS.len() + 1,
            Path::new("report.PDF")
        ));
        assert!(!picker_filter_matches(
            &filters,
            FILTER_CATEGORY_LABELS.len() + 1,
            Path::new("report.docx")
        ));
    }

    #[test]
    fn application_filter_is_selected_by_default_instead_of_all_types() {
        let filters = [
            PortalFilter {
                name: "Supported images".to_owned(),
                rules: vec![FilterRule::Mime("image/*".to_owned())],
            },
            PortalFilter {
                name: "Supported documents".to_owned(),
                rules: vec![FilterRule::Glob("*.pdf".to_owned())],
            },
        ];

        assert_eq!(
            default_filter_index(&filters, None),
            FILTER_CATEGORY_LABELS.len()
        );
        assert_eq!(
            default_filter_index(&filters, Some(&filters[1])),
            FILTER_CATEGORY_LABELS.len() + 1
        );
        assert_eq!(default_filter_index(&[], None), 0);

        let selected = default_filter_index(&filters, None);
        assert!(picker_filter_matches(
            &filters,
            selected,
            Path::new("photo.png")
        ));
        assert!(!picker_filter_matches(
            &filters,
            selected,
            Path::new("report.pdf")
        ));
    }

    #[test]
    fn generic_all_files_filter_does_not_override_a_restrictive_upload_filter() {
        let filters = [
            PortalFilter {
                name: "All files".to_owned(),
                rules: vec![FilterRule::Glob("*".to_owned())],
            },
            PortalFilter {
                name: "Video files".to_owned(),
                rules: vec![FilterRule::Mime("video/*".to_owned())],
            },
        ];

        let selected = default_filter_index(&filters, Some(&filters[0]));
        assert_eq!(selected, FILTER_CATEGORY_LABELS.len() + 1);
        assert!(picker_filter_matches(
            &filters,
            selected,
            Path::new("clip.mp4")
        ));
        assert!(picker_filter_matches(
            &filters,
            selected,
            Path::new("clip.mpeg")
        ));
        assert!(!picker_filter_matches(
            &filters,
            selected,
            Path::new("notes.txt")
        ));
        assert_eq!(
            default_filter_index(
                &[
                    PortalFilter {
                        name: "Universal".to_owned(),
                        rules: vec![FilterRule::Mime("*/*".to_owned())],
                    },
                    filters[1].clone(),
                ],
                None,
            ),
            FILTER_CATEGORY_LABELS.len() + 1
        );
    }

    #[test]
    fn active_place_tracks_the_current_folder_and_its_subfolders() {
        let home = home_dir();
        assert_eq!(active_place_index(&home), 0);
        assert_eq!(active_place_index(&home.join("Downloads")), 1);
        assert_eq!(
            active_place_index(&home.join("Downloads").join("nested")),
            1
        );
        assert_eq!(active_place_index(&home.join("Documents")), 2);
        assert_eq!(active_place_index(&home.join("Music")), 5);
        assert_eq!(active_place_index(&home.join("Videos")), 6);
        assert_eq!(active_place_index(&home.join("Public")), 7);
        assert_eq!(active_place_index(&home.join("Templates")), 8);
        assert_eq!(active_place_index(Path::new("/tmp")), -1);
    }

    #[test]
    fn picker_selection_updates_rows_without_replacing_the_list_model() {
        let path = PathBuf::from("/tmp/folder");
        let model = VecModel::from(vec![UiPickerEntry {
            name: "folder".into(),
            path: path.to_string_lossy().to_string().into(),
            is_dir: true,
            size_label: "".into(),
            type_label: "Folder".into(),
            selected: false,
        }]);

        sync_picker_entry_model(
            &model,
            std::slice::from_ref(&path),
            std::slice::from_ref(&path),
            vec![UiPickerEntry {
                name: "folder".into(),
                path: path.to_string_lossy().to_string().into(),
                is_dir: true,
                size_label: "".into(),
                type_label: "Folder".into(),
                selected: true,
            }],
        );

        assert_eq!(model.row_count(), 1);
        assert!(
            model
                .row_data(0)
                .expect("folder row should remain")
                .selected
        );
    }

    #[test]
    fn closing_picker_replies_to_the_active_portal_request_with_cancellation() {
        let (reply_tx, reply_rx) = mpsc::sync_channel(1);
        let mut state = PickerState::default();
        state.active = Some(PickerRequest {
            title: "Upload video".to_owned(),
            accept_label: String::new(),
            mode: PickerMode::Open,
            initial_directory: home_dir(),
            initial_name: String::new(),
            multiple: false,
            file_names: Vec::new(),
            filters: Vec::new(),
            selected_filter: 0,
            reply: reply_tx,
        });

        assert!(cancel_active_request(&mut state));
        assert!(!cancel_active_request(&mut state));
        let result = reply_rx
            .try_recv()
            .expect("closing the picker should answer the portal request");
        assert!(!result.accepted);
        assert!(result.paths.is_empty());
        assert!(result.selected_filter.is_none());
    }

    #[test]
    fn filtered_visible_entry_indices_keep_the_selected_path_aligned() {
        let directory = std::env::temp_dir().join(format!(
            "flowork-picker-filter-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("system clock should be after Unix epoch")
                .as_nanos()
        ));
        fs::create_dir(&directory).expect("temporary filter directory should be created");
        let text = directory.join("notes.txt");
        let image = directory.join("photo.png");
        let folder = directory.join("folder");
        fs::write(&text, b"text").expect("text file should be created");
        fs::write(&image, b"image").expect("image file should be created");
        fs::create_dir(&folder).expect("child folder should be created");

        let entries = vec![text, image.clone(), folder.clone()];
        let visible = visible_picker_paths(&entries, &[], 2);
        assert_eq!(visible, vec![image.clone(), folder]);
        assert_eq!(visible.first(), Some(&image));

        fs::remove_dir_all(&directory).expect("temporary filter directory should be removed");
    }

    #[test]
    fn portal_filter_definition_round_trips() {
        let filter = PortalFilter {
            name: "Images".to_owned(),
            rules: vec![
                FilterRule::Glob("*.png".to_owned()),
                FilterRule::Mime("image/jpeg".to_owned()),
            ],
        };

        assert_eq!(
            PortalFilter::from_raw(filter.to_raw()).expect("filter should decode"),
            filter
        );
    }

    #[test]
    fn current_folder_decodes_the_portals_nul_terminated_path() {
        let directory = std::env::temp_dir().join(format!(
            "flowork-picker-folder-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("system clock should be after Unix epoch")
                .as_nanos()
        ));
        fs::create_dir(&directory).expect("temporary folder should be created");
        let mut bytes = directory.as_os_str().as_encoded_bytes().to_vec();
        bytes.push(0);
        let mut options = HashMap::new();
        options.insert(
            "current_folder".to_owned(),
            OwnedValue::try_from(Value::from(bytes)).expect("byte array should be encoded"),
        );

        assert_eq!(
            option_path(&options, "current_folder").expect("folder option should decode"),
            Some(directory.clone())
        );
        fs::remove_dir(&directory).expect("temporary folder should be removed");
    }

    #[test]
    fn file_uri_percent_encodes_reserved_path_bytes() {
        assert_eq!(
            file_uri(Path::new("/tmp/a file#1.txt")),
            "file:///tmp/a%20file%231.txt"
        );
    }

    #[test]
    fn save_files_generates_distinct_paths_for_duplicate_names() {
        let directory = std::env::temp_dir().join(format!(
            "flowork-picker-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("system clock should be after Unix epoch")
                .as_nanos()
        ));
        fs::create_dir(&directory).expect("temporary test directory should be created");

        let names = [OsString::from("notes.txt"), OsString::from("notes.txt")];
        let paths = unique_save_paths(&directory, &names)
            .expect("duplicate save names should be made unique");
        assert_eq!(
            paths,
            vec![directory.join("notes.txt"), directory.join("notes (1).txt")]
        );
        fs::remove_dir(&directory).expect("temporary test directory should be removed");
    }

    #[test]
    fn save_files_remain_enabled_in_the_current_folder_after_navigation() {
        let parent_directory = std::env::temp_dir().join(format!(
            "flowork-save-target-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("system clock should be after Unix epoch")
                .as_nanos()
        ));
        let current_directory = parent_directory.join("selected-folder");
        let selected_file = parent_directory.join("other.txt");
        fs::create_dir_all(&current_directory).expect("target folder should be created");
        fs::write(&selected_file, b"file").expect("test file should be created");

        assert_eq!(
            save_files_target_directory(&current_directory, None),
            current_directory.as_path()
        );
        assert_eq!(
            save_files_target_directory(&current_directory, Some(&parent_directory)),
            parent_directory.as_path()
        );
        assert_eq!(
            save_files_target_directory(&current_directory, Some(&selected_file)),
            current_directory.as_path()
        );
        fs::remove_dir_all(&parent_directory).expect("temporary folders should be removed");
    }

    #[test]
    fn save_action_stays_enabled_after_entering_another_folder() {
        assert!(can_accept_action(PickerMode::Save, "Instagram.html"));
        assert!(!can_accept_action(PickerMode::Save, "  "));
        assert!(can_accept_action(PickerMode::SaveFiles, ""));
        assert!(!can_accept_action(PickerMode::Open, "Instagram.html"));
        assert!(!can_accept_action(PickerMode::Directory, "Instagram.html"));
    }
}
