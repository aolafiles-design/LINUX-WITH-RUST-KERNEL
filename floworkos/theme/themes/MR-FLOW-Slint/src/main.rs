use serde_json::Value;
use slint::{ComponentHandle, Model, ModelRc, SharedString, Timer, TimerMode, VecModel};
use std::cell::RefCell;
use std::collections::{HashSet, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::rc::Rc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

slint::include_modules!();

fn parse_theme_color(value: &str) -> Result<slint::Color, String> {
    let hex = value
        .strip_prefix('#')
        .ok_or_else(|| "theme color must start with #".to_owned())?;
    if hex.len() != 6 {
        return Err("theme color must use #RRGGBB format".to_owned());
    }
    let rgb = u32::from_str_radix(hex, 16)
        .map_err(|error| format!("theme color is not valid hexadecimal: {error}"))?;
    Ok(slint::Color::from_rgb_u8(
        ((rgb >> 16) & 0xff) as u8,
        ((rgb >> 8) & 0xff) as u8,
        (rgb & 0xff) as u8,
    ))
}

fn load_saved_accent() -> Result<Option<slint::Color>, String> {
    let Some(home) = std::env::var_os("HOME") else {
        return Ok(None);
    };
    let path = PathBuf::from(home).join(".config/flowork/theme.json");
    let contents = match fs::read_to_string(&path) {
        Ok(contents) => contents,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("cannot read {}: {error}", path.display())),
    };
    parse_saved_accent(&contents)
        .map(Some)
        .map_err(|error| format!("invalid Flowork theme in {}: {error}", path.display()))
}

fn parse_saved_accent(contents: &str) -> Result<slint::Color, String> {
    let value: Value = serde_json::from_str(contents)
        .map_err(|error| format!("cannot parse theme JSON: {error}"))?;
    let accent = value
        .get("accent_color")
        .and_then(Value::as_str)
        .ok_or_else(|| "theme has no string accent_color".to_owned())?;
    parse_theme_color(accent).map_err(|error| format!("invalid accent_color: {error}"))
}

fn cpu_counters(contents: &str) -> Result<(u64, u64), String> {
    let cpu_line = contents
        .lines()
        .find(|line| line.starts_with("cpu "))
        .ok_or_else(|| "/proc/stat does not contain aggregate CPU counters".to_string())?;
    let values = cpu_line
        .split_whitespace()
        .skip(1)
        .map(|value| {
            value
                .parse::<u64>()
                .map_err(|error| format!("invalid CPU counter '{value}': {error}"))
        })
        .collect::<Result<Vec<_>, _>>()?;
    if values.len() < 4 {
        return Err("aggregate CPU counters are incomplete".to_string());
    }
    let total = values.iter().take(8).try_fold(0_u64, |total, value| {
        total
            .checked_add(*value)
            .ok_or_else(|| "aggregate CPU counters overflowed".to_string())
    })?;
    let idle = values[3]
        .checked_add(values.get(4).copied().unwrap_or_default())
        .ok_or_else(|| "CPU idle counters overflowed".to_string())?;
    Ok((total, idle))
}

fn cpu_usage_percent(previous: (u64, u64), current: (u64, u64)) -> Option<f32> {
    let total_delta = current.0.checked_sub(previous.0)?;
    let idle_delta = current.1.checked_sub(previous.1)?;
    if total_delta == 0 {
        return None;
    }
    Some((1.0 - idle_delta.min(total_delta) as f32 / total_delta as f32) * 100.0)
}

fn processor_model(contents: &str) -> Result<String, String> {
    contents
        .lines()
        .filter_map(|line| line.split_once(':'))
        .find_map(|(key, value)| {
            matches!(key.trim(), "model name" | "Hardware" | "Processor")
                .then(|| value.trim())
                .filter(|value| !value.is_empty())
        })
        .map(str::to_string)
        .ok_or_else(|| "/proc/cpuinfo does not report a processor model".to_string())
}

fn memory_usage(contents: &str) -> Result<String, String> {
    let mut total_kib = None;
    let mut available_kib = None;
    for line in contents.lines() {
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let value = value
            .split_whitespace()
            .next()
            .and_then(|value| value.parse::<u64>().ok());
        match key {
            "MemTotal" => total_kib = value,
            "MemAvailable" => available_kib = value,
            _ => {}
        }
    }
    let total_kib = total_kib.ok_or_else(|| "/proc/meminfo has no MemTotal value".to_string())?;
    let available_kib =
        available_kib.ok_or_else(|| "/proc/meminfo has no MemAvailable value".to_string())?;
    if total_kib == 0 {
        return Err("/proc/meminfo reports zero total memory".to_string());
    }
    let used_kib = total_kib.saturating_sub(available_kib.min(total_kib));
    let kib_per_gib = 1024.0 * 1024.0;
    let used_gib = used_kib as f64 / kib_per_gib;
    let total_gib = total_kib as f64 / kib_per_gib;
    let used_percent = used_kib as f64 / total_kib as f64 * 100.0;
    Ok(format!(
        "{used_gib:.1} / {total_gib:.1} GiB · {used_percent:.0}%"
    ))
}

fn gpu_info_from_nvidia_csv(contents: &str) -> Result<String, String> {
    let line = contents
        .lines()
        .find(|line| !line.trim().is_empty())
        .ok_or_else(|| "nvidia-smi returned no GPU metrics".to_string())?;
    let fields = line.split(',').map(str::trim).collect::<Vec<_>>();
    if fields.len() < 4 {
        return Err("nvidia-smi returned an incomplete GPU metric row".to_string());
    }
    let utilization = fields[1]
        .parse::<u32>()
        .map_err(|error| format!("invalid GPU utilization '{}': {error}", fields[1]))?;
    let memory_used_mib = fields[2]
        .parse::<u64>()
        .map_err(|error| format!("invalid GPU memory use '{}': {error}", fields[2]))?;
    let memory_total_mib = fields[3]
        .parse::<u64>()
        .map_err(|error| format!("invalid GPU memory total '{}': {error}", fields[3]))?;
    if fields[0].is_empty() || memory_total_mib == 0 {
        return Err("nvidia-smi returned invalid GPU name or memory capacity".to_string());
    }
    Ok(format!(
        "{} · {}% · {:.1}/{:.1} GiB",
        fields[0],
        utilization,
        memory_used_mib as f64 / 1024.0,
        memory_total_mib as f64 / 1024.0
    ))
}

fn read_gpu_info() -> Result<String, String> {
    match Command::new("nvidia-smi")
        .args([
            "--query-gpu=name,utilization.gpu,memory.used,memory.total",
            "--format=csv,noheader,nounits",
        ])
        .output()
    {
        Ok(output) if output.status.success() => {
            return gpu_info_from_nvidia_csv(&String::from_utf8_lossy(&output.stdout));
        }
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(format!("could not run nvidia-smi: {error}")),
    }

    let output = Command::new("lspci")
        .arg("-mm")
        .output()
        .map_err(|error| format!("could not inspect installed GPU: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "lspci could not inspect installed GPU: {}",
            output.status
        ));
    }
    let listing = String::from_utf8_lossy(&output.stdout);
    for line in listing.lines() {
        let fields = line.split('"').collect::<Vec<_>>();
        if fields.len() >= 4
            && (fields[1].contains("VGA compatible controller")
                || fields[1].contains("3D controller")
                || fields[1].contains("Display controller"))
        {
            return Ok(format!("{} {} · load unavailable", fields[2], fields[3]));
        }
    }
    Err("no supported GPU monitoring source was found".to_string())
}

macro_rules! apply_saved_accent {
    ($component:expr, $accent:expr) => {
        if let Some(accent) = $accent {
            let theme = $component.global::<Theme>();
            theme.set_accent_cyan(accent);
            theme.set_border_active(accent.with_alpha(0.8));
            theme.set_accent_glow(accent.with_alpha(0.27));
        }
    };
}

struct WorkflowMeta {
    id: i32,
    label: &'static str,
    title: &'static str,
    description: &'static str,
    program: &'static str,
}

const WORKFLOWS: &[WorkflowMeta] = &[
    WorkflowMeta {
        id: 1,
        label: "1. VOCAL",
        title: "Vocal Processor",
        description: "Isolate, denoise, and master studio vocals.",
        program: "/opt/floworkos/bin/flowork-vocal-master",
    },
    WorkflowMeta {
        id: 2,
        label: "2. STEAM SPLIT",
        title: "Stem Separator",
        description: "Separate vocals and backing music from an audio track.",
        program: "/opt/floworkos/bin/flowork-stem-split",
    },
    WorkflowMeta {
        id: 3,
        label: "3. SUNO5S",
        title: "Suno5s Generator",
        description: "Fit an audio file to Suno's 59-second limit.",
        program: "/opt/floworkos/bin/flowork-suno-59s",
    },
    WorkflowMeta {
        id: 4,
        label: "4. TITLE GEN",
        title: "Title Generator",
        description: "Generate title suggestions from a song or artist name.",
        program: "/usr/bin/python3",
    },
    WorkflowMeta {
        id: 5,
        label: "5. BG REMOVE",
        title: "Background Remover",
        description: "Remove an image background and save a transparent PNG.",
        program: "/usr/bin/python3",
    },
    WorkflowMeta {
        id: 6,
        label: "6. YT COVER",
        title: "YouTube Cover Studio",
        description: "Create a YouTube cover from two images and a title.",
        program: "/opt/floworkos/bin/flowork-suno-cover",
    },
    WorkflowMeta {
        id: 7,
        label: "7. 4K RENDER",
        title: "4K Hardware Render",
        description: "Render a 4K video from audio and one or more images.",
        program: "/usr/bin/python3",
    },
    WorkflowMeta {
        id: 8,
        label: "8. TRACK SPLIT",
        title: "Track Splitter",
        description: "Split a long audio file into tracks at silent gaps.",
        program: "/opt/floworkos/bin/flowork-track-split",
    },
];

struct InstalledApplication {
    desktop_id: String,
    name: String,
    description: String,
    category: String,
    icon_name: Option<String>,
    icon: Option<slint::Image>,
    desktop_file: PathBuf,
}

fn application_data_directories() -> Vec<PathBuf> {
    let data_home = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share")));

    let data_dirs = std::env::var_os("XDG_DATA_DIRS")
        .map(|value| {
            std::env::split_paths(&value)
                .filter(|path| path.is_absolute())
                .collect::<Vec<_>>()
        })
        .filter(|paths| !paths.is_empty())
        .unwrap_or_else(|| {
            vec![
                PathBuf::from("/usr/local/share"),
                PathBuf::from("/usr/share"),
            ]
        });

    data_home
        .into_iter()
        .chain(data_dirs)
        .map(|directory| directory.join("applications"))
        .collect()
}

fn collect_desktop_files(directory: &Path, files: &mut Vec<PathBuf>) {
    let entries = match fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return,
        Err(error) => {
            eprintln!(
                "[mr-flow-shell] cannot read application directory {}: {error}",
                directory.display()
            );
            return;
        }
    };

    let mut entries = entries
        .filter_map(|entry| match entry {
            Ok(entry) => Some(entry),
            Err(error) => {
                eprintln!(
                    "[mr-flow-shell] cannot inspect an application entry in {}: {error}",
                    directory.display()
                );
                None
            }
        })
        .collect::<Vec<_>>();
    entries.sort_by_key(|entry| entry.file_name());

    for entry in entries {
        let path = entry.path();
        match entry.file_type() {
            Ok(file_type) if file_type.is_dir() => collect_desktop_files(&path, files),
            Ok(_)
                if path
                    .extension()
                    .is_some_and(|extension| extension == "desktop") =>
            {
                files.push(path);
            }
            Ok(_) => {}
            Err(error) => eprintln!(
                "[mr-flow-shell] cannot inspect application entry {}: {error}",
                path.display()
            ),
        }
    }
}

fn desktop_entry_id(root: &Path, desktop_file: &Path) -> String {
    desktop_file
        .strip_prefix(root)
        .unwrap_or(desktop_file)
        .components()
        .map(|component| component.as_os_str().to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("-")
}

fn desktop_value(value: &str) -> String {
    let mut decoded = String::new();
    let mut chars = value.chars();
    while let Some(character) = chars.next() {
        if character == '\\' {
            match chars.next() {
                Some('s') => decoded.push(' '),
                Some('n') => decoded.push('\n'),
                Some('t') => decoded.push('\t'),
                Some('r') => decoded.push('\r'),
                Some('\\') => decoded.push('\\'),
                Some(other) => {
                    decoded.push('\\');
                    decoded.push(other);
                }
                None => decoded.push('\\'),
            }
        } else {
            decoded.push(character);
        }
    }
    decoded
}

fn parse_desktop_entry(
    contents: &str,
    desktop_id: String,
    desktop_file: PathBuf,
) -> Option<InstalledApplication> {
    let mut in_desktop_entry = false;
    let mut values = std::collections::HashMap::new();
    for line in contents.lines().map(str::trim) {
        if line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            in_desktop_entry = line == "[Desktop Entry]";
            continue;
        }
        if in_desktop_entry {
            if let Some((key, value)) = line.split_once('=') {
                values.insert(key.trim(), value.trim());
            }
        }
    }

    if values.get("Type").copied() != Some("Application")
        || values.get("Hidden").copied() == Some("true")
        || values.get("NoDisplay").copied() == Some("true")
    {
        return None;
    }

    if values.get("Exec").is_none_or(|exec| exec.trim().is_empty())
        && values.get("DBusActivatable").copied() != Some("true")
    {
        return None;
    }

    if let Some(try_exec) = values.get("TryExec") {
        if !program_exists(try_exec.trim()) {
            return None;
        }
    }

    let name = localized_desktop_value(&values, "Name")
        .map(desktop_value)
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| {
            desktop_id
                .strip_suffix(".desktop")
                .unwrap_or(&desktop_id)
                .replace('-', " ")
        });
    let description = localized_desktop_value(&values, "Comment")
        .map(desktop_value)
        .filter(|comment| !comment.trim().is_empty())
        .unwrap_or_else(|| "Installed application".to_string());
    let category = desktop_category(values.get("Categories").copied());

    Some(InstalledApplication {
        desktop_id,
        name,
        description,
        category,
        icon_name: values.get("Icon").map(|value| desktop_value(value)),
        icon: None,
        desktop_file,
    })
}

fn icon_theme_roots() -> Vec<PathBuf> {
    let data_home = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share")));
    let data_dirs = std::env::var_os("XDG_DATA_DIRS")
        .map(|value| {
            std::env::split_paths(&value)
                .filter(|path| path.is_absolute())
                .collect::<Vec<_>>()
        })
        .filter(|paths| !paths.is_empty())
        .unwrap_or_else(|| {
            vec![
                PathBuf::from("/usr/local/share"),
                PathBuf::from("/usr/share"),
            ]
        });
    data_home
        .into_iter()
        .chain(data_dirs)
        .map(|directory| directory.join("icons"))
        .chain(std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".icons")))
        .collect()
}

fn configured_icon_theme() -> String {
    let mut configs = std::env::var_os("HOME")
        .map(PathBuf::from)
        .map(|home| vec![home.join(".config/flowork/theme.json")])
        .unwrap_or_default();
    configs.push(PathBuf::from("/opt/floworkos/theme/current-theme.json"));

    for config in configs {
        let Ok(contents) = fs::read_to_string(config) else {
            continue;
        };
        let theme = serde_json::from_str::<serde_json::Value>(&contents)
            .ok()
            .and_then(|value| value.get("icon_theme")?.as_str().map(str::to_owned));
        if let Some(theme) = theme.filter(|theme| !theme.is_empty()) {
            return theme;
        }
    }

    "hicolor".to_owned()
}

fn theme_icon_directories(theme_dir: &Path) -> (Vec<String>, Vec<String>) {
    let Ok(index) = fs::read_to_string(theme_dir.join("index.theme")) else {
        return (Vec::new(), Vec::new());
    };
    let mut directories = Vec::new();
    let mut inherits = Vec::new();
    let mut in_default_section = true;
    for line in index.lines().map(str::trim) {
        if line.starts_with('[') && line.ends_with(']') {
            in_default_section = line == "[Icon Theme]";
        } else if in_default_section {
            if let Some(value) = line.strip_prefix("Directories=") {
                directories.extend(
                    value
                        .split(',')
                        .filter(|entry| !entry.is_empty())
                        .map(str::to_string),
                );
            } else if let Some(value) = line.strip_prefix("ScaledDirectories=") {
                directories.extend(
                    value
                        .split(',')
                        .filter(|entry| !entry.is_empty())
                        .map(str::to_string),
                );
            } else if let Some(value) = line.strip_prefix("Inherits=") {
                inherits.extend(
                    value
                        .split(',')
                        .filter(|entry| !entry.is_empty())
                        .map(str::to_string),
                );
            }
        }
    }
    (directories, inherits)
}

fn icon_theme_chain(roots: &[PathBuf], preferred_theme: &str) -> Vec<String> {
    let mut pending = VecDeque::from([preferred_theme.to_string()]);
    let mut visited = HashSet::new();
    let mut themes = Vec::new();
    while let Some(theme) = pending.pop_front() {
        if !visited.insert(theme.clone()) {
            continue;
        }
        let mut inherits = Vec::new();
        for root in roots {
            let (_, parent_themes) = theme_icon_directories(&root.join(&theme));
            for parent in parent_themes {
                if !visited.contains(&parent) && !pending.contains(&parent) {
                    inherits.push(parent);
                }
            }
        }
        themes.push(theme);
        pending.extend(inherits);
    }
    themes
}

fn icon_file_candidates(directory: &Path, icon_name: &str) -> Vec<PathBuf> {
    let icon_path = Path::new(icon_name);
    if icon_path.extension().is_some() {
        return vec![directory.join(icon_path)];
    }
    ["svg", "png", "webp", "jpg", "jpeg"]
        .into_iter()
        .map(|extension| directory.join(format!("{icon_name}.{extension}")))
        .collect()
}

fn resolve_application_icon(icon_name: &str) -> Option<PathBuf> {
    let icon_name = icon_name.trim();
    if icon_name.is_empty() {
        return None;
    }
    let icon_path = Path::new(icon_name);
    if icon_path.is_absolute() {
        return icon_path.is_file().then(|| icon_path.to_path_buf());
    }

    let roots = icon_theme_roots();
    let themes = icon_theme_chain(&roots, &configured_icon_theme());
    let mut directories = Vec::new();
    for theme in themes {
        for root in &roots {
            let theme_dir = root.join(&theme);
            let (theme_directories, _) = theme_icon_directories(&theme_dir);
            directories.extend(
                theme_directories
                    .into_iter()
                    .map(|directory| theme_dir.join(directory)),
            );
        }
    }
    directories.extend(
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .into_iter()
            .map(|directory| directory.join("pixmaps")),
    );
    directories.extend(
        std::env::var_os("XDG_DATA_DIRS")
            .map(|value| {
                std::env::split_paths(&value)
                    .filter(|path| path.is_absolute())
                    .map(|directory| directory.join("pixmaps"))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_else(|| {
                vec![
                    PathBuf::from("/usr/local/share/pixmaps"),
                    PathBuf::from("/usr/share/pixmaps"),
                ]
            }),
    );

    directories
        .iter()
        .flat_map(|directory| icon_file_candidates(directory, icon_name))
        .find(|path| path.is_file())
}

fn desktop_category(categories: Option<&str>) -> String {
    let categories = categories
        .unwrap_or_default()
        .split(';')
        .collect::<HashSet<_>>();
    [
        ("Settings", "Settings"),
        ("Network", "Internet"),
        ("WebBrowser", "Internet"),
        ("AudioVideo", "Multimedia"),
        ("Graphics", "Graphics"),
        ("Office", "Office"),
        ("Development", "Development"),
        ("Utility", "Accessories"),
        ("System", "System"),
    ]
    .into_iter()
    .find_map(|(source, category)| categories.contains(source).then(|| category.to_string()))
    .unwrap_or_else(|| "Other".to_string())
}

fn localized_desktop_value<'a>(
    values: &'a std::collections::HashMap<&str, &str>,
    key: &str,
) -> Option<&'a str> {
    let locale = ["LC_ALL", "LC_MESSAGES", "LANG"]
        .into_iter()
        .find_map(|variable| {
            std::env::var(variable)
                .ok()
                .filter(|value| !value.is_empty())
        });
    if let Some(locale) = locale {
        let locale = locale.split(['.', '@']).next().unwrap_or(&locale);
        let mut candidates = vec![locale.to_string()];
        if let Some((language, _)) = locale.split_once('_') {
            candidates.push(language.to_string());
        }
        if let Some(value) = candidates
            .iter()
            .find_map(|locale| values.get(format!("{key}[{locale}]").as_str()).copied())
        {
            return Some(value);
        }
    }
    values.get(key).copied()
}

fn program_exists(program: &str) -> bool {
    let path = Path::new(program);
    if path.components().count() > 1 {
        return path.is_file();
    }
    std::env::var_os("PATH")
        .into_iter()
        .flat_map(|paths| std::env::split_paths(&paths).collect::<Vec<_>>())
        .any(|directory| directory.join(program).is_file())
}

fn installed_applications() -> Vec<InstalledApplication> {
    let roots = application_data_directories();
    scan_application_directories(&roots)
}

fn scan_application_directories(roots: &[PathBuf]) -> Vec<InstalledApplication> {
    let mut seen_ids = HashSet::new();
    let mut applications = Vec::new();
    for root in roots {
        let mut desktop_files = Vec::new();
        collect_desktop_files(root, &mut desktop_files);
        for desktop_file in desktop_files {
            let desktop_id = desktop_entry_id(root, &desktop_file);
            if !seen_ids.insert(desktop_id.clone()) {
                continue;
            }
            let contents = match fs::read_to_string(&desktop_file) {
                Ok(contents) => contents,
                Err(error) => {
                    eprintln!(
                        "[mr-flow-shell] cannot read application entry {}: {error}",
                        desktop_file.display()
                    );
                    continue;
                }
            };
            if let Some(mut application) = parse_desktop_entry(&contents, desktop_id, desktop_file)
            {
                application.icon = application
                    .icon_name
                    .as_deref()
                    .and_then(resolve_application_icon)
                    .and_then(|path| match slint::Image::load_from_path(&path) {
                        Ok(image) => Some(image),
                        Err(error) => {
                            eprintln!(
                                "[mr-flow-shell] cannot load app icon {}: {error}",
                                path.display()
                            );
                            None
                        }
                    });
                applications.push(application);
            }
        }
    }
    applications.sort_by(|left, right| {
        left.name
            .to_lowercase()
            .cmp(&right.name.to_lowercase())
            .then_with(|| left.desktop_id.cmp(&right.desktop_id))
    });
    applications
}

fn application_search_model(
    applications: &[InstalledApplication],
    query: &str,
    columns: i32,
) -> ModelRc<ApplicationEntry> {
    application_menu_model(applications, query, "All", columns)
}

fn application_menu_model(
    applications: &[InstalledApplication],
    query: &str,
    category: &str,
    columns: i32,
) -> ModelRc<ApplicationEntry> {
    let query = query.trim().to_lowercase();
    let columns = columns.max(1);
    let entries: Vec<ApplicationEntry> = applications
        .iter()
        .enumerate()
        .filter(|(_, application)| {
            application_matches(application, &query)
                && (category == "All"
                    || (category == "Recent"
                        && matches!(
                            application.desktop_id.as_str(),
                            "google-chrome.desktop" | "code.desktop"
                        ))
                    || application.category == category)
        })
        .enumerate()
        .map(
            |(visible_index, (application_id, application))| ApplicationEntry {
                id: application_id as i32,
                row: visible_index as i32 / columns,
                column: visible_index as i32 % columns,
                name: SharedString::from(application.name.as_str()),
                description: SharedString::from(application.description.as_str()),
                category: SharedString::from(application.category.as_str()),
                desktop_id: SharedString::from(application.desktop_id.as_str()),
                icon: application.icon.clone().unwrap_or_default(),
                has_icon: application.icon.is_some(),
            },
        )
        .collect();
    ModelRc::from(Rc::new(VecModel::from(entries)))
}

fn application_columns(width: u32) -> i32 {
    ((width.saturating_sub(64) / 200).clamp(2, 10)) as i32
}

fn compact_taskbar_title(title: &str) -> String {
    let title = title.trim_start_matches(['/', '-', ' ']);
    let mut chars = title.chars();
    let compact = chars.by_ref().take(8).collect::<String>();
    if chars.next().is_some() {
        let mut compact = title.chars().take(7).collect::<String>();
        compact = compact.trim_end().to_string();
        compact.push('…');
        compact
    } else {
        compact
    }
}

fn running_windows_model(own_pid: u32) -> Result<ModelRc<DesktopWindowEntry>, String> {
    let output = Command::new("wmctrl")
        .arg("-lp")
        .output()
        .map_err(|error| format!("Could not list open windows: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "wmctrl could not list open windows: {}",
            output.status
        ));
    }

    let workspace_output = Command::new("wmctrl")
        .arg("-d")
        .output()
        .map_err(|error| format!("Could not inspect the current workspace: {error}"))?;
    if !workspace_output.status.success() {
        return Err(format!(
            "wmctrl could not inspect the current workspace: {}",
            workspace_output.status
        ));
    }
    let workspace_output = String::from_utf8_lossy(&workspace_output.stdout);
    let active_workspace = workspace_entries_from_listing(&workspace_output)
        .into_iter()
        .find(|workspace| workspace.active)
        .map(|workspace| workspace.id)
        .ok_or_else(|| "wmctrl did not report an active workspace".to_string())?;
    let active_window = active_window_id()?;
    let windows = desktop_window_entries(
        &String::from_utf8_lossy(&output.stdout),
        own_pid,
        active_workspace,
        active_window.as_deref(),
    );
    Ok(ModelRc::from(Rc::new(VecModel::from(windows))))
}

fn desktop_window_entries(
    output: &str,
    own_pid: u32,
    active_workspace: i32,
    active_window_id: Option<&str>,
) -> Vec<DesktopWindowEntry> {
    output
        .lines()
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            let id = fields.next()?;
            let desktop = fields.next()?.parse::<i32>().ok()?;
            let pid = fields.next()?.parse::<u32>().ok()?;
            let _host = fields.next()?;
            let title = fields.collect::<Vec<_>>().join(" ");
            if (desktop != active_workspace && desktop != -1)
                || pid == own_pid
                || !valid_window_id(id)
                || title.trim().is_empty()
                || title.contains("xfce4-panel")
                || title == "FloworkClickOverlay"
                || title == "xfce4-notifyd"
                || title == "MR. FLOW — Spatial Linux Shell"
                || title == "MR. FLOW Slint Panel"
                || title == "MR. FLOW Applications"
            {
                return None;
            }
            let taskbar_title = compact_taskbar_title(&title);
            Some(DesktopWindowEntry {
                id: SharedString::from(id),
                title: SharedString::from(title),
                taskbar_title: SharedString::from(taskbar_title),
                active: active_window_id.is_some_and(|active_id| window_ids_match(active_id, id)),
            })
        })
        .collect::<Vec<_>>()
}

fn window_ids_match(left: &str, right: &str) -> bool {
    fn numeric_id(id: &str) -> Option<u64> {
        u64::from_str_radix(id.strip_prefix("0x")?, 16).ok()
    }

    matches!((numeric_id(left), numeric_id(right)), (Some(left), Some(right)) if left == right)
}

fn close_application_window(window_id: &str, own_pid: u32) -> Result<(), String> {
    if !valid_window_id(window_id) {
        return Err(format!("Invalid window id: {window_id}"));
    }
    let output = Command::new("wmctrl")
        .arg("-lp")
        .output()
        .map_err(|error| format!("Could not validate window {window_id}: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "wmctrl could not validate window {window_id}: {}",
            output.status
        ));
    }
    if !is_external_window_id(&String::from_utf8_lossy(&output.stdout), own_pid, window_id) {
        return Err(format!(
            "Window {window_id} is no longer an open application window"
        ));
    }

    let close = Command::new("wmctrl")
        .args(["-ic", window_id])
        .output()
        .map_err(|error| format!("Could not close window {window_id}: {error}"))?;
    if close.status.success() {
        Ok(())
    } else {
        Err(format!(
            "wmctrl could not close window {window_id}: {}",
            close.status
        ))
    }
}

fn workspace_entries_from_listing(output: &str) -> Vec<WorkspaceEntry> {
    output
        .lines()
        .filter_map(|line| {
            let fields = line.split_whitespace().collect::<Vec<_>>();
            let id = fields.first()?.parse::<i32>().ok()?;
            let active = fields.get(1).is_some_and(|field| *field == "*");
            let name = fields
                .iter()
                .position(|field| *field == "WA:")
                .and_then(|index| fields.get(index + 3..))
                .map(|name| name.join(" "))
                .filter(|name| !name.trim().is_empty())
                .unwrap_or_else(|| format!("Workspace {}", id + 1));
            Some(WorkspaceEntry {
                id,
                name: SharedString::from(name),
                active,
            })
        })
        .collect()
}

fn workspace_windows_from_listing(
    output: &str,
    own_pid: u32,
    desktop_width: u32,
    desktop_height: u32,
) -> Vec<WorkspaceWindowEntry> {
    let desktop_width = desktop_width.max(1) as f64;
    let desktop_height = desktop_height.max(1) as f64;
    output
        .lines()
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            let id = fields.next()?;
            let desktop_id = fields.next()?.parse::<i32>().ok()?;
            let pid = fields.next()?.parse::<u32>().ok()?;
            let x = fields.next()?.parse::<i32>().ok()?;
            let y = fields.next()?.parse::<i32>().ok()?;
            let width = fields.next()?.parse::<u32>().ok()?;
            let height = fields.next()?.parse::<u32>().ok()?;
            let _host = fields.next()?;
            let title = fields.collect::<Vec<_>>().join(" ");
            if pid == own_pid
                || !valid_window_id(id)
                || desktop_id < -1
                || title.trim().is_empty()
                || title.contains("xfce4-panel")
            {
                return None;
            }

            let left = x.max(0) as f64;
            let top = y.max(0) as f64;
            let right = (x.saturating_add(i32::try_from(width).unwrap_or(i32::MAX))).max(0) as f64;
            let bottom =
                (y.saturating_add(i32::try_from(height).unwrap_or(i32::MAX))).max(0) as f64;
            let left = left.min(desktop_width);
            let top = top.min(desktop_height);
            let right = right.min(desktop_width);
            let bottom = bottom.min(desktop_height);
            if right <= left || bottom <= top {
                return None;
            }

            Some(WorkspaceWindowEntry {
                desktop_id,
                x: (left / desktop_width) as f32,
                y: (top / desktop_height) as f32,
                width: ((right - left) / desktop_width) as f32,
                height: ((bottom - top) / desktop_height) as f32,
                title: SharedString::from(title),
            })
        })
        .collect()
}

fn workspace_overview_models(
    own_pid: u32,
) -> Result<(ModelRc<WorkspaceEntry>, ModelRc<WorkspaceWindowEntry>), String> {
    let desktops = Command::new("wmctrl")
        .arg("-d")
        .output()
        .map_err(|error| format!("Could not list workspaces: {error}"))?;
    if !desktops.status.success() {
        return Err(format!(
            "wmctrl could not list workspaces: {}",
            desktops.status
        ));
    }
    let workspaces = workspace_entries_from_listing(&String::from_utf8_lossy(&desktops.stdout));
    if workspaces.is_empty() {
        return Err("wmctrl did not report any workspaces".to_string());
    }

    let (desktop_width, desktop_height) = current_desktop_size()?;
    let windows = Command::new("wmctrl")
        .arg("-lpG")
        .output()
        .map_err(|error| format!("Could not inspect workspace windows: {error}"))?;
    if !windows.status.success() {
        return Err(format!(
            "wmctrl could not inspect workspace windows: {}",
            windows.status
        ));
    }
    let windows = workspace_windows_from_listing(
        &String::from_utf8_lossy(&windows.stdout),
        own_pid,
        desktop_width,
        desktop_height,
    );
    Ok((
        ModelRc::from(Rc::new(VecModel::from(workspaces))),
        ModelRc::from(Rc::new(VecModel::from(windows))),
    ))
}

fn switch_to_workspace(workspace_id: i32) -> Result<(), String> {
    let desktops = Command::new("wmctrl")
        .arg("-d")
        .output()
        .map_err(|error| format!("Could not inspect workspaces before switching: {error}"))?;
    if !desktops.status.success() {
        return Err(format!(
            "wmctrl could not inspect workspaces before switching: {}",
            desktops.status
        ));
    }
    if !workspace_entries_from_listing(&String::from_utf8_lossy(&desktops.stdout))
        .iter()
        .any(|workspace| workspace.id == workspace_id)
    {
        return Err(format!("Unknown workspace id: {workspace_id}"));
    }

    let output = Command::new("wmctrl")
        .args(["-s", &workspace_id.to_string()])
        .output()
        .map_err(|error| format!("Could not switch to workspace {workspace_id}: {error}"))?;
    if output.status.success() {
        Ok(())
    } else {
        Err(format!(
            "wmctrl could not switch to workspace {workspace_id}: {}",
            output.status
        ))
    }
}

fn create_workspace() -> Result<i32, String> {
    let output = Command::new("wmctrl")
        .arg("-d")
        .output()
        .map_err(|error| format!("Could not inspect workspaces before adding one: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "wmctrl could not inspect workspaces before adding one: {}",
            output.status
        ));
    }

    let workspaces = workspace_entries_from_listing(&String::from_utf8_lossy(&output.stdout));
    let next_workspace_id = workspaces
        .iter()
        .map(|workspace| workspace.id)
        .max()
        .ok_or_else(|| "wmctrl did not report any workspaces".to_string())?
        .checked_add(1)
        .ok_or_else(|| "Cannot add another workspace: workspace id limit reached".to_string())?;
    let workspace_count = next_workspace_id
        .checked_add(1)
        .ok_or_else(|| "Cannot add another workspace: workspace count limit reached".to_string())?;

    let resize = Command::new("wmctrl")
        .args(["-n", &workspace_count.to_string()])
        .output()
        .map_err(|error| format!("Could not add workspace {workspace_count}: {error}"))?;
    if !resize.status.success() {
        return Err(format!(
            "wmctrl could not add workspace {workspace_count}: {}",
            resize.status
        ));
    }

    let verify = Command::new("wmctrl")
        .arg("-d")
        .output()
        .map_err(|error| format!("Could not verify workspace {next_workspace_id}: {error}"))?;
    if !verify.status.success() {
        return Err(format!(
            "wmctrl could not verify workspace {next_workspace_id}: {}",
            verify.status
        ));
    }
    if !workspace_entries_from_listing(&String::from_utf8_lossy(&verify.stdout))
        .iter()
        .any(|workspace| workspace.id == next_workspace_id)
    {
        return Err(format!(
            "The window manager did not create workspace {next_workspace_id}"
        ));
    }

    switch_to_workspace(next_workspace_id)?;
    Ok(next_workspace_id)
}

fn active_window_id() -> Result<Option<String>, String> {
    let output = Command::new("xprop")
        .args(["-root", "_NET_ACTIVE_WINDOW"])
        .output()
        .map_err(|error| format!("Could not inspect the active window: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "xprop could not inspect the active window: {}",
            output.status
        ));
    }

    let value = String::from_utf8_lossy(&output.stdout);
    let active = value
        .split_once('#')
        .map(|(_, active)| active.trim().split(',').next().unwrap_or_default().trim())
        .filter(|active| valid_window_id(active))
        .map(str::to_string);
    Ok(active)
}

fn pointer_position() -> Result<(i32, i32), String> {
    let output = Command::new("xdotool")
        .args(["getmouselocation", "--shell"])
        .output()
        .map_err(|error| format!("Could not inspect the pointer position: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "xdotool could not inspect the pointer position: {}",
            output.status
        ));
    }

    let output = String::from_utf8_lossy(&output.stdout);
    let mut x = None;
    let mut y = None;
    for line in output.lines() {
        if let Some(value) = line.strip_prefix("X=") {
            x = value.parse::<i32>().ok();
        } else if let Some(value) = line.strip_prefix("Y=") {
            y = value.parse::<i32>().ok();
        }
    }
    match (x, y) {
        (Some(x), Some(y)) => Ok((x, y)),
        _ => Err("xdotool returned an invalid pointer position".to_string()),
    }
}

fn point_inside_rect(point: (i32, i32), x: i32, y: i32, width: i32, height: i32) -> bool {
    let (point_x, point_y) = point;
    point_x >= x
        && point_y >= y
        && point_x < x.saturating_add(width)
        && point_y < y.saturating_add(height)
}

fn window_id_for_title(title: &str) -> Result<Option<String>, String> {
    let output = Command::new("wmctrl")
        .arg("-lp")
        .output()
        .map_err(|error| format!("Could not find window '{title}': {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "wmctrl could not find window '{title}': {}",
            output.status
        ));
    }

    let windows = String::from_utf8_lossy(&output.stdout);
    Ok(window_id_by_title(&windows, std::process::id(), title).map(str::to_string))
}

fn desktop_size_from_listing(desktops: &str) -> Option<(u32, u32)> {
    let parsed = desktops.lines().filter_map(|line| {
        let fields = line.split_whitespace().collect::<Vec<_>>();
        let geometry_index = fields.iter().position(|field| *field == "DG:")?;
        let geometry = fields.get(geometry_index + 1)?;
        let (width, height) = geometry.split_once('x')?;
        let size = (width.parse().ok()?, height.parse().ok()?);
        Some((fields.get(1).is_some_and(|field| *field == "*"), size))
    });

    let mut first = None;
    for (is_active, size) in parsed {
        if is_active {
            return Some(size);
        }
        first.get_or_insert(size);
    }
    first
}

fn current_desktop_size() -> Result<(u32, u32), String> {
    let output = Command::new("wmctrl")
        .arg("-d")
        .output()
        .map_err(|error| format!("Could not inspect desktop dimensions: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "wmctrl could not inspect desktop dimensions: {}",
            output.status
        ));
    }
    desktop_size_from_listing(&String::from_utf8_lossy(&output.stdout))
        .ok_or_else(|| "wmctrl did not report valid desktop dimensions".to_string())
}

fn set_window_above(window_id: &str) -> Result<(), String> {
    if !valid_window_id(window_id) {
        return Err(format!("Invalid window id for panel menu: {window_id}"));
    }
    let output = Command::new("wmctrl")
        .args([
            "-i",
            "-r",
            window_id,
            "-b",
            "add,above,skip_taskbar,skip_pager",
        ])
        .output()
        .map_err(|error| format!("Could not raise the Slint Applications menu: {error}"))?;
    if output.status.success() {
        Ok(())
    } else {
        Err(format!(
            "wmctrl could not raise the Slint Applications menu: {}",
            output.status
        ))
    }
}

fn apply_header_dock_properties() -> Result<bool, String> {
    let output = Command::new("wmctrl")
        .arg("-lp")
        .output()
        .map_err(|error| format!("Could not find the Slint panel window: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "wmctrl could not find the Slint panel window: {}",
            output.status
        ));
    }

    let windows = String::from_utf8_lossy(&output.stdout);
    let (window_id, is_mapped) = if let Some(window_id) =
        window_id_by_title(&windows, std::process::id(), "MR. FLOW Slint Panel")
    {
        (window_id.to_string(), true)
    } else {
        let output = Command::new("xwininfo")
            .args(["-root", "-tree"])
            .output()
            .map_err(|error| format!("Could not find the Slint panel window: {error}"))?;
        if !output.status.success() {
            return Err(format!(
                "xwininfo could not find the Slint panel window: {}",
                output.status
            ));
        }
        let tree = String::from_utf8_lossy(&output.stdout);
        let Some(window_id) = window_id_by_tree_title(&tree, "MR. FLOW Slint Panel") else {
            return Ok(false);
        };
        (window_id.to_string(), false)
    };

    let properties = Command::new("xprop")
        .args([
            "-id",
            &window_id,
            "_NET_WM_WINDOW_TYPE",
            "_NET_WM_STATE",
            "_NET_WM_STRUT",
            "_NET_WM_STRUT_PARTIAL",
        ])
        .output()
        .map_err(|error| format!("Could not inspect the Slint header properties: {error}"))?;
    if !properties.status.success() {
        return Err(format!(
            "xprop could not inspect the Slint header properties: {}",
            properties.status
        ));
    }
    let properties = String::from_utf8_lossy(&properties.stdout);

    if !properties.contains("_NET_WM_WINDOW_TYPE_DOCK") {
        let type_update = Command::new("xprop")
            .args([
                "-id",
                &window_id,
                "-f",
                "_NET_WM_WINDOW_TYPE",
                "32a",
                "-set",
                "_NET_WM_WINDOW_TYPE",
                "_NET_WM_WINDOW_TYPE_DOCK",
            ])
            .output()
            .map_err(|error| format!("Could not mark the Slint header as a dock: {error}"))?;
        if !type_update.status.success() {
            return Err(format!(
                "xprop could not mark the Slint header as a dock: {}",
                type_update.status
            ));
        }
    }

    let required_states = [
        "_NET_WM_STATE_ABOVE",
        "_NET_WM_STATE_STICKY",
        "_NET_WM_STATE_SKIP_TASKBAR",
        "_NET_WM_STATE_SKIP_PAGER",
    ];
    if is_mapped
        && required_states
            .iter()
            .any(|state| !window_has_state(&properties, state))
    {
        let state_update = Command::new("wmctrl")
            .args([
                "-i",
                "-r",
                &window_id,
                "-b",
                "add,above,sticky,skip_taskbar,skip_pager",
            ])
            .output()
            .map_err(|error| format!("Could not raise the Slint header panel: {error}"))?;
        if !state_update.status.success() {
            return Err(format!(
                "wmctrl could not raise the Slint header panel: {}",
                state_update.status
            ));
        }
    }

    let (desktop_width, _) = current_desktop_size()?;
    let legacy_strut = "0, 0, 56, 0".to_string();
    let partial_strut = format!(
        "0, 0, 56, 0, 0, 0, 0, 0, 0, {}, 0, 0",
        desktop_width.saturating_sub(1)
    );
    if !properties.contains(&legacy_strut) {
        let strut_update = Command::new("xprop")
            .args([
                "-id",
                &window_id,
                "-f",
                "_NET_WM_STRUT",
                "32c",
                "-set",
                "_NET_WM_STRUT",
                "0, 0, 56, 0",
            ])
            .output()
            .map_err(|error| format!("Could not reserve space for the Slint header: {error}"))?;
        if !strut_update.status.success() {
            return Err(format!(
                "xprop could not reserve space for the Slint header: {}",
                strut_update.status
            ));
        }
    }
    if !properties.contains(&partial_strut) {
        let strut_update = Command::new("xprop")
            .args([
                "-id",
                &window_id,
                "-f",
                "_NET_WM_STRUT_PARTIAL",
                "32c",
                "-set",
                "_NET_WM_STRUT_PARTIAL",
                &partial_strut,
            ])
            .output()
            .map_err(|error| format!("Could not reserve the Slint header work area: {error}"))?;
        if !strut_update.status.success() {
            return Err(format!(
                "xprop could not reserve the Slint header work area: {}",
                strut_update.status
            ));
        }
    }

    Ok(is_mapped)
}

fn activate_window(window_id: &str) -> Result<(), String> {
    if !valid_window_id(window_id) {
        return Err(format!("Invalid window id: {window_id}"));
    }
    let output = Command::new("wmctrl")
        .args(["-ia", window_id])
        .output()
        .map_err(|error| format!("Could not activate window {window_id}: {error}"))?;
    if output.status.success() {
        Ok(())
    } else {
        Err(format!(
            "wmctrl could not activate window {window_id}: {}",
            output.status
        ))
    }
}

fn application_matches(application: &InstalledApplication, query: &str) -> bool {
    let query = query.trim().to_lowercase();
    query.is_empty()
        || application.name.to_lowercase().contains(&query)
        || application.description.to_lowercase().contains(&query)
        || application.desktop_id.to_lowercase().contains(&query)
}

fn find_application_id(applications: &[InstalledApplication], query: &str) -> Option<i32> {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return None;
    }
    applications
        .iter()
        .position(|application| application_matches(application, &query))
        .and_then(|index| i32::try_from(index).ok())
}

fn launch_application(
    applications: &[InstalledApplication],
    application_id: i32,
) -> Result<&str, String> {
    let application = usize::try_from(application_id)
        .ok()
        .and_then(|index| applications.get(index))
        .ok_or_else(|| format!("Unknown installed application id: {application_id}"))?;

    let application_name = application.name.clone();
    let desktop_file = application.desktop_file.clone();
    let (launch_sender, launch_receiver) = std::sync::mpsc::sync_channel(1);
    std::thread::Builder::new()
        .name("mr-flow-app-launch".to_string())
        .spawn(move || {
            let child = Command::new("gio")
                .arg("launch")
                .arg(desktop_file)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn();
            let mut child = match child {
                Ok(child) => {
                    if launch_sender.send(Ok(())).is_err() {
                        eprintln!(
                            "[mr-flow-shell] lost launch confirmation for {application_name}"
                        );
                    }
                    child
                }
                Err(error) => {
                    let _ = launch_sender.send(Err(error.to_string()));
                    return;
                }
            };
            match child.wait() {
                Ok(status) if status.success() => {}
                Ok(status) => eprintln!(
                    "[mr-flow-shell] could not launch {application_name}: gio exited with {status}"
                ),
                Err(error) => eprintln!(
                    "[mr-flow-shell] could not monitor launch of {application_name}: {error}"
                ),
            }
        })
        .map_err(|error| format!("Could not start launcher for {}: {error}", application.name))?;
    launch_receiver
        .recv()
        .map_err(|error| format!("Could not confirm launch of {}: {error}", application.name))?
        .map_err(|error| format!("Could not launch {}: {error}", application.name))?;
    Ok(&application.name)
}

fn checked_command(program: &str, args: &[&str], action: &str) -> Result<String, String> {
    let output = Command::new(program)
        .args(args)
        .output()
        .map_err(|error| format!("Could not {action}: {error}"))?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
    } else {
        let detail = String::from_utf8_lossy(&output.stderr).trim().to_string();
        Err(if detail.is_empty() {
            format!(
                "Could not {action} ({} exited with {}).",
                program, output.status
            )
        } else {
            format!("Could not {action}: {detail}")
        })
    }
}

fn router_api_request(path: &str, body: Option<&str>) -> Result<Value, String> {
    let url = format!("http://127.0.0.1:9099/auth/router/{path}");
    let mut command = Command::new("curl");
    command.args(["--fail", "--silent", "--show-error", "--max-time", "5"]);
    if let Some(body) = body {
        command.args([
            "--request",
            "POST",
            "--header",
            "Content-Type: application/json",
            "--data-binary",
            body,
        ]);
    }
    let output = command
        .arg(&url)
        .output()
        .map_err(|error| format!("Could not contact the Connector: {error}"))?;
    if !output.status.success() {
        let detail = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(if detail.is_empty() {
            format!("Connector request failed ({})", output.status)
        } else {
            format!("Connector request failed: {detail}")
        });
    }
    let response: Value = serde_json::from_slice(&output.stdout)
        .map_err(|error| format!("Connector returned invalid JSON: {error}"))?;
    if response.get("success") == Some(&Value::Bool(false)) {
        return Err(response
            .get("error")
            .and_then(Value::as_str)
            .unwrap_or("Connector rejected the request.")
            .to_string());
    }
    Ok(response)
}

fn router_status_label() -> Result<String, String> {
    let status = router_api_request("status", None)?;
    let provider = status
        .get("active_provider")
        .and_then(Value::as_str)
        .unwrap_or("unknown")
        .to_uppercase();
    let healthy = status
        .get("healthy_count")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let total = status
        .get("total_accounts")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let cooldown = status
        .get("cooldown_count")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    Ok(format!(
        "ONLINE · {provider} · {healthy}/{total} ready · {cooldown} cooldown"
    ))
}

fn launch_router_action(program: &str, args: &[&str], label: &str) -> Result<String, String> {
    Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| format!("Could not launch {label}: {error}"))?;
    Ok(format!("Launched {label}."))
}

fn handle_router_action(action: &str) -> Result<String, String> {
    if let Some(provider) = action.strip_prefix("provider:") {
        if !matches!(provider, "connector" | "ollama" | "9router") {
            return Err(format!("Unsupported MrFlow provider: {provider}"));
        }
        let body = serde_json::json!({ "active_provider": provider }).to_string();
        router_api_request("provider-config", Some(&body))?;
        return router_status_label();
    }

    match action {
        "refresh" => router_status_label(),
        "sync" => {
            let response = router_api_request("sync-cloud", Some("{}"))?;
            Ok(response
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("Cloud vault sync completed.")
                .to_string())
        }
        "clear" => {
            let response = router_api_request("clear-cooldown", Some("{}"))?;
            let cleared = response
                .get("cleared_count")
                .and_then(Value::as_u64)
                .unwrap_or(0);
            Ok(format!("Cleared cooldowns for {cleared} accounts."))
        }
        "dashboard" => launch_router_action(
            "/opt/floworkos/connector/bin/mrflow-router",
            &[],
            "Connector Dashboard",
        ),
        "cli" => launch_router_action("/usr/local/bin/mrflow-terminal", &[], "MrFlow CLI"),
        "sidebar" => launch_router_action(
            "/usr/local/bin/mrflow-sidebar",
            &["toggle"],
            "MrFlow Sidebar",
        ),
        _ => Err(format!("Unknown Connector action: {action}")),
    }
}

fn audio_status() -> Result<(f32, bool), String> {
    let volume = checked_command(
        "pactl",
        &["get-sink-volume", "@DEFAULT_SINK@"],
        "read the default audio volume",
    )?;
    let percentage = volume
        .split_whitespace()
        .find_map(|field| field.strip_suffix('%')?.parse::<f32>().ok())
        .ok_or_else(|| format!("Could not parse default audio volume: {volume}"))?;
    let mute = checked_command(
        "pactl",
        &["get-sink-mute", "@DEFAULT_SINK@"],
        "read the default audio mute state",
    )?;
    let muted = match mute.trim() {
        "Mute: yes" => true,
        "Mute: no" => false,
        other => return Err(format!("Could not parse default audio mute state: {other}")),
    };
    Ok((percentage.clamp(0.0, 100.0), muted))
}

fn set_audio_volume(value: f32) -> Result<(), String> {
    if !value.is_finite() {
        return Err("Audio volume must be a finite number".to_string());
    }
    let percentage = format!("{}%", value.clamp(0.0, 100.0).round() as u32);
    checked_command(
        "pactl",
        &["set-sink-volume", "@DEFAULT_SINK@", &percentage],
        "set the default audio volume",
    )?;
    Ok(())
}

fn toggle_audio_mute() -> Result<bool, String> {
    checked_command(
        "pactl",
        &["set-sink-mute", "@DEFAULT_SINK@", "toggle"],
        "toggle the default audio mute state",
    )?;
    audio_status().map(|(_, muted)| muted)
}

fn wifi_radio_enabled() -> Result<bool, String> {
    match checked_command("nmcli", &["radio", "wifi"], "read Wi-Fi radio state")?.as_str() {
        "enabled" => Ok(true),
        "disabled" => Ok(false),
        state => Err(format!("Could not parse Wi-Fi radio state: {state}")),
    }
}

fn set_wifi_radio(enabled: bool) -> Result<(), String> {
    checked_command(
        "nmcli",
        &["radio", "wifi", if enabled { "on" } else { "off" }],
        "change Wi-Fi radio state",
    )?;
    Ok(())
}

fn connected_displays() -> Result<Vec<String>, String> {
    let output = checked_command("xrandr", &["--query"], "inspect connected displays")?;
    let displays = output
        .lines()
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            let name = fields.next()?;
            (fields.next()? == "connected").then(|| name.to_string())
        })
        .collect::<Vec<_>>();
    if displays.is_empty() {
        return Err("No connected X11 displays were found for contrast control".to_string());
    }
    Ok(displays)
}

fn contrast_level_from_gamma(gamma: f32) -> f32 {
    ((gamma - 0.6) / 0.8 * 100.0).clamp(0.0, 100.0)
}

fn current_contrast_level() -> Result<f32, String> {
    let output = checked_command(
        "xrandr",
        &["--verbose", "--current"],
        "read display contrast",
    )?;
    let gamma = output
        .lines()
        .find_map(|line| {
            let value = line.trim().strip_prefix("Gamma:")?;
            value.trim().split(':').next()?.parse::<f32>().ok()
        })
        .ok_or_else(|| "Could not read display gamma for contrast control".to_string())?;
    Ok(contrast_level_from_gamma(gamma))
}

fn set_contrast(value: f32) -> Result<(), String> {
    if !value.is_finite() {
        return Err("Contrast must be a finite number".to_string());
    }
    let gamma = 0.6 + value.clamp(0.0, 100.0) / 100.0 * 0.8;
    let gamma = format!("{gamma:.3}:{gamma:.3}:{gamma:.3}");
    for display in connected_displays()? {
        checked_command(
            "xrandr",
            &["--output", &display, "--gamma", &gamma],
            &format!("set contrast on display {display}"),
        )?;
    }
    Ok(())
}

fn capture_screenshot() -> Result<PathBuf, String> {
    let path = new_screenshot_path()?;
    let session_type = std::env::var("XDG_SESSION_TYPE").unwrap_or_default();
    let session_type = match session_type.as_str() {
        "wayland" => "wayland",
        "x11" => "x11",
        _ if std::env::var_os("WAYLAND_DISPLAY").is_some() => "wayland",
        _ if std::env::var_os("DISPLAY").is_some() => "x11",
        _ => return Err("Could not detect an X11 or Wayland display for screenshots".to_string()),
    };
    let output = if session_type == "x11" {
        Command::new("maim")
            .args(["--select", "--hidecursor"])
            .arg(&path)
            .output()
            .map_err(|error| format!("Could not start area selection with maim: {error}"))?
    } else {
        let selection = Command::new("slurp")
            .output()
            .map_err(|error| format!("Could not start area selection with slurp: {error}"))?;
        if !selection.status.success() {
            return Err("Area selection was cancelled or slurp failed".to_string());
        }
        let geometry = String::from_utf8_lossy(&selection.stdout)
            .trim()
            .to_string();
        if geometry.is_empty() {
            return Err("Area selection returned an empty region".to_string());
        }
        Command::new("grim")
            .args(["--geometry", &geometry])
            .arg(&path)
            .output()
            .map_err(|error| format!("Could not capture the selected area with grim: {error}"))?
    };
    if !output.status.success() {
        let detail = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(if detail.is_empty() {
            format!("Screenshot tool exited with {}", output.status)
        } else {
            format!("Could not capture screenshot: {detail}")
        });
    }
    validate_screenshot(&path)
}

fn capture_window_screenshot(window_id: &str) -> Result<PathBuf, String> {
    if !valid_window_id(window_id) {
        return Err("The selected application window has an invalid ID".to_string());
    }

    let windows = Command::new("wmctrl")
        .arg("-lp")
        .output()
        .map_err(|error| format!("Could not validate the selected window: {error}"))?;
    if !windows.status.success() {
        return Err(format!(
            "wmctrl could not validate the selected window: {}",
            windows.status
        ));
    }
    if !is_external_window_id(
        &String::from_utf8_lossy(&windows.stdout),
        std::process::id(),
        window_id,
    ) {
        return Err("The selected application window is no longer available".to_string());
    }
    let window_id_number = u64::from_str_radix(&window_id[2..], 16)
        .map_err(|error| format!("Could not parse the selected window ID: {error}"))?
        .to_string();

    let path = new_screenshot_path()?;
    let output = Command::new("maim")
        .args(["--hidecursor", "--window", &window_id_number])
        .arg(&path)
        .output()
        .map_err(|error| format!("Could not capture the selected application window: {error}"))?;
    if !output.status.success() {
        let detail = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(if detail.is_empty() {
            format!("Window screenshot tool exited with {}", output.status)
        } else {
            format!("Could not capture the selected application window: {detail}")
        });
    }
    validate_screenshot(&path)
}

fn new_screenshot_path() -> Result<PathBuf, String> {
    let pictures = std::env::var_os("XDG_PICTURES_DIR")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join("Pictures")))
        .ok_or_else(|| "Could not determine the Pictures directory".to_string())?;
    let directory = pictures.join("Screenshots");
    fs::create_dir_all(&directory)
        .map_err(|error| format!("Could not create {}: {error}", directory.display()))?;
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| format!("Could not read the system clock: {error}"))?
        .as_nanos();
    Ok(directory.join(format!("Flowork-{timestamp}.png")))
}

fn validate_screenshot(path: &Path) -> Result<PathBuf, String> {
    let screenshot = fs::metadata(path)
        .map_err(|error| format!("Screenshot was not created at {}: {error}", path.display()))?;
    if screenshot.len() == 0 {
        return Err(format!("Screenshot is empty: {}", path.display()));
    }
    Ok(path.to_path_buf())
}

fn copy_screenshot_to_clipboard(path: &Path) -> Result<(), String> {
    let session_type = std::env::var("XDG_SESSION_TYPE").unwrap_or_default();
    let session_type = match session_type.as_str() {
        "wayland" => "wayland",
        "x11" => "x11",
        _ if std::env::var_os("WAYLAND_DISPLAY").is_some() => "wayland",
        _ if std::env::var_os("DISPLAY").is_some() => "x11",
        _ => return Err("Could not detect a display for clipboard copy".to_string()),
    };
    let path = path.display().to_string();
    let status = if session_type == "wayland" {
        let image = fs::File::open(&path)
            .map_err(|error| format!("Could not read screenshot for clipboard copy: {error}"))?;
        Command::new("wl-copy")
            .args(["--type", "image/png"])
            .stdin(image)
            .status()
            .map_err(|error| format!("Could not start wl-copy: {error}"))?
    } else {
        Command::new("xclip")
            .args(["-selection", "clipboard", "-t", "image/png", "-i"])
            .arg(&path)
            .status()
            .map_err(|error| format!("Could not start xclip: {error}"))?
    };
    if !status.success() {
        return Err(format!("Could not copy screenshot to clipboard: {status}"));
    }
    Ok(())
}

fn notify_screenshot_message(title: &str, body: &str) -> Result<(), String> {
    checked_command(
        "notify-send",
        &[title, body],
        "show screenshot notification",
    )?;
    Ok(())
}

fn handle_screenshot_result(path: PathBuf) {
    eprintln!("[mr-flow-shell] screenshot saved to {}", path.display());
    match copy_screenshot_to_clipboard(&path) {
        Ok(()) => {
            let message = format!("{} copied to clipboard", path.display());
            if let Err(error) = notify_screenshot_message("Screenshot saved", &message) {
                eprintln!("[mr-flow-shell] {error}");
            }
        }
        Err(error) => {
            eprintln!("[mr-flow-shell] {error}");
            let message = format!("Saved to {}. {error}", path.display());
            if let Err(error) = notify_screenshot_message("Screenshot saved", &message) {
                eprintln!("[mr-flow-shell] {error}");
            }
        }
    }
}

fn handle_screenshot_error(error: String) {
    eprintln!("[mr-flow-shell] {error}");
    if let Err(notification_error) = notify_screenshot_message("Screenshot failed", &error) {
        eprintln!("[mr-flow-shell] {notification_error}");
    }
}

fn launch_network_settings() -> Result<(), String> {
    Command::new("nm-connection-editor")
        .spawn()
        .map(|_| ())
        .map_err(|error| format!("Could not open network settings: {error}"))
}

fn folder_shortcut_path(home: &Path, location: &str) -> Result<PathBuf, String> {
    Ok(match location {
        "home" => home.to_path_buf(),
        "games" => PathBuf::from("/opt/floworkos/system/system_promp/promps"),
        "desktop" => home.join("Desktop"),
        "applications" => PathBuf::from("/opt/floworkos/apps"),
        "pictures" => home.join("Pictures"),
        "audio" => home.join("Audio"),
        "videos" => home.join("Videos"),
        "downloads" => home.join("Downloads"),
        "screenshots" => home.join("Pictures").join("Screenshots"),
        "documents" => home.join("Documents"),
        "skills" => PathBuf::from("/opt/floworkos/skills"),
        "music" => home.join("Music"),
        _ => return Err(format!("Unknown folder shortcut: {location}")),
    })
}

fn launch_folder(location: &str) -> Result<(), String> {
    let home = std::env::var_os("HOME")
        .filter(|home| !home.is_empty())
        .map(PathBuf::from)
        .ok_or_else(|| "Could not determine the home folder".to_string())?;
    let files_executable = Path::new("/opt/floworkos/bin/flowork-files");
    if !files_executable.is_file() {
        return Err(format!(
            "Flowork Files is not installed at {}",
            files_executable.display()
        ));
    }
    if location == "computer" {
        return Command::new(files_executable)
            .arg("--computer")
            .stdin(Stdio::null())
            .spawn()
            .map(|_| ())
            .map_err(|error| format!("Could not open Computer in Flowork Files: {error}"));
    }
    let path = folder_shortcut_path(&home, location)?;
    fs::create_dir_all(&path)
        .map_err(|error| format!("Could not create {}: {error}", path.display()))?;
    let mut command = Command::new(files_executable);
    command.arg(path);
    command
        .stdin(Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|error| format!("Could not open {location} in Flowork Files: {error}"))
}

fn run_power_action(action: &str) -> Result<(), String> {
    match action {
        "shutdown" => {
            checked_command("systemctl", &["poweroff"], "shut down the system")?;
        }
        "restart" => {
            checked_command("systemctl", &["reboot"], "restart the system")?;
        }
        "suspend" => {
            checked_command("systemctl", &["suspend"], "suspend the system")?;
        }
        "logout" => {
            let session_id = match std::env::var("XDG_SESSION_ID") {
                Ok(session_id) if !session_id.is_empty() => session_id,
                _ => checked_command(
                    "loginctl",
                    &["show-session", "self", "--property=Id", "--value"],
                    "find the current login session",
                )?,
            };
            if session_id.is_empty() {
                return Err("Could not determine the current login session".to_string());
            }
            checked_command(
                "loginctl",
                &["terminate-session", &session_id],
                "log out of the current session",
            )?;
        }
        "lock" => {
            checked_command("loginctl", &["lock-session"], "lock the current session")?;
        }
        _ => return Err(format!("Unknown power action: {action}")),
    }
    Ok(())
}

fn valid_window_id(id: &str) -> bool {
    id.strip_prefix("0x").is_some_and(|hex| {
        !hex.is_empty() && hex.chars().all(|character| character.is_ascii_hexdigit())
    })
}

fn window_id_by_title<'a>(output: &'a str, own_pid: u32, title: &str) -> Option<&'a str> {
    output.lines().find_map(|line| {
        let mut fields = line.split_whitespace();
        let id = fields.next()?;
        let _desktop = fields.next()?;
        let pid = fields.next()?.parse::<u32>().ok()?;
        let _host = fields.next()?;
        let window_title = fields.collect::<Vec<_>>().join(" ");
        (pid == own_pid && window_title == title && valid_window_id(id)).then_some(id)
    })
}

fn is_external_window_id(output: &str, own_pid: u32, target_id: &str) -> bool {
    output.lines().any(|line| {
        let mut fields = line.split_whitespace();
        let Some(id) = fields.next() else {
            return false;
        };
        let _desktop = fields.next();
        let Some(pid) = fields.next().and_then(|value| value.parse::<u32>().ok()) else {
            return false;
        };
        id == target_id && pid != own_pid
    })
}

fn window_id_by_tree_title<'a>(output: &'a str, title: &str) -> Option<&'a str> {
    output.lines().find_map(|line| {
        let id = line.split_whitespace().next()?;
        let (_, quoted_title) = line.split_once('"')?;
        let (window_title, _) = quoted_title.split_once('"')?;
        (window_title == title && valid_window_id(id)).then_some(id)
    })
}

fn window_has_state(state_output: &str, state: &str) -> bool {
    state_output
        .lines()
        .filter_map(|line| line.split_once('=').map(|(_, states)| states))
        .any(|states| states.split_whitespace().any(|found| found == state))
}

fn window_has_type(type_output: &str, window_type: &str) -> bool {
    type_output
        .split(|character: char| !character.is_ascii_alphanumeric() && character != '_')
        .any(|value| value == window_type)
}

fn ensure_shell_uses_desktop_window_type() -> Result<(), String> {
    let output = Command::new("wmctrl")
        .arg("-lp")
        .output()
        .map_err(|error| format!("Could not find the Slint desktop window: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "wmctrl could not find the Slint desktop window: {}",
            output.status
        ));
    }

    let window_list = String::from_utf8_lossy(&output.stdout);
    let Some(window_id) = window_id_by_title(
        &window_list,
        std::process::id(),
        "MR. FLOW — Spatial Linux Shell",
    ) else {
        return Ok(());
    };

    let properties = Command::new("xprop")
        .args(["-id", window_id, "_NET_WM_WINDOW_TYPE"])
        .output()
        .map_err(|error| format!("Could not inspect the Slint desktop window type: {error}"))?;
    if !properties.status.success() {
        return Err(format!(
            "xprop could not inspect the Slint desktop window type: {}",
            properties.status
        ));
    }
    if !window_has_type(
        &String::from_utf8_lossy(&properties.stdout),
        "_NET_WM_WINDOW_TYPE_DESKTOP",
    ) {
        let updated = Command::new("xprop")
            .args([
                "-id",
                window_id,
                "-f",
                "_NET_WM_WINDOW_TYPE",
                "32a",
                "-set",
                "_NET_WM_WINDOW_TYPE",
                "_NET_WM_WINDOW_TYPE_DESKTOP",
            ])
            .output()
            .map_err(|error| format!("Could not set the Slint desktop window type: {error}"))?;
        if !updated.status.success() {
            return Err(format!(
                "xprop could not set the Slint desktop window type: {}",
                updated.status
            ));
        }
    }
    Ok(())
}

fn keep_application_windows_below_header() -> Result<(), String> {
    let output = Command::new("wmctrl")
        .arg("-lpG")
        .output()
        .map_err(|error| format!("Could not inspect application window positions: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "wmctrl could not inspect application window positions: {}",
            output.status
        ));
    }

    for line in String::from_utf8_lossy(&output.stdout).lines() {
        let mut fields = line.split_whitespace();
        let Some(window_id) = fields.next() else {
            continue;
        };
        let _desktop = fields.next();
        let Some(pid) = fields.next().and_then(|value| value.parse::<u32>().ok()) else {
            continue;
        };
        let _x = fields.next();
        let Some(y) = fields.next().and_then(|value| value.parse::<i32>().ok()) else {
            continue;
        };
        let _width = fields.next();
        let _height = fields.next();
        let _host = fields.next();
        let title = fields.collect::<Vec<_>>().join(" ");

        if pid == std::process::id() || y >= 56 || !valid_window_id(window_id) {
            continue;
        }

        let properties = Command::new("xprop")
            .args(["-id", window_id, "_NET_WM_WINDOW_TYPE", "_NET_WM_STATE"])
            .output()
            .map_err(|error| format!("Could not inspect window '{title}': {error}"))?;
        if !properties.status.success() {
            return Err(format!(
                "xprop could not inspect window '{title}': {}",
                properties.status
            ));
        }
        let properties = String::from_utf8_lossy(&properties.stdout);
        let normal_window = properties.contains("_NET_WM_WINDOW_TYPE_NORMAL")
            || properties.contains("_NET_WM_WINDOW_TYPE:  not found");
        if !normal_window || window_has_state(&properties, "_NET_WM_STATE_FULLSCREEN") {
            continue;
        }

        let move_result = Command::new("wmctrl")
            .args(["-i", "-r", window_id, "-e", "0,-1,56,-1,-1"])
            .output()
            .map_err(|error| {
                format!("Could not move window '{title}' below the header: {error}")
            })?;
        if !move_result.status.success() {
            return Err(format!(
                "wmctrl could not move window '{title}' below the header: {}",
                move_result.status
            ));
        }
        eprintln!("[mr-flow-shell] moved '{title}' below the 56px header");
    }

    Ok(())
}

#[derive(Clone, Copy)]
enum WorkflowInput {
    File {
        filter_label: &'static str,
        extensions: &'static [&'static str],
    },
    Files {
        filter_label: &'static str,
        extensions: &'static [&'static str],
    },
    Text {
        required: bool,
    },
}

struct WorkflowStep {
    title: &'static str,
    prompt: &'static str,
    input: WorkflowInput,
    prefix: Vec<std::ffi::OsString>,
    repeat_prefix: bool,
    suffix: Vec<std::ffi::OsString>,
}

struct WorkflowRequest {
    id: i32,
    steps: Vec<WorkflowStep>,
    current_step: usize,
    current_directory: PathBuf,
    args: Vec<std::ffi::OsString>,
}

fn file_step(
    title: &'static str,
    prompt: &'static str,
    filter_label: &'static str,
    extensions: &'static [&'static str],
    prefix: &[&str],
    repeat_prefix: bool,
) -> WorkflowStep {
    WorkflowStep {
        title,
        prompt,
        input: WorkflowInput::File {
            filter_label,
            extensions,
        },
        prefix: prefix.iter().map(Into::into).collect(),
        repeat_prefix,
        suffix: Vec::new(),
    }
}

fn text_step(
    title: &'static str,
    prompt: &'static str,
    required: bool,
    prefix: &[&str],
) -> WorkflowStep {
    WorkflowStep {
        title,
        prompt,
        input: WorkflowInput::Text { required },
        prefix: prefix.iter().map(Into::into).collect(),
        repeat_prefix: false,
        suffix: Vec::new(),
    }
}

fn workflow_request(id: i32) -> Result<WorkflowRequest, String> {
    const AUDIO_EXTENSIONS: &[&str] = &["mp3", "wav", "flac", "m4a", "ogg", "aac"];
    const IMAGE_EXTENSIONS: &[&str] = &["png", "jpg", "jpeg", "webp", "bmp", "tiff", "tif"];
    let audio_label = "Audio files (MP3, WAV, FLAC, M4A, OGG, AAC)";
    let image_label = "Images (PNG, JPEG, WebP, BMP, TIFF)";
    let mut steps = Vec::new();

    match id {
        1 => {
            let mut step = file_step(
                "Vocal Processor",
                "Choose an audio file to isolate, denoise, and master.",
                audio_label,
                AUDIO_EXTENSIONS,
                &[],
                false,
            );
            step.suffix.push("--open-folder".into());
            steps.push(step);
        }
        2 => {
            let mut step = file_step(
                "Stem Separator",
                "Choose an audio file to separate into vocal and music stems.",
                audio_label,
                AUDIO_EXTENSIONS,
                &[],
                false,
            );
            step.suffix.push("--open-folder".into());
            steps.push(step);
        }
        3 => steps.push(file_step(
            "Suno 59s",
            "Choose an audio file to fit within Suno's 59-second limit.",
            audio_label,
            AUDIO_EXTENSIONS,
            &[],
            false,
        )),
        4 => steps.push(text_step(
            "Title Generator",
            "Enter a song title, artist, or audio file path.",
            true,
            &["/opt/floworkos/engine/title_generator/title_generator.py"],
        )),
        5 => {
            let mut step = file_step(
                "Background Remover",
                "Choose an image to remove its background.",
                image_label,
                IMAGE_EXTENSIONS,
                &["/opt/floworkos/engine/bg_remove/bg_remove.py"],
                false,
            );
            step.suffix.push("--open-folder".into());
            steps.push(step);
        }
        6 => {
            steps.push(file_step(
                "YouTube Cover — Original",
                "Choose the original/artist image.",
                image_label,
                IMAGE_EXTENSIONS,
                &[],
                false,
            ));
            steps.push(file_step(
                "YouTube Cover — Cover",
                "Choose the cover image.",
                image_label,
                IMAGE_EXTENSIONS,
                &[],
                false,
            ));
            steps.push(text_step(
                "YouTube Cover — Title",
                "Enter the main cover title.",
                true,
                &["--title"],
            ));
            steps.push(text_step(
                "YouTube Cover — Subtitle",
                "Enter an optional subtitle (leave blank and choose Continue to skip).",
                false,
                &["--subtitle"],
            ));
        }
        7 => {
            steps.push(file_step(
                "4K Renderer — Audio",
                "Choose the audio track for the video.",
                audio_label,
                AUDIO_EXTENSIONS,
                &[
                    "/opt/floworkos/engine/renderer_4k/renderer_4k.py",
                    "--audio",
                ],
                false,
            ));
            let mut images = file_step(
                "4K Renderer — Images",
                "Choose one or more images for the video.",
                image_label,
                IMAGE_EXTENSIONS,
                &["--image"],
                true,
            );
            images.input = WorkflowInput::Files {
                filter_label: image_label,
                extensions: IMAGE_EXTENSIONS,
            };
            steps.push(images);
        }
        8 => {
            let mut step = file_step(
                "Track Splitter",
                "Choose a long audio file to split at silent gaps.",
                audio_label,
                AUDIO_EXTENSIONS,
                &[],
                false,
            );
            step.suffix.push("--open".into());
            steps.push(step);
        }
        _ => return Err(format!("Unknown workflow id: {id}")),
    }

    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .ok_or_else(|| "HOME is not set to an absolute path".to_owned())?;
    Ok(WorkflowRequest {
        id,
        steps,
        current_step: 0,
        current_directory: home,
        args: Vec::new(),
    })
}

fn workflow_file_entries(
    directory: &Path,
    extensions: &[&str],
) -> Result<(PathBuf, Vec<WorkflowFileEntry>), String> {
    let directory = directory
        .canonicalize()
        .map_err(|error| format!("Cannot open {}: {error}", directory.display()))?;
    if !directory.is_dir() {
        return Err(format!("{} is not a folder", directory.display()));
    }

    let mut entries = Vec::new();
    for entry in fs::read_dir(&directory)
        .map_err(|error| format!("Cannot list {}: {error}", directory.display()))?
    {
        let entry = entry.map_err(|error| format!("Cannot read folder entry: {error}"))?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with('.') {
            continue;
        }
        let path = entry.path();
        let metadata = entry
            .metadata()
            .map_err(|error| format!("Cannot inspect {}: {error}", path.display()))?;
        let is_directory = metadata.is_dir();
        if !is_directory {
            let extension = path
                .extension()
                .and_then(|value| value.to_str())
                .unwrap_or_default()
                .to_ascii_lowercase();
            if !extensions.iter().any(|allowed| *allowed == extension) {
                continue;
            }
        }
        entries.push((
            !is_directory,
            name.to_ascii_lowercase(),
            WorkflowFileEntry {
                name: SharedString::from(name.as_ref()),
                path: SharedString::from(path.to_string_lossy().as_ref()),
                is_directory,
                selected: false,
            },
        ));
    }
    entries.sort_by(|left, right| (&left.0, &left.1).cmp(&(&right.0, &right.1)));
    Ok((
        directory,
        entries.into_iter().map(|(_, _, entry)| entry).collect(),
    ))
}

fn set_workflow_dialog_step(ui: &AppWindow, request: &mut WorkflowRequest) {
    let step = &request.steps[request.current_step];
    ui.set_workflow_dialog_open(true);
    ui.set_workflow_dialog_title(SharedString::from(step.title));
    ui.set_workflow_dialog_prompt(SharedString::from(step.prompt));
    ui.set_workflow_dialog_selected_paths(ModelRc::default());
    ui.set_workflow_dialog_text_value(SharedString::from(""));
    ui.set_workflow_dialog_error(SharedString::from(""));

    match step.input {
        WorkflowInput::File {
            filter_label,
            extensions,
        }
        | WorkflowInput::Files {
            filter_label,
            extensions,
        } => {
            ui.set_workflow_dialog_text_mode(false);
            ui.set_workflow_dialog_multiple(matches!(step.input, WorkflowInput::Files { .. }));
            ui.set_workflow_dialog_text_required(true);
            ui.set_workflow_dialog_filter_label(SharedString::from(filter_label));
            let path = request.current_directory.clone();
            match workflow_file_entries(&path, extensions) {
                Ok((directory, entries)) => {
                    request.current_directory = directory.clone();
                    ui.set_workflow_dialog_current_path(SharedString::from(
                        directory.to_string_lossy().as_ref(),
                    ));
                    ui.set_workflow_dialog_path_input(SharedString::from(
                        directory.to_string_lossy().as_ref(),
                    ));
                    ui.set_workflow_dialog_entries(ModelRc::from(Rc::new(VecModel::from(entries))));
                }
                Err(error) => {
                    ui.set_workflow_dialog_entries(ModelRc::default());
                    ui.set_workflow_dialog_error(SharedString::from(error));
                }
            }
        }
        WorkflowInput::Text { required } => {
            ui.set_workflow_dialog_text_mode(true);
            ui.set_workflow_dialog_multiple(false);
            ui.set_workflow_dialog_text_required(required);
            ui.set_workflow_dialog_filter_label(SharedString::from(""));
            ui.set_workflow_dialog_entries(ModelRc::default());
        }
    }
}

fn append_workflow_step_arguments(request: &mut WorkflowRequest, values: &[std::ffi::OsString]) {
    let step = &request.steps[request.current_step];
    request.args.extend(step.prefix.iter().cloned());
    for (index, value) in values.iter().enumerate() {
        if step.repeat_prefix && index > 0 {
            request.args.extend(step.prefix.iter().cloned());
        }
        request.args.push(value.clone());
    }
    request.args.extend(step.suffix.iter().cloned());
}

fn validate_workflow_selections(
    paths: &[SharedString],
    extensions: &[&str],
    multiple: bool,
) -> Result<Vec<PathBuf>, String> {
    if paths.is_empty() || (!multiple && paths.len() != 1) {
        return Err(if multiple {
            "Choose at least one file.".to_owned()
        } else {
            "Choose a file before continuing.".to_owned()
        });
    }

    paths
        .iter()
        .map(|path| {
            let path = PathBuf::from(path.as_str());
            if !path.is_file() {
                return Err(format!("{} is not a file", path.display()));
            }
            let extension = path
                .extension()
                .and_then(|value| value.to_str())
                .unwrap_or_default()
                .to_ascii_lowercase();
            if !extensions.iter().any(|allowed| *allowed == extension) {
                return Err(format!("Unsupported file type: {}", path.display()));
            }
            Ok(path)
        })
        .collect()
}

fn begin_workflow(
    ui: &AppWindow,
    state: &Rc<RefCell<Option<WorkflowRequest>>>,
    id: i32,
) -> Result<(), String> {
    let mut request = workflow_request(id)?;
    set_workflow_dialog_step(ui, &mut request);
    *state.borrow_mut() = Some(request);
    Ok(())
}

fn workflow_output_summary(output: &std::process::Output) -> String {
    let text = if output.status.success() {
        String::from_utf8_lossy(&output.stdout).into_owned()
    } else {
        String::from_utf8_lossy(&output.stderr).into_owned()
    };
    let summary = text
        .lines()
        .rev()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or(if output.status.success() {
            "Workflow completed."
        } else {
            "Workflow failed without an error message."
        });
    summary
        .chars()
        .rev()
        .take(400)
        .collect::<String>()
        .chars()
        .rev()
        .collect()
}

fn send_workflow_notification(title: &str, body: &str) {
    match Command::new("notify-send")
        .args(["--app-name=Flowork", "--", title, body])
        .output()
    {
        Ok(output) if output.status.success() => {}
        Ok(output) => eprintln!(
            "[mr-flow-shell] Could not show workflow notification: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ),
        Err(error) => eprintln!("[mr-flow-shell] Could not show workflow notification: {error}"),
    }
}

fn start_workflow_process(id: i32, args: Vec<std::ffi::OsString>) -> Result<(), String> {
    let workflow = WORKFLOWS
        .iter()
        .find(|workflow| workflow.id == id)
        .ok_or_else(|| format!("Unknown workflow id: {id}"))?;

    let child = Command::new(workflow.program)
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("Could not start {}: {error}", workflow.title))?;
    let title = workflow.title.to_owned();
    send_workflow_notification(
        &format!("{title} started"),
        "The selected Python tool is running.",
    );
    std::thread::spawn(move || match child.wait_with_output() {
        Ok(output) => {
            let status = if output.status.success() {
                format!("{title} completed")
            } else {
                format!("{title} failed")
            };
            send_workflow_notification(&status, &workflow_output_summary(&output));
        }
        Err(error) => eprintln!("[mr-flow-shell] Could not wait for {title}: {error}"),
    });

    Ok(())
}

fn route_agent_prompt(raw: &str) -> (Option<i32>, String) {
    let prompt = raw.trim();
    if prompt.is_empty() {
        return (
            None,
            "Welcome to your 2560x1080 spatial environment. Vocal processing, stem separation, and generative workflows are ready. What shall we flow today?".to_string(),
        );
    }

    let lower = prompt.to_lowercase();

    // Direct node number routing (e.g. "4" or "7 render")
    if let Some(first_ch) = lower.chars().next() {
        if let Some(digit) = first_ch.to_digit(10) {
            if let Some(wf) = WORKFLOWS.iter().find(|w| w.id == digit as i32) {
                return (
                    Some(wf.id),
                    format!(
                        "Node {} armed: {}. Choose the input in the dialog to run the Python tool.",
                        wf.label, wf.title
                    ),
                );
            }
        }
    }

    // Keyword routing across all 8 spatial nodes
    let matched = WORKFLOWS.iter().find(|w| {
        lower.contains(&w.label.to_lowercase())
            || lower.contains(&w.title.to_lowercase())
            || (w.id == 1 && (lower.contains("vocal") || lower.contains("mic")))
            || (w.id == 2
                && (lower.contains("stem") || lower.contains("steam") || lower.contains("bass")))
            || (w.id == 3 && (lower.contains("suno") || lower.contains("loop")))
            || (w.id == 4 && (lower.contains("title") || lower.contains("judul")))
            || (w.id == 5
                && (lower.contains("bg")
                    || lower.contains("background")
                    || lower.contains("remove")))
            || (w.id == 6
                && (lower.contains("yt") || lower.contains("cover") || lower.contains("thumb")))
            || (w.id == 7
                && (lower.contains("4k") || lower.contains("render") || lower.contains("export")))
            || (w.id == 8 && (lower.contains("track") || lower.contains("split")))
    });

    if let Some(wf) = matched {
        return (
            Some(wf.id),
            format!(
                "Routed \"{}\" to {}. {} Choose the input in the dialog to run the Python tool.",
                prompt, wf.label, wf.description
            ),
        );
    }

    (
        None,
        format!(
            "I couldn't match \"{}\" to one of the eight tools. Specify a node number (1-8) or tool name.",
            prompt
        ),
    )
}

fn main() -> Result<(), slint::PlatformError> {
    let saved_accent = match load_saved_accent() {
        Ok(accent) => accent,
        Err(error) => {
            eprintln!("[mr-flow-shell] {error}; using the built-in Slint palette");
            None
        }
    };
    let app = AppWindow::new()?;
    apply_saved_accent!(app, saved_accent);
    app.window().set_maximized(true);
    app.window().show()?;

    let header = DesktopHeader::new()?;
    apply_saved_accent!(header, saved_accent);
    header
        .window()
        .set_position(slint::PhysicalPosition::new(0, 0));
    let initial_header_width = match current_desktop_size() {
        Ok((width, _)) => width,
        Err(error) => {
            eprintln!("[mr-flow-shell] {error}");
            app.window().size().width
        }
    };
    header
        .window()
        .set_size(slint::PhysicalSize::new(initial_header_width, 56));
    if let Err(error) = apply_header_dock_properties() {
        eprintln!("[mr-flow-shell] {error}");
    }
    header.window().show()?;
    match apply_header_dock_properties() {
        Ok(_) => {}
        Err(error) => eprintln!("[mr-flow-shell] {error}"),
    }
    let workspace_hint_timer = Timer::default();
    let header_weak_workspace_hint = header.as_weak();
    let mut workspace_hint_pulse = false;
    workspace_hint_timer.start(TimerMode::Repeated, Duration::from_millis(900), move || {
        workspace_hint_pulse = !workspace_hint_pulse;
        if let Some(header) = header_weak_workspace_hint.upgrade() {
            header.set_workspace_hint_pulse(workspace_hint_pulse);
        }
    });
    if let Err(error) = keep_application_windows_below_header() {
        eprintln!("[mr-flow-shell] {error}");
    }
    if let Err(error) = ensure_shell_uses_desktop_window_type() {
        eprintln!("[mr-flow-shell] {error}");
    }

    let applications_menu = ApplicationsMenu::new()?;
    apply_saved_accent!(applications_menu, saved_accent);
    let applications = Rc::new(RefCell::new(installed_applications()));
    eprintln!(
        "[mr-flow-shell] loaded {} installed applications",
        applications.borrow().len()
    );
    applications_menu
        .window()
        .set_position(slint::PhysicalPosition::new(0, 0));
    let (initial_desktop_width, initial_desktop_height) = current_desktop_size()?;
    applications_menu
        .window()
        .set_size(slint::PhysicalSize::new(
            initial_desktop_width,
            initial_desktop_height,
        ));
    let initial_columns = application_columns(initial_desktop_width);
    applications_menu.set_columns(initial_columns);
    applications_menu.set_applications(application_menu_model(
        &applications.borrow(),
        "",
        "All",
        initial_columns,
    ));
    let menu_open = Rc::new(std::cell::Cell::new(false));

    let workspace_overview = WorkspaceOverview::new()?;
    apply_saved_accent!(workspace_overview, saved_accent);
    workspace_overview
        .window()
        .set_position(slint::PhysicalPosition::new(0, 0));
    workspace_overview
        .window()
        .set_size(slint::PhysicalSize::new(
            initial_desktop_width,
            initial_desktop_height,
        ));
    match workspace_overview_models(std::process::id()) {
        Ok((workspaces, windows)) => {
            workspace_overview.set_workspaces(workspaces);
            workspace_overview.set_windows(windows);
        }
        Err(error) => eprintln!("[mr-flow-shell] {error}"),
    }
    let workspace_overview_open = Rc::new(std::cell::Cell::new(false));

    let quick_controls = QuickControlsPanel::new()?;
    apply_saved_accent!(quick_controls, saved_accent);
    let quick_controls_open = Rc::new(std::cell::Cell::new(false));

    let windows_timer = Timer::default();
    let app_weak_windows = app.as_weak();
    let header_weak_windows = header.as_weak();
    let mut dock_configured = false;
    let mut last_window_refresh = Instant::now();
    let mut last_maintenance = Instant::now();
    windows_timer.start(TimerMode::Repeated, Duration::from_millis(100), move || {
        if app_weak_windows.upgrade().is_some() {
            if last_window_refresh.elapsed() >= Duration::from_millis(500) {
                if let Some(header) = header_weak_windows.upgrade() {
                    match running_windows_model(std::process::id()) {
                        Ok(windows) => header.set_running_windows(windows),
                        Err(error) => eprintln!("[mr-flow-shell] {error}"),
                    }
                }
                last_window_refresh = Instant::now();
            }
            if !dock_configured {
                match apply_header_dock_properties() {
                    Ok(configured) => dock_configured = configured,
                    Err(error) => eprintln!("[mr-flow-shell] {error}"),
                }
            }
            if last_maintenance.elapsed() >= Duration::from_millis(250) {
                if let Err(error) = ensure_shell_uses_desktop_window_type() {
                    eprintln!("[mr-flow-shell] {error}");
                }
                match apply_header_dock_properties() {
                    Ok(configured) => dock_configured = configured,
                    Err(error) => eprintln!("[mr-flow-shell] {error}"),
                }
                if let Err(error) = keep_application_windows_below_header() {
                    eprintln!("[mr-flow-shell] {error}");
                }
                last_maintenance = Instant::now();
            }
        }
    });

    app.set_search_results(application_search_model(
        &applications.borrow(),
        "",
        initial_columns,
    ));
    let processor_result = fs::read_to_string("/proc/cpuinfo")
        .map_err(|error| error.to_string())
        .and_then(|contents| processor_model(&contents));
    match processor_result {
        Ok(model) => app.set_processor_info(SharedString::from(model)),
        Err(error) => {
            eprintln!("[mr-flow-shell] could not read processor model: {error}");
            app.set_processor_info(SharedString::from("Processor info unavailable"));
        }
    }
    let system_metrics_timer = Timer::default();
    let app_weak_system_metrics = app.as_weak();
    let mut previous_cpu_counters = fs::read_to_string("/proc/stat")
        .ok()
        .and_then(|contents| cpu_counters(&contents).ok());
    let mut gpu_metrics_unavailable = false;
    system_metrics_timer.start(TimerMode::Repeated, Duration::from_secs(2), move || {
        let Some(ui) = app_weak_system_metrics.upgrade() else {
            return;
        };

        match fs::read_to_string("/proc/stat")
            .map_err(|error| error.to_string())
            .and_then(|contents| cpu_counters(&contents))
        {
            Ok(current) => {
                if let Some(percent) =
                    previous_cpu_counters.and_then(|previous| cpu_usage_percent(previous, current))
                {
                    ui.set_cpu_info(SharedString::from(format!("{percent:.0}% load")));
                } else {
                    ui.set_cpu_info(SharedString::from("Sampling CPU load..."));
                }
                previous_cpu_counters = Some(current);
            }
            Err(error) => {
                eprintln!("[mr-flow-shell] could not read CPU metrics: {error}");
                previous_cpu_counters = None;
                ui.set_cpu_info(SharedString::from("CPU metrics unavailable"));
            }
        }

        match fs::read_to_string("/proc/meminfo")
            .map_err(|error| error.to_string())
            .and_then(|contents| memory_usage(&contents))
        {
            Ok(metrics) => ui.set_memory_info(SharedString::from(metrics)),
            Err(error) => {
                eprintln!("[mr-flow-shell] could not read memory metrics: {error}");
                ui.set_memory_info(SharedString::from("Memory metrics unavailable"));
            }
        }

        match read_gpu_info() {
            Ok(metrics) => {
                gpu_metrics_unavailable = false;
                ui.set_gpu_info(SharedString::from(metrics));
            }
            Err(error) => {
                if !gpu_metrics_unavailable {
                    eprintln!("[mr-flow-shell] {error}");
                }
                gpu_metrics_unavailable = true;
                ui.set_gpu_info(SharedString::from("GPU metrics unavailable"));
            }
        }
    });
    match audio_status() {
        Ok((volume, muted)) => {
            quick_controls.set_volume_level(volume);
            quick_controls.set_volume_muted(muted);
        }
        Err(error) => eprintln!("[mr-flow-shell] {error}"),
    }
    match wifi_radio_enabled() {
        Ok(enabled) => quick_controls.set_wifi_enabled(enabled),
        Err(error) => eprintln!("[mr-flow-shell] {error}"),
    }
    match current_contrast_level() {
        Ok(contrast) => quick_controls.set_contrast_level(contrast),
        Err(error) => eprintln!("[mr-flow-shell] {error}"),
    }
    match running_windows_model(std::process::id()) {
        Ok(windows) => header.set_running_windows(windows),
        Err(error) => eprintln!("[mr-flow-shell] {error}"),
    }

    let panel_timer = Timer::default();
    let header_weak_panel = header.as_weak();
    let app_weak_panel = app.as_weak();
    let menu_weak_panel = applications_menu.as_weak();
    let quick_controls_weak_panel = quick_controls.as_weak();
    let applications_panel = applications.clone();
    let menu_open_panel = menu_open.clone();
    let quick_controls_open_panel = quick_controls_open.clone();
    panel_timer.start(TimerMode::Repeated, Duration::from_secs(1), move || {
        if let (Some(ui), Some(desktop), Some(menu)) = (
            header_weak_panel.upgrade(),
            app_weak_panel.upgrade(),
            menu_weak_panel.upgrade(),
        ) {
            let desktop_size = desktop.window().size();
            let (desktop_width, desktop_height) = match current_desktop_size() {
                Ok(size) => size,
                Err(error) => {
                    eprintln!("[mr-flow-shell] {error}");
                    (desktop_size.width, desktop_size.height)
                }
            };
            let panel_size = ui.window().size();
            if panel_size.width != desktop_width || panel_size.height != 56 {
                ui.window()
                    .set_size(slint::PhysicalSize::new(desktop_width, 56));
                ui.window().set_position(slint::PhysicalPosition::new(0, 0));
            }
            if menu_open_panel.get() {
                let menu_size = menu.window().size();
                if menu_size.width != desktop_width || menu_size.height != desktop_height {
                    menu.window()
                        .set_size(slint::PhysicalSize::new(desktop_width, desktop_height));
                    menu.window()
                        .set_position(slint::PhysicalPosition::new(0, 0));
                }
                let columns = application_columns(desktop_width);
                if menu.get_columns() != columns {
                    menu.set_columns(columns);
                    menu.set_applications(application_menu_model(
                        &applications_panel.borrow(),
                        menu.get_menu_query().as_str(),
                        "All",
                        columns,
                    ));
                }
            }
            if quick_controls_open_panel.get() {
                if let Some(controls) = quick_controls_weak_panel.upgrade() {
                    match controls.get_mode().as_str() {
                        "screenshot" => match running_windows_model(std::process::id()) {
                            Ok(windows) => controls.set_windows(windows),
                            Err(error) => eprintln!("[mr-flow-shell] {error}"),
                        },
                        "volume" => match audio_status() {
                            Ok((volume, muted)) => {
                                controls.set_volume_level(volume);
                                controls.set_volume_muted(muted);
                            }
                            Err(error) => eprintln!("[mr-flow-shell] {error}"),
                        },
                        "network" => match wifi_radio_enabled() {
                            Ok(enabled) => controls.set_wifi_enabled(enabled),
                            Err(error) => eprintln!("[mr-flow-shell] {error}"),
                        },
                        "contrast" => match current_contrast_level() {
                            Ok(contrast) => controls.set_contrast_level(contrast),
                            Err(error) => eprintln!("[mr-flow-shell] {error}"),
                        },
                        _ => {}
                    }
                }
            }
        }
    });

    let quick_controls_weak_focus = quick_controls.as_weak();
    let quick_controls_open_focus = quick_controls_open.clone();
    let quick_controls_focused = Rc::new(std::cell::Cell::new(false));
    let quick_controls_focused_timer = quick_controls_focused.clone();
    let app_weak_focus = app.as_weak();
    let menu_open_focus = menu_open.clone();
    let quick_controls_focus_timer = Timer::default();
    quick_controls_focus_timer.start(TimerMode::Repeated, Duration::from_millis(250), move || {
        if !quick_controls_open_focus.get() {
            return;
        }
        if let Some(controls) = quick_controls_weak_focus.upgrade() {
            let active = active_window_id();
            let controls_id = window_id_for_title("MR. FLOW Quick Controls");
            match (active, controls_id) {
                (Ok(Some(active)), Ok(Some(controls_id))) if active == controls_id => {
                    quick_controls_focused_timer.set(true);
                }
                (Ok(_), Ok(Some(controls_id))) if !quick_controls_focused_timer.get() => {
                    if let Err(error) = set_window_above(&controls_id) {
                        eprintln!("[mr-flow-shell] {error}");
                    }
                    if let Err(error) = activate_window(&controls_id) {
                        eprintln!("[mr-flow-shell] {error}");
                    }
                }
                (Ok(_), Ok(Some(_))) => {
                    quick_controls_open_focus.set(false);
                    quick_controls_focused_timer.set(false);
                    if let Err(error) = controls.window().hide() {
                        eprintln!("[mr-flow-shell] could not close quick controls: {error}");
                    }
                    if let Some(app) = app_weak_focus.upgrade() {
                        app.set_dismiss_popups(menu_open_focus.get());
                    }
                }
                (Err(error), _) => eprintln!("[mr-flow-shell] {error}"),
                (_, Err(error)) => eprintln!("[mr-flow-shell] {error}"),
                (_, Ok(None)) => {}
            }
        }
    });

    let dismiss_popups: Rc<dyn Fn()> = {
        let app = app.as_weak();
        let header = header.as_weak();
        let menu = applications_menu.as_weak();
        let controls = quick_controls.as_weak();
        let menu_open = menu_open.clone();
        let controls_open = quick_controls_open.clone();
        let controls_focused = quick_controls_focused.clone();
        Rc::new(move || {
            menu_open.set(false);
            controls_open.set(false);
            controls_focused.set(false);
            if let Some(menu) = menu.upgrade() {
                if let Err(error) = menu.hide() {
                    eprintln!("[mr-flow-shell] could not close Applications menu: {error}");
                }
            }
            if let Some(controls) = controls.upgrade() {
                if let Err(error) = controls.window().hide() {
                    eprintln!("[mr-flow-shell] could not close quick controls: {error}");
                }
            }
            if let Some(header) = header.upgrade() {
                header.set_menu_open(false);
            }
            if let Some(app) = app.upgrade() {
                app.set_dismiss_popups(false);
            }
        })
    };
    let dismiss_popups_app = dismiss_popups.clone();
    app.on_dismiss_popups_requested(move || dismiss_popups_app());

    let workspace_overview_weak_show = workspace_overview.as_weak();
    let workspace_overview_open_show = workspace_overview_open.clone();
    let dismiss_popups_workspace = dismiss_popups.clone();
    let show_workspace_overview: Rc<dyn Fn()> = Rc::new(move || {
        let Some(overview) = workspace_overview_weak_show.upgrade() else {
            return;
        };
        let (workspaces, windows) = match workspace_overview_models(std::process::id()) {
            Ok(models) => models,
            Err(error) => {
                eprintln!("[mr-flow-shell] {error}");
                return;
            }
        };
        let (width, height) = match current_desktop_size() {
            Ok(size) => size,
            Err(error) => {
                eprintln!("[mr-flow-shell] {error}");
                return;
            }
        };
        dismiss_popups_workspace();
        overview.set_workspaces(workspaces);
        overview.set_windows(windows);
        overview.set_entrance_progress(0.0);
        overview
            .window()
            .set_size(slint::PhysicalSize::new(width, height));
        overview
            .window()
            .set_position(slint::PhysicalPosition::new(0, 0));
        if let Err(error) = overview.window().show() {
            eprintln!("[mr-flow-shell] could not open workspace overview: {error}");
            return;
        }
        let overview_weak_entrance = overview.as_weak();
        Timer::single_shot(Duration::from_millis(16), move || {
            if let Some(overview) = overview_weak_entrance.upgrade() {
                overview.set_entrance_progress(1.0);
            }
        });
        overview.invoke_focus_overview();
        workspace_overview_open_show.set(true);
        match window_id_for_title("MR. FLOW Workspace Overview") {
            Ok(Some(window_id)) => {
                if let Err(error) = set_window_above(&window_id) {
                    eprintln!("[mr-flow-shell] {error}");
                }
                if let Err(error) = activate_window(&window_id) {
                    eprintln!("[mr-flow-shell] {error}");
                }
            }
            Ok(None) => eprintln!("[mr-flow-shell] workspace overview window was not found"),
            Err(error) => eprintln!("[mr-flow-shell] {error}"),
        }
    });

    let workspace_overview_weak_close = workspace_overview.as_weak();
    let workspace_overview_open_close = workspace_overview_open.clone();
    workspace_overview.on_close_requested(move || {
        workspace_overview_open_close.set(false);
        if let Some(overview) = workspace_overview_weak_close.upgrade() {
            if let Err(error) = overview.window().hide() {
                eprintln!("[mr-flow-shell] could not close workspace overview: {error}");
            }
        }
    });

    let workspace_overview_weak_select = workspace_overview.as_weak();
    let workspace_overview_open_select = workspace_overview_open.clone();
    workspace_overview.on_workspace_selected(move |workspace_id| {
        workspace_overview_open_select.set(false);
        if let Some(overview) = workspace_overview_weak_select.upgrade() {
            if let Err(error) = overview.window().hide() {
                eprintln!("[mr-flow-shell] could not close workspace overview: {error}");
            }
        }
        if let Err(error) = switch_to_workspace(workspace_id) {
            eprintln!("[mr-flow-shell] {error}");
        }
    });

    let workspace_overview_weak_create = workspace_overview.as_weak();
    let workspace_overview_open_create = workspace_overview_open.clone();
    workspace_overview.on_workspace_create_requested(move || match create_workspace() {
        Ok(_) => {
            workspace_overview_open_create.set(false);
            if let Some(overview) = workspace_overview_weak_create.upgrade() {
                if let Err(error) = overview.window().hide() {
                    eprintln!("[mr-flow-shell] could not close workspace overview: {error}");
                }
            }
        }
        Err(error) => eprintln!("[mr-flow-shell] {error}"),
    });

    let workspace_overview_timer = Timer::default();
    let workspace_overview_open_timer = workspace_overview_open.clone();
    let workspace_overview_weak_timer = workspace_overview.as_weak();
    let show_workspace_overview_hot_corner = show_workspace_overview.clone();
    let mut hot_corner_entered = None::<Instant>;
    let mut hot_corner_activated = false;
    let mut last_overview_refresh = Instant::now();
    let mut workspace_overview_outside_since = None::<Instant>;
    workspace_overview_timer.start(TimerMode::Repeated, Duration::from_millis(150), move || {
        let pointer = match pointer_position() {
            Ok(pointer) => pointer,
            Err(error) => {
                eprintln!("[mr-flow-shell] {error}");
                return;
            }
        };
        let in_hot_corner = point_inside_rect(pointer, 0, 0, 8, 8);
        if !in_hot_corner {
            hot_corner_entered = None;
            hot_corner_activated = false;
        }

        if workspace_overview_open_timer.get() {
            let (desktop_width, desktop_height) = match current_desktop_size() {
                Ok(size) => size,
                Err(error) => {
                    eprintln!("[mr-flow-shell] {error}");
                    return;
                }
            };
            if point_inside_rect(
                pointer,
                0,
                56,
                i32::try_from(desktop_width).unwrap_or(i32::MAX),
                i32::try_from(desktop_height.saturating_sub(56)).unwrap_or(i32::MAX),
            ) {
                workspace_overview_outside_since = None;
            } else {
                let outside_since =
                    workspace_overview_outside_since.get_or_insert_with(Instant::now);
                if outside_since.elapsed() >= Duration::from_millis(450) {
                    workspace_overview_open_timer.set(false);
                    if let Some(overview) = workspace_overview_weak_timer.upgrade() {
                        if let Err(error) = overview.window().hide() {
                            eprintln!(
                                "[mr-flow-shell] could not close workspace overview: {error}"
                            );
                        }
                    }
                    workspace_overview_outside_since = None;
                    return;
                }
            }

            if last_overview_refresh.elapsed() >= Duration::from_millis(750) {
                if let Some(overview) = workspace_overview_weak_timer.upgrade() {
                    match workspace_overview_models(std::process::id()) {
                        Ok((workspaces, windows)) => {
                            overview.set_workspaces(workspaces);
                            overview.set_windows(windows);
                        }
                        Err(error) => eprintln!("[mr-flow-shell] {error}"),
                    }
                }
                last_overview_refresh = Instant::now();
            }
            return;
        }
        workspace_overview_outside_since = None;

        if !in_hot_corner || hot_corner_activated {
            return;
        }
        let entered_at = hot_corner_entered.get_or_insert_with(Instant::now);
        if entered_at.elapsed() >= Duration::from_millis(600) {
            hot_corner_activated = true;
            show_workspace_overview_hot_corner();
        }
    });

    let hover_close_timer = Timer::default();
    let hover_menu_open = menu_open.clone();
    let hover_controls_open = quick_controls_open.clone();
    let hover_menu_outside_since = Rc::new(std::cell::Cell::new(None::<Instant>));
    let hover_controls_outside_since = Rc::new(std::cell::Cell::new(None::<Instant>));
    let hover_menu_timer_since = hover_menu_outside_since.clone();
    let hover_controls_timer_since = hover_controls_outside_since.clone();
    let hover_menu = applications_menu.as_weak();
    let hover_controls = quick_controls.as_weak();
    let hover_desktop = app.as_weak();
    let dismiss_popups_hover = dismiss_popups.clone();
    hover_close_timer.start(TimerMode::Repeated, Duration::from_millis(100), move || {
        let menu_is_open = hover_menu_open.get();
        let controls_are_open = hover_controls_open.get();
        if !menu_is_open && !controls_are_open {
            hover_menu_timer_since.set(None);
            hover_controls_timer_since.set(None);
            return;
        }

        let pointer = match pointer_position() {
            Ok(pointer) => pointer,
            Err(error) => {
                eprintln!("[mr-flow-shell] {error}");
                return;
            }
        };

        if menu_is_open {
            let Some(menu) = hover_menu.upgrade() else {
                return;
            };
            let menu_size = menu.window().size();
            let menu_bounds = point_inside_rect(
                pointer,
                0,
                56,
                i32::try_from(menu_size.width).unwrap_or(i32::MAX),
                i32::try_from(menu_size.height.saturating_sub(56)).unwrap_or(i32::MAX),
            );
            if menu_bounds {
                hover_menu_timer_since.set(None);
            } else {
                let outside_since = hover_menu_timer_since.get().unwrap_or_else(Instant::now);
                hover_menu_timer_since.set(Some(outside_since));
                if outside_since.elapsed() >= Duration::from_millis(450) {
                    dismiss_popups_hover();
                }
            }
        } else {
            hover_menu_timer_since.set(None);
        }

        if controls_are_open {
            let Some(controls) = hover_controls.upgrade() else {
                return;
            };
            let Some(desktop) = hover_desktop.upgrade() else {
                return;
            };
            let controls_size = controls.window().size();
            let desktop_width = i32::try_from(desktop.window().size().width).unwrap_or(i32::MAX);
            let controls_width = i32::try_from(controls_size.width).unwrap_or(i32::MAX);
            let controls_height = i32::try_from(controls_size.height).unwrap_or(i32::MAX);
            let controls_x = desktop_width.saturating_sub(controls_width.saturating_add(8));
            let controls_bounds =
                point_inside_rect(pointer, controls_x, 62, controls_width, controls_height);
            let controls_button_bounds =
                point_inside_rect(pointer, desktop_width.saturating_sub(226), 0, 222, 56);
            if controls_bounds || controls_button_bounds {
                hover_controls_timer_since.set(None);
            } else {
                let outside_since = hover_controls_timer_since
                    .get()
                    .unwrap_or_else(Instant::now);
                hover_controls_timer_since.set(Some(outside_since));
                if outside_since.elapsed() >= Duration::from_millis(450) {
                    dismiss_popups_hover();
                }
            }
        } else {
            hover_controls_timer_since.set(None);
        }
    });

    // Persistent multi-turn chat history model (input always visible; history panel toggles open/closed)
    let chat_model = Rc::new(VecModel::from(vec![ChatMessageEntry {
        role: SharedString::from("agent"),
        text: SharedString::from(
            "Welcome to your 2560x1080 spatial environment. Vocal processing, stem separation, and generative workflows are ready. What shall we flow today?",
        ),
    }]));
    app.set_chat_history(ModelRc::from(chat_model.clone()));

    // Voice/Sound sensor toggle hook (wire your PipeWire/ALSA/CPAL RMS stream into set_audio_level)
    let app_weak_voice = app.as_weak();
    app.on_toggle_voice(move || {
        if let Some(ui) = app_weak_voice.upgrade() {
            let next = !ui.get_voice_active();
            ui.set_voice_active(next);
            ui.set_audio_level(if next { 0.85 } else { 0.0 });
            println!(
                "[mr-flow-shell] voice-glow -> {}",
                if next { "listening" } else { "idle" }
            );
        }
    });

    let workflow_state = Rc::new(RefCell::new(None::<WorkflowRequest>));

    // Workflow node selection callback (1..8)
    let app_weak_select = app.as_weak();
    let chat_model_select = chat_model.clone();
    let workflow_state_select = workflow_state.clone();
    app.on_select_workflow(move |node_id| {
        if let Some(ui) = app_weak_select.upgrade() {
            ui.set_active_workflow_id(node_id);
            ui.set_search_open(false);
            if let Some(wf) = WORKFLOWS.iter().find(|w| w.id == node_id) {
                let msg = format!(
                    "{} selected — {} Opening the input dialog.",
                    wf.label, wf.description
                );
                chat_model_select.push(ChatMessageEntry {
                    role: SharedString::from("agent"),
                    text: SharedString::from(msg),
                });
                if let Err(error) = begin_workflow(&ui, &workflow_state_select, node_id) {
                    eprintln!("[mr-flow-shell] {error}");
                }
            }
        }
    });

    let app_weak_workflow_navigate = app.as_weak();
    let workflow_state_navigate = workflow_state.clone();
    app.on_workflow_dialog_navigate_requested(move |path| {
        if let Some(ui) = app_weak_workflow_navigate.upgrade() {
            let mut workflow_state = workflow_state_navigate.borrow_mut();
            if let Some(request) = workflow_state.as_mut() {
                request.current_directory = PathBuf::from(path.as_str());
                set_workflow_dialog_step(&ui, request);
            }
        }
    });

    let app_weak_workflow_file = app.as_weak();
    app.on_workflow_dialog_file_selected(move |path| {
        if let Some(ui) = app_weak_workflow_file.upgrade() {
            let mut selected = ui
                .get_workflow_dialog_selected_paths()
                .iter()
                .collect::<Vec<_>>();
            if ui.get_workflow_dialog_multiple() {
                if let Some(index) = selected
                    .iter()
                    .position(|selected| selected.as_str() == path.as_str())
                {
                    selected.remove(index);
                } else {
                    selected.push(path);
                }
            } else {
                selected = vec![path];
            }
            ui.set_workflow_dialog_selected_paths(ModelRc::from(Rc::new(VecModel::from(selected))));
            let selected_paths = ui
                .get_workflow_dialog_selected_paths()
                .iter()
                .map(|path| path.to_string())
                .collect::<HashSet<_>>();
            let entries = ui
                .get_workflow_dialog_entries()
                .iter()
                .map(|mut entry| {
                    entry.selected = selected_paths.contains(entry.path.as_str());
                    entry
                })
                .collect::<Vec<_>>();
            ui.set_workflow_dialog_entries(ModelRc::from(Rc::new(VecModel::from(entries))));
        }
    });

    let app_weak_workflow_confirm = app.as_weak();
    let workflow_state_confirm = workflow_state.clone();
    app.on_workflow_dialog_confirm_requested(move || {
        if let Some(ui) = app_weak_workflow_confirm.upgrade() {
            let mut workflow_state = workflow_state_confirm.borrow_mut();
            let Some(request) = workflow_state.as_mut() else {
                ui.set_workflow_dialog_error(SharedString::from(
                    "No workflow is waiting for input.",
                ));
                return;
            };
            let step = &request.steps[request.current_step];
            let values = match step.input {
                WorkflowInput::Text { required } => {
                    let value = ui.get_workflow_dialog_text_value().trim().to_owned();
                    if required && value.is_empty() {
                        ui.set_workflow_dialog_error(SharedString::from(
                            "Enter a value to continue.",
                        ));
                        return;
                    }
                    vec![value.into()]
                }
                WorkflowInput::File { extensions, .. } => {
                    let paths = ui
                        .get_workflow_dialog_selected_paths()
                        .iter()
                        .collect::<Vec<_>>();
                    match validate_workflow_selections(&paths, extensions, false) {
                        Ok(paths) => paths.into_iter().map(Into::into).collect(),
                        Err(error) => {
                            ui.set_workflow_dialog_error(SharedString::from(error));
                            return;
                        }
                    }
                }
                WorkflowInput::Files { extensions, .. } => {
                    let paths = ui
                        .get_workflow_dialog_selected_paths()
                        .iter()
                        .collect::<Vec<_>>();
                    match validate_workflow_selections(&paths, extensions, true) {
                        Ok(paths) => paths.into_iter().map(Into::into).collect(),
                        Err(error) => {
                            ui.set_workflow_dialog_error(SharedString::from(error));
                            return;
                        }
                    }
                }
            };
            append_workflow_step_arguments(request, &values);
            request.current_step += 1;
            if request.current_step < request.steps.len() {
                set_workflow_dialog_step(&ui, request);
            } else if let Some(request) = workflow_state.take() {
                ui.set_workflow_dialog_open(false);
                let id = request.id;
                let args = request.args;
                std::thread::spawn(move || {
                    if let Err(error) = start_workflow_process(id, args) {
                        eprintln!("[mr-flow-shell] {error}");
                    }
                });
            }
        }
    });

    let app_weak_workflow_cancel = app.as_weak();
    let workflow_state_cancel = workflow_state.clone();
    app.on_workflow_dialog_cancel_requested(move || {
        if let Some(ui) = app_weak_workflow_cancel.upgrade() {
            ui.set_workflow_dialog_open(false);
        }
        workflow_state_cancel.borrow_mut().take();
    });

    app.on_open_folder_requested(move |location| {
        if let Err(error) = launch_folder(&location) {
            eprintln!("[mr-flow-shell] {error}");
        }
    });

    // Search installed desktop entries from the user's XDG application directories
    let app_weak_search = app.as_weak();
    let applications_search = applications.clone();
    app.on_search_changed(move |query| {
        if let Some(ui) = app_weak_search.upgrade() {
            let query = query.trim().to_string();
            ui.set_search_results(application_search_model(
                &applications_search.borrow(),
                &query,
                application_columns(ui.window().size().width),
            ));
            ui.set_search_open(!query.is_empty());
        }
    });

    let applications_menu_weak_search = applications_menu.as_weak();
    let applications_menu_search = applications.clone();
    applications_menu.on_applications_filter_changed(move |query| {
        if let Some(ui) = applications_menu_weak_search.upgrade() {
            ui.set_applications(application_menu_model(
                &applications_menu_search.borrow(),
                &query,
                "All",
                ui.get_columns(),
            ));
        }
    });

    let header_weak_menu = header.as_weak();
    let menu_weak_toggle = applications_menu.as_weak();
    let menu_open_toggle = menu_open.clone();
    let quick_controls_weak_menu_toggle = quick_controls.as_weak();
    let quick_controls_open_menu_toggle = quick_controls_open.clone();
    let quick_controls_focused_menu_toggle = quick_controls_focused.clone();
    let app_weak_menu_toggle = app.as_weak();
    let applications_menu_filter = applications.clone();
    let app_weak_menu_refresh = app.as_weak();
    header.on_menu_toggled(move |is_open| {
        menu_open_toggle.set(is_open);
        if is_open {
            quick_controls_open_menu_toggle.set(false);
            quick_controls_focused_menu_toggle.set(false);
            if let Some(controls) = quick_controls_weak_menu_toggle.upgrade() {
                if let Err(error) = controls.window().hide() {
                    eprintln!("[mr-flow-shell] could not close quick controls: {error}");
                }
            }
        }
        if let (Some(panel), Some(menu)) = (header_weak_menu.upgrade(), menu_weak_toggle.upgrade())
        {
            if is_open {
                let refreshed = installed_applications();
                eprintln!(
                    "[mr-flow-shell] refreshed {} installed applications",
                    refreshed.len()
                );
                *applications_menu_filter.borrow_mut() = refreshed;
                menu.invoke_reset_menu();
                let (width, height) = match current_desktop_size() {
                    Ok(size) => size,
                    Err(error) => {
                        eprintln!("[mr-flow-shell] {error}");
                        let size = menu.window().size();
                        (size.width, size.height)
                    }
                };
                let columns = application_columns(width);
                menu.set_columns(columns);
                menu.set_applications(application_menu_model(
                    &applications_menu_filter.borrow(),
                    "",
                    "All",
                    columns,
                ));
                menu.window()
                    .set_size(slint::PhysicalSize::new(width, height));
                menu.window()
                    .set_position(slint::PhysicalPosition::new(0, 0));
                menu.set_entrance_progress(0.0);
                if let Some(app) = app_weak_menu_refresh.upgrade() {
                    app.set_search_results(application_search_model(
                        &applications_menu_filter.borrow(),
                        "",
                        application_columns(app.window().size().width),
                    ));
                }
                menu.window().show().unwrap_or_else(|error| {
                    eprintln!("[mr-flow-shell] could not open Applications menu: {error}")
                });
                let menu_weak_entrance = menu.as_weak();
                Timer::single_shot(Duration::from_millis(16), move || {
                    if let Some(menu) = menu_weak_entrance.upgrade() {
                        menu.set_entrance_progress(1.0);
                    }
                });
                menu.invoke_focus_search();
                match window_id_for_title("MR. FLOW Applications") {
                    Ok(Some(window_id)) => {
                        if let Err(error) = set_window_above(&window_id) {
                            eprintln!("[mr-flow-shell] {error}");
                        }
                        if let Err(error) = activate_window(&window_id) {
                            eprintln!("[mr-flow-shell] {error}");
                        }
                        menu.invoke_focus_search();
                    }
                    Ok(None) => eprintln!(
                        "[mr-flow-shell] Applications menu window was not found after opening"
                    ),
                    Err(error) => eprintln!("[mr-flow-shell] {error}"),
                }
            } else {
                menu.hide().unwrap_or_else(|error| {
                    eprintln!("[mr-flow-shell] could not close Applications menu: {error}")
                });
            }
            panel.set_menu_open(is_open);
        }
        if let Some(app) = app_weak_menu_toggle.upgrade() {
            app.set_dismiss_popups(is_open || quick_controls_open_menu_toggle.get());
        }
    });

    let header_weak_close_menu = header.as_weak();
    let applications_menu_weak_close = applications_menu.as_weak();
    let menu_open_close = menu_open.clone();
    let quick_controls_open_menu_close = quick_controls_open.clone();
    let app_weak_menu_close = app.as_weak();
    applications_menu.on_close_requested(move || {
        menu_open_close.set(false);
        if let Some(menu) = applications_menu_weak_close.upgrade() {
            menu.hide().unwrap_or_else(|error| {
                eprintln!("[mr-flow-shell] could not close Applications menu: {error}")
            });
        }
        if let Some(header) = header_weak_close_menu.upgrade() {
            header.set_menu_open(false);
        }
        if let Some(app) = app_weak_menu_close.upgrade() {
            app.set_dismiss_popups(quick_controls_open_menu_close.get());
        }
    });

    let quick_controls_weak_toggle = quick_controls.as_weak();
    let quick_controls_header = header.as_weak();
    let quick_controls_applications_menu = applications_menu.as_weak();
    let quick_controls_open_toggle = quick_controls_open.clone();
    let quick_controls_focused_toggle = quick_controls_focused.clone();
    let quick_controls_menu_open = menu_open.clone();
    let app_weak_quick_toggle = app.as_weak();
    header.on_quick_control_requested(move |mode| {
        if mode == "open-files" {
            quick_controls_open_toggle.set(false);
            quick_controls_focused_toggle.set(false);
            if let Some(controls) = quick_controls_weak_toggle.upgrade() {
                if let Err(error) = controls.window().hide() {
                    eprintln!("[mr-flow-shell] could not close quick controls: {error}");
                }
            }
            quick_controls_menu_open.set(false);
            if let Some(menu) = quick_controls_applications_menu.upgrade() {
                if let Err(error) = menu.hide() {
                    eprintln!("[mr-flow-shell] could not close Applications menu: {error}");
                }
            }
            if let Some(header) = quick_controls_header.upgrade() {
                header.set_menu_open(false);
            }
            if let Err(error) = launch_folder("home") {
                eprintln!("[mr-flow-shell] {error}");
            }
            return;
        }
        let Some(controls) = quick_controls_weak_toggle.upgrade() else {
            return;
        };
        if quick_controls_open_toggle.get() && controls.get_mode() == mode {
            quick_controls_open_toggle.set(false);
            quick_controls_focused_toggle.set(false);
            if let Err(error) = controls.window().hide() {
                eprintln!("[mr-flow-shell] could not close quick controls: {error}");
            }
            if let Some(app) = app_weak_quick_toggle.upgrade() {
                app.set_dismiss_popups(quick_controls_menu_open.get());
            }
            return;
        }

        quick_controls_focused_toggle.set(false);
        quick_controls_menu_open.set(false);
        if let Some(menu) = quick_controls_applications_menu.upgrade() {
            if let Err(error) = menu.hide() {
                eprintln!("[mr-flow-shell] could not close Applications menu: {error}");
            }
        }
        if let Some(header) = quick_controls_header.upgrade() {
            header.set_menu_open(false);
        }

        controls.set_mode(mode.clone());
        let (width, height) = if mode == "router" {
            (380, 246)
        } else if mode == "folders" {
            (300, 312)
        } else if mode == "power" {
            (270, 104)
        } else if mode == "screenshot" {
            (380, 420)
        } else {
            (270, 96)
        };
        controls
            .window()
            .set_size(slint::PhysicalSize::new(width, height));
        match current_desktop_size() {
            Ok((desktop_width, _)) => {
                let popup_width = i32::try_from(width).unwrap_or(i32::MAX);
                let position_x = i32::try_from(desktop_width)
                    .map(|screen_width| screen_width.saturating_sub(popup_width + 8))
                    .unwrap_or(0);
                controls
                    .window()
                    .set_position(slint::PhysicalPosition::new(position_x, 62));
            }
            Err(error) => eprintln!("[mr-flow-shell] {error}"),
        }
        match mode.as_str() {
            "screenshot" => match running_windows_model(std::process::id()) {
                Ok(windows) => controls.set_windows(windows),
                Err(error) => eprintln!("[mr-flow-shell] {error}"),
            },
            "volume" => match audio_status() {
                Ok((volume, muted)) => {
                    controls.set_volume_level(volume);
                    controls.set_volume_muted(muted);
                }
                Err(error) => eprintln!("[mr-flow-shell] {error}"),
            },
            "network" => match wifi_radio_enabled() {
                Ok(enabled) => controls.set_wifi_enabled(enabled),
                Err(error) => eprintln!("[mr-flow-shell] {error}"),
            },
            "contrast" => match current_contrast_level() {
                Ok(contrast) => controls.set_contrast_level(contrast),
                Err(error) => eprintln!("[mr-flow-shell] {error}"),
            },
            "router" => controls.set_router_status(
                router_status_label()
                    .unwrap_or_else(|error| format!("OFFLINE · {error}"))
                    .into(),
            ),
            _ => {}
        }
        controls.set_entrance_progress(0.0);
        match controls.window().show() {
            Ok(()) => {
                let controls_weak_entrance = controls.as_weak();
                Timer::single_shot(Duration::from_millis(16), move || {
                    if let Some(controls) = controls_weak_entrance.upgrade() {
                        controls.set_entrance_progress(1.0);
                    }
                });
                quick_controls_open_toggle.set(true);
                if let Some(app) = app_weak_quick_toggle.upgrade() {
                    app.set_dismiss_popups(true);
                }
            }
            Err(error) => {
                eprintln!("[mr-flow-shell] could not open quick controls: {error}")
            }
        }
        if let Ok((desktop_width, _)) = current_desktop_size() {
            let popup_width = i32::try_from(width).unwrap_or(i32::MAX);
            let position_x = i32::try_from(desktop_width)
                .map(|screen_width| screen_width.saturating_sub(popup_width + 8))
                .unwrap_or(0);
            controls
                .window()
                .set_position(slint::PhysicalPosition::new(position_x, 62));
        }
        match window_id_for_title("MR. FLOW Quick Controls") {
            Ok(Some(window_id)) => {
                if let Err(error) = set_window_above(&window_id) {
                    eprintln!("[mr-flow-shell] {error}");
                }
                if let Err(error) = activate_window(&window_id) {
                    eprintln!("[mr-flow-shell] {error}");
                }
            }
            Ok(None) => {
                eprintln!("[mr-flow-shell] quick controls window was not found after opening")
            }
            Err(error) => eprintln!("[mr-flow-shell] {error}"),
        }
    });

    let dismiss_popups_close = dismiss_popups.clone();
    quick_controls.on_close_requested(move || dismiss_popups_close());

    let quick_controls_weak_router = quick_controls.as_weak();
    quick_controls.on_router_action(move |action| {
        let result = handle_router_action(&action);
        if let Some(controls) = quick_controls_weak_router.upgrade() {
            match result {
                Ok(status) => controls.set_router_status(status.into()),
                Err(error) => {
                    eprintln!("[mr-flow-shell] Connector: {error}");
                    controls.set_router_status(format!("ERROR · {error}").into());
                }
            }
        }
    });

    let dismiss_popups_power = dismiss_popups.clone();
    quick_controls.on_power_action(move |action| {
        dismiss_popups_power();
        if let Err(error) = run_power_action(&action) {
            eprintln!("[mr-flow-shell] {error}");
        }
    });

    let dismiss_popups_folder = dismiss_popups.clone();
    quick_controls.on_folder_requested(move |location| {
        dismiss_popups_folder();
        if let Err(error) = launch_folder(&location) {
            eprintln!("[mr-flow-shell] {error}");
        }
    });

    let quick_controls_weak_wifi = quick_controls.as_weak();
    quick_controls.on_wifi_toggled(move |enabled| match set_wifi_radio(enabled) {
        Ok(()) => {
            if let Some(controls) = quick_controls_weak_wifi.upgrade() {
                controls.set_wifi_enabled(enabled);
            }
        }
        Err(error) => eprintln!("[mr-flow-shell] {error}"),
    });

    quick_controls.on_network_settings_requested(move || {
        if let Err(error) = launch_network_settings() {
            eprintln!("[mr-flow-shell] {error}");
        }
    });

    quick_controls.on_volume_changed(move |volume| {
        if let Err(error) = set_audio_volume(volume) {
            eprintln!("[mr-flow-shell] {error}");
        }
    });

    let quick_controls_weak_mute = quick_controls.as_weak();
    quick_controls.on_mute_toggled(move || match toggle_audio_mute() {
        Ok(muted) => {
            if let Some(controls) = quick_controls_weak_mute.upgrade() {
                controls.set_volume_muted(muted);
            }
        }
        Err(error) => eprintln!("[mr-flow-shell] {error}"),
    });

    quick_controls.on_contrast_changed(move |value| {
        if let Err(error) = set_contrast(value) {
            eprintln!("[mr-flow-shell] {error}");
        }
    });

    let app_weak_menu_launch = app.as_weak();
    applications_menu.on_application_selected(move |application_id| {
        if let Some(ui) = app_weak_menu_launch.upgrade() {
            ui.invoke_launch_application(application_id);
        }
    });

    // Clicking a result and submitting a query both launch the selected desktop entry
    let app_weak_launch = app.as_weak();
    let applications_launch = applications.clone();
    let chat_model_launch = chat_model.clone();
    app.on_launch_application(move |application_id| {
        if let Some(ui) = app_weak_launch.upgrade() {
            let result = launch_application(&applications_launch.borrow(), application_id)
                .map(str::to_string);
            match result {
                Ok(name) => chat_model_launch.push(ChatMessageEntry {
                    role: SharedString::from("agent"),
                    text: SharedString::from(format!("Launching {name}.")),
                }),
                Err(error) => {
                    eprintln!("[mr-flow-shell] {error}");
                    chat_model_launch.push(ChatMessageEntry {
                        role: SharedString::from("agent"),
                        text: SharedString::from(error),
                    });
                }
            }
            ui.set_search_open(false);
            ui.set_search_query(SharedString::from(""));
        }
    });

    let dismiss_popups_area_capture = dismiss_popups.clone();
    quick_controls.on_screenshot_requested(move || {
        dismiss_popups_area_capture();
        std::thread::spawn(|| match capture_screenshot() {
            Ok(path) => handle_screenshot_result(path),
            Err(error) => handle_screenshot_error(error),
        });
    });

    let dismiss_popups_window_capture = dismiss_popups.clone();
    quick_controls.on_window_screenshot_requested(move |window_id| {
        dismiss_popups_window_capture();
        let window_id = window_id.to_string();
        std::thread::spawn(move || match capture_window_screenshot(&window_id) {
            Ok(path) => handle_screenshot_result(path),
            Err(error) => handle_screenshot_error(error),
        });
    });

    header.on_activate_window(|window_id| {
        if let Err(error) = activate_window(&window_id) {
            eprintln!("[mr-flow-shell] {error}");
        }
    });

    header.on_close_window(|window_id| {
        if let Err(error) = close_application_window(&window_id, std::process::id()) {
            eprintln!("[mr-flow-shell] {error}");
        }
    });

    let app_weak_submit = app.as_weak();
    let applications_submit = applications.clone();
    let chat_model_submit = chat_model.clone();
    app.on_search_submitted(move |query| {
        if let Some(ui) = app_weak_submit.upgrade() {
            if let Some(application_id) = find_application_id(&applications_submit.borrow(), &query)
            {
                ui.invoke_launch_application(application_id);
            } else if !query.trim().is_empty() {
                chat_model_submit.push(ChatMessageEntry {
                    role: SharedString::from("agent"),
                    text: SharedString::from(format!(
                        "No installed applications match \"{}\".",
                        query.trim()
                    )),
                });
                ui.set_search_open(false);
                ui.set_search_query(SharedString::from(""));
            }
        }
    });

    // MR. FLOW command console submission (opens chat history + illuminates orb during voice reply, zero motion)
    let reply_timer = Rc::new(Timer::default());
    let reply_timer_ref = reply_timer.clone();
    let app_weak_agent = app.as_weak();
    let chat_model_agent = chat_model.clone();
    let workflow_state_agent = workflow_state.clone();
    app.on_agent_command_submitted(move |prompt| {
        if let Some(ui) = app_weak_agent.upgrade() {
            let trimmed = prompt.trim();
            if !trimmed.is_empty() {
                chat_model_agent.push(ChatMessageEntry {
                    role: SharedString::from("user"),
                    text: SharedString::from(trimmed),
                });
            }
            let (matched_id, reply) = route_agent_prompt(&prompt);
            if let Some(id) = matched_id {
                ui.set_active_workflow_id(id);
            }
            chat_model_agent.push(ChatMessageEntry {
                role: SharedString::from("agent"),
                text: SharedString::from(reply),
            });
            ui.set_chat_history_open(true);
            ui.set_agent_input(SharedString::from(""));
            ui.set_voice_active(true);
            ui.set_audio_level(0.9);

            let weak_off = ui.as_weak();
            reply_timer_ref.start(
                TimerMode::SingleShot,
                Duration::from_millis(1800),
                move || {
                    if let Some(handle) = weak_off.upgrade() {
                        handle.set_voice_active(false);
                        handle.set_audio_level(0.0);
                    }
                },
            );

            if let Some(id) = matched_id {
                if let Err(error) = begin_workflow(&ui, &workflow_state_agent, id) {
                    eprintln!("[mr-flow-shell] {error}");
                }
            }
        }
    });

    app.run()
}

#[cfg(test)]
mod tests {
    use super::*;
    use slint::Model;
    use std::time::{SystemTime, UNIX_EPOCH};

    struct TestDirectory(PathBuf);

    #[test]
    fn system_monitor_parses_cpu_memory_and_gpu_metrics() {
        let previous = cpu_counters("cpu 100 20 30 400 50 0 0 0 0 0\n").unwrap();
        let current = cpu_counters("cpu 120 30 60 490 60 0 0 0 0 0\n").unwrap();
        assert_eq!(previous, (600, 450));
        assert_eq!(cpu_usage_percent(previous, current), Some(37.5));
        assert_eq!(
            processor_model("vendor_id : GenuineIntel\nmodel name : Example CPU\n").unwrap(),
            "Example CPU"
        );
        assert_eq!(
            memory_usage("MemTotal: 2097152 kB\nMemAvailable: 524288 kB\n").unwrap(),
            "1.5 / 2.0 GiB · 75%"
        );
        assert_eq!(
            gpu_info_from_nvidia_csv("NVIDIA Example, 17, 2048, 8192\n").unwrap(),
            "NVIDIA Example · 17% · 2.0/8.0 GiB"
        );
        assert!(cpu_counters("intr 42\n").is_err());
        assert!(gpu_info_from_nvidia_csv("NVIDIA Example, N/A\n").is_err());
    }

    #[test]
    fn taskbar_titles_are_compact_and_never_exceed_eight_characters() {
        assert_eq!(compact_taskbar_title("Terminal"), "Terminal");
        assert_eq!(compact_taskbar_title("/ - Visual Studio Code"), "Visual…");
        assert_eq!(compact_taskbar_title("Calculator"), "Calcula…");
        assert_eq!(
            compact_taskbar_title("应用程序标题过长了"),
            "应用程序标题过…"
        );
        assert!(
            compact_taskbar_title("a very long application title")
                .chars()
                .count()
                <= 8
        );
    }

    #[test]
    fn reads_primary_accent_from_saved_theme() {
        assert_eq!(
            parse_saved_accent(r##"{"accent_color":"#00ff66","secondary_color":"#00f2fe"}"##)
                .unwrap(),
            slint::Color::from_rgb_u8(0, 255, 102)
        );
        assert!(parse_saved_accent(r##"{"secondary_color":"#00f2fe"}"##).is_err());
    }

    #[test]
    fn workflow_menu_targets_installed_python_tools() {
        let expected = [
            "/opt/floworkos/bin/flowork-vocal-master",
            "/opt/floworkos/bin/flowork-stem-split",
            "/opt/floworkos/bin/flowork-suno-59s",
            "/usr/bin/python3",
            "/usr/bin/python3",
            "/opt/floworkos/bin/flowork-suno-cover",
            "/usr/bin/python3",
            "/opt/floworkos/bin/flowork-track-split",
        ];
        assert_eq!(WORKFLOWS.len(), expected.len());
        for (index, (workflow, program)) in WORKFLOWS.iter().zip(expected).enumerate() {
            assert_eq!(workflow.id, index as i32 + 1);
            assert_eq!(workflow.program, program, "{}", workflow.label);
        }
        assert_eq!(
            route_agent_prompt("7 render").0,
            Some(7),
            "Agent workflow routing should activate the same Python tool"
        );
        assert_eq!(route_agent_prompt("unmapped request").0, None);
    }

    #[test]
    fn workflow_file_browser_filters_extensions_and_keeps_folders() {
        let temp = TestDirectory::new();
        fs::create_dir(temp.0.join("albums")).unwrap();
        fs::write(temp.0.join("song.WAV"), b"audio").unwrap();
        fs::write(temp.0.join("cover.png"), b"image").unwrap();
        fs::write(temp.0.join(".hidden.wav"), b"hidden").unwrap();

        let (_, entries) = workflow_file_entries(&temp.0, &["wav"]).unwrap();
        let names = entries
            .iter()
            .map(|entry| entry.name.to_string())
            .collect::<Vec<_>>();
        assert_eq!(names, ["albums", "song.WAV"]);
        assert!(entries[0].is_directory);
        assert!(!entries[1].is_directory);
        assert!(!entries[1].selected);
    }

    #[test]
    fn multi_image_workflow_builds_repeated_image_arguments() {
        let mut request = workflow_request(7).unwrap();
        append_workflow_step_arguments(
            &mut request,
            &[PathBuf::from("/tmp/audio.wav").into_os_string()],
        );
        request.current_step += 1;
        append_workflow_step_arguments(
            &mut request,
            &[
                PathBuf::from("/tmp/one.png").into_os_string(),
                PathBuf::from("/tmp/two.png").into_os_string(),
            ],
        );
        let args = request
            .args
            .iter()
            .map(|arg| arg.to_string_lossy().to_string())
            .collect::<Vec<_>>();
        assert_eq!(
            args,
            [
                "/opt/floworkos/engine/renderer_4k/renderer_4k.py",
                "--audio",
                "/tmp/audio.wav",
                "--image",
                "/tmp/one.png",
                "--image",
                "/tmp/two.png",
            ]
        );
    }

    #[test]
    fn resolves_spatial_folder_targets() {
        let home = Path::new("/home/test-user");
        for (location, expected) in [
            ("desktop", "Desktop"),
            ("pictures", "Pictures"),
            ("audio", "Audio"),
            ("videos", "Videos"),
            ("downloads", "Downloads"),
            ("screenshots", "Pictures/Screenshots"),
            ("documents", "Documents"),
        ] {
            assert_eq!(
                folder_shortcut_path(home, location).unwrap(),
                home.join(expected),
                "{location}"
            );
        }
        assert_eq!(
            folder_shortcut_path(home, "home").unwrap(),
            home.to_path_buf()
        );
        assert_eq!(
            folder_shortcut_path(home, "applications").unwrap(),
            PathBuf::from("/opt/floworkos/apps")
        );
        assert_eq!(
            folder_shortcut_path(home, "games").unwrap(),
            PathBuf::from("/opt/floworkos/system/system_promp/promps")
        );
        assert_eq!(
            folder_shortcut_path(home, "skills").unwrap(),
            PathBuf::from("/opt/floworkos/skills")
        );
        assert_eq!(
            folder_shortcut_path(home, "music").unwrap(),
            home.join("Music")
        );
        assert!(folder_shortcut_path(home, "unknown").is_err());
    }

    impl TestDirectory {
        fn new() -> Self {
            let unique = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .expect("system clock should be after UNIX epoch")
                .as_nanos();
            let path = std::env::temp_dir().join(format!(
                "mr-flow-shell-app-search-{}-{unique}",
                std::process::id()
            ));
            fs::create_dir_all(&path).expect("create isolated test directory");
            Self(path)
        }
    }

    impl Drop for TestDirectory {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).expect("remove isolated test directory");
        }
    }

    #[test]
    fn pointer_hover_bounds_include_the_anchor_and_exclude_the_far_edges() {
        assert!(point_inside_rect((12, 62), 12, 62, 430, 430));
        assert!(point_inside_rect((441, 491), 12, 62, 430, 430));
        assert!(!point_inside_rect((442, 491), 12, 62, 430, 430));
        assert!(!point_inside_rect((441, 492), 12, 62, 430, 430));
        assert!(!point_inside_rect((11, 62), 12, 62, 430, 430));
        assert!(point_inside_rect((20, 20), 0, 0, 60, 56));
        assert!(point_inside_rect((7, 7), 0, 0, 8, 8));
        assert!(!point_inside_rect((8, 7), 0, 0, 8, 8));
    }

    #[test]
    fn catalog_prefers_user_entries_and_honors_hidden_overrides() {
        let temp = TestDirectory::new();
        let user_apps = temp.0.join("user/applications");
        let system_apps = temp.0.join("system/applications");
        fs::create_dir_all(&user_apps).unwrap();
        fs::create_dir_all(system_apps.join("Utilities")).unwrap();

        fs::write(
            user_apps.join("masked.desktop"),
            "[Desktop Entry]\nType=Application\nName=Masked\nExec=missing-app\nHidden=true\n",
        )
        .unwrap();
        fs::write(
            system_apps.join("masked.desktop"),
            "[Desktop Entry]\nType=Application\nName=Should Not Appear\nExec=gio\n",
        )
        .unwrap();
        fs::write(
            system_apps.join("Utilities/editor.desktop"),
            "[Desktop Entry]\nType=Application\nName=Text Editor\nComment=Edit plain text\nExec=gio\nCategories=Development;IDE;\n",
        )
        .unwrap();
        fs::write(
            system_apps.join("hidden.desktop"),
            "[Desktop Entry]\nType=Application\nName=Hidden Entry\nExec=gio\nNoDisplay=true\n",
        )
        .unwrap();

        let apps = scan_application_directories(&[user_apps, system_apps]);

        assert_eq!(apps.len(), 1);
        assert_eq!(apps[0].desktop_id, "Utilities-editor.desktop");
        assert_eq!(apps[0].name, "Text Editor");
        assert_eq!(apps[0].description, "Edit plain text");
        assert_eq!(apps[0].category, "Development");
        assert!(application_matches(&apps[0], "PLAIN"));
        assert!(!application_matches(&apps[0], "masked"));
        assert_eq!(find_application_id(&apps, "   "), None);
    }

    #[test]
    fn parses_desktop_entry_values_without_reading_other_groups() {
        let app = parse_desktop_entry(
            "[Desktop Entry]\nType=Application\nName=Text\\sEditor\nExec=gio\nComment=One\\nTwo\nIcon=org.example.TextEditor\n[Desktop Action Open]\nName=Other\n",
            "text-editor.desktop".to_string(),
            PathBuf::from("/apps/text-editor.desktop"),
        )
        .expect("valid desktop application should parse");

        assert_eq!(app.name, "Text Editor");
        assert_eq!(app.description, "One\nTwo");
        assert_eq!(app.category, "Other");
        assert_eq!(app.icon_name.as_deref(), Some("org.example.TextEditor"));
    }

    #[test]
    fn launches_selected_desktop_entry_with_gio() {
        let temp = TestDirectory::new();
        let marker = temp.0.join("launched");
        let launcher = temp.0.join("launch-probe");
        fs::write(
            &launcher,
            format!(
                "#!/bin/sh\n/usr/bin/touch {}\n/usr/bin/sleep 2\n",
                marker.display()
            ),
        )
        .unwrap();
        let mut permissions = fs::metadata(&launcher).unwrap().permissions();
        use std::os::unix::fs::PermissionsExt;
        permissions.set_mode(0o755);
        fs::set_permissions(&launcher, permissions).unwrap();
        let desktop_file = temp.0.join("probe.desktop");
        fs::write(
            &desktop_file,
            format!(
                "[Desktop Entry]\nType=Application\nName=Launch Probe\nExec={}\n",
                launcher.display()
            ),
        )
        .unwrap();
        let applications = [InstalledApplication {
            desktop_id: "probe.desktop".to_string(),
            name: "Launch Probe".to_string(),
            description: "Test launch".to_string(),
            category: "Other".to_string(),
            icon_name: None,
            icon: None,
            desktop_file,
        }];

        let launch_started = Instant::now();
        assert_eq!(
            launch_application(&applications, 0).unwrap(),
            "Launch Probe"
        );
        assert!(
            launch_started.elapsed() < Duration::from_secs(1),
            "launching must not wait for the application process to exit"
        );
        let deadline = Instant::now() + Duration::from_secs(2);
        while !marker.exists() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(
            marker.exists(),
            "gio should start the selected desktop entry"
        );
    }

    #[test]
    fn applications_menu_filters_by_category_and_recent_entries() {
        let applications = [
            InstalledApplication {
                desktop_id: "google-chrome.desktop".to_string(),
                name: "Chrome".to_string(),
                description: "Web browser".to_string(),
                category: "Internet".to_string(),
                icon_name: None,
                icon: None,
                desktop_file: PathBuf::from("/apps/google-chrome.desktop"),
            },
            InstalledApplication {
                desktop_id: "code.desktop".to_string(),
                name: "Code".to_string(),
                description: "Editor".to_string(),
                category: "Development".to_string(),
                icon_name: None,
                icon: None,
                desktop_file: PathBuf::from("/apps/code.desktop"),
            },
            InstalledApplication {
                desktop_id: "flowork.desktop".to_string(),
                name: "Flowork".to_string(),
                description: "System tool".to_string(),
                category: "System".to_string(),
                icon_name: None,
                icon: None,
                desktop_file: PathBuf::from("/apps/flowork.desktop"),
            },
        ];

        let all = application_menu_model(&applications, "", "All", 2);
        assert_eq!(all.row_count(), 3);
        let first = all.row_data(0).unwrap();
        assert_eq!(first.desktop_id, "google-chrome.desktop");
        assert_eq!((first.row, first.column), (0, 0));
        let third = all.row_data(2).unwrap();
        assert_eq!((third.row, third.column), (1, 0));
        assert!(!first.has_icon);

        let system = application_menu_model(&applications, "", "System", 2);
        assert_eq!(system.row_count(), 1);
        assert_eq!(system.row_data(0).unwrap().name, "Flowork");

        let filtered = application_menu_model(&applications, "code", "All", 2);
        assert_eq!(filtered.row_count(), 1);
        let code = filtered.row_data(0).unwrap();
        assert_eq!(code.id, 1);
        assert_eq!((code.row, code.column), (0, 0));
    }

    #[test]
    fn application_launcher_columns_adapt_to_screen_width() {
        assert_eq!(application_columns(640), 2);
        assert_eq!(application_columns(1920), 9);
        assert_eq!(application_columns(2560), 10);
    }

    #[test]
    fn icon_lookup_candidates_prefer_vector_icons() {
        let candidates = icon_file_candidates(Path::new("/icons/apps"), "sample-app");
        assert_eq!(
            candidates,
            vec![
                PathBuf::from("/icons/apps/sample-app.svg"),
                PathBuf::from("/icons/apps/sample-app.png"),
                PathBuf::from("/icons/apps/sample-app.webp"),
                PathBuf::from("/icons/apps/sample-app.jpg"),
                PathBuf::from("/icons/apps/sample-app.jpeg"),
            ]
        );
        assert_eq!(
            icon_file_candidates(Path::new("/icons/apps"), "sample.png"),
            vec![PathBuf::from("/icons/apps/sample.png")]
        );
    }

    #[test]
    fn shell_window_detection_rejects_malformed_window_ids() {
        assert!(valid_window_id("0x1af"));
        assert!(!valid_window_id("0x"));
        assert!(!valid_window_id("0x12; rm"));
        assert!(!valid_window_id("window-12"));
    }

    #[test]
    fn shell_window_detection_and_state_parsing_are_precise() {
        let windows = concat!(
            "0x00000010  0 1234  mrflow Visual Studio Code\n",
            "0x00000020  0 4321  mrflow MR. FLOW — Spatial Linux Shell\n",
        );
        assert_eq!(
            window_id_by_title(windows, 4321, "MR. FLOW — Spatial Linux Shell"),
            Some("0x00000020")
        );
        assert_eq!(
            window_id_by_title(windows, 9999, "MR. FLOW — Spatial Linux Shell"),
            None
        );
        let tree = concat!(
            "     0x00000010 \"Visual Studio Code\": (\"code\" \"Code\")  1195x900+0+0\n",
            "     0x00000020 \"MR. FLOW Slint Panel\": (\"mr-flow-shell\" \"mr-flow-shell\")  2560x56+0+0\n",
        );
        assert_eq!(
            window_id_by_tree_title(tree, "MR. FLOW Slint Panel"),
            Some("0x00000020")
        );
        assert_eq!(window_id_by_tree_title(tree, "Missing"), None);
        assert!(window_has_state(
            "_NET_WM_STATE(ATOM) = _NET_WM_STATE_MAXIMIZED_VERT, _NET_WM_STATE_BELOW",
            "_NET_WM_STATE_BELOW"
        ));
        assert!(!window_has_state(
            "_NET_WM_STATE(ATOM) = _NET_WM_STATE_MAXIMIZED_VERT",
            "_NET_WM_STATE_BELOW"
        ));
        assert!(window_has_state(
            concat!(
                "_NET_WM_WINDOW_TYPE(ATOM) = _NET_WM_WINDOW_TYPE_DOCK\n",
                "_NET_WM_STATE(ATOM) = _NET_WM_STATE_ABOVE, _NET_WM_STATE_STICKY",
            ),
            "_NET_WM_STATE_STICKY"
        ));
        assert!(window_has_type(
            "_NET_WM_WINDOW_TYPE(ATOM) = _NET_WM_WINDOW_TYPE_DESKTOP",
            "_NET_WM_WINDOW_TYPE_DESKTOP"
        ));
        assert!(!window_has_type(
            "_NET_WM_WINDOW_TYPE(ATOM) = _NET_WM_WINDOW_TYPE_NORMAL",
            "_NET_WM_WINDOW_TYPE_DESKTOP"
        ));
    }

    #[test]
    fn taskbar_window_entries_only_include_visible_desktop_windows() {
        let windows = concat!(
            "0x00000010  0 1234  mrflow Visual Studio Code\n",
            "0x00000011  1 5678  mrflow Old Workspace App\n",
            "0x00000012  -1 7654  mrflow Sticky App\n",
            "0x00000013  0 7654  mrflow FloworkClickOverlay\n",
            "0x00000014  0 7654  mrflow xfce4-notifyd\n",
            "0x00000020  0 4321  mrflow MR. FLOW Slint Panel\n",
            "0x00000030  0 4321  mrflow MR. FLOW — Spatial Linux Shell\n",
        );
        let entries = desktop_window_entries(windows, 4321, 0, Some("0x10"));
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].id, "0x00000010");
        assert_eq!(entries[0].title, "Visual Studio Code");
        assert!(entries[0].active);
        assert_eq!(entries[1].id, "0x00000012");
        assert!(!entries[1].active);
        assert!(window_ids_match("0x00000010", "0x10"));
        assert!(!window_ids_match("0x10", "0x11"));
    }

    #[test]
    fn screenshot_window_validation_only_accepts_external_listed_windows() {
        let windows = concat!(
            "0x00000010  0 1234  mrflow Visual Studio Code\n",
            "0x00000020  0 4321  mrflow MR. FLOW Slint Panel\n",
        );
        assert!(is_external_window_id(windows, 4321, "0x00000010"));
        assert!(!is_external_window_id(windows, 4321, "0x00000020"));
        assert!(!is_external_window_id(windows, 9999, "0x00000030"));
    }

    #[test]
    fn desktop_dimensions_prefer_active_workspace() {
        let desktops = concat!(
            "0  - DG: 1920x1080 VP: N/A WA: 0,0 1920x1080 Workspace 1\n",
            "1  * DG: 2560x1080 VP: 0,0 WA: 0,56 2560x1024 Workspace 2\n",
        );
        assert_eq!(desktop_size_from_listing(desktops), Some((2560, 1080)));
        assert_eq!(desktop_size_from_listing("no desktop information"), None);
    }

    #[test]
    fn workspace_overview_parses_desktop_names_and_window_previews() {
        let desktops = concat!(
            "0  * DG: 2560x1080 VP: 0,0 WA: 0,56 2560x1024 Workspace 1\n",
            "1  - DG: 2560x1080 VP: N/A WA: 0,56 2560x1024 Workspace 2\n",
            "2  - DG: 2560x1080 VP: N/A WA: 0,56 2560x1024 Workspace 3\n",
        );
        let workspaces = workspace_entries_from_listing(desktops);
        assert_eq!(workspaces.len(), 3);
        assert_eq!(workspaces[0].name, "Workspace 1");
        assert!(workspaces[0].active);
        assert_eq!(workspaces[1].id, 1);
        assert!(!workspaces[1].active);

        let windows = concat!(
            "0x00000010  0 1234  1280  54  1280  972  mrflow Google Chrome\n",
            "0x00000020  1 5678  320   160  960   720   mrflow Visual Studio Code\n",
            "0x00000030  -1 7654  0     0    2560  1080  mrflow Sticky Window\n",
            "0x00000040  0 9999  0     0    2560  1080  mrflow Own Shell\n",
        );
        let previews = workspace_windows_from_listing(windows, 9999, 2560, 1080);
        assert_eq!(previews.len(), 3);
        assert_eq!(previews[0].desktop_id, 0);
        assert!((previews[0].x - 0.5).abs() < 0.001);
        assert_eq!(previews[1].title, "Visual Studio Code");
        assert_eq!(previews[2].desktop_id, -1);
        assert_eq!(previews[2].width, 1.0);
    }

    #[test]
    fn contrast_slider_uses_neutral_gamma_at_midpoint() {
        assert!(contrast_level_from_gamma(0.6).abs() < 0.01);
        assert!((contrast_level_from_gamma(1.0) - 50.0).abs() < 0.01);
        assert!((contrast_level_from_gamma(1.4) - 100.0).abs() < 0.01);
        assert_eq!(contrast_level_from_gamma(2.0), 100.0);
    }
}
