use signal_hook::consts::{SIGINT, SIGTERM};
use signal_hook::iterator::Signals;
use slint::{ComponentHandle, ModelRc, Timer, TimerMode};
use std::cell::RefCell;
use std::env;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};
use x11rb::connection::{Connection, RequestConnection};
use x11rb::protocol::record::{self, ConnectionExt as RecordExt};
use x11rb::protocol::shape::{self, ConnectionExt as ShapeExt};
use x11rb::protocol::xproto::{
    AtomEnum, ChangeWindowAttributesAux, ClipOrdering, ConnectionExt as XprotoExt, EventMask,
    GetPropertyReply, MapState, Window,
};

mod click_fx_ui {
    include!(concat!(env!("OUT_DIR"), "/main.rs"));
}

use click_fx_ui::{ClickFxOverlay, Ripple as UiRipple};

const PID_FILE_NAME: &str = "flowork-click-fx.pid";
const OVERLAY_TITLE: &str = "FloworkClickOverlay";
const MAX_RIPPLE_AGE: Duration = Duration::from_millis(260);
const TEST_DURATION: Duration = Duration::from_millis(450);
const BUTTON_PRESS_EVENT_TYPE: u8 = 4;

#[derive(Clone, Copy)]
struct ClickEvent {
    x: i16,
    y: i16,
    button: u8,
    time: Instant,
}

#[derive(Clone, Copy)]
struct ActiveRipple {
    x: i16,
    y: i16,
    button: u8,
    started: Instant,
}

#[derive(Default)]
struct RippleModel {
    rows: RefCell<Vec<UiRipple>>,
    notify: slint::ModelNotify,
}

impl RippleModel {
    fn update(&self, ripples: Vec<UiRipple>) {
        let target_len = ripples.len();
        for (index, ripple) in ripples.into_iter().enumerate() {
            let mut rows = self.rows.borrow_mut();
            if index < rows.len() {
                rows[index] = ripple;
                drop(rows);
                self.notify.row_changed(index);
            } else {
                rows.push(ripple);
                drop(rows);
                self.notify.row_added(index, 1);
            }
        }
        loop {
            let len = self.rows.borrow().len();
            if len <= target_len {
                break;
            }
            let index = len - 1;
            self.rows.borrow_mut().pop();
            self.notify.row_removed(index, 1);
        }
    }
}

impl slint::Model for RippleModel {
    type Data = UiRipple;

    fn row_count(&self) -> usize {
        self.rows.borrow().len()
    }

    fn row_data(&self, row: usize) -> Option<Self::Data> {
        self.rows.borrow().get(row).cloned()
    }

    fn set_row_data(&self, row: usize, data: Self::Data) {
        self.rows.borrow_mut()[row] = data;
        self.notify.row_changed(row);
    }

    fn model_tracker(&self) -> &dyn slint::ModelTracker {
        &self.notify
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

struct PidFile(PathBuf);

impl Drop for PidFile {
    fn drop(&mut self) {
        if let Err(error) = fs::remove_file(&self.0) {
            if error.kind() != std::io::ErrorKind::NotFound {
                eprintln!(
                    "flowork-click-fx: cannot remove PID file {}: {error}",
                    self.0.display()
                );
            }
        }
    }
}

fn pid_file_path() -> Result<PathBuf, String> {
    let runtime_dir = env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(format!("/run/user/{}", unsafe { libc::getuid() })));
    Ok(runtime_dir.join(PID_FILE_NAME))
}

fn install_pid_file() -> Result<PidFile, String> {
    let path = pid_file_path()?;
    let parent = path
        .parent()
        .ok_or_else(|| format!("invalid PID file path: {}", path.display()))?;
    fs::create_dir_all(parent).map_err(|error| {
        format!(
            "cannot create runtime directory {}: {error}",
            parent.display()
        )
    })?;
    let mut file = OpenOptions::new()
        .create(true)
        .truncate(true)
        .write(true)
        .open(&path)
        .map_err(|error| format!("cannot create PID file {}: {error}", path.display()))?;
    writeln!(file, "{}", std::process::id())
        .map_err(|error| format!("cannot write PID file {}: {error}", path.display()))?;
    Ok(PidFile(path))
}

fn parse_button_event(event: &[u8]) -> Option<ClickEvent> {
    if event.len() != 32 || event[0] & 0x7f != BUTTON_PRESS_EVENT_TYPE {
        return None;
    }
    let button = event[1];
    if !matches!(button, 1..=3) {
        return None;
    }
    Some(ClickEvent {
        button,
        x: i16::from_ne_bytes([event[20], event[21]]),
        y: i16::from_ne_bytes([event[22], event[23]]),
        time: Instant::now(),
    })
}

fn ripple_visual(ripple: ActiveRipple, now: Instant) -> Option<UiRipple> {
    let progress = now.duration_since(ripple.started).as_secs_f32() / MAX_RIPPLE_AGE.as_secs_f32();
    if progress >= 1.0 {
        return None;
    }

    let max_radius = if ripple.button == 1 { 52.0 } else { 58.0 };
    let eased = 1.0 - (1.0 - progress).powi(3);
    let radius = max_radius * eased;
    let fade = 1.0 - progress;
    let pulse = (std::f32::consts::PI * progress).sin();
    let (tint, ring_width) = match ripple.button {
        1 => (slint::Color::from_rgb_u8(0, 255, 102), 3.2_f32),
        3 => (slint::Color::from_rgb_u8(255, 170, 0), 3.5),
        _ => (slint::Color::from_rgb_u8(0, 242, 254), 2.8),
    };

    Some(UiRipple {
        center_x: f32::from(ripple.x).into(),
        center_y: f32::from(ripple.y).into(),
        extent: (max_radius * 1.25 + 12.0).into(),
        radius: radius.into(),
        ring_width: ring_width.into(),
        fade,
        pulse,
        tint,
    })
}

fn publish_ripples(ripples: &Mutex<Vec<ActiveRipple>>, model: &RippleModel) {
    let active = match ripples.lock() {
        Ok(mut ripples) => {
            let now = Instant::now();
            ripples.retain(|ripple| now.duration_since(ripple.started) < MAX_RIPPLE_AGE);
            ripples
                .iter()
                .filter_map(|ripple| ripple_visual(*ripple, now))
                .collect::<Vec<_>>()
        }
        Err(error) => {
            eprintln!("flowork-click-fx: ripple state lock was poisoned: {error}");
            Vec::new()
        }
    };
    model.update(active);
}

fn handle_click(
    ui: &ClickFxOverlay,
    ripples: &Mutex<Vec<ActiveRipple>>,
    model: &RippleModel,
    click: ClickEvent,
) {
    match ripples.lock() {
        Ok(mut active) => {
            if active.iter().any(|previous| {
                previous.button == click.button
                    && previous.x == click.x
                    && previous.y == click.y
                    && click.time.duration_since(previous.started) < Duration::from_millis(50)
            }) {
                return;
            }
            let scale = ui.window().scale_factor().max(1.0);
            active.push(ActiveRipple {
                x: (f32::from(click.x) / scale).round() as i16,
                y: (f32::from(click.y) / scale).round() as i16,
                button: click.button,
                started: click.time,
            });
        }
        Err(error) => {
            eprintln!("flowork-click-fx: ripple state lock was poisoned: {error}");
            return;
        }
    }
    publish_ripples(ripples, model);
}

fn schedule_overlay_shutdown(ui: slint::Weak<ClickFxOverlay>) {
    let shutdown = slint::invoke_from_event_loop(move || {
        if let Some(ui) = ui.upgrade() {
            if let Err(error) = ui.hide() {
                eprintln!("flowork-click-fx: cannot hide unsafe overlay: {error}");
            }
        }
        if let Err(error) = slint::quit_event_loop() {
            eprintln!("flowork-click-fx: cannot stop unsafe overlay: {error}");
        }
    });
    if let Err(error) = shutdown {
        eprintln!("flowork-click-fx: cannot schedule overlay shutdown: {error}");
        std::process::exit(1);
    }
}

fn start_x11_listener(
    ui: slint::Weak<ClickFxOverlay>,
    context_id: Arc<AtomicU32>,
    ready: mpsc::SyncSender<Result<(), String>>,
    overlay_ui: slint::Weak<ClickFxOverlay>,
) -> Result<thread::JoinHandle<()>, String> {
    let initialized = Arc::new(AtomicBool::new(false));
    let listener_initialized = Arc::clone(&initialized);
    thread::Builder::new()
        .name("flowork-click-record".to_owned())
        .spawn(move || {
            if let Err(error) =
                run_x11_listener(ui, context_id, ready, Arc::clone(&listener_initialized))
            {
                eprintln!("flowork-click-fx: X11 click listener stopped: {error}");
                if listener_initialized.load(Ordering::Acquire) {
                    schedule_overlay_shutdown(overlay_ui);
                }
            }
        })
        .map_err(|error| format!("could not spawn X11 click listener: {error}"))
}

fn run_x11_listener(
    ui: slint::Weak<ClickFxOverlay>,
    context_id: Arc<AtomicU32>,
    ready: mpsc::SyncSender<Result<(), String>>,
    initialized: Arc<AtomicBool>,
) -> Result<(), String> {
    let setup = (|| {
        let (record_conn, _) = x11rb::connect(None)
            .map_err(|error| format!("cannot connect to X11 for RECORD: {error}"))?;
        if record_conn
            .extension_information(record::X11_EXTENSION_NAME)
            .map_err(|error| format!("cannot query X11 RECORD extension: {error}"))?
            .is_none()
        {
            return Err("X11 RECORD extension is not available".to_owned());
        }
        let version = record_conn
            .record_query_version(1, 13)
            .map_err(|error| format!("cannot request X11 RECORD version: {error}"))?;
        version
            .reply()
            .map_err(|error| format!("cannot initialize X11 RECORD: {error}"))?;

        let context = record_conn
            .generate_id()
            .map_err(|error| format!("cannot allocate X11 RECORD context: {error}"))?;
        let ranges = [record::Range {
            device_events: record::Range8 {
                first: BUTTON_PRESS_EVENT_TYPE,
                last: BUTTON_PRESS_EVENT_TYPE,
            },
            ..Default::default()
        }];
        let cookie = record_conn
            .record_create_context(context, 0, &[record::CS::ALL_CLIENTS.into()], &ranges)
            .map_err(|error| format!("cannot request X11 RECORD context: {error}"))?;
        cookie
            .check()
            .map_err(|error| format!("cannot create X11 RECORD context: {error}"))?;
        Ok((record_conn, context))
    })();
    let (record_conn, context) = match setup {
        Ok(setup) => setup,
        Err(error) => {
            let _ = ready.send(Err(error.clone()));
            return Err(error);
        }
    };
    context_id.store(context, Ordering::Release);
    let stream = match record_conn.record_enable_context(context) {
        Ok(stream) => stream,
        Err(error) => {
            let error = format!("cannot enable X11 RECORD context: {error}");
            let _ = ready.send(Err(error.clone()));
            return Err(error);
        }
    };
    ready
        .send(Ok(()))
        .map_err(|_| "click listener startup was cancelled".to_owned())?;
    initialized.store(true, Ordering::Release);
    let mut last_click: Option<(u8, i16, i16, Instant)> = None;
    for reply in stream {
        let reply = reply.map_err(|error| format!("X11 RECORD stream failed: {error}"))?;
        if reply.category != 0 || reply.client_swapped {
            continue;
        }
        for event in reply.data.chunks_exact(32) {
            let Some(click) = parse_button_event(event) else {
                continue;
            };
            if last_click.is_some_and(|(button, x, y, time)| {
                (button, x, y) == (click.button, click.x, click.y)
                    && click.time.duration_since(time) < Duration::from_millis(50)
            }) {
                continue;
            }
            last_click = Some((click.button, click.x, click.y, click.time));
            let weak_ui = ui.clone();
            slint::invoke_from_event_loop(move || {
                if let Some(ui) = weak_ui.upgrade() {
                    ui.invoke_add_ripple(
                        i32::from(click.x),
                        i32::from(click.y),
                        i32::from(click.button),
                    );
                }
            })
            .map_err(|error| format!("cannot forward click to Slint event loop: {error}"))?;
        }
    }
    Ok(())
}

fn window_has_title(
    conn: &impl RequestConnection,
    window: Window,
    atoms: &[u32; 2],
) -> Result<bool, String> {
    for atom in atoms {
        let property = conn
            .get_property(false, window, *atom, AtomEnum::ANY, 0, 256)
            .map_err(|error| format!("cannot read X11 window title: {error}"))?
            .reply();
        let Ok(property) = property else {
            continue;
        };
        if property_matches(&property, OVERLAY_TITLE) {
            return Ok(true);
        }
    }
    Ok(false)
}

fn property_matches(property: &GetPropertyReply, value: &str) -> bool {
    property
        .value
        .split(|byte| *byte == 0)
        .any(|part| part == value.as_bytes())
}

fn find_window(
    conn: &impl RequestConnection,
    parent: Window,
    atoms: &[u32; 2],
    depth: usize,
) -> Result<Option<Window>, String> {
    if depth == 0 {
        return Ok(None);
    }
    let tree = conn
        .query_tree(parent)
        .map_err(|error| format!("cannot inspect X11 window tree: {error}"))?
        .reply()
        .map_err(|error| format!("cannot read X11 window tree: {error}"))?;
    for child in tree.children {
        if window_has_title(conn, child, atoms)? {
            return Ok(Some(child));
        }
        if let Some(window) = find_window(conn, child, atoms, depth - 1)? {
            return Ok(Some(window));
        }
    }
    Ok(None)
}

fn apply_click_through<C: RequestConnection>(conn: &C, window: Window) -> Result<(), String> {
    let cookie = conn
        .shape_rectangles(
            shape::SO::SET,
            shape::SK::INPUT,
            ClipOrdering::UNSORTED,
            window,
            0,
            0,
            &[],
        )
        .map_err(|error| format!("cannot request empty overlay input region: {error}"))?;
    cookie
        .check()
        .map_err(|error| format!("cannot set empty overlay input region: {error}"))
}

fn spawn_shape_guard(
    stop: Arc<AtomicBool>,
    ready: mpsc::SyncSender<Result<(), String>>,
    ui: slint::Weak<ClickFxOverlay>,
) -> Result<thread::JoinHandle<()>, String> {
    thread::Builder::new()
        .name("flowork-click-shape".to_owned())
        .spawn(move || {
            if let Err(error) = run_shape_guard(stop, ready) {
                eprintln!("flowork-click-fx: click-through guard stopped: {error}");
                schedule_overlay_shutdown(ui);
            }
        })
        .map_err(|error| format!("could not spawn click-through guard: {error}"))
}

fn run_shape_guard(
    stop: Arc<AtomicBool>,
    ready: mpsc::SyncSender<Result<(), String>>,
) -> Result<(), String> {
    let setup = (|| {
        let (conn, screen_num) = x11rb::connect(None)
            .map_err(|error| format!("cannot connect to X11 for Shape: {error}"))?;
        if conn
            .extension_information(shape::X11_EXTENSION_NAME)
            .map_err(|error| format!("cannot query X11 Shape extension: {error}"))?
            .is_none()
        {
            return Err("X11 Shape extension is not available".to_owned());
        }
        let root = conn
            .setup()
            .roots
            .get(screen_num)
            .ok_or_else(|| "X11 screen is unavailable".to_owned())?
            .root;
        let net_wm_name_cookie = conn
            .intern_atom(false, b"_NET_WM_NAME")
            .map_err(|error| format!("cannot request _NET_WM_NAME atom: {error}"))?;
        let wm_name_cookie = conn
            .intern_atom(false, b"WM_NAME")
            .map_err(|error| format!("cannot request WM_NAME atom: {error}"))?;
        let atoms = [
            net_wm_name_cookie
                .reply()
                .map_err(|error| format!("cannot resolve _NET_WM_NAME atom: {error}"))?
                .atom,
            wm_name_cookie
                .reply()
                .map_err(|error| format!("cannot resolve WM_NAME atom: {error}"))?
                .atom,
        ];
        Ok((conn, root, atoms))
    })();
    let (conn, root, atoms) = match setup {
        Ok(setup) => setup,
        Err(error) => {
            let _ = ready.send(Err(error.clone()));
            return Ok(());
        }
    };
    if ready.send(Ok(())).is_err() {
        return Ok(());
    }

    let mut guarded_window = None;
    while !stop.load(Ordering::Acquire) {
        if guarded_window.is_none() {
            if let Some(window) = find_window(&conn, root, &atoms, 8)? {
                let cookie = conn
                    .change_window_attributes(
                        window,
                        &ChangeWindowAttributesAux::new().event_mask(EventMask::STRUCTURE_NOTIFY),
                    )
                    .map_err(|error| format!("cannot request overlay event monitoring: {error}"))?;
                cookie.check().map_err(|error| {
                    format!("cannot monitor overlay map/configure events: {error}")
                })?;
                let attributes_cookie = conn
                    .get_window_attributes(window)
                    .map_err(|error| format!("cannot request overlay map state: {error}"))?;
                let attributes = attributes_cookie
                    .reply()
                    .map_err(|error| format!("cannot inspect overlay map state: {error}"))?;
                if attributes.map_state == MapState::VIEWABLE {
                    apply_click_through(&conn, window)?;
                }
                guarded_window = Some(window);
            } else {
                thread::sleep(Duration::from_millis(50));
                continue;
            }
        }

        if let Some(event) = conn
            .poll_for_event()
            .map_err(|error| format!("cannot read overlay structure events: {error}"))?
        {
            let event_window = match event {
                x11rb::protocol::Event::MapNotify(event) => Some(event.window),
                x11rb::protocol::Event::ConfigureNotify(event) => Some(event.window),
                x11rb::protocol::Event::DestroyNotify(event) => {
                    if Some(event.window) == guarded_window {
                        guarded_window = None;
                    }
                    None
                }
                _ => None,
            };
            if event_window == guarded_window {
                if let Some(window) = guarded_window {
                    apply_click_through(&conn, window)?;
                }
            }
        } else {
            thread::sleep(Duration::from_millis(10));
        }
    }
    Ok(())
}

fn disable_record_context(context: u32) {
    if context == 0 {
        return;
    }
    match x11rb::connect(None) {
        Ok((conn, _)) => {
            let result = conn
                .record_disable_context(context)
                .map_err(|error| error.to_string())
                .and_then(|cookie| cookie.check().map_err(|error| error.to_string()));
            if let Err(error) = result {
                eprintln!("flowork-click-fx: cannot disable X11 RECORD context: {error}");
            }
            if let Err(error) = conn.flush() {
                eprintln!("flowork-click-fx: cannot flush X11 shutdown request: {error}");
            }
        }
        Err(error) => eprintln!("flowork-click-fx: cannot connect to stop X11 listener: {error}"),
    }
}

fn run_overlay(test_mode: bool) -> Result<(), String> {
    let ui =
        ClickFxOverlay::new().map_err(|error| format!("cannot create Slint overlay: {error}"))?;
    let ripples = Arc::new(Mutex::new(Vec::<ActiveRipple>::new()));
    let ripple_model = Rc::new(RippleModel::default());
    ui.set_ripples(ModelRc::new(Rc::clone(&ripple_model)));
    ui.on_add_ripple({
        let ripples = Arc::clone(&ripples);
        let model = Rc::clone(&ripple_model);
        let weak_ui = ui.as_weak();
        move |x, y, button| {
            if let (Ok(x), Ok(y), Ok(button)) =
                (i16::try_from(x), i16::try_from(y), u8::try_from(button))
            {
                if matches!(button, 1..=3) {
                    if let Some(ui) = weak_ui.upgrade() {
                        handle_click(
                            &ui,
                            &ripples,
                            &model,
                            ClickEvent {
                                x,
                                y,
                                button,
                                time: Instant::now(),
                            },
                        );
                    }
                }
            }
        }
    });
    ui.on_animation_frame_requested({
        let ripples = Arc::clone(&ripples);
        let model = Rc::clone(&ripple_model);
        move || {
            publish_ripples(&ripples, &model);
        }
    });

    let stop = Arc::new(AtomicBool::new(false));
    let mut listener_thread = None;
    let mut context_id = Arc::new(AtomicU32::new(0));
    let mut signal_setup = if test_mode {
        None
    } else {
        Some(
            Signals::new([SIGINT, SIGTERM])
                .map_err(|error| format!("cannot install signal listener: {error}"))?,
        )
    };
    if test_mode {
        let (conn, screen_num) =
            x11rb::connect(None).map_err(|error| format!("cannot query X11 pointer: {error}"))?;
        let root = conn
            .setup()
            .roots
            .get(screen_num)
            .ok_or_else(|| "X11 screen is unavailable".to_owned())?
            .root;
        let pointer_cookie = conn
            .query_pointer(root)
            .map_err(|error| format!("cannot request X11 pointer position: {error}"))?;
        let pointer = pointer_cookie
            .reply()
            .map_err(|error| format!("cannot query X11 pointer position: {error}"))?;
        handle_click(
            &ui,
            &ripples,
            &ripple_model,
            ClickEvent {
                x: pointer.root_x,
                y: pointer.root_y,
                button: 1,
                time: Instant::now(),
            },
        );
        println!(
            "Emitting Left-Click (Emerald) ripple at ({}, {})...",
            pointer.root_x, pointer.root_y
        );
    } else {
        let (ready_tx, ready_rx) = mpsc::sync_channel(1);
        context_id = Arc::new(AtomicU32::new(0));
        listener_thread = Some(start_x11_listener(
            ui.as_weak(),
            Arc::clone(&context_id),
            ready_tx,
            ui.as_weak(),
        )?);
        match ready_rx.recv_timeout(Duration::from_secs(5)) {
            Ok(Ok(())) => {}
            Ok(Err(error)) => {
                if let Some(listener_thread) = listener_thread.take() {
                    let _ = listener_thread.join();
                }
                return Err(error);
            }
            Err(error) => {
                disable_record_context(context_id.load(Ordering::Acquire));
                if let Some(listener_thread) = listener_thread.take() {
                    let _ = listener_thread.join();
                }
                return Err(format!(
                    "timed out while starting X11 click listener: {error}"
                ));
            }
        }
    }
    let (shape_ready_tx, shape_ready_rx) = mpsc::sync_channel(1);
    let shape_thread = match spawn_shape_guard(Arc::clone(&stop), shape_ready_tx, ui.as_weak()) {
        Ok(thread) => thread,
        Err(error) => {
            if let Some(listener_thread) = listener_thread.take() {
                disable_record_context(context_id.load(Ordering::Acquire));
                let _ = listener_thread.join();
            }
            return Err(error);
        }
    };
    match shape_ready_rx.recv_timeout(Duration::from_secs(5)) {
        Ok(Ok(())) => {}
        Ok(Err(error)) => {
            stop.store(true, Ordering::Release);
            if let Some(listener_thread) = listener_thread.take() {
                disable_record_context(context_id.load(Ordering::Acquire));
                let _ = listener_thread.join();
            }
            let _ = shape_thread.join();
            return Err(error);
        }
        Err(error) => {
            stop.store(true, Ordering::Release);
            if let Some(listener_thread) = listener_thread.take() {
                disable_record_context(context_id.load(Ordering::Acquire));
                let _ = listener_thread.join();
            }
            let _ = shape_thread.join();
            return Err(format!(
                "timed out while starting click-through guard: {error}"
            ));
        }
    }

    let signal_handle = if test_mode {
        None
    } else {
        let mut signals = signal_setup
            .take()
            .ok_or_else(|| "signal listener is unavailable".to_owned())?;
        let handle = signals.handle();
        let weak_ui = ui.as_weak();
        let signal_context_id = Arc::clone(&context_id);
        match thread::Builder::new()
            .name("flowork-click-signals".to_owned())
            .spawn(move || {
                if signals.forever().next().is_some() {
                    let context = signal_context_id.load(Ordering::Acquire);
                    disable_record_context(context);
                    if let Err(error) = slint::invoke_from_event_loop(move || {
                        if let Some(ui) = weak_ui.upgrade() {
                            if let Err(error) = ui.hide() {
                                eprintln!(
                                    "flowork-click-fx: cannot hide overlay on shutdown: {error}"
                                );
                            }
                        }
                        if let Err(error) = slint::quit_event_loop() {
                            eprintln!("flowork-click-fx: cannot quit event loop: {error}");
                        }
                    }) {
                        eprintln!("flowork-click-fx: cannot schedule shutdown: {error}");
                    }
                }
            }) {
            Ok(thread) => Some((handle, thread)),
            Err(error) => {
                stop.store(true, Ordering::Release);
                if let Some(listener_thread) = listener_thread.take() {
                    disable_record_context(context_id.load(Ordering::Acquire));
                    let _ = listener_thread.join();
                }
                let _ = shape_thread.join();
                return Err(format!("cannot spawn signal listener: {error}"));
            }
        }
    };

    let test_timer = if test_mode {
        let timer = Timer::default();
        let weak_ui = ui.as_weak();
        timer.start(TimerMode::SingleShot, TEST_DURATION, move || {
            if let Some(ui) = weak_ui.upgrade() {
                if let Err(error) = ui.hide() {
                    eprintln!("flowork-click-fx: cannot hide test overlay: {error}");
                }
            }
            if let Err(error) = slint::quit_event_loop() {
                eprintln!("flowork-click-fx: cannot quit test event loop: {error}");
            }
        });
        Some(timer)
    } else {
        None
    };

    let result = ui
        .run()
        .map_err(|error| format!("Slint event loop failed: {error}"));
    drop(test_timer);
    if let Some((handle, signal_thread)) = signal_handle {
        handle.close();
        if signal_thread.join().is_err() {
            eprintln!("flowork-click-fx: signal listener thread panicked");
        }
    }
    stop.store(true, Ordering::Release);
    if let Some(listener_thread) = listener_thread {
        disable_record_context(context_id.load(Ordering::Acquire));
        if listener_thread.join().is_err() {
            eprintln!("flowork-click-fx: X11 click listener thread panicked");
        }
    }
    if shape_thread.join().is_err() {
        eprintln!("flowork-click-fx: click-through guard thread panicked");
    }
    if test_mode && result.is_ok() {
        println!("✓ Test completed successfully.");
    }
    result
}

fn process_binary(pid: u32) -> bool {
    let Ok(current_exe) = env::current_exe() else {
        return false;
    };
    fs::read_link(format!("/proc/{pid}/exe")).is_ok_and(|executable| executable == current_exe)
}

fn running_pid() -> Result<Option<u32>, String> {
    let path = pid_file_path()?;
    let contents = match fs::read_to_string(&path) {
        Ok(contents) => contents,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("cannot read PID file {}: {error}", path.display())),
    };
    let pid = contents
        .trim()
        .parse::<u32>()
        .map_err(|error| format!("invalid PID file {}: {error}", path.display()))?;
    if process_binary(pid) {
        Ok(Some(pid))
    } else {
        fs::remove_file(&path)
            .map_err(|error| format!("cannot remove stale PID file {}: {error}", path.display()))?;
        Ok(None)
    }
}

fn send_notification(summary: &str, body: &str) {
    match Command::new("notify-send")
        .args(["-i", "input-mouse-click-left", summary, body])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
    {
        Ok(status) if status.success() => {}
        Ok(status) => eprintln!("flowork-click-fx: notify-send exited with {status}"),
        Err(error) => eprintln!("flowork-click-fx: cannot show notification: {error}"),
    }
}

fn action_start() -> Result<(), String> {
    if let Some(pid) = running_pid()? {
        println!("✓ flowork-click-fx is already running (PID: {pid}).");
        return Ok(());
    }
    let executable = env::current_exe()
        .map_err(|error| format!("cannot locate flowork-click-fx executable: {error}"))?;
    let child = Command::new(executable)
        .arg("daemon")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| format!("cannot start flowork-click-fx: {error}"))?;
    thread::sleep(Duration::from_millis(300));
    if let Some(pid) = running_pid()? {
        println!("✓ flowork-click-fx started successfully (PID: {pid}).");
        send_notification(
            "Click Effects Active",
            "Tutorial Recording Click & Focus FX enabled.",
        );
        Ok(())
    } else {
        Err(format!(
            "flowork-click-fx process {} did not create its PID file",
            child.id()
        ))
    }
}

fn action_stop() -> Result<(), String> {
    let Some(pid) = running_pid()? else {
        println!("✓ flowork-click-fx is not running.");
        return Ok(());
    };
    let pid =
        i32::try_from(pid).map_err(|error| format!("invalid flowork-click-fx PID: {error}"))?;
    if unsafe { libc::kill(pid, libc::SIGTERM) } != 0 {
        return Err(format!(
            "cannot stop flowork-click-fx PID {pid}: {}",
            std::io::Error::last_os_error()
        ));
    }
    println!("✓ Stopped flowork-click-fx (PID: {pid}).");
    send_notification(
        "Click Effects Disabled",
        "Tutorial Recording Click FX paused.",
    );
    Ok(())
}

fn action_status() -> Result<(), String> {
    if let Some(pid) = running_pid()? {
        println!("🟢 flowork-click-fx is ACTIVE (PID: {pid})");
        println!("   • Left Click  : Emerald Matrix Ripple (#00ff66)");
        println!("   • Right Click : Electric Amber Ripple (#ffaa00)");
        println!("   • Mode        : Global 100% Click-Through Overlay Canvas");
        Ok(())
    } else {
        println!("🔴 flowork-click-fx is INACTIVE");
        Err("flowork-click-fx is inactive".to_owned())
    }
}

fn dispatch() -> Result<(), String> {
    let command = env::args().nth(1).unwrap_or_else(|| "daemon".to_owned());
    match command.to_lowercase().as_str() {
        "daemon" | "service" | "-d" => {
            let _pid_file = install_pid_file()?;
            println!("[flowork-click-fx] Rust/Slint Click & Focus FX active.");
            run_overlay(false)
        }
        "start" | "--start" => action_start(),
        "stop" | "--stop" => action_stop(),
        "restart" | "--restart" => {
            action_stop()?;
            thread::sleep(Duration::from_millis(300));
            action_start()
        }
        "status" | "--status" => action_status(),
        "toggle" | "--toggle" => {
            if running_pid()?.is_some() {
                action_stop()
            } else {
                action_start()
            }
        }
        "test" | "--test" => run_overlay(true),
        "--help" | "-h" => {
            println!("Usage: flowork-click-fx [daemon|start|stop|restart|status|toggle|test]");
            Ok(())
        }
        _ => {
            println!("Usage: flowork-click-fx [daemon|start|stop|restart|status|toggle|test]");
            Err(format!("unknown command: {command}"))
        }
    }
}

fn main() {
    if let Err(error) = dispatch() {
        eprintln!("flowork-click-fx: {error}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::{parse_button_event, ripple_visual, ActiveRipple, RippleModel, MAX_RIPPLE_AGE};
    use slint::Model;
    use std::time::{Duration, Instant};

    #[test]
    fn parses_only_supported_button_press_events() {
        let mut packet = [0_u8; 32];
        packet[0] = 4;
        packet[1] = 3;
        packet[20..22].copy_from_slice(&123_i16.to_ne_bytes());
        packet[22..24].copy_from_slice(&(-45_i16).to_ne_bytes());
        let click = parse_button_event(&packet).expect("right click should parse");
        assert_eq!((click.button, click.x, click.y), (3, 123, -45));

        packet[0] = 2;
        assert!(parse_button_event(&packet).is_none());
        packet[0] = 4;
        packet[1] = 4;
        assert!(parse_button_event(&packet).is_none());
    }

    #[test]
    fn ripple_animation_expires_before_260_milliseconds() {
        let started = Instant::now();
        let ripple = ActiveRipple {
            x: 10,
            y: 20,
            button: 1,
            started,
        };
        assert!(
            ripple_visual(ripple, started + MAX_RIPPLE_AGE - Duration::from_millis(1)).is_some()
        );
        assert!(ripple_visual(ripple, started + MAX_RIPPLE_AGE).is_none());
    }

    #[test]
    fn ripple_model_tracks_only_active_rows() {
        let started = Instant::now();
        let first = ripple_visual(
            ActiveRipple {
                x: 10,
                y: 20,
                button: 1,
                started,
            },
            started,
        )
        .expect("fresh ripple should render");
        let second = ripple_visual(
            ActiveRipple {
                x: 30,
                y: 40,
                button: 3,
                started,
            },
            started,
        )
        .expect("fresh ripple should render");
        let model = RippleModel::default();

        model.update(vec![first.clone(), second.clone()]);
        assert_eq!(model.row_count(), 2);
        assert_eq!(model.row_data(0), Some(first));
        assert_eq!(model.row_data(1), Some(second.clone()));

        model.update(vec![second.clone()]);
        assert_eq!(model.row_count(), 1);
        assert_eq!(model.row_data(0), Some(second));

        model.update(Vec::new());
        assert_eq!(model.row_count(), 0);
    }
}
