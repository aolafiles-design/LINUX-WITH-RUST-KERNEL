use serde::Serialize;
use slint::{ComponentHandle, ModelRc, VecModel};
use std::env;
use std::fs;
use std::path::Path;
use std::process::{Command, Stdio};
use std::rc::Rc;

mod palette_ui {
    include!(concat!(env!("OUT_DIR"), "/main.rs"));
}

use palette_ui::{PaletteEntry as UiEntry, PaletteWindow};

const APPS_DIR: &str = "/opt/floworkos/apps";
const SKILLS_DIR: &str = "/opt/floworkos/skills";

#[derive(Clone, Debug, Serialize)]
struct PaletteItem {
    kind: String,
    name: String,
    desc: String,
    exec: String,
    #[serde(skip_serializing)]
    target: String,
}

fn action(name: &str, desc: &str, command: &str) -> PaletteItem {
    PaletteItem {
        kind: "ACTION".to_owned(),
        name: name.to_owned(),
        desc: desc.to_owned(),
        exec: format!("x-terminal-emulator -e bash -c '{command}; read -p \"Press Enter...\"'"),
        target: command.to_owned(),
    }
}

fn desktop_fields(contents: &str) -> (Option<String>, Option<String>, Option<String>) {
    let mut in_entry = false;
    let mut name = None;
    let mut description = None;
    let mut exec = None;
    for line in contents.lines().map(str::trim) {
        if line.starts_with('#') || line.is_empty() {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            in_entry = line == "[Desktop Entry]";
            continue;
        }
        if !in_entry {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        match key.trim() {
            "Name" if name.is_none() => name = Some(value.trim().to_owned()),
            "Comment" | "GenericName" if description.is_none() => {
                description = Some(value.trim().to_owned())
            }
            "Exec" if exec.is_none() => exec = Some(value.trim().to_owned()),
            _ => {}
        }
    }
    (name, description, exec)
}

fn desktop_exec_for_list(exec: &str) -> String {
    let mut result = String::new();
    let mut chars = exec.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '%'
            && chars
                .peek()
                .is_some_and(|code| "fFuUdDnNickvm".contains(*code))
        {
            chars.next();
        } else {
            result.push(ch);
        }
    }
    result.trim().to_owned()
}

fn load_palette_items() -> Vec<PaletteItem> {
    let mut items = vec![
        action(
            "Manifest Audit (flowork-manifest-check)",
            "Validate apps, symlinks, skills, and ISO builder rules",
            "flowork-manifest-check",
        ),
        action(
            "Somatic Guard Status (flowork-somatic-guard)",
            "Inspect Kernel PSI pressure and memory health",
            "flowork-somatic-guard",
        ),
        action(
            "GitHub Sync (flowork-upload)",
            "Push Flowork OS changes to GitHub repository",
            "flowork-upload",
        ),
    ];

    let apps_dir = Path::new(APPS_DIR);
    if let Ok(entries) = fs::read_dir(apps_dir) {
        let mut files = entries
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| {
                path.extension()
                    .is_some_and(|extension| extension == "desktop")
            })
            .collect::<Vec<_>>();
        files.sort();
        for path in files {
            let Ok(contents) = fs::read_to_string(&path) else {
                continue;
            };
            let (Some(name), description, Some(exec)) = desktop_fields(&contents) else {
                continue;
            };
            let description = description.unwrap_or_else(|| {
                path.file_stem()
                    .and_then(|stem| stem.to_str())
                    .unwrap_or_default()
                    .to_owned()
            });
            items.push(PaletteItem {
                kind: "APP".to_owned(),
                name,
                desc: description,
                exec: desktop_exec_for_list(&exec),
                target: path.to_string_lossy().into_owned(),
            });
        }
    }

    let skills_dir = Path::new(SKILLS_DIR);
    if let Ok(entries) = fs::read_dir(skills_dir) {
        let mut directories = entries
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| path.is_dir() && path.join("SKILL.md").is_file())
            .collect::<Vec<_>>();
        directories.sort();
        for path in directories {
            let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
                continue;
            };
            items.push(PaletteItem {
                kind: "SKILL".to_owned(),
                name: name.to_owned(),
                desc: format!("Sovereign Skill: {name}"),
                exec: format!("xdg-open {}/SKILL.md", path.display()),
                target: path.join("SKILL.md").to_string_lossy().into_owned(),
            });
        }
    }
    items
}

fn matches_query(item: &PaletteItem, query: &str) -> bool {
    let query = query.trim().to_lowercase();
    query.is_empty()
        || item.name.to_lowercase().contains(&query)
        || item.desc.to_lowercase().contains(&query)
        || item.kind.to_lowercase().contains(&query)
}

fn filter_items(items: &[PaletteItem], query: &str) -> Vec<PaletteItem> {
    items
        .iter()
        .filter(|item| matches_query(item, query))
        .take(40)
        .cloned()
        .collect()
}

fn ui_entries(items: &[PaletteItem]) -> ModelRc<UiEntry> {
    ModelRc::new(VecModel::from(
        items
            .iter()
            .map(|item| UiEntry {
                kind: item.kind.clone().into(),
                name: item.name.clone().into(),
                description: item.desc.chars().take(100).collect::<String>().into(),
            })
            .collect::<Vec<_>>(),
    ))
}

fn launch(item: &PaletteItem) -> Result<(), String> {
    let mut command = match item.kind.as_str() {
        "APP" => {
            let mut command = Command::new("gio");
            command.arg("launch").arg(&item.target);
            command
        }
        "SKILL" => {
            let mut command = Command::new("xdg-open");
            command.arg(&item.target);
            command
        }
        "ACTION" => {
            let mut command = Command::new("x-terminal-emulator");
            command
                .arg("-e")
                .arg("bash")
                .arg("-c")
                .arg(format!("{}; read -p 'Press Enter...'", item.target));
            command
        }
        _ => return Err(format!("unsupported palette item kind: {}", item.kind)),
    };
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|error| format!("could not launch {}: {error}", item.name))
}

fn run_ui(items: Vec<PaletteItem>) -> Result<(), String> {
    let ui = PaletteWindow::new().map_err(|error| format!("create palette window: {error}"))?;
    let filtered = Rc::new(std::cell::RefCell::new(filter_items(&items, "")));
    ui.set_entries(ui_entries(&filtered.borrow()));

    let weak_ui = ui.as_weak();
    let source_items = items.clone();
    let filtered_for_query = Rc::clone(&filtered);
    ui.on_query_changed(move |query| {
        let next = filter_items(&source_items, query.as_str());
        *filtered_for_query.borrow_mut() = next;
        if let Some(ui) = weak_ui.upgrade() {
            ui.set_selected_index(0);
            ui.set_entries(ui_entries(&filtered_for_query.borrow()));
            let count = filtered_for_query.borrow().len();
            ui.set_status_message(
                format!("{count} matching items · ↑ ↓ navigate · Enter open · Esc close").into(),
            );
        }
    });

    let weak_ui = ui.as_weak();
    let filtered_for_selection = Rc::clone(&filtered);
    ui.on_selection_changed(move |delta| {
        let mut index = weak_ui
            .upgrade()
            .map(|ui| ui.get_selected_index() as isize)
            .unwrap_or_default();
        let count = filtered_for_selection.borrow().len() as isize;
        if count == 0 {
            return;
        }
        index = (index + delta as isize).rem_euclid(count);
        if let Some(ui) = weak_ui.upgrade() {
            ui.set_selected_index(index as i32);
        }
    });

    let weak_ui = ui.as_weak();
    let filtered_for_launch = Rc::clone(&filtered);
    ui.on_activate_requested(move || {
        let Some(ui) = weak_ui.upgrade() else {
            return;
        };
        let selected = ui.get_selected_index().max(0) as usize;
        let selected_item = filtered_for_launch.borrow().get(selected).cloned();
        if let Some(item) = selected_item {
            match launch(&item) {
                Ok(()) => {
                    if let Err(error) = ui.window().hide() {
                        eprintln!("Flowork Palette: could not close after launch: {error}");
                    }
                }
                Err(error) => {
                    eprintln!("Flowork Palette: {error}");
                    ui.set_status_message(error.into());
                }
            }
        }
    });

    let weak_ui = ui.as_weak();
    ui.on_dismiss_requested(move || {
        if let Some(ui) = weak_ui.upgrade() {
            if let Err(error) = ui.window().hide() {
                eprintln!("Flowork Palette: could not close: {error}");
            }
        }
    });

    ui.invoke_focus_search();
    ui.run().map_err(|error| format!("run palette: {error}"))
}

fn run() -> Result<(), String> {
    let mut list_only = false;
    for arg in env::args().skip(1) {
        match arg.as_str() {
            "--list" => list_only = true,
            "--help" | "-h" => {
                println!(
                    "Flowork OS Unified Sovereign Command Palette\n\
                     Usage: flowork-palette [--list]\n\
                     --list  Print indexed items as JSON without opening the window"
                );
                return Ok(());
            }
            unknown => return Err(format!("unknown argument: {unknown}")),
        }
    }
    let items = load_palette_items();
    if list_only {
        let sample = items.iter().take(5).collect::<Vec<_>>();
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "count": items.len(),
                "sample": sample,
            }))
            .map_err(|error| format!("serialize palette items: {error}"))?
        );
        return Ok(());
    }
    run_ui(items)
}

fn main() {
    if let Err(error) = run() {
        eprintln!("flowork-palette: {error}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::{desktop_exec_for_list, desktop_fields, filter_items, matches_query, PaletteItem};

    fn item(kind: &str, name: &str, desc: &str) -> PaletteItem {
        PaletteItem {
            kind: kind.to_owned(),
            name: name.to_owned(),
            desc: desc.to_owned(),
            exec: String::new(),
            target: String::new(),
        }
    }

    #[test]
    fn parses_only_desktop_entry_group() {
        let (name, description, exec) = desktop_fields(
            "[Desktop Action New]\nName=Wrong\nExec=wrong\n[Desktop Entry]\nName=Right\nComment=Tool\nExec=run %f\n",
        );
        assert_eq!(name.as_deref(), Some("Right"));
        assert_eq!(description.as_deref(), Some("Tool"));
        assert_eq!(exec.as_deref(), Some("run %f"));
    }

    #[test]
    fn removes_supported_desktop_field_codes() {
        assert_eq!(desktop_exec_for_list("open %f --name %c"), "open  --name");
    }

    #[test]
    fn search_matches_name_description_and_kind() {
        let items = vec![
            item("APP", "Terminal", "Shell window"),
            item("SKILL", "Rust Guide", "Reference"),
        ];
        assert!(matches_query(&items[0], "shell"));
        assert!(matches_query(&items[1], "skill"));
        assert_eq!(filter_items(&items, "rust").len(), 1);
        assert!(filter_items(&items, "missing").is_empty());
    }
}
