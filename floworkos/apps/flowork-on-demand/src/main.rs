use slint::{CloseRequestResponse, ComponentHandle, Timer, TimerMode};
use std::env;
use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::thread;
use std::time::Duration;

mod on_demand_ui {
    include!(concat!(env!("OUT_DIR"), "/main.rs"));
}

use on_demand_ui::ProvisionerWindow;

const HYDRATE_BIN: &str = "/opt/floworkos/bin/flowork-hydrate";
const UPDATE_BIN: &str = "/opt/floworkos/bin/flowork-update";

enum ProvisionEvent {
    Status(String),
    Complete(Result<(), String>),
}

fn subsystem_for_slug(slug: &str) -> Option<&'static str> {
    match slug {
        "flstudio" | "wine" | "wine-staging" => Some("wine"),
        "android" | "android-sdk" | "apk" | "playstore" => Some("android"),
        _ => None,
    }
}

fn command_for_slug(slug: &str) -> (&'static str, Vec<String>) {
    if let Some(subsystem) = subsystem_for_slug(slug) {
        (HYDRATE_BIN, vec!["--app".to_owned(), subsystem.to_owned()])
    } else {
        (UPDATE_BIN, vec!["--app".to_owned(), slug.to_owned()])
    }
}

fn launch_provisioner(slug: &str) -> Result<std::process::Child, String> {
    let (program, args) = command_for_slug(slug);
    Command::new(program)
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .map_err(|error| format!("could not start {program}: {error}"))
}

fn run_cli(slug: &str, title: &str) -> Result<(), String> {
    println!("\n[FLOWORK ON-DEMAND] Initializing {title} ({slug})...");
    let (program, args) = command_for_slug(slug);
    let status = Command::new(program)
        .args(args)
        .status()
        .map_err(|error| format!("could not start {program}: {error}"))?;
    if status.success() {
        println!("{title} provisioned successfully.");
        Ok(())
    } else {
        Err(format!(
            "provisioning {title} failed with {}",
            status
                .code()
                .map(|code| code.to_string())
                .unwrap_or_else(|| "signal termination".to_owned())
        ))
    }
}

fn send_status(sender: &Sender<ProvisionEvent>, line: &str) {
    let text = line.trim();
    if !text.is_empty() {
        let _ = sender.send(ProvisionEvent::Status(text.chars().take(90).collect()));
    }
}

fn provision_in_background(slug: String, sender: Sender<ProvisionEvent>) {
    let result = (|| {
        let mut child = launch_provisioner(&slug)?;
        let Some(stdout) = child.stdout.take() else {
            let _ = child.kill();
            let _ = child.wait();
            return Err("provisioner output pipe is unavailable".to_owned());
        };
        let mut output_error = None;
        for line in BufReader::new(stdout).lines() {
            match line {
                Ok(line) => send_status(&sender, &line),
                Err(error) => {
                    output_error = Some(format!("could not read provisioner output: {error}"));
                    break;
                }
            }
        }
        if let Some(error) = output_error {
            let _ = child.kill();
            let _ = child.wait();
            return Err(error);
        }
        let status = child
            .wait()
            .map_err(|error| format!("could not wait for provisioner: {error}"))?;
        if status.success() {
            Ok(())
        } else {
            Err(format!(
                "download failed with {}",
                status
                    .code()
                    .map(|code| code.to_string())
                    .unwrap_or_else(|| "signal termination".to_owned())
            ))
        }
    })();
    let _ = sender.send(ProvisionEvent::Complete(result));
}

fn update_window(
    ui: &ProvisionerWindow,
    receiver: &Receiver<ProvisionEvent>,
    timer: &Timer,
) -> bool {
    loop {
        match receiver.try_recv() {
            Ok(ProvisionEvent::Status(message)) => ui.set_status_message(message.into()),
            Ok(ProvisionEvent::Complete(Ok(()))) => {
                ui.set_progress(100);
                ui.set_status_message("Package ready.".into());
                ui.set_finished(true);
                timer.stop();
                return true;
            }
            Ok(ProvisionEvent::Complete(Err(error))) => {
                ui.set_status_message(error.into());
                ui.set_failed(true);
                ui.set_finished(true);
                timer.stop();
                return true;
            }
            Err(TryRecvError::Empty) => return false,
            Err(TryRecvError::Disconnected) => {
                ui.set_status_message("Provisioning worker stopped unexpectedly.".into());
                ui.set_failed(true);
                ui.set_finished(true);
                timer.stop();
                return true;
            }
        }
    }
}

fn run_gui(slug: &str, title: &str) -> Result<(), String> {
    let ui =
        ProvisionerWindow::new().map_err(|error| format!("create provisioner window: {error}"))?;
    ui.set_application_title(title.into());
    ui.set_status_message("Starting secure package provisioning...".into());

    let (sender, receiver) = mpsc::channel();
    let slug = slug.to_owned();
    thread::Builder::new()
        .name("flowork-provisioner".to_owned())
        .spawn(move || provision_in_background(slug, sender))
        .map_err(|error| format!("could not start provisioning worker: {error}"))?;

    let weak_ui = ui.as_weak();
    let timer = std::rc::Rc::new(Timer::default());
    let timer_for_callback = std::rc::Rc::clone(&timer);
    timer.start(TimerMode::Repeated, Duration::from_millis(100), move || {
        let Some(ui) = weak_ui.upgrade() else {
            timer_for_callback.stop();
            return;
        };
        if !ui.get_finished() {
            let next_progress = ui.get_progress() + 2;
            ui.set_progress(if next_progress >= 90 {
                10
            } else {
                next_progress
            });
        }
        update_window(&ui, &receiver, &timer_for_callback);
    });

    let weak_ui = ui.as_weak();
    ui.on_close_requested(move || {
        if let Some(ui) = weak_ui.upgrade() {
            if let Err(error) = ui.window().hide() {
                eprintln!("Flowork On-Demand: could not close: {error}");
            }
        }
    });
    let weak_ui = ui.as_weak();
    ui.window().on_close_requested(move || {
        if weak_ui.upgrade().is_some_and(|ui| !ui.get_finished()) {
            CloseRequestResponse::KeepWindowShown
        } else {
            CloseRequestResponse::HideWindow
        }
    });

    ui.run()
        .map_err(|error| format!("run provisioner window: {error}"))
}

fn run() -> Result<(), String> {
    let mut args = env::args().skip(1);
    let Some(slug) = args.next() else {
        return Err(
            "Usage: flowork-on-demand <app_slug> [App Title] [Icon Path] [--cli]".to_owned(),
        );
    };
    if slug == "--help" || slug == "-h" {
        println!(
            "Flowork OS On-Demand Provisioner\n\
             Usage: flowork-on-demand <app_slug> [App Title] [Icon Path] [--cli]\n\
             --cli  Run provisioning without a graphical window"
        );
        return Ok(());
    }
    let mut title = None;
    let mut cli_only = false;
    for arg in args {
        if arg == "--cli" {
            cli_only = true;
        } else if title.is_none() {
            title = Some(arg);
        }
    }
    let title = title.unwrap_or_else(|| {
        slug.replace('-', " ")
            .split_whitespace()
            .map(|word| {
                let mut chars = word.chars();
                chars
                    .next()
                    .map(|first| first.to_uppercase().collect::<String>() + chars.as_str())
                    .unwrap_or_default()
            })
            .collect::<Vec<_>>()
            .join(" ")
    });

    let graphical_session =
        env::var_os("DISPLAY").is_some() || env::var_os("WAYLAND_DISPLAY").is_some();
    if cli_only || !graphical_session {
        run_cli(&slug, &title)
    } else {
        run_gui(&slug, &title)
    }
}

fn main() {
    if let Err(error) = run() {
        eprintln!("flowork-on-demand: {error}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::{command_for_slug, subsystem_for_slug, HYDRATE_BIN, UPDATE_BIN};

    #[test]
    fn maps_subsystem_aliases_to_hydrator() {
        for slug in ["wine", "wine-staging", "flstudio"] {
            assert_eq!(subsystem_for_slug(slug), Some("wine"));
            assert_eq!(command_for_slug(slug).0, HYDRATE_BIN);
        }
        for slug in ["android", "android-sdk", "apk", "playstore"] {
            assert_eq!(subsystem_for_slug(slug), Some("android"));
            assert_eq!(command_for_slug(slug).0, HYDRATE_BIN);
        }
    }

    #[test]
    fn normal_apps_use_delta_updater() {
        assert_eq!(subsystem_for_slug("blender"), None);
        assert_eq!(
            command_for_slug("blender"),
            (UPDATE_BIN, vec!["--app".to_owned(), "blender".to_owned()])
        );
    }
}
