use serde_json::{json, Value};
use slint::{CloseRequestResponse, ComponentHandle};
use std::cell::Cell;
use std::env;
use std::fs;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{SystemTime, UNIX_EPOCH};

mod user_profile_ui {
    include!(concat!(env!("OUT_DIR"), "/main.rs"));
}

use user_profile_ui::UserProfileWindow;

const CANONICAL_PROFILE_PATH: &str = "/opt/floworkos/config/user_profile.json";

fn user_profile_path() -> Result<PathBuf, String> {
    let home = env::var_os("HOME").ok_or_else(|| "HOME is not set".to_owned())?;
    Ok(PathBuf::from(home)
        .join(".config")
        .join("floworkos")
        .join("user_profile.json"))
}

fn profile_paths() -> Result<[PathBuf; 2], String> {
    Ok([PathBuf::from(CANONICAL_PROFILE_PATH), user_profile_path()?])
}

fn load_profile() -> Result<Value, String> {
    let mut parse_error = None;
    for path in profile_paths()? {
        match fs::read_to_string(&path) {
            Ok(contents) => match serde_json::from_str::<Value>(&contents) {
                Ok(Value::Object(_)) => {
                    return serde_json::from_str(&contents)
                        .map_err(|error| format!("{}: {error}", path.display()));
                }
                Ok(_) => parse_error = Some(format!("{} is not a JSON object", path.display())),
                Err(error) => parse_error = Some(format!("{}: {error}", path.display())),
            },
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(format!("{}: {error}", path.display())),
        }
    }

    match parse_error {
        Some(error) => Err(error),
        None => Ok(json!({})),
    }
}

fn is_valid_dob(value: &str) -> bool {
    let mut parts = value.trim().split('-');
    let (Some(day), Some(month), Some(year), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return false;
    };

    if day.len() != 2 || month.len() != 2 || year.len() != 4 {
        return false;
    }

    let (Ok(day), Ok(month), Ok(year)) = (
        day.parse::<u32>(),
        month.parse::<u32>(),
        year.parse::<u32>(),
    ) else {
        return false;
    };
    if year == 0 || !(1..=12).contains(&month) {
        return false;
    }

    let leap_year = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days_in_month = match month {
        2 if leap_year => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    (1..=days_in_month).contains(&day)
}

fn is_profile_complete(profile: &Value) -> bool {
    profile["full_name"]
        .as_str()
        .is_some_and(|name| name.trim().chars().count() >= 2)
        && profile["birth_date"].as_str().is_some_and(is_valid_dob)
}

fn iso_timestamp() -> String {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let days = (seconds / 86_400) as i64;
    let day_seconds = seconds % 86_400;

    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let day_of_era = z - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let mut year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_prime + 2) / 5 + 1;
    let month = month_prime + if month_prime < 10 { 3 } else { -9 };
    year += i64::from(month <= 2);

    let hour = day_seconds / 3_600;
    let minute = day_seconds % 3_600 / 60;
    let second = day_seconds % 60;
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}+00:00")
}

fn save_profile(full_name: &str, birth_date: &str) -> Result<Value, String> {
    let profile = json!({
        "full_name": full_name.trim(),
        "birth_date": birth_date.trim(),
        "updated_at": iso_timestamp(),
    });
    let contents = serde_json::to_string_pretty(&profile)
        .map_err(|error| format!("serialize profile: {error}"))?;

    let user_path = user_profile_path()?;
    write_profile_file(&user_path, &contents)?;

    let canonical_path = PathBuf::from(CANONICAL_PROFILE_PATH);
    if let Err(error) = write_profile_file(&canonical_path, &contents) {
        eprintln!("Could not update shared profile cache: {error}");
    }
    Ok(profile)
}

fn write_profile_file(path: &PathBuf, contents: &str) -> Result<(), String> {
    let parent = path
        .parent()
        .ok_or_else(|| format!("{} has no parent directory", path.display()))?;
    fs::create_dir_all(parent).map_err(|error| format!("create {}: {error}", parent.display()))?;
    fs::write(path, contents).map_err(|error| format!("write {}: {error}", path.display()))
}

fn run_ui(mandatory: bool, profile: &Value) -> Result<(), String> {
    let ui = UserProfileWindow::new().map_err(|error| format!("create profile window: {error}"))?;
    ui.set_mandatory(mandatory);
    ui.set_full_name(
        profile["full_name"]
            .as_str()
            .unwrap_or_default()
            .to_owned()
            .into(),
    );
    ui.set_birth_date(
        profile["birth_date"]
            .as_str()
            .unwrap_or_default()
            .to_owned()
            .into(),
    );

    let saved = Rc::new(Cell::new(false));
    let weak_ui = ui.as_weak();
    let saved_on_submit = Rc::clone(&saved);
    ui.on_save_requested(move || {
        let Some(ui) = weak_ui.upgrade() else {
            return;
        };
        let full_name = ui.get_full_name().to_string();
        let birth_date = ui.get_birth_date().to_string();

        if full_name.trim().chars().count() < 2 {
            ui.set_error_message("Nama lengkap minimal 2 karakter.".into());
            return;
        }
        if !is_valid_dob(&birth_date) {
            ui.set_error_message(
                "Format tanggal lahir harus DD-MM-YYYY (contoh: 17-08-1995).".into(),
            );
            return;
        }
        match save_profile(&full_name, &birth_date) {
            Ok(_) => {
                saved_on_submit.set(true);
                if let Err(error) = ui.window().hide() {
                    eprintln!("Could not close profile window: {error}");
                }
            }
            Err(error) => {
                ui.set_error_message(format!("Gagal menyimpan identitas: {error}").into())
            }
        }
    });

    let saved_on_close = Rc::clone(&saved);
    ui.window().on_close_requested(move || {
        if mandatory && !saved_on_close.get() {
            CloseRequestResponse::KeepWindowShown
        } else {
            CloseRequestResponse::HideWindow
        }
    });

    ui.run()
        .map_err(|error| format!("run profile window: {error}"))
}

fn run() -> Result<(), String> {
    let mut check_autostart = false;
    let mut print_json = false;
    let mut set_name = None;
    let mut set_dob = None;
    let mut args = env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--check-autostart" => check_autostart = true,
            "--json" => print_json = true,
            "--set-name" => {
                set_name = Some(
                    args.next()
                        .ok_or_else(|| "--set-name requires a value".to_owned())?,
                );
            }
            "--set-dob" => {
                set_dob = Some(
                    args.next()
                        .ok_or_else(|| "--set-dob requires a value".to_owned())?,
                );
            }
            "--help" | "-h" => {
                println!(
                    "Flowork OS user identity gate\n\
                     Usage: flowork-user-profile [--check-autostart] [--json]\n\
                            [--set-name NAME --set-dob DD-MM-YYYY]"
                );
                return Ok(());
            }
            unknown => return Err(format!("unknown argument: {unknown}")),
        }
    }

    if let (Some(full_name), Some(birth_date)) = (set_name, set_dob) {
        if full_name.trim().chars().count() < 2 {
            return Err("Full name must contain at least 2 characters.".to_owned());
        }
        if !is_valid_dob(&birth_date) {
            return Err("Invalid DOB format. Use DD-MM-YYYY.".to_owned());
        }
        let profile = save_profile(&full_name, &birth_date)?;
        println!(
            "{}",
            serde_json::to_string(&profile).map_err(|error| error.to_string())?
        );
        return Ok(());
    }

    let profile = load_profile()?;
    if print_json {
        println!(
            "{}",
            json!({"complete": is_profile_complete(&profile), "profile": profile})
        );
        return Ok(());
    }
    if check_autostart && is_profile_complete(&profile) {
        return Ok(());
    }

    run_ui(check_autostart, &profile)
}

fn main() {
    if let Err(error) = run() {
        eprintln!("flowork-user-profile: {error}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::{is_profile_complete, is_valid_dob};
    use serde_json::json;

    #[test]
    fn validates_real_calendar_dates() {
        assert!(is_valid_dob("17-08-1995"));
        assert!(is_valid_dob("29-02-2024"));
        assert!(!is_valid_dob("29-02-2023"));
        assert!(!is_valid_dob("31-04-2024"));
        assert!(!is_valid_dob("1-01-2024"));
        assert!(!is_valid_dob("01/01/2024"));
    }

    #[test]
    fn profile_requires_name_and_valid_date() {
        assert!(is_profile_complete(&json!({
            "full_name": "Budi Santoso",
            "birth_date": "17-08-1995"
        })));
        assert!(!is_profile_complete(&json!({
            "full_name": "A",
            "birth_date": "17-08-1995"
        })));
        assert!(!is_profile_complete(&json!({
            "full_name": "Budi Santoso",
            "birth_date": "31-02-1995"
        })));
    }
}
