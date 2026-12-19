use slint::{ComponentHandle, Image, ModelRc, Timer, TimerMode, VecModel};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::rc::Rc;
use std::time::Duration;

mod start_menu_ui {
    include!(concat!(env!("OUT_DIR"), "/main.rs"));
}

use start_menu_ui::{AppEntry, AppRow, MainWindow};

#[derive(Clone, Debug, PartialEq)]
struct App {
    name: String,
    detail: String,
    category: String,
    desktop_id: String,
    launcher_path: PathBuf,
    icon_path: Option<PathBuf>,
    icon: Image,
    favorite: bool,
    modified: Option<std::time::SystemTime>,
}

#[derive(Default)]
struct DesktopEntry {
    name: Option<String>,
    generic_name: Option<String>,
    comment: Option<String>,
    icon: Option<String>,
    categories: Vec<String>,
    entry_type: Option<String>,
    exec: Option<String>,
    dbus_activatable: bool,
    try_exec: Option<String>,
    no_display: bool,
    hidden: bool,
    only_show_in: Vec<String>,
    not_show_in: Vec<String>,
}

fn unescape_entry_value(value: &str) -> String {
    let mut unescaped = String::with_capacity(value.len());
    let mut chars = value.chars();

    while let Some(ch) = chars.next() {
        if ch != '\\' {
            unescaped.push(ch);
            continue;
        }

        match chars.next() {
            Some('s') => unescaped.push(' '),
            Some('n') => unescaped.push('\n'),
            Some('t') => unescaped.push('\t'),
            Some('r') => unescaped.push('\r'),
            Some('\\') => unescaped.push('\\'),
            Some(other) => {
                unescaped.push('\\');
                unescaped.push(other);
            }
            None => unescaped.push('\\'),
        }
    }

    unescaped
}

fn parse_desktop_entry(contents: &str) -> DesktopEntry {
    let mut entry = DesktopEntry::default();
    let mut in_desktop_entry_group = false;

    for line in contents.lines().map(str::trim) {
        if line.starts_with('#') || line.is_empty() {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            in_desktop_entry_group = line == "[Desktop Entry]";
            continue;
        }
        if !in_desktop_entry_group {
            continue;
        }

        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let value = unescape_entry_value(value.trim());
        match key.trim() {
            "Name" => entry.name = Some(value),
            "GenericName" => entry.generic_name = Some(value),
            "Comment" => entry.comment = Some(value),
            "Icon" => entry.icon = Some(value),
            "Categories" => {
                entry.categories = value
                    .split(';')
                    .filter(|category| !category.is_empty())
                    .map(str::to_owned)
                    .collect()
            }
            "Type" => entry.entry_type = Some(value),
            "Exec" => entry.exec = Some(value),
            "DBusActivatable" => entry.dbus_activatable = value.eq_ignore_ascii_case("true"),
            "TryExec" => entry.try_exec = Some(value),
            "NoDisplay" => entry.no_display = value.eq_ignore_ascii_case("true"),
            "Hidden" => entry.hidden = value.eq_ignore_ascii_case("true"),
            "OnlyShowIn" => {
                entry.only_show_in = value
                    .split(';')
                    .filter(|desktop| !desktop.is_empty())
                    .map(str::to_owned)
                    .collect()
            }
            "NotShowIn" => {
                entry.not_show_in = value
                    .split(';')
                    .filter(|desktop| !desktop.is_empty())
                    .map(str::to_owned)
                    .collect()
            }
            _ => {}
        }
    }

    entry
}

fn data_home() -> PathBuf {
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share")))
        .unwrap_or_else(|| PathBuf::from("/.local/share"))
}

fn data_dirs() -> Vec<PathBuf> {
    std::env::var_os("XDG_DATA_DIRS")
        .map(|dirs| {
            std::env::split_paths(&dirs)
                .filter(|path| !path.as_os_str().is_empty())
                .collect()
        })
        .filter(|dirs: &Vec<PathBuf>| !dirs.is_empty())
        .unwrap_or_else(|| {
            vec![
                PathBuf::from("/usr/local/share"),
                PathBuf::from("/usr/share"),
            ]
        })
}

fn application_dirs() -> Vec<PathBuf> {
    let mut dirs = vec![data_home().join("applications")];
    dirs.extend(data_dirs().into_iter().map(|dir| dir.join("applications")));
    dirs.push(PathBuf::from("/opt/floworkos/apps"));

    let mut seen = HashSet::new();
    dirs.into_iter()
        .filter(|dir| seen.insert(dir.clone()))
        .collect()
}

fn collect_desktop_files(root: &Path, files: &mut Vec<(String, PathBuf)>) {
    let entries = match fs::read_dir(root) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return,
        Err(error) => {
            eprintln!(
                "Flowork Start Menu: cannot scan {}: {error}",
                root.display()
            );
            return;
        }
    };

    let mut entries = entries
        .filter_map(|entry| match entry {
            Ok(entry) => Some(entry.path()),
            Err(error) => {
                eprintln!(
                    "Flowork Start Menu: cannot read an entry in {}: {error}",
                    root.display()
                );
                None
            }
        })
        .collect::<Vec<_>>();
    entries.sort();

    for path in entries {
        if path.is_dir() {
            collect_desktop_files(&path, files);
        } else if path
            .extension()
            .is_some_and(|extension| extension == "desktop")
        {
            let relative = path.strip_prefix(root).unwrap_or(&path);
            let desktop_id = relative
                .components()
                .map(|component| component.as_os_str().to_string_lossy())
                .collect::<Vec<_>>()
                .join("-");
            files.push((desktop_id, path));
        }
    }
}

fn icon_theme_from_config(contents: &str) -> Option<String> {
    serde_json::from_str::<serde_json::Value>(contents)
        .ok()?
        .get("icon_theme")?
        .as_str()
        .filter(|theme| !theme.is_empty())
        .map(str::to_owned)
}

fn active_icon_theme() -> String {
    let mut configs = std::env::var_os("HOME")
        .map(PathBuf::from)
        .map(|home| vec![home.join(".config/flowork/theme.json")])
        .unwrap_or_default();
    configs.push(PathBuf::from("/opt/floworkos/theme/current-theme.json"));

    for config in configs {
        let Ok(contents) = fs::read_to_string(config) else {
            continue;
        };
        if let Some(theme) = icon_theme_from_config(&contents) {
            return theme;
        }
    }

    "hicolor".to_owned()
}

fn icon_theme_roots() -> Vec<PathBuf> {
    let mut icon_bases = vec![data_home().join("icons")];
    icon_bases.extend(data_dirs().into_iter().map(|dir| dir.join("icons")));
    if let Some(home) = std::env::var_os("HOME") {
        icon_bases.push(PathBuf::from(home).join(".icons"));
    }
    icon_bases.push(PathBuf::from("/opt/floworkos/theme/icons"));

    let mut themes = vec![active_icon_theme()];
    let mut visited = HashSet::new();
    let mut index = 0;
    while index < themes.len() {
        let theme = themes[index].clone();
        index += 1;
        if !visited.insert(theme.clone()) {
            continue;
        }
        for base in &icon_bases {
            let index_file = base.join(&theme).join("index.theme");
            let Ok(contents) = fs::read_to_string(index_file) else {
                continue;
            };
            let inherits = contents
                .lines()
                .find_map(|line| {
                    let (key, value) = line.trim().split_once('=')?;
                    (key.trim() == "Inherits").then_some(value)
                })
                .unwrap_or_default();
            for inherited in inherits
                .split(',')
                .map(str::trim)
                .filter(|name| !name.is_empty())
            {
                if !themes.contains(&inherited.to_owned()) {
                    themes.push(inherited.to_owned());
                }
            }
        }
    }
    if !themes.iter().any(|theme| theme == "hicolor") {
        themes.push("hicolor".to_owned());
    }

    let mut roots = Vec::new();
    let mut unique_roots = HashSet::new();
    for theme in themes {
        for base in &icon_bases {
            let root = base.join(&theme);
            if root.is_dir() && unique_roots.insert(root.clone()) {
                roots.push(root);
            }
        }
    }
    roots
}

fn index_icon_files(root: &Path, icons: &mut HashMap<String, PathBuf>) {
    let entries = match fs::read_dir(root) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return,
        Err(error) => {
            eprintln!(
                "Flowork Start Menu: cannot scan icon directory {}: {error}",
                root.display()
            );
            return;
        }
    };

    for entry in entries {
        let entry = match entry {
            Ok(entry) => entry,
            Err(error) => {
                eprintln!(
                    "Flowork Start Menu: cannot read icons in {}: {error}",
                    root.display()
                );
                continue;
            }
        };
        let path = entry.path();
        if path.is_dir() {
            index_icon_files(&path, icons);
        } else if path.is_file()
            && path
                .extension()
                .and_then(|extension| extension.to_str())
                .is_some_and(|extension| {
                    matches!(extension, "png" | "svg" | "xpm" | "webp" | "jpg" | "jpeg")
                })
        {
            let Some(name) = path.file_stem().and_then(|name| name.to_str()) else {
                continue;
            };
            icons.entry(name.to_owned()).or_insert(path);
        }
    }
}

fn build_icon_index() -> HashMap<String, PathBuf> {
    let mut icons = HashMap::new();
    for root in icon_theme_roots() {
        index_icon_files(&root, &mut icons);
    }

    for pixmaps in data_dirs()
        .into_iter()
        .map(|dir| dir.join("pixmaps"))
        .chain(std::iter::once(PathBuf::from("/opt/floworkos/icons")))
    {
        index_icon_files(&pixmaps, &mut icons);
    }
    icons
}

fn resolve_icon(icon: Option<&str>, icons: &HashMap<String, PathBuf>) -> Option<PathBuf> {
    let icon = icon?.trim();
    if icon.is_empty() {
        return None;
    }

    let icon_path = Path::new(icon);
    if icon_path.is_file() {
        return Some(icon_path.to_path_buf());
    }

    let file_name = icon_path.file_name().and_then(|name| name.to_str())?;
    let has_icon_extension = icon_path
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            matches!(extension, "png" | "svg" | "xpm" | "webp" | "jpg" | "jpeg")
        });
    let name = if has_icon_extension {
        icon_path.file_stem().and_then(|name| name.to_str())?
    } else {
        file_name
    };
    icons.get(name).cloned()
}

fn app_category(categories: &[String]) -> String {
    if categories.iter().any(|category| {
        matches!(
            category.as_str(),
            "Network" | "WebBrowser" | "Email" | "InstantMessaging"
        )
    }) {
        "Internet".to_owned()
    } else if categories.iter().any(|category| {
        matches!(
            category.as_str(),
            "AudioVideo" | "Audio" | "Video" | "Graphics" | "Photography"
        )
    }) {
        "Media".to_owned()
    } else if categories.iter().any(|category| {
        matches!(
            category.as_str(),
            "Office" | "Development" | "TextEditor" | "IDE" | "Education"
        )
    }) {
        "Productivity".to_owned()
    } else if categories.iter().any(|category| {
        matches!(
            category.as_str(),
            "System" | "Settings" | "HardwareSettings" | "Monitor"
        )
    }) {
        "System".to_owned()
    } else {
        "Other".to_owned()
    }
}

fn command_exists(command: &str) -> bool {
    let command = command.split_whitespace().next().unwrap_or_default();
    if command.is_empty() {
        return false;
    }
    let command_path = Path::new(command);
    if command_path.is_absolute() {
        return command_path.is_file();
    }
    std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
        .any(|directory| directory.join(command).is_file())
}

fn desktop_is_visible(entry: &DesktopEntry) -> bool {
    if entry.entry_type.as_deref() != Some("Application")
        || entry.no_display
        || entry.hidden
        || entry.name.as_deref().is_none_or(str::is_empty)
    {
        return false;
    }
    if entry.exec.as_deref().is_none_or(str::is_empty) && !entry.dbus_activatable {
        return false;
    }
    if entry
        .try_exec
        .as_deref()
        .is_some_and(|try_exec| !command_exists(try_exec))
    {
        return false;
    }

    let current_desktops = std::env::var("XDG_CURRENT_DESKTOP")
        .unwrap_or_default()
        .split(':')
        .map(str::to_owned)
        .collect::<HashSet<_>>();
    if !entry.only_show_in.is_empty()
        && !entry
            .only_show_in
            .iter()
            .any(|desktop| current_desktops.contains(desktop))
    {
        return false;
    }
    !entry
        .not_show_in
        .iter()
        .any(|desktop| current_desktops.contains(desktop))
}

fn launcher_metadata(directories: &[PathBuf]) -> Vec<(String, PathBuf)> {
    let mut launchers = Vec::new();
    let mut seen_ids = HashSet::new();

    for directory in directories {
        let mut files = Vec::new();
        collect_desktop_files(directory, &mut files);
        for (desktop_id, path) in files {
            if seen_ids.insert(desktop_id.clone()) {
                launchers.push((desktop_id, path));
            }
        }
    }

    launchers
}

type LauncherSignature = Vec<(String, PathBuf, Option<std::time::SystemTime>, Option<u64>)>;

fn launcher_signature(launchers: &[(String, PathBuf)]) -> LauncherSignature {
    launchers
        .iter()
        .filter_map(|(desktop_id, path)| match fs::metadata(path) {
            Ok(metadata) => Some((
                desktop_id.clone(),
                path.clone(),
                metadata.modified().ok(),
                Some(metadata.len()),
            )),
            Err(error) => {
                eprintln!(
                    "Flowork Start Menu: cannot inspect launcher {}: {error}",
                    path.display()
                );
                None
            }
        })
        .collect()
}

fn discover_apps_from(directories: &[PathBuf], icons: &HashMap<String, PathBuf>) -> Vec<App> {
    let favorites = [
        "google-chrome.desktop",
        "flowork-settings.desktop",
        "flowork-files.desktop",
        "flowork-connector.desktop",
        "9router.desktop",
        "code.desktop",
    ];
    let mut apps = launcher_metadata(directories)
        .into_iter()
        .filter_map(|(desktop_id, launcher_path)| {
            let contents = match fs::read_to_string(&launcher_path) {
                Ok(contents) => contents,
                Err(error) => {
                    eprintln!(
                        "Flowork Start Menu: cannot read {}: {error}",
                        launcher_path.display()
                    );
                    return None;
                }
            };
            let entry = parse_desktop_entry(&contents);
            if !desktop_is_visible(&entry) {
                return None;
            }
            let name = entry.name?;
            let generic_name = entry.generic_name.unwrap_or_default();
            let detail = entry
                .comment
                .filter(|comment| !comment.is_empty())
                .or_else(|| (!generic_name.is_empty()).then_some(generic_name))
                .unwrap_or_else(|| app_category(&entry.categories));
            let metadata = match fs::metadata(&launcher_path) {
                Ok(metadata) => metadata,
                Err(error) => {
                    eprintln!(
                        "Flowork Start Menu: cannot inspect {}: {error}",
                        launcher_path.display()
                    );
                    return None;
                }
            };
            let icon_path = resolve_icon(entry.icon.as_deref(), icons);
            if entry.icon.is_some() && icon_path.is_none() {
                eprintln!(
                    "Flowork Start Menu: icon '{}' not found for {}",
                    entry.icon.as_deref().unwrap_or_default(),
                    launcher_path.display()
                );
            }
            let icon = icon_path
                .as_deref()
                .and_then(|path| match Image::load_from_path(path) {
                    Ok(image) => Some(image),
                    Err(error) => {
                        eprintln!(
                            "Flowork Start Menu: cannot load app icon {}: {error}",
                            path.display()
                        );
                        None
                    }
                })
                .unwrap_or_default();

            Some(App {
                name,
                detail,
                category: app_category(&entry.categories),
                desktop_id: desktop_id.clone(),
                launcher_path,
                icon_path,
                icon,
                favorite: favorites.contains(&desktop_id.as_str()),
                modified: metadata.modified().ok(),
            })
        })
        .collect::<Vec<_>>();

    apps.sort_by(|left, right| {
        left.name
            .to_lowercase()
            .cmp(&right.name.to_lowercase())
            .then_with(|| left.desktop_id.cmp(&right.desktop_id))
    });
    apps
}

fn discover_apps(icons: &HashMap<String, PathBuf>) -> Vec<App> {
    discover_apps_from(&application_dirs(), icons)
}

fn app_matches(app: &App, selected_tab: &str, category: &str, query: &str) -> bool {
    let category_matches = match selected_tab {
        "All Applications" | "Recent" => true,
        "Pinned Apps" => app.favorite,
        "Categories" => category == "All" || app.category == category,
        "System Tools" => app.category == "System",
        _ => true,
    };
    let query_matches = query.is_empty()
        || app.name.to_lowercase().contains(query)
        || app.detail.to_lowercase().contains(query)
        || app.category.to_lowercase().contains(query);

    category_matches && query_matches
}

fn filter_apps(apps: &[App], selected_tab: &str, category: &str, query: &str) -> Vec<App> {
    let query = query.trim().to_lowercase();
    let mut matching = apps
        .iter()
        .filter(|app| app_matches(app, selected_tab, category, &query))
        .cloned()
        .collect::<Vec<_>>();
    if selected_tab == "Recent" {
        matching.sort_by(|left, right| {
            right
                .modified
                .cmp(&left.modified)
                .then_with(|| left.name.cmp(&right.name))
        });
    }
    matching
}

fn app_entry(app: &App) -> AppEntry {
    AppEntry {
        name: app.name.clone().into(),
        detail: app.detail.clone().into(),
        category: app.category.clone().into(),
        launcher_path: app.launcher_path.to_string_lossy().into_owned().into(),
        icon: app.icon.clone(),
    }
}

fn application_rows(apps: &[App], show_letter_headings: bool) -> (Vec<AppRow>, usize) {
    let count = apps.len();
    let mut rows = Vec::new();
    let mut groups: Vec<(String, Vec<&App>)> = Vec::new();
    if show_letter_headings {
        for app in apps {
            let heading = app
                .name
                .chars()
                .next()
                .map(|character| character.to_uppercase().collect::<String>())
                .unwrap_or_else(|| "#".to_owned());
            if let Some((last_heading, group)) = groups.last_mut() {
                if *last_heading == heading {
                    group.push(app);
                    continue;
                }
            }
            groups.push((heading, vec![app]));
        }
    } else {
        groups.push((String::new(), apps.iter().collect()));
    }

    for (heading, group) in groups {
        for (index, chunk) in group.chunks(2).enumerate() {
            let mut row = AppRow::default();
            row.heading = if index == 0 {
                heading.clone()
            } else {
                String::new()
            }
            .into();
            row.count = chunk.len() as i32;
            row.height = if row.heading.is_empty() { 50 } else { 68 };
            if let Some(app) = chunk.first() {
                row.first = app_entry(app);
            }
            if let Some(app) = chunk.get(1) {
                row.second = app_entry(app);
            }
            rows.push(row);
        }
    }
    (rows, count)
}

fn favorite_rows(apps: &[App]) -> Vec<AppRow> {
    let favorites = apps.iter().filter(|app| app.favorite).collect::<Vec<_>>();
    favorites
        .chunks(4)
        .map(|chunk| {
            let mut row = AppRow::default();
            row.count = chunk.len() as i32;
            row.height = 82;
            if let Some(app) = chunk.first() {
                row.first = app_entry(app);
            }
            if let Some(app) = chunk.get(1) {
                row.second = app_entry(app);
            }
            if let Some(app) = chunk.get(2) {
                row.third = app_entry(app);
            }
            if let Some(app) = chunk.get(3) {
                row.fourth = app_entry(app);
            }
            row
        })
        .collect()
}

fn recent_apps(apps: &[App]) -> Vec<AppEntry> {
    let mut recent = apps.iter().collect::<Vec<_>>();
    recent.sort_by(|left, right| {
        right
            .modified
            .cmp(&left.modified)
            .then_with(|| left.name.cmp(&right.name))
    });
    recent.into_iter().take(3).map(app_entry).collect()
}

fn update_app_models(ui: &MainWindow, apps: &[App]) {
    let selected_tab = ui.get_selected_tab();
    let category = ui.get_selected_category();
    let query = ui.get_search_query();
    let filtered = filter_apps(apps, &selected_tab, &category, &query);
    let (rows, count) = application_rows(&filtered, selected_tab != "Recent");
    let list_height = rows.iter().map(|row| row.height).sum();

    ui.set_app_rows(ModelRc::new(VecModel::from(rows)));
    ui.set_app_list_height(list_height);
    ui.set_apps_count(format!("{count} apps").into());
    let favorites = favorite_rows(apps);
    ui.set_favorite_count(
        favorites
            .iter()
            .map(|row| row.count as usize)
            .sum::<usize>() as i32,
    );
    ui.set_favorite_rows(ModelRc::new(VecModel::from(favorites)));
    ui.set_recent_apps(ModelRc::new(VecModel::from(recent_apps(apps))));
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let ui = MainWindow::new()?;
    let icons = build_icon_index();
    let apps = Rc::new(RefCell::new(discover_apps(&icons)));
    update_app_models(&ui, &apps.borrow());

    let weak_ui = ui.as_weak();
    let apps_for_search = Rc::clone(&apps);
    ui.on_search_changed(move |query| {
        if let Some(ui) = weak_ui.upgrade() {
            ui.set_search_query(query);
            update_app_models(&ui, &apps_for_search.borrow());
        }
    });

    let weak_ui = ui.as_weak();
    let apps_for_tab = Rc::clone(&apps);
    ui.on_tab_selected(move |tab| {
        if let Some(ui) = weak_ui.upgrade() {
            ui.set_selected_tab(tab);
            ui.set_selected_category("All".into());
            update_app_models(&ui, &apps_for_tab.borrow());
        }
    });

    let weak_ui = ui.as_weak();
    let apps_for_category = Rc::clone(&apps);
    ui.on_category_selected(move |category| {
        if let Some(ui) = weak_ui.upgrade() {
            ui.set_selected_category(category);
            update_app_models(&ui, &apps_for_category.borrow());
        }
    });

    let weak_ui = ui.as_weak();
    ui.on_launch_requested(move |launcher_path| {
        let desktop_file = PathBuf::from(launcher_path.as_str());
        if !desktop_file.is_file() {
            if let Some(ui) = weak_ui.upgrade() {
                ui.set_status_message("This app is no longer available".into());
            }
            return;
        }

        match Command::new("gio").arg("launch").arg(&desktop_file).spawn() {
            Ok(_) => {
                if let Some(ui) = weak_ui.upgrade() {
                    ui.set_status_message(format!("Opening {}", desktop_file.display()).into());
                }
            }
            Err(error) => {
                if let Some(ui) = weak_ui.upgrade() {
                    ui.set_status_message(format!("Could not start app: {error}").into());
                }
                eprintln!(
                    "Flowork Start Menu: failed to launch {}: {error}",
                    desktop_file.display()
                );
            }
        }
    });

    let weak_ui = ui.as_weak();
    let launchers = launcher_metadata(&application_dirs());
    let mut previous_signature = launcher_signature(&launchers);
    let apps_for_refresh = Rc::clone(&apps);
    let timer = Timer::default();
    timer.start(TimerMode::Repeated, Duration::from_secs(2), move || {
        let Some(ui) = weak_ui.upgrade() else {
            return;
        };

        let directories = application_dirs();
        let launchers = launcher_metadata(&directories);
        let signature = launcher_signature(&launchers);
        if signature != previous_signature {
            previous_signature = signature;
            let icons = build_icon_index();
            *apps_for_refresh.borrow_mut() = discover_apps_from(&directories, &icons);
            update_app_models(&ui, &apps_for_refresh.borrow());
            ui.set_status_message("App list refreshed".into());
        }
    });

    ui.run()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn test_app(name: &str, category: &str, favorite: bool) -> App {
        App {
            name: name.to_owned(),
            detail: format!("{name} application"),
            category: category.to_owned(),
            desktop_id: format!("{name}.desktop"),
            launcher_path: PathBuf::from(format!("/{name}.desktop")),
            icon_path: None,
            icon: Image::default(),
            favorite,
            modified: None,
        }
    }

    fn temporary_directory() -> PathBuf {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock is after Unix epoch")
            .as_nanos();
        let directory = std::env::temp_dir().join(format!(
            "flowork-start-menu-test-{}-{unique}",
            std::process::id()
        ));
        fs::create_dir_all(&directory).expect("temporary directory is created");
        directory
    }

    #[test]
    fn category_and_search_are_applied_together() {
        let apps = vec![
            test_app("9Router", "Internet", true),
            test_app("Audacity", "Media", false),
        ];
        let filtered = filter_apps(&apps, "Categories", "Internet", "router");

        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].name, "9Router");
    }

    #[test]
    fn favorites_and_search_match_installed_apps() {
        let mut audio_app = test_app("Audacity", "Media", false);
        audio_app.detail = "Audio and music".to_owned();
        let apps = vec![test_app("Chrome", "Internet", true), audio_app];

        assert_eq!(filter_apps(&apps, "Pinned Apps", "All", "").len(), 1);
        assert_eq!(
            filter_apps(&apps, "All Applications", "All", "AUDIO").len(),
            1
        );
    }

    #[test]
    fn launcher_scan_updates_when_apps_are_added_and_removed() {
        let directory = temporary_directory();
        let launcher = directory.join("demo.desktop");
        let icons = HashMap::new();
        let contents = "[Desktop Entry]\nType=Application\nName=Demo App\nExec=/usr/bin/true\nIcon=demo-icon\nCategories=Network;\n";

        assert!(discover_apps_from(std::slice::from_ref(&directory), &icons).is_empty());
        let empty_signature =
            launcher_signature(&launcher_metadata(std::slice::from_ref(&directory)));
        fs::write(&launcher, contents).expect("launcher is written");
        let added = discover_apps_from(std::slice::from_ref(&directory), &icons);
        let added_signature =
            launcher_signature(&launcher_metadata(std::slice::from_ref(&directory)));
        assert_ne!(empty_signature, added_signature);
        assert_eq!(added.len(), 1);
        assert_eq!(added[0].name, "Demo App");
        assert_eq!(added[0].category, "Internet");
        assert_eq!(added[0].icon_path, None);

        fs::remove_file(&launcher).expect("launcher is removed");
        assert!(discover_apps_from(std::slice::from_ref(&directory), &icons).is_empty());
        assert_ne!(
            added_signature,
            launcher_signature(&launcher_metadata(std::slice::from_ref(&directory)))
        );
        fs::remove_dir_all(directory).expect("temporary directory is removed");
    }

    #[test]
    fn hidden_user_launcher_masks_system_launcher_with_same_id() {
        let directory = temporary_directory();
        let user_apps = directory.join("user");
        let system_apps = directory.join("system");
        fs::create_dir_all(&user_apps).expect("user app directory is created");
        fs::create_dir_all(&system_apps).expect("system app directory is created");
        fs::write(
            user_apps.join("demo.desktop"),
            "[Desktop Entry]\nType=Application\nName=Demo App\nHidden=true\n",
        )
        .expect("user mask is written");
        fs::write(
            system_apps.join("demo.desktop"),
            "[Desktop Entry]\nType=Application\nName=Demo App\nExec=/usr/bin/true\n",
        )
        .expect("system launcher is written");

        assert!(discover_apps_from(&[user_apps, system_apps], &HashMap::new()).is_empty());
        fs::remove_dir_all(directory).expect("temporary directory is removed");
    }

    #[test]
    fn icon_names_keep_dots_unless_they_have_a_known_file_extension() {
        let icon = PathBuf::from("/icons/vendor-app.svg");
        let icons = HashMap::from([
            (
                "org.flowork.ArchiveViewer".to_owned(),
                PathBuf::from("/icons/archive-viewer.svg"),
            ),
            ("vendor-app".to_owned(), icon.clone()),
        ]);

        assert_eq!(
            resolve_icon(Some("org.flowork.ArchiveViewer"), &icons),
            Some(PathBuf::from("/icons/archive-viewer.svg"))
        );
        assert_eq!(resolve_icon(Some("vendor-app.svg"), &icons), Some(icon));
    }

    #[test]
    fn icon_theme_comes_from_flowork_theme_state() {
        assert_eq!(
            icon_theme_from_config(r#"{"icon_theme":"Flowork-Quantum-Glass"}"#),
            Some("Flowork-Quantum-Glass".to_owned())
        );
        assert_eq!(
            icon_theme_from_config(r#"{"gtk_icon_theme":"legacy"}"#),
            None
        );
        assert_eq!(icon_theme_from_config("{invalid json"), None);
    }

    #[test]
    fn recent_tab_sorts_apps_by_launcher_update_time() {
        let mut older = test_app("Older", "Other", false);
        older.modified = Some(SystemTime::UNIX_EPOCH + Duration::from_secs(10));
        let mut newer = test_app("Newer", "Other", false);
        newer.modified = Some(SystemTime::UNIX_EPOCH + Duration::from_secs(20));

        let apps = filter_apps(&[older, newer], "Recent", "All", "");
        assert_eq!(apps[0].name, "Newer");
    }

    #[test]
    fn dbus_activatable_apps_do_not_require_exec() {
        let entry = parse_desktop_entry(
            "[Desktop Entry]\nType=Application\nName=DBus App\nDBusActivatable=true\n",
        );
        assert!(desktop_is_visible(&entry));
    }
}
