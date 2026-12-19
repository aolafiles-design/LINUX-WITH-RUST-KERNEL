use flowork_present::{parse_presentation, PresentationBlock as ParsedBlock};
use slint::{ComponentHandle, Image};
use std::env;
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::Command;

mod presentation_ui {
    include!(concat!(env!("OUT_DIR"), "/main.rs"));
}

use presentation_ui::{PresentationBlock, PresentationWindow};

struct SvgAssets {
    directory: PathBuf,
}

impl SvgAssets {
    fn new() -> Result<Self, String> {
        let directory = env::temp_dir().join(format!("flowork-present-{}", std::process::id()));
        fs::create_dir(&directory)
            .map_err(|error| format!("cannot create {}: {error}", directory.display()))?;
        Ok(Self { directory })
    }

    fn load(&self, index: usize, svg: &str) -> Result<Image, String> {
        let path = self.directory.join(format!("diagram-{index}.svg"));
        fs::write(&path, svg)
            .map_err(|error| format!("cannot write {}: {error}", path.display()))?;
        Image::load_from_path(&path)
            .map_err(|error| format!("cannot load SVG {}: {error}", path.display()))
    }
}

impl Drop for SvgAssets {
    fn drop(&mut self) {
        if let Err(error) = fs::remove_dir_all(&self.directory) {
            if error.kind() != io::ErrorKind::NotFound {
                eprintln!(
                    "flowork-present: cannot remove temporary SVG directory {}: {error}",
                    self.directory.display()
                );
            }
        }
    }
}

struct PidFile {
    path: PathBuf,
}

impl PidFile {
    fn register() -> Result<Self, String> {
        let runtime_dir = env::var_os("XDG_RUNTIME_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(format!("/run/user/{}", libc_uid())));
        let path = runtime_dir.join("flowork-present.pid");

        if let Ok(contents) = fs::read_to_string(&path) {
            if let Ok(pid) = contents.trim().parse::<i32>() {
                if pid != std::process::id() as i32 && is_previous_instance(pid) {
                    terminate_process(pid)?;
                }
            }
        }

        fs::create_dir_all(&runtime_dir)
            .map_err(|error| format!("cannot create {}: {error}", runtime_dir.display()))?;
        fs::write(&path, std::process::id().to_string())
            .map_err(|error| format!("cannot write {}: {error}", path.display()))?;
        Ok(Self { path })
    }
}

impl Drop for PidFile {
    fn drop(&mut self) {
        match fs::read_to_string(&self.path) {
            Ok(contents) if contents.trim() == std::process::id().to_string() => {
                if let Err(error) = fs::remove_file(&self.path) {
                    eprintln!(
                        "flowork-present: cannot remove pid file {}: {error}",
                        self.path.display()
                    );
                }
            }
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => eprintln!(
                "flowork-present: cannot check pid file {}: {error}",
                self.path.display()
            ),
        }
    }
}

#[cfg(unix)]
fn libc_uid() -> u32 {
    unsafe extern "C" {
        fn getuid() -> u32;
    }
    unsafe { getuid() }
}

#[cfg(not(unix))]
fn libc_uid() -> u32 {
    0
}

fn is_previous_instance(pid: i32) -> bool {
    let Ok(command_line) = fs::read(format!("/proc/{pid}/cmdline")) else {
        return false;
    };
    command_line
        .split(|byte| *byte == 0)
        .filter_map(|argument| std::str::from_utf8(argument).ok())
        .any(|argument| argument == "/opt/floworkos/bin/flowork-present")
}

fn terminate_process(pid: i32) -> Result<(), String> {
    #[cfg(unix)]
    {
        unsafe extern "C" {
            fn kill(pid: i32, signal: i32) -> i32;
        }
        const SIGTERM: i32 = 15;
        if unsafe { kill(pid, SIGTERM) } != 0 {
            let error = io::Error::last_os_error();
            if error.kind() != io::ErrorKind::NotFound {
                return Err(format!(
                    "cannot stop previous presentation process {pid}: {error}"
                ));
            }
        }
    }
    Ok(())
}

fn read_content(args: &[String], stdin: &mut impl Read) -> Result<(String, String), String> {
    let mut title = "Mr. Flow Presentation".to_owned();
    let mut file = None;
    let mut use_stdin = false;
    let mut inline_content = None;
    let mut args = args.iter();

    while let Some(argument) = args.next() {
        match argument.as_str() {
            "--title" => {
                title = args
                    .next()
                    .ok_or_else(|| "--title requires a value".to_owned())?
                    .clone();
            }
            "--file" => {
                file = Some(
                    args.next()
                        .ok_or_else(|| "--file requires a path".to_owned())?
                        .clone(),
                );
            }
            "--stdin" => use_stdin = true,
            "--help" | "-h" => {
                return Err(
                    "Usage: flowork-present [--title TITLE] [--file PATH | --stdin | CONTENT]"
                        .to_owned(),
                );
            }
            option if option.starts_with('-') => {
                return Err(format!("unknown option: {option}"));
            }
            value if inline_content.is_none() => inline_content = Some(value.to_owned()),
            value => return Err(format!("unexpected argument: {value}")),
        }
    }

    let content = if let Some(path) = file {
        let path = Path::new(&path);
        fs::read_to_string(path)
            .map_err(|error| format!("cannot read {}: {error}", path.display()))?
    } else if use_stdin {
        let mut content = String::new();
        stdin
            .read_to_string(&mut content)
            .map_err(|error| format!("cannot read stdin: {error}"))?;
        content
    } else if let Some(content) = inline_content {
        content
    } else {
        "# Flowork Presentation Stage\nNo content provided.".to_owned()
    };

    Ok((title, content))
}

fn copy_to_clipboard(content: &str) -> Result<(), String> {
    for (program, arguments) in [
        ("wl-copy", Vec::<&str>::new()),
        ("xclip", vec!["-selection", "clipboard"]),
    ] {
        let Ok(mut child) = Command::new(program)
            .args(arguments)
            .stdin(std::process::Stdio::piped())
            .spawn()
        else {
            continue;
        };
        if let Some(mut stdin) = child.stdin.take() {
            use std::io::Write;
            stdin
                .write_all(content.as_bytes())
                .map_err(|error| format!("cannot send clipboard contents to {program}: {error}"))?;
        }
        let status = child
            .wait()
            .map_err(|error| format!("cannot wait for {program}: {error}"))?;
        if status.success() {
            return Ok(());
        }
    }
    Err("clipboard unavailable (install wl-clipboard or xclip)".to_owned())
}

fn build_ui_blocks(
    blocks: &[ParsedBlock],
    svg_assets: &SvgAssets,
) -> Result<Vec<PresentationBlock>, String> {
    let mut svg_index = 0;
    blocks
        .iter()
        .map(|block| {
            let image = if let Some(svg) = &block.svg {
                let image = svg_assets.load(svg_index, svg)?;
                svg_index += 1;
                image
            } else {
                Image::default()
            };
            Ok(PresentationBlock {
                kind: block.kind.clone().into(),
                text: block.text.clone().into(),
                image,
            })
        })
        .collect()
}

fn run() -> Result<(), String> {
    let (title, raw_content) = read_content(
        &env::args().skip(1).collect::<Vec<_>>(),
        &mut io::stdin().lock(),
    )?;
    let _pid_file = PidFile::register()?;
    let svg_assets = SvgAssets::new()?;
    let parsed_blocks = parse_presentation(&raw_content);
    let ui_blocks = build_ui_blocks(&parsed_blocks, &svg_assets)?;

    let ui =
        PresentationWindow::new().map_err(|error| format!("cannot open presentation: {error}"))?;
    ui.set_window_title(title.into());
    ui.set_blocks(ui_blocks.as_slice().into());
    ui.on_close_requested(|| {
        if let Err(error) = slint::quit_event_loop() {
            eprintln!("flowork-present: cannot close presentation: {error}");
        }
    });

    let copy_content = raw_content;
    ui.on_copy_requested({
        let ui = ui.as_weak();
        move || {
            let (status, button_label) = match copy_to_clipboard(&copy_content) {
                Ok(()) => ("Copied to clipboard".to_owned(), "Copied!".to_owned()),
                Err(error) => {
                    eprintln!("flowork-present: {error}");
                    (error, "Failed".to_owned())
                }
            };
            eprintln!("flowork-present: {status}");
            if let Some(ui) = ui.upgrade() {
                ui.set_copy_status(button_label.into());
            }
        }
    });

    ui.on_zoom_out_requested({
        let ui = ui.as_weak();
        move || {
            if let Some(ui) = ui.upgrade() {
                ui.set_font_scale((ui.get_font_scale() - 0.1).max(0.7));
            }
        }
    });
    ui.on_zoom_in_requested({
        let ui = ui.as_weak();
        move || {
            if let Some(ui) = ui.upgrade() {
                ui.set_font_scale((ui.get_font_scale() + 0.1).min(1.8));
            }
        }
    });

    ui.run()
        .map_err(|error| format!("presentation event loop failed: {error}"))
}

fn main() {
    if let Err(error) = run() {
        if error.starts_with("Usage:") {
            println!("{error}");
            return;
        }
        eprintln!("flowork-present: {error}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::read_content;
    use std::fs;
    use std::io::Cursor;

    #[test]
    fn preserves_title_and_positional_content_arguments() {
        let args = vec![
            "--title".to_owned(),
            "A title".to_owned(),
            "A paragraph".to_owned(),
        ];
        let (title, content) = read_content(&args, &mut Cursor::new(Vec::new())).unwrap();
        assert_eq!(title, "A title");
        assert_eq!(content, "A paragraph");
    }

    #[test]
    fn reads_content_from_stdin_and_files() {
        let (title, stdin_content) = read_content(
            &["--stdin".to_owned()],
            &mut Cursor::new(b"From stdin".to_vec()),
        )
        .unwrap();
        assert_eq!(title, "Mr. Flow Presentation");
        assert_eq!(stdin_content, "From stdin");

        let path = std::env::temp_dir().join(format!(
            "flowork-present-cli-test-{}.md",
            std::process::id()
        ));
        fs::write(&path, "From file").unwrap();
        let result = read_content(
            &["--file".to_owned(), path.to_string_lossy().into_owned()],
            &mut Cursor::new(Vec::new()),
        );
        fs::remove_file(&path).unwrap();
        assert_eq!(result.unwrap().1, "From file");
    }
}
