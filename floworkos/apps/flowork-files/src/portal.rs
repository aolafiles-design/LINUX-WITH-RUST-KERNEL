use slint::{ComponentHandle, ModelRc, Timer, TimerMode, VecModel};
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

struct PickerRequest {
    title: String,
    accept_label: String,
    mode: PickerMode,
    initial_directory: PathBuf,
    initial_name: String,
    multiple: bool,
    file_names: Vec<OsString>,
    reply: SyncSender<PickerResult>,
}

struct PickerResult {
    accepted: bool,
    paths: Vec<PathBuf>,
}

#[derive(Default)]
struct PickerState {
    active: Option<PickerRequest>,
    queued: VecDeque<PickerRequest>,
    current_directory: PathBuf,
    entries: Vec<PathBuf>,
    selected_path: Option<PathBuf>,
    selected_paths: Vec<PathBuf>,
    save_name: String,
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
        let initial_directory =
            option_path(&options, "current_folder", mode == PickerMode::SaveFiles)?
                .unwrap_or_else(home_dir);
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
        Ok((0, values))
    }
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
            let path = state.borrow().entries.get(index as usize).cloned();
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
            let path = state.borrow().entries.get(index as usize).cloned();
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
        ui.on_save_name_changed(move |name| {
            state.borrow_mut().save_name = name.to_string();
            if let Some(ui) = ui_weak.upgrade() {
                ui.set_can_accept(!state.borrow().save_name.trim().is_empty());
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
    ui.set_dialog_title(request.title.clone().into());
    ui.set_accept_label(request.accept_label.clone().into());
    ui.set_current_path(
        request
            .initial_directory
            .to_string_lossy()
            .to_string()
            .into(),
    );
    ui.set_save_mode(request.mode == PickerMode::Save);
    ui.set_directory_mode(matches!(
        request.mode,
        PickerMode::Directory | PickerMode::SaveFiles
    ));
    ui.set_save_files_mode(request.mode == PickerMode::SaveFiles);
    ui.set_can_accept(request.mode == PickerMode::Save && !request.initial_name.trim().is_empty());
    ui.set_save_name(request.initial_name.clone().into());
    ui.set_selected_name("".into());
    ui.set_status_message("".into());
    state.active = Some(request);
    reload_picker_directory(ui, &mut state);
    if let Err(error) = ui.window().show() {
        ui.set_status_message(format!("Cannot show file picker: {error}").into());
    }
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
            ui.set_selected_name("".into());
            ui.set_can_accept(false);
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
    update_picker_entries(ui, &state);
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

fn update_picker_entries(ui: &PortalPickerWindow, state: &PickerState) {
    let entries = state
        .entries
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
                selected: state.selected_paths.contains(path),
            }
        })
        .collect::<Vec<_>>();
    ui.set_entries(ModelRc::from(Rc::new(VecModel::from(entries))));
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
            let Some(directory) = state_ref
                .selected_path
                .as_ref()
                .filter(|path| path.is_dir())
            else {
                ui.set_status_message("Select a folder first.".into());
                return;
            };
            match unique_save_paths(directory, &request.file_names) {
                Ok(paths) => paths,
                Err(error) => {
                    ui.set_status_message(error.into());
                    return;
                }
            }
        }
    };
    drop(state_ref);
    finish_request(
        ui,
        state,
        PickerResult {
            accepted: true,
            paths,
        },
    );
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

fn option_path(
    options: &HashMap<String, OwnedValue>,
    name: &str,
    null_terminated: bool,
) -> fdo::Result<Option<PathBuf>> {
    let Some(value) = options.get(name) else {
        return Ok(None);
    };
    let mut bytes = Vec::<u8>::try_from(value.clone())
        .map_err(|error| fdo::Error::Failed(format!("Invalid {name} portal option: {error}")))?;
    if null_terminated && bytes.last() == Some(&0) {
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
}
