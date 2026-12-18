// =============================================================================
// 🚀 Flowork Sovereign Linux OS — Sovereign Window Manager (flowork-wm)
// Rust X11 window manager with tiled layouts and decorated floating clients
// Co-authored-by: Flowork OS <agent@floworkos.com>
// =============================================================================

use std::collections::{HashMap, HashSet};
use std::process::{Child, Command};
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{
    Atom, AtomEnum, ButtonIndex, ChangeWindowAttributesAux, ClientMessageData, ClientMessageEvent,
    ConfigWindow, ConfigureWindowAux, ConnectionExt as _, CreateGCAux, CreateWindowAux, EventMask,
    GrabMode, ModMask, PropMode, StackMode, Window, CLIENT_MESSAGE_EVENT,
};
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;
use x11rb::CURRENT_TIME;

struct Atoms {
    net_supporting_wm_check: Atom,
    net_supported: Atom,
    net_client_list: Atom,
    net_active_window: Atom,
    net_wm_name: Atom,
    net_close_window: Atom,
    wm_protocols: Atom,
    wm_delete_window: Atom,
    net_wm_window_type: Atom,
    net_wm_window_type_dock: Atom,
    net_wm_window_type_desktop: Atom,
    net_wm_window_type_notification: Atom,
    net_wm_window_type_dialog: Atom,
    net_wm_window_type_utility: Atom,
    net_wm_window_type_splash: Atom,
    net_wm_window_type_toolbar: Atom,
    net_wm_window_type_menu: Atom,
    net_wm_window_type_dropdown_menu: Atom,
    net_wm_window_type_popup_menu: Atom,
    wm_transient_for: Atom,
}

impl Atoms {
    fn new(conn: &RustConnection) -> Result<Self, Box<dyn std::error::Error>> {
        let net_supporting_wm_check = conn
            .intern_atom(false, b"_NET_SUPPORTING_WM_CHECK")?
            .reply()?
            .atom;
        let net_supported = conn.intern_atom(false, b"_NET_SUPPORTED")?.reply()?.atom;
        let net_client_list = conn.intern_atom(false, b"_NET_CLIENT_LIST")?.reply()?.atom;
        let net_active_window = conn
            .intern_atom(false, b"_NET_ACTIVE_WINDOW")?
            .reply()?
            .atom;
        let net_wm_name = conn.intern_atom(false, b"_NET_WM_NAME")?.reply()?.atom;
        let net_close_window = conn.intern_atom(false, b"_NET_CLOSE_WINDOW")?.reply()?.atom;
        let wm_protocols = conn.intern_atom(false, b"WM_PROTOCOLS")?.reply()?.atom;
        let wm_delete_window = conn.intern_atom(false, b"WM_DELETE_WINDOW")?.reply()?.atom;
        let net_wm_window_type = conn
            .intern_atom(false, b"_NET_WM_WINDOW_TYPE")?
            .reply()?
            .atom;
        let net_wm_window_type_dock = conn
            .intern_atom(false, b"_NET_WM_WINDOW_TYPE_DOCK")?
            .reply()?
            .atom;
        let net_wm_window_type_desktop = conn
            .intern_atom(false, b"_NET_WM_WINDOW_TYPE_DESKTOP")?
            .reply()?
            .atom;
        let net_wm_window_type_notification = conn
            .intern_atom(false, b"_NET_WM_WINDOW_TYPE_NOTIFICATION")?
            .reply()?
            .atom;
        let net_wm_window_type_dialog = conn
            .intern_atom(false, b"_NET_WM_WINDOW_TYPE_DIALOG")?
            .reply()?
            .atom;
        let net_wm_window_type_utility = conn
            .intern_atom(false, b"_NET_WM_WINDOW_TYPE_UTILITY")?
            .reply()?
            .atom;
        let net_wm_window_type_splash = conn
            .intern_atom(false, b"_NET_WM_WINDOW_TYPE_SPLASH")?
            .reply()?
            .atom;
        let net_wm_window_type_toolbar = conn
            .intern_atom(false, b"_NET_WM_WINDOW_TYPE_TOOLBAR")?
            .reply()?
            .atom;
        let net_wm_window_type_menu = conn
            .intern_atom(false, b"_NET_WM_WINDOW_TYPE_MENU")?
            .reply()?
            .atom;
        let net_wm_window_type_dropdown_menu = conn
            .intern_atom(false, b"_NET_WM_WINDOW_TYPE_DROPDOWN_MENU")?
            .reply()?
            .atom;
        let net_wm_window_type_popup_menu = conn
            .intern_atom(false, b"_NET_WM_WINDOW_TYPE_POPUP_MENU")?
            .reply()?
            .atom;
        let wm_transient_for = conn.intern_atom(false, b"WM_TRANSIENT_FOR")?.reply()?.atom;

        Ok(Self {
            net_supporting_wm_check,
            net_supported,
            net_client_list,
            net_active_window,
            net_wm_name,
            net_close_window,
            wm_protocols,
            wm_delete_window,
            net_wm_window_type,
            net_wm_window_type_dock,
            net_wm_window_type_desktop,
            net_wm_window_type_notification,
            net_wm_window_type_dialog,
            net_wm_window_type_utility,
            net_wm_window_type_splash,
            net_wm_window_type_toolbar,
            net_wm_window_type_menu,
            net_wm_window_type_dropdown_menu,
            net_wm_window_type_popup_menu,
            wm_transient_for,
        })
    }
}

const FRAME_BORDER: u32 = 2;
const TITLEBAR_HEIGHT: u32 = 28;
const RESIZE_GRIP_SIZE: u32 = 18;

#[derive(Clone, Copy)]
struct ClientFrame {
    frame: Window,
    titlebar: Window,
    resize_grip: Window,
}

#[derive(Clone, Copy)]
struct DragState {
    client: Window,
    start_root_x: i32,
    start_root_y: i32,
    start_geometry: WindowGeometry,
    resize: bool,
}

struct FloworkWm {
    conn: RustConnection,
    root: Window,
    wm_check_win: Window,
    atoms: Atoms,
    clients: Vec<Window>,
    floating_clients: HashSet<Window>,
    frames: HashMap<Window, ClientFrame>,
    frame_clients: HashMap<Window, Window>,
    titlebar_clients: HashMap<Window, Window>,
    grip_clients: HashMap<Window, Window>,
    frame_geometries: HashMap<Window, WindowGeometry>,
    reparenting: HashSet<Window>,
    spawned_children: Vec<Child>,
    sidebar_win: Option<Window>,
    active_client: Option<Window>,
    sidebar_width: u32,
    screen_width: u32,
    screen_height: u32,
    title_gc: u32,
    drag_state: Option<DragState>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct WindowGeometry {
    x: i32,
    y: i32,
    width: u32,
    height: u32,
}

fn tile_geometries(
    screen_width: u32,
    screen_height: u32,
    sidebar_width: Option<u32>,
    client_count: usize,
) -> Vec<WindowGeometry> {
    if client_count == 0 {
        return Vec::new();
    }

    let canvas_width = sidebar_width
        .map(|width| screen_width.saturating_sub(width))
        .unwrap_or(screen_width);
    let full_canvas = WindowGeometry {
        x: 0,
        y: 0,
        width: canvas_width,
        height: screen_height,
    };

    match client_count {
        1 => vec![full_canvas],
        2 => {
            let left_width = canvas_width / 2;
            vec![
                WindowGeometry {
                    width: left_width,
                    ..full_canvas
                },
                WindowGeometry {
                    x: left_width as i32,
                    width: canvas_width - left_width,
                    ..full_canvas
                },
            ]
        }
        _ => {
            let master_width = (canvas_width.saturating_mul(60) / 100)
                .max(1)
                .min(canvas_width);
            let stack_width = canvas_width - master_width;
            let stack_count = client_count - 1;
            let mut geometries = Vec::with_capacity(client_count);
            geometries.push(WindowGeometry {
                width: master_width,
                ..full_canvas
            });

            for index in 0..stack_count {
                let y = (u64::from(screen_height) * index as u64 / stack_count as u64) as u32;
                let next_y =
                    (u64::from(screen_height) * (index + 1) as u64 / stack_count as u64) as u32;
                geometries.push(WindowGeometry {
                    x: master_width as i32,
                    y: y as i32,
                    width: stack_width,
                    height: next_y - y,
                });
            }
            geometries
        }
    }
}

impl FloworkWm {
    fn new() -> Result<Self, Box<dyn std::error::Error>> {
        let (conn, screen_num) = x11rb::connect(None)?;
        let screen = &conn.setup().roots[screen_num];
        let root = screen.root;
        let screen_width = screen.width_in_pixels as u32;
        let screen_height = screen.height_in_pixels as u32;

        println!("=============================================================================");
        println!("  ⚡ Flowork Sovereign Window Manager (flowork-wm)");
        println!("  Architecture: Rust X11 Window Manager with tiled layouts");
        println!(
            "  Screen: {}x{} on Display Screen #{}",
            screen_width, screen_height, screen_num
        );
        println!("=============================================================================");

        // 1. Claim Window Manager Ownership on Root Window
        let change = ChangeWindowAttributesAux::new().event_mask(
            EventMask::SUBSTRUCTURE_REDIRECT
                | EventMask::SUBSTRUCTURE_NOTIFY
                | EventMask::STRUCTURE_NOTIFY
                | EventMask::BUTTON_PRESS
                | EventMask::KEY_PRESS
                | EventMask::PROPERTY_CHANGE,
        );

        if let Err(e) = conn.change_window_attributes(root, &change)?.check() {
            eprintln!("❌ [flowork-wm] Failed to claim window manager ownership: another WM is running! ({})", e);
            return Err(e.into());
        }

        // 2. Intern Atoms
        let atoms = Atoms::new(&conn)?;

        // 3. EWMH Supporting Window Check
        let wm_check_win = conn.generate_id()?;
        conn.create_window(
            0,
            wm_check_win,
            root,
            -1,
            -1,
            1,
            1,
            0,
            x11rb::protocol::xproto::WindowClass::INPUT_ONLY,
            0,
            &CreateWindowAux::new(),
        )?;

        conn.change_property32(
            PropMode::REPLACE,
            wm_check_win,
            atoms.net_supporting_wm_check,
            AtomEnum::WINDOW,
            &[wm_check_win],
        )?;

        conn.change_property8(
            PropMode::REPLACE,
            wm_check_win,
            atoms.net_wm_name,
            AtomEnum::STRING,
            b"flowork-wm",
        )?;

        conn.change_property32(
            PropMode::REPLACE,
            root,
            atoms.net_supporting_wm_check,
            AtomEnum::WINDOW,
            &[wm_check_win],
        )?;

        // Advertise Supported EWMH Atoms
        let supported_atoms = [
            atoms.net_supporting_wm_check,
            atoms.net_supported,
            atoms.net_client_list,
            atoms.net_active_window,
            atoms.net_wm_name,
            atoms.net_close_window,
            atoms.net_wm_window_type,
            atoms.net_wm_window_type_dock,
            atoms.net_wm_window_type_desktop,
            atoms.net_wm_window_type_notification,
            atoms.net_wm_window_type_dialog,
            atoms.net_wm_window_type_utility,
            atoms.net_wm_window_type_splash,
            atoms.net_wm_window_type_toolbar,
            atoms.net_wm_window_type_menu,
            atoms.net_wm_window_type_dropdown_menu,
            atoms.net_wm_window_type_popup_menu,
        ];

        conn.change_property32(
            PropMode::REPLACE,
            root,
            atoms.net_supported,
            AtomEnum::ATOM,
            &supported_atoms,
        )?;

        let title_font = conn.generate_id()?;
        conn.open_font(title_font, b"fixed")?.check()?;
        let title_gc = conn.generate_id()?;
        conn.create_gc(
            title_gc,
            root,
            &CreateGCAux::new()
                .foreground(0x00e6_edf3)
                .font(title_font)
                .graphics_exposures(0),
        )?
        .check()?;

        // 4. Bind Global Sovereign Hotkeys (Super + Key)
        Self::grab_global_keys(&conn, root)?;

        conn.flush()?;

        let mut wm = Self {
            conn,
            root,
            wm_check_win,
            atoms,
            clients: Vec::new(),
            floating_clients: HashSet::new(),
            frames: HashMap::new(),
            frame_clients: HashMap::new(),
            titlebar_clients: HashMap::new(),
            grip_clients: HashMap::new(),
            frame_geometries: HashMap::new(),
            reparenting: HashSet::new(),
            spawned_children: Vec::new(),
            sidebar_win: None,
            active_client: None,
            sidebar_width: 800,
            screen_width,
            screen_height,
            title_gc,
            drag_state: None,
        };

        // 5. Scan and manage pre-existing windows
        wm.scan_existing_windows()?;

        Ok(wm)
    }

    fn grab_global_keys(
        conn: &RustConnection,
        root: Window,
    ) -> Result<(), Box<dyn std::error::Error>> {
        // Grab specific Super hotkeys cleanly across NumLock (M2) and CapsLock (LOCK) states
        let lock_masks = [
            ModMask::M4,
            ModMask::M4 | ModMask::M2,
            ModMask::M4 | ModMask::LOCK,
            ModMask::M4 | ModMask::M2 | ModMask::LOCK,
        ];
        for keycode in [38u8, 24u8, 36u8] {
            for mods in lock_masks {
                let _ = conn.grab_key(false, root, mods, keycode, GrabMode::ASYNC, GrabMode::ASYNC);
            }
        }

        // Also grab mouse button clicks on clients
        let _ = conn.grab_button(
            false,
            root,
            EventMask::BUTTON_PRESS,
            GrabMode::SYNC,
            GrabMode::ASYNC,
            x11rb::NONE,
            x11rb::NONE,
            ButtonIndex::M1, // Left click
            ModMask::ANY,
        );

        Ok(())
    }

    fn get_window_title(&self, win: Window) -> String {
        if let Ok(cookie) =
            self.conn
                .get_property(false, win, self.atoms.net_wm_name, AtomEnum::ANY, 0, 512)
        {
            if let Ok(reply) = cookie.reply() {
                if !reply.value.is_empty() {
                    return String::from_utf8_lossy(&reply.value)
                        .trim_matches('\0')
                        .to_string();
                }
            }
        }
        if let Ok(cookie) =
            self.conn
                .get_property(false, win, AtomEnum::WM_NAME, AtomEnum::STRING, 0, 512)
        {
            if let Ok(reply) = cookie.reply() {
                if !reply.value.is_empty() {
                    return String::from_utf8_lossy(&reply.value)
                        .trim_matches('\0')
                        .to_string();
                }
            }
        }
        String::new()
    }

    fn is_ignored_wm_type(&self, win: Window) -> bool {
        if let Ok(cookie) = self.conn.get_window_attributes(win) {
            if let Ok(reply) = cookie.reply() {
                if reply.override_redirect {
                    return true;
                }
            }
        }
        if let Ok(cookie) = self.conn.get_property(
            false,
            win,
            self.atoms.net_wm_window_type,
            AtomEnum::ATOM,
            0,
            16,
        ) {
            if let Ok(reply) = cookie.reply() {
                if let Some(iter) = reply.value32() {
                    for atom in iter {
                        if atom == self.atoms.net_wm_window_type_dock
                            || atom == self.atoms.net_wm_window_type_desktop
                            || atom == self.atoms.net_wm_window_type_notification
                        {
                            return true;
                        }
                    }
                }
            }
        }
        false
    }

    fn is_floating_window_type(&self, win: Window) -> bool {
        if self
            .conn
            .get_property(
                false,
                win,
                self.atoms.wm_transient_for,
                AtomEnum::WINDOW,
                0,
                1,
            )
            .ok()
            .and_then(|cookie| cookie.reply().ok())
            .is_some_and(|property| !property.value.is_empty())
        {
            return true;
        }

        self.conn
            .get_property(
                false,
                win,
                self.atoms.net_wm_window_type,
                AtomEnum::ATOM,
                0,
                16,
            )
            .ok()
            .and_then(|cookie| cookie.reply().ok())
            .and_then(|property| property.value32().map(Iterator::collect::<Vec<_>>))
            .is_some_and(|types| {
                types.iter().any(|atom| {
                    *atom == self.atoms.net_wm_window_type_dialog
                        || *atom == self.atoms.net_wm_window_type_utility
                        || *atom == self.atoms.net_wm_window_type_splash
                        || *atom == self.atoms.net_wm_window_type_toolbar
                        || *atom == self.atoms.net_wm_window_type_menu
                        || *atom == self.atoms.net_wm_window_type_dropdown_menu
                        || *atom == self.atoms.net_wm_window_type_popup_menu
                })
            })
    }

    fn is_sidebar_window(&self, win: Window) -> bool {
        let title = self.get_window_title(win).to_lowercase();
        title.contains("flowork agent sidebar")
            || title.contains("floworksidebar")
            || title.contains("sidebar.html")
    }

    fn is_auth_window(&self, win: Window) -> bool {
        let title = self.get_window_title(win).to_lowercase();
        title.contains("flowork auth")
            || title.contains("sign in - google")
            || title.contains("accounts - google")
            || title.contains("auth.floworkos.com")
            || title.contains("sovereign single sign-on")
    }

    fn frame_geometry_for_client(
        &self,
        client: Window,
    ) -> Result<WindowGeometry, Box<dyn std::error::Error>> {
        let geometry = self.conn.get_geometry(client)?.reply()?;
        let translated = self
            .conn
            .translate_coordinates(client, self.root, 0, 0)?
            .reply()?;
        Ok(WindowGeometry {
            x: i32::from(translated.dst_x),
            y: i32::from(translated.dst_y),
            width: u32::from(geometry.width).saturating_add(FRAME_BORDER * 2),
            height: u32::from(geometry.height)
                .saturating_add(TITLEBAR_HEIGHT)
                .saturating_add(FRAME_BORDER),
        })
    }

    fn create_client_frame(
        &mut self,
        client: Window,
    ) -> Result<ClientFrame, Box<dyn std::error::Error>> {
        let geometry = self.frame_geometry_for_client(client)?;
        let screen = self
            .conn
            .setup()
            .roots
            .iter()
            .find(|screen| screen.root == self.root)
            .ok_or("X11 root screen disappeared")?;
        let root_depth = screen.root_depth;
        let root_visual = screen.root_visual;
        let frame = self.conn.generate_id()?;
        self.conn.create_window(
            root_depth,
            frame,
            self.root,
            geometry.x as i16,
            geometry.y as i16,
            geometry.width.max(1).min(u32::from(u16::MAX)) as u16,
            geometry.height.max(1).min(u32::from(u16::MAX)) as u16,
            0,
            x11rb::protocol::xproto::WindowClass::INPUT_OUTPUT,
            root_visual,
            &CreateWindowAux::new()
                .background_pixel(0x0016_1b22)
                .border_pixel(0x0048_4f58)
                .event_mask(
                    EventMask::EXPOSURE
                        | EventMask::BUTTON_PRESS
                        | EventMask::SUBSTRUCTURE_NOTIFY
                        | EventMask::STRUCTURE_NOTIFY,
                ),
        )?;

        let titlebar = self.conn.generate_id()?;
        self.conn.create_window(
            root_depth,
            titlebar,
            frame,
            FRAME_BORDER as i16,
            FRAME_BORDER as i16,
            geometry.width.saturating_sub(FRAME_BORDER * 2).max(1) as u16,
            TITLEBAR_HEIGHT.saturating_sub(FRAME_BORDER).max(1) as u16,
            0,
            x11rb::protocol::xproto::WindowClass::INPUT_OUTPUT,
            root_visual,
            &CreateWindowAux::new()
                .background_pixel(0x0030_363d)
                .event_mask(EventMask::EXPOSURE | EventMask::BUTTON_PRESS),
        )?;

        let resize_grip = self.conn.generate_id()?;
        self.conn.create_window(
            root_depth,
            resize_grip,
            frame,
            geometry.width.saturating_sub(RESIZE_GRIP_SIZE) as i16,
            geometry.height.saturating_sub(RESIZE_GRIP_SIZE) as i16,
            RESIZE_GRIP_SIZE as u16,
            RESIZE_GRIP_SIZE as u16,
            0,
            x11rb::protocol::xproto::WindowClass::INPUT_OUTPUT,
            root_visual,
            &CreateWindowAux::new()
                .background_pixel(0x0048_4f58)
                .event_mask(EventMask::BUTTON_PRESS | EventMask::EXPOSURE),
        )?;

        self.reparenting.insert(client);
        self.conn
            .reparent_window(client, frame, FRAME_BORDER as i16, TITLEBAR_HEIGHT as i16)?
            .check()?;
        self.conn
            .change_window_attributes(
                client,
                &ChangeWindowAttributesAux::new().event_mask(
                    EventMask::STRUCTURE_NOTIFY
                        | EventMask::PROPERTY_CHANGE
                        | EventMask::FOCUS_CHANGE,
                ),
            )?
            .check()?;
        self.conn.map_window(titlebar)?;
        self.conn.map_window(resize_grip)?;
        self.conn.map_window(frame)?;
        self.conn.map_window(client)?;

        let frame_info = ClientFrame {
            frame,
            titlebar,
            resize_grip,
        };
        self.frames.insert(client, frame_info);
        self.frame_clients.insert(frame, client);
        self.titlebar_clients.insert(titlebar, client);
        self.grip_clients.insert(resize_grip, client);
        self.frame_geometries.insert(client, geometry);
        self.draw_titlebar(client)?;
        self.configure_frame(client, geometry)?;
        Ok(frame_info)
    }

    fn draw_titlebar(&self, client: Window) -> Result<(), Box<dyn std::error::Error>> {
        let Some(frame) = self.frames.get(&client) else {
            return Ok(());
        };
        let title = self.get_window_title(client);
        let max_title_width = self
            .frame_geometries
            .get(&client)
            .map(|geometry| geometry.width.saturating_sub(52) as usize / 8)
            .unwrap_or(32)
            .max(1);
        let title = title
            .chars()
            .filter(|character| character.is_ascii() && !character.is_control())
            .take(max_title_width)
            .collect::<String>();
        let title = if title.is_empty() {
            "Flowork Window".to_string()
        } else {
            title
        };
        self.conn
            .clear_area(false, frame.titlebar, 0, 0, 0, TITLEBAR_HEIGHT as u16)?;
        self.conn
            .image_text8(frame.titlebar, self.title_gc, 8, 19, title.as_bytes())?;
        self.conn.image_text8(
            frame.titlebar,
            self.title_gc,
            self.frame_geometries
                .get(&client)
                .map(|geometry| geometry.width.saturating_sub(26) as i16)
                .unwrap_or(0),
            19,
            b"[x]",
        )?;
        self.conn.flush()?;
        Ok(())
    }

    fn draw_resize_grip(&self, client: Window) -> Result<(), Box<dyn std::error::Error>> {
        let Some(frame) = self.frames.get(&client) else {
            return Ok(());
        };
        self.conn.clear_area(
            false,
            frame.resize_grip,
            0,
            0,
            RESIZE_GRIP_SIZE as u16,
            RESIZE_GRIP_SIZE as u16,
        )?;
        self.conn
            .image_text8(frame.resize_grip, self.title_gc, 1, 13, b"///")?;
        self.conn.flush()?;
        Ok(())
    }

    fn configure_frame(
        &mut self,
        client: Window,
        geometry: WindowGeometry,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let Some(frame) = self.frames.get(&client).copied() else {
            return Ok(());
        };
        let width = geometry.width.max(FRAME_BORDER * 2 + 1);
        let height = geometry.height.max(TITLEBAR_HEIGHT + FRAME_BORDER + 1);
        let width = width.min(u32::from(u16::MAX));
        let height = height.min(u32::from(u16::MAX));
        let client_width = width.saturating_sub(FRAME_BORDER * 2).max(1);
        let client_height = height
            .saturating_sub(TITLEBAR_HEIGHT)
            .saturating_sub(FRAME_BORDER)
            .max(1);
        self.conn.configure_window(
            frame.frame,
            &ConfigureWindowAux::new()
                .x(geometry.x)
                .y(geometry.y)
                .width(width)
                .height(height),
        )?;
        self.conn.configure_window(
            frame.titlebar,
            &ConfigureWindowAux::new()
                .width(client_width)
                .height(TITLEBAR_HEIGHT.saturating_sub(FRAME_BORDER).max(1)),
        )?;
        self.conn.configure_window(
            frame.resize_grip,
            &ConfigureWindowAux::new()
                .x(width.saturating_sub(RESIZE_GRIP_SIZE) as i32)
                .y(height.saturating_sub(RESIZE_GRIP_SIZE) as i32),
        )?;
        self.conn.configure_window(
            client,
            &ConfigureWindowAux::new()
                .x(FRAME_BORDER as i32)
                .y(TITLEBAR_HEIGHT as i32)
                .width(client_width)
                .height(client_height),
        )?;
        self.conn.configure_window(
            frame.titlebar,
            &ConfigureWindowAux::new().stack_mode(StackMode::ABOVE),
        )?;
        self.conn.configure_window(
            frame.resize_grip,
            &ConfigureWindowAux::new().stack_mode(StackMode::ABOVE),
        )?;
        self.frame_geometries.insert(
            client,
            WindowGeometry {
                x: geometry.x,
                y: geometry.y,
                width,
                height,
            },
        );
        self.draw_titlebar(client)?;
        self.conn.flush()?;
        Ok(())
    }

    fn scan_existing_windows(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        let tree = self.conn.query_tree(self.root)?.reply()?;
        let mut to_manage = Vec::new();

        for &win in &tree.children {
            if win == self.wm_check_win {
                continue;
            }
            if let Ok(cookie) = self.conn.get_window_attributes(win) {
                if let Ok(reply) = cookie.reply() {
                    if reply.map_state == x11rb::protocol::xproto::MapState::VIEWABLE {
                        to_manage.push(win);
                    }
                }
            }
        }

        for win in to_manage {
            let _ = self.manage_window(win);
        }

        self.retile_all()?;
        Ok(())
    }

    fn manage_window(&mut self, win: Window) -> Result<(), Box<dyn std::error::Error>> {
        if win == self.wm_check_win || win == self.root {
            return Ok(());
        }
        if self.frames.contains_key(&win)
            || self.floating_clients.contains(&win)
            || self.clients.contains(&win)
        {
            return Ok(());
        }

        // Detect Sidebar before WM type filtering so panel/dock hints never break sidebar docking
        if self.is_sidebar_window(win) {
            println!(
                "  [flowork-wm] 📌 Docking Flowork Agent Sidebar (Window: {})",
                win
            );
            self.sidebar_win = Some(win);
            self.apply_sidebar_geometry(win)?;
            return Ok(());
        }

        if self.is_ignored_wm_type(win) {
            let _ = self.conn.map_window(win);
            let _ = self.conn.flush();
            return Ok(());
        }

        let is_floating = self.is_auth_window(win) || self.is_floating_window_type(win);
        let frame_geometry = self.frame_geometry_for_client(win)?;
        let frame = self.create_client_frame(win)?;
        if is_floating {
            println!("[flowork-wm] Treating dialog/transient window {win} as floating.");
            self.floating_clients.insert(win);
            let width = frame_geometry.width.min(self.screen_width.max(1));
            let height = frame_geometry.height.min(self.screen_height.max(1));
            let x = (self.screen_width.saturating_sub(frame_geometry.width) / 2) as i32;
            let y = (self.screen_height.saturating_sub(frame_geometry.height) / 2) as i32;
            self.configure_frame(
                win,
                WindowGeometry {
                    x,
                    y,
                    width,
                    height,
                },
            )?;
            self.conn.configure_window(
                frame.frame,
                &ConfigureWindowAux::new().stack_mode(StackMode::ABOVE),
            )?;
            self.focus_window(win)?;
        } else {
            self.clients.push(win);
        }

        self.update_client_list_property()?;
        Ok(())
    }

    fn unmanage_window(&mut self, win: Window) -> Result<(), Box<dyn std::error::Error>> {
        if self.reparenting.remove(&win) {
            return Ok(());
        }
        if Some(win) == self.sidebar_win {
            println!("  [flowork-wm] 📌 Flowork Agent Sidebar Unmapped");
            self.sidebar_win = None;
            self.retile_all()?;
            return Ok(());
        }

        let was_floating = self.floating_clients.remove(&win);
        let was_tiled = if let Some(pos) = self.clients.iter().position(|&client| client == win) {
            self.clients.remove(pos);
            true
        } else {
            false
        };
        if was_floating || was_tiled {
            let old_geometry = self.frame_geometries.get(&win).copied();
            if let Some(frame) = self.frames.remove(&win) {
                self.frame_clients.remove(&frame.frame);
                self.titlebar_clients.remove(&frame.titlebar);
                self.grip_clients.remove(&frame.resize_grip);
                self.frame_geometries.remove(&win);
                if self
                    .conn
                    .get_geometry(win)
                    .ok()
                    .is_some_and(|cookie| cookie.reply().is_ok())
                {
                    self.reparenting.insert(win);
                    let position = old_geometry.unwrap_or(WindowGeometry {
                        x: 0,
                        y: 0,
                        width: 1,
                        height: 1,
                    });
                    let _ = self.conn.reparent_window(
                        win,
                        self.root,
                        position.x.saturating_add(FRAME_BORDER as i32) as i16,
                        position.y.saturating_add(TITLEBAR_HEIGHT as i32) as i16,
                    );
                }
                let _ = self.conn.destroy_window(frame.frame);
            }
            self.update_client_list_property()?;
            if self.active_client == Some(win) {
                self.active_client = self.clients.last().copied();
                if let Some(next) = self.active_client {
                    let _ = self.focus_window(next);
                }
            }
            if was_tiled {
                self.retile_all()?;
            }
        }

        Ok(())
    }

    fn apply_sidebar_geometry(&self, win: Window) -> Result<(), Box<dyn std::error::Error>> {
        let x = (self.screen_width.saturating_sub(self.sidebar_width)) as i32;
        let y = 0;
        let w = self.sidebar_width;
        let h = self.screen_height;

        let _ = self.conn.configure_window(
            win,
            &ConfigureWindowAux::new()
                .x(x)
                .y(y)
                .width(w)
                .height(h)
                .stack_mode(StackMode::ABOVE),
        );
        let _ = self.conn.map_window(win);
        self.conn.flush()?;
        Ok(())
    }

    fn retile_all(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        let client_count = self.clients.len();
        if client_count == 0 {
            return Ok(());
        }

        let sidebar_width = self.sidebar_win.map(|_| self.sidebar_width);
        let geometries = tile_geometries(
            self.screen_width,
            self.screen_height,
            sidebar_width,
            client_count,
        );
        let canvas_width = sidebar_width
            .map(|width| self.screen_width.saturating_sub(width))
            .unwrap_or(self.screen_width);
        println!(
            "  [flowork-wm] 🔄 Auto-tiling {} active client window(s) across canvas: {}x{}",
            client_count, canvas_width, self.screen_height
        );

        let clients = self.clients.clone();
        for (win, geometry) in clients.into_iter().zip(geometries) {
            let _ = self.configure_frame(win, geometry);
        }

        self.conn.flush()?;
        Ok(())
    }

    fn begin_drag(
        &mut self,
        client: Window,
        root_x: i16,
        root_y: i16,
        resize: bool,
        time: u32,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let Some(start_geometry) = self.frame_geometries.get(&client).copied() else {
            return Ok(());
        };
        if self.clients.contains(&client) {
            self.clients.retain(|&window| window != client);
            self.floating_clients.insert(client);
            self.update_client_list_property()?;
            self.retile_all()?;
        }

        let reply = self
            .conn
            .grab_pointer(
                false,
                self.root,
                EventMask::POINTER_MOTION | EventMask::BUTTON_RELEASE,
                GrabMode::ASYNC,
                GrabMode::ASYNC,
                x11rb::NONE,
                x11rb::NONE,
                time,
            )?
            .reply()?;
        if reply.status != x11rb::protocol::xproto::GrabStatus::SUCCESS {
            eprintln!("[flowork-wm] Could not grab pointer to move/resize window {client}.");
            return Ok(());
        }

        self.drag_state = Some(DragState {
            client,
            start_root_x: i32::from(root_x),
            start_root_y: i32::from(root_y),
            start_geometry,
            resize,
        });
        self.focus_window(client)?;
        Ok(())
    }

    fn update_drag(&mut self, root_x: i16, root_y: i16) -> Result<(), Box<dyn std::error::Error>> {
        let Some(drag) = self.drag_state else {
            return Ok(());
        };
        let delta_x = i32::from(root_x) - drag.start_root_x;
        let delta_y = i32::from(root_y) - drag.start_root_y;
        let geometry = if drag.resize {
            WindowGeometry {
                width: drag
                    .start_geometry
                    .width
                    .saturating_add_signed(delta_x)
                    .max(FRAME_BORDER * 2 + 160),
                height: drag
                    .start_geometry
                    .height
                    .saturating_add_signed(delta_y)
                    .max(TITLEBAR_HEIGHT + FRAME_BORDER + 100),
                ..drag.start_geometry
            }
        } else {
            WindowGeometry {
                x: drag.start_geometry.x.saturating_add(delta_x),
                y: drag.start_geometry.y.saturating_add(delta_y),
                ..drag.start_geometry
            }
        };
        self.configure_frame(drag.client, geometry)?;
        Ok(())
    }

    fn handle_configure_request(
        &mut self,
        request: x11rb::protocol::xproto::ConfigureRequestEvent,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let Some(geometry) = self.frame_geometries.get(&request.window).copied() else {
            let mut aux = ConfigureWindowAux::new();
            if request.value_mask.contains(ConfigWindow::X) {
                aux = aux.x(i32::from(request.x));
            }
            if request.value_mask.contains(ConfigWindow::Y) {
                aux = aux.y(i32::from(request.y));
            }
            if request.value_mask.contains(ConfigWindow::WIDTH) {
                aux = aux.width(u32::from(request.width));
            }
            if request.value_mask.contains(ConfigWindow::HEIGHT) {
                aux = aux.height(u32::from(request.height));
            }
            if request.value_mask.contains(ConfigWindow::BORDER_WIDTH) {
                aux = aux.border_width(u32::from(request.border_width));
            }
            if request.value_mask.contains(ConfigWindow::SIBLING) {
                aux = aux.sibling(request.sibling);
            }
            if request.value_mask.contains(ConfigWindow::STACK_MODE) {
                aux = aux.stack_mode(request.stack_mode);
            }
            self.conn.configure_window(request.window, &aux)?;
            self.conn.flush()?;
            return Ok(());
        };

        if self.floating_clients.contains(&request.window) {
            let requested_width = if request.value_mask.contains(ConfigWindow::WIDTH) {
                u32::from(request.width).saturating_add(FRAME_BORDER * 2)
            } else {
                geometry.width
            };
            let requested_height = if request.value_mask.contains(ConfigWindow::HEIGHT) {
                u32::from(request.height)
                    .saturating_add(TITLEBAR_HEIGHT)
                    .saturating_add(FRAME_BORDER)
            } else {
                geometry.height
            };
            self.configure_frame(
                request.window,
                WindowGeometry {
                    width: requested_width,
                    height: requested_height,
                    ..geometry
                },
            )?;
        } else {
            self.retile_all()?;
        }
        Ok(())
    }

    fn focus_window(&mut self, win: Window) -> Result<(), Box<dyn std::error::Error>> {
        self.active_client = Some(win);
        if let Some(frame) = self.frames.get(&win) {
            self.conn.configure_window(
                frame.frame,
                &ConfigureWindowAux::new().stack_mode(StackMode::ABOVE),
            )?;
        }
        let _ = self.conn.set_input_focus(
            x11rb::protocol::xproto::InputFocus::POINTER_ROOT,
            win,
            CURRENT_TIME,
        );
        let _ = self.conn.change_property32(
            PropMode::REPLACE,
            self.root,
            self.atoms.net_active_window,
            AtomEnum::WINDOW,
            &[win],
        );
        self.conn.flush()?;
        Ok(())
    }

    fn close_window(&self, win: Window) -> Result<(), Box<dyn std::error::Error>> {
        let supports_delete = self
            .conn
            .get_property(false, win, self.atoms.wm_protocols, AtomEnum::ATOM, 0, 64)
            .ok()
            .and_then(|cookie| cookie.reply().ok())
            .and_then(|property| {
                property
                    .value32()
                    .map(|mut protocols| protocols.any(|atom| atom == self.atoms.wm_delete_window))
            })
            .unwrap_or(false);

        if !supports_delete {
            self.conn.kill_client(win)?;
            self.conn.flush()?;
            return Ok(());
        }

        let event = ClientMessageEvent {
            response_type: CLIENT_MESSAGE_EVENT,
            format: 32,
            sequence: 0,
            window: win,
            type_: self.atoms.wm_protocols,
            data: ClientMessageData::from([self.atoms.wm_delete_window, CURRENT_TIME, 0, 0, 0]),
        };

        let _ = self.conn.send_event(false, win, EventMask::NO_EVENT, event);
        self.conn.flush()?;
        Ok(())
    }

    fn update_client_list_property(&self) -> Result<(), Box<dyn std::error::Error>> {
        let mut list = self.clients.clone();
        for &fw in &self.floating_clients {
            if !list.contains(&fw) {
                list.push(fw);
            }
        }
        if let Some(sb) = self.sidebar_win {
            list.push(sb);
        }
        let _ = self.conn.change_property32(
            PropMode::REPLACE,
            self.root,
            self.atoms.net_client_list,
            AtomEnum::WINDOW,
            &list,
        );
        self.conn.flush()?;
        Ok(())
    }

    fn reap_children(&mut self) {
        self.spawned_children
            .retain_mut(|child| !matches!(child.try_wait(), Ok(Some(_)) | Err(_)));
    }

    fn run(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        println!("🚀 [flowork-wm] Sovereign Event Loop running. Awaiting X11 events...");

        loop {
            let event = self.conn.wait_for_event()?;
            self.reap_children();

            match event {
                x11rb::protocol::Event::MapRequest(e) => {
                    println!("  [flowork-wm] 📥 MapRequest for Window {}", e.window);
                    let _ = self.manage_window(e.window);
                    let _ = self.conn.map_window(e.window);
                    if !self.floating_clients.contains(&e.window)
                        && Some(e.window) != self.sidebar_win
                        && self.clients.contains(&e.window)
                    {
                        let _ = self.retile_all();
                        let _ = self.focus_window(e.window);
                    }
                    let _ = self.conn.flush();
                }
                x11rb::protocol::Event::ConfigureRequest(e) => {
                    let _ = self.handle_configure_request(e);
                }
                x11rb::protocol::Event::UnmapNotify(e) => {
                    let _ = self.unmanage_window(e.window);
                }
                x11rb::protocol::Event::DestroyNotify(e) => {
                    if !self.frame_clients.contains_key(&e.window)
                        && !self.titlebar_clients.contains_key(&e.window)
                        && !self.grip_clients.contains_key(&e.window)
                    {
                        let _ = self.unmanage_window(e.window);
                    }
                }
                x11rb::protocol::Event::ButtonPress(e) => {
                    if e.detail != u8::from(ButtonIndex::M1) {
                        let _ = self
                            .conn
                            .allow_events(x11rb::protocol::xproto::Allow::REPLAY_POINTER, e.time);
                        continue;
                    }

                    if let Some(&client) = self.titlebar_clients.get(&e.event) {
                        if let Some(geometry) = self.frame_geometries.get(&client).copied() {
                            if i32::from(e.event_x) >= geometry.width as i32 - 40 {
                                let _ = self.close_window(client);
                            } else {
                                let _ = self.begin_drag(client, e.root_x, e.root_y, false, e.time);
                            }
                        }
                        continue;
                    }
                    if let Some(&client) = self.grip_clients.get(&e.event) {
                        let _ = self.begin_drag(client, e.root_x, e.root_y, true, e.time);
                        continue;
                    }

                    let frame = if self.frame_clients.contains_key(&e.event) {
                        Some(e.event)
                    } else if self.frame_clients.contains_key(&e.child) {
                        Some(e.child)
                    } else {
                        None
                    };
                    if let Some(frame) = frame {
                        if let Some(&client) = self.frame_clients.get(&frame) {
                            let _ = self.focus_window(client);
                        }
                    }
                    // Allow click to pass through to application
                    let _ = self
                        .conn
                        .allow_events(x11rb::protocol::xproto::Allow::REPLAY_POINTER, e.time);
                    let _ = self.conn.flush();
                }
                x11rb::protocol::Event::MotionNotify(e) => {
                    let _ = self.update_drag(e.root_x, e.root_y);
                }
                x11rb::protocol::Event::ButtonRelease(e) => {
                    if self.drag_state.take().is_some() {
                        let _ = self.conn.ungrab_pointer(e.time);
                        let _ = self.conn.flush();
                    }
                }
                x11rb::protocol::Event::Expose(e) => {
                    if let Some(&client) = self.titlebar_clients.get(&e.window) {
                        let _ = self.draw_titlebar(client);
                    }
                    if let Some(&client) = self.grip_clients.get(&e.window) {
                        let _ = self.draw_resize_grip(client);
                    }
                }
                x11rb::protocol::Event::PropertyNotify(e) => {
                    if self.frames.contains_key(&e.window) {
                        let _ = self.draw_titlebar(e.window);
                    }
                }
                x11rb::protocol::Event::KeyPress(e) => {
                    // Hotkey dispatcher:
                    // Super + A: Toggle Flowork Sidebar (Keycode 38)
                    // Super + Q: Close window (Keycode 24)
                    // Super + Return: Launch terminal (Keycode 36)
                    match e.detail {
                        38 => {
                            println!("  [flowork-wm] ⚡ Super+A: Toggling Flowork Sidebar");
                            let sidebar_bin = if std::path::Path::new(
                                "/usr/local/bin/flowork-sidebar",
                            )
                            .exists()
                            {
                                "/usr/local/bin/flowork-sidebar"
                            } else if std::path::Path::new("/opt/floworkos/bin/flowork-sidebar")
                                .exists()
                            {
                                "/opt/floworkos/bin/flowork-sidebar"
                            } else {
                                "flowork-sidebar"
                            };
                            if let Ok(child) = Command::new(sidebar_bin).arg("toggle").spawn() {
                                self.spawned_children.push(child);
                            }
                        }
                        24 => {
                            if let Some(active) = self.active_client {
                                println!(
                                    "  [flowork-wm] ⚡ Super+Q: Closing Active Window {}",
                                    active
                                );
                                let _ = self.close_window(active);
                            }
                        }
                        36 => {
                            println!("  [flowork-wm] ⚡ Super+Enter: Launching Sovereign Terminal");
                            let spawned = Command::new("/opt/floworkos/bin/mrflow-terminal")
                                .spawn()
                                .or_else(|_| Command::new("alacritty").spawn())
                                .or_else(|_| Command::new("xfce4-terminal").spawn())
                                .or_else(|_| Command::new("gnome-terminal").spawn())
                                .or_else(|_| Command::new("xterm").spawn());
                            if let Ok(child) = spawned {
                                self.spawned_children.push(child);
                            }
                        }
                        _ => {}
                    }
                }
                x11rb::protocol::Event::ClientMessage(e) => {
                    if e.type_ == self.atoms.net_active_window {
                        let _ = self.focus_window(e.window);
                    } else if e.type_ == self.atoms.net_close_window {
                        let _ = self.close_window(e.window);
                    }
                }
                _ => {}
            }
        }
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut wm = FloworkWm::new()?;
    wm.run()
}

#[cfg(test)]
mod tests {
    use super::{tile_geometries, WindowGeometry};

    #[test]
    fn empty_workspace_has_no_windows() {
        assert!(tile_geometries(1920, 1080, None, 0).is_empty());
    }

    #[test]
    fn single_window_fills_workspace_left_for_sidebar() {
        assert_eq!(
            tile_geometries(1920, 1080, Some(400), 1),
            vec![WindowGeometry {
                x: 0,
                y: 0,
                width: 1520,
                height: 1080,
            }]
        );
    }

    #[test]
    fn two_windows_split_odd_width_without_losing_pixels() {
        assert_eq!(
            tile_geometries(101, 60, None, 2),
            vec![
                WindowGeometry {
                    x: 0,
                    y: 0,
                    width: 50,
                    height: 60,
                },
                WindowGeometry {
                    x: 50,
                    y: 0,
                    width: 51,
                    height: 60,
                },
            ]
        );
    }

    #[test]
    fn master_stack_layout_covers_short_monitor_and_sidebar() {
        let windows = tile_geometries(320, 100, Some(80), 4);
        assert_eq!(
            windows,
            vec![
                WindowGeometry {
                    x: 0,
                    y: 0,
                    width: 144,
                    height: 100,
                },
                WindowGeometry {
                    x: 144,
                    y: 0,
                    width: 96,
                    height: 33,
                },
                WindowGeometry {
                    x: 144,
                    y: 33,
                    width: 96,
                    height: 33,
                },
                WindowGeometry {
                    x: 144,
                    y: 66,
                    width: 96,
                    height: 34,
                },
            ]
        );
    }
}
