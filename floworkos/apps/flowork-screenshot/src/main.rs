use image::{imageops, DynamicImage, GenericImageView, RgbaImage};
use slint::{ComponentHandle, Image};
use std::env;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

mod screenshot_ui {
    include!(concat!(env!("OUT_DIR"), "/main.rs"));
}

use screenshot_ui::{PreviewWindow, SelectionWindow};

const SCREENSHOT_DIR: &str = "Pictures/Screenshots";
const TELEMETRY_DIR: &str = "/opt/floworkos/screenshots";
const SHUTTER_SOUND: &str = "/usr/share/sounds/freedesktop/stereo/camera-shutter.oga";

#[derive(Debug, Default, PartialEq, Eq)]
struct Options {
    output: Option<PathBuf>,
    area: bool,
    window: bool,
    fullscreen: bool,
    test_popup: Option<PathBuf>,
}

enum ParseResult {
    Help,
    Run(Options),
}

struct TemporaryCapture(PathBuf);

impl Drop for TemporaryCapture {
    fn drop(&mut self) {
        if let Err(error) = fs::remove_file(&self.0) {
            if error.kind() != std::io::ErrorKind::NotFound {
                eprintln!(
                    "flowork-screenshot: cannot remove temporary capture {}: {error}",
                    self.0.display()
                );
            }
        }
    }
}

fn parse_args(args: &[String]) -> Result<ParseResult, String> {
    let mut options = Options::default();
    let mut positional = None;
    let mut index = 0;
    while index < args.len() {
        let value = &args[index];
        match value.as_str() {
            "--help" | "-h" => return Ok(ParseResult::Help),
            "--area" | "-a" | "-s" | "--snippet" => options.area = true,
            "--window" | "-w" => options.window = true,
            "--fullscreen" | "--full" | "-m" => options.fullscreen = true,
            "--file" | "-f" => {
                index += 1;
                let path = args
                    .get(index)
                    .ok_or_else(|| format!("{value} requires an output path"))?;
                options.output = Some(PathBuf::from(path));
            }
            "--test-popup" => {
                index += 1;
                let path = args
                    .get(index)
                    .ok_or_else(|| "--test-popup requires an image path".to_owned())?;
                options.test_popup = Some(PathBuf::from(path));
            }
            option if option.starts_with('-') => {
                return Err(format!("unknown option: {option}"));
            }
            path if positional.is_none() => positional = Some(PathBuf::from(path)),
            path => return Err(format!("unexpected argument: {path}")),
        }
        index += 1;
    }

    if options.output.is_none() {
        options.output = positional;
    } else if positional.is_some() {
        return Err("specify an output path either positionally or with --file, not both".into());
    }
    Ok(ParseResult::Run(options))
}

fn uses_area_mode(options: &Options) -> bool {
    options.area || (!options.fullscreen && !options.window && options.output.is_none())
}

fn user_home() -> Result<PathBuf, String> {
    env::var_os("HOME")
        .map(PathBuf::from)
        .ok_or_else(|| "HOME is not set".to_owned())
}

fn default_output_path() -> Result<PathBuf, String> {
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| format!("system clock is before UNIX epoch: {error}"))?
        .as_secs();
    Ok(user_home()?
        .join(SCREENSHOT_DIR)
        .join(format!("Screenshot_{timestamp}.png")))
}

fn temporary_capture_path() -> PathBuf {
    env::temp_dir().join(format!("flowork-screenshot-{}.png", std::process::id()))
}

fn run_capture_command(program: &str, arguments: &[String], output: &Path) -> Result<(), String> {
    let file = File::create(output)
        .map_err(|error| format!("cannot create capture file {}: {error}", output.display()))?;
    let status = Command::new(program)
        .args(arguments)
        .stdout(Stdio::from(file))
        .stderr(Stdio::null())
        .status()
        .map_err(|error| format!("cannot start {program}: {error}"))?;
    if !status.success() {
        return Err(format!("{program} exited with {status}"));
    }
    let metadata = fs::metadata(output)
        .map_err(|error| format!("cannot inspect capture file {}: {error}", output.display()))?;
    if metadata.len() == 0 {
        return Err(format!("{program} produced an empty capture"));
    }
    Ok(())
}

fn capture_desktop(output: &Path, active_window: bool) -> Result<(), String> {
    let wayland = env::var_os("WAYLAND_DISPLAY").is_some();
    if wayland && !active_window {
        match run_capture_command("grim", &[], output) {
            Ok(()) => return Ok(()),
            Err(error) if !env::var_os("DISPLAY").is_some() => return Err(error),
            Err(error) => eprintln!("flowork-screenshot: Wayland capture failed: {error}"),
        }
    }

    let mut arguments = Vec::new();
    if active_window {
        let window_id = Command::new("xdotool")
            .args(["getactivewindow"])
            .output()
            .map_err(|error| format!("cannot query active window with xdotool: {error}"))?;
        if !window_id.status.success() {
            return Err("xdotool could not identify the active window".to_owned());
        }
        let id = String::from_utf8_lossy(&window_id.stdout).trim().to_owned();
        if id.is_empty() {
            return Err("xdotool returned an empty active window id".to_owned());
        }
        arguments.extend(["--window".to_owned(), id]);
    }

    match run_capture_command("maim", &arguments, output) {
        Ok(()) => Ok(()),
        Err(x11_error) if wayland && !active_window => {
            let mut grim_error = String::new();
            if let Err(error) = run_capture_command("grim", &[], output) {
                grim_error = error;
            }
            if grim_error.is_empty() {
                Ok(())
            } else {
                Err(format!("{x11_error}; {grim_error}"))
            }
        }
        Err(error) => Err(error),
    }
}

fn crop_image(image: &DynamicImage, selection: [u32; 4]) -> Result<RgbaImage, String> {
    let (image_width, image_height) = image.dimensions();
    let [x, y, width, height] = selection;
    if width == 0 || height == 0 {
        return Err("selection must be at least one pixel wide and high".to_owned());
    }
    if x >= image_width || y >= image_height {
        return Err(format!(
            "selection origin ({x}, {y}) is outside the {image_width}x{image_height} capture"
        ));
    }
    let width = width.min(image_width - x);
    let height = height.min(image_height - y);
    Ok(imageops::crop_imm(image, x, y, width, height).to_image())
}

fn save_capture(
    capture_path: &Path,
    output_path: &Path,
    selection: Option<[u32; 4]>,
) -> Result<(u32, u32), String> {
    let image = image::open(capture_path).map_err(|error| {
        format!(
            "cannot decode screenshot {}: {error}",
            capture_path.display()
        )
    })?;
    let image = match selection {
        Some(rectangle) => DynamicImage::ImageRgba8(crop_image(&image, rectangle)?),
        None => image,
    };
    if let Some(parent) = output_path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        fs::create_dir_all(parent).map_err(|error| {
            format!(
                "cannot create output directory {}: {error}",
                parent.display()
            )
        })?;
    }
    image
        .save_with_format(output_path, image::ImageFormat::Png)
        .map_err(|error| format!("cannot save screenshot {}: {error}", output_path.display()))?;
    Ok(image.dimensions())
}

fn copy_to_clipboard(path: &Path) -> Result<(), String> {
    let contents = fs::read(path).map_err(|error| {
        format!(
            "cannot read screenshot {} for clipboard: {error}",
            path.display()
        )
    })?;
    if let Ok(mut child) = Command::new("wl-copy")
        .arg("--type")
        .arg("image/png")
        .stdin(Stdio::piped())
        .spawn()
    {
        if let Some(mut stdin) = child.stdin.take() {
            stdin
                .write_all(&contents)
                .map_err(|error| format!("cannot send PNG to wl-copy: {error}"))?;
        }
        let status = child
            .wait()
            .map_err(|error| format!("cannot wait for wl-copy: {error}"))?;
        if status.success() {
            return Ok(());
        }
    }

    let child = Command::new("xclip")
        .args([
            "-selection",
            "clipboard",
            "-target",
            "image/png",
            "-i",
            path.to_string_lossy().as_ref(),
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| format!("cannot start wl-copy or xclip: {error}"))?;
    // xclip owns the selection in the background until another clipboard owner replaces it.
    drop(child);
    Ok(())
}

fn play_shutter() {
    if Path::new(SHUTTER_SOUND).is_file() {
        if let Err(error) = Command::new("paplay")
            .arg(SHUTTER_SOUND)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            eprintln!("flowork-screenshot: cannot play shutter sound: {error}");
        }
    }
}

fn publish_telemetry(
    path: &Path,
    dimensions: (u32, u32),
    full_screen: bool,
    clipboard_synced: bool,
) {
    let destination = Path::new(TELEMETRY_DIR).join(
        path.file_name()
            .unwrap_or_else(|| std::ffi::OsStr::new("screenshot.png")),
    );
    let copy_result = if path == destination {
        Ok(())
    } else {
        fs::create_dir_all(TELEMETRY_DIR).and_then(|()| fs::copy(path, &destination).map(|_| ()))
    };
    if let Err(error) = copy_result {
        eprintln!(
            "flowork-screenshot: telemetry copy to {} failed: {error}",
            destination.display()
        );
    }
    let mode = if full_screen { "fullscreen" } else { "area" };
    eprintln!(
        "flowork-screenshot: captured {}x{} {mode} image to {}",
        dimensions.0,
        dimensions.1,
        path.display()
    );
    publish_neural_state(path, dimensions, full_screen, clipboard_synced);
}

fn publish_neural_state(
    path: &Path,
    dimensions: (u32, u32),
    full_screen: bool,
    clipboard_synced: bool,
) {
    let state_path = Path::new("/dev/shm/flowork-neural-state.json");
    let reason = match fs::read_to_string(state_path) {
        Ok(contents) => match serde_json::from_str::<serde_json::Value>(&contents) {
            Ok(value) => {
                let recent = value["timestamp"].as_f64().is_some_and(|timestamp| {
                    SystemTime::now()
                        .duration_since(UNIX_EPOCH)
                        .is_ok_and(|now| now.as_secs_f64() - timestamp <= 120.0)
                });
                if recent {
                    value["reason"].as_str().unwrap_or_default().to_owned()
                } else {
                    String::new()
                }
            }
            Err(error) => {
                eprintln!("flowork-screenshot: cannot parse neural state: {error}");
                String::new()
            }
        },
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(error) => {
            eprintln!("flowork-screenshot: cannot read neural state: {error}");
            String::new()
        }
    };
    let mode = if full_screen { "fullscreen" } else { "area" };
    let filename = path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let now = match SystemTime::now().duration_since(UNIX_EPOCH) {
        Ok(value) => value.as_secs_f64(),
        Err(error) => {
            eprintln!("flowork-screenshot: cannot read system clock: {error}");
            0.0
        }
    };
    let state = serde_json::json!({
        "state": "tool_use",
        "tool_name": "flowork-screenshot",
        "morphology": "morph-camera",
        "action": "",
        "reason": reason,
        "amplitude": 0.0,
        "command": format!("capture://{}x{} ({filename})", dimensions.0, dimensions.1),
        "args": {},
        "logs": [
            format!("Frame: {} × {} px ({mode})", dimensions.0, dimensions.1),
            "Shutter: 1/500s (lossless capture)".to_owned(),
            format!("Destination: {}", path.display()),
            if clipboard_synced {
                "Clipboard: Synchronized (image/png)".to_owned()
            } else {
                "Clipboard: unavailable".to_owned()
            }
        ],
        "exit_code": 0,
        "duration_ms": 0,
        "status": "done",
        "timestamp": now
    });
    let temporary_path = state_path.with_extension(format!("json.{}.tmp", std::process::id()));
    let result = serde_json::to_vec(&state)
        .map_err(|error| format!("cannot encode neural state: {error}"))
        .and_then(|contents| {
            fs::write(&temporary_path, contents).map_err(|error| {
                format!(
                    "cannot write neural state {}: {error}",
                    temporary_path.display()
                )
            })
        })
        .and_then(|()| {
            fs::rename(&temporary_path, state_path).map_err(|error| {
                format!(
                    "cannot install neural state {}: {error}",
                    state_path.display()
                )
            })
        });
    if let Err(error) = result {
        eprintln!("flowork-screenshot: {error}");
    }
}

fn notify_capture(path: &Path, clipboard_status: &str) {
    if let Err(error) = Command::new("notify-send")
        .args([
            "-i",
            path.to_string_lossy().as_ref(),
            "Screenshot Captured",
            &format!(
                "{} saved; {clipboard_status}",
                path.file_name().unwrap_or_default().to_string_lossy()
            ),
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    {
        eprintln!("flowork-screenshot: cannot send desktop notification: {error}");
    }
}

fn open_path(path: &Path) -> Result<(), String> {
    Command::new("xdg-open")
        .arg(path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|error| format!("cannot open {}: {error}", path.display()))
}

fn run_popup(path: &Path, screenshot: Image, copy_status: String) -> Result<(), String> {
    let ui =
        PreviewWindow::new().map_err(|error| format!("cannot open screenshot preview: {error}"))?;
    ui.set_screenshot(screenshot);
    ui.set_filename(
        path.file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned()
            .into(),
    );
    ui.set_copy_status(copy_status.into());
    ui.on_close_requested(|| {
        if let Err(error) = slint::quit_event_loop() {
            eprintln!("flowork-screenshot: cannot close preview: {error}");
        }
    });

    let copy_path = path.to_path_buf();
    ui.on_copy_requested({
        let ui = ui.as_weak();
        move || {
            let status = match copy_to_clipboard(&copy_path) {
                Ok(()) => "Copied again!".to_owned(),
                Err(error) => {
                    eprintln!("flowork-screenshot: {error}");
                    "Copy failed".to_owned()
                }
            };
            if let Some(ui) = ui.upgrade() {
                ui.set_copy_status(status.into());
            }
        }
    });

    let open_file = path.to_path_buf();
    ui.on_open_requested({
        let ui = ui.as_weak();
        move || {
            if let Err(error) = open_path(&open_file) {
                eprintln!("flowork-screenshot: {error}");
            }
            if let Some(ui) = ui.upgrade() {
                if let Err(error) = ui.hide() {
                    eprintln!("flowork-screenshot: cannot hide preview: {error}");
                }
            }
            if let Err(error) = slint::quit_event_loop() {
                eprintln!("flowork-screenshot: cannot close preview: {error}");
            }
        }
    });

    let folder = path
        .parent()
        .ok_or_else(|| format!("screenshot has no parent directory: {}", path.display()))?
        .to_path_buf();
    ui.on_open_folder_requested({
        let ui = ui.as_weak();
        move || {
            if let Err(error) = open_path(&folder) {
                eprintln!("flowork-screenshot: {error}");
            }
            if let Some(ui) = ui.upgrade() {
                if let Err(error) = ui.hide() {
                    eprintln!("flowork-screenshot: cannot hide preview: {error}");
                }
            }
            if let Err(error) = slint::quit_event_loop() {
                eprintln!("flowork-screenshot: cannot close preview: {error}");
            }
        }
    });

    ui.run()
        .map_err(|error| format!("screenshot preview event loop failed: {error}"))
}

fn load_ui_image(path: &Path) -> Result<Image, String> {
    Image::load_from_path(path)
        .map_err(|error| format!("cannot load screenshot image {}: {error}", path.display()))
}

fn selection_bounds(start: (f32, f32), end: (f32, f32), scale_x: f32, scale_y: f32) -> [u32; 4] {
    let x = start.0.min(end.0).max(0.0) * scale_x;
    let y = start.1.min(end.1).max(0.0) * scale_y;
    let right = start.0.max(end.0).max(0.0) * scale_x;
    let bottom = start.1.max(end.1).max(0.0) * scale_y;
    let x = x.floor() as u32;
    let y = y.floor() as u32;
    [
        x,
        y,
        (right.ceil() as u32).saturating_sub(x),
        (bottom.ceil() as u32).saturating_sub(y),
    ]
}

fn run_selection(
    capture_path: &Path,
    output: Option<PathBuf>,
) -> Result<Option<(PathBuf, String)>, String> {
    let source = image::open(capture_path).map_err(|error| {
        format!(
            "cannot decode frozen desktop {}: {error}",
            capture_path.display()
        )
    })?;
    let (image_width, image_height) = source.dimensions();
    let image = load_ui_image(capture_path)?;
    let ui = SelectionWindow::new()
        .map_err(|error| format!("cannot open selection overlay: {error}"))?;
    ui.set_screenshot(image);

    ui.on_cancel_requested(|| {
        if let Err(error) = slint::quit_event_loop() {
            eprintln!("flowork-screenshot: cannot cancel selection: {error}");
        }
    });

    let show_popup = output.is_none();
    let selection_output = output;
    let source_path = capture_path.to_path_buf();
    let ui_weak = ui.as_weak();
    let result_path = std::rc::Rc::new(std::cell::RefCell::new(None));
    let result_path_for_callback = result_path.clone();
    ui.on_capture_requested(
        move |start_x, start_y, end_x, end_y, view_width, view_height| {
            let output_path = match &selection_output {
                Some(path) => path.clone(),
                None => match default_output_path() {
                    Ok(path) => path,
                    Err(error) => {
                        eprintln!("flowork-screenshot: {error}");
                        return;
                    }
                },
            };
            let bounds = selection_bounds(
                (start_x, start_y),
                (end_x, end_y),
                image_width as f32 / view_width.max(1.0),
                image_height as f32 / view_height.max(1.0),
            );
            let (x, y, width, height) = if bounds[2] < 10 || bounds[3] < 10 {
                (0, 0, image_width, image_height)
            } else {
                (bounds[0], bounds[1], bounds[2], bounds[3])
            };
            let result = save_capture(&source_path, &output_path, Some([x, y, width, height]));
            let dimensions = match result {
                Ok(dimensions) => dimensions,
                Err(error) => {
                    eprintln!("flowork-screenshot: {error}");
                    return;
                }
            };
            let (clipboard_synced, clipboard_status) = match copy_to_clipboard(&output_path) {
                Ok(()) => (true, "Copied!".to_owned()),
                Err(error) => {
                    eprintln!("flowork-screenshot: {error}");
                    (false, "Copy failed".to_owned())
                }
            };
            play_shutter();
            publish_telemetry(
                &output_path,
                dimensions,
                width == image_width && height == image_height,
                clipboard_synced,
            );
            *result_path_for_callback.borrow_mut() =
                Some((output_path.clone(), clipboard_status.clone()));
            if show_popup {
                notify_capture(&output_path, &clipboard_status);
            }
            if let Some(ui) = ui_weak.upgrade() {
                if let Err(error) = ui.hide() {
                    eprintln!("flowork-screenshot: cannot hide selection overlay: {error}");
                }
            }
            if let Err(error) = slint::quit_event_loop() {
                eprintln!("flowork-screenshot: cannot close selection: {error}");
            }
        },
    );

    ui.run()
        .map_err(|error| format!("screenshot selection event loop failed: {error}"))?;
    let result = result_path.borrow_mut().take();
    Ok(result)
}

fn run() -> Result<(), String> {
    let options = match parse_args(&env::args().skip(1).collect::<Vec<_>>())? {
        ParseResult::Help => {
            println!("Usage: flowork-screenshot [--area|--window|--fullscreen] [--file PATH|OUTPUT_PATH]\n       flowork-screenshot --test-popup IMAGE");
            return Ok(());
        }
        ParseResult::Run(options) => options,
    };

    if let Some(preview_path) = options.test_popup {
        let screenshot = load_ui_image(&preview_path)?;
        return run_popup(&preview_path, screenshot, "Preview".to_owned());
    }

    if options.window && env::var_os("WAYLAND_DISPLAY").is_some() {
        return Err("active-window capture is supported only in X11 sessions".to_owned());
    }

    let capture_path = temporary_capture_path();
    let _capture_guard = TemporaryCapture(capture_path.clone());
    capture_desktop(&capture_path, options.window)?;

    if uses_area_mode(&options) {
        let show_popup = options.output.is_none();
        let result = run_selection(&capture_path, options.output)?;
        let Some((output_path, clipboard_status)) = result else {
            return Ok(());
        };
        if show_popup {
            let screenshot = load_ui_image(&output_path)?;
            return run_popup(&output_path, screenshot, clipboard_status);
        }
        println!("{}", output_path.display());
        return Ok(());
    }

    let silent = options.output.is_some();
    let output_path = match options.output {
        Some(path) => path,
        None => default_output_path()?,
    };
    let dimensions = save_capture(&capture_path, &output_path, None)?;
    let (clipboard_synced, clipboard_status) = match copy_to_clipboard(&output_path) {
        Ok(()) => (true, "Copied!".to_owned()),
        Err(error) => {
            eprintln!("flowork-screenshot: {error}");
            (false, "Copy failed".to_owned())
        }
    };
    play_shutter();
    publish_telemetry(&output_path, dimensions, !options.window, clipboard_synced);

    if silent {
        println!("{}", output_path.display());
        return Ok(());
    }
    println!("{}", output_path.display());
    let screenshot = load_ui_image(&output_path)?;
    run_popup(&output_path, screenshot, clipboard_status)
}

fn main() {
    if let Err(error) = run() {
        eprintln!("flowork-screenshot: {error}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::{crop_image, parse_args, selection_bounds, uses_area_mode, Options, ParseResult};
    use image::{DynamicImage, Rgba, RgbaImage};
    use std::path::PathBuf;

    #[test]
    fn accepts_legacy_cli_flags_and_output_paths() {
        let options =
            parse_args(&["--area".into(), "--file".into(), "/tmp/shot.png".into()]).unwrap();
        let ParseResult::Run(options) = options else {
            panic!("expected run options");
        };
        assert_eq!(
            options,
            Options {
                output: Some(PathBuf::from("/tmp/shot.png")),
                area: true,
                window: false,
                fullscreen: false,
                test_popup: None,
            }
        );
    }

    #[test]
    fn accepts_fullscreen_and_positional_output_path() {
        let result = parse_args(&["--full".into(), "/tmp/full.png".into()]).unwrap();
        let ParseResult::Run(options) = result else {
            panic!("expected run options");
        };
        assert!(options.fullscreen);
        assert_eq!(options.output, Some(PathBuf::from("/tmp/full.png")));
    }

    #[test]
    fn defaults_to_area_selection_but_honors_fullscreen_and_cli_output() {
        assert!(uses_area_mode(&Options::default()));
        assert!(!uses_area_mode(&Options {
            fullscreen: true,
            ..Options::default()
        }));
        assert!(!uses_area_mode(&Options {
            output: Some(PathBuf::from("/tmp/shot.png")),
            ..Options::default()
        }));
    }

    #[test]
    fn crops_to_requested_bounds_without_exceeding_capture() {
        let mut image = RgbaImage::new(8, 6);
        image.put_pixel(7, 5, Rgba([1, 2, 3, 255]));
        let cropped =
            crop_image(&DynamicImage::ImageRgba8(image), [6, 4, u32::MAX, u32::MAX]).unwrap();
        assert_eq!(cropped.dimensions(), (2, 2));
        assert_eq!(cropped.get_pixel(1, 1).0, [1, 2, 3, 255]);
    }

    #[test]
    fn scales_logical_selection_coordinates_to_capture_pixels() {
        assert_eq!(
            selection_bounds((10.1, 12.0), (40.2, 42.1), 2.0, 2.0),
            [20, 24, 61, 61]
        );
    }
}
